//! Strictly-typed keyword ability lowering (`v2::KeywordSpec` -> `spellwake-engine::Program`).
//!
//! Zero string parsing, zero regex, zero raw `oracle_text` inspection.
//! Every keyword or keyword parameter not faithfully represented by `spellwake-engine` fails closed
//! with `LoweringError::Unsupported`.

use std::collections::BTreeSet;
use std::num::NonZeroU8;

use spellwake_contracts::names::EnglishCardName;
use spellwake_engine::{
    activated::{
        ActivatedAbility, ActivatedAbilityId, ActivationRestriction, CostExileZone,
        CounterCostDelta, ExtraActivationCost, HandDiscardKeyword, PowerAbility, SourceCost,
    },
    attachment::{AttachAbility, AttachmentKind, EnchantRestriction},
    characteristics::{
        AbilityChange, BlockingRestriction, CastPermissionRule, Color, ControllerSelector,
        HexproofQuality, KeywordAbility, PermanentSelector, PrintedStat, ProtectionClause,
        ProtectionFromQuality, ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec,
        StaticContinuousAbility, StaticDamageKind, StaticDamageOp, StaticDamageRecipient,
        StaticDamageRule, StaticModifierRule, StaticPart, StaticParts, StaticSubtypeOperand,
        StaticTypeChange, SubtypeOperation, SubtypeProtection, TypeOperation,
    },
    combat::BandQuality,
    effects::CounterKind as EngineCounterKind,
    face_down::FaceUpAbility,
    land::EntryTap,
    mana::{HybridAlternative, ManaCost, ManaType},
    program::{
        AdditionalCastCost, AffectedPlayers, AttackTriggerMode, BlockTriggerKind, BodyTarget,
        CardType, CastCopyKeyword, CastEntryKind, CastReduction, CombatTriggerKeyword, Comparison,
        ConditionalCastCost, ControllerFilter, CounterKeyword, DiesTriggerMode, EffectManaYield,
        EndStepCast, EntryCounterAbility, EventValueKind, ExecutableBody, ExileAction, GiftKind,
        GrowthKeyword, Instruction, LibrarySearch, LinkedExileGroup, LookTopKeepDest,
        LookTopRestDest, MiracleCost, MoveSubjectRef, ObjectColorFilter, ObjectFilter,
        ObjectStatKind, PermanentTypeFilter, PlayerRelation, Program, ProgramKind, RepeatLoopSpec,
        ResolutionCondition, ResolvingPlayer, SearchBattlefieldPostEntry, SearchCardMatcher,
        SearchDestination, SearchManaValue, SingleSubtype, SpliceAbility, SpliceQuality,
        SubjectDestination, TokenKeyword, TransferKeyword, TriggerEvent, TriggerFromZone,
        TriggerGrouping, TriggerKeywordEvent, TriggerPlayerScope, TriggerSpec, TriggerZone,
        TriggeredAbility, UpkeepKeyword, ValueExpr as EngineValueExpr, ValueObjectRef,
    },
    token::{
        AttackingDefenderScope, TokenCreation, TokenDefinition, TokenName, TokenRecipients,
        TokenSubtype,
    },
    toolbox::{
        ApplyContinuousSpec, ChoiceCategory, ConditionExpr as EngineConditionExpr, CounterOp,
        DrawCardsSpec, ExecValue, GraveyardSemantics, MutateObjectSpec, MutatePlayerSpec,
        ObjectMutation, ObjectQuery, PlayerSelector, PromptChoiceSpec, QueryZone, StackOpSpec,
        TapStateOp, TokenCopyModification, TokenCopySpec, ZoneController, ZoneDest, ZoneOpSpec,
        ZoneSelection,
    },
    turn::Step,
};
use spellwake_oracle_compiler::ast::{
    CardTypeMask as AstCardTypeMask, ColorArity, ColorMask, CompareOp, ControllerRelation,
    StatKind, SupertypeMask,
};
use spellwake_oracle_compiler::v2::ir as v2;

use crate::v2_lowering::{
    atoms::{
        lower_color_mask, lower_engine_type_mask, lower_keyword_abilities, lower_keyword_ability,
        lower_supertype_mask,
    },
    cost::{
        is_battlefield_only_source_cost, lower_activation_cost_parts, lower_extra_cost_atom,
        lower_v2_fixed_mana_cost, lower_v2_mana_cost, merge_mana_cost,
    },
    ctx::{BodyAcc, LowerCtx},
    error::{LowerResult, LoweringError},
    filter::{lower_object_filter, lower_permanent_selector},
    mutation::lower_player_mutation,
    value::lower_value_expr,
};

/// Lowered layer-6 grants produced by granting one or more `v2::KeywordSpec` values
/// (both static `KeywordAbility` values and triggered/activated/parameterized keywords
/// such as `Crew N`, `Saddle N`, `Afterlife N`, `Prowess`, `Toxic N`, `Ward {M}`, `Exalted`).
/// A granted activated ability carrying optional restriction, extra activation costs,
/// and/or hybrid mana symbols (lowered to `GrantActivatedRestricted`).
#[derive(Debug, Clone)]
pub(crate) struct GrantedRestrictedActivated {
    pub ability: ActivatedAbility,
    pub restriction: Option<ActivationRestriction>,
    pub extra_costs: Vec<ExtraActivationCost>,
    pub hybrid_symbols: Vec<spellwake_engine::mana::HybridSymbol>,
    pub cost_reduction: Option<spellwake_engine::program::ValueExpr>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct GrantedKeywordParts {
    pub ability_change: AbilityChange,
    pub extra_triggers: Vec<TriggeredAbility>,
    pub extra_activated: Vec<(ActivatedAbility, Option<ActivationRestriction>)>,
    pub extra_activated_restricted: Vec<GrantedRestrictedActivated>,
    pub dynamic_protections: Vec<spellwake_engine::characteristics::DynamicProtectionKind>,
}

impl GrantedKeywordParts {
    #[must_use]
    pub(crate) fn has_ability_change(&self) -> bool {
        !self.ability_change.granted_keywords.is_empty()
            || self.ability_change.granted_exalted > 0
            || self.ability_change.granted_toxic.is_some()
            || !self.ability_change.granted_combat_keywords.is_empty()
            || !self.ability_change.granted_triggers.is_empty()
            || self.ability_change.granted_attachment.is_some()
    }
}

fn build_ward_triggered_ability(
    id: spellwake_engine::program::TriggeredAbilityId,
    instructions: Vec<Instruction>,
) -> TriggeredAbility {
    TriggeredAbility {
        id,
        condition: TriggerSpec::new(TriggerEvent::Targeted {
            subject: ObjectFilter::self_object(),
            by_opponent: true,
            source_kind: spellwake_engine::program::TargetSourceKind::Any,
            source_filter: None,
            only_target: false,
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(BodyTarget::None, instructions),
    }
}

/// Build a dynamic Ward trigger (`Ward {X}` where X is a dynamic `ValueExpr`, e.g. Minthara).
pub(crate) fn lower_dynamic_ward_trigger(
    extra_generic: EngineValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> TriggeredAbility {
    build_ward_triggered_ability(
        ctx.alloc_triggered_id(),
        vec![
            Instruction::PromptChoice(Box::new(PromptChoiceSpec::offer_dynamic_mana_payment(
                ResolvingPlayer::UniqueRelatedPlayer,
                ManaCost::free(),
                extra_generic,
                2,
                1,
            ))),
            Instruction::StackOp(Box::new(StackOpSpec::counter_ward_source())),
        ],
    )
}

/// Build a dynamic Echo upkeep trigger (`Echo {X}` where X is a dynamic `ValueExpr`, e.g. Volcano Hellion).
pub(crate) fn lower_dynamic_echo_trigger(
    extra_generic: EngineValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> TriggeredAbility {
    let instructions = vec![
        Instruction::PromptChoice(Box::new(PromptChoiceSpec::offer_dynamic_mana_payment(
            ResolvingPlayer::Controller,
            ManaCost::free(),
            extra_generic,
            2,
            1,
        ))),
        Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
            ObjectQuery::Source,
            spellwake_engine::toolbox::ZoneDest::Graveyard {
                semantics: spellwake_engine::toolbox::GraveyardSemantics::Sacrifice,
            },
        ))),
    ];
    TriggeredAbility {
        id: ctx.alloc_triggered_id(),
        condition: TriggerSpec::upkeep_keyword(UpkeepKeyword::Echo),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(BodyTarget::None, instructions),
    }
}

fn lower_ward_trigger(costs: &[v2::Cost], ctx: &mut LowerCtx<'_>) -> LowerResult<TriggeredAbility> {
    if costs.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:ward-non-mana"));
    }
    let payer = ResolvingPlayer::UniqueRelatedPlayer;
    if let [v2::Cost::Mana(mc)] = costs {
        let (fixed, x_cnt, hybrids, snow) = lower_v2_mana_cost(mc)?;
        if hybrids.is_empty() && snow == 0 {
            if x_cnt == 0 {
                return Ok(TriggeredAbility::ward(ctx.alloc_triggered_id(), fixed));
            }
            let mut extra_generic = EngineValueExpr::EventValue(EventValueKind::ChosenX);
            if x_cnt > 1 {
                extra_generic = EngineValueExpr::Scale {
                    expr: Box::new(extra_generic),
                    factor: i64::from(x_cnt).into(),
                };
            }
            return Ok(build_ward_triggered_ability(
                ctx.alloc_triggered_id(),
                vec![
                    Instruction::PromptChoice(Box::new(
                        PromptChoiceSpec::offer_dynamic_mana_payment(
                            payer,
                            fixed,
                            extra_generic,
                            2,
                            1,
                        ),
                    )),
                    Instruction::StackOp(Box::new(StackOpSpec::counter_ward_source())),
                ],
            ));
        }
        return Err(LoweringError::Unsupported("v2:kw:ward-non-mana"));
    }
    if let [v2::Cost::SkipNextTurn] = costs {
        let paid = ctx.alloc_binding()?;
        return Ok(build_ward_triggered_ability(
            ctx.alloc_triggered_id(),
            vec![
                Instruction::BindEnv {
                    binding: paid,
                    value: Box::new(ExecValue::Bool(false)),
                },
                Instruction::OptionalSequence {
                    chooser: payer,
                    instructions: 2,
                },
                Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::skip_turns(
                    PlayerSelector::Resolving(payer),
                    EngineValueExpr::literal(1),
                ))),
                Instruction::BindEnv {
                    binding: paid,
                    value: Box::new(ExecValue::Bool(true)),
                },
                Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::Not(Box::new(
                        EngineConditionExpr::BoundBool(paid),
                    ))),
                    destination: 6,
                },
                Instruction::StackOp(Box::new(StackOpSpec::counter_ward_source())),
            ],
        ));
    }
    if let [v2::Cost::Waterbend(mc)] = costs {
        let (fixed, x_cnt, hybrids, snow) = lower_v2_mana_cost(mc)?;
        if x_cnt > 0 || !hybrids.is_empty() || snow > 0 {
            return Err(LoweringError::Unsupported("v2:kw:ward-non-mana"));
        }
        let slot = ctx.alloc_binding()?;
        let generic_total = fixed.generic;
        let colored_only = ManaCost {
            generic: 0.into(),
            required: fixed.required,
        };
        let mut artifact_clause = spellwake_engine::program::ObjectClause::artifact().untapped();
        artifact_clause.controller = ControllerFilter::RelatedPlayer;
        let mut creature_clause = spellwake_engine::program::ObjectClause::creature().untapped();
        creature_clause.controller = ControllerFilter::RelatedPlayer;
        let helper_filter = ObjectFilter::any_of(&[artifact_clause, creature_clause])
            .ok_or(LoweringError::Unsupported("v2:kw:ward-non-mana"))?;
        let remaining_generic = EngineValueExpr::Sub(
            Box::new(EngineValueExpr::Literal(generic_total.clone())),
            Box::new(EngineValueExpr::BoundCount {
                binding: slot,
                filter: None,
            }),
        );
        return Ok(build_ward_triggered_ability(
            ctx.alloc_triggered_id(),
            vec![
                Instruction::OptionalSequence {
                    chooser: payer,
                    instructions: 3,
                },
                Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(payer),
                    domain: spellwake_engine::toolbox::PromptDomain::Objects {
                        query: ObjectQuery::ZoneScan {
                            zone: QueryZone::Battlefield,
                            filter: Box::new(helper_filter),
                            slice: spellwake_engine::toolbox::QuerySlice::All,
                        },
                        min: Box::new(EngineValueExpr::literal(0)),
                        max: Box::new(EngineValueExpr::Literal(generic_total)),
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
                })),
                Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Bound(slot),
                    ObjectMutation::TapState(TapStateOp::Set(true)),
                ))),
                Instruction::PromptChoice(Box::new(PromptChoiceSpec::offer_dynamic_mana_payment(
                    payer,
                    colored_only,
                    remaining_generic,
                    5,
                    4,
                ))),
                Instruction::StackOp(Box::new(StackOpSpec::counter_ward_source())),
            ],
        ));
    }

    let mut mana_cost: Option<ManaCost> = None;
    let mut non_mana_costs: Vec<&v2::Cost> = Vec::new();
    for c in costs {
        if let v2::Cost::Mana(mc) = c {
            let fixed = lower_v2_fixed_mana_cost(mc)
                .map_err(|_| LoweringError::Unsupported("v2:kw:ward-non-mana"))?;
            match &mut mana_cost {
                Some(existing) => merge_mana_cost(existing, &fixed),
                None => mana_cost = Some(fixed),
            }
        } else {
            non_mana_costs.push(c);
        }
    }

    if non_mana_costs.is_empty() {
        let mc = mana_cost.ok_or(LoweringError::Unsupported("v2:kw:ward-non-mana"))?;
        return Ok(TriggeredAbility::ward(ctx.alloc_triggered_id(), mc));
    }

    let prev_in_trigger = ctx.in_trigger;
    let prev_has_participant = ctx.trigger_has_participant;
    ctx.in_trigger = true;
    ctx.trigger_has_participant = true;
    let prev_ward_payer_as_you = ctx.ward_payer_as_you;
    ctx.ward_payer_as_you = true;
    let mut cost_acc = BodyAcc::new();
    let mut lower_res: LowerResult<()> = Ok(());
    for c in non_mana_costs {
        let ward_cost = crate::v2_lowering::mutation::rewrite_ward_cost(c);
        if let Err(err) = lower_player_mutation(
            v2::PlayerRef::ThatPlayer,
            &v2::PlayerMutation::PayCost(ward_cost),
            &v2::Duration::Instant,
            &mut cost_acc,
            ctx,
        ) {
            lower_res = Err(err);
            break;
        }
    }
    ctx.ward_payer_as_you = prev_ward_payer_as_you;
    ctx.in_trigger = prev_in_trigger;
    ctx.trigger_has_participant = prev_has_participant;
    lower_res.map_err(|_| LoweringError::Unsupported("v2:kw:ward-non-mana"))?;

    if cost_acc.target_set
        || cost_acc.target != BodyTarget::None
        || cost_acc.instructions.is_empty()
        || cost_acc.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::BranchCondition { .. }
                    | Instruction::Jump { .. }
                    | Instruction::OptionalSequence { .. }
            )
        })
    {
        return Err(LoweringError::Unsupported("v2:kw:ward-non-mana"));
    }
    let mut non_mana_ops = cost_acc.instructions;
    for ins in &mut non_mana_ops {
        if let Instruction::ZoneOp(spec) = ins
            && matches!(
                spec.selection,
                spellwake_engine::toolbox::ZoneSelection::Prompt { .. }
                    | spellwake_engine::toolbox::ZoneSelection::Random { .. }
            )
        {
            spec.require_exact_min = true;
        }
    }

    let instructions = emit_optional_compound_cost_instructions(
        payer,
        mana_cost,
        non_mana_ops,
        Vec::new(),
        vec![Instruction::StackOp(Box::new(
            StackOpSpec::counter_ward_source(),
        ))],
    );

    Ok(build_ward_triggered_ability(
        ctx.alloc_triggered_id(),
        instructions,
    ))
}

/// CR 118.3: Emit an all-or-nothing optional compound cost sequence (used by Ward, Echo,
/// and Recover). Wraps any mana payment and all non-mana cost ops inside one `OptionalSequence`
/// (so `optional_sequence_available` verifies every non-mana cost before offering `Take` or
/// charging mana) and inserts per-step `LastActionSucceeded >= 1` guards between multi-part
/// non-mana ops so an earlier failed step cannot be masked by a later succeeding step.
fn emit_optional_compound_cost_instructions(
    payer: ResolvingPlayer,
    mana_cost: Option<ManaCost>,
    non_mana_ops: Vec<Instruction>,
    on_paid: Vec<Instruction>,
    on_unpaid: Vec<Instruction>,
) -> Vec<Instruction> {
    let k = non_mana_ops.len();
    debug_assert!(k >= 1);
    let has_mana = mana_cost.is_some();
    let seq_len = usize::from(has_mana) + k + k.saturating_sub(1);
    let after_seq = 1 + seq_len;
    let fail_idx = if on_paid.is_empty() {
        after_seq + 1
    } else {
        after_seq + 1 + on_paid.len() + 1
    };
    let end_idx = fail_idx + on_unpaid.len();

    let mut instructions = Vec::with_capacity(end_idx);
    instructions.push(Instruction::OptionalSequence {
        chooser: payer,
        instructions: seq_len,
    });
    if let Some(mc) = mana_cost {
        instructions.push(Instruction::PromptChoice(Box::new(
            PromptChoiceSpec::offer_dynamic_mana_payment(
                payer,
                mc,
                EngineValueExpr::Literal(0.into()),
                2,
                fail_idx,
            ),
        )));
    }
    for (i, op) in non_mana_ops.into_iter().enumerate() {
        instructions.push(op);
        if i + 1 < k {
            instructions.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Resolution(Box::new(
                    ResolutionCondition {
                        left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                        comparison: Comparison::GreaterOrEqual,
                        right: EngineValueExpr::Literal(1.into()),
                    },
                ))),
                destination: fail_idx,
            });
        }
    }
    debug_assert_eq!(instructions.len(), after_seq);
    if on_paid.is_empty() {
        instructions.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::Resolution(Box::new(
                ResolutionCondition {
                    left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                    comparison: Comparison::Less,
                    right: EngineValueExpr::Literal(1.into()),
                },
            ))),
            destination: end_idx,
        });
    } else {
        instructions.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::Resolution(Box::new(
                ResolutionCondition {
                    left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::Literal(1.into()),
                },
            ))),
            destination: fail_idx,
        });
        instructions.extend(on_paid);
        instructions.push(Instruction::Jump {
            destination: end_idx,
        });
    }
    debug_assert_eq!(instructions.len(), fail_idx);
    instructions.extend(on_unpaid);
    debug_assert_eq!(instructions.len(), end_idx);
    instructions
}

fn lower_non_mana_echo_trigger(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<TriggeredAbility> {
    if costs.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:echo-cost"));
    }
    let mut mana_cost: Option<ManaCost> = None;
    let mut non_mana_costs: Vec<&v2::Cost> = Vec::new();
    for c in costs {
        if let v2::Cost::Mana(mc) = c {
            let fixed = lower_v2_fixed_mana_cost(mc)
                .map_err(|_| LoweringError::Unsupported("v2:kw:echo-cost"))?;
            match &mut mana_cost {
                Some(existing) => merge_mana_cost(existing, &fixed),
                None => mana_cost = Some(fixed),
            }
        } else {
            non_mana_costs.push(c);
        }
    }
    if non_mana_costs.is_empty() {
        let mc = mana_cost.ok_or(LoweringError::Unsupported("v2:kw:echo-cost"))?;
        return Ok(UpkeepKeyword::Echo.ability(ctx.alloc_triggered_id(), mc));
    }
    let mut cost_acc = BodyAcc::new();
    for c in non_mana_costs {
        lower_player_mutation(
            v2::PlayerRef::You,
            &v2::PlayerMutation::PayCost(c.clone()),
            &v2::Duration::Instant,
            &mut cost_acc,
            ctx,
        )
        .map_err(|_| LoweringError::Unsupported("v2:kw:echo-cost"))?;
    }
    if cost_acc.target_set
        || cost_acc.target != BodyTarget::None
        || cost_acc.instructions.is_empty()
        || cost_acc.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::BranchCondition { .. }
                    | Instruction::Jump { .. }
                    | Instruction::OptionalSequence { .. }
            )
        })
    {
        return Err(LoweringError::Unsupported("v2:kw:echo-cost"));
    }
    let mut non_mana_ops = cost_acc.instructions;
    for ins in &mut non_mana_ops {
        if let Instruction::ZoneOp(spec) = ins
            && matches!(
                spec.selection,
                spellwake_engine::toolbox::ZoneSelection::Prompt { .. }
                    | spellwake_engine::toolbox::ZoneSelection::Random { .. }
            )
        {
            spec.require_exact_min = true;
        }
    }
    let instructions = emit_optional_compound_cost_instructions(
        ResolvingPlayer::Controller,
        mana_cost,
        non_mana_ops,
        Vec::new(),
        vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
            ObjectQuery::Source,
            spellwake_engine::toolbox::ZoneDest::Graveyard {
                semantics: spellwake_engine::toolbox::GraveyardSemantics::Sacrifice,
            },
        )))],
    );
    Ok(TriggeredAbility {
        id: ctx.alloc_triggered_id(),
        condition: TriggerSpec::upkeep_keyword(UpkeepKeyword::Echo),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(BodyTarget::None, instructions),
    })
}

fn lower_recover_trigger(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<TriggeredAbility> {
    if costs.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:recover-cost"));
    }
    let mut mana_cost: Option<ManaCost> = None;
    let mut non_mana_costs: Vec<&v2::Cost> = Vec::new();
    for c in costs {
        if let v2::Cost::Mana(mc) = c {
            let fixed = lower_v2_fixed_mana_cost(mc)
                .map_err(|_| LoweringError::Unsupported("v2:kw:recover-cost"))?;
            match &mut mana_cost {
                Some(existing) => merge_mana_cost(existing, &fixed),
                None => mana_cost = Some(fixed),
            }
        } else {
            non_mana_costs.push(c);
        }
    }

    let condition = TriggerSpec {
        event: TriggerEvent::Dies {
            subject: ObjectFilter::creature().owned(),
            mode: DiesTriggerMode::Creature,
        },
        zone: TriggerZone::Graveyard,
        intervening_if: None,
        recheck_on_resolution: false,
    };

    if non_mana_costs.is_empty() {
        let mana = mana_cost.ok_or(LoweringError::Unsupported("v2:kw:recover-cost"))?;
        return Ok(TriggeredAbility {
            id: ctx.alloc_triggered_id(),
            condition,
            grouping: TriggerGrouping::EachOccurrence,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::PromptChoice(Box::new(
                        PromptChoiceSpec::offer_dynamic_mana_payment(
                            ResolvingPlayer::Controller,
                            mana,
                            EngineValueExpr::Literal(0.into()),
                            1,
                            3,
                        ),
                    )),
                    Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                        ObjectQuery::Source,
                        ZoneDest::Hand,
                    ))),
                    Instruction::Jump { destination: 4 },
                    Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                        ObjectQuery::Source,
                        ZoneDest::exile(),
                    ))),
                ],
            ),
        });
    }

    let mut cost_acc = BodyAcc::new();
    for c in non_mana_costs {
        lower_player_mutation(
            v2::PlayerRef::You,
            &v2::PlayerMutation::PayCost(c.clone()),
            &v2::Duration::Instant,
            &mut cost_acc,
            ctx,
        )
        .map_err(|_| LoweringError::Unsupported("v2:kw:recover-cost"))?;
    }
    if cost_acc.target_set
        || cost_acc.target != BodyTarget::None
        || cost_acc.instructions.is_empty()
        || cost_acc.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::BranchCondition { .. }
                    | Instruction::Jump { .. }
                    | Instruction::OptionalSequence { .. }
            )
        })
    {
        return Err(LoweringError::Unsupported("v2:kw:recover-cost"));
    }
    let mut non_mana_ops = cost_acc.instructions;
    for ins in &mut non_mana_ops {
        if let Instruction::ZoneOp(spec) = ins
            && matches!(
                spec.selection,
                spellwake_engine::toolbox::ZoneSelection::Prompt { .. }
                    | spellwake_engine::toolbox::ZoneSelection::Random { .. }
            )
        {
            spec.require_exact_min = true;
        }
    }
    let instructions = emit_optional_compound_cost_instructions(
        ResolvingPlayer::Controller,
        mana_cost,
        non_mana_ops,
        vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
            ObjectQuery::Source,
            ZoneDest::Hand,
        )))],
        vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
            ObjectQuery::Source,
            ZoneDest::exile(),
        )))],
    );
    Ok(TriggeredAbility {
        id: ctx.alloc_triggered_id(),
        condition,
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(BodyTarget::None, instructions),
    })
}

fn scale_cost_by_age_counters(cost: &v2::Cost) -> Option<v2::Cost> {
    let age_count = || {
        Box::new(v2::ValueExpr::CounterCount {
            subject: Box::new(v2::SubjectRef::SelfObject),
            kind: v2::CounterKind::Named("age".to_string()),
        })
    };
    let scale_val = |v: &v2::ValueExpr| -> Option<v2::ValueExpr> {
        if matches!(v, v2::ValueExpr::Var(_)) {
            return None;
        }
        Some(v2::ValueExpr::Mul(Box::new(v.clone()), age_count()))
    };
    match cost {
        v2::Cost::PayLife(amt) => Some(v2::Cost::PayLife(scale_val(amt)?)),
        v2::Cost::PayEnergy(amt) => Some(v2::Cost::PayEnergy(scale_val(amt)?)),
        v2::Cost::Mill(amt) => Some(v2::Cost::Mill(scale_val(amt)?)),
        v2::Cost::Sacrifice { count, filter } => Some(v2::Cost::Sacrifice {
            count: scale_val(count)?,
            filter: filter.clone(),
        }),
        v2::Cost::Discard {
            count,
            filter,
            random,
        } => Some(v2::Cost::Discard {
            count: scale_val(count)?,
            filter: filter.clone(),
            random: *random,
        }),
        v2::Cost::ExileTop { zone, count } => Some(v2::Cost::ExileTop {
            zone: *zone,
            count: scale_val(count)?,
        }),
        v2::Cost::Exile {
            count,
            filter,
            from,
        } => Some(v2::Cost::Exile {
            count: scale_val(count)?,
            filter: filter.clone(),
            from: from.clone(),
        }),
        v2::Cost::PutCounters {
            kind,
            count,
            subject,
        } => Some(v2::Cost::PutCounters {
            kind: kind.clone(),
            count: scale_val(count)?,
            subject: subject.clone(),
        }),
        v2::Cost::RemoveCounters {
            kind,
            count,
            subject,
            all: false,
        } => Some(v2::Cost::RemoveCounters {
            kind: kind.clone(),
            count: scale_val(count)?,
            subject: subject.clone(),
            all: false,
        }),
        v2::Cost::Mana(mc)
            if !mc.symbols.is_empty()
                && mc.symbols.iter().all(|s| matches!(s, v2::ManaSymbol::Snow)) =>
        {
            Some(v2::Cost::ScaledMana {
                base: mc.clone(),
                scale: *age_count(),
            })
        }
        _ => None,
    }
}

fn lower_cumulative_upkeep_repeated_trigger(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<TriggeredAbility> {
    if costs.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:cum-upkeep-non-mana"));
    }
    let paid_all = ctx.alloc_binding()?;
    let prev_in_trigger = ctx.in_trigger;
    let prev_self = ctx.self_antecedent;
    let prev_ok = ctx.last_succeeded_binding;
    let prev_moved = ctx.last_moved_binding;
    let prev_unchosen = ctx.last_unchosen_binding;
    ctx.in_trigger = true;
    ctx.self_antecedent = true;

    let age_count_expr = crate::v2_lowering::value::lower_value_expr(
        &v2::ValueExpr::CounterCount {
            subject: Box::new(v2::SubjectRef::SelfObject),
            kind: v2::CounterKind::Named("age".to_string()),
        },
        ctx,
    );

    let mut iter_acc = BodyAcc::new();
    let mut abort_jumps: Vec<usize> = Vec::new();
    let mut lower_res: LowerResult<()> = Ok(());
    for cost in costs {
        let step_prev_ok = ctx.last_succeeded_binding;
        if let Err(err) = lower_player_mutation(
            v2::PlayerRef::You,
            &v2::PlayerMutation::PayCost(cost.clone()),
            &v2::Duration::Instant,
            &mut iter_acc,
            ctx,
        ) {
            lower_res = Err(err);
            break;
        }
        let step_ok = ctx.last_succeeded_binding;
        if step_ok != step_prev_ok
            && let Some(sub_ok) = step_ok
        {
            abort_jumps.push(iter_acc.instructions.len());
            iter_acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(sub_ok)),
                destination: 0,
            });
        } else {
            abort_jumps.push(iter_acc.instructions.len());
            iter_acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Resolution(Box::new(
                    ResolutionCondition {
                        left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                        comparison: Comparison::GreaterOrEqual,
                        right: EngineValueExpr::literal(1),
                    },
                ))),
                destination: 0,
            });
        }
    }
    ctx.in_trigger = prev_in_trigger;
    ctx.self_antecedent = prev_self;
    ctx.last_succeeded_binding = prev_ok;
    ctx.last_moved_binding = prev_moved;
    ctx.last_unchosen_binding = prev_unchosen;

    let age_count =
        age_count_expr.map_err(|_| LoweringError::Unsupported("v2:kw:cum-upkeep-non-mana"))?;
    lower_res.map_err(|_| LoweringError::Unsupported("v2:kw:cum-upkeep-non-mana"))?;

    if iter_acc.target_set
        || iter_acc.target != BodyTarget::None
        || iter_acc.instructions.is_empty()
    {
        return Err(LoweringError::Unsupported("v2:kw:cum-upkeep-non-mana"));
    }

    iter_acc.push(Instruction::BindEnv {
        binding: paid_all,
        value: Box::new(ExecValue::Bool(true)),
    });
    let end_of_iter = iter_acc.instructions.len();
    for jump_idx in abort_jumps {
        if let Instruction::BranchCondition { destination, .. } =
            &mut iter_acc.instructions[jump_idx]
        {
            *destination = end_of_iter;
        }
    }

    let mut instructions = Vec::with_capacity(5);
    instructions.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
        ObjectQuery::Source,
        ObjectMutation::Counters(CounterOp::Add {
            kind: EngineCounterKind::Age,
            amount: EngineValueExpr::literal(1),
        }),
    ))));
    instructions.push(Instruction::BindEnv {
        binding: paid_all,
        value: Box::new(ExecValue::Bool(true)),
    });
    instructions.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
        body: ExecutableBody::new(BodyTarget::None, iter_acc.instructions),
        count: Some(age_count),
        continue_if: Some(EngineConditionExpr::BoundBool(paid_all)),
        check_before_first: false,
        optional_repeat_by: None,
        reset_continue_slot: Some(paid_all),
        player_rebind: None,
        max_iterations: 256,
        completed_iterations: 0,
    })));
    let branch_idx = instructions.len();
    instructions.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::Not(Box::new(
            EngineConditionExpr::BoundBool(paid_all),
        ))),
        destination: branch_idx + 4,
    });
    instructions.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
        PlayerSelector::Resolving(ResolvingPlayer::Controller),
        spellwake_engine::toolbox::PlayerMutation::KeywordAction(
            spellwake_engine::toolbox::PlayerKeywordAction::EmitKeywordCostOutcome {
                keyword: spellwake_engine::program::KeywordCostKind::CumulativeUpkeep,
                paid: false,
            },
        ),
    ))));
    instructions.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
        ObjectQuery::Source,
        ZoneDest::Graveyard {
            semantics: GraveyardSemantics::Sacrifice,
        },
    ))));
    instructions.push(Instruction::Jump {
        destination: branch_idx + 5,
    });
    instructions.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
        PlayerSelector::Resolving(ResolvingPlayer::Controller),
        spellwake_engine::toolbox::PlayerMutation::KeywordAction(
            spellwake_engine::toolbox::PlayerKeywordAction::EmitKeywordCostOutcome {
                keyword: spellwake_engine::program::KeywordCostKind::CumulativeUpkeep,
                paid: true,
            },
        ),
    ))));

    Ok(TriggeredAbility {
        id: ctx.alloc_triggered_id(),
        condition: TriggerSpec::upkeep_keyword(UpkeepKeyword::CumulativeUpkeep),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(BodyTarget::None, instructions),
    })
}

