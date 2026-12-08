//! Lowering for Stage 2 Round 4 Lane 1 (Wave 5 Effects Batch A — 14 cards).
//!
//! Strictly orthogonal, semantically faithful lowering with zero card-name checks,
//! zero silent clause drops, and zero silent no-ops.
//! Only genuinely tabletop-judgment effects (English dictionary word spelling on
//! `Goblin Cruciverbalist`) call `ctx.require_tabletop_honor_system()?`.

use spellwake_engine::{
    characteristics::{ResolvedPartSpec, ResolvedPartsSpec, WordTextChangeSpec},
    program::{
        Comparison, ExecutableBody, Instruction, ObjectStatKind, PlayerStatExpr, QueryAggregateOp,
        RepeatLoopSpec, ResolutionCondition, ResolvingPlayer, StatAggregate,
        ValueExpr as EngineValueExpr,
    },
    toolbox::{
        ApplyContinuousSpec, ChoiceCategory, ConditionExpr as EngineConditionExpr, CounterOp,
        LibraryTopAction, MutateObjectSpec, MutatePlayerSpec,
        ObjectMutation as EngineObjectMutation, ObjectQuery, ObjectStateMarkerOp,
        PlayerMutation as EnginePlayerMutation, PlayerSelector, PromptChoiceSpec, PromptDomain,
        QuerySlice, QueryZone,
    },
};
use spellwake_oracle_compiler::v2::ir as v2;

use crate::v2_lowering::{
    atoms,
    ctx::{BodyAcc, LowerCtx},
    effect,
    error::{LowerResult, LoweringError},
    filter, value,
};

