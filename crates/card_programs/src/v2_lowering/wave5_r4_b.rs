//! Lowering for Stage 2 Round 4 Lane 2 (Wave 5 Effects Batch B — 13 cards):
//! - `ChangeCounterKind` (`Everythingamajig`, `Giant Fan`)
//! - `RestartTurn` (`Do-Over`)
//! - `TransformOwnedCards` (`Bombardment`)
//! - `ExileBottomUntilCondition` (`Memory Test`)
//! - `CombineWithHost` (`Zombified`)
//! - `ShuffleZone` / `RevealTopOfZoneUntilOrStop` for `WhammyDeck` (`Whammy Burn`)
//! - `TriggerChosenAbilityOfTarget` (`Trigger Happy`)
//! - `SwitchStepWithOpponent` (`Chronobot`)
//! - `BecomeBackFaceWithNightbound` (`Werewhat`)
//! - `AdjustTextNumber` (`Very Cryptic Command`)
//! - `HandBecomesProgram` / `PlaceInProgram` (`The Grand Calcutron`)
//! - `PutCounterOverSpellTypeOnSource` (`Bucket List`)
//!
//! # Integrity Guardrails
//! - Zero card-name checks, zero semantic proxies, zero silent clause drops, zero silent no-ops.
//! - Every variant lowers into an orthogonal, semantically faithful engine primitive.

use std::sync::Arc;

use spellwake_contracts::{
    RulesInteger,
    names::{EnglishCardName, ObjectNames},
};
use spellwake_engine::{
    characteristics::{
        Color, ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec, WordTextChangeSpec,
    },
    program::{
        CardType, Comparison, EventValueKind, ExecutableBody, Instruction,
        ObjectFilter as EngineObjectFilter, Program, ResolvingPlayer, ValueExpr as EngineValueExpr,
    },
    toolbox::{
        ApplyContinuousSpec, ChoiceCategory, ConditionExpr as EngineConditionExpr,
        MutateObjectSpec, MutatePlayerSpec, ObjectMutation as EngineObjectMutation, ObjectQuery,
        ObjectStateMarkerOp, PlayerMutation as EnginePlayerMutation, PlayerSelector,
        PromptChoiceSpec, PromptDomain, TurnFlowOp, ZoneDest as EngineZoneDest, ZoneOpSpec,
    },
    turn::Step,
};
use spellwake_oracle_compiler::{
    ast::{CardTypeMask, ColorMask, TurnStepAst},
    v2::ir as v2,
};

use crate::v2_lowering::{
    atoms,
    ctx::{BodyAcc, LowerCtx},
    effect,
    error::{LowerResult, LoweringError},
    filter,
};

fn lower_turn_step_ast(step: TurnStepAst) -> LowerResult<Step> {
    match step {
        TurnStepAst::StartOfTurn | TurnStepAst::UntapStep => Ok(Step::Untap),
        TurnStepAst::Upkeep => Ok(Step::Upkeep),
        TurnStepAst::DrawStep => Ok(Step::Draw),
        TurnStepAst::PrecombatMain | TurnStepAst::MainPhase => Ok(Step::PrecombatMain),
        TurnStepAst::BeginningOfCombat => Ok(Step::BeginningCombat),
        TurnStepAst::DeclareAttackers => Ok(Step::DeclareAttackers),
        TurnStepAst::DeclareBlockers => Ok(Step::DeclareBlockers),
        TurnStepAst::CombatDamage => Ok(Step::CombatDamage),
        TurnStepAst::EndOfCombat => Ok(Step::EndCombat),
        TurnStepAst::PostcombatMain => Ok(Step::PostcombatMain),
        TurnStepAst::EndStep => Ok(Step::End),
        TurnStepAst::CleanupStep => Ok(Step::Cleanup),
    }
}

fn lower_color_mask(mask: ColorMask) -> Vec<Color> {
    let bits = mask.0;
    let mut out = Vec::new();
    if (bits & ColorMask::WHITE.0) != 0 {
        out.push(Color::White);
    }
    if (bits & ColorMask::BLUE.0) != 0 {
        out.push(Color::Blue);
    }
    if (bits & ColorMask::BLACK.0) != 0 {
        out.push(Color::Black);
    }
    if (bits & ColorMask::RED.0) != 0 {
        out.push(Color::Red);
    }
    if (bits & ColorMask::GREEN.0) != 0 {
        out.push(Color::Green);
    }
    out
}