fn lower_cumulative_upkeep_trigger(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<TriggeredAbility> {
    if let Ok(mana) = extract_fixed_mana_from_costs(costs, "v2:kw:cum-upkeep-non-mana") {
        return Ok(UpkeepKeyword::CumulativeUpkeep.ability(ctx.alloc_triggered_id(), mana));
    }
    let Some(scaled) = (match costs {
        [single] => scale_cost_by_age_counters(single),
        _ => None,
    }) else {
        return lower_cumulative_upkeep_repeated_trigger(costs, ctx);
    };

    let prev_in_trigger = ctx.in_trigger;
    let prev_self = ctx.self_antecedent;
    ctx.in_trigger = true;
    ctx.self_antecedent = true;
    let mut cost_acc = BodyAcc::new();
    let lower_res = lower_player_mutation(
        v2::PlayerRef::You,
        &v2::PlayerMutation::PayCost(scaled),
        &v2::Duration::Instant,
        &mut cost_acc,
        ctx,
    );
    ctx.in_trigger = prev_in_trigger;
    ctx.self_antecedent = prev_self;
    lower_res.map_err(|_| LoweringError::Unsupported("v2:kw:cum-upkeep-non-mana"))?;

    if cost_acc.target_set
        || cost_acc.target != BodyTarget::None
        || cost_acc.instructions.is_empty()
        || cost_acc.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::BranchCondition { .. }
                    | Instruction::Jump { .. }
                    | Instruction::OptionalSequence { .. }
            )
        })
    {
        return Err(LoweringError::Unsupported("v2:kw:cum-upkeep-non-mana"));
    }

    let cost_ops = if let [
        Instruction::BindEnv { .. },
        Instruction::PromptChoice(spec),
        Instruction::BindEnv { .. },
    ] = cost_acc.instructions.as_slice()
        && let spellwake_engine::toolbox::PromptDomain::SnowManaPayment { amount, .. } =
            &spec.domain
    {
        vec![Instruction::PromptChoice(Box::new(
            spellwake_engine::toolbox::PromptChoiceSpec::pay_snow_mana(
                ResolvingPlayer::Controller,
                (**amount).clone(),
                3,
                3,
            ),
        ))]
    } else {
        cost_acc.instructions
    };
    let mut instructions = Vec::with_capacity(cost_ops.len() + 4);
    instructions.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
        ObjectQuery::Source,
        ObjectMutation::Counters(CounterOp::Add {
            kind: EngineCounterKind::Age,
            amount: EngineValueExpr::literal(1),
        }),
    ))));
    instructions.push(Instruction::OptionalSequence {
        chooser: ResolvingPlayer::Controller,
        instructions: cost_ops.len(),
    });
    instructions.extend(cost_ops);
    let branch_idx = instructions.len();
    instructions.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::Resolution(Box::new(
            ResolutionCondition {
                left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                comparison: Comparison::Less,
                right: EngineValueExpr::Literal(1.into()),
            },
        ))),
        destination: branch_idx + 4,
    });
    instructions.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
        PlayerSelector::Resolving(ResolvingPlayer::Controller),
        spellwake_engine::toolbox::PlayerMutation::KeywordAction(
            spellwake_engine::toolbox::PlayerKeywordAction::EmitKeywordCostOutcome {
                keyword: spellwake_engine::program::KeywordCostKind::CumulativeUpkeep,
                paid: false,
            },
        ),
    ))));
    instructions.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
        ObjectQuery::Source,
        ZoneDest::Graveyard {
            semantics: GraveyardSemantics::Sacrifice,
        },
    ))));
    instructions.push(Instruction::Jump {
        destination: branch_idx + 5,
    });
    instructions.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
        PlayerSelector::Resolving(ResolvingPlayer::Controller),
        spellwake_engine::toolbox::PlayerMutation::KeywordAction(
            spellwake_engine::toolbox::PlayerKeywordAction::EmitKeywordCostOutcome {
                keyword: spellwake_engine::program::KeywordCostKind::CumulativeUpkeep,
                paid: true,
            },
        ),
    ))));

    Ok(TriggeredAbility {
        id: ctx.alloc_triggered_id(),
        condition: TriggerSpec::upkeep_keyword(UpkeepKeyword::CumulativeUpkeep),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(BodyTarget::None, instructions),
    })
}

/// Lower a list of granted `v2::KeywordSpec` entries into layer-6 [`GrantedKeywordParts`].
///
/// Supports static keywords as well as triggered/activated/parameterized keywords faithfully
/// representable through `AbilityChange`, `GrantTrigger`, and `GrantActivated`.
pub(crate) fn lower_granted_keywords(
    keywords: &[v2::KeywordSpec],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<GrantedKeywordParts> {
    let mut out = GrantedKeywordParts::default();
    for kw in keywords {
        if let Ok(kas) = lower_keyword_abilities(kw, ctx) {
            let mut needs_extra_dispatch = false;
            for ka in kas {
                out.ability_change.granted_keywords.insert(ka);
                if ka == KeywordAbility::Decayed {
                    out.ability_change
                        .granted_combat_keywords
                        .push(CombatTriggerKeyword::Decayed);
                } else if ka == KeywordAbility::Flanking {
                    out.ability_change
                        .granted_combat_keywords
                        .push(CombatTriggerKeyword::Flanking);
                } else if ka == KeywordAbility::Ingest {
                    out.ability_change
                        .granted_combat_keywords
                        .push(CombatTriggerKeyword::Ingest);
                } else if matches!(ka, KeywordAbility::Myriad | KeywordAbility::Dethrone) {
                    needs_extra_dispatch = true;
                }
            }
            if !needs_extra_dispatch {
                continue;
            }
        }
        match (kw.kind, &kw.param) {
            (v2::KeywordKind::Enchant, param) => {
                let restriction = lower_enchant_param(param, ctx)?;
                out.ability_change.granted_attachment = Some(AttachmentKind::Aura(restriction));
            }
            (v2::KeywordKind::Protection, Some(param)) => {
                if let v2::KeywordParam::Filter(flt) = param
                    && let Some(dyn_prot) = try_lower_dynamic_protection_filter(flt, ctx)
                {
                    out.dynamic_protections.push(dyn_prot);
                } else {
                    let quals = lower_protection_param(param, ctx)?;
                    out.ability_change.granted_keywords.extend(quals);
                }
            }
            (v2::KeywordKind::Hexproof, Some(param)) => {
                let quals = lower_hexproof_from_param(param, ctx)?;
                for q in quals {
                    out.ability_change
                        .granted_keywords
                        .insert(KeywordAbility::HexproofFrom(q));
                }
            }
            (
                v2::KeywordKind::Banding | v2::KeywordKind::BandsWithOther,
                Some(v2::KeywordParam::Filter(flt)),
            ) => {
                let quality = lower_bands_with_other_filter(flt, ctx)?;
                out.ability_change
                    .granted_keywords
                    .insert(KeywordAbility::BandsWithOther(quality));
            }
            (v2::KeywordKind::Landwalk, Some(v2::KeywordParam::Filter(flt))) => {
                let lw = lower_landwalk_filter(flt)?;
                out.ability_change.granted_keywords.insert(lw);
            }
            (v2::KeywordKind::Exalted, None) => {
                out.ability_change.granted_exalted =
                    out.ability_change.granted_exalted.saturating_add(1);
            }
            (v2::KeywordKind::Toxic, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                let add = spellwake_contracts::RulesInteger::from(i64::from(*n));
                out.ability_change.granted_toxic = Some(match &out.ability_change.granted_toxic {
                    Some(prev) => prev.plus(&add),
                    None => add,
                });
            }
            (v2::KeywordKind::Prowess, None) => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Prowess);
            }
            (v2::KeywordKind::Flanking, None) => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Flanking);
            }
            (v2::KeywordKind::BattleCry, None) => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::BattleCry);
            }
            (v2::KeywordKind::Melee, None) => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Melee);
            }
            (v2::KeywordKind::DoubleTeam, None) => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::DoubleTeam);
            }
            (v2::KeywordKind::Dethrone, None) => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Dethrone);
            }
            (v2::KeywordKind::Training, None) => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Training);
            }
            (v2::KeywordKind::Ingest, None) => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Ingest);
            }
            (v2::KeywordKind::Afflict, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Afflict(i64::from(*n).into()));
            }
            (v2::KeywordKind::Bushido, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Bushido(i64::from(*n).into()));
            }
            (v2::KeywordKind::Bushido, Some(v2::KeywordParam::VariableXBound(expr))) => {
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let x_res = lower_value_expr(expr, ctx);
                ctx.self_antecedent = prev_self;
                let x_expr = x_res?;
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::blocks_or_blocked(
                        ObjectFilter::self_object(),
                        BlockTriggerKind::BlocksOrBecomesBlocked,
                    ),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::ApplyContinuous(Box::new(
                            ApplyContinuousSpec::dynamic_boost(
                                ObjectQuery::Source,
                                x_expr.clone(),
                                x_expr,
                                BTreeSet::new(),
                                BTreeSet::new(),
                                ResolvedDuration::UntilEndOfTurn,
                            ),
                        ))],
                    ),
                });
            }
            (v2::KeywordKind::Frenzy, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Frenzy(i64::from(*n).into()));
            }
            (v2::KeywordKind::Mobilize, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Mobilize(i64::from(*n).into()));
            }
            (v2::KeywordKind::Mobilize, Some(v2::KeywordParam::VariableXBound(expr))) => {
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let x_res = lower_value_expr(expr, ctx);
                ctx.self_antecedent = prev_self;
                let x_expr = x_res?;
                let warrior = ctx
                    .lookup_creature_type("Warrior")
                    .ok_or(LoweringError::Unsupported("v2:kw:mobilize-vocab"))?;
                let mut tok_prog =
                    Program::creature(None, 1.into(), 1.into(), BTreeSet::from([warrior]));
                tok_prog.effect_defined_colors = Some(BTreeSet::from([Color::Red]));
                let definition = TokenDefinition::new(
                    tok_prog,
                    TokenName::Default {
                        ordered_subtypes: vec![TokenSubtype::Creature(warrior)],
                    },
                    ctx.vocab,
                )
                .map_err(|_| LoweringError::Unsupported("v2:kw:mobilize-token"))?;
                let creation = TokenCreation {
                    enters_tapped: true,
                    definition,
                    amount: x_expr,
                    base_size: None,
                    recipients: TokenRecipients::Controller,
                    attacking_defender: Some(AttackingDefenderScope::AnyLegal),
                };
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::self_attacks(),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![
                            Instruction::CreateTokens {
                                creations: vec![creation],
                            },
                            Instruction::ScheduleDelayedStepTrigger {
                                step: spellwake_engine::turn::StepTarget::Exact(Step::End),
                                own_step_only: false,
                                step_owner: None,
                                skip_current_turn: false,
                                expires_end_of_turn: false,
                                body: Box::new(ExecutableBody::new(
                                    BodyTarget::None,
                                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                                        ObjectQuery::CreatedTokens,
                                        ZoneDest::Graveyard {
                                            semantics: GraveyardSemantics::Sacrifice,
                                        },
                                    )))],
                                )),
                            },
                        ],
                    ),
                });
            }
            (v2::KeywordKind::Poisonous, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Poisonous(i64::from(*n).into()));
            }
            (v2::KeywordKind::Rampage, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Rampage(i64::from(*n).into()));
            }
            (v2::KeywordKind::Renown, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.ability_change
                    .granted_combat_keywords
                    .push(CombatTriggerKeyword::Renown(i64::from(*n).into()));
            }
            (v2::KeywordKind::Afterlife, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                let ab = TokenKeyword::Afterlife
                    .ability(ctx.alloc_triggered_id(), i64::from(*n).into(), ctx.vocab)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:afterlife-vocab"))?;
                out.extra_triggers.push(ab);
            }
            (v2::KeywordKind::Fabricate, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                let ab = TokenKeyword::Fabricate
                    .ability(ctx.alloc_triggered_id(), i64::from(*n).into(), ctx.vocab)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:fabricate-vocab"))?;
                out.extra_triggers.push(ab);
            }
            (v2::KeywordKind::Ward, Some(v2::KeywordParam::Cost(costs))) => {
                out.extra_triggers.push(lower_ward_trigger(costs, ctx)?);
            }
            (v2::KeywordKind::Annihilator, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.extra_triggers.push(TriggeredAbility::annihilator(
                    ctx.alloc_triggered_id(),
                    i64::from(*n).into(),
                ));
            }
            (v2::KeywordKind::Annihilator, Some(v2::KeywordParam::VariableXBound(expr))) => {
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let x_res = lower_value_expr(expr, ctx);
                ctx.self_antecedent = prev_self;
                let x_expr = x_res?;
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::attacks(
                        ObjectFilter::self_object(),
                        AttackTriggerMode::Individual {
                            capture_defender: true,
                        },
                    ),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::sacrifice(
                            AffectedPlayers::One(ResolvingPlayer::UniqueRelatedPlayer),
                            x_expr,
                            PermanentTypeFilter {
                                any_types: BTreeSet::new(),
                                required_types: BTreeSet::new(),
                                forbidden_types: BTreeSet::new(),
                                object_filter: None,
                            },
                        )))],
                    ),
                });
            }
            (v2::KeywordKind::Vanishing, None) => {
                out.extra_triggers
                    .push(CounterKeyword::Vanishing(None).ability(ctx.alloc_triggered_id()));
                out.extra_triggers
                    .push(CounterKeyword::VanishingLastCounter.ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Vanishing, Some(v2::KeywordParam::Number(n))) => {
                out.extra_triggers.push(
                    CounterKeyword::Vanishing(Some(u32::from(*n)))
                        .ability(ctx.alloc_triggered_id()),
                );
                out.extra_triggers
                    .push(CounterKeyword::VanishingLastCounter.ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Fading, Some(v2::KeywordParam::Number(n))) => {
                out.extra_triggers
                    .push(CounterKeyword::Fading(u32::from(*n)).ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Modular, Some(v2::KeywordParam::Number(0))) => {
                out.extra_triggers
                    .push(TransferKeyword::Modular(0).ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Cascade, None) => {
                out.extra_triggers
                    .push(TriggeredAbility::cascade(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Storm, None) => {
                out.extra_triggers.push(TriggeredAbility::spell_copies(
                    ctx.alloc_triggered_id(),
                    CastCopyKeyword::Storm,
                ));
            }
            (v2::KeywordKind::Gravestorm, None) => {
                out.extra_triggers.push(TriggeredAbility::spell_copies(
                    ctx.alloc_triggered_id(),
                    CastCopyKeyword::Gravestorm,
                ));
            }
            (v2::KeywordKind::Demonstrate, None) => {
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::self_cast(),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::demonstrate(),
                        ))],
                    ),
                });
            }
            (v2::KeywordKind::Ripple, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                let count = u8::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:ripple-param"))?;
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::self_cast(),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::ripple(count),
                        ))],
                    ),
                });
            }
            (v2::KeywordKind::Recover, Some(v2::KeywordParam::Cost(costs))) => {
                out.extra_triggers.push(lower_recover_trigger(costs, ctx)?);
            }
            (v2::KeywordKind::Extort, None) => {
                out.extra_triggers
                    .push(TriggeredAbility::extort(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Undying, None) => {
                out.extra_triggers
                    .push(CounterKeyword::Undying.ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Persist, None) => {
                out.extra_triggers
                    .push(CounterKeyword::Persist.ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Evolve, None) => {
                out.extra_triggers
                    .push(GrowthKeyword::Evolve.ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Mentor, None) => {
                out.extra_triggers
                    .push(GrowthKeyword::Mentor.ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Increment, None) => {
                out.extra_triggers
                    .push(GrowthKeyword::Increment.ability(ctx.alloc_triggered_id()));
            }
            (v2::KeywordKind::Soulshift, Some(v2::KeywordParam::Number(n))) => {
                out.extra_triggers.push(
                    TransferKeyword::Soulshift(u32::from(*n)).ability(ctx.alloc_triggered_id()),
                );
            }
            (v2::KeywordKind::Myriad, None) => {
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::attacks(
                        ObjectFilter::self_object(),
                        AttackTriggerMode::Individual {
                            capture_defender: true,
                        },
                    ),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![
                            Instruction::MutateObject(Box::new(MutateObjectSpec::myriad())),
                            Instruction::ScheduleDelayedStepTrigger {
                                step: spellwake_engine::turn::StepTarget::Exact(Step::EndCombat),
                                own_step_only: false,
                                step_owner: None,
                                skip_current_turn: false,
                                expires_end_of_turn: false,
                                body: Box::new(ExecutableBody::new(
                                    BodyTarget::None,
                                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                                        ObjectQuery::CreatedTokens,
                                        ZoneDest::exile(),
                                    )))],
                                )),
                            },
                        ],
                    ),
                });
            }
            (v2::KeywordKind::Enlist, None) => {
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::self_attacks(),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutateObject(Box::new(
                            MutateObjectSpec::enlist(),
                        ))],
                    ),
                });
            }
            (v2::KeywordKind::Provoke, None) => {
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::attacks(
                        ObjectFilter::self_object(),
                        AttackTriggerMode::Individual {
                            capture_defender: true,
                        },
                    ),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::filtered_permanent(ObjectFilter::creature().opposing()),
                        vec![
                            Instruction::OptionalSequence {
                                chooser: ResolvingPlayer::Controller,
                                instructions: 1,
                            },
                            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                                ObjectQuery::Targets,
                                ObjectMutation::TapState(TapStateOp::Set(false)),
                            ))),
                            Instruction::ApplyContinuous(Box::new(
                                ApplyContinuousSpec::resolved_parts(
                                    ObjectQuery::Targets,
                                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                                        BlockingRestriction::MustBlockSource,
                                    )]),
                                    ResolvedDuration::UntilEndOfTurn,
                                ),
                            )),
                        ],
                    ),
                });
            }
            (v2::KeywordKind::Exploit, None) => {
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::self_enters(),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![
                            Instruction::OptionalSequence {
                                chooser: ResolvingPlayer::Controller,
                                instructions: 1,
                            },
                            Instruction::ZoneOp(Box::new(ZoneOpSpec::sacrifice(
                                AffectedPlayers::One(ResolvingPlayer::Controller),
                                EngineValueExpr::literal(1),
                                PermanentTypeFilter {
                                    any_types: BTreeSet::new(),
                                    required_types: BTreeSet::from([CardType::Creature]),
                                    forbidden_types: BTreeSet::new(),
                                    object_filter: None,
                                },
                            ))),
                        ],
                    ),
                });
            }
            (v2::KeywordKind::Firebending, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::attacks(
                        ObjectFilter::self_object(),
                        AttackTriggerMode::Individual {
                            capture_defender: false,
                        },
                    ),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::add_mana(
                                ResolvingPlayer::Controller,
                                EffectManaYield::RetainedUntilEndOfCombat {
                                    kind: ManaType::Red,
                                    amount: EngineValueExpr::literal(i64::from(*n)),
                                    firebend: true,
                                },
                            ),
                        ))],
                    ),
                });
            }
            (v2::KeywordKind::Firebending, Some(v2::KeywordParam::VariableX)) => {
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::attacks(
                        ObjectFilter::self_object(),
                        AttackTriggerMode::Individual {
                            capture_defender: false,
                        },
                    ),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::add_mana(
                                ResolvingPlayer::Controller,
                                EffectManaYield::RetainedUntilEndOfCombat {
                                    kind: ManaType::Red,
                                    amount: EngineValueExpr::ObjectStat {
                                        subject: ValueObjectRef::AbilitySource,
                                        stat: ObjectStatKind::Power,
                                    },
                                    firebend: true,
                                },
                            ),
                        ))],
                    ),
                });
            }
            (v2::KeywordKind::Firebending, Some(v2::KeywordParam::VariableXBound(expr))) => {
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let amount_res = lower_value_expr(expr, ctx);
                ctx.self_antecedent = prev_self;
                let amount = amount_res?;
                out.extra_triggers.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::attacks(
                        ObjectFilter::self_object(),
                        AttackTriggerMode::Individual {
                            capture_defender: false,
                        },
                    ),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::add_mana(
                                ResolvingPlayer::Controller,
                                EffectManaYield::RetainedUntilEndOfCombat {
                                    kind: ManaType::Red,
                                    amount,
                                    firebend: true,
                                },
                            ),
                        ))],
                    ),
                });
            }
            (
                v2::KeywordKind::LivingWeapon
                | v2::KeywordKind::ForMirrodin
                | v2::KeywordKind::JobSelect,
                None,
            ) => {
                out.extra_triggers
                    .push(build_token_attach_keyword_trigger(kw.kind, ctx)?);
            }
            (v2::KeywordKind::Soulbond, None) => {
                for entrant_only in [false, true] {
                    out.extra_triggers.push(TriggeredAbility {
                        id: ctx.alloc_triggered_id(),
                        condition: TriggerSpec::keyword(TriggerKeywordEvent::Soulbond {
                            entrant_only,
                        }),
                        grouping: TriggerGrouping::EachOccurrence,
                        body: ExecutableBody::new(
                            BodyTarget::None,
                            vec![Instruction::MutateObject(Box::new(
                                MutateObjectSpec::soulbond_pair(entrant_only),
                            ))],
                        ),
                    });
                }
            }
            (v2::KeywordKind::Echo, Some(v2::KeywordParam::Cost(costs))) => {
                let mana = extract_fixed_mana_from_costs(costs, "v2:kw:echo-cost")?;
                out.extra_triggers
                    .push(UpkeepKeyword::Echo.ability(ctx.alloc_triggered_id(), mana));
            }
            (v2::KeywordKind::CumulativeUpkeep, Some(v2::KeywordParam::Cost(costs))) => {
                out.extra_triggers
                    .push(lower_cumulative_upkeep_trigger(costs, ctx)?);
            }
            (v2::KeywordKind::Crew, Some(v2::KeywordParam::Number(n))) => {
                out.extra_activated.push((
                    ActivatedAbility::tap_for_power(
                        ActivatedAbilityId(0),
                        PowerAbility::Crew,
                        u64::from(*n),
                    ),
                    None,
                ));
            }
            (v2::KeywordKind::Saddle, Some(v2::KeywordParam::Number(n))) => {
                out.extra_activated.push((
                    ActivatedAbility::tap_for_power(
                        ActivatedAbilityId(0),
                        PowerAbility::Saddle,
                        u64::from(*n),
                    ),
                    Some(ActivationRestriction::Sorcery),
                ));
            }
            (v2::KeywordKind::Station, None) => {
                out.extra_activated.push((
                    ActivatedAbility::tap_for_power(
                        ActivatedAbilityId(0),
                        PowerAbility::Station,
                        0,
                    ),
                    Some(ActivationRestriction::Sorcery),
                ));
            }
            (v2::KeywordKind::LevelUp, Some(v2::KeywordParam::Cost(costs))) => {
                let mana = extract_fixed_mana_from_costs(costs, "v2:kw:level-up-cost")?;
                out.extra_activated.push((
                    ActivatedAbility {
                        id: ActivatedAbilityId(0),
                        mana_cost: mana,
                        source_cost: SourceCost::None,
                        body: ExecutableBody::new(
                            BodyTarget::None,
                            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                                ObjectQuery::Source,
                                ObjectMutation::Counters(CounterOp::Add {
                                    kind: EngineCounterKind::Level,
                                    amount: EngineValueExpr::literal(1),
                                }),
                            )))],
                        ),
                    },
                    Some(ActivationRestriction::Sorcery),
                ));
            }
            (v2::KeywordKind::Outlast, Some(v2::KeywordParam::Cost(costs))) => {
                let (mana_cost, source_cost, hybrids, extra_costs) =
                    lower_activation_cost_parts(costs, false, ctx)
                        .map_err(|_| LoweringError::Unsupported("v2:kw:outlast-cost"))?;
                if !matches!(source_cost, SourceCost::None) {
                    return Err(LoweringError::Unsupported("v2:kw:outlast-cost"));
                }
                let ability = ActivatedAbility {
                    id: ActivatedAbilityId(0),
                    mana_cost,
                    source_cost: SourceCost::Tap,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Source,
                            ObjectMutation::Counters(CounterOp::Add {
                                kind: EngineCounterKind::PlusOne,
                                amount: EngineValueExpr::literal(1),
                            }),
                        )))],
                    ),
                };
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    out.extra_activated_restricted
                        .push(GrantedRestrictedActivated {
                            ability,
                            restriction: Some(ActivationRestriction::Sorcery),
                            extra_costs,
                            hybrid_symbols: hybrids,
                            cost_reduction: None,
                        });
                } else {
                    out.extra_activated
                        .push((ability, Some(ActivationRestriction::Sorcery)));
                }
            }
            (v2::KeywordKind::Equip, Some(v2::KeywordParam::Cost(costs))) => {
                let (mana_cost, source_cost, hybrids, extra_costs) =
                    lower_activation_cost_parts(costs, false, ctx)?;
                let equip_filter =
                    ensure_controlled_creature_equip_filter(ObjectFilter::creature());
                let ability = ActivatedAbility {
                    id: ActivatedAbilityId(0),
                    mana_cost,
                    source_cost,
                    body: ExecutableBody::new(
                        BodyTarget::filtered_permanent(equip_filter),
                        vec![Instruction::MutateObject(Box::new(
                            MutateObjectSpec::attach_ability(AttachAbility::Equip),
                        ))],
                    ),
                };
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    out.extra_activated_restricted
                        .push(GrantedRestrictedActivated {
                            ability,
                            restriction: None,
                            extra_costs,
                            hybrid_symbols: hybrids,
                            cost_reduction: None,
                        });
                } else {
                    out.extra_activated.push((ability, None));
                }
            }
            (v2::KeywordKind::Equip, Some(v2::KeywordParam::FilterAndCost(flt, costs))) => {
                let (mana_cost, source_cost, hybrids, extra_costs) =
                    lower_activation_cost_parts(costs, false, ctx)?;
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:equip-cost"));
                }
                let mut obj = lower_object_filter(flt, ctx)?;
                obj = ensure_controlled_creature_equip_filter(obj);
                out.extra_activated.push((
                    ActivatedAbility {
                        id: ActivatedAbilityId(0),
                        mana_cost,
                        source_cost,
                        body: ExecutableBody::new(
                            BodyTarget::filtered_permanent(obj),
                            vec![Instruction::MutateObject(Box::new(
                                MutateObjectSpec::attach_ability(AttachAbility::Equip),
                            ))],
                        ),
                    },
                    None,
                ));
            }
            (v2::KeywordKind::Reconfigure, Some(v2::KeywordParam::Cost(costs))) => {
                let mana = extract_fixed_mana_from_costs(costs, "v2:kw:reconfigure-cost")?;
                let equip_filter =
                    ensure_controlled_creature_equip_filter(ObjectFilter::creature());
                out.extra_activated.push((
                    ActivatedAbility {
                        id: ActivatedAbilityId(0),
                        mana_cost: mana.clone(),
                        source_cost: SourceCost::None,
                        body: ExecutableBody::new(
                            BodyTarget::filtered_permanent(equip_filter),
                            vec![Instruction::MutateObject(Box::new(
                                MutateObjectSpec::attach_ability(AttachAbility::Reconfigure),
                            ))],
                        ),
                    },
                    None,
                ));
                out.extra_activated.push((
                    ActivatedAbility {
                        id: ActivatedAbilityId(0),
                        mana_cost: mana,
                        source_cost: SourceCost::None,
                        body: ExecutableBody::new(
                            BodyTarget::None,
                            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                                ObjectQuery::Source,
                                ObjectMutation::Attach(
                                    spellwake_engine::toolbox::AttachOp::Unattach,
                                ),
                            )))],
                        ),
                    },
                    None,
                ));
            }
            (v2::KeywordKind::Fortify, Some(v2::KeywordParam::Cost(costs))) => {
                let mana = extract_fixed_mana_from_costs(costs, "v2:kw:fortify-cost")?;
                out.extra_activated.push((
                    ActivatedAbility {
                        id: ActivatedAbilityId(0),
                        mana_cost: mana,
                        source_cost: SourceCost::None,
                        body: ExecutableBody::new(
                            BodyTarget::SINGLE_PERMANENT,
                            vec![Instruction::MutateObject(Box::new(
                                MutateObjectSpec::attach_ability(AttachAbility::Fortify),
                            ))],
                        ),
                    },
                    None,
                ));
            }
            (v2::KeywordKind::Cycling, Some(v2::KeywordParam::Cost(costs))) => {
                let (mana, hybrids, extra_costs) =
                    extract_keyword_activation_cost(costs, ctx, "v2:kw:cycling-cost")?;
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:cycling-cost"));
                }
                out.extra_activated
                    .push((ActivatedAbility::cycling(ActivatedAbilityId(0), mana), None));
            }
            (v2::KeywordKind::BasicLandcycling, Some(v2::KeywordParam::Cost(costs))) => {
                let (mana, hybrids, extra_costs) =
                    extract_keyword_activation_cost(costs, ctx, "v2:kw:basic-landcycling-cost")?;
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:basic-landcycling-cost"));
                }
                out.extra_activated.push((
                    ActivatedAbility::typecycling(
                        ActivatedAbilityId(0),
                        mana,
                        LibrarySearch::to_hand(SearchCardMatcher::BasicLand),
                    ),
                    None,
                ));
            }
            (v2::KeywordKind::Typecycling, Some(v2::KeywordParam::FilterAndCost(flt, costs))) => {
                let (mana, hybrids, extra_costs) =
                    extract_keyword_activation_cost(costs, ctx, "v2:kw:typecycling-cost")?;
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:typecycling-cost"));
                }
                let matcher = lower_typecycling_search_matcher(flt, ctx)?;
                out.extra_activated.push((
                    ActivatedAbility::typecycling(
                        ActivatedAbilityId(0),
                        mana,
                        LibrarySearch::to_hand(matcher),
                    ),
                    None,
                ));
            }
            (v2::KeywordKind::Unearth, Some(v2::KeywordParam::Cost(costs))) => {
                let (mana, hybrids, extra_costs) =
                    extract_keyword_activation_cost(costs, ctx, "v2:kw:unearth-cost")?;
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:unearth-cost"));
                }
                out.extra_activated.push((
                    ActivatedAbility::unearth(ActivatedAbilityId(0), mana),
                    Some(ActivationRestriction::Sorcery),
                ));
            }
            (v2::KeywordKind::Encore, Some(v2::KeywordParam::Cost(costs))) => {
                let (mana, hybrids, extra_costs) =
                    extract_keyword_activation_cost(costs, ctx, "v2:kw:encore-cost")?;
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:encore-cost"));
                }
                out.extra_activated.push((
                    ActivatedAbility {
                        id: ActivatedAbilityId(0),
                        mana_cost: mana,
                        source_cost: SourceCost::Exile {
                            tap_source: false,
                            from_graveyard: true,
                        },
                        body: ExecutableBody::new(
                            BodyTarget::None,
                            vec![Instruction::StackOp(Box::new(StackOpSpec::encore()))],
                        ),
                    },
                    Some(ActivationRestriction::Sorcery),
                ));
            }
            (
                v2::KeywordKind::Ninjutsu | v2::KeywordKind::NinjutsuCommander,
                Some(v2::KeywordParam::Cost(costs)),
            ) => {
                let mana = extract_fixed_mana_from_costs(costs, "v2:kw:ninjutsu-cost")?;
                out.extra_activated.push((
                    ActivatedAbility {
                        id: ActivatedAbilityId(0),
                        mana_cost: mana,
                        source_cost: SourceCost::Ninjutsu {
                            from_command: kw.kind == v2::KeywordKind::NinjutsuCommander,
                        },
                        body: ExecutableBody::new(
                            BodyTarget::None,
                            vec![Instruction::MutateObject(Box::new(
                                MutateObjectSpec::ninjutsu(),
                            ))],
                        ),
                    },
                    None,
                ));
            }
            (v2::KeywordKind::Reinforce, Some(v2::KeywordParam::NumberAndCost(n, costs)))
                if *n > 0 =>
            {
                let (mana, hybrids, extra_costs) =
                    extract_keyword_activation_cost(costs, ctx, "v2:kw:reinforce-cost")?;
                if !hybrids.is_empty() || !extra_costs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:reinforce-cost"));
                }
                out.extra_activated.push((
                    ActivatedAbility::reinforce(ActivatedAbilityId(0), mana, i64::from(*n).into()),
                    None,
                ));
            }
            _ => {
                let _ = lower_keyword_ability(kw, ctx)?;
            }
        }
    }
    Ok(out)
}