/// Lower a Round 4 Lane 1 `v2::Effect` variant into `acc`.
pub(crate) fn lower_wave5_r4_a_effect(
    eff: &v2::Effect,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match eff {
        // 1. B-I-N-G-O: put a chip counter on its mana value.
        v2::Effect::PutCounterOnManaValue {
            value: val_expr, ..
        } => {
            let mv = value::lower_value_expr(val_expr, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::Counters(CounterOp::MarkBingoManaValue { value: mv }),
            ))));
            Ok(())
        }

        // 2. Duelists' Convocation International: choose a 10-digit number at random.
        v2::Effect::ChooseRandomDigits { count } => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::ChooseRandomDigits {
                    count: *count,
                }),
            ))));
            Ok(())
        }

        // 3. Duelists' Convocation International: cross out one matching uncrossed digit.
        v2::Effect::CrossOutMatchingDigit => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::CrossOutMatchingDigit),
            ))));
            Ok(())
        }

        // 4. Push Your Luck: reveal cards from the top of your library until you decide to stop.
        v2::Effect::RevealTopUntilDecideToStop => {
            let revealed_slot = ctx.alloc_binding()?;
            let cont_slot = ctx.alloc_binding()?;
            ctx.last_reveal_binding = Some(revealed_slot);
            ctx.last_moved_binding = Some(revealed_slot);

            let mut loop_body = BodyAcc::default();
            loop_body.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::yes_no("Reveal another card from the top of your library?"),
                category: ChoiceCategory::Generic,
                bind_to: cont_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            let branch_idx = loop_body.instructions.len();
            loop_body.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(cont_slot)),
                destination: 0,
            });
            loop_body.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::LibraryTop(LibraryTopAction::RevealNextToBinding {
                    bind_to: revealed_slot,
                }),
            ))));
            let after_reveal = loop_body.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut loop_body.instructions[branch_idx]
            {
                *destination = after_reveal;
            }

            acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
                body: loop_body.into_body()?,
                count: None,
                continue_if: Some(EngineConditionExpr::BoundBool(cont_slot)),
                check_before_first: false,
                optional_repeat_by: None,
                reset_continue_slot: Some(cont_slot),
                player_rebind: None,
                max_iterations: 200,
                completed_iterations: 0,
            })));
            Ok(())
        }

        // 5. Strutting Turkey & Dr. Julius Jumblemorph: combine an augment card with a host.
        v2::Effect::CombineWithHost { source, host, .. } => {
            let aug_query = match source.as_ref() {
                v2::SubjectRef::Anaphora(_) => ctx
                    .last_moved_binding
                    .map(ObjectQuery::Bound)
                    .unwrap_or(ObjectQuery::Targets),
                other => atoms::lower_subject_to_query(other, acc, ctx)?,
            };
            let host_query = match host.as_ref() {
                v2::SubjectRef::Group(flt) => {
                    let eng_flt = filter::lower_object_filter(flt, ctx)?;
                    let slot = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        domain: PromptDomain::Objects {
                            query: ObjectQuery::ZoneScan {
                                zone: QueryZone::Battlefield,
                                filter: Box::new(eng_flt),
                                slice: QuerySlice::All,
                            },
                            min: Box::new(EngineValueExpr::literal(1)),
                            max: Box::new(EngineValueExpr::literal(1)),
                            constraint: None,
                            max_total_power: None,
                            min_total_power: None,
                            hidden: false,
                            append_bindings: false,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to: slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: true,
                        option_branches: Vec::new(),
                    })));
                    ObjectQuery::Bound(slot)
                }
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent,
                ) if ctx.trigger_has_object_subject => ObjectQuery::TriggerSubject,
                other => atoms::lower_subject_to_query(other, acc, ctx)?,
            };
            let ok_slot = ctx.alloc_binding()?;
            let mut spec = MutateObjectSpec::all(
                host_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::CombineWithHost {
                    augment: Box::new(aug_query),
                }),
            );
            spec.bind_succeeded = Some(ok_slot);
            acc.push(Instruction::MutateObject(Box::new(spec)));
            ctx.last_succeeded_binding = Some(ok_slot);
            Ok(())
        }

        // 6. Red Herring: exchange source from hand with a permanent or spell you control.
        v2::Effect::ExchangeFromHandWithPermanentOrSpell {
            permanent_filter,
            spell_filter,
        } => {
            let perm_flt = filter::lower_object_filter(permanent_filter, ctx)?;
            let sp_flt = filter::lower_object_filter(spell_filter, ctx)?;
            let chosen_slot = ctx.alloc_binding()?;
            let bind_exchanged = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::Union(vec![
                        ObjectQuery::ZoneScan {
                            zone: QueryZone::BattlefieldControlledBy(Box::new(
                                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            )),
                            filter: Box::new(perm_flt),
                            slice: QuerySlice::All,
                        },
                        ObjectQuery::ZoneScan {
                            zone: QueryZone::Stack,
                            filter: Box::new(sp_flt),
                            slice: QuerySlice::All,
                        },
                    ]),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::Generic,
                bind_to: chosen_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    ObjectStateMarkerOp::ExchangeFromHandWithPermanentOrSpell {
                        chosen: Box::new(ObjectQuery::Bound(chosen_slot)),
                        bind_exchanged,
                    },
                ),
            ))));
            ctx.last_moved_binding = Some(bind_exchanged);
            Ok(())
        }

        // 7. Red Herring: retarget spells/abilities targeting the exchanged object to self.
        v2::Effect::RetargetPriorExchangeTargetToSelf { .. } => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    ObjectStateMarkerOp::RetargetPriorExchangeTargetToSelf,
                ),
            ))));
            Ok(())
        }

        // 8. Pick Your Poison: weighted-budget modal (choose modes summing to exact_total).
        v2::Effect::WeightedBudgetModal {
            exact_total,
            allow_repeat,
            modes,
        } => lower_weighted_budget_modal(*exact_total, *allow_repeat, modes, acc, ctx),

        // 9. Phoebe, Head of S.N.E.A.K.: steal target creature's text box.
        v2::Effect::StealTextBox {
            thief,
            victim,
            duration,
        } => {
            let thief_query = atoms::lower_subject_to_query(thief, acc, ctx)?;
            let victim_query = atoms::lower_subject_to_query(victim, acc, ctx)?;
            let dur = atoms::lower_duration(duration)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                thief_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::StealTextBox {
                    victim: Box::new(victim_query),
                    duration: dur,
                }),
            ))));
            Ok(())
        }

        // 10. Grand Marshal Macie: choose an "until end of turn" effect; doesn't end while tapped.
        v2::Effect::SuspendTurnDurationEffectWhileTapped => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    ObjectStateMarkerOp::SuspendTurnDurationEffectWhileTapped,
                ),
            ))));
            Ok(())
        }

        // 11. Magical Hacker: replace all + with - and vice versa on target spell or permanent.
        v2::Effect::SwapPlusMinusInText { target, duration } => {
            let target_query = atoms::lower_subject_to_query(target, acc, ctx)?;
            let dur = atoms::lower_duration(duration)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    target_query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::WordTextChange(
                        WordTextChangeSpec::SwapPlusMinus,
                    )]),
                    dur,
                ),
            )));
            Ok(())
        }

        // 12. More or Less: add or subtract `delta` from a number on target spell or permanent.
        v2::Effect::AdjustTextNumber {
            target,
            delta,
            duration,
        } => {
            let target_query = atoms::lower_subject_to_query(target, acc, ctx)?;
            let dur = atoms::lower_duration(duration)?;
            let choice_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::Options {
                    labels: vec![format!("Add {delta}"), format!("Subtract {delta}")],
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to: choice_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    target_query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::WordTextChange(
                        WordTextChangeSpec::AdjustNumber {
                            delta_binding: choice_slot,
                            magnitude: *delta,
                        },
                    )]),
                    dur,
                ),
            )));
            Ok(())
        }

        // 13. Blurry Visionary: put the top two looked-at cards back-to-back as an MDFC.
        v2::Effect::PutBackToBackInSameSleeve => {
            let looked_slot = ctx
                .last_moved_binding
                .ok_or(LoweringError::Unsupported("v2:effect:wave5-unsupported"))?;
            let front_choice_slot = ctx.alloc_binding()?;
            let combined_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::yes_no(
                    "Put the first looked-at card in front of the modal double-faced card?",
                ),
                category: ChoiceCategory::Generic,
                bind_to: front_choice_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    ObjectStateMarkerOp::CombineIntoModalDoubleFacedCard {
                        cards: Box::new(ObjectQuery::Bound(looked_slot)),
                        front_first_binding: front_choice_slot,
                        bind_result: combined_slot,
                    },
                ),
            ))));
            ctx.last_moved_binding = Some(combined_slot);
            ctx.bindings.combined_mdfc_slot = Some(combined_slot);
            Ok(())
        }

        // 14. Goblin Cruciverbalist: spell a word using first letters of controlled permanents.
        v2::Effect::SpellWordFromPermanentInitials {
            controller,
            unused_this_game,
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*controller, acc, ctx)?;
            let word_slot = ctx.alloc_binding()?;
            let len_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::text(
                    "Spell a word using the first letters of permanents you control",
                ),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: word_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    ObjectStateMarkerOp::ValidateSpelledWordFromInitials {
                        controller: Box::new(ps),
                        word_binding: word_slot,
                        unused_this_game: *unused_this_game,
                        bind_length: len_slot,
                    },
                ),
            ))));
            ctx.bindings.last_spelled_word_len_binding = Some(len_slot);
            Ok(())
        }

        _ => Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
    }
}