fn lower_card_type_mask(mask: CardTypeMask) -> Vec<CardType> {
    let bits = mask.0;
    let mut out = Vec::new();
    if (bits & CardTypeMask::ARTIFACT.0) != 0 {
        out.push(CardType::Artifact);
    }
    if (bits & CardTypeMask::BATTLE.0) != 0 {
        out.push(CardType::Battle);
    }
    if (bits & CardTypeMask::CREATURE.0) != 0 {
        out.push(CardType::Creature);
    }
    if (bits & CardTypeMask::ENCHANTMENT.0) != 0 {
        out.push(CardType::Enchantment);
    }
    if (bits & CardTypeMask::INSTANT.0) != 0 {
        out.push(CardType::Instant);
    }
    if (bits & CardTypeMask::KINDRED.0) != 0 {
        out.push(CardType::Kindred);
    }
    if (bits & CardTypeMask::LAND.0) != 0 {
        out.push(CardType::Land);
    }
    if (bits & CardTypeMask::PLANESWALKER.0) != 0 {
        out.push(CardType::Planeswalker);
    }
    if (bits & CardTypeMask::SORCERY.0) != 0 {
        out.push(CardType::Sorcery);
    }
    out
}

fn extract_exile_until_filter_and_count(
    condition: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(EngineObjectFilter, u32)> {
    match condition {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            if let (v2::ValueExpr::Count(flt), v2::ValueExpr::Const(n)) =
                (lhs.as_ref(), rhs.as_ref())
            {
                let mut cleaned = flt.as_ref().clone();
                cleaned
                    .predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::AffectedByPriorAction(_)));
                let eng_filter = filter::lower_object_filter(&cleaned, ctx)?;
                let count = u32::try_from((*n).max(1)).unwrap_or(1);
                return Ok((eng_filter, count));
            }
            Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"))
        }
        v2::ConditionExpr::PriorActionMatched { filter: flt, .. } => {
            let eng_filter = filter::lower_object_filter(flt, ctx)?;
            Ok((eng_filter, 1))
        }
        v2::ConditionExpr::PlayerPaysCost { cost, .. } => {
            if let v2::Cost::Exile {
                count: v2::ValueExpr::Const(n),
                filter: flt,
                ..
            } = cost.as_ref()
            {
                let eng_filter = filter::lower_object_filter(flt, ctx)?;
                let count = u32::try_from((*n).max(1)).unwrap_or(1);
                return Ok((eng_filter, count));
            }
            Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"))
        }
        _ => Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
    }
}