/// Map a bare, parameter-free `v2::KeywordKind` to its static engine [`KeywordAbility`], if any.
#[must_use]
pub(crate) fn simple_keyword_ability(kind: v2::KeywordKind) -> Option<KeywordAbility> {
    match kind {
        v2::KeywordKind::Flying => Some(KeywordAbility::Flying),
        v2::KeywordKind::FirstStrike => Some(KeywordAbility::FirstStrike),
        v2::KeywordKind::DoubleStrike => Some(KeywordAbility::DoubleStrike),
        v2::KeywordKind::LastStrike => Some(KeywordAbility::LastStrike),
        v2::KeywordKind::TripleStrike => Some(KeywordAbility::TripleStrike),
        v2::KeywordKind::Deathtouch => Some(KeywordAbility::Deathtouch),
        v2::KeywordKind::Haste => Some(KeywordAbility::Haste),
        v2::KeywordKind::Hexproof => Some(KeywordAbility::Hexproof),
        v2::KeywordKind::Indestructible => Some(KeywordAbility::Indestructible),
        v2::KeywordKind::Lifelink => Some(KeywordAbility::Lifelink),
        v2::KeywordKind::Menace => Some(KeywordAbility::Menace),
        v2::KeywordKind::Reach => Some(KeywordAbility::Reach),
        v2::KeywordKind::Trample => Some(KeywordAbility::Trample),
        v2::KeywordKind::Vigilance => Some(KeywordAbility::Vigilance),
        v2::KeywordKind::Defender => Some(KeywordAbility::Defender),
        v2::KeywordKind::Flash => Some(KeywordAbility::Flash),
        v2::KeywordKind::Shroud => Some(KeywordAbility::Shroud),
        v2::KeywordKind::Wither => Some(KeywordAbility::Wither),
        v2::KeywordKind::Infect => Some(KeywordAbility::Infect),
        v2::KeywordKind::Fear => Some(KeywordAbility::Fear),
        v2::KeywordKind::Intimidate => Some(KeywordAbility::Intimidate),
        v2::KeywordKind::Skulk => Some(KeywordAbility::Skulk),
        v2::KeywordKind::Shadow => Some(KeywordAbility::Shadow),
        v2::KeywordKind::Horsemanship => Some(KeywordAbility::Horsemanship),
        v2::KeywordKind::Banding => Some(KeywordAbility::Banding),
        v2::KeywordKind::Changeling => Some(KeywordAbility::Changeling),
        v2::KeywordKind::Devoid => Some(KeywordAbility::Devoid),
        v2::KeywordKind::SplitSecond => Some(KeywordAbility::SplitSecond),
        v2::KeywordKind::Rebound => Some(KeywordAbility::Rebound),
        v2::KeywordKind::Retrace => Some(KeywordAbility::Retrace),
        v2::KeywordKind::JumpStart => Some(KeywordAbility::JumpStart),
        v2::KeywordKind::Convoke => Some(KeywordAbility::Convoke),
        v2::KeywordKind::Delve => Some(KeywordAbility::Delve),
        v2::KeywordKind::Improvise => Some(KeywordAbility::Improvise),
        v2::KeywordKind::Bargain => Some(KeywordAbility::Bargain),
        v2::KeywordKind::Partner | v2::KeywordKind::FriendsForever => Some(KeywordAbility::Partner),
        v2::KeywordKind::ChooseABackground => Some(KeywordAbility::ChooseABackground),
        v2::KeywordKind::DoctorsCompanion => Some(KeywordAbility::DoctorsCompanion),
        v2::KeywordKind::Plainswalk => Some(KeywordAbility::Plainswalk),
        v2::KeywordKind::Islandwalk => Some(KeywordAbility::Islandwalk),
        v2::KeywordKind::Swampwalk => Some(KeywordAbility::Swampwalk),
        v2::KeywordKind::Mountainwalk => Some(KeywordAbility::Mountainwalk),
        v2::KeywordKind::Forestwalk => Some(KeywordAbility::Forestwalk),
        v2::KeywordKind::Phasing => Some(KeywordAbility::Phasing),
        v2::KeywordKind::UmbraArmor => Some(KeywordAbility::UmbraArmor),
        v2::KeywordKind::Daybound => Some(KeywordAbility::Daybound),
        v2::KeywordKind::Nightbound => Some(KeywordAbility::Nightbound),
        v2::KeywordKind::StartYourEngines => Some(KeywordAbility::StartYourEngines),
        v2::KeywordKind::Decayed => Some(KeywordAbility::Decayed),
        _ => None,
    }
}