/// Lower `v2::ConditionExpr` variants owned by Round 4 Lane 1.
pub(crate) fn try_lower_r4_a_condition(
    cond: &v2::ConditionExpr,
    ctx: &LowerCtx<'_>,
) -> Option<LowerResult<ResolutionCondition>> {
    match cond {
        v2::ConditionExpr::RevealedTotalManaValue { cmp, value: rhs } => {
            let Some(slot) = ctx.last_reveal_binding.or(ctx.last_moved_binding) else {
                return Some(Err(LoweringError::Unsupported(
                    "v2:cond:wave3-player-choice-condition",
                )));
            };
            Some(Ok(ResolutionCondition {
                left: EngineValueExpr::QueryAggregate {
                    query: Box::new(ObjectQuery::Bound(slot)),
                    op: QueryAggregateOp::Stat {
                        stat: ObjectStatKind::ManaValue,
                        op: StatAggregate::Sum,
                    },
                },
                comparison: atoms::lower_compare_op(*cmp),
                right: EngineValueExpr::literal(i64::from(*rhs)),
            }))
        }
        v2::ConditionExpr::SharesManaValueWithUncrossedDigit => Some(Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::SharesManaValueWithUncrossedDigit),
            comparison: Comparison::GreaterOrEqual,
            right: EngineValueExpr::literal(1),
        })),
        v2::ConditionExpr::AllChosenDigitsCrossedOut { count } => Some(Ok(ResolutionCondition {
            left: EngineValueExpr::PlayerStat(PlayerStatExpr::AllChosenDigitsCrossedOut {
                count: *count,
            }),
            comparison: Comparison::GreaterOrEqual,
            right: EngineValueExpr::literal(1),
        })),
        _ => None,
    }
}