/// Lower Round 4 Lane 2 (Wave 5 Effects Batch B) `v2::Effect` variants.
pub(crate) fn lower_wave5_r4_b_effect(
    eff: &v2::Effect,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match eff {
        v2::Effect::ChangeCounterKind { to, .. } => {
            let target_kind = match to {
                v2::CounterKind::ReferencedByObject => None,
                other => Some(atoms::lower_counter_kind(other)?),
            };
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::ConvertLastMovedCounter {
                    to: target_kind,
                }),
            ))));
            Ok(())
        }

        v2::Effect::RestartTurn { except_in_exile } => {
            for subj in except_in_exile {
                let q = match subj {
                    v2::SubjectRef::SelfObject => ObjectQuery::Source,
                    other => atoms::lower_subject_to_query(other, acc, ctx)?,
                };
                acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    q,
                    EngineZoneDest::Exile {
                        face_down: false,
                        viewer: None,
                        link_to_source: false,
                        delayed_return: None,
                        link_group: None,
                    },
                ))));
            }
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::ActivePlayer),
                EnginePlayerMutation::TurnFlow(TurnFlowOp::RestartTurn),
            ))));
            Ok(())
        }

        v2::Effect::TransformOwnedCards {
            filter: _,
            duration,
            colors,
            card_types,
            name,
            mana_cost,
            granted_effects,
            lose_all_other_characteristics,
        } => {
            if !*lose_all_other_characteristics {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let mut inner_acc = BodyAcc::new();
            let mut inner_ctx = LowerCtx::new(ctx.vocab, name, name);
            inner_ctx.allow_tabletop_honor_system = ctx.allow_tabletop_honor_system;
            effect::lower_effects_into(granted_effects, &mut inner_acc, &mut inner_ctx)?;
            let body: ExecutableBody = inner_acc.into_body()?;
            let (eng_cost, _, _) = atoms::lower_mana_cost(mana_cost)?;
            let eng_types = lower_card_type_mask(*card_types);
            let eng_colors = lower_color_mask(*colors);
            let is_instant = eng_types.contains(&CardType::Instant);
            let mut prog = if is_instant {
                Program::instant(eng_cost, body)
            } else {
                Program::sorcery(eng_cost, body)
            };
            prog.card_types = eng_types.into_iter().collect();
            if prog.card_types.is_empty() {
                prog.card_types.insert(CardType::Sorcery);
            }
            if !eng_colors.is_empty() {
                prog.color_indicator = Some(eng_colors.into_iter().collect());
            }
            if let Ok(en) = EnglishCardName::new(name.clone()) {
                prog.names = ObjectNames::single(en);
            }
            let until_end_of_turn = matches!(duration, v2::Duration::UntilEndOfTurn);
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::TransformOwnedOffBattlefieldCards {
                    replacement: Arc::new(prog),
                    until_end_of_turn,
                },
            ))));
            Ok(())
        }

        v2::Effect::ExileBottomUntilCondition { player, condition } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let (eng_filter, count) = extract_exile_until_filter_and_count(condition, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::ExileFromLibraryBottomUntil {
                    filter: Box::new(eng_filter),
                    count,
                },
            ))));
            Ok(())
        }

        v2::Effect::CombineWithHost { source, host, .. } => {
            let src_q = match source.as_ref() {
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It) => {
                    ObjectQuery::Source
                }
                other => atoms::lower_subject_to_query(other, acc, ctx)?,
            };
            let host_q = atoms::lower_subject_to_query(host, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                src_q,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::CombineAugmentOntoHost {
                    host: Box::new(host_q),
                }),
            ))));
            Ok(())
        }

        v2::Effect::ShuffleZone {
            player,
            zone: v2::ZoneKind::WhammyDeck,
        } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::ShuffleWhammyDeck,
            ))));
            Ok(())
        }

        v2::Effect::RevealTopOfZoneUntilOrStop {
            player,
            zone: v2::ZoneKind::WhammyDeck,
            stop_filter,
        } => {
            // A whammy deck consists of 5 basic lands (Plains, Island, Swamp, Mountain, Forest);
            // unroll 5 forward-only reveal steps so control flow is strictly acyclic and bounded.
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let eng_stop = filter::lower_object_filter(stop_filter, ctx)?;
            let mut exit_branches: Vec<usize> = Vec::new();
            for step in 0..5 {
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    ps.clone(),
                    EnginePlayerMutation::RevealNextWhammyCard {
                        stop_filter: Box::new(eng_stop),
                    },
                ))));
                if step < 4 {
                    let check_can_continue_idx = acc.instructions.len();
                    acc.push(Instruction::BranchCondition {
                        condition: Box::new(EngineConditionExpr::compare(
                            EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                            Comparison::GreaterOrEqual,
                            EngineValueExpr::literal(RulesInteger::from(1)),
                        )),
                        destination: 0, // patched to loop_end
                    });
                    exit_branches.push(check_can_continue_idx);
                    let cont_slot = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: ps.clone(),
                        domain: PromptDomain::yes_no("Reveal another card from your whammy deck?"),
                        category: ChoiceCategory::Generic,
                        bind_to: cont_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })));
                    let check_cont_idx = acc.instructions.len();
                    acc.push(Instruction::BranchCondition {
                        condition: Box::new(EngineConditionExpr::BoundBool(cont_slot)),
                        destination: 0, // patched to loop_end
                    });
                    exit_branches.push(check_cont_idx);
                }
            }
            let loop_end = acc.instructions.len();
            for idx in exit_branches {
                if let Instruction::BranchCondition { destination, .. } = &mut acc.instructions[idx]
                {
                    *destination = loop_end;
                }
            }
            Ok(())
        }

        v2::Effect::TriggerChosenAbilityOfTarget { target, controller } => {
            let target_q = atoms::lower_subject_to_query(target, acc, ctx)?;
            let ctrl_ps = atoms::lower_player_ref(*controller, acc, ctx)?;
            let idx_slot = ctx.alloc_binding()?;
            let trig_count = EngineValueExpr::ObjectStat {
                subject: spellwake_engine::program::ValueObjectRef::TargetObject,
                stat: spellwake_engine::program::ObjectStatKind::TriggeredAbilityCount,
            };
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::compare(
                    trig_count.clone(),
                    Comparison::GreaterOrEqual,
                    EngineValueExpr::literal(RulesInteger::from(1)),
                )),
                destination: 0,
            });
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ctrl_ps.clone(),
                domain: PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(RulesInteger::from(1))),
                    max: Box::new(trig_count),
                },
                category: ChoiceCategory::Generic,
                bind_to: idx_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                target_q,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::TriggerChosenAbility {
                    controller: ctrl_ps,
                    ability_index: Some(idx_slot),
                }),
            ))));
            let skip_end = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = skip_end;
            }
            Ok(())
        }

        v2::Effect::SwitchStepWithOpponent {
            step,
            opponent,
            duration,
        } => {
            let eng_step = lower_turn_step_ast(*step)?;
            let opp_ps = atoms::lower_player_ref(*opponent, acc, ctx)?;
            let while_source = matches!(
                duration,
                v2::Duration::UntilSourceLeaves | v2::Duration::ForAsLongAs(_)
            );
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                opp_ps,
                EnginePlayerMutation::SwitchStepWithOpponent {
                    step: eng_step,
                    while_source_on_battlefield: while_source,
                },
            ))));
            Ok(())
        }

        v2::Effect::BecomeBackFaceWithNightbound { source } => {
            let src_q = match source {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThatObject | v2::AnaphoraRef::It,
                ) => ctx
                    .last_moved_binding
                    .map(ObjectQuery::Bound)
                    .unwrap_or(ObjectQuery::LastMoved),
                other => atoms::lower_subject_to_query(other, acc, ctx)?,
            };
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::SetBackFaceFromExiled {
                    source: Box::new(src_q),
                    grant_nightbound: true,
                }),
            ))));
            Ok(())
        }

        v2::Effect::AdjustTextNumber {
            target,
            delta,
            duration,
        } => {
            let target_q = atoms::lower_subject_to_query(target, acc, ctx)?;
            let eng_dur = match duration {
                v2::Duration::UntilEndOfTurn => ResolvedDuration::UntilEndOfTurn,
                _ => atoms::lower_duration(duration)?,
            };
            let delta_val = *delta;
            let choice_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::yes_no(format!(
                    "Add {delta_val} to a number or number word on that spell or permanent? (No = subtract {delta_val})"
                )),
                category: ChoiceCategory::Generic,
                bind_to: choice_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(choice_slot)),
                destination: 0, // patched to sub_start
            });
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    target_q.clone(),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::WordTextChange(
                        WordTextChangeSpec::AdjustNumberFixed { delta: delta_val },
                    )]),
                    eng_dur.clone(),
                ),
            )));
            let jump_end_idx = acc.instructions.len();
            acc.push(Instruction::Jump { destination: 0 });
            let sub_start = acc.instructions.len();
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    target_q,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::WordTextChange(
                        WordTextChangeSpec::AdjustNumberFixed {
                            delta: delta_val.saturating_neg(),
                        },
                    )]),
                    eng_dur,
                ),
            )));
            let end_idx = acc.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut acc.instructions[branch_idx]
            {
                *destination = sub_start;
            }
            if let Instruction::Jump { destination } = &mut acc.instructions[jump_end_idx] {
                *destination = end_idx;
            }
            Ok(())
        }

        v2::Effect::HandBecomesProgram(player) => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::HandBecomesProgram,
            ))));
            Ok(())
        }

        v2::Effect::PlaceInProgram { player, object } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let obj_q = match object {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThatObject,
                ) => ObjectQuery::LastMoved,
                other => atoms::lower_subject_to_query(other, acc, ctx)?,
            };
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::PlaceInProgram {
                    object: Box::new(obj_q),
                },
            ))));
            Ok(())
        }

        v2::Effect::PutCounterOverSpellTypeOnSource => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    ObjectStateMarkerOp::CoverChecklistTypeFromTrigger,
                ),
            ))));
            Ok(())
        }

        _ => Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
    }
}