/// Apply one typed `v2::KeywordSpec` onto `program`, failing closed on any unsupported keyword
/// or parameter shape.
pub(crate) fn apply_face_keyword(
    spec: &v2::KeywordSpec,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let is_spell = matches!(program.kind, ProgramKind::Spell(_));

    // Parameter-free static keyword abilities.
    if spec.param.is_none()
        && let Some(ka) = simple_keyword_ability(spec.kind)
    {
        if ka == KeywordAbility::Decayed {
            program.printed_keywords.insert(KeywordAbility::Decayed);
            program.triggered.push(TriggeredAbility::combat_keyword(
                ctx.alloc_triggered_id(),
                CombatTriggerKeyword::Decayed,
            ));
            return Ok(());
        }
        program.printed_keywords.insert(ka);
        return Ok(());
    }

    match spec.kind {
        // Hexproof from <quality>
        v2::KeywordKind::Hexproof => {
            let param = spec
                .param
                .as_ref()
                .ok_or(LoweringError::Unsupported("v2:kw:hexproof-param"))?;
            let quals = lower_hexproof_from_param(param, ctx)?;
            for q in quals {
                program
                    .printed_keywords
                    .insert(KeywordAbility::HexproofFrom(q));
            }
            Ok(())
        }

        // Protection from <quality>
        v2::KeywordKind::Protection => {
            let param = spec
                .param
                .as_ref()
                .ok_or(LoweringError::Unsupported("v2:kw:protection-no-param"))?;
            match param {
                v2::KeywordParam::ChosenColor => {
                    push_static(
                        program,
                        StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector: PermanentSelector {
                                controller: ControllerSelector::SourceItself,
                                ..PermanentSelector::default()
                            },
                            parts: StaticParts(vec![StaticPart::GrantProtectionChosenColor]),
                        },
                    );
                    Ok(())
                }
                v2::KeywordParam::ChosenPlayer => {
                    push_static(
                        program,
                        StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector: PermanentSelector {
                                controller: ControllerSelector::SourceItself,
                                ..PermanentSelector::default()
                            },
                            parts: StaticParts(vec![StaticPart::GrantProtectionChosenPlayer]),
                        },
                    );
                    Ok(())
                }
                v2::KeywordParam::Filter(flt)
                    if is_chosen_creature_type_creatures_protection_filter(flt) =>
                {
                    push_static(
                        program,
                        StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector: PermanentSelector {
                                controller: ControllerSelector::SourceItself,
                                ..PermanentSelector::default()
                            },
                            parts: StaticParts(vec![StaticPart::GrantSubtypeProtection {
                                types: StaticSubtypeOperand::SourceEntryCreatureType,
                                creatures_only: true,
                            }]),
                        },
                    );
                    Ok(())
                }
                other => {
                    let quals = lower_protection_param(other, ctx)?;
                    program.printed_keywords.extend(quals);
                    Ok(())
                }
            }
        }

        // Enchant <object or player>
        v2::KeywordKind::Enchant => {
            let restriction = lower_enchant_param(&spec.param, ctx)?;
            let ProgramKind::Permanent(def) = &mut program.kind else {
                return Err(LoweringError::Unsupported("v2:kw:enchant-on-spell"));
            };
            if def
                .attachment
                .replace(AttachmentKind::Aura(restriction))
                .is_some()
            {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-attachment"));
            }
            Ok(())
        }

        // Equip <cost> / Equip <filter> <cost>
        v2::KeywordKind::Equip => {
            let (target, costs) = match &spec.param {
                Some(v2::KeywordParam::Cost(costs)) => (
                    BodyTarget::filtered_permanent(ensure_controlled_creature_equip_filter(
                        ObjectFilter::creature(),
                    )),
                    costs,
                ),
                Some(v2::KeywordParam::FilterAndCost(flt, costs)) => {
                    let mut obj = lower_object_filter(flt, ctx)?;
                    obj = ensure_controlled_creature_equip_filter(obj);
                    (BodyTarget::filtered_permanent(obj), costs)
                }
                _ => return Err(LoweringError::Unsupported("v2:kw:equip-param")),
            };
            let (mana_cost, source_cost, hybrids, extra_costs) =
                lower_activation_cost_parts(costs, false, ctx)?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost,
                body: ExecutableBody::new(
                    target,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::attach_ability(AttachAbility::Equip),
                    ))],
                ),
            });
            Ok(())
        }

        // Reconfigure <cost> (supports general activation costs and disjunctive Or costs)
        v2::KeywordKind::Reconfigure => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:reconfigure-cost"));
            };
            let alternatives: Vec<Vec<v2::Cost>> = match costs.as_slice() {
                [v2::Cost::Or(left, right)] => {
                    vec![vec![(**left).clone()], vec![(**right).clone()]]
                }
                _ => vec![costs.clone()],
            };
            for alt in &alternatives {
                let (mana, hybrids, extra_costs) =
                    extract_keyword_activation_cost(alt, ctx, "v2:kw:reconfigure-cost")?;
                let attach_id = ctx.alloc_activated_id();
                if !hybrids.is_empty() {
                    program
                        .activation_tables
                        .hybrid_symbols
                        .insert(attach_id, hybrids.clone());
                }
                if !extra_costs.is_empty() {
                    program
                        .activation_tables
                        .extra_costs
                        .insert(attach_id, extra_costs.clone());
                }
                let equip_filter =
                    ensure_controlled_creature_equip_filter(ObjectFilter::creature());
                program.activated.push(ActivatedAbility {
                    id: attach_id,
                    mana_cost: mana.clone(),
                    source_cost: SourceCost::None,
                    body: ExecutableBody::new(
                        BodyTarget::filtered_permanent(equip_filter),
                        vec![Instruction::MutateObject(Box::new(
                            MutateObjectSpec::attach_ability(AttachAbility::Reconfigure),
                        ))],
                    ),
                });
                let unattach_id = ctx.alloc_activated_id();
                if !hybrids.is_empty() {
                    program
                        .activation_tables
                        .hybrid_symbols
                        .insert(unattach_id, hybrids);
                }
                if !extra_costs.is_empty() {
                    program
                        .activation_tables
                        .extra_costs
                        .insert(unattach_id, extra_costs);
                }
                program.activated.push(ActivatedAbility {
                    id: unattach_id,
                    mana_cost: mana,
                    source_cost: SourceCost::None,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Source,
                            ObjectMutation::Attach(spellwake_engine::toolbox::AttachOp::Unattach),
                        )))],
                    ),
                });
            }
            Ok(())
        }

        // Fortify <cost>
        v2::KeywordKind::Fortify => {
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:fortify-cost")?;
            program.activated.push(ActivatedAbility {
                id: ctx.alloc_activated_id(),
                mana_cost: mana,
                source_cost: SourceCost::None,
                body: ExecutableBody::new(
                    BodyTarget::SINGLE_PERMANENT,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::attach_ability(AttachAbility::Fortify),
                    ))],
                ),
            });
            Ok(())
        }

        // Ward <cost>
        v2::KeywordKind::Ward => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:ward-param"));
            };
            program.triggered.push(lower_ward_trigger(costs, ctx)?);
            Ok(())
        }

        // Kicker <cost> (including dual-kicker `Kicker {M1} and/or {M2}`)
        v2::KeywordKind::Kicker => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:kicker-param"));
            };
            if costs.len() >= 2 && costs.iter().all(|c| matches!(c, v2::Cost::Mana(_))) {
                for single in costs {
                    let add_cost = lower_kicker_cost(std::slice::from_ref(single), ctx)?;
                    program.additional_cast_costs.push(add_cost);
                }
            } else {
                let add_cost = lower_kicker_cost(costs, ctx)?;
                program.additional_cast_costs.push(add_cost);
            }
            Ok(())
        }

        // Multikicker <cost>
        v2::KeywordKind::Multikicker => {
            if let Ok(mana) = extract_single_fixed_mana(&spec.param, "v2:kw:multikicker-cost") {
                program
                    .additional_cast_costs
                    .push(AdditionalCastCost::Multikicker(mana));
                return Ok(());
            }
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:multikicker-cost"));
            };
            let mut mana = ManaCost::free();
            let mut extra = Vec::new();
            let mut snow_mana: u8 = 0;
            for atom in costs {
                if let v2::Cost::Mana(mc) = atom {
                    let (mut part, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
                    if x != 0 {
                        return Err(LoweringError::Unsupported("v2:kw:multikicker-cost"));
                    }
                    if !hybrids.is_empty() {
                        lower_hybrids_into_extra_costs(
                            &mut part,
                            hybrids,
                            &mut extra,
                            "v2:kw:multikicker-cost",
                        )?;
                    }
                    merge_mana_cost(&mut mana, &part);
                    snow_mana = snow_mana
                        .checked_add(snow)
                        .ok_or(LoweringError::Unsupported("v2:kw:multikicker-cost"))?;
                } else {
                    let lowered = lower_extra_cost_atom(atom, ctx)
                        .map_err(|_| LoweringError::Unsupported("v2:kw:multikicker-cost"))?;
                    if is_battlefield_only_source_cost(&lowered) {
                        return Err(LoweringError::Unsupported("v2:kw:multikicker-cost"));
                    }
                    extra.push(lowered);
                }
            }
            if let Some(nz) = NonZeroU8::new(snow_mana) {
                extra.push(ExtraActivationCost::PaySnowMana(nz));
            }
            if extra.is_empty() {
                program
                    .additional_cast_costs
                    .push(AdditionalCastCost::Multikicker(mana));
            } else {
                program
                    .additional_cast_costs
                    .push(AdditionalCastCost::MultikickerExtra { mana, extra });
            }
            Ok(())
        }

        // Buyback <cost>
        v2::KeywordKind::Buyback => {
            if let Ok(mana) = extract_single_fixed_mana(&spec.param, "v2:kw:buyback-cost") {
                program
                    .additional_cast_costs
                    .push(AdditionalCastCost::Buyback(mana));
                return Ok(());
            }
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:buyback-cost"));
            };
            match lower_kicker_cost(costs, ctx) {
                Ok(AdditionalCastCost::Kicker(mana)) => {
                    program
                        .additional_cast_costs
                        .push(AdditionalCastCost::Buyback(mana));
                    Ok(())
                }
                Ok(AdditionalCastCost::KickerExtra { mana, extra }) => {
                    program
                        .additional_cast_costs
                        .push(AdditionalCastCost::BuybackExtra { mana, extra });
                    Ok(())
                }
                _ => Err(LoweringError::Unsupported("v2:kw:buyback-cost")),
            }
        }

        // Entwine <cost>
        v2::KeywordKind::Entwine => {
            if let Ok(mana) = extract_single_fixed_mana(&spec.param, "v2:kw:entwine-cost") {
                program
                    .additional_cast_costs
                    .push(AdditionalCastCost::Entwine(mana));
                return Ok(());
            }
            let (mana, hybrids, extra) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:entwine-cost")?;
            if !hybrids.is_empty() || extra.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:entwine-cost"));
            }
            program
                .additional_cast_costs
                .push(AdditionalCastCost::EntwineExtra { mana, extra });
            Ok(())
        }

        // Replicate <cost>
        v2::KeywordKind::Replicate if !program.has_type(CardType::Land) => {
            let cost =
                if let Ok(mana) = extract_single_fixed_mana(&spec.param, "v2:kw:replicate-cost") {
                    AdditionalCastCost::Replicate(mana)
                } else {
                    let (mana, hybrids, extra) = extract_keyword_activation_cost_param(
                        &spec.param,
                        ctx,
                        "v2:kw:replicate-cost",
                    )?;
                    if !hybrids.is_empty() || extra.is_empty() {
                        return Err(LoweringError::Unsupported("v2:kw:replicate-cost"));
                    }
                    AdditionalCastCost::ReplicateExtra { mana, extra }
                };
            let idx = program.additional_cast_costs.len();
            program.additional_cast_costs.push(cost);
            program.triggered.push(TriggeredAbility::spell_copies(
                ctx.alloc_triggered_id(),
                CastCopyKeyword::Replicate(idx),
            ));
            Ok(())
        }

        // Flashback <cost>
        v2::KeywordKind::Flashback => lower_flashback_keyword(&spec.param, program, ctx),

        // Cycling <cost>
        v2::KeywordKind::Cycling => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:cycling-cost"));
            };
            let (mana, x_symbols, hybrids, extra_costs) =
                extract_keyword_activation_cost_with_x(costs, ctx, "v2:kw:cycling-cost")?;
            let id = ctx.alloc_activated_id();
            if x_symbols > 0 {
                program
                    .activation_tables
                    .x_mana_symbols
                    .insert(id, x_symbols);
            }
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility::cycling(id, mana));
            Ok(())
        }

        // Basic landcycling <cost>
        v2::KeywordKind::BasicLandcycling => {
            let (mana, hybrids, extra_costs) = extract_keyword_activation_cost_param(
                &spec.param,
                ctx,
                "v2:kw:basic-landcycling-cost",
            )?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility::typecycling(
                id,
                mana,
                LibrarySearch::to_hand(SearchCardMatcher::BasicLand),
            ));
            Ok(())
        }

        // Typecycling (`Plainscycling`, `Landcycling`, `Wizardcycling`, `Artifact landcycling`, etc.)
        v2::KeywordKind::Typecycling => {
            let Some(v2::KeywordParam::FilterAndCost(flt, costs)) = &spec.param else {
                return Err(LoweringError::Unsupported(
                    "v2:kw:typecycling-untyped-prefix",
                ));
            };
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost(costs, ctx, "v2:kw:typecycling-cost")?;
            let matcher = lower_typecycling_search_matcher(flt, ctx)?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility::typecycling(
                id,
                mana,
                LibrarySearch::to_hand(matcher),
            ));
            Ok(())
        }

        // Suspend N - <cost> or Suspend X - <cost>
        v2::KeywordKind::Suspend => {
            let action = match &spec.param {
                Some(v2::KeywordParam::NumberAndCost(counters, costs)) => {
                    if *counters == 0 {
                        return Err(LoweringError::Unsupported("v2:kw:suspend-zero"));
                    }
                    let price = extract_fixed_mana_from_costs(costs, "v2:kw:suspend-cost")?;
                    ExileAction::Suspend {
                        counters: *counters,
                        price,
                    }
                }
                Some(v2::KeywordParam::Cost(costs)) => {
                    let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                        return Err(LoweringError::Unsupported("v2:kw:suspend-cost"));
                    };
                    let (price, x_symbols, hybrids, snow) = lower_v2_mana_cost(mc)
                        .map_err(|_| LoweringError::Unsupported("v2:kw:suspend-cost"))?;
                    if x_symbols == 0 || !hybrids.is_empty() || snow != 0 {
                        return Err(LoweringError::Unsupported("v2:kw:suspend-cost"));
                    }
                    ExileAction::SuspendX {
                        price,
                        x_symbols,
                        x_non_zero: false,
                    }
                }
                _ => return Err(LoweringError::Unsupported("v2:kw:suspend-param")),
            };
            if program.exile_action.replace(action).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-exile-action"));
            }
            Ok(())
        }

        // Foretell <cost>
        v2::KeywordKind::Foretell => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:foretell-cost"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:foretell-cost"));
            };
            let (mana, x_symbols, hybrids, snow) = lower_v2_mana_cost(mc)?;
            if !hybrids.is_empty() || snow != 0 {
                return Err(LoweringError::Unsupported("v2:kw:foretell-cost"));
            }
            if program
                .exile_action
                .replace(ExileAction::Foretell {
                    price: mana,
                    x_symbols,
                })
                .is_some()
            {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-exile-action"));
            }
            Ok(())
        }

        // Plot <cost>
        v2::KeywordKind::Plot => {
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:plot-cost")?;
            if program.plot.replace(mana).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-plot"));
            }
            Ok(())
        }

        // Dash / Blitz / Warp <cost>
        v2::KeywordKind::Dash | v2::KeywordKind::Blitz | v2::KeywordKind::Warp => {
            if program.conditional_cost.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:kw:duplicate-conditional-cost",
                ));
            }
            let kind = match spec.kind {
                v2::KeywordKind::Dash => EndStepCast::Dash,
                v2::KeywordKind::Blitz => EndStepCast::Blitz,
                _ => EndStepCast::Warp,
            };
            if let Ok(mana) = extract_single_fixed_mana(&spec.param, "v2:kw:endstep-cast-cost") {
                let tid = ctx.alloc_triggered_id();
                let owned = std::mem::replace(program, Program::enchantment(None));
                *program = owned.with_end_step_cast(kind, mana, tid);
                return Ok(());
            }
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:endstep-cast-cost"));
            };
            let (mut mana, x_symbols, hybrids, mut extra_costs) =
                extract_keyword_activation_cost_with_x(costs, ctx, "v2:kw:endstep-cast-cost")?;
            lower_hybrids_into_extra_costs(
                &mut mana,
                hybrids,
                &mut extra_costs,
                "v2:kw:endstep-cast-cost",
            )?;
            let tid = ctx.alloc_triggered_id();
            let owned = std::mem::replace(program, Program::enchantment(None));
            *program = owned.with_end_step_cast(kind, ManaCost::free(), tid);
            program.conditional_cost = Some(ConditionalCastCost::EndStepExtra {
                kind,
                mana,
                extra_costs,
                x_symbols,
            });
            Ok(())
        }

        // Evoke <cost>
        v2::KeywordKind::Evoke => {
            if program.conditional_cost.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:kw:duplicate-conditional-cost",
                ));
            }
            if let Ok(mana) = extract_single_fixed_mana(&spec.param, "v2:kw:evoke-cost") {
                let tid = ctx.alloc_triggered_id();
                let owned = std::mem::replace(program, Program::enchantment(None));
                *program = owned.with_evoke(mana, tid);
                return Ok(());
            }
            let (mut mana, hybrids, mut extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:evoke-cost")?;
            for sym in hybrids {
                let Some(slot) = mana.required.get_mut(&sym.first) else {
                    return Err(LoweringError::Unsupported("v2:kw:evoke-cost"));
                };
                if !slot.is_positive() {
                    return Err(LoweringError::Unsupported("v2:kw:evoke-cost"));
                }
                *slot = slot.minus(&1.into());
                if !slot.is_positive() {
                    mana.required.remove(&sym.first);
                }
                let alt = match sym.alternative {
                    HybridAlternative::Mana(c) => ExtraActivationCost::PayMana(ManaCost::one(c)),
                    HybridAlternative::TwoGeneric => {
                        ExtraActivationCost::PayMana(ManaCost::generic(2.into()))
                    }
                    HybridAlternative::TwoLife => ExtraActivationCost::PayLife(
                        spellwake_engine::activated::ExtraLifeCost::Fixed(2),
                    ),
                    HybridAlternative::ManaOrTwoLife(c) => ExtraActivationCost::Either(
                        Box::new(ExtraActivationCost::PayMana(ManaCost::one(c))),
                        Box::new(ExtraActivationCost::PayLife(
                            spellwake_engine::activated::ExtraLifeCost::Fixed(2),
                        )),
                    ),
                };
                extra_costs.push(ExtraActivationCost::Either(
                    Box::new(ExtraActivationCost::PayMana(ManaCost::one(sym.first))),
                    Box::new(alt),
                ));
            }
            for extra in &mut extra_costs {
                if let ExtraActivationCost::ExileObjects {
                    zone: CostExileZone::Hand,
                    exclude_source,
                    ..
                } = extra
                {
                    *exclude_source = true;
                }
            }
            if extra_costs.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:evoke-cost"));
            }
            let tid = ctx.alloc_triggered_id();
            let owned = std::mem::replace(program, Program::enchantment(None));
            *program = owned.with_evoke(ManaCost::free(), tid);
            program.conditional_cost = Some(ConditionalCastCost::EvokeExtra { mana, extra_costs });
            Ok(())
        }

        // Escape - <mana>, [extra costs...], Exile N other cards from your graveyard
        v2::KeywordKind::Escape => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:escape-param"));
            };
            let (mana, exile, min_card_types, extra_costs) = lower_escape_cost(costs, ctx)?;
            if program
                .conditional_cost
                .replace(ConditionalCastCost::Escape {
                    mana,
                    exile,
                    entry_counters: 0,
                    min_card_types,
                    extra_costs,
                })
                .is_some()
            {
                return Err(LoweringError::Unsupported(
                    "v2:kw:duplicate-conditional-cost",
                ));
            }
            Ok(())
        }

        // Unearth <cost>
        v2::KeywordKind::Unearth => {
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:unearth-cost")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility::unearth(id, mana));
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            Ok(())
        }

        // Madness <cost> (supports fixed mana, X mana, and optional life payment)
        v2::KeywordKind::Madness => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:madness-cost"));
            };
            let (mana, x_symbols, hybrids, extra_costs) =
                extract_keyword_activation_cost_with_x(costs, ctx, "v2:kw:madness-cost")?;
            if !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:madness-cost"));
            }
            if program
                .madness
                .replace(spellwake_engine::program::MadnessCost {
                    mana,
                    x_symbols,
                    extra_costs,
                })
                .is_some()
            {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-madness"));
            }
            Ok(())
        }

        // Miracle <cost>
        v2::KeywordKind::Miracle => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:miracle-param"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:miracle-cost"));
            };
            let (mana, x_symbols, hybrids, snow) = lower_v2_mana_cost(mc)?;
            if !hybrids.is_empty() || snow != 0 {
                return Err(LoweringError::Unsupported("v2:kw:miracle-cost"));
            }
            if program
                .miracle
                .replace(MiracleCost { mana, x_symbols })
                .is_some()
            {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-miracle"));
            }
            Ok(())
        }

        // Bestow / Surge / Spectacle / Prowl / Freerunning / Sneak / Mayhem / Mutate / WebSlinging / Harmonize
        v2::KeywordKind::Bestow => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:bestow-cost"));
            };
            let (mana, x_symbols, hybrids, extra_costs) =
                extract_keyword_activation_cost_with_x(costs, ctx, "v2:kw:bestow-cost")?;
            if !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:bestow-cost"));
            }
            set_conditional_cost(
                program,
                ConditionalCastCost::Bestow {
                    mana,
                    x_symbols,
                    extra_costs,
                },
            )
        }
        v2::KeywordKind::Surge => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:surge-cost"));
            };
            let (mana, x_symbols, hybrids, extra_costs) =
                extract_keyword_activation_cost_with_x(costs, ctx, "v2:kw:surge-cost")?;
            if !hybrids.is_empty() || !extra_costs.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:surge-cost"));
            }
            set_conditional_cost(program, ConditionalCastCost::Surge { mana, x_symbols })
        }
        v2::KeywordKind::Spectacle => {
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:spectacle-cost")?;
            set_conditional_cost(program, ConditionalCastCost::Spectacle(mana))
        }
        v2::KeywordKind::Prowl => {
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:prowl-cost")?;
            set_conditional_cost(program, ConditionalCastCost::Prowl(mana))
        }
        v2::KeywordKind::Freerunning => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:freerunning-cost"));
            };
            let (mana, x_symbols, hybrids, extra_costs) =
                extract_keyword_activation_cost_with_x(costs, ctx, "v2:kw:freerunning-cost")?;
            if !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:freerunning-cost"));
            }
            set_conditional_cost(
                program,
                ConditionalCastCost::Freerunning {
                    mana,
                    x_symbols,
                    extra_costs,
                },
            )
        }
        v2::KeywordKind::Sneak => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:sneak-cost"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:sneak-cost"));
            };
            let (mana, x, hybrid_symbols, snow) = lower_v2_mana_cost(mc)
                .map_err(|_| LoweringError::Unsupported("v2:kw:sneak-cost"))?;
            if x != 0 || snow != 0 {
                return Err(LoweringError::Unsupported("v2:kw:sneak-cost"));
            }
            set_conditional_cost(
                program,
                ConditionalCastCost::Sneak {
                    mana,
                    hybrid_symbols,
                },
            )
        }
        v2::KeywordKind::Mayhem => {
            if spec.param.is_none() && program.has_type(CardType::Land) {
                return set_conditional_cost(
                    program,
                    ConditionalCastCost::Mayhem(ManaCost::generic(0.into())),
                );
            }
            let variants = extract_single_fixed_or_hybrid_mana(&spec.param, "v2:kw:mayhem-cost")?;
            if variants.len() == 1 {
                set_conditional_cost(program, ConditionalCastCost::Mayhem(variants[0].clone()))
            } else {
                set_conditional_cost(program, ConditionalCastCost::MayhemHybrid(variants))
            }
        }
        v2::KeywordKind::Mutate => {
            let variants = extract_single_fixed_or_hybrid_mana(&spec.param, "v2:kw:mutate-cost")?;
            if variants.len() == 1 {
                set_conditional_cost(program, ConditionalCastCost::Mutate(variants[0].clone()))
            } else {
                set_conditional_cost(program, ConditionalCastCost::MutateHybrid(variants))
            }
        }
        v2::KeywordKind::WebSlinging => {
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:webslinging-cost")?;
            set_conditional_cost(program, ConditionalCastCost::WebSlinging(mana))
        }
        v2::KeywordKind::BeamMeUp => {
            if !matches!(program.kind, ProgramKind::Spell(_)) {
                return Err(LoweringError::Unsupported("v2:kw:beam-me-up-non-spell"));
            }
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:beam-me-up-cost")?;
            if program.graveyard_self_cast.is_some() {
                return Err(LoweringError::Unsupported("v2:kw:beam-me-up-duplicate"));
            }
            program.graveyard_self_cast = Some(
                spellwake_engine::program::GraveyardSelfCast::WithAlternativeCost {
                    mana,
                    extra: vec![
                        spellwake_engine::activated::ExtraActivationCost::BouncePermanent {
                            filter: ObjectFilter::creature(),
                            count: Some(std::num::NonZeroU8::MIN),
                            exclude_source: false,
                            for_beam_me_up: true,
                            for_granted_beam_me_up: false,
                        },
                    ],
                    exile_if_graveyard: true,
                },
            );
            Ok(())
        }
        v2::KeywordKind::Harmonize => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:harmonize-cost"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:harmonize-cost"));
            };
            let (mana, x_symbols, hybrids, snow) = lower_v2_mana_cost(mc)
                .map_err(|_| LoweringError::Unsupported("v2:kw:harmonize-cost"))?;
            if !hybrids.is_empty()
                || snow != 0
                || (x_symbols != 0 && x_symbols != program.x_mana_symbols)
            {
                return Err(LoweringError::Unsupported("v2:kw:harmonize-cost"));
            }
            set_conditional_cost(program, ConditionalCastCost::Harmonize(mana))
        }

        // Emerge <cost> / Emerge from <type> <cost>
        v2::KeywordKind::Emerge => {
            let (from, mana) = match &spec.param {
                Some(v2::KeywordParam::Cost(costs)) => (
                    CardType::Creature,
                    extract_fixed_mana_from_costs(costs, "v2:kw:emerge-cost")?,
                ),
                Some(v2::KeywordParam::FilterAndCost(flt, costs)) => {
                    let ct = single_card_type_from_filter(flt)
                        .ok_or(LoweringError::Unsupported("v2:kw:emerge-type"))?;
                    let mana = extract_fixed_mana_from_costs(costs, "v2:kw:emerge-cost")?;
                    (ct, mana)
                }
                _ => return Err(LoweringError::Unsupported("v2:kw:emerge-param")),
            };
            set_conditional_cost(program, ConditionalCastCost::Emerge { mana, from })
        }

        // Awaken N - <cost>
        v2::KeywordKind::Awaken => {
            let Some(v2::KeywordParam::NumberAndCost(n, costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:awaken-param"));
            };
            let counters = u8::try_from(*n)
                .ok()
                .filter(|&v| v > 0)
                .ok_or(LoweringError::Unsupported("v2:kw:awaken-count"))?;
            let mana = extract_fixed_mana_from_costs(costs, "v2:kw:awaken-cost")?;
            set_conditional_cost(program, ConditionalCastCost::Awaken { mana, counters })
        }

        // Impending N - <cost>
        v2::KeywordKind::Impending if !is_spell => {
            let Some(v2::KeywordParam::NumberAndCost(n, costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:impending-param"));
            };
            let counters = u8::try_from(*n)
                .ok()
                .filter(|&v| v > 0)
                .ok_or(LoweringError::Unsupported("v2:kw:impending-count"))?;
            let mana = extract_fixed_mana_from_costs(costs, "v2:kw:impending-cost")?;
            set_conditional_cost(program, ConditionalCastCost::Impending { mana, counters })?;
            let impending_active = spellwake_engine::toolbox::ConditionExpr::and(
                spellwake_engine::toolbox::ConditionExpr::source_impending_paid(),
                spellwake_engine::toolbox::ConditionExpr::source_counter_at_least(
                    EngineCounterKind::Time,
                    1,
                ),
            );
            push_static(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        source_condition: Some(impending_active.clone()),
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Remove(BTreeSet::from([CardType::Creature])),
                        subtypes: SubtypeOperation::Keep,
                    })]),
                },
            );
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::step_began(Step::End, PlayerRelation::Controller)
                    .only_if(impending_active),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Source,
                        ObjectMutation::Counters(CounterOp::Remove {
                            kind: Some(EngineCounterKind::Time),
                            amount: EngineValueExpr::literal(1),
                        }),
                    )))],
                ),
            });
            Ok(())
        }

        // Ninjutsu / Commander ninjutsu
        v2::KeywordKind::Ninjutsu | v2::KeywordKind::NinjutsuCommander => {
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:ninjutsu-cost")?;
            let id = ctx.alloc_activated_id();
            program.activated.push(ActivatedAbility {
                id,
                mana_cost: mana,
                source_cost: SourceCost::Ninjutsu {
                    from_command: spec.kind == v2::KeywordKind::NinjutsuCommander,
                },
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::ninjutsu(),
                    ))],
                ),
            });
            Ok(())
        }

        // Morph / Megamorph / Disguise
        v2::KeywordKind::Morph => {
            if let Ok(manas) = extract_single_fixed_or_hybrid_mana(&spec.param, "v2:kw:morph-cost")
            {
                for mana in manas {
                    program.face_up_abilities.push(FaceUpAbility::Morph(mana));
                }
                return Ok(());
            }
            if let Some(v2::KeywordParam::Cost(costs)) = &spec.param
                && let [v2::Cost::Mana(mc)] = costs.as_slice()
                && let Ok((mana, x_count, hybrids, snow_count)) = lower_v2_mana_cost(mc)
                && x_count > 0
                && hybrids.is_empty()
                && snow_count == 0
            {
                program.face_up_abilities.push(FaceUpAbility::VariableX {
                    kind: spellwake_engine::face_down::FaceDownKind::Morph,
                    mana,
                    x_count,
                });
                return Ok(());
            }
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:morph-cost")?;
            if !hybrids.is_empty() || extra_costs.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:morph-cost"));
            }
            if extra_costs
                .iter()
                .all(|c| is_face_down_non_object_cost(c) || is_face_down_object_cost(c))
            {
                program
                    .face_up_abilities
                    .push(FaceUpAbility::MorphWithExtra { mana, extra_costs });
                return Ok(());
            }
            Err(LoweringError::Unsupported("v2:kw:morph-cost"))
        }
        v2::KeywordKind::Megamorph => {
            for mana in extract_single_fixed_or_hybrid_mana(&spec.param, "v2:kw:megamorph-cost")? {
                program
                    .face_up_abilities
                    .push(FaceUpAbility::Megamorph(mana));
            }
            Ok(())
        }
        v2::KeywordKind::Disguise => {
            if let Some(v2::KeywordParam::Cost(costs)) = &spec.param
                && let [v2::Cost::Mana(mc)] = costs.as_slice()
                && let Ok((mana, x_count, hybrids, snow_count)) = lower_v2_mana_cost(mc)
                && x_count > 0
                && hybrids.is_empty()
                && snow_count == 0
            {
                program.face_up_abilities.push(FaceUpAbility::VariableX {
                    kind: spellwake_engine::face_down::FaceDownKind::Disguise,
                    mana,
                    x_count,
                });
                return Ok(());
            }
            for mana in extract_single_fixed_or_hybrid_mana(&spec.param, "v2:kw:disguise-cost")? {
                program
                    .face_up_abilities
                    .push(FaceUpAbility::Disguise(mana));
            }
            Ok(())
        }

        // Crew / Saddle / Station
        v2::KeywordKind::Crew => {
            let n = extract_number(&spec.param, "v2:kw:crew-param")?;
            program.activated.push(ActivatedAbility::tap_for_power(
                ctx.alloc_activated_id(),
                PowerAbility::Crew,
                u64::from(n),
            ));
            Ok(())
        }
        v2::KeywordKind::Saddle => {
            let n = extract_number(&spec.param, "v2:kw:saddle-param")?;
            let id = ctx.alloc_activated_id();
            program.activated.push(ActivatedAbility::tap_for_power(
                id,
                PowerAbility::Saddle,
                u64::from(n),
            ));
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            Ok(())
        }
        v2::KeywordKind::Station => {
            let id = ctx.alloc_activated_id();
            program.activated.push(ActivatedAbility::tap_for_power(
                id,
                PowerAbility::Station,
                0,
            ));
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            Ok(())
        }

        // Cascade / Storm / Gravestorm / Affinity / Undaunted
        v2::KeywordKind::Cascade if spec.param.is_none() => {
            program
                .triggered
                .push(TriggeredAbility::cascade(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Storm if spec.param.is_none() && !program.has_type(CardType::Land) => {
            program.triggered.push(TriggeredAbility::spell_copies(
                ctx.alloc_triggered_id(),
                CastCopyKeyword::Storm,
            ));
            Ok(())
        }
        v2::KeywordKind::Gravestorm if spec.param.is_none() && is_spell => {
            program.triggered.push(TriggeredAbility::spell_copies(
                ctx.alloc_triggered_id(),
                CastCopyKeyword::Gravestorm,
            ));
            Ok(())
        }
        v2::KeywordKind::Affinity => {
            let Some(v2::KeywordParam::Filter(flt)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:affinity-param"));
            };
            if flt.any_card || flt.any_spell || flt.is_ability {
                return Err(LoweringError::Unsupported("v2:kw:affinity-non-permanent"));
            }
            let subj = v2::SubjectRef::Each(flt.clone());
            let mut sel = lower_permanent_selector(&subj, ctx)?;
            if sel.controller != ControllerSelector::Any || sel.owner.is_some() {
                return Err(LoweringError::Unsupported("v2:kw:affinity-controller"));
            }
            sel.controller = ControllerSelector::SourceController;
            program
                .cast_reductions
                .push(CastReduction::Affinity(Box::new(sel)));
            Ok(())
        }
        v2::KeywordKind::Undaunted if spec.param.is_none() => {
            program.cast_reductions.push(CastReduction::Undaunted);
            Ok(())
        }

        // Combat & spell-cast triggered keywords
        v2::KeywordKind::Prowess if spec.param.is_none() => {
            push_combat_kw(program, ctx, CombatTriggerKeyword::Prowess);
            Ok(())
        }
        v2::KeywordKind::Exalted if spec.param.is_none() => {
            program
                .triggered
                .push(TriggeredAbility::exalted(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Extort if spec.param.is_none() => {
            program
                .triggered
                .push(TriggeredAbility::extort(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Flanking if spec.param.is_none() => {
            push_combat_kw(program, ctx, CombatTriggerKeyword::Flanking);
            Ok(())
        }
        v2::KeywordKind::BattleCry if spec.param.is_none() => {
            push_combat_kw(program, ctx, CombatTriggerKeyword::BattleCry);
            Ok(())
        }
        v2::KeywordKind::Melee if spec.param.is_none() => {
            push_combat_kw(program, ctx, CombatTriggerKeyword::Melee);
            Ok(())
        }
        v2::KeywordKind::DoubleTeam if spec.param.is_none() => {
            push_combat_kw(program, ctx, CombatTriggerKeyword::DoubleTeam);
            Ok(())
        }
        v2::KeywordKind::Intensity => {
            if let Some(v2::KeywordParam::Number(n)) = &spec.param {
                program.starting_intensity = u32::from(*n);
            }
            Ok(())
        }
        v2::KeywordKind::Dethrone if spec.param.is_none() => {
            push_combat_kw(program, ctx, CombatTriggerKeyword::Dethrone);
            Ok(())
        }
        v2::KeywordKind::Training if spec.param.is_none() => {
            push_combat_kw(program, ctx, CombatTriggerKeyword::Training);
            Ok(())
        }
        v2::KeywordKind::Ingest if spec.param.is_none() => {
            push_combat_kw(program, ctx, CombatTriggerKeyword::Ingest);
            Ok(())
        }
        v2::KeywordKind::Afflict => {
            let n = extract_number(&spec.param, "v2:kw:afflict-param")?;
            push_combat_kw(
                program,
                ctx,
                CombatTriggerKeyword::Afflict(i64::from(n).into()),
            );
            Ok(())
        }
        v2::KeywordKind::Annihilator => {
            let n = extract_number(&spec.param, "v2:kw:annihilator-param")?;
            program.triggered.push(TriggeredAbility::annihilator(
                ctx.alloc_triggered_id(),
                i64::from(n).into(),
            ));
            Ok(())
        }
        v2::KeywordKind::Bushido => {
            let n = extract_number(&spec.param, "v2:kw:bushido-param")?;
            push_combat_kw(
                program,
                ctx,
                CombatTriggerKeyword::Bushido(i64::from(n).into()),
            );
            Ok(())
        }
        v2::KeywordKind::Frenzy => {
            let n = extract_number(&spec.param, "v2:kw:frenzy-param")?;
            push_combat_kw(
                program,
                ctx,
                CombatTriggerKeyword::Frenzy(i64::from(n).into()),
            );
            Ok(())
        }
        v2::KeywordKind::Mobilize => {
            if let Some(v2::KeywordParam::VariableXBound(expr)) = &spec.param {
                let mut body_acc = super::ctx::BodyAcc::new();
                let effects = vec![
                    v2::Effect::CreateToken {
                        controller: v2::PlayerRef::You,
                        count: expr.as_ref().clone(),
                        spec: v2::TokenSpec::Creature {
                            power: Some(v2::ValueExpr::Const(1)),
                            toughness: Some(v2::ValueExpr::Const(1)),
                            colors: spellwake_oracle_compiler::ast::ColorMask::RED,
                            un_colors: Vec::new(),
                            card_types: spellwake_oracle_compiler::ast::CardTypeMask::CREATURE,
                            supertypes: spellwake_oracle_compiler::ast::SupertypeMask::EMPTY,
                            subtypes: vec!["Warrior".to_owned()],
                            keywords: Vec::new(),
                            abilities: Vec::new(),
                            name: None,
                            chosen_color: false,
                            chosen_creature_type: false,
                            name_choices: Vec::new(),
                        },
                        modifiers: v2::EntryModifiers {
                            tapped: true,
                            attacking: true,
                            face_down: false,
                            cloak: false,
                            airbend: false,
                            transformed: false,
                            combined_into_one: false,
                            as_shields: false,
                            with_counter: None,
                            attached_to: None,
                            blocking: None,
                            attacking_defender: None,
                        },
                    },
                    v2::Effect::DelayedTrigger {
                        trigger: v2::DelayedTriggerKind::Step {
                            step: spellwake_oracle_compiler::ast::TurnStepAst::EndStep,
                            owner: v2::StepOwner::Next,
                        },
                        body: vec![v2::Effect::ZoneOp {
                            actor: v2::PlayerRef::You,
                            op: v2::ZoneOpKind::Sacrifice,
                            subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them),
                            from: Vec::new(),
                            to: None,
                            modifiers: v2::EntryModifiers::default(),
                            except: None,
                            count: None,
                        }],
                    },
                ];
                let prev_in_trig = ctx.in_trigger;
                let prev_self_ant = ctx.self_antecedent;
                ctx.in_trigger = true;
                ctx.self_antecedent = true;
                let res =
                    crate::v2_lowering::effect::lower_effects_into(&effects, &mut body_acc, ctx);
                ctx.in_trigger = prev_in_trig;
                ctx.self_antecedent = prev_self_ant;
                res?;
                let body = body_acc.into_body()?;
                program.triggered.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::attacks(
                        ObjectFilter::self_object(),
                        AttackTriggerMode::Individual {
                            capture_defender: true,
                        },
                    ),
                    grouping: TriggerGrouping::EachOccurrence,
                    body,
                });
                return Ok(());
            }
            let n = extract_number(&spec.param, "v2:kw:mobilize-param")?;
            push_combat_kw(
                program,
                ctx,
                CombatTriggerKeyword::Mobilize(i64::from(n).into()),
            );
            Ok(())
        }
        v2::KeywordKind::Poisonous => {
            let n = extract_number(&spec.param, "v2:kw:poisonous-param")?;
            push_combat_kw(
                program,
                ctx,
                CombatTriggerKeyword::Poisonous(i64::from(n).into()),
            );
            Ok(())
        }
        v2::KeywordKind::Rampage => {
            let n = extract_number(&spec.param, "v2:kw:rampage-param")?;
            push_combat_kw(
                program,
                ctx,
                CombatTriggerKeyword::Rampage(i64::from(n).into()),
            );
            Ok(())
        }
        v2::KeywordKind::Renown => {
            let n = extract_number(&spec.param, "v2:kw:renown-param")?;
            push_combat_kw(
                program,
                ctx,
                CombatTriggerKeyword::Renown(i64::from(n).into()),
            );
            Ok(())
        }

        // Counter & growth & transfer keywords
        v2::KeywordKind::Undying if spec.param.is_none() => {
            program
                .triggered
                .push(CounterKeyword::Undying.ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Persist if spec.param.is_none() => {
            program
                .triggered
                .push(CounterKeyword::Persist.ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Vanishing => {
            let n = match &spec.param {
                None => None,
                Some(v2::KeywordParam::Number(v)) => Some(u32::from(*v)),
                _ => return Err(LoweringError::Unsupported("v2:kw:vanishing-param")),
            };
            program
                .triggered
                .push(CounterKeyword::Vanishing(n).ability(ctx.alloc_triggered_id()));
            program
                .triggered
                .push(CounterKeyword::VanishingLastCounter.ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Fading => {
            let n = extract_number(&spec.param, "v2:kw:fading-param")?;
            program
                .triggered
                .push(CounterKeyword::Fading(u32::from(n)).ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Evolve if spec.param.is_none() => {
            program
                .triggered
                .push(GrowthKeyword::Evolve.ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Mentor if spec.param.is_none() => {
            program
                .triggered
                .push(GrowthKeyword::Mentor.ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Increment if spec.param.is_none() => {
            program
                .triggered
                .push(GrowthKeyword::Increment.ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Modular => {
            let n = extract_number(&spec.param, "v2:kw:modular-param")?;
            let tk = TransferKeyword::Modular(u32::from(n));
            if n > 0
                && let Some(entry) = tk.entry()
            {
                program.entry_counter_abilities.push(entry);
            }
            program.triggered.push(tk.ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Graft => {
            let n = extract_number(&spec.param, "v2:kw:graft-param")?;
            let tk = TransferKeyword::Graft(u32::from(n));
            if let Some(entry) = tk.entry() {
                program.entry_counter_abilities.push(entry);
            }
            program.triggered.push(tk.ability(ctx.alloc_triggered_id()));
            Ok(())
        }
        v2::KeywordKind::Soulshift => {
            let n = extract_number(&spec.param, "v2:kw:soulshift-param")?;
            program
                .triggered
                .push(TransferKeyword::Soulshift(u32::from(n)).ability(ctx.alloc_triggered_id()));
            Ok(())
        }

        // Token keywords (Afterlife, Fabricate, Living Weapon, For Mirrodin!, Job Select)
        v2::KeywordKind::Afterlife => {
            let n = extract_number(&spec.param, "v2:kw:afterlife-param")?;
            let ab = TokenKeyword::Afterlife
                .ability(ctx.alloc_triggered_id(), i64::from(n).into(), ctx.vocab)
                .map_err(|_| LoweringError::Unsupported("v2:kw:afterlife-vocab"))?;
            program.triggered.push(ab);
            Ok(())
        }
        v2::KeywordKind::Fabricate => {
            let n = extract_number(&spec.param, "v2:kw:fabricate-param")?;
            let ab = TokenKeyword::Fabricate
                .ability(ctx.alloc_triggered_id(), i64::from(n).into(), ctx.vocab)
                .map_err(|_| LoweringError::Unsupported("v2:kw:fabricate-vocab"))?;
            program.triggered.push(ab);
            Ok(())
        }
        v2::KeywordKind::LivingWeapon
        | v2::KeywordKind::ForMirrodin
        | v2::KeywordKind::JobSelect
            if spec.param.is_none() =>
        {
            program
                .triggered
                .push(build_token_attach_keyword_trigger(spec.kind, ctx)?);
            Ok(())
        }

        // Toxic / Bloodthirst / Sunburst / Devour / Amplify / Ravenous / Tribute / Riot / Unleash
        v2::KeywordKind::Toxic => {
            let n = extract_number(&spec.param, "v2:kw:toxic-param")?;
            program.printed_toxic = Some(match &program.printed_toxic {
                Some(prev) => prev.plus(&i64::from(n).into()),
                None => i64::from(n).into(),
            });
            Ok(())
        }
        v2::KeywordKind::Bloodthirst => match &spec.param {
            Some(v2::KeywordParam::VariableX) => {
                program
                    .entry_counter_abilities
                    .push(EntryCounterAbility::BloodthirstX);
                Ok(())
            }
            Some(v2::KeywordParam::Number(n)) => {
                program
                    .entry_counter_abilities
                    .push(EntryCounterAbility::Bloodthirst(i64::from(*n).into()));
                Ok(())
            }
            _ => Err(LoweringError::Unsupported("v2:kw:bloodthirst-param")),
        },
        v2::KeywordKind::Sunburst if spec.param.is_none() => {
            program
                .entry_counter_abilities
                .push(EntryCounterAbility::Sunburst);
            Ok(())
        }
        v2::KeywordKind::Devour => match &spec.param {
            Some(v2::KeywordParam::FilterAndNumber(flt, v2::ValueExpr::Const(n))) if *n > 0 => {
                let mult = u8::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:devour-param"))?;
                let eng_flt = super::filter::lower_object_filter(flt, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:devour-param"))?;
                program
                    .entry_counter_abilities
                    .push(EntryCounterAbility::DevourFiltered {
                        filter: Box::new(eng_flt),
                        multiplier: Some(mult),
                    });
                Ok(())
            }
            Some(v2::KeywordParam::VariableXBound(val)) => {
                if let v2::ValueExpr::Count(flt) = val.as_ref()
                    && flt.predicates.iter().any(|p| {
                        matches!(
                            p,
                            v2::FilterPredicate::AffectedByPriorAction(
                                v2::PriorActionKind::SacrificedThisWay
                            )
                        )
                    })
                {
                    program
                        .entry_counter_abilities
                        .push(EntryCounterAbility::DevourFiltered {
                            filter: Box::new(ObjectFilter::creature()),
                            multiplier: None,
                        });
                    return Ok(());
                }
                Err(LoweringError::Unsupported("v2:kw:devour-param"))
            }
            _ => {
                let n = extract_positive_u8(&spec.param, "v2:kw:devour-param")?;
                program
                    .entry_counter_abilities
                    .push(EntryCounterAbility::Devour(n));
                Ok(())
            }
        },
        v2::KeywordKind::Amplify if !is_spell => {
            let n = extract_positive_u8(&spec.param, "v2:kw:amplify-param")?;
            program
                .entry_counter_abilities
                .push(EntryCounterAbility::Amplify(n));
            Ok(())
        }
        v2::KeywordKind::Ravenous if spec.param.is_none() => {
            program
                .entry_counter_abilities
                .push(EntryCounterAbility::ChosenXPlusOne);
            let mut trig_cond = TriggerSpec::self_enters();
            trig_cond.intervening_if = Some(EngineConditionExpr::Resolution(Box::new(
                ResolutionCondition {
                    left: EngineValueExpr::EventValue(EventValueKind::EnteredKickerX),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::literal(5),
                },
            )));
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: trig_cond,
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        EngineValueExpr::literal(1),
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Tribute if !is_spell => {
            let n = extract_positive_u8(&spec.param, "v2:kw:tribute-param")?;
            let ProgramKind::Permanent(def) = &mut program.kind else {
                return Err(LoweringError::Unsupported("v2:kw:tribute-non-permanent"));
            };
            if def.entry_tap.replace(EntryTap::Tribute(n)).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-entry-tap"));
            }
            Ok(())
        }
        v2::KeywordKind::Riot if spec.param.is_none() && !is_spell => {
            let ProgramKind::Permanent(def) = &mut program.kind else {
                return Err(LoweringError::Unsupported("v2:kw:riot-non-permanent"));
            };
            if def.entry_tap.replace(EntryTap::Riot).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-entry-tap"));
            }
            Ok(())
        }
        v2::KeywordKind::Unleash if spec.param.is_none() && !is_spell => {
            let ProgramKind::Permanent(def) = &mut program.kind else {
                return Err(LoweringError::Unsupported("v2:kw:unleash-non-permanent"));
            };
            if def.entry_tap.replace(EntryTap::Unleash).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-entry-tap"));
            }
            push_static(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        plus_one_counter: true,
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::CannotBlock,
                    )]),
                },
            );
            Ok(())
        }

        // Soulbond / Exploit / Myriad / Enlist / Provoke / Hideaway / Absorb / LivingMetal / Ascend
        v2::KeywordKind::Soulbond if spec.param.is_none() => {
            for entrant_only in [false, true] {
                program.triggered.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::keyword(TriggerKeywordEvent::Soulbond { entrant_only }),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutateObject(Box::new(
                            MutateObjectSpec::soulbond_pair(entrant_only),
                        ))],
                    ),
                });
            }
            Ok(())
        }
        v2::KeywordKind::Exploit if spec.param.is_none() => {
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_enters(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::OptionalSequence {
                            chooser: ResolvingPlayer::Controller,
                            instructions: 2,
                        },
                        Instruction::ZoneOp(Box::new(ZoneOpSpec::sacrifice(
                            AffectedPlayers::One(ResolvingPlayer::Controller),
                            EngineValueExpr::literal(1),
                            PermanentTypeFilter {
                                any_types: BTreeSet::new(),
                                required_types: BTreeSet::from([CardType::Creature]),
                                forbidden_types: BTreeSet::new(),
                                object_filter: None,
                            },
                        ))),
                        Instruction::UpdateStateTrack {
                            key: Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                                scope: spellwake_engine::toolbox::StateTrackScope::Object(
                                    Box::new(ObjectQuery::LastMoved),
                                ),
                                name: "exploited".to_owned(),
                            }),
                            op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                                EngineValueExpr::literal(1),
                            )),
                        },
                    ],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Myriad if spec.param.is_none() => {
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::attacks(
                    ObjectFilter::self_object(),
                    AttackTriggerMode::Individual {
                        capture_defender: true,
                    },
                ),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::MutateObject(Box::new(MutateObjectSpec::myriad())),
                        Instruction::ScheduleDelayedStepTrigger {
                            step: spellwake_engine::turn::StepTarget::Exact(Step::EndCombat),
                            own_step_only: false,
                            step_owner: None,
                            skip_current_turn: false,
                            expires_end_of_turn: false,
                            body: Box::new(ExecutableBody::new(
                                BodyTarget::None,
                                vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                                    ObjectQuery::CreatedTokens,
                                    ZoneDest::exile(),
                                )))],
                            )),
                        },
                    ],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Enlist if spec.param.is_none() && !is_spell => {
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_attacks(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::enlist(),
                    ))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Provoke if spec.param.is_none() && !is_spell => {
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::attacks(
                    ObjectFilter::self_object(),
                    AttackTriggerMode::Individual {
                        capture_defender: true,
                    },
                ),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::filtered_permanent(ObjectFilter::creature().of_related_player()),
                    vec![
                        Instruction::OptionalSequence {
                            chooser: ResolvingPlayer::Controller,
                            instructions: 2,
                        },
                        Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Targets,
                            ObjectMutation::TapState(TapStateOp::Set(false)),
                        ))),
                        Instruction::ApplyContinuous(Box::new(
                            ApplyContinuousSpec::resolved_parts(
                                ObjectQuery::Targets,
                                ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                                    BlockingRestriction::MustBlockSource,
                                )]),
                                ResolvedDuration::UntilEndOfTurn,
                            ),
                        )),
                    ],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Hideaway if !is_spell => {
            let n = extract_positive_u8(&spec.param, "v2:kw:hideaway-param")?;
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_enters(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    ZoneOpSpec::look_top_choose_instructions(
                        ResolvingPlayer::Controller,
                        ResolvingPlayer::Controller,
                        EngineValueExpr::literal(i64::from(n)),
                        None,
                        1,
                        false,
                        LookTopKeepDest::ExileLinked {
                            face_down: true,
                            playable: false,
                            free: false,
                            cast_only: false,
                            any_color: false,
                            duration: ResolvedDuration::NoStatedDuration,
                        },
                        LookTopRestDest::BottomRandom,
                        false,
                        false,
                        false,
                        None,
                    ),
                ),
            });
            push_static(
                program,
                StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission: CastPermissionRule::LookAtSourceExiledCards,
                },
            );
            Ok(())
        }
        v2::KeywordKind::Absorb if !is_spell => {
            let n = extract_positive_u8(&spec.param, "v2:kw:absorb-param")?;
            push_static(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::ModifyDamage {
                        source: None,
                        source_controller: PlayerRelation::AnyParticipant,
                        recipient: StaticDamageRecipient::SelfObject,
                        kind: StaticDamageKind::Any,
                        op: StaticDamageOp::PreventUpTo(n),
                    },
                },
            );
            Ok(())
        }
        v2::KeywordKind::LivingMetal if spec.param.is_none() && !is_spell => {
            push_static(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        source_condition: Some(
                            spellwake_engine::toolbox::ConditionExpr::controllers_turn(),
                        ),
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Add(BTreeSet::from([CardType::Creature])),
                        subtypes: SubtypeOperation::Keep,
                    })]),
                },
            );
            Ok(())
        }
        v2::KeywordKind::Ascend if spec.param.is_none() => {
            if is_spell {
                let ProgramKind::Spell(spell) = &mut program.kind else {
                    return Err(LoweringError::Unsupported("v2:kw:ascend-not-spell"));
                };
                let ascend_op = Instruction::MutatePlayer(Box::new(MutatePlayerSpec::ascend()));
                if let Some(modes) = &mut spell.modes {
                    if let Some(prefix) = &mut modes.prefix {
                        prefix.instructions.insert(0, ascend_op);
                        for op in &mut prefix.instructions[1..] {
                            op.shift_jumps(1, 0);
                        }
                    } else {
                        modes.prefix = Some(Box::new(ExecutableBody::new(
                            BodyTarget::None,
                            vec![ascend_op],
                        )));
                    }
                } else {
                    spell.body.instructions.insert(0, ascend_op);
                    for op in &mut spell.body.instructions[1..] {
                        op.shift_jumps(1, 0);
                    }
                }
                Ok(())
            } else {
                push_static(
                    program,
                    StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::ThresholdDesignation(
                            spellwake_engine::characteristics::ThresholdDesignation::CitysBlessing,
                        ),
                    },
                );
                Ok(())
            }
        }

        // Outlast / LevelUp / Scavenge / Transmute / Transfigure / Reinforce / Encore / Embalm / Eternalize
        v2::KeywordKind::Outlast => {
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:outlast-cost")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility {
                id,
                mana_cost: mana,
                source_cost: SourceCost::Tap,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Source,
                        ObjectMutation::Counters(CounterOp::Add {
                            kind: EngineCounterKind::PlusOne,
                            amount: EngineValueExpr::literal(1),
                        }),
                    )))],
                ),
            });
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            Ok(())
        }
        v2::KeywordKind::LevelUp => {
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:level-up-cost")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility {
                id,
                mana_cost: mana,
                source_cost: SourceCost::None,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Source,
                        ObjectMutation::Counters(CounterOp::Add {
                            kind: EngineCounterKind::Level,
                            amount: EngineValueExpr::literal(1),
                        }),
                    )))],
                ),
            });
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            Ok(())
        }
        v2::KeywordKind::Scavenge => {
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:scavenge-cost")?;
            let power_expr = match program
                .permanent()
                .and_then(|p| p.printed_pt.as_ref())
                .map(|pt| &pt.power)
            {
                Some(PrintedStat::Number(n)) => EngineValueExpr::Literal(n.clone()),
                Some(PrintedStat::Star { .. }) => EngineValueExpr::ObjectStat {
                    subject: spellwake_engine::program::ValueObjectRef::AbilitySource,
                    stat: spellwake_engine::program::ObjectStatKind::Power,
                },
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:kw:scavenge-non-numeric-power",
                    ));
                }
            };
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            program.activated.push(ActivatedAbility {
                id,
                mana_cost: mana,
                source_cost: SourceCost::Exile {
                    tap_source: false,
                    from_graveyard: true,
                },
                body: ExecutableBody::new(
                    BodyTarget::SINGLE_CREATURE,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Targets,
                        ObjectMutation::Counters(CounterOp::Add {
                            kind: EngineCounterKind::PlusOne,
                            amount: power_expr,
                        }),
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Transmute => {
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:transmute-cost")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program
                .activated
                .push(ActivatedAbility::transmute(id, mana, program.mana_value()));
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            Ok(())
        }
        v2::KeywordKind::Transfigure if !is_spell => {
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:transfigure-cost")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility {
                id,
                mana_cost: mana,
                source_cost: SourceCost::Sacrifice,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::SearchLibrary {
                        filter: Box::new(
                            LibrarySearch::to_battlefield(
                                SearchCardMatcher::CardTypes(BTreeSet::from([CardType::Creature])),
                                false,
                            )
                            .with_destination(SearchDestination::Battlefield {
                                tapped: false,
                                post_entry: SearchBattlefieldPostEntry::Transfigure,
                            })
                            .with_mana_value(SearchManaValue::Exact(program.mana_value())),
                        ),
                    }],
                ),
            });
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            Ok(())
        }
        v2::KeywordKind::Reinforce => match &spec.param {
            Some(v2::KeywordParam::NumberAndCost(n, costs)) => {
                if *n == 0 {
                    return Err(LoweringError::Unsupported("v2:kw:reinforce-zero"));
                }
                let (mana, hybrids, extra_costs) =
                    extract_keyword_activation_cost(costs, ctx, "v2:kw:reinforce-cost")?;
                let id = ctx.alloc_activated_id();
                if !hybrids.is_empty() {
                    program.activation_tables.hybrid_symbols.insert(id, hybrids);
                }
                if !extra_costs.is_empty() {
                    program
                        .activation_tables
                        .extra_costs
                        .insert(id, extra_costs);
                }
                program
                    .activated
                    .push(ActivatedAbility::reinforce(id, mana, i64::from(*n).into()));
                Ok(())
            }
            Some(v2::KeywordParam::Cost(costs)) => {
                if costs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:reinforce-cost"));
                }
                let mut mana = ManaCost::free();
                let mut x_symbols: u8 = 0;
                let mut hybrids = Vec::new();
                let mut snow_mana: u8 = 0;
                let mut extra_costs = vec![ExtraActivationCost::SourceAction(
                    spellwake_engine::activated::SourceActivationCost::Discard,
                )];
                for atom in costs {
                    match atom {
                        v2::Cost::Mana(mc)
                            if !crate::v2_lowering::cost::is_energy_only_mana_symbols(mc) =>
                        {
                            let (part, x, hybs, snow) = lower_v2_mana_cost(mc)
                                .map_err(|_| LoweringError::Unsupported("v2:kw:reinforce-cost"))?;
                            merge_mana_cost(&mut mana, &part);
                            x_symbols = x_symbols
                                .checked_add(x)
                                .ok_or(LoweringError::Unsupported("v2:kw:reinforce-cost"))?;
                            hybrids.extend(hybs);
                            snow_mana = snow_mana
                                .checked_add(snow)
                                .ok_or(LoweringError::Unsupported("v2:kw:reinforce-cost"))?;
                        }
                        v2::Cost::PayAnyAmountLife => {
                            return Err(LoweringError::Unsupported("v2:kw:reinforce-cost"));
                        }
                        other => {
                            let lowered = lower_extra_cost_atom(other, ctx)
                                .map_err(|_| LoweringError::Unsupported("v2:kw:reinforce-cost"))?;
                            if is_battlefield_only_source_cost(&lowered)
                                || extra_cost_uses_x(&lowered)
                            {
                                return Err(LoweringError::Unsupported("v2:kw:reinforce-cost"));
                            }
                            extra_costs.push(lowered);
                        }
                    }
                }
                if x_symbols == 0 {
                    return Err(LoweringError::Unsupported("v2:kw:reinforce-param"));
                }
                if let Some(nz) = NonZeroU8::new(snow_mana) {
                    extra_costs.push(ExtraActivationCost::PaySnowMana(nz));
                }
                let id = ctx.alloc_activated_id();
                if !hybrids.is_empty() {
                    program.activation_tables.hybrid_symbols.insert(id, hybrids);
                }
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
                program.activated.push(ActivatedAbility {
                    id,
                    mana_cost: mana,
                    source_cost: SourceCost::GenericX {
                        symbols: x_symbols,
                        tap_source: false,
                        from_graveyard: false,
                    },
                    body: ExecutableBody::new(
                        BodyTarget::SINGLE_CREATURE,
                        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Targets,
                            ObjectMutation::Counters(CounterOp::Add {
                                kind: EngineCounterKind::PlusOne,
                                amount: EngineValueExpr::chosen_x(),
                            }),
                        )))],
                    ),
                });
                Ok(())
            }
            _ => Err(LoweringError::Unsupported("v2:kw:reinforce-param")),
        },
        v2::KeywordKind::Encore => {
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:encore-cost")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility {
                id,
                mana_cost: mana,
                source_cost: SourceCost::Exile {
                    tap_source: false,
                    from_graveyard: true,
                },
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::StackOp(Box::new(StackOpSpec::encore()))],
                ),
            });
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            Ok(())
        }
        v2::KeywordKind::Embalm | v2::KeywordKind::Eternalize if !is_spell => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:embalm-param"));
            };
            let (mana_cost, hybrids, extra_costs) =
                extract_keyword_activation_cost(costs, ctx, "v2:kw:embalm-source-cost")?;
            let zombie = ctx
                .vocab
                .resolve_label("Zombie")
                .ok_or(LoweringError::Unsupported("v2:kw:zombie-subtype-missing"))?;
            let is_eternalize = spec.kind == v2::KeywordKind::Eternalize;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost: SourceCost::Exile {
                    tap_source: false,
                    from_graveyard: true,
                },
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::create_token_copy(
                            ObjectQuery::Source,
                            Box::new(TokenCopySpec {
                                count: EngineValueExpr::literal(1),
                                recipients: TokenRecipients::Controller,
                                enters_tapped: false,
                                enters_attacking: false,
                                haste: false,
                                sacrifice_at_end_step: false,
                                exile_at_end_step: false,
                                nonlegendary: false,
                                extra_types: BTreeSet::new(),
                                extra_subtypes: BTreeSet::from([zombie]),
                                extra_keywords: BTreeSet::new(),
                                override_pt: is_eternalize.then_some((4.into(), 4.into())),
                                extra_colors: BTreeSet::new(),
                                override_colors: Some(BTreeSet::from([if is_eternalize {
                                    Color::Black
                                } else {
                                    Color::White
                                }])),
                                strip_mana_cost: true,
                                defender_scope: AttackingDefenderScope::AnyLegal,
                                extra_activated: Vec::new(),
                                extra_triggered: Vec::new(),
                                extra_static: Vec::new(),
                                extra_mana: Vec::new(),
                                extra_counters: Vec::new(),
                                keep_name: false,
                                replace_subtypes: false,
                                replace_types: false,
                                extra_supertypes: BTreeSet::new(),
                                override_name: None,
                                attach_to: None,
                                mod_ext: TokenCopyModification {
                                    from_embalm: !is_eternalize,
                                    ..TokenCopyModification::default()
                                },
                            }),
                        ),
                    ))],
                ),
            });
            Ok(())
        }

        // Echo / CumulativeUpkeep / Recover / Ripple / Demonstrate
        v2::KeywordKind::Echo => match &spec.param {
            None => {
                let mana = program
                    .printed_mana_cost()
                    .cloned()
                    .ok_or(LoweringError::Unsupported("v2:kw:echo-no-cost"))?;
                program
                    .triggered
                    .push(UpkeepKeyword::Echo.ability(ctx.alloc_triggered_id(), mana));
                Ok(())
            }
            Some(_) if extract_single_fixed_mana(&spec.param, "v2:kw:echo-cost").is_ok() => {
                let mana = extract_single_fixed_mana(&spec.param, "v2:kw:echo-cost")?;
                program
                    .triggered
                    .push(UpkeepKeyword::Echo.ability(ctx.alloc_triggered_id(), mana));
                Ok(())
            }
            Some(v2::KeywordParam::Cost(costs)) => {
                program
                    .triggered
                    .push(lower_non_mana_echo_trigger(costs, ctx)?);
                Ok(())
            }
            Some(_) => Err(LoweringError::Unsupported("v2:kw:echo-cost")),
        },
        v2::KeywordKind::CumulativeUpkeep => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:cum-upkeep-non-mana"));
            };
            program
                .triggered
                .push(lower_cumulative_upkeep_trigger(costs, ctx)?);
            Ok(())
        }
        v2::KeywordKind::Recover => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:recover-cost"));
            };
            program.triggered.push(lower_recover_trigger(costs, ctx)?);
            Ok(())
        }
        v2::KeywordKind::Ripple => {
            let n = extract_positive_u8(&spec.param, "v2:kw:ripple-param")?;
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_cast(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutatePlayer(Box::new(
                        MutatePlayerSpec::ripple(n),
                    ))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Demonstrate if spec.param.is_none() => {
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_cast(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutatePlayer(Box::new(
                        MutatePlayerSpec::demonstrate(),
                    ))],
                ),
            });
            Ok(())
        }

        // Firebending / Offspring / Squad
        v2::KeywordKind::Firebending => {
            let amount = match &spec.param {
                Some(v2::KeywordParam::Number(n)) if *n > 0 => {
                    EngineValueExpr::literal(i64::from(*n))
                }
                Some(v2::KeywordParam::VariableX) => EngineValueExpr::ObjectStat {
                    subject: ValueObjectRef::AbilitySource,
                    stat: ObjectStatKind::Power,
                },
                Some(v2::KeywordParam::VariableXBound(expr)) => {
                    crate::v2_lowering::value::lower_value_expr(expr, ctx)?
                }
                _ => return Err(LoweringError::Unsupported("v2:kw:firebending-param")),
            };
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::attacks(
                    ObjectFilter::self_object(),
                    AttackTriggerMode::Individual {
                        capture_defender: false,
                    },
                ),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutatePlayer(Box::new(
                        MutatePlayerSpec::add_mana(
                            ResolvingPlayer::Controller,
                            EffectManaYield::RetainedUntilEndOfCombat {
                                kind: ManaType::Red,
                                amount,
                                firebend: true,
                            },
                        ),
                    ))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Offspring if !is_spell => {
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:offspring-cost")?;
            program.has_offspring = true;
            program
                .additional_cast_costs
                .push(AdditionalCastCost::Kicker(mana));
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::new(TriggerEvent::Enters {
                    subject: ObjectFilter::self_object(),
                    from_zone: TriggerFromZone::Any,
                    cast_origin: Some(CastEntryKind::Kicked),
                    attached_to_creature: false,
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::create_token_copy(
                            ObjectQuery::Source,
                            Box::new(TokenCopySpec {
                                count: EngineValueExpr::literal(1),
                                recipients: TokenRecipients::Controller,
                                enters_tapped: false,
                                enters_attacking: false,
                                haste: false,
                                sacrifice_at_end_step: false,
                                exile_at_end_step: false,
                                nonlegendary: false,
                                extra_types: BTreeSet::new(),
                                extra_subtypes: BTreeSet::new(),
                                extra_keywords: BTreeSet::new(),
                                override_pt: Some((1.into(), 1.into())),
                                extra_colors: BTreeSet::new(),
                                override_colors: None,
                                strip_mana_cost: false,
                                defender_scope: AttackingDefenderScope::AnyLegal,
                                extra_activated: Vec::new(),
                                extra_triggered: Vec::new(),
                                extra_static: Vec::new(),
                                extra_mana: Vec::new(),
                                extra_counters: Vec::new(),
                                keep_name: false,
                                replace_subtypes: false,
                                replace_types: false,
                                extra_supertypes: BTreeSet::new(),
                                override_name: None,
                                attach_to: None,
                                mod_ext: TokenCopyModification::default(),
                            }),
                        ),
                    ))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Squad if !is_spell => {
            let cost = if let Ok(mana) = extract_single_fixed_mana(&spec.param, "v2:kw:squad-cost")
            {
                AdditionalCastCost::Multikicker(mana)
            } else {
                let (mana, hybrids, extra) =
                    extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:squad-cost")?;
                if !hybrids.is_empty() || extra.is_empty() {
                    return Err(LoweringError::Unsupported("v2:kw:squad-cost"));
                }
                AdditionalCastCost::MultikickerExtra { mana, extra }
            };
            let idx = program.additional_cast_costs.len();
            program.additional_cast_costs.push(cost);
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::new(TriggerEvent::Enters {
                    subject: ObjectFilter::self_object(),
                    from_zone: TriggerFromZone::Any,
                    cast_origin: Some(CastEntryKind::Kicked),
                    attached_to_creature: false,
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::create_token_copy(
                            ObjectQuery::Source,
                            Box::new(TokenCopySpec {
                                count: EngineValueExpr::event(EventValueKind::EnteredKickerCount(
                                    idx,
                                )),
                                recipients: TokenRecipients::Controller,
                                enters_tapped: false,
                                enters_attacking: false,
                                haste: false,
                                sacrifice_at_end_step: false,
                                exile_at_end_step: false,
                                nonlegendary: false,
                                extra_types: BTreeSet::new(),
                                extra_subtypes: BTreeSet::new(),
                                extra_keywords: BTreeSet::new(),
                                override_pt: None,
                                extra_colors: BTreeSet::new(),
                                override_colors: None,
                                strip_mana_cost: false,
                                defender_scope: AttackingDefenderScope::AnyLegal,
                                extra_activated: Vec::new(),
                                extra_triggered: Vec::new(),
                                extra_static: Vec::new(),
                                extra_mana: Vec::new(),
                                extra_counters: Vec::new(),
                                keep_name: false,
                                replace_subtypes: false,
                                replace_types: false,
                                extra_supertypes: BTreeSet::new(),
                                override_name: None,
                                attach_to: None,
                                mod_ext: TokenCopyModification::default(),
                            }),
                        ),
                    ))],
                ),
            });
            Ok(())
        }

        // Spell-flag keywords: Gift, Casualty, Conspire, Dredge, Assist, Cipher, Splice, Escalate, Spree, Tiered
        v2::KeywordKind::Gift => {
            let Some(v2::KeywordParam::Gift(g)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:gift-param"));
            };
            let kind = match g {
                v2::GiftKind::Card => GiftKind::Card,
                v2::GiftKind::Treasure => GiftKind::Treasure,
                v2::GiftKind::Food => GiftKind::Food,
                v2::GiftKind::TappedFish => GiftKind::TappedFish,
                v2::GiftKind::ExtraTurn => GiftKind::ExtraTurn,
                v2::GiftKind::Octopus => GiftKind::Octopus,
                v2::GiftKind::Monarchy => GiftKind::Monarchy,
            };
            if program.gift.replace(kind).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-gift"));
            }
            Ok(())
        }
        v2::KeywordKind::Casualty => {
            let threshold = match &spec.param {
                Some(v2::KeywordParam::VariableX) => {
                    spellwake_engine::program::CasualtyThreshold::VariableX
                }
                _ => spellwake_engine::program::CasualtyThreshold::Fixed(extract_positive_u8(
                    &spec.param,
                    "v2:kw:casualty-param",
                )?),
            };
            if program
                .casualty
                .replace(spellwake_engine::program::CasualtySpec {
                    threshold,
                    copy_nonlegendary: false,
                    copy_starting_loyalty_from_x: false,
                })
                .is_some()
            {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-casualty"));
            }
            Ok(())
        }
        v2::KeywordKind::Conspire if spec.param.is_none() => {
            program.conspire = true;
            Ok(())
        }
        v2::KeywordKind::Dredge => {
            let n = extract_positive_u8(&spec.param, "v2:kw:dredge-param")?;
            if program.dredge.replace(n).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-dredge"));
            }
            Ok(())
        }
        v2::KeywordKind::Assist if spec.param.is_none() => {
            program.assist = true;
            Ok(())
        }
        v2::KeywordKind::Cipher if spec.param.is_none() => {
            program.cipher = true;
            Ok(())
        }
        v2::KeywordKind::Splice if is_spell || program.supports_splice_text() => {
            let Some(v2::KeywordParam::FilterAndCost(flt, costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:splice-param"));
            };
            let quality =
                if flt.subtypes.len() == 1 && flt.subtypes[0].eq_ignore_ascii_case("arcane") {
                    SpliceQuality::Arcane
                } else if flt.any_types == AstCardTypeMask::INSTANT.union(AstCardTypeMask::SORCERY)
                    && flt.subtypes.is_empty()
                {
                    SpliceQuality::InstantOrSorcery
                } else {
                    return Err(LoweringError::Unsupported("v2:kw:splice-quality"));
                };
            let cost = extract_fixed_mana_from_costs(costs, "v2:kw:splice-cost")?;
            if !program.supports_splice_text() {
                return Err(LoweringError::Unsupported("v2:kw:splice-unsupported-text"));
            }
            if program
                .splice
                .replace(SpliceAbility { quality, cost })
                .is_some()
            {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-splice"));
            }
            Ok(())
        }
        v2::KeywordKind::Escalate if is_spell => {
            let (mana, hybrids, extra_costs) =
                extract_keyword_activation_cost_param(&spec.param, ctx, "v2:kw:escalate-cost")?;
            if !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:escalate-cost"));
            }
            let ProgramKind::Spell(spell) = &mut program.kind else {
                return Err(LoweringError::Unsupported("v2:kw:escalate-non-spell"));
            };
            let Some(modes) = spell.modes.as_mut() else {
                return Err(LoweringError::Unsupported("v2:kw:escalate-no-modes"));
            };
            if mana != ManaCost::free() || extra_costs.is_empty() {
                modes.escalate_mana = Some(mana);
            }
            if !extra_costs.is_empty() {
                modes.escalate_extra_costs = extra_costs;
            }
            Ok(())
        }
        v2::KeywordKind::Spree | v2::KeywordKind::Tiered if is_spell => {
            if let ProgramKind::Spell(spell) = &mut program.kind
                && let Some(modes) = spell.modes.as_mut()
                && !modes.mode_costs.is_empty()
            {
                if spec.kind == v2::KeywordKind::Tiered {
                    modes.minimum = 1;
                    modes.maximum = 1;
                }
                Ok(())
            } else {
                Err(LoweringError::Unsupported("v2:kw:spree-without-modes"))
            }
        }

        // Partner with <name>
        v2::KeywordKind::Partner => {
            let Some(v2::KeywordParam::PartnerName(partner_raw)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:partner-param"));
            };
            program.printed_keywords.insert(KeywordAbility::Partner);
            // CR 702.124i-k deck-building partner variants (e.g. "Partner - Friends forever",
            // "Partner - Character select") do not carry CR 702.124f "Partner with <name>" ETB tutors.
            if matches!(
                partner_raw.to_ascii_lowercase().as_str(),
                "friends forever" | "character select" | "survivors" | "father & son"
            ) {
                return Ok(());
            }
            let partner = EnglishCardName::new(partner_raw.clone())
                .map_err(|_| LoweringError::Unsupported("v2:kw:partner-bad-name"))?;
            let search = LibrarySearch::to_hand(SearchCardMatcher::AnyOfNames(vec![partner]))
                .with_searcher(ResolvingPlayer::TargetPlayer);
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_enters(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::SINGLE_PLAYER,
                    vec![
                        Instruction::OptionalSequence {
                            chooser: ResolvingPlayer::TargetPlayer,
                            instructions: 1,
                        },
                        Instruction::SearchLibrary {
                            filter: Box::new(search),
                        },
                    ],
                ),
            });
            Ok(())
        }

        // Bands with other <quality>
        v2::KeywordKind::Banding | v2::KeywordKind::BandsWithOther => {
            let Some(v2::KeywordParam::Filter(flt)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:banding-param"));
            };
            let quality = lower_bands_with_other_filter(flt, ctx)?;
            program
                .printed_keywords
                .insert(KeywordAbility::BandsWithOther(quality));
            Ok(())
        }

        // Typed non-basic landwalk variants (`Desertwalk`, `Nonbasic landwalk`, `Snow forestwalk`, etc.)
        v2::KeywordKind::Landwalk => {
            let Some(v2::KeywordParam::Filter(flt)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:landwalk-untyped-prefix"));
            };
            let lw = lower_landwalk_filter(flt)?;
            program.printed_keywords.insert(lw);
            Ok(())
        }
        v2::KeywordKind::Offering => {
            let Some(v2::KeywordParam::Filter(flt)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:offering-untyped-prefix"));
            };
            let Some(mana) = program.printed_mana_cost().cloned() else {
                return Err(LoweringError::Unsupported("v2:kw:offering-no-mana-cost"));
            };
            if flt.subtypes.len() == 1 {
                let expected = v2::ObjectFilter {
                    subtypes: flt.subtypes.clone(),
                    ..Default::default()
                };
                if *flt.as_ref() != expected {
                    return Err(LoweringError::Unsupported("v2:kw:offering-filter"));
                }
                let Some(subtype) = ctx.vocab.resolve_label(&flt.subtypes[0]) else {
                    return Err(LoweringError::Unsupported("v2:kw:offering-subtype-unknown"));
                };
                return set_conditional_cost(
                    program,
                    ConditionalCastCost::Offering {
                        mana,
                        quality: spellwake_engine::program::OfferingQuality::Subtype(subtype),
                    },
                );
            }
            let type_mask = flt.all_types.union(flt.any_types);
            let single_card_type = if type_mask == AstCardTypeMask::ARTIFACT {
                Some(CardType::Artifact)
            } else if type_mask == AstCardTypeMask::CREATURE {
                Some(CardType::Creature)
            } else if type_mask == AstCardTypeMask::ENCHANTMENT {
                Some(CardType::Enchantment)
            } else if type_mask == AstCardTypeMask::LAND {
                Some(CardType::Land)
            } else if type_mask == AstCardTypeMask::PLANESWALKER {
                Some(CardType::Planeswalker)
            } else if type_mask == AstCardTypeMask::BATTLE {
                Some(CardType::Battle)
            } else if type_mask == AstCardTypeMask::KINDRED {
                Some(CardType::Kindred)
            } else {
                None
            };
            if let Some(card_type) = single_card_type {
                let expected = v2::ObjectFilter {
                    all_types: flt.all_types,
                    any_types: flt.any_types,
                    ..Default::default()
                };
                if *flt.as_ref() != expected {
                    return Err(LoweringError::Unsupported("v2:kw:offering-filter"));
                }
                return set_conditional_cost(
                    program,
                    ConditionalCastCost::Offering {
                        mana,
                        quality: spellwake_engine::program::OfferingQuality::CardType(card_type),
                    },
                );
            }
            Err(LoweringError::Unsupported(
                "v2:kw:offering-non-creature-subtype",
            ))
        }
        v2::KeywordKind::Backup => Err(LoweringError::Unsupported("v2:kw:backup-needs-face-ctx")),
        v2::KeywordKind::ReadAhead => {
            Err(LoweringError::Unsupported("v2:kw:read-ahead-needs-saga"))
        }
        v2::KeywordKind::Prototype => {
            Err(LoweringError::Unsupported("v2:kw:prototype-needs-face-ctx"))
        }
        v2::KeywordKind::Aftermath => Err(LoweringError::Unsupported("v2:kw:aftermath-non-split")),
        v2::KeywordKind::Fuse => Err(LoweringError::Unsupported("v2:kw:fuse-non-split")),
        v2::KeywordKind::Disturb => Err(LoweringError::Unsupported("v2:kw:disturb-non-transform")),
        v2::KeywordKind::Overload => Err(LoweringError::Unsupported("v2:kw:overload")),
        v2::KeywordKind::Cleave => Err(LoweringError::Unsupported("v2:kw:cleave")),
        v2::KeywordKind::Companion => Err(LoweringError::Unsupported("v2:kw:companion")),
        v2::KeywordKind::Boast => Err(LoweringError::Unsupported("v2:kw:boast")),
        v2::KeywordKind::Compleated if spec.param.is_none() && !is_spell => {
            program.compleated = true;
            Ok(())
        }
        v2::KeywordKind::Compleated => Err(LoweringError::Unsupported("v2:kw:compleated")),
        v2::KeywordKind::Craft if !is_spell => {
            let Some(v2::KeywordParam::Craft { cost, materials }) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:craft-param"));
            };
            if materials.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:craft-no-materials"));
            }
            let (mana_cost, hybrids, mut extra_costs) =
                extract_keyword_activation_cost(cost, ctx, "v2:kw:craft-cost")?;
            let mat_count = materials.len();
            for (idx, mat) in materials.iter().enumerate() {
                if mat.min_count == 0 {
                    return Err(LoweringError::Unsupported("v2:kw:craft-zero-materials"));
                }
                if !mat.filter.zones.is_empty()
                    || mat.filter.controller.is_some()
                    || mat.filter.owner.is_some()
                    || mat.filter.any_spell
                    || mat.filter.is_ability
                {
                    return Err(LoweringError::Unsupported("v2:kw:craft-material-filter"));
                }
                let mut share_card_type = false;
                let mut mat_filter = mat.filter.clone();
                if let Some(pos) = mat_filter.predicates.iter().position(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::SharesPropertyWith {
                            property: v2::SharedProperty::CardType,
                            reference,
                            negated: false,
                        } if matches!(reference.as_ref(), v2::SubjectRef::Each(inner) if **inner == v2::ObjectFilter::default())
                    )
                }) {
                    mat_filter.predicates.remove(pos);
                    share_card_type = true;
                }
                let lowered_filter = lower_object_filter(&mat_filter, ctx)?;
                match (mat.min_count, mat.max_count) {
                    (n, Some(m)) if n == m => {
                        let nz = NonZeroU8::new(n)
                            .ok_or(LoweringError::Unsupported("v2:kw:craft-zero-materials"))?;
                        extra_costs.push(ExtraActivationCost::ExileObjects {
                            zone: CostExileZone::BattlefieldOrGraveyard,
                            filter: lowered_filter,
                            count: Some(nz),
                            exclude_source: true,
                            count_expr: None,
                            share_card_type,
                            distinct_names: false,
                        });
                    }
                    (1, None) if !share_card_type && idx + 1 == mat_count => {
                        extra_costs.push(ExtraActivationCost::ExileAnyNumber {
                            zone: CostExileZone::BattlefieldOrGraveyard,
                            filter: lowered_filter.other_than_ability_source(),
                            min_one: true,
                            face_down: false,
                        });
                    }
                    (n, None) if !share_card_type && n > 1 && idx + 1 == mat_count => {
                        let fixed = NonZeroU8::new(n - 1)
                            .ok_or(LoweringError::Unsupported("v2:kw:craft-zero-materials"))?;
                        extra_costs.push(ExtraActivationCost::ExileObjects {
                            zone: CostExileZone::BattlefieldOrGraveyard,
                            filter: lowered_filter,
                            count: Some(fixed),
                            exclude_source: true,
                            count_expr: None,
                            share_card_type: false,
                            distinct_names: false,
                        });
                        extra_costs.push(ExtraActivationCost::ExileAnyNumber {
                            zone: CostExileZone::BattlefieldOrGraveyard,
                            filter: lowered_filter.other_than_ability_source(),
                            min_one: true,
                            face_down: false,
                        });
                    }
                    _ => {
                        return Err(LoweringError::Unsupported("v2:kw:craft-material-count"));
                    }
                }
            }
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost: SourceCost::Exile {
                    tap_source: false,
                    from_graveyard: false,
                },
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                        ObjectQuery::Source,
                        ZoneDest::Battlefield {
                            controller: ZoneController::Owner,
                            tapped: false,
                            attacking: false,
                            transformed: true,
                            face_down: None,
                            entering_counters: Vec::new(),
                            attach_to: None,
                        },
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Craft => Err(LoweringError::Unsupported("v2:kw:craft-on-spell")),
        v2::KeywordKind::AuraSwap if !is_spell => {
            let Some(v2::KeywordParam::Cost(cost)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:aura-swap"));
            };
            let (mana_cost, hybrids, extra_costs) =
                extract_keyword_activation_cost(cost, ctx, "v2:kw:aura-swap")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost: SourceCost::None,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::aura_swap(),
                    ))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::AuraSwap => Err(LoweringError::Unsupported("v2:kw:aura-swap")),
        // Champion a/an <filter> (CR 702.72)
        v2::KeywordKind::Champion if !is_spell => {
            let Some(v2::KeywordParam::Filter(flt)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:champion-param"));
            };
            if !flt.zones.is_empty()
                || flt.controller.is_some()
                || flt.owner.is_some()
                || flt.any_spell
                || flt.any_card
                || flt.is_ability
            {
                return Err(LoweringError::Unsupported("v2:kw:champion-filter"));
            }
            let champion_filter = lower_object_filter(flt, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:kw:champion-filter"))?
                .controlled()
                .other_than_ability_source();
            // ETB trigger: "When this permanent enters, sacrifice it unless you exile another
            // <filter> you control."
            let exile_other = Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                ObjectQuery::zone(QueryZone::Battlefield, champion_filter),
                ZoneSelection::Prompt {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                },
                ZoneDest::Exile {
                    face_down: false,
                    viewer: None,
                    link_to_source: false,
                    delayed_return: None,
                    link_group: Some(LinkedExileGroup::Champion),
                },
            )));
            let sacrifice_if_not_exiled = Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Resolution(Box::new(
                    ResolutionCondition {
                        left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                        comparison: Comparison::Less,
                        right: EngineValueExpr::Literal(1.into()),
                    },
                ))),
                destination: 3,
            };
            let sacrifice_self = Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                ObjectQuery::Source,
                ZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Sacrifice,
                },
            )));
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_enters(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![exile_other, sacrifice_if_not_exiled, sacrifice_self],
                ),
            });
            // LTB trigger: "When this permanent leaves the battlefield, return the exiled card
            // to the battlefield under its owner's control."
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::leaves_battlefield(ObjectFilter::self_object()),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                        ObjectQuery::LinkedExile {
                            group: Some(LinkedExileGroup::Champion),
                        },
                        ZoneDest::battlefield(ZoneController::Owner),
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Champion => Err(LoweringError::Unsupported("v2:kw:champion")),
        v2::KeywordKind::HiddenAgenda if spec.param.is_none() => {
            let ab =
                spellwake_engine::characteristics::StaticContinuousAbility::CommandZoneActive {
                    id: ctx.alloc_static_id(),
                    agenda: spellwake_engine::characteristics::AgendaSpec {
                        hidden: true,
                        named_slots: 1,
                    },
                };
            if program.continuous.is_none() {
                program.continuous = Some(ab);
            } else {
                program.additional_battlefield_abilities.push(ab);
            }
            Ok(())
        }
        v2::KeywordKind::HiddenAgenda => Err(LoweringError::Unsupported("v2:kw:hidden-agenda")),
        v2::KeywordKind::DoubleAgenda if spec.param.is_none() => {
            let ab =
                spellwake_engine::characteristics::StaticContinuousAbility::CommandZoneActive {
                    id: ctx.alloc_static_id(),
                    agenda: spellwake_engine::characteristics::AgendaSpec {
                        hidden: true,
                        named_slots: 2,
                    },
                };
            if program.continuous.is_none() {
                program.continuous = Some(ab);
            } else {
                program.additional_battlefield_abilities.push(ab);
            }
            Ok(())
        }
        v2::KeywordKind::DoubleAgenda => Err(LoweringError::Unsupported("v2:kw:double-agenda")),
        v2::KeywordKind::Meld => Err(LoweringError::Unsupported("v2:kw:meld")),
        v2::KeywordKind::MoreThanMeetsTheEye => {
            let mana = extract_single_fixed_mana(&spec.param, "v2:kw:more-than-meets-the-eye")?;
            set_conditional_cost(program, ConditionalCastCost::CastTransformed(mana))
        }
        v2::KeywordKind::Teamwork => {
            let n = extract_positive_u8(&spec.param, "v2:kw:teamwork-param")?;
            if program.teamwork.replace(n).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-teamwork"));
            }
            Ok(())
        }
        v2::KeywordKind::Paradigm if is_spell && spec.param.is_none() => {
            let label = format!("Paradigm: {}", ctx.face_name);
            let ProgramKind::Spell(spell) = &mut program.kind else {
                return Err(LoweringError::Unsupported("v2:kw:paradigm"));
            };
            let copy_body = spell.body.clone();
            let emblem_def = spellwake_engine::emblem::EmblemDefinition::Authored {
                label,
                continuous: Vec::new(),
                static_conditions: std::collections::BTreeMap::new(),
                triggered: vec![TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::new(TriggerEvent::StepBegan {
                        step: Step::PrecombatMain,
                        player: TriggerPlayerScope::Relation(PlayerRelation::Controller),
                    }),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: copy_body,
                }],
                activated: Vec::new(),
                mana: Vec::new(),
            };
            spell
                .body
                .instructions
                .push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::Source,
                    ZoneDest::Exile {
                        face_down: false,
                        viewer: None,
                        link_to_source: false,
                        delayed_return: None,
                        link_group: None,
                    },
                ))));
            spell
                .body
                .instructions
                .push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::emblem(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        emblem_def,
                    ),
                )));
            Ok(())
        }
        v2::KeywordKind::Haunt if spec.param.is_none() => {
            let condition = if is_spell {
                TriggerSpec::keyword(
                    spellwake_engine::program::TriggerKeywordEvent::HauntSpellResolved,
                )
                .in_zone(TriggerZone::Graveyard)
            } else {
                TriggerSpec::dies(ObjectFilter::self_object())
            };
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition,
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::Object {
                        zone: spellwake_engine::program::TargetZone::Battlefield,
                        filter: ObjectFilter::creature(),
                    },
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Targets,
                        ObjectMutation::KeywordZoneAction(
                            spellwake_engine::toolbox::KeywordZoneOp::ExileHauntingTarget,
                        ),
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Storied if spec.param.is_none() => {
            if is_spell {
                return Err(LoweringError::Unsupported("v2:kw:storied-on-spell"));
            }
            push_static(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::ThresholdDesignation(
                        spellwake_engine::characteristics::ThresholdDesignation::EnduringStory,
                    ),
                },
            );
            Ok(())
        }
        v2::KeywordKind::Epic if is_spell && spec.param.is_none() => {
            let ProgramKind::Spell(spell) = &mut program.kind else {
                return Err(LoweringError::Unsupported("v2:kw:epic"));
            };
            let copy_body = spell.body.clone();
            let emblem_def = spellwake_engine::emblem::EmblemDefinition::Authored {
                label: format!("Epic: {}", ctx.face_name),
                continuous: vec![StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: spellwake_engine::characteristics::StaticRestriction::ProhibitCasting {
                        player: PlayerRelation::Controller,
                        filter: Box::new(spellwake_engine::program::SpellFilter::any()),
                        player_condition: None,
                    },
                }],
                static_conditions: std::collections::BTreeMap::new(),
                triggered: vec![TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::new(TriggerEvent::StepBegan {
                        step: Step::Upkeep,
                        player: TriggerPlayerScope::Relation(PlayerRelation::Controller),
                    }),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: copy_body,
                }],
                activated: Vec::new(),
                mana: Vec::new(),
            };
            spell
                .body
                .instructions
                .push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::emblem(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        emblem_def,
                    ),
                )));
            Ok(())
        }
        v2::KeywordKind::ArtRampage => {
            let n = extract_positive_u8(&spec.param, "v2:kw:art-rampage-param")?;
            program.triggered.push(TriggeredAbility::combat_keyword(
                ctx.alloc_triggered_id(),
                CombatTriggerKeyword::ArtRampage(i64::from(n).into()),
            ));
            Ok(())
        }
        v2::KeywordKind::Daunt if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Daunt);
            Ok(())
        }
        v2::KeywordKind::Nimble if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Nimble);
            Ok(())
        }
        v2::KeywordKind::AlphaStrike if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::AlphaStrike);
            Ok(())
        }
        v2::KeywordKind::ArtMenace if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::ArtMenace);
            Ok(())
        }
        v2::KeywordKind::Tantrum if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Tantrum);
            Ok(())
        }
        v2::KeywordKind::Proliferatelink if spec.param.is_none() => {
            program
                .printed_keywords
                .insert(KeywordAbility::Proliferatelink);
            Ok(())
        }
        v2::KeywordKind::Rangeling if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Rangeling);
            Ok(())
        }
        v2::KeywordKind::Deworded if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Deworded);
            Ok(())
        }
        v2::KeywordKind::Thoughtweft if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Thoughtweft);
            Ok(())
        }
        v2::KeywordKind::Blurry if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Blurry);
            Ok(())
        }
        v2::KeywordKind::Denimwalk if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Denimwalk);
            Ok(())
        }
        v2::KeywordKind::BedtimeStory if spec.param.is_none() => {
            program
                .printed_keywords
                .insert(KeywordAbility::BedtimeStory);
            Ok(())
        }
        v2::KeywordKind::Aggressive if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Aggressive);
            Ok(())
        }
        v2::KeywordKind::Forbidden if spec.param.is_none() => {
            program.forbidden_in_starting_deck = true;
            Ok(())
        }
        v2::KeywordKind::Megalegendary if spec.param.is_none() => {
            program.max_copies_in_deck = Some(1);
            Ok(())
        }
        v2::KeywordKind::Negamorph => {
            let manas = extract_single_fixed_or_hybrid_mana(&spec.param, "v2:kw:negamorph-cost")?;
            for mana in manas {
                program
                    .face_up_abilities
                    .push(FaceUpAbility::Negamorph(mana));
            }
            Ok(())
        }
        v2::KeywordKind::Coststorm if spec.param.is_none() && is_spell => {
            program.triggered.push(TriggeredAbility::spell_copies(
                ctx.alloc_triggered_id(),
                CastCopyKeyword::Coststorm,
            ));
            Ok(())
        }
        v2::KeywordKind::Shackle => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:shackle-param"));
            };
            let (mana_cost, source_cost, hybrids, extra_costs) =
                lower_activation_cost_parts(costs, false, ctx)?;
            let mut opp_creature = spellwake_engine::program::ObjectClause::creature();
            opp_creature.controller = ControllerFilter::NotYou;
            let target = BodyTarget::filtered_permanent(ObjectFilter::Clause(opp_creature));
            let id = ctx.alloc_activated_id();
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost,
                body: ExecutableBody::new(
                    target,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::attach_ability(AttachAbility::Shackle),
                    ))],
                ),
            });
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            Ok(())
        }
        v2::KeywordKind::Motivate => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:motivate-param"));
            };
            let (mana_cost, source_cost, hybrids, extra_costs) =
                lower_activation_cost_parts(costs, false, ctx)?;
            let id = ctx.alloc_activated_id();
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Source,
                        ObjectMutation::StateMarker(
                            spellwake_engine::toolbox::ObjectStateMarkerOp::Motivate,
                        ),
                    )))],
                ),
            });
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            let static_id = ctx.alloc_static_id();
            program
                .additional_battlefield_abilities
                .push(StaticContinuousAbility::Battlefield {
                    id: static_id,
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::CannotAttackOrBlock,
                    )]),
                });
            program.static_conditions.insert(
                static_id,
                EngineConditionExpr::Not(Box::new(EngineConditionExpr::source_is_motivated())),
            );
            Ok(())
        }
        v2::KeywordKind::Annihinfect if spec.param.is_none() => {
            let count = EngineValueExpr::CounterCount {
                subject: spellwake_engine::program::CounterSubjectRef::PlayerCounter(
                    ResolvingPlayer::DefendingPlayer,
                    EngineCounterKind::Poison,
                ),
                kind: Some(EngineCounterKind::Poison),
            };
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::new(TriggerEvent::Attacks {
                    subject: ObjectFilter::self_object(),
                    mode: AttackTriggerMode::Individual {
                        capture_defender: true,
                    },
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::sacrifice(
                        AffectedPlayers::One(ResolvingPlayer::DefendingPlayer),
                        count,
                        PermanentTypeFilter {
                            any_types: BTreeSet::new(),
                            required_types: BTreeSet::new(),
                            forbidden_types: BTreeSet::new(),
                            object_filter: None,
                        },
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::GrazingType if spec.param.is_none() => {
            let plant_id = ctx
                .vocab
                .resolve_label_normalized_apostrophe("Plant")
                .ok_or(LoweringError::Unsupported("v2:kw:grazing-plant-subtype"))?;
            let mut forest_clause = spellwake_engine::program::ObjectClause::any();
            forest_clause.controller = ControllerFilter::You;
            forest_clause.subtypes = spellwake_engine::program::SubtypeFilter::Land(
                spellwake_engine::land::LandType::Forest,
            );
            let mut plant_clause = spellwake_engine::program::ObjectClause::any();
            plant_clause.controller = ControllerFilter::You;
            plant_clause.subtypes = spellwake_engine::program::SubtypeFilter::Has(plant_id);
            let filter = ObjectFilter::any_of(&[forest_clause, plant_clause])
                .ok_or(LoweringError::Unsupported("v2:kw:grazing-filter"))?;
            let milk = EngineCounterKind::from_oracle_label("milk")
                .ok_or(LoweringError::Unsupported("v2:kw:grazing-counter"))?;
            program
                .entry_counter_abilities
                .push(EntryCounterAbility::DynamicCounter {
                    kind: milk,
                    amount: EngineValueExpr::Scale {
                        expr: Box::new(EngineValueExpr::count_battlefield(filter)),
                        factor: 5.into(),
                    },
                });
            Ok(())
        }
        v2::KeywordKind::Planet if spec.param.is_none() => {
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_enters(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                        ObjectQuery::ZoneScan {
                            zone: QueryZone::Library(Box::new(PlayerSelector::Resolving(
                                ResolvingPlayer::Controller,
                            ))),
                            filter: Box::new(ObjectFilter::any()),
                            slice: spellwake_engine::toolbox::QuerySlice::Top(Box::new(
                                EngineValueExpr::literal(5),
                            )),
                        },
                        ZoneSelection::All,
                        ZoneDest::Exile {
                            face_down: false,
                            viewer: None,
                            link_to_source: true,
                            link_group: None,
                            delayed_return: None,
                        },
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::LandCasualty => {
            let min_power = extract_positive_u8(&spec.param, "v2:kw:land-casualty-param")?;
            let mut sac_clause = spellwake_engine::program::ObjectClause::creature();
            sac_clause.controller = ControllerFilter::You;
            sac_clause.power =
                spellwake_engine::program::PowerFilter::AtLeast(i16::from(min_power));
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::self_enters(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::OptionalSequence {
                            chooser: ResolvingPlayer::Controller,
                            instructions: 3,
                        },
                        Instruction::ZoneOp(Box::new(ZoneOpSpec::sacrifice(
                            AffectedPlayers::One(ResolvingPlayer::Controller),
                            EngineValueExpr::literal(1),
                            PermanentTypeFilter {
                                any_types: BTreeSet::new(),
                                required_types: BTreeSet::from([CardType::Creature]),
                                forbidden_types: BTreeSet::new(),
                                object_filter: Some(ObjectFilter::Clause(sac_clause)),
                            },
                        ))),
                        Instruction::BranchCondition {
                            condition: Box::new(EngineConditionExpr::Resolution(Box::new(
                                ResolutionCondition {
                                    left: EngineValueExpr::EventValue(
                                        EventValueKind::LastActionSucceeded,
                                    ),
                                    comparison: Comparison::Less,
                                    right: EngineValueExpr::literal(1),
                                },
                            ))),
                            destination: 4,
                        },
                        Instruction::MutateObject(Box::new(MutateObjectSpec::create_token_copy(
                            ObjectQuery::Source,
                            Box::new(TokenCopySpec {
                                count: EngineValueExpr::literal(1),
                                recipients: TokenRecipients::Controller,
                                enters_tapped: false,
                                enters_attacking: false,
                                haste: false,
                                sacrifice_at_end_step: false,
                                exile_at_end_step: false,
                                nonlegendary: false,
                                extra_types: BTreeSet::new(),
                                extra_subtypes: BTreeSet::new(),
                                extra_keywords: BTreeSet::new(),
                                override_pt: None,
                                extra_colors: BTreeSet::new(),
                                override_colors: None,
                                strip_mana_cost: false,
                                defender_scope: AttackingDefenderScope::AnyLegal,
                                extra_activated: Vec::new(),
                                extra_triggered: Vec::new(),
                                extra_static: Vec::new(),
                                extra_mana: Vec::new(),
                                extra_counters: Vec::new(),
                                keep_name: false,
                                replace_subtypes: false,
                                replace_types: false,
                                extra_supertypes: BTreeSet::new(),
                                override_name: None,
                                attach_to: None,
                                mod_ext: TokenCopyModification::default(),
                            }),
                        ))),
                    ],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Reflect => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:reflect-param"));
            };
            let mana = extract_fixed_mana_from_costs(costs, "v2:kw:reflect-cost")?;
            let reflect_id = ctx.alloc_triggered_id();
            let mut mod_ext = TokenCopyModification::default();
            mod_ext.remove_triggered.insert(reflect_id);
            let per_opp_body = ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::PromptChoice(Box::new(
                        PromptChoiceSpec::offer_dynamic_mana_payment(
                            ResolvingPlayer::LoopPlayer,
                            mana,
                            EngineValueExpr::literal(0),
                            1,
                            2,
                        ),
                    )),
                    Instruction::MutateObject(Box::new(MutateObjectSpec::create_token_copy(
                        ObjectQuery::Source,
                        Box::new(TokenCopySpec {
                            count: EngineValueExpr::literal(1),
                            recipients: TokenRecipients::Player(ResolvingPlayer::LoopPlayer),
                            enters_tapped: false,
                            enters_attacking: false,
                            haste: false,
                            sacrifice_at_end_step: false,
                            exile_at_end_step: false,
                            nonlegendary: false,
                            extra_types: BTreeSet::new(),
                            extra_subtypes: BTreeSet::new(),
                            extra_keywords: BTreeSet::new(),
                            override_pt: None,
                            extra_colors: BTreeSet::new(),
                            override_colors: None,
                            strip_mana_cost: false,
                            defender_scope: AttackingDefenderScope::AnyLegal,
                            extra_activated: Vec::new(),
                            extra_triggered: Vec::new(),
                            extra_static: Vec::new(),
                            extra_mana: Vec::new(),
                            extra_counters: Vec::new(),
                            keep_name: false,
                            replace_subtypes: false,
                            replace_types: false,
                            extra_supertypes: BTreeSet::new(),
                            override_name: None,
                            attach_to: None,
                            mod_ext,
                        }),
                    ))),
                ],
            );
            let opp_slot = ctx.alloc_binding()?;
            program.triggered.push(TriggeredAbility {
                id: reflect_id,
                condition: TriggerSpec::self_enters(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ForEachPlayerQuery {
                        selector: Box::new(PlayerSelector::Group(AffectedPlayers::EachOpponent)),
                        bind_player: opp_slot,
                        body: Box::new(per_opp_body),
                    }],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Hope if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Hope);
            Ok(())
        }
        v2::KeywordKind::Squirrellink if spec.param.is_none() => {
            program
                .printed_keywords
                .insert(KeywordAbility::Squirrellink);
            Ok(())
        }
        v2::KeywordKind::Knightlifelink if spec.param.is_none() => {
            program
                .printed_keywords
                .insert(KeywordAbility::Knightlifelink);
            Ok(())
        }
        v2::KeywordKind::Trample
            if matches!(
                &spec.param,
                Some(v2::KeywordParam::Filter(f))
                    if f.any_types == spellwake_oracle_compiler::ast::CardTypeMask::PLANESWALKER
            ) =>
        {
            program
                .printed_keywords
                .insert(KeywordAbility::TrampleOverPlaneswalkers);
            Ok(())
        }
        v2::KeywordKind::FirstestStrike if spec.param.is_none() => {
            program
                .printed_keywords
                .insert(KeywordAbility::FirstestStrike);
            Ok(())
        }
        v2::KeywordKind::JustASecond if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::JustASecond);
            Ok(())
        }
        v2::KeywordKind::Tasty if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Tasty);
            Ok(())
        }
        v2::KeywordKind::SuperHaste if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::SuperHaste);
            Ok(())
        }
        v2::KeywordKind::Interplanar if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Interplanar);
            Ok(())
        }
        v2::KeywordKind::Positioning if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Positioning);
            Ok(())
        }
        v2::KeywordKind::BuddyList if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::BuddyList);
            Ok(())
        }
        v2::KeywordKind::Bank if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Bank);
            Ok(())
        }
        v2::KeywordKind::SpaceSculptor if spec.param.is_none() => {
            program
                .printed_keywords
                .insert(KeywordAbility::SpaceSculptor);
            Ok(())
        }
        v2::KeywordKind::Upgrade if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Upgrade);
            program.printed_keywords.insert(KeywordAbility::Haste);
            Ok(())
        }
        v2::KeywordKind::Spark if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Spark);
            Ok(())
        }
        v2::KeywordKind::Legacy if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::Legacy);
            Ok(())
        }
        v2::KeywordKind::FourFaced if spec.param.is_none() => {
            program.printed_keywords.insert(KeywordAbility::FourFaced);
            program.triggered.push(TriggeredAbility {
                id: ctx.alloc_triggered_id(),
                condition: TriggerSpec::becomes_tapped(ObjectFilter::self_object()),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Source,
                        ObjectMutation::StateMarker(
                            spellwake_engine::toolbox::ObjectStateMarkerOp::AdvanceFourFacedStage,
                        ),
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Spaceship => {
            let n = extract_positive_u8(&spec.param, "v2:kw:spaceship-param")?;
            program
                .printed_keywords
                .insert(KeywordAbility::Spaceship(n));
            program.entry_counter_abilities.push(
                spellwake_engine::program::EntryCounterAbility::FixedPlusOne(i64::from(n).into()),
            );
            Ok(())
        }
        v2::KeywordKind::LibraryNinjutsu if !is_spell => {
            let Some(v2::KeywordParam::Cost(cost)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:library-ninjutsu"));
            };
            let (mana_cost, hybrids, extra_costs) =
                extract_keyword_activation_cost(cost, ctx, "v2:kw:library-ninjutsu")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program
                .printed_keywords
                .insert(KeywordAbility::LibraryNinjutsu);
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost: SourceCost::Ninjutsu {
                    from_command: false,
                },
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::ninjutsu(),
                    ))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::EquipmentSwap if !is_spell => {
            let Some(v2::KeywordParam::Cost(cost)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:equipment-swap"));
            };
            let (mana_cost, hybrids, extra_costs) =
                extract_keyword_activation_cost(cost, ctx, "v2:kw:equipment-swap")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program
                .printed_keywords
                .insert(KeywordAbility::EquipmentSwap);
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost: SourceCost::None,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Source,
                        ObjectMutation::StateMarker(
                            spellwake_engine::toolbox::ObjectStateMarkerOp::EquipmentSwap,
                        ),
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::Host if !is_spell => {
            let Some(v2::KeywordParam::Cost(cost)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:host"));
            };
            let (mana_cost, hybrids, extra_costs) =
                extract_keyword_activation_cost(cost, ctx, "v2:kw:host")?;
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            program
                .activation_tables
                .restrictions
                .insert(id, ActivationRestriction::Sorcery);
            program.printed_keywords.insert(KeywordAbility::Host);
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost: SourceCost::None,
                body: ExecutableBody::new(
                    BodyTarget::SINGLE_CREATURE,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Targets,
                        ObjectMutation::StateMarker(
                            spellwake_engine::toolbox::ObjectStateMarkerOp::HostAtRealm,
                        ),
                    )))],
                ),
            });
            Ok(())
        }
        v2::KeywordKind::AssistKicker => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:assist-kicker-param"));
            };
            let add_cost = lower_kicker_cost(costs, ctx)?;
            program.additional_cast_costs.push(add_cost);
            program.assist = true;
            Ok(())
        }
        v2::KeywordKind::Teach => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:teach-param"));
            };
            let cost = extract_fixed_mana_from_costs(costs, "v2:kw:teach-cost")?;
            program.teach_cost = Some(cost);
            program.printed_keywords.insert(KeywordAbility::Teach);
            Ok(())
        }
        v2::KeywordKind::Flashforward => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:flashforward-param"));
            };
            let cost = extract_fixed_mana_from_costs(costs, "v2:kw:flashforward-cost")?;
            program.flashforward_cost = Some(cost);
            program
                .printed_keywords
                .insert(KeywordAbility::Flashforward);
            Ok(())
        }
        v2::KeywordKind::Scrycast => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:scrycast-param"));
            };
            let cost = extract_fixed_mana_from_costs(costs, "v2:kw:scrycast-cost")?;
            program.scrycast_cost = Some(cost);
            program.printed_keywords.insert(KeywordAbility::Scrycast);
            Ok(())
        }
        v2::KeywordKind::ReverseMiracle => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:reverse-miracle-param"));
            };
            let cost = extract_fixed_mana_from_costs(costs, "v2:kw:reverse-miracle-cost")?;
            program.reverse_miracle_cost = Some(cost);
            program
                .printed_keywords
                .insert(KeywordAbility::ReverseMiracle);
            Ok(())
        }
        v2::KeywordKind::Spellmorph => {
            let manas = extract_single_fixed_or_hybrid_mana(&spec.param, "v2:kw:spellmorph-cost")?;
            for mana in manas {
                program.face_up_abilities.push(FaceUpAbility::Morph(mana));
            }
            program.printed_keywords.insert(KeywordAbility::Spellmorph);
            Ok(())
        }
        v2::KeywordKind::Multicleave => {
            let Some(v2::KeywordParam::Cost(costs)) = &spec.param else {
                return Err(LoweringError::Unsupported("v2:kw:multicleave-param"));
            };
            let cost = extract_fixed_mana_from_costs(costs, "v2:kw:multicleave-cost")?;
            program.multicleave_cost = Some(cost);
            program.printed_keywords.insert(KeywordAbility::Multicleave);
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:kw:unsupported-keyword")),
    }
}