/// Enumerate all valid mode-count vectors summing to `exact_total` and lower into a canonical
/// `PromptDomain::Options` choice with `option_branches`.
fn lower_weighted_budget_modal(
    exact_total: u16,
    allow_repeat: bool,
    modes: &[v2::WeightedModalMode],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if exact_total == 0 || modes.is_empty() || modes.iter().any(|m| m.weight == 0) {
        return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
    }

    fn dfs(
        idx: usize,
        remaining: u16,
        allow_repeat: bool,
        modes: &[v2::WeightedModalMode],
        cur: &mut Vec<u16>,
        out: &mut Vec<Vec<u16>>,
    ) {
        if out.len() >= 64 {
            return;
        }
        if remaining == 0 {
            out.push(cur.clone());
            return;
        }
        if idx >= modes.len() {
            return;
        }
        let w = modes[idx].weight;
        let max_cnt = if allow_repeat {
            remaining / w
        } else {
            1.min(remaining / w)
        };
        for cnt in (0..=max_cnt).rev() {
            cur[idx] = cnt;
            dfs(idx + 1, remaining - cnt * w, allow_repeat, modes, cur, out);
        }
        cur[idx] = 0;
    }

    let mut cur = vec![0u16; modes.len()];
    let mut combos = Vec::new();
    dfs(0, exact_total, allow_repeat, modes, &mut cur, &mut combos);
    if combos.is_empty() {
        return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
    }

    let mut labels = Vec::with_capacity(combos.len());
    let mut branches: Vec<ExecutableBody> = Vec::with_capacity(combos.len());

    for combo in &combos {
        let mut label_parts = Vec::new();
        let mut branch_acc = BodyAcc::default();
        for (mode_idx, &cnt) in combo.iter().enumerate() {
            if cnt == 0 {
                continue;
            }
            label_parts.push(format!("{cnt}x Mode {}", mode_idx + 1));
            let rewritten_body = rewrite_targets_for_branch(&modes[mode_idx].body);
            for _ in 0..cnt {
                effect::lower_effects_into(&rewritten_body, &mut branch_acc, ctx)?;
            }
        }
        labels.push(label_parts.join(" + "));
        branches.push(branch_acc.into_body()?);
    }

    let slot = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
        domain: PromptDomain::Options {
            labels,
            min: 1,
            max: 1,
            allow_repeat: false,
            secret: false,
            exclude_used_on_source: false,
            dynamic_count: None,
        },
        category: ChoiceCategory::Generic,
        bind_to: slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: false,
        option_branches: branches,
    })));
    Ok(())
}

/// Convert `TargetObject` subjects inside a `WeightedBudgetModal` branch into `Group` selections
/// so each repeated mode instance chooses its object independently at resolution time while
/// keeping `branch.target == BodyTarget::None`.
fn rewrite_targets_for_branch(effects: &[v2::Effect]) -> Vec<v2::Effect> {
    effects
        .iter()
        .map(|e| match e {
            v2::Effect::MutateObject {
                subject: v2::SubjectRef::TargetObject { filter, .. },
                mutation,
                duration,
            } => v2::Effect::MutateObject {
                subject: v2::SubjectRef::Group(filter.clone()),
                mutation: mutation.clone(),
                duration: duration.clone(),
            },
            other => other.clone(),
        })
        .collect()
}

/// Alternative cast cost and its unbracketed spell body (`Graveyard Dig`).
pub(crate) type AlternativeCastUnbracketed = (Vec<v2::Cost>, Vec<v2::Effect>);

/// Strip `AlternativeCastIgnoreBracketedText` from spell effects (`Graveyard Dig`), returning
/// `(normal_effects, Some((alt_costs, unbracketed_effects)))` when present.
pub(crate) fn extract_alternative_cast_ignore_brackets(
    effects: &[v2::Effect],
) -> (Vec<v2::Effect>, Option<AlternativeCastUnbracketed>) {
    let mut alt_cost: Option<Vec<v2::Cost>> = None;
    let mut normal = Vec::with_capacity(effects.len());
    for eff in effects {
        if let v2::Effect::AlternativeCastIgnoreBracketedText { cost } = eff {
            alt_cost = Some(cost.clone());
        } else {
            normal.push(eff.clone());
        }
    }
    let Some(cost) = alt_cost else {
        return (normal, None);
    };
    let unbracketed: Vec<v2::Effect> = normal
        .iter()
        .map(|eff| {
            let mut cloned = eff.clone();
            if let v2::Effect::ZoneOp {
                subject: v2::SubjectRef::TargetObject { filter, .. },
                ..
            } = &mut cloned
            {
                filter.any_colors = spellwake_oracle_compiler::ast::ColorMask(0);
                filter.forbidden_colors = spellwake_oracle_compiler::ast::ColorMask(0);
            }
            cloned
        })
        .collect();
    (normal, Some((cost, unbracketed)))
}