fn build_token_attach_keyword_trigger(
    kind: v2::KeywordKind,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<TriggeredAbility> {
    let (pt, color, labels): (i64, Option<Color>, &[&str]) = match kind {
        v2::KeywordKind::LivingWeapon => (0, Some(Color::Black), &["Phyrexian", "Germ"]),
        v2::KeywordKind::ForMirrodin => (2, Some(Color::Red), &["Rebel"]),
        _ => (1, None, &["Hero"]),
    };
    let types = labels
        .iter()
        .map(|word| ctx.vocab.resolve_label_normalized_apostrophe(word))
        .collect::<Option<Vec<_>>>()
        .ok_or(LoweringError::Unsupported("v2:kw:token-subtype-missing"))?;
    let mut token = Program::creature(None, pt.into(), pt.into(), types.iter().copied().collect());
    token.color_indicator = color.map(|c| BTreeSet::from([c]));
    let definition = TokenDefinition::new(
        token,
        TokenName::Default {
            ordered_subtypes: types.into_iter().map(TokenSubtype::Creature).collect(),
        },
        ctx.vocab,
    )
    .map_err(|_| LoweringError::Unsupported("v2:kw:invalid-token-def"))?;
    Ok(TriggeredAbility {
        id: ctx.alloc_triggered_id(),
        condition: TriggerSpec::enters(ObjectFilter::self_object()),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(
                MutateObjectSpec::create_token_and_attach(Box::new(definition)),
            ))],
        ),
    })
}

fn has_no_extra_kw_filter_fields_except_color(flt: &v2::ObjectFilter) -> bool {
    !flt.any_permanent
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability
        && flt.forbidden_types.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
}

fn has_no_extra_kw_filter_fields(flt: &v2::ObjectFilter) -> bool {
    has_no_extra_kw_filter_fields_except_color(flt)
        && flt.any_colors.is_empty()
        && flt.color_arity.is_none()
}

pub(crate) fn lower_bands_with_other_filter(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<BandQuality> {
    if !has_no_extra_kw_filter_fields(flt) || !flt.forbidden_supertypes.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:bands-with-other-filter"));
    }
    let types = flt.all_types.union(flt.any_types);
    if flt.subtypes.len() == 1
        && (types.is_empty() || types == AstCardTypeMask::CREATURE)
        && flt.required_supertypes.is_empty()
        && flt.predicates.is_empty()
        && let Some(ct) = ctx.lookup_creature_type(&flt.subtypes[0])
    {
        return Ok(BandQuality::CreatureSubtype(ct));
    }
    if !flt.subtypes.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:bands-with-other-filter"));
    }
    if types == AstCardTypeMask::CREATURE
        && flt.required_supertypes == SupertypeMask::LEGENDARY
        && flt.predicates.is_empty()
    {
        return Ok(BandQuality::LegendaryCreatures);
    }
    if types == AstCardTypeMask::CREATURE
        && flt.required_supertypes.is_empty()
        && matches!(
            flt.predicates.as_slice(),
            [v2::FilterPredicate::Named(name)] if name.eq_ignore_ascii_case("Wolves of the Hunt")
        )
    {
        return Ok(BandQuality::CreaturesNamedWolvesOfTheHunt);
    }
    Err(LoweringError::Unsupported("v2:kw:bands-with-other-filter"))
}

fn lower_landwalk_filter(flt: &v2::ObjectFilter) -> LowerResult<KeywordAbility> {
    if !has_no_extra_kw_filter_fields(flt) || !flt.predicates.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:landwalk-untyped-prefix"));
    }
    let types = flt.all_types.union(flt.any_types);
    if flt.subtypes.is_empty() {
        if flt.all_types == AstCardTypeMask::ARTIFACT.union(AstCardTypeMask::LAND)
            && flt.any_types.is_empty()
            && flt.required_supertypes.is_empty()
            && flt.forbidden_supertypes.is_empty()
        {
            return Ok(KeywordAbility::ArtifactLandwalk);
        }
        if types == AstCardTypeMask::PLANESWALKER
            && flt.required_supertypes.is_empty()
            && flt.forbidden_supertypes.is_empty()
        {
            return Ok(KeywordAbility::Planeswalkerwalk);
        }
        if types == AstCardTypeMask::LAND {
            if flt.required_supertypes.is_empty()
                && flt.forbidden_supertypes == SupertypeMask::BASIC
            {
                return Ok(KeywordAbility::NonbasicLandwalk);
            }
            if flt.forbidden_supertypes.is_empty() {
                if flt.required_supertypes == SupertypeMask::LEGENDARY {
                    return Ok(KeywordAbility::LegendaryLandwalk);
                }
                if flt.required_supertypes == SupertypeMask::SNOW {
                    return Ok(KeywordAbility::SnowLandwalk);
                }
            }
        }
    } else if flt.subtypes.len() == 1 && types.is_empty() && flt.forbidden_supertypes.is_empty() {
        let sub = flt.subtypes[0].as_str();
        if flt.required_supertypes.is_empty() && sub.eq_ignore_ascii_case("Desert") {
            return Ok(KeywordAbility::Desertwalk);
        }
        if flt.required_supertypes == SupertypeMask::SNOW {
            if sub.eq_ignore_ascii_case("Plains") {
                return Ok(KeywordAbility::SnowPlainswalk);
            }
            if sub.eq_ignore_ascii_case("Forest") {
                return Ok(KeywordAbility::SnowForestwalk);
            }
            if sub.eq_ignore_ascii_case("Swamp") {
                return Ok(KeywordAbility::SnowSwampwalk);
            }
        }
    }
    Err(LoweringError::Unsupported("v2:kw:landwalk-untyped-prefix"))
}

fn push_combat_kw(program: &mut Program, ctx: &mut LowerCtx<'_>, kw: CombatTriggerKeyword) {
    program.triggered.push(TriggeredAbility::combat_keyword(
        ctx.alloc_triggered_id(),
        kw,
    ));
}

fn push_static(program: &mut Program, ab: StaticContinuousAbility) {
    if program.continuous.is_none() {
        program.continuous = Some(ab);
    } else {
        program.additional_battlefield_abilities.push(ab);
    }
}

fn set_conditional_cost(program: &mut Program, cc: ConditionalCastCost) -> LowerResult<()> {
    if program.conditional_cost.replace(cc).is_some() {
        return Err(LoweringError::Unsupported(
            "v2:kw:duplicate-conditional-cost",
        ));
    }
    Ok(())
}

fn extract_number(param: &Option<v2::KeywordParam>, err: &'static str) -> LowerResult<u16> {
    match param {
        Some(v2::KeywordParam::Number(n)) => Ok(*n),
        _ => Err(LoweringError::Unsupported(err)),
    }
}

fn extract_positive_u8(param: &Option<v2::KeywordParam>, err: &'static str) -> LowerResult<u8> {
    match param {
        Some(v2::KeywordParam::Number(n)) if *n > 0 && *n <= u16::from(u8::MAX) => Ok(*n as u8),
        _ => Err(LoweringError::Unsupported(err)),
    }
}

fn extract_fixed_mana_from_costs(costs: &[v2::Cost], err: &'static str) -> LowerResult<ManaCost> {
    let [v2::Cost::Mana(mc)] = costs else {
        return Err(LoweringError::Unsupported(err));
    };
    lower_v2_fixed_mana_cost(mc).map_err(|_| LoweringError::Unsupported(err))
}

fn extract_single_fixed_mana(
    param: &Option<v2::KeywordParam>,
    err: &'static str,
) -> LowerResult<ManaCost> {
    let Some(v2::KeywordParam::Cost(costs)) = param else {
        return Err(LoweringError::Unsupported(err));
    };
    extract_fixed_mana_from_costs(costs, err)
}

fn extract_single_fixed_or_hybrid_mana(
    param: &Option<v2::KeywordParam>,
    err: &'static str,
) -> LowerResult<Vec<ManaCost>> {
    let Some(v2::KeywordParam::Cost(costs)) = param else {
        return Err(LoweringError::Unsupported(err));
    };
    if let Ok(fixed) = extract_fixed_mana_from_costs(costs, err) {
        return Ok(vec![fixed]);
    }
    let [v2::Cost::Mana(mc)] = costs.as_slice() else {
        return Err(LoweringError::Unsupported(err));
    };
    let Some(expanded) = crate::v2_lowering::mutation::expand_hybrid_mana_cost(mc) else {
        return Err(LoweringError::Unsupported(err));
    };
    let mut out = Vec::with_capacity(expanded.len());
    for variant in &expanded {
        let fixed =
            lower_v2_fixed_mana_cost(variant).map_err(|_| LoweringError::Unsupported(err))?;
        out.push(fixed);
    }
    if out.is_empty() {
        return Err(LoweringError::Unsupported(err));
    }
    Ok(out)
}

fn is_face_down_non_object_cost(cost: &ExtraActivationCost) -> bool {
    matches!(
        cost,
        ExtraActivationCost::PayLife(
            spellwake_engine::activated::ExtraLifeCost::Fixed(_)
                | spellwake_engine::activated::ExtraLifeCost::HalfRoundedUp,
        ) | ExtraActivationCost::PayEnergy(_)
            | ExtraActivationCost::Mill(_)
            | ExtraActivationCost::ExileTopLibrary { count: Some(_), .. }
            | ExtraActivationCost::DiscardCards {
                whole_hand: true,
                ..
            }
            | ExtraActivationCost::DiscardCards {
                random: true,
                count: Some(_),
                ..
            }
    )
}

fn is_face_down_object_cost(cost: &ExtraActivationCost) -> bool {
    matches!(
        cost,
        ExtraActivationCost::SacrificePermanent { count: Some(_), .. }
            | ExtraActivationCost::DiscardCards {
                whole_hand: false,
                random: false,
                count: Some(_),
                ..
            }
            | ExtraActivationCost::BouncePermanent { .. }
            | ExtraActivationCost::RevealHand { .. }
            | ExtraActivationCost::ExileObjects { count: Some(_), .. }
    )
}

fn extra_cost_uses_x(cost: &ExtraActivationCost) -> bool {
    match cost {
        ExtraActivationCost::PayLife(spellwake_engine::activated::ExtraLifeCost::ChosenX)
        | ExtraActivationCost::SourceCounter {
            delta: CounterCostDelta::RemoveX,
            ..
        }
        | ExtraActivationCost::RemovePermanentCounters {
            count: None,
            all: false,
            ..
        }
        | ExtraActivationCost::SacrificePermanent { count: None, .. }
        | ExtraActivationCost::TapPermanent { count: None, .. }
        | ExtraActivationCost::DiscardCards {
            count: None,
            whole_hand: false,
            ..
        }
        | ExtraActivationCost::ExileObjects { count: None, .. }
        | ExtraActivationCost::RemoveCountersAmong { count: None, .. }
        | ExtraActivationCost::ExileTopLibrary { count: None, .. }
        | ExtraActivationCost::SacrificeAnyNumber(_)
        | ExtraActivationCost::ExileAnyNumber { .. } => true,
        ExtraActivationCost::PayEnergy(expr) => expr.is_chosen_x(),
        ExtraActivationCost::PayLife(spellwake_engine::activated::ExtraLifeCost::Expr(expr)) => {
            expr.is_chosen_x()
        }
        ExtraActivationCost::Either(a, b) => extra_cost_uses_x(a) || extra_cost_uses_x(b),
        _ => false,
    }
}

fn extract_keyword_activation_cost_with_x(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
    err: &'static str,
) -> LowerResult<(
    ManaCost,
    u8,
    Vec<spellwake_engine::mana::HybridSymbol>,
    Vec<ExtraActivationCost>,
)> {
    if costs.is_empty() {
        return Err(LoweringError::Unsupported(err));
    }
    let mut mana = ManaCost::free();
    let mut x_symbols: u8 = 0;
    let mut hybrids = Vec::new();
    let mut snow_mana: u8 = 0;
    let mut extra_costs = Vec::new();
    for atom in costs {
        match atom {
            v2::Cost::Mana(mc) if !crate::v2_lowering::cost::is_energy_only_mana_symbols(mc) => {
                let (part, x, hybs, snow) =
                    lower_v2_mana_cost(mc).map_err(|_| LoweringError::Unsupported(err))?;
                x_symbols = x_symbols
                    .checked_add(x)
                    .ok_or(LoweringError::Unsupported(err))?;
                merge_mana_cost(&mut mana, &part);
                hybrids.extend(hybs);
                snow_mana = snow_mana
                    .checked_add(snow)
                    .ok_or(LoweringError::Unsupported(err))?;
            }
            v2::Cost::ScaledMana {
                base,
                scale: v2::ValueExpr::Const(k),
            } if *k > 0 && !crate::v2_lowering::cost::is_energy_only_mana_symbols(base) => {
                let (part, x, hybs, snow) =
                    lower_v2_mana_cost(base).map_err(|_| LoweringError::Unsupported(err))?;
                if x != 0 || !hybs.is_empty() {
                    return Err(LoweringError::Unsupported(err));
                }
                let reps = u8::try_from(*k).map_err(|_| LoweringError::Unsupported(err))?;
                for _ in 0..reps {
                    merge_mana_cost(&mut mana, &part);
                    snow_mana = snow_mana
                        .checked_add(snow)
                        .ok_or(LoweringError::Unsupported(err))?;
                }
            }
            v2::Cost::PayAnyAmountLife => return Err(LoweringError::Unsupported(err)),
            v2::Cost::Waterbend(mc) => {
                let (part, x, hybs, snow) =
                    lower_v2_mana_cost(mc).map_err(|_| LoweringError::Unsupported(err))?;
                if !hybs.is_empty() || snow != 0 {
                    return Err(LoweringError::Unsupported(err));
                }
                extra_costs.push(ExtraActivationCost::Waterbend {
                    mana: part,
                    x_symbols: x,
                });
            }
            other => {
                let lowered = lower_extra_cost_atom(other, ctx)
                    .map_err(|_| LoweringError::Unsupported(err))?;
                if is_battlefield_only_source_cost(&lowered) || extra_cost_uses_x(&lowered) {
                    return Err(LoweringError::Unsupported(err));
                }
                extra_costs.push(lowered);
            }
        }
    }
    if let Some(nz) = NonZeroU8::new(snow_mana) {
        extra_costs.push(ExtraActivationCost::PaySnowMana(nz));
    }
    Ok((mana, x_symbols, hybrids, extra_costs))
}

fn extract_keyword_activation_cost(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
    err: &'static str,
) -> LowerResult<(
    ManaCost,
    Vec<spellwake_engine::mana::HybridSymbol>,
    Vec<ExtraActivationCost>,
)> {
    let (mana, x, hybrids, extra_costs) = extract_keyword_activation_cost_with_x(costs, ctx, err)?;
    if x != 0 {
        return Err(LoweringError::Unsupported(err));
    }
    Ok((mana, hybrids, extra_costs))
}

fn lower_hybrids_into_extra_costs(
    mana: &mut ManaCost,
    hybrids: Vec<spellwake_engine::mana::HybridSymbol>,
    extra_costs: &mut Vec<ExtraActivationCost>,
    err: &'static str,
) -> LowerResult<()> {
    for sym in hybrids {
        let Some(slot) = mana.required.get_mut(&sym.first) else {
            return Err(LoweringError::Unsupported(err));
        };
        if !slot.is_positive() {
            return Err(LoweringError::Unsupported(err));
        }
        *slot = slot.minus(&1.into());
        if !slot.is_positive() {
            mana.required.remove(&sym.first);
        }
        let alt = match sym.alternative {
            HybridAlternative::Mana(c) => ExtraActivationCost::PayMana(ManaCost::one(c)),
            HybridAlternative::TwoGeneric => {
                ExtraActivationCost::PayMana(ManaCost::generic(2.into()))
            }
            HybridAlternative::TwoLife => {
                ExtraActivationCost::PayLife(spellwake_engine::activated::ExtraLifeCost::Fixed(2))
            }
            HybridAlternative::ManaOrTwoLife(c) => ExtraActivationCost::Either(
                Box::new(ExtraActivationCost::PayMana(ManaCost::one(c))),
                Box::new(ExtraActivationCost::PayLife(
                    spellwake_engine::activated::ExtraLifeCost::Fixed(2),
                )),
            ),
        };
        extra_costs.push(ExtraActivationCost::Either(
            Box::new(ExtraActivationCost::PayMana(ManaCost::one(sym.first))),
            Box::new(alt),
        ));
    }
    Ok(())
}

fn extract_keyword_activation_cost_param(
    param: &Option<v2::KeywordParam>,
    ctx: &mut LowerCtx<'_>,
    err: &'static str,
) -> LowerResult<(
    ManaCost,
    Vec<spellwake_engine::mana::HybridSymbol>,
    Vec<ExtraActivationCost>,
)> {
    let Some(v2::KeywordParam::Cost(costs)) = param else {
        return Err(LoweringError::Unsupported(err));
    };
    extract_keyword_activation_cost(costs, ctx, err)
}

fn lower_kicker_cost(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<AdditionalCastCost> {
    if costs.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:kicker-empty"));
    }
    if let [v2::Cost::Mana(mc)] = costs {
        let (mana, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
        if !hybrids.is_empty() {
            return Err(LoweringError::Unsupported("v2:kw:kicker-hybrid"));
        }
        if snow == 0 {
            return match x {
                0 => Ok(AdditionalCastCost::Kicker(mana)),
                1 => Ok(AdditionalCastCost::KickerX(mana)),
                _ => Err(LoweringError::Unsupported("v2:kw:kicker-multi-x")),
            };
        }
        if x == 0
            && let Some(nz) = NonZeroU8::new(snow)
        {
            return Ok(AdditionalCastCost::KickerExtra {
                mana,
                extra: vec![ExtraActivationCost::PaySnowMana(nz)],
            });
        }
        return Err(LoweringError::Unsupported("v2:kw:kicker-snow-x"));
    }

    let mut mana = ManaCost::free();
    let mut snow_mana: u8 = 0;
    let mut extra = Vec::new();
    for atom in costs {
        if let v2::Cost::Mana(mc) = atom {
            let (part, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
            if x != 0 || !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:kicker-complex-mana"));
            }
            merge_mana_cost(&mut mana, &part);
            snow_mana = snow_mana
                .checked_add(snow)
                .ok_or(LoweringError::Unsupported("v2:kw:kicker-snow-overflow"))?;
        } else {
            let lowered = lower_extra_cost_atom(atom, ctx)?;
            if is_battlefield_only_source_cost(&lowered) {
                return Err(LoweringError::Unsupported("v2:kw:kicker-source-cost"));
            }
            extra.push(lowered);
        }
    }
    if let Some(nz) = NonZeroU8::new(snow_mana) {
        extra.push(ExtraActivationCost::PaySnowMana(nz));
    }
    if extra.is_empty() {
        Ok(AdditionalCastCost::Kicker(mana))
    } else {
        Ok(AdditionalCastCost::KickerExtra { mana, extra })
    }
}

fn lower_flashback_keyword(
    param: &Option<v2::KeywordParam>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let Some(v2::KeywordParam::Cost(costs)) = param else {
        return Err(LoweringError::Unsupported("v2:kw:flashback-param"));
    };
    if costs.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:flashback-empty"));
    }
    let mut mana = ManaCost::free();
    let mut x_symbols: u8 = 0;
    let mut life: u16 = 0;
    let mut sac_creatures: u8 = 0;
    let mut tap_white_creatures: u8 = 0;
    let mut extra_costs: Vec<ExtraActivationCost> = Vec::new();

    for atom in costs {
        match atom {
            v2::Cost::Mana(mc) => {
                let (mut part, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
                if snow != 0 {
                    return Err(LoweringError::Unsupported("v2:kw:flashback-complex-mana"));
                }
                if !hybrids.is_empty() {
                    lower_hybrids_into_extra_costs(
                        &mut part,
                        hybrids,
                        &mut extra_costs,
                        "v2:kw:flashback-complex-mana",
                    )?;
                }
                merge_mana_cost(&mut mana, &part);
                x_symbols = x_symbols
                    .checked_add(x)
                    .ok_or(LoweringError::Unsupported("v2:kw:flashback-x-overflow"))?;
            }
            v2::Cost::PayLife(v2::ValueExpr::Const(n)) if *n > 0 && life == 0 => {
                life = u16::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:flashback-life"))?;
            }
            v2::Cost::Sacrifice {
                count: v2::ValueExpr::Const(n),
                filter,
            } if *n > 0
                && *n <= i32::from(u8::MAX)
                && sac_creatures == 0
                && filter.all_types.union(filter.any_types) == AstCardTypeMask::CREATURE
                && filter.forbidden_types.is_empty()
                && filter.subtypes.is_empty()
                && filter.any_colors.is_empty() =>
            {
                sac_creatures = *n as u8;
            }
            v2::Cost::TapUntapped {
                count: v2::ValueExpr::Const(n),
                filter,
            } if *n > 0
                && *n <= i32::from(u8::MAX)
                && tap_white_creatures == 0
                && filter.all_types.union(filter.any_types) == AstCardTypeMask::CREATURE
                && filter.any_colors == ColorMask::WHITE
                && filter.forbidden_types.is_empty()
                && filter.subtypes.is_empty() =>
            {
                tap_white_creatures = *n as u8;
            }
            other => {
                let lowered = lower_extra_cost_atom(other, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:flashback-non-mana"))?;
                if is_battlefield_only_source_cost(&lowered) {
                    return Err(LoweringError::Unsupported("v2:kw:flashback-non-mana"));
                }
                extra_costs.push(lowered);
            }
        }
    }

    if program.flashback.replace(mana).is_some() {
        return Err(LoweringError::Unsupported("v2:kw:duplicate-flashback"));
    }
    program.flashback_x_mana_symbols = x_symbols;
    program.flashback_life = life;
    program.flashback_sacrifice_creatures = sac_creatures;
    program.flashback_tap_white_creatures = tap_white_creatures;
    program.flashback_extra_costs = extra_costs;
    Ok(())
}

fn lower_escape_cost(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(ManaCost, u16, u8, Vec<ExtraActivationCost>)> {
    let mut mana: Option<ManaCost> = None;
    let mut exile: Option<u16> = None;
    let mut min_card_types: u8 = 0;
    let mut extra_costs: Vec<ExtraActivationCost> = Vec::new();
    for atom in costs {
        match atom {
            v2::Cost::Mana(mc) if mana.is_none() => {
                mana = Some(lower_v2_fixed_mana_cost(mc)?);
            }
            v2::Cost::Exile {
                count: v2::ValueExpr::Const(n),
                filter,
                from,
            } if exile.is_none()
                && *n > 0
                && filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
                && from
                    .first()
                    .or_else(|| filter.zones.first())
                    .is_some_and(|z| z.zone == v2::ZoneKind::Graveyard) =>
            {
                let qty = u16::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:escape-count"))?;
                exile = Some(qty);
            }
            v2::Cost::Exile {
                count: v2::ValueExpr::Var(v2::VarName::X),
                filter,
                from,
            } if min_card_types == 0
                && filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
                && from
                    .first()
                    .or_else(|| filter.zones.first())
                    .is_some_and(|z| z.zone == v2::ZoneKind::Graveyard)
                && let Some(n) = extract_min_card_types_among_bound(&filter.stat_bounds) =>
            {
                min_card_types = n;
            }
            other => {
                let lowered = lower_extra_cost_atom(other, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:kw:escape-cost"))?;
                if is_battlefield_only_source_cost(&lowered) {
                    return Err(LoweringError::Unsupported("v2:kw:escape-cost"));
                }
                extra_costs.push(lowered);
            }
        }
    }
    match (mana, exile, min_card_types) {
        (Some(m), Some(e), ct) => Ok((m, e, ct, extra_costs)),
        (Some(m), None, ct) if ct > 0 => Ok((m, 0, ct, extra_costs)),
        _ => Err(LoweringError::Unsupported("v2:kw:escape-incomplete")),
    }
}

fn extract_min_card_types_among_bound(bounds: &[v2::StatBound]) -> Option<u8> {
    bounds.iter().find_map(|b| {
        if b.stat == spellwake_oracle_compiler::ast::StatKind::ManaValue
            && b.op == spellwake_oracle_compiler::ast::CompareOp::Ge
            && let v2::ValueExpr::Add(lhs, rhs) = &*b.value
            && matches!(lhs.as_ref(), v2::ValueExpr::DistinctCardTypesAmong(_))
            && let v2::ValueExpr::Const(n) = rhs.as_ref()
            && *n > 0
        {
            u8::try_from(*n).ok()
        } else {
            None
        }
    })
}

pub(crate) fn lower_enchant_param(
    param: &Option<v2::KeywordParam>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EnchantRestriction> {
    match param {
        None => Ok(EnchantRestriction::Player),
        Some(v2::KeywordParam::Filter(flt)) => lower_enchant_filter(flt, ctx),
        Some(v2::KeywordParam::EnchantZone(zr)) => {
            use spellwake_engine::attachment::EnchantZoneKind;
            let zone = match zr.zone {
                v2::ZoneKind::Battlefield => EnchantZoneKind::Battlefield,
                v2::ZoneKind::Graveyard => EnchantZoneKind::Graveyard,
                v2::ZoneKind::Hand => EnchantZoneKind::Hand,
                v2::ZoneKind::Library => EnchantZoneKind::Library,
                v2::ZoneKind::Exile => EnchantZoneKind::Exile,
                v2::ZoneKind::Stack => EnchantZoneKind::Stack,
                v2::ZoneKind::CommandZone => EnchantZoneKind::Command,
                _ => return Err(LoweringError::Unsupported("v2:kw:enchant-param")),
            };
            let owner = match zr.owner {
                v2::ZoneOwner::You | v2::ZoneOwner::Default => ControllerFilter::You,
                v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => ControllerFilter::Opponent,
                v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => {
                    ControllerFilter::Any
                }
                _ => return Err(LoweringError::Unsupported("v2:kw:enchant-param")),
            };
            Ok(EnchantRestriction::Zone { zone, owner })
        }
        Some(v2::KeywordParam::EnchantAnyZone) => Ok(EnchantRestriction::AnyZone),
        Some(v2::KeywordParam::EnchantMultiple { count, filter }) if *count >= 2 => {
            let obj = lower_object_filter(filter, ctx)?;
            Ok(EnchantRestriction::Multiple {
                count: *count,
                filter: obj,
            })
        }
        Some(_) => Err(LoweringError::Unsupported("v2:kw:enchant-param")),
    }
}

fn lower_enchant_filter(
    flt: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EnchantRestriction> {
    if flt.zones.len() == 1
        && flt.zones[0].zone == v2::ZoneKind::Graveyard
        && !flt.any_spell
        && !flt.is_ability
    {
        let mut gy_flt = flt.clone();
        let owner_rel = match gy_flt.zones.remove(0).owner {
            v2::ZoneOwner::You | v2::ZoneOwner::Default => {
                Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
            }
            v2::ZoneOwner::Opponent => {
                Some(spellwake_oracle_compiler::ast::ControllerRelation::Opponent)
            }
            v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => None,
            _ => return Err(LoweringError::Unsupported("v2:kw:enchant-non-permanent")),
        };
        if let Some(rel) = owner_rel
            && gy_flt.owner.is_none()
        {
            gy_flt.owner = Some(rel);
        }
        gy_flt.any_card = false;
        let obj = lower_object_filter(&gy_flt, ctx)?;
        return Ok(EnchantRestriction::GraveyardCard(obj));
    }
    if flt.zones.len() == 1
        && flt.zones[0].zone == v2::ZoneKind::Hand
        && !flt.any_spell
        && !flt.is_ability
    {
        let mut hand_flt = flt.clone();
        let owner_rel = match hand_flt.zones.remove(0).owner {
            v2::ZoneOwner::You | v2::ZoneOwner::Default => {
                Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
            }
            v2::ZoneOwner::Opponent => {
                Some(spellwake_oracle_compiler::ast::ControllerRelation::Opponent)
            }
            v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => None,
            _ => return Err(LoweringError::Unsupported("v2:kw:enchant-non-permanent")),
        };
        if let Some(rel) = owner_rel
            && hand_flt.owner.is_none()
        {
            hand_flt.owner = Some(rel);
        }
        hand_flt.any_card = false;
        let obj = lower_object_filter(&hand_flt, ctx)?;
        return Ok(EnchantRestriction::HandCard(obj));
    }
    if ((flt.zones.len() == 1 && flt.zones[0].zone == v2::ZoneKind::Stack)
        || (flt.zones.is_empty() && flt.any_spell))
        && !flt.is_ability
    {
        let mut stack_flt = flt.clone();
        stack_flt.zones.clear();
        stack_flt.any_spell = false;
        stack_flt.any_card = false;
        let obj = lower_object_filter(&stack_flt, ctx)?;
        return Ok(EnchantRestriction::StackSpell(obj));
    }
    if !flt.zones.is_empty() || flt.any_spell || flt.any_card || flt.is_ability {
        return Err(LoweringError::Unsupported("v2:kw:enchant-non-permanent"));
    }
    if flt.predicates == [v2::FilterPredicate::PutOntoBattlefieldWithSelf]
        && flt.any_types == spellwake_oracle_compiler::ast::CardTypeMask::CREATURE
        && flt.all_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.controller.is_none()
        && flt.owner.is_none()
    {
        return Ok(EnchantRestriction::CreaturePutOntoBattlefieldBySource);
    }
    let obj = lower_object_filter(flt, ctx)?;
    if obj == ObjectFilter::any() {
        return Ok(EnchantRestriction::Permanent);
    }
    if obj == ObjectFilter::creature() {
        return Ok(EnchantRestriction::Creature);
    }
    if obj == ObjectFilter::creature().controlled() {
        return Ok(EnchantRestriction::CreatureYouControl);
    }
    if obj == ObjectFilter::creature().opposing() {
        return Ok(EnchantRestriction::CreatureAnOpponentControls);
    }
    if obj == ObjectFilter::artifact() {
        return Ok(EnchantRestriction::Artifact);
    }
    if obj == ObjectFilter::enchantment() {
        return Ok(EnchantRestriction::Enchantment);
    }
    if obj == ObjectFilter::land() {
        return Ok(EnchantRestriction::Land);
    }
    Ok(EnchantRestriction::Matching(obj))
}

fn ensure_controlled_creature_equip_filter(filter: ObjectFilter) -> ObjectFilter {
    let apply_clause = |mut c: spellwake_engine::program::ObjectClause| {
        if c.controller == ControllerFilter::Any {
            c.controller = ControllerFilter::You;
        }
        if c.required_types.is_empty() && c.any_types.is_empty() {
            c.required_types = spellwake_engine::program::CardTypeMask::CREATURE;
        }
        c
    };
    filter.map_clauses(apply_clause)
}

pub(crate) fn lower_protection_param(
    param: &v2::KeywordParam,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Vec<KeywordAbility>> {
    match param {
        v2::KeywordParam::Everything => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Everything,
        )]),
        v2::KeywordParam::Color(mask) => lower_color_mask_to_protections(*mask),
        v2::KeywordParam::ChosenColor => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_CHOSEN_COLOR,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::ChosenPlayer => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_CHOSEN_PLAYER,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::ChosenCardName => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_CHOSEN_NAME,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::ChosenCardType => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_CHOSEN_CARD_TYPE,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::ChosenSubtype => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_CHOSEN_CREATURE_TYPE,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::Filter(flt) => lower_protection_filter(flt, ctx),
        v2::KeywordParam::EnemyColoredMulticolored => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_ENEMY_COLORED_MULTICOLORED,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::ColorsAmong(flt)
            if flt.controller == Some(ControllerRelation::You)
                && flt.any_permanent
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.subtypes.is_empty()
                && flt.predicates.is_empty() =>
        {
            Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Clause(ProtectionClause {
                    flags: ProtectionClause::FLAG_COLORS_AMONG_PERMANENTS_YOU_CONTROL,
                    ..ProtectionClause::default()
                }),
            )])
        }
        v2::KeywordParam::WordCountInName(n) => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                word_count_in_name: *n,
                flags: ProtectionClause::FLAG_WORD_COUNT_IN_NAME,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::BlackBorders => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_BLACK_BORDERS,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::Watermarks => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_WATERMARKS,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::CollectorNumberParity { even } => {
            let flag = if *even {
                ProtectionClause::FLAG_EVEN_COLLECTOR_NUMBER
            } else {
                ProtectionClause::FLAG_ODD_COLLECTOR_NUMBER
            };
            Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Clause(ProtectionClause {
                    flags: flag,
                    ..ProtectionClause::default()
                }),
            )])
        }
        v2::KeywordParam::DieRolls => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_DIE_ROLLS,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::ArtistOfYourChoice => Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(ProtectionClause {
                flags: ProtectionClause::FLAG_CHOSEN_ARTIST,
                ..ProtectionClause::default()
            }),
        )]),
        v2::KeywordParam::NamesStartingWithStickerLetter => {
            Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Clause(ProtectionClause {
                    flags: ProtectionClause::FLAG_NAMES_STARTING_WITH_STICKER_LETTER,
                    ..ProtectionClause::default()
                }),
            )])
        }
        _ => Err(LoweringError::Unsupported("v2:kw:unsupported-protection")),
    }
}

fn lower_color_mask_to_protections(mask: ColorMask) -> LowerResult<Vec<KeywordAbility>> {
    let mut out = Vec::new();
    if (mask.0 & (ColorMask::WHITE).0) != 0 {
        out.push(KeywordAbility::ProtectionFromWhite);
    }
    if (mask.0 & (ColorMask::BLUE).0) != 0 {
        out.push(KeywordAbility::ProtectionFromBlue);
    }
    if (mask.0 & (ColorMask::BLACK).0) != 0 {
        out.push(KeywordAbility::ProtectionFromBlack);
    }
    if (mask.0 & (ColorMask::RED).0) != 0 {
        out.push(KeywordAbility::ProtectionFromRed);
    }
    if (mask.0 & (ColorMask::GREEN).0) != 0 {
        out.push(KeywordAbility::ProtectionFromGreen);
    }
    if out.is_empty() {
        return Err(LoweringError::Unsupported("v2:kw:empty-protection-color"));
    }
    Ok(out)
}

pub(crate) fn is_chosen_creature_type_creatures_protection_filter(flt: &v2::ObjectFilter) -> bool {
    let types = flt.all_types.union(flt.any_types);
    types == AstCardTypeMask::CREATURE
        && matches!(
            flt.predicates.as_slice(),
            [v2::FilterPredicate::OfChosenCreatureType]
        )
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && !flt.any_permanent
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability
}

fn is_plain_protection_filter_extras(flt: &v2::ObjectFilter) -> bool {
    flt.forbidden_types.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.is_empty()
        && !flt.any_permanent
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability
}

fn lower_protection_filter(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Vec<KeywordAbility>> {
    if let [v2::FilterPredicate::AnyOf(parts)] = flt.predicates.as_slice()
        && has_no_extra_kw_filter_fields(flt)
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.color_arity.is_none()
    {
        let mut out = Vec::new();
        for p in parts {
            out.extend(lower_protection_filter(p, ctx)?);
        }
        return if out.is_empty() {
            Err(LoweringError::Unsupported("v2:kw:empty-protection"))
        } else {
            Ok(out)
        };
    }

    if is_plain_protection_filter_extras(flt) {
        let types = flt.all_types.union(flt.any_types);
        if types.is_empty()
            && flt.required_supertypes.is_empty()
            && flt.controller.is_none()
            && let [bound] = flt.stat_bounds.as_slice()
            && bound.stat == StatKind::ManaValue
            && let v2::ValueExpr::Const(n) = bound.value.as_ref()
        {
            match bound.op {
                CompareOp::Le => {
                    if let Ok(mv) = u8::try_from(*n) {
                        return Ok(vec![KeywordAbility::ProtectionFrom(
                            ProtectionFromQuality::ManaValueAtMost(mv),
                        )]);
                    }
                }
                CompareOp::Lt => {
                    if let Some(mv) = n.checked_sub(1).and_then(|v| u8::try_from(v).ok()) {
                        return Ok(vec![KeywordAbility::ProtectionFrom(
                            ProtectionFromQuality::ManaValueAtMost(mv),
                        )]);
                    }
                }
                CompareOp::Ge => {
                    if let Ok(mv) = u8::try_from(*n) {
                        return Ok(vec![KeywordAbility::ProtectionFrom(
                            ProtectionFromQuality::ManaValueAtLeast(mv),
                        )]);
                    }
                }
                CompareOp::Gt => {
                    if let Some(mv) = n.checked_add(1).and_then(|v| u8::try_from(v).ok()) {
                        return Ok(vec![KeywordAbility::ProtectionFrom(
                            ProtectionFromQuality::ManaValueAtLeast(mv),
                        )]);
                    }
                }
                _ => {}
            }
        }
        if types.is_empty()
            && flt.controller.is_none()
            && flt.stat_bounds.is_empty()
            && flt.required_supertypes == SupertypeMask::SNOW
        {
            return Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Snow,
            )]);
        }
        if types == AstCardTypeMask::CREATURE
            && flt.controller.is_none()
            && flt.stat_bounds.is_empty()
            && flt.required_supertypes == SupertypeMask::LEGENDARY
        {
            return Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::LegendaryCreatures,
            )]);
        }
        if types.is_empty()
            && flt.required_supertypes.is_empty()
            && flt.stat_bounds.is_empty()
            && matches!(
                flt.controller,
                Some(
                    ControllerRelation::Opponents
                        | ControllerRelation::Opponent
                        | ControllerRelation::NotYou
                )
            )
        {
            return Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Opponents,
            )]);
        }
        if types == AstCardTypeMask::CREATURE
            && flt.required_supertypes.is_empty()
            && flt.stat_bounds.is_empty()
            && matches!(
                flt.controller,
                Some(
                    ControllerRelation::Opponents
                        | ControllerRelation::Opponent
                        | ControllerRelation::NotYou
                )
            )
        {
            return Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::OpponentCreatures,
            )]);
        }
    }

    if !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.forbidden_colors.is_empty()
        || flt.controller.is_some()
        || flt.owner.is_some()
        || !flt.zones.is_empty()
        || flt.combat.is_some()
        || flt.tapped.is_some()
        || flt.token.is_some()
        || !flt.required_keywords.is_empty()
        || !flt.forbidden_keywords.is_empty()
        || !flt.stat_bounds.is_empty()
        || !flt.flags.is_empty()
        || !flt.predicates.is_empty()
        || (!flt.subtypes.is_empty() && !flt.forbidden_subtypes.is_empty())
        || flt.any_spell
        || flt.is_ability
        || flt.any_permanent
        || flt.any_card
    {
        return lower_protection_clause(flt, ctx);
    }

    if !flt.any_colors.is_empty()
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.color_arity.is_none()
    {
        return lower_color_mask_to_protections(flt.any_colors);
    }

    if let Some(arity) = flt.color_arity
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
    {
        return match arity {
            ColorArity::Multicolored => Ok(vec![KeywordAbility::ProtectionFromMulticolored]),
            ColorArity::Monocolored => Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Monocolored,
            )]),
            ColorArity::Colorless => Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Colorless,
            )]),
            ColorArity::Colored => lower_color_mask_to_protections(
                ColorMask::WHITE
                    .union(ColorMask::BLUE)
                    .union(ColorMask::BLACK)
                    .union(ColorMask::RED)
                    .union(ColorMask::GREEN),
            ),
        };
    }

    if flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.color_arity.is_none()
    {
        let mask = flt.all_types.union(flt.any_types);
        if !mask.is_empty() && flt.all_types.is_empty() {
            let mut out = Vec::new();
            for (bit, ct) in card_type_mask_bits() {
                if (mask.0 & (bit).0) != 0 {
                    out.push(KeywordAbility::ProtectionFrom(
                        ProtectionFromQuality::CardType(ct),
                    ));
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
        if let Some(ct) = single_card_type_from_mask(mask) {
            return Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::CardType(ct),
            )]);
        }
    }

    if !flt.subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.color_arity.is_none()
        && (flt.subtypes.len() == 1 || flt.subtypes_match_any)
    {
        let types = flt.all_types.union(flt.any_types);
        let creatures_only = types == AstCardTypeMask::CREATURE;
        if (types.is_empty() || creatures_only)
            && flt
                .subtypes
                .iter()
                .all(|raw_sub| ctx.lookup_creature_type(raw_sub).is_some())
        {
            let mut out = Vec::new();
            for raw_sub in &flt.subtypes {
                if let Some(subtype) = ctx.lookup_creature_type(raw_sub) {
                    out.push(KeywordAbility::ProtectionFromSubtype(SubtypeProtection {
                        subtype,
                        creatures_only,
                        exclude_subtype: false,
                    }));
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
    }

    if flt.forbidden_subtypes.len() == 1
        && flt.subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.color_arity.is_none()
    {
        let types = flt.all_types.union(flt.any_types);
        let creatures_only = types == AstCardTypeMask::CREATURE;
        if (types.is_empty() || creatures_only)
            && let Some(subtype) = ctx.lookup_creature_type(&flt.forbidden_subtypes[0])
        {
            return Ok(vec![KeywordAbility::ProtectionFromSubtype(
                SubtypeProtection {
                    subtype,
                    creatures_only,
                    exclude_subtype: true,
                },
            )]);
        }
    }

    lower_protection_clause(flt, ctx)
}

fn resolve_protection_single_subtype(
    raw: &str,
    type_hint: AstCardTypeMask,
    ctx: &LowerCtx<'_>,
) -> Option<SingleSubtype> {
    if raw.eq_ignore_ascii_case("aura") {
        return Some(SingleSubtype::Aura);
    }
    let bits = type_hint.0;
    if (bits & AstCardTypeMask::LAND.0) != 0
        && let Some(lt) = LowerCtx::lookup_land_type(raw)
    {
        return Some(SingleSubtype::Land(lt));
    }
    if (bits & AstCardTypeMask::ARTIFACT.0) != 0
        && let Some(at) = LowerCtx::lookup_artifact_subtype(raw)
    {
        return Some(SingleSubtype::Artifact(at));
    }
    if (bits & AstCardTypeMask::ENCHANTMENT.0) != 0
        && let Some(et) = LowerCtx::lookup_enchantment_subtype(raw)
    {
        return Some(SingleSubtype::Enchantment(et));
    }
    if (bits & AstCardTypeMask::PLANESWALKER.0) != 0
        && let Some(pw) = LowerCtx::lookup_planeswalker_subtype(raw)
    {
        return Some(SingleSubtype::Planeswalker(pw));
    }
    if (bits & (AstCardTypeMask::INSTANT.0 | AstCardTypeMask::SORCERY.0)) != 0
        && let Some(sp) = LowerCtx::lookup_spell_subtype(raw)
    {
        return Some(SingleSubtype::Spell(sp));
    }
    if (bits & (AstCardTypeMask::CREATURE.0 | AstCardTypeMask::KINDRED.0)) != 0
        && let Some(ct) = ctx.lookup_creature_type(raw)
    {
        return Some(SingleSubtype::Creature(ct));
    }
    if let Some(lt) = LowerCtx::lookup_land_type(raw) {
        return Some(SingleSubtype::Land(lt));
    }
    if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
        return Some(SingleSubtype::Artifact(at));
    }
    if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
        return Some(SingleSubtype::Enchantment(et));
    }
    if let Some(pw) = LowerCtx::lookup_planeswalker_subtype(raw) {
        return Some(SingleSubtype::Planeswalker(pw));
    }
    if let Some(sp) = LowerCtx::lookup_spell_subtype(raw) {
        return Some(SingleSubtype::Spell(sp));
    }
    ctx.lookup_creature_type(raw).map(SingleSubtype::Creature)
}

fn is_commander_color_reference(subj: &v2::SubjectRef) -> bool {
    let v2::SubjectRef::Group(inner) = subj else {
        return false;
    };
    inner.flags == v2::FilterFlags::IS_COMMANDER
        && matches!(inner.controller, None | Some(ControllerRelation::You))
        && inner.all_types.is_empty()
        && inner.any_types.is_empty()
        && inner.forbidden_types.is_empty()
        && inner.required_supertypes.is_empty()
        && inner.forbidden_supertypes.is_empty()
        && inner.subtypes.is_empty()
        && inner.forbidden_subtypes.is_empty()
        && inner.any_colors.is_empty()
        && inner.forbidden_colors.is_empty()
        && inner.color_arity.is_none()
        && inner.owner.is_none()
        && inner.zones.is_empty()
        && inner.combat.is_none()
        && inner.tapped.is_none()
        && inner.token.is_none()
        && inner.required_keywords.is_empty()
        && inner.forbidden_keywords.is_empty()
        && inner.stat_bounds.is_empty()
        && inner.predicates.is_empty()
        && !inner.any_permanent
        && !inner.any_card
        && !inner.any_spell
        && !inner.is_ability
}

fn try_lower_dynamic_protection_filter(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> Option<spellwake_engine::characteristics::DynamicProtectionKind> {
    if !flt.all_types.is_empty()
        || !flt.any_types.is_empty()
        || !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.subtypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
        || !flt.any_colors.is_empty()
        || !flt.forbidden_colors.is_empty()
        || flt.color_arity.is_some()
        || flt.controller.is_some()
        || flt.owner.is_some()
        || !flt.zones.is_empty()
        || flt.combat.is_some()
        || flt.tapped.is_some()
        || flt.token.is_some()
        || !flt.required_keywords.is_empty()
        || !flt.forbidden_keywords.is_empty()
        || !flt.stat_bounds.is_empty()
        || !flt.flags.is_empty()
        || flt.any_permanent
        || flt.any_card
        || flt.any_spell
        || flt.is_ability
    {
        return None;
    }
    let [
        v2::FilterPredicate::SharesPropertyWith {
            property: v2::SharedProperty::Color,
            reference,
            negated: false,
        },
    ] = flt.predicates.as_slice()
    else {
        return None;
    };
    let query = match reference.as_ref() {
        v2::SubjectRef::SelfObject => spellwake_engine::toolbox::ObjectQuery::Source,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatObject,
        ) if ctx.in_trigger && ctx.trigger_has_object_subject => {
            spellwake_engine::toolbox::ObjectQuery::TriggerSubject
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) if ctx.has_object_target => {
            spellwake_engine::toolbox::ObjectQuery::Targets
        }
        _ => return None,
    };
    Some(spellwake_engine::characteristics::DynamicProtectionKind::ColorsOf(Box::new(query)))
}

fn lower_protection_clause(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Vec<KeywordAbility>> {
    use ProtectionClause as PC;

    let fail = || LoweringError::Unsupported("v2:kw:complex-protection-filter");

    if flt.owner.is_some()
        || !flt.zones.is_empty()
        || flt.combat.is_some()
        || !flt.required_keywords.is_empty()
        || !flt.forbidden_keywords.is_empty()
        || flt.any_card
    {
        return Err(fail());
    }

    let kind_count =
        usize::from(flt.is_ability) + usize::from(flt.any_spell) + usize::from(flt.any_permanent);
    if kind_count > 1 {
        return Err(fail());
    }

    if (flt.forbidden_supertypes.0 & SupertypeMask::HISTORIC.0) != 0 {
        return Err(fail());
    }

    let mut flags: u64 = 0;
    if (flt.required_supertypes.0 & SupertypeMask::HISTORIC.0) != 0 {
        flags |= PC::FLAG_HISTORIC;
    }
    let required_supertypes = lower_supertype_mask(flt.required_supertypes).map_err(|_| fail())?;
    let forbidden_supertypes =
        lower_supertype_mask(flt.forbidden_supertypes).map_err(|_| fail())?;

    if flt.is_ability {
        flags |= PC::FLAG_IS_ABILITY;
    }
    if flt.any_spell {
        flags |= PC::FLAG_IS_SPELL;
    }
    if flt.any_permanent {
        flags |= PC::FLAG_IS_PERMANENT;
    }
    match flt.tapped {
        Some(true) => flags |= PC::FLAG_TAPPED,
        Some(false) => flags |= PC::FLAG_UNTAPPED,
        None => {}
    }
    match flt.token {
        Some(true) => flags |= PC::FLAG_TOKEN,
        Some(false) => flags |= PC::FLAG_NONTOKEN,
        None => {}
    }
    match flt.controller {
        None => {}
        Some(ControllerRelation::You) => flags |= PC::FLAG_CONTROLLER_YOU,
        Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
            flags |= PC::FLAG_CONTROLLER_OPPONENT;
        }
        Some(ControllerRelation::NotYou) => flags |= PC::FLAG_CONTROLLER_NOT_YOU,
        Some(ControllerRelation::ChosenPlayer) => flags |= PC::FLAG_CHOSEN_PLAYER,
        Some(_) => return Err(fail()),
    }

    let mut rem_flags = flt.flags.0;
    if (rem_flags & v2::FilterFlags::MODIFIED.0) != 0 {
        flags |= PC::FLAG_MODIFIED;
        rem_flags &= !v2::FilterFlags::MODIFIED.0;
    }
    if (rem_flags & v2::FilterFlags::EQUIPPED.0) != 0 {
        flags |= PC::FLAG_EQUIPPED;
        rem_flags &= !v2::FilterFlags::EQUIPPED.0;
    }
    if (rem_flags & v2::FilterFlags::ENCHANTED.0) != 0 {
        flags |= PC::FLAG_ENCHANTED;
        rem_flags &= !v2::FilterFlags::ENCHANTED.0;
    }
    if (rem_flags & v2::FilterFlags::IS_COMMANDER.0) != 0 {
        flags |= PC::FLAG_COMMANDER;
        rem_flags &= !v2::FilterFlags::IS_COMMANDER.0;
    }
    if (rem_flags & v2::FilterFlags::NOT_COMMANDER.0) != 0 {
        flags |= PC::FLAG_NONCOMMANDER;
        rem_flags &= !v2::FilterFlags::NOT_COMMANDER.0;
    }
    if (rem_flags & v2::FilterFlags::WITH_ANY_COUNTER.0) != 0 {
        flags |= PC::FLAG_WITH_ANY_COUNTER;
        rem_flags &= !v2::FilterFlags::WITH_ANY_COUNTER.0;
    }
    if rem_flags != 0 {
        return Err(fail());
    }

    let color = match flt.color_arity {
        None => {
            if flt.any_colors.is_empty() && flt.forbidden_colors.is_empty() {
                ObjectColorFilter::Any
            } else {
                ObjectColorFilter::Mask {
                    any_of: lower_color_mask(flt.any_colors),
                    none_of: lower_color_mask(flt.forbidden_colors),
                }
            }
        }
        Some(ColorArity::Colorless)
            if flt.any_colors.is_empty() && flt.forbidden_colors.is_empty() =>
        {
            ObjectColorFilter::Colorless
        }
        Some(ColorArity::Colored)
            if flt.any_colors.is_empty() && flt.forbidden_colors.is_empty() =>
        {
            ObjectColorFilter::Colored
        }
        Some(ColorArity::Colored) if !flt.any_colors.is_empty() => ObjectColorFilter::Mask {
            any_of: lower_color_mask(flt.any_colors),
            none_of: lower_color_mask(flt.forbidden_colors),
        },
        Some(ColorArity::Monocolored)
            if flt.any_colors.is_empty() && flt.forbidden_colors.is_empty() =>
        {
            ObjectColorFilter::Monocolored
        }
        Some(ColorArity::Multicolored)
            if flt.any_colors.is_empty() && flt.forbidden_colors.is_empty() =>
        {
            ObjectColorFilter::Multicolored
        }
        _ => return Err(fail()),
    };

    let mut mv_min: u8 = 0;
    let mut mv_max: Option<u8> = None;
    for bound in &flt.stat_bounds {
        if bound.stat != StatKind::ManaValue {
            return Err(fail());
        }
        let v2::ValueExpr::Const(n) = bound.value.as_ref() else {
            return Err(fail());
        };
        match bound.op {
            CompareOp::Ge => {
                if *n > 0 {
                    let v = u8::try_from(*n).map_err(|_| fail())?;
                    mv_min = mv_min.max(v);
                }
            }
            CompareOp::Gt => {
                let next = n.checked_add(1).ok_or_else(fail)?;
                if next > 0 {
                    let v = u8::try_from(next).map_err(|_| fail())?;
                    mv_min = mv_min.max(v);
                }
            }
            CompareOp::Le => {
                let v = u8::try_from(*n).map_err(|_| fail())?;
                mv_max = Some(mv_max.map_or(v, |prev| prev.min(v)));
            }
            CompareOp::Lt => {
                let prev_n = n.checked_sub(1).ok_or_else(fail)?;
                let v = u8::try_from(prev_n).map_err(|_| fail())?;
                mv_max = Some(mv_max.map_or(v, |prev| prev.min(v)));
            }
            CompareOp::Eq => {
                let v = u8::try_from(*n).map_err(|_| fail())?;
                mv_min = mv_min.max(v);
                mv_max = Some(mv_max.map_or(v, |prev| prev.min(v)));
            }
        }
    }
    let mana_value_max = if let Some(max_v) = mv_max {
        if mv_min > max_v {
            return Err(fail());
        }
        flags |= PC::FLAG_HAS_MV_MAX;
        max_v
    } else {
        0
    };

    let mut counter_kind: Option<spellwake_engine::effects::CounterKind> = None;
    for pred in &flt.predicates {
        match pred {
            v2::FilterPredicate::ManaValueParity { odd: true } => flags |= PC::FLAG_ODD_MV,
            v2::FilterPredicate::ManaValueParity { odd: false } => flags |= PC::FLAG_EVEN_MV,
            v2::FilterPredicate::OfChosenColor => flags |= PC::FLAG_CHOSEN_COLOR,
            v2::FilterPredicate::OfChosenCreatureType => flags |= PC::FLAG_CHOSEN_CREATURE_TYPE,
            v2::FilterPredicate::OfChosenName => flags |= PC::FLAG_CHOSEN_NAME,
            v2::FilterPredicate::OfChosenPlayer(v2::PlayerRef::ChosenPlayer) => {
                flags |= PC::FLAG_CHOSEN_PLAYER;
            }
            v2::FilterPredicate::ControlledByPlayerRef(v2::PlayerRef::You) => {
                flags |= PC::FLAG_CONTROLLER_YOU;
            }
            v2::FilterPredicate::ControlledByPlayerRef(
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
            ) => {
                flags |= PC::FLAG_CONTROLLER_OPPONENT;
            }
            v2::FilterPredicate::ControlledByPlayerRef(v2::PlayerRef::ChosenPlayer) => {
                flags |= PC::FLAG_CHOSEN_PLAYER;
            }
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::Color,
                reference,
                negated: false,
            } if is_commander_color_reference(reference) => {
                flags |= PC::FLAG_COMMANDER_COLOR;
            }
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::Color,
                reference,
                negated: false,
            } if matches!(reference.as_ref(), v2::SubjectRef::SelfObject) => {
                flags |= PC::FLAG_EACH_OF_ITS_COLORS;
            }
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::CardType,
                reference,
                negated: false,
            } if matches!(
                reference.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheExiledCard)
            ) =>
            {
                flags |= PC::FLAG_EXILED_CARD_TYPES;
            }
            v2::FilterPredicate::CastThisTurn => {
                flags |= PC::FLAG_CAST_THIS_TURN;
            }
            v2::FilterPredicate::IsRingBearer => {
                flags |= PC::FLAG_RING_BEARER;
            }
            v2::FilterPredicate::MinCreatureTypes(2) => {
                flags |= PC::FLAG_TWO_OR_MORE_CREATURE_TYPES;
            }
            v2::FilterPredicate::HasCounterKind(ck) if counter_kind.is_none() => {
                counter_kind = Some(super::atoms::lower_counter_kind(ck).map_err(|_| fail())?);
            }
            v2::FilterPredicate::IsWordy => {
                flags |= PC::FLAG_WORDY;
            }
            v2::FilterPredicate::HasArtFeature(v2::ArtFeature::OpenMouthLooseLips) => {
                flags |= PC::FLAG_OPEN_MOUTH_ART;
            }
            _ => return Err(fail()),
        }
    }

    if let Some(ck) = counter_kind {
        let only_perm_counter = flt.any_permanent
            && flt.any_types.is_empty()
            && flt.all_types.is_empty()
            && flt.forbidden_types.is_empty()
            && required_supertypes.is_empty()
            && forbidden_supertypes.is_empty()
            && color == ObjectColorFilter::Any
            && flt.subtypes.is_empty()
            && flt.forbidden_subtypes.is_empty()
            && mv_min == 0
            && mv_max.is_none()
            && (flags & !(PC::FLAG_IS_PERMANENT | PC::FLAG_WITH_ANY_COUNTER)) == 0;
        if only_perm_counter {
            return Ok(vec![KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::WithCounter(ck),
            )]);
        }
        return Err(fail());
    }

    let base = ProtectionClause {
        any_types: lower_engine_type_mask(flt.any_types),
        required_types: lower_engine_type_mask(flt.all_types),
        forbidden_types: lower_engine_type_mask(flt.forbidden_types),
        required_supertypes,
        forbidden_supertypes,
        color,
        subtype: None,
        mana_value_min: mv_min,
        mana_value_max,
        word_count_in_name: 0,
        flags,
    };

    let type_hint = flt.all_types.union(flt.any_types);
    if !flt.subtypes.is_empty() && !flt.forbidden_subtypes.is_empty() {
        return Err(fail());
    }
    if !flt.subtypes.is_empty() {
        if flt.subtypes.len() > 1 && !flt.subtypes_match_any {
            return Err(fail());
        }
        let mut out = Vec::with_capacity(flt.subtypes.len());
        for raw_sub in &flt.subtypes {
            if raw_sub.eq_ignore_ascii_case("ring-bearer")
                || raw_sub.eq_ignore_ascii_case("ring-bearers")
            {
                let mut clause = base;
                clause.flags |= PC::FLAG_RING_BEARER;
                out.push(KeywordAbility::ProtectionFrom(
                    ProtectionFromQuality::Clause(clause),
                ));
                continue;
            }
            let sub = resolve_protection_single_subtype(raw_sub, type_hint, ctx).ok_or(
                LoweringError::Unsupported("v2:kw:protection-unknown-subtype"),
            )?;
            let mut clause = base;
            clause.subtype = Some(sub);
            out.push(KeywordAbility::ProtectionFrom(
                ProtectionFromQuality::Clause(clause),
            ));
        }
        return Ok(out);
    }
    if !flt.forbidden_subtypes.is_empty() {
        if flt.forbidden_subtypes.len() > 1 {
            return Err(fail());
        }
        let sub = resolve_protection_single_subtype(&flt.forbidden_subtypes[0], type_hint, ctx)
            .ok_or(LoweringError::Unsupported(
                "v2:kw:protection-unknown-subtype",
            ))?;
        let mut clause = base;
        clause.subtype = Some(sub);
        clause.flags |= PC::FLAG_FORBID_SUBTYPE;
        return Ok(vec![KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Clause(clause),
        )]);
    }

    if base == ProtectionClause::default() {
        return Err(fail());
    }

    Ok(vec![KeywordAbility::ProtectionFrom(
        ProtectionFromQuality::Clause(base),
    )])
}

pub(crate) fn lower_hexproof_from_param(
    param: &v2::KeywordParam,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Vec<HexproofQuality>> {
    match param {
        v2::KeywordParam::ChosenColor => Ok(vec![HexproofQuality::ChosenColor]),
        v2::KeywordParam::Color(mask) => {
            let mut out = Vec::new();
            if (mask.0 & (ColorMask::WHITE).0) != 0 {
                out.push(HexproofQuality::Color(Color::White));
            }
            if (mask.0 & (ColorMask::BLUE).0) != 0 {
                out.push(HexproofQuality::Color(Color::Blue));
            }
            if (mask.0 & (ColorMask::BLACK).0) != 0 {
                out.push(HexproofQuality::Color(Color::Black));
            }
            if (mask.0 & (ColorMask::RED).0) != 0 {
                out.push(HexproofQuality::Color(Color::Red));
            }
            if (mask.0 & (ColorMask::GREEN).0) != 0 {
                out.push(HexproofQuality::Color(Color::Green));
            }
            if out.is_empty() {
                Err(LoweringError::Unsupported("v2:kw:hexproof-empty-color"))
            } else {
                Ok(out)
            }
        }
        v2::KeywordParam::Filter(flt) => {
            if let [v2::FilterPredicate::AnyOf(parts)] = flt.predicates.as_slice()
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.subtypes.is_empty()
            {
                let mut out = Vec::new();
                for p in parts {
                    out.extend(lower_hexproof_from_param(
                        &v2::KeywordParam::Filter(Box::new(p.clone())),
                        ctx,
                    )?);
                }
                return Ok(out);
            }
            if flt.is_ability {
                return Ok(vec![HexproofQuality::ActivatedOrTriggeredAbility]);
            }
            if has_no_extra_kw_filter_fields(flt)
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.subtypes.is_empty()
                && flt.required_supertypes.is_empty()
                && flt.forbidden_supertypes.is_empty()
                && matches!(
                    flt.predicates.as_slice(),
                    [v2::FilterPredicate::SharesPropertyWith {
                        property: v2::SharedProperty::Color,
                        reference,
                        negated: false,
                    }] if matches!(reference.as_ref(), v2::SubjectRef::SelfObject)
                )
            {
                return Ok(vec![HexproofQuality::EachOfItsColors]);
            }
            let plain_extras = has_no_extra_kw_filter_fields_except_color(flt)
                && flt.required_supertypes.is_empty()
                && flt.forbidden_supertypes.is_empty()
                && flt.predicates.is_empty();
            if plain_extras
                && !flt.any_colors.is_empty()
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.subtypes.is_empty()
                && flt.color_arity.is_none()
            {
                return lower_hexproof_from_param(&v2::KeywordParam::Color(flt.any_colors), ctx);
            }
            if plain_extras
                && let Some(arity) = flt.color_arity
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.subtypes.is_empty()
                && flt.any_colors.is_empty()
            {
                return match arity {
                    ColorArity::Monocolored => Ok(vec![HexproofQuality::Monocolored]),
                    ColorArity::Multicolored => Ok(vec![HexproofQuality::Multicolored]),
                    ColorArity::Colored => Ok(vec![
                        HexproofQuality::Color(Color::White),
                        HexproofQuality::Color(Color::Blue),
                        HexproofQuality::Color(Color::Black),
                        HexproofQuality::Color(Color::Red),
                        HexproofQuality::Color(Color::Green),
                    ]),
                    _ => Err(LoweringError::Unsupported("v2:kw:hexproof-color-arity")),
                };
            }
            if let Some(ct) = single_card_type_from_filter(flt) {
                return Ok(vec![HexproofQuality::CardType(ct)]);
            }
            if plain_extras
                && flt.all_types.is_empty()
                && !flt.any_types.is_empty()
                && flt.subtypes.is_empty()
                && flt.any_colors.is_empty()
                && flt.color_arity.is_none()
            {
                let mut out = Vec::new();
                for (bit, ct) in card_type_mask_bits() {
                    if (flt.any_types.0 & bit.0) != 0 {
                        out.push(HexproofQuality::CardType(ct));
                    }
                }
                if !out.is_empty() {
                    return Ok(out);
                }
            }
            if plain_extras
                && !flt.subtypes.is_empty()
                && (flt.subtypes.len() == 1 || flt.subtypes_match_any)
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.any_colors.is_empty()
                && flt.color_arity.is_none()
            {
                let mut out = Vec::new();
                for raw in &flt.subtypes {
                    if let Some(st) = ctx.lookup_creature_type(raw) {
                        out.push(HexproofQuality::Subtype(st));
                    } else {
                        return Err(LoweringError::Unsupported("v2:kw:hexproof-filter"));
                    }
                }
                if !out.is_empty() {
                    return Ok(out);
                }
            }
            Err(LoweringError::Unsupported("v2:kw:hexproof-filter"))
        }
        _ => Err(LoweringError::Unsupported("v2:kw:hexproof-param")),
    }
}

fn card_type_mask_bits() -> [(AstCardTypeMask, CardType); 9] {
    [
        (AstCardTypeMask::ARTIFACT, CardType::Artifact),
        (AstCardTypeMask::BATTLE, CardType::Battle),
        (AstCardTypeMask::CREATURE, CardType::Creature),
        (AstCardTypeMask::ENCHANTMENT, CardType::Enchantment),
        (AstCardTypeMask::INSTANT, CardType::Instant),
        (AstCardTypeMask::KINDRED, CardType::Kindred),
        (AstCardTypeMask::LAND, CardType::Land),
        (AstCardTypeMask::PLANESWALKER, CardType::Planeswalker),
        (AstCardTypeMask::SORCERY, CardType::Sorcery),
    ]
}

fn single_card_type_from_mask(mask: AstCardTypeMask) -> Option<CardType> {
    let mut found = None;
    for (bit, ct) in card_type_mask_bits() {
        if (mask.0 & (bit).0) != 0 {
            if found.is_some() {
                return None;
            }
            found = Some(ct);
        }
    }
    found
}

fn lower_typecycling_search_matcher(
    flt: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<SearchCardMatcher> {
    let plain_subtype_only = has_no_extra_kw_filter_fields(flt)
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.predicates.is_empty()
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.subtypes.len() == 1;
    if plain_subtype_only && let Some(lt) = LowerCtx::lookup_land_type(&flt.subtypes[0]) {
        return Ok(SearchCardMatcher::LandSubtypes {
            subtypes: BTreeSet::from([lt]),
            require_land_type: false,
        });
    }
    if plain_subtype_only && let Some(ct) = ctx.lookup_creature_type(&flt.subtypes[0]) {
        return Ok(SearchCardMatcher::CreatureSubtype(ct));
    }
    let ef = lower_object_filter(flt, ctx)?;
    Ok(SearchCardMatcher::Filtered(Box::new(ef)))
}

fn single_card_type_from_filter(flt: &v2::ObjectFilter) -> Option<CardType> {
    if !flt.subtypes.is_empty() || !flt.forbidden_types.is_empty() {
        return None;
    }
    single_card_type_from_mask(flt.all_types.union(flt.any_types))
}

/// Ensure imported helper types stay cleanly referenced.
#[allow(dead_code)]
fn _unused_kw_check() {
    let _ = (
        std::any::TypeId::of::<HandDiscardKeyword>(),
        std::any::TypeId::of::<MoveSubjectRef>(),
        std::any::TypeId::of::<SubjectDestination>(),
    );
}
