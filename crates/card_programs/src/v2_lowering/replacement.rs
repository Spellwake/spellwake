//! Strictly-typed lowering from `v2::ir::Replacement` to native `spellwake_engine`
//! replacement effects (`EntryTap`, `EntryCounterAbility`, `EntryCopyRule`,
//! `ZoneReplacementAbility`, `StaticContinuousAbility::{DamageRule, Modifier, EventReplacement}`,
//! and `TemporaryRuleKind`).
//!
//! Every unhandled `v2::ir::Replacement` variant or modifier fails closed with
//! `Err(LoweringError::Unsupported("v2:..."))`. No raw text inspection is performed.

use std::collections::BTreeSet;

use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeId};
use spellwake_engine::{
    characteristics::{
        AbilityChange, Color, ControllerSelector, DamagePreventFollowup, DamagePreventMode,
        DamageRedirectTarget, KeywordAbility, PermanentSelector, PowerToughness, ReplaceableEvent,
        ResolvedDuration, ResolvedPart, StaticContinuousAbility, StaticDamageKind, StaticDamageOp,
        StaticDamageRecipient, StaticDamageRule, StaticDrawRule, StaticModifierRule,
        StaticReplacementAction, StaticRestriction, SubtypeOperation, TypeChange, TypeOperation,
    },
    effects::CounterKind as EngineCounterKind,
    land::{EntryTap, LandType},
    mana::ManaType,
    program::{
        AffectedPlayers, ArtifactSubtype, AsEntersSpec, BodyTarget, CardType,
        CardTypeMask as EngineCardTypeMask, Comparison, ConditionalCastCost,
        ConditionalEntryCopyGrant, EffectSubject, EnchantmentSubtype, EntryCopyRule,
        EntryCopySpecExt, EntryCopyZone, EntryCounterAbility, EntryOptionEffect, EventValueKind,
        ExecutableBody, Instruction, ObjectClause, ObjectFilter, PlayerRelation, Program,
        ProgramKind, PublicZoneDestination, ResolutionCondition, ResolvingPlayer, SourceRelation,
        SourceStateExpr, Supertype, TemporaryRuleKind, ValueExpr as EngineValueExpr,
        ZoneActionKind, ZoneActionPredicate, ZoneObjectKind, ZoneReplacementAbility,
        ZoneReplacementChoice, ZoneReplacementExtra, ZoneReplacementSubject,
    },
    toolbox::{
        ApplyContinuousSpec, ConditionExpr as EngineConditionExpr, GraveyardSemantics,
        LibraryOrderPos, ZoneDest as EngineZoneDest,
    },
};
use spellwake_oracle_compiler::{
    ast::{CardTypeMask as AstCardTypeMask, ControllerRelation, TurnStepAst},
    v2::ir as v2,
};

use crate::v2_lowering::{
    atoms::{
        lower_card_type_set, lower_color_set, lower_counter_kind, lower_keyword_abilities,
        lower_step, lower_supertype_set, lower_world_affected_players,
    },
    card::lower_granted_face,
    condition::{lower_resolution_condition, lower_static_source_condition},
    ctx::{BodyAcc, LowerCtx},
    effect::lower_effect_body,
    error::{LowerResult, LoweringError},
    filter::{coalesce_disjunctive_clauses, lower_object_filter, lower_permanent_selector},
    static_ability::{
        lower_static_into_program, lower_subject_to_permanent_selector, push_static_ability,
    },
    token::lower_static_token_def,
    value::{lower_value_const, lower_value_expr},
};

/// Lower a `v2::Replacement` directly onto a permanent or spell [`Program`].
///
/// # Errors
/// Returns [`LoweringError::Unsupported`] whenever the replacement has no faithful native
/// engine representation or conflicts with an already-installed entry rule.
pub(crate) fn lower_replacement_into_program(
    rep: &v2::Replacement,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    lower_replacement_with_condition(rep, None, program, ctx)
}

/// Lower a `v2::StaticAbility::ConditionalReplacement` onto `program`.
pub(super) fn lower_conditional_replacement_into_program(
    condition: &v2::ConditionExpr,
    rep: &v2::Replacement,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    lower_replacement_with_condition(rep, Some(condition), program, ctx)
}

/// Lower a duration-scoped `v2::Replacement` into instructions on `acc` (for
/// `Effect::ApplyReplacement`).
///
/// # Errors
/// Returns [`LoweringError::Unsupported`] if the replacement cannot be represented as a
/// duration-scoped temporary rule or temporary static ability.
pub(crate) fn lower_temporary_replacement(
    rep: &v2::Replacement,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match rep {
        v2::Replacement::Compound(items) => {
            if items.is_empty() {
                return Err(LoweringError::Unsupported("v2:temp-replacement-empty"));
            }
            for item in items {
                lower_temporary_replacement(item, duration.clone(), acc, ctx)?;
            }
            Ok(())
        }
        v2::Replacement::Rule(v2::ReplacementRuleKind::LeaveBattlefieldExileInstead) => {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::exile_if_leaves_battlefield(EffectSubject::AbilitySource),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::Rule(v2::ReplacementRuleKind::CastSpellGraveyardExileInstead) => Err(
            LoweringError::Unsupported("v2:temp-replacement-cast-spell-gy-exile-without-cast"),
        ),
        v2::Replacement::Rule(v2::ReplacementRuleKind::LifeFloor(floor)) => {
            if *floor <= 0 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-life-floor-nonpositive",
                ));
            }
            let floor_u8 = u8::try_from(*floor)
                .map_err(|_| LoweringError::Unsupported("v2:replacement-life-floor-overflow"))?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::DamageRule {
                        id: ctx.alloc_static_id(),
                        rule: StaticDamageRule::MinimumLifeTotal {
                            floor: floor_u8,
                            require_creature: false,
                        },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::Rule(v2::ReplacementRuleKind::ExploreAgain(flt)) => {
            let ef = lower_object_filter(flt, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(
                        StaticContinuousAbility::EventReplacement {
                            id: ctx.alloc_static_id(),
                            event: ReplaceableEvent::Explore { filter: ef },
                            condition: None,
                            action: StaticReplacementAction::ModifyAmount {
                                add: Box::new(EngineValueExpr::literal(1)),
                                multiply: 1,
                            },
                        },
                    ),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::Rule(v2::ReplacementRuleKind::HalveOpponentCounters) => {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::HalveOpponentCounters,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::DamageCombatMultiplyToOpponent {
            source,
            opponent,
            factor,
        } if matches!(
            source,
            v2::SubjectRef::TargetObject { .. }
                | v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatCard
                )
        ) =>
        {
            if *factor <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-damage-combat-multiply-to-opponent",
                ));
            }
            let source_query = super::atoms::lower_subject_to_query(source, acc, ctx)?;
            let recipient = lower_damage_recipient(&v2::SubjectRef::Player(*opponent), ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::static_rule(
                    Some(source_query),
                    StaticContinuousAbility::DamageRule {
                        id: ctx.alloc_static_id(),
                        rule: StaticDamageRule::ModifyDamage {
                            source: None,
                            source_controller: PlayerRelation::AnyParticipant,
                            recipient,
                            kind: StaticDamageKind::CombatOnly,
                            op: StaticDamageOp::Multiply(*factor),
                        },
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::DamageRule(v2::DamageReplacement::PreventAll { target }) => {
            register_damage_subject_target(target, acc, ctx)?;
            let recipient = lower_damage_recipient(target, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::PreventDamageShield {
                        amount: None,
                        source: None,
                        source_chosen_color: false,
                        source_chosen_type: false,
                        source_chosen_object: false,
                        source_is_target: false,
                        half_round_down: false,
                        recipient,
                        combat_only: false,
                        one_shot: false,
                        divided: false,
                        followup: None,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::DamageRule(v2::DamageReplacement::RedirectAll { from, to }) => {
            if matches!(
                from,
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource | v2::AnaphoraRef::ThatDamage)
            ) {
                let to_tgt = lower_damage_redirect_target(to, ctx)?;
                let source_is_target = matches!(
                    to,
                    v2::SubjectRef::Player(v2::PlayerRef::ThatSpellController)
                );
                if source_is_target && !acc.target_set {
                    let mut sf = spellwake_engine::program::SpellFilter::any();
                    sf.object = ObjectFilter::Clause(ObjectClause {
                        any_types: EngineCardTypeMask::SORCERY,
                        ..ObjectClause::any()
                    });
                    acc.register_target(
                        BodyTarget::Spell {
                            filter: sf,
                            include_abilities: false,
                        },
                        v2::TargetCount::Exact(1),
                    )?;
                }
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::RedirectNextDamage {
                            source: None,
                            source_is_target,
                            from: StaticDamageRecipient::Any,
                            to: to_tgt,
                            combat_only: false,
                            amount: None,
                            one_shot: false,
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            let (from_rec, to_tgt) = if let (
                v2::SubjectRef::TargetObject {
                    filter: f1,
                    count: v2::TargetCount::Exact(1),
                    another: false,
                },
                v2::SubjectRef::TargetObject {
                    filter: f2,
                    count: v2::TargetCount::Exact(1),
                    another: true,
                },
            ) = (from, to)
                && f1 == f2
            {
                let (bt, _) = crate::v2_lowering::atoms::lower_subject_to_target(from, ctx)?;
                acc.register_target(bt, v2::TargetCount::Exact(2))?;
                ctx.has_object_target = true;
                (
                    StaticDamageRecipient::TargetObject,
                    DamageRedirectTarget::SecondTargetObject,
                )
            } else if let (
                v2::SubjectRef::TargetObject {
                    count: v2::TargetCount::Exact(1),
                    ..
                },
                v2::SubjectRef::TargetObject {
                    count: v2::TargetCount::Exact(1),
                    another: to_another,
                    ..
                },
            ) = (from, to)
                && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
            {
                let (bt1, _) = crate::v2_lowering::atoms::lower_subject_to_target(from, ctx)?;
                let (bt2, _) = crate::v2_lowering::atoms::lower_subject_to_target(to, ctx)?;
                let Some(k1) = spellwake_engine::program::SingleTargetKind::from_body_target(&bt1)
                else {
                    return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                };
                let Some(k2) = spellwake_engine::program::SingleTargetKind::from_body_target(&bt2)
                else {
                    return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                };
                let s1 = ctx.alloc_binding()?;
                let s2 = ctx.alloc_binding()?;
                let idx0 =
                    acc.register_multi_slot(spellwake_engine::program::TargetSlotSpec::new(
                        k1,
                        spellwake_engine::program::TargetBound::Fixed(1),
                        spellwake_engine::program::TargetBound::Fixed(1),
                        s1,
                    ))?;
                let mut slot2 = spellwake_engine::program::TargetSlotSpec::new(
                    k2,
                    spellwake_engine::program::TargetBound::Fixed(1),
                    spellwake_engine::program::TargetBound::Fixed(1),
                    s2,
                );
                if *to_another {
                    slot2 = slot2.with_relation(
                        spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(idx0),
                    );
                }
                acc.register_multi_slot(slot2)?;
                ctx.has_object_target = true;
                (
                    StaticDamageRecipient::BoundTarget(s1),
                    DamageRedirectTarget::BoundTarget(s2),
                )
            } else if let (Some(_from_another), Some(to_another)) = (
                damage_redirect_any_target_compound(from),
                damage_redirect_any_target_compound(to),
            ) && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
            {
                let s1 = ctx.alloc_binding()?;
                let s2 = ctx.alloc_binding()?;
                let idx0 =
                    acc.register_multi_slot(spellwake_engine::program::TargetSlotSpec::new(
                        spellwake_engine::program::SingleTargetKind::AnyTarget(
                            spellwake_engine::program::AnyTargetKind::Any,
                        ),
                        spellwake_engine::program::TargetBound::Fixed(1),
                        spellwake_engine::program::TargetBound::Fixed(1),
                        s1,
                    ))?;
                let mut slot2 = spellwake_engine::program::TargetSlotSpec::new(
                    spellwake_engine::program::SingleTargetKind::AnyTarget(
                        spellwake_engine::program::AnyTargetKind::Any,
                    ),
                    spellwake_engine::program::TargetBound::Fixed(1),
                    spellwake_engine::program::TargetBound::Fixed(1),
                    s2,
                );
                if to_another {
                    slot2 = slot2.with_relation(
                        spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(idx0),
                    );
                }
                acc.register_multi_slot(slot2)?;
                ctx.has_object_target = true;
                (
                    StaticDamageRecipient::BoundTarget(s1),
                    DamageRedirectTarget::BoundTarget(s2),
                )
            } else if let v2::SubjectRef::TargetObject {
                filter,
                count,
                another,
            } = to
                && crate::v2_lowering::atoms::has_target_filter_extras(filter, *count, ctx)
                && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
            {
                register_damage_subject_target(from, acc, ctx)?;
                let slot_id = crate::v2_lowering::atoms::register_target_object_slot(
                    filter, *count, *another, acc, ctx,
                )?;
                (
                    lower_damage_recipient(from, ctx)?,
                    DamageRedirectTarget::BoundTarget(slot_id),
                )
            } else {
                register_damage_subject_target(from, acc, ctx)?;
                register_damage_subject_target(to, acc, ctx)?;
                (
                    lower_damage_recipient(from, ctx)?,
                    lower_damage_redirect_target(to, ctx)?,
                )
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::RedirectNextDamage {
                        source: None,
                        source_is_target: false,
                        from: from_rec,
                        to: to_tgt,
                        combat_only: false,
                        amount: None,
                        one_shot: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::NextDrawInstead { player, instead } => {
            let affected = match player {
                v2::PlayerRef::You => AffectedPlayers::One(ResolvingPlayer::Controller),
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    AffectedPlayers::EachOpponent
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => AffectedPlayers::EachPlayer,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:temp-replacement-unsupported",
                    ));
                }
            };
            let (optional, body_slice): (bool, &[v2::Effect]) = match instead.as_slice() {
                [v2::Effect::Optional { body, .. }] => (true, body.as_slice()),
                slice => (false, slice),
            };
            let prev_last_player = ctx
                .last_player_target
                .replace(ResolvingPlayer::UniqueRelatedPlayer);
            let body_res = lower_effect_body(body_slice, ctx);
            ctx.last_player_target = prev_last_player;
            let mut exec_body = body_res?;
            normalize_inline_replacement_body(&mut exec_body);
            if exec_body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-targeted-instead-body",
                ));
            }
            if !is_supported_inline_replacement_body(&exec_body) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-instead-body-unsupported",
                ));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::one_shot_event_replacement(
                        StaticContinuousAbility::EventReplacement {
                            id: ctx.alloc_static_id(),
                            event: ReplaceableEvent::Draw { player: affected },
                            condition: None,
                            action: StaticReplacementAction::ReplaceWithBody {
                                optional,
                                body: Box::new(exec_body),
                            },
                        },
                    ),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::CreatureDealtDamageByDiesExile { source } => {
            if matches!(source, v2::SubjectRef::SelfObject)
                || matches!(
                    source,
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                )
            {
                let ability = build_damaged_by_source_dies_exile(ctx);
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::TemporaryZoneReplacement {
                            ability: Box::new(ability),
                            extra: None,
                        },
                        duration,
                    ),
                )));
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:temp-replacement-unsupported",
                ))
            }
        }
        v2::Replacement::DamageCombatMultiplyToOpponent { .. } => {
            let static_ability = lower_replacement_to_static_ability(rep, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(static_ability),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::DamageRule(v2::DamageReplacement::RedirectNext { amount, from, to }) => {
            if matches!(
                from,
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource | v2::AnaphoraRef::ThatDamage)
            ) {
                let to_tgt = lower_damage_redirect_target(to, ctx)?;
                let amt_opt = if matches!(amount, v2::ValueExpr::Const(0)) {
                    None
                } else {
                    Some(Box::new(lower_value_expr(amount, ctx)?))
                };
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::RedirectNextDamage {
                            source: None,
                            source_is_target: false,
                            from: StaticDamageRecipient::Any,
                            to: to_tgt,
                            combat_only: false,
                            amount: amt_opt,
                            one_shot: true,
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            let (from_rec, to_tgt) = if let (
                v2::SubjectRef::TargetObject {
                    filter: f1,
                    count: v2::TargetCount::Exact(1),
                    another: false,
                },
                v2::SubjectRef::TargetObject {
                    filter: f2,
                    count: v2::TargetCount::Exact(1),
                    another: true,
                },
            ) = (from, to)
                && f1 == f2
            {
                let (bt, _) = crate::v2_lowering::atoms::lower_subject_to_target(from, ctx)?;
                acc.register_target(bt, v2::TargetCount::Exact(2))?;
                ctx.has_object_target = true;
                (
                    StaticDamageRecipient::TargetObject,
                    DamageRedirectTarget::SecondTargetObject,
                )
            } else if let (
                v2::SubjectRef::TargetObject {
                    count: v2::TargetCount::Exact(1),
                    ..
                },
                v2::SubjectRef::TargetObject {
                    count: v2::TargetCount::Exact(1),
                    another: to_another,
                    ..
                },
            ) = (from, to)
                && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
            {
                let (bt1, _) = crate::v2_lowering::atoms::lower_subject_to_target(from, ctx)?;
                let (bt2, _) = crate::v2_lowering::atoms::lower_subject_to_target(to, ctx)?;
                let Some(k1) = spellwake_engine::program::SingleTargetKind::from_body_target(&bt1)
                else {
                    return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                };
                let Some(k2) = spellwake_engine::program::SingleTargetKind::from_body_target(&bt2)
                else {
                    return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                };
                let s1 = ctx.alloc_binding()?;
                let s2 = ctx.alloc_binding()?;
                let idx0 =
                    acc.register_multi_slot(spellwake_engine::program::TargetSlotSpec::new(
                        k1,
                        spellwake_engine::program::TargetBound::Fixed(1),
                        spellwake_engine::program::TargetBound::Fixed(1),
                        s1,
                    ))?;
                let mut slot2 = spellwake_engine::program::TargetSlotSpec::new(
                    k2,
                    spellwake_engine::program::TargetBound::Fixed(1),
                    spellwake_engine::program::TargetBound::Fixed(1),
                    s2,
                );
                if *to_another {
                    slot2 = slot2.with_relation(
                        spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(idx0),
                    );
                }
                acc.register_multi_slot(slot2)?;
                ctx.has_object_target = true;
                (
                    StaticDamageRecipient::BoundTarget(s1),
                    DamageRedirectTarget::BoundTarget(s2),
                )
            } else if let (Some(_from_another), Some(to_another)) = (
                damage_redirect_any_target_compound(from),
                damage_redirect_any_target_compound(to),
            ) && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
            {
                let s1 = ctx.alloc_binding()?;
                let s2 = ctx.alloc_binding()?;
                let idx0 =
                    acc.register_multi_slot(spellwake_engine::program::TargetSlotSpec::new(
                        spellwake_engine::program::SingleTargetKind::AnyTarget(
                            spellwake_engine::program::AnyTargetKind::Any,
                        ),
                        spellwake_engine::program::TargetBound::Fixed(1),
                        spellwake_engine::program::TargetBound::Fixed(1),
                        s1,
                    ))?;
                let mut slot2 = spellwake_engine::program::TargetSlotSpec::new(
                    spellwake_engine::program::SingleTargetKind::AnyTarget(
                        spellwake_engine::program::AnyTargetKind::Any,
                    ),
                    spellwake_engine::program::TargetBound::Fixed(1),
                    spellwake_engine::program::TargetBound::Fixed(1),
                    s2,
                );
                if to_another {
                    slot2 = slot2.with_relation(
                        spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(idx0),
                    );
                }
                acc.register_multi_slot(slot2)?;
                ctx.has_object_target = true;
                (
                    StaticDamageRecipient::BoundTarget(s1),
                    DamageRedirectTarget::BoundTarget(s2),
                )
            } else if let v2::SubjectRef::TargetObject {
                filter,
                count,
                another,
            } = to
                && crate::v2_lowering::atoms::has_target_filter_extras(filter, *count, ctx)
                && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
            {
                register_damage_subject_target(from, acc, ctx)?;
                let slot_id = crate::v2_lowering::atoms::register_target_object_slot(
                    filter, *count, *another, acc, ctx,
                )?;
                (
                    lower_damage_recipient(from, ctx)?,
                    DamageRedirectTarget::BoundTarget(slot_id),
                )
            } else {
                register_damage_subject_target(from, acc, ctx)?;
                register_damage_subject_target(to, acc, ctx)?;
                (
                    lower_damage_recipient(from, ctx)?,
                    lower_damage_redirect_target(to, ctx)?,
                )
            };
            let amt = lower_value_expr(amount, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::RedirectNextDamage {
                        source: None,
                        source_is_target: false,
                        from: from_rec,
                        to: to_tgt,
                        combat_only: false,
                        amount: Some(Box::new(amt)),
                        one_shot: true,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::DamageRule(v2::DamageReplacement::PreventFixed {
            source,
            target,
            amount,
        })
        | v2::Replacement::DamageRule(v2::DamageReplacement::PreventCombatFixed {
            source,
            target,
            amount,
        }) => {
            let combat_only = matches!(
                rep,
                v2::Replacement::DamageRule(v2::DamageReplacement::PreventCombatFixed { .. })
            );
            if let Some(t) = target {
                register_damage_subject_target(t, acc, ctx)?;
            }
            let src_flt = match source {
                Some(f) => Some(lower_object_filter(f, ctx)?),
                None => None,
            };
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            let amt = lower_value_expr(amount, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::PreventDamageShield {
                        amount: Some(Box::new(amt)),
                        source: src_flt,
                        source_chosen_color: false,
                        source_chosen_type: false,
                        source_chosen_object: false,
                        source_is_target: false,
                        half_round_down: false,
                        recipient,
                        combat_only,
                        one_shot: true,
                        divided: false,
                        followup: None,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::EventInstead { event, instead } => {
            if duration == ResolvedDuration::UntilEndOfTurn
                && acc.target_set
                && matches!(
                    acc.target,
                    BodyTarget::Object {
                        zone: spellwake_engine::program::TargetZone::Battlefield,
                        ..
                    }
                )
                && let v2::TriggerEvent::DealsDamage {
                    combat_only: false,
                    noncombat_only: false,
                    source:
                        Some(v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatCreature,
                        )),
                    target: ev_target,
                } = event
                && ev_target.as_ref().is_none_or(|t| {
                    matches!(
                        lower_damage_recipient(t, ctx),
                        Ok(StaticDamageRecipient::Any)
                    )
                })
                && let [
                    v2::Effect::DealDamage {
                        amount: v2::ValueExpr::Mul(lhs, rhs),
                        ..
                    },
                ] = instead.as_slice()
            {
                let mult_k = match (lhs.as_ref(), rhs.as_ref()) {
                    (
                        v2::ValueExpr::Const(k),
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::DealtDamageThisWay | v2::PriorActionKind::ThatMany,
                        ),
                    )
                    | (
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::DealtDamageThisWay | v2::PriorActionKind::ThatMany,
                        ),
                        v2::ValueExpr::Const(k),
                    ) if *k > 1 => Some(*k),
                    _ => None,
                };
                if let Some(k) = mult_k {
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::damage_multiplier(
                            spellwake_contracts::RulesInteger::from(i64::from(k)),
                        ),
                    )));
                    return Ok(());
                }
            }
            let event_has_general_filter = matches!(
                event,
                v2::TriggerEvent::Dies {
                    subject: v2::SubjectRef::All(_)
                        | v2::SubjectRef::Each(_)
                        | v2::SubjectRef::Group(_)
                } | v2::TriggerEvent::ZoneChange {
                    subject: v2::SubjectRef::All(_)
                        | v2::SubjectRef::Each(_)
                        | v2::SubjectRef::Group(_),
                    ..
                }
            );
            if event_has_general_filter
                && let Some((ability, extra)) =
                    try_lower_zone_replacement(event, instead, true, ctx)?
            {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::TemporaryZoneReplacement {
                            ability: Box::new(ability),
                            extra: extra.map(Box::new),
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            if let Some(temp_rule) = try_lower_temp_exile_replacement(event, instead, ctx)? {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(temp_rule, duration),
                )));
                return Ok(());
            }
            if let Some((ability, extra)) = try_lower_zone_replacement(event, instead, true, ctx)? {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::TemporaryZoneReplacement {
                            ability: Box::new(ability),
                            extra: extra.map(Box::new),
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            if let Some(static_ability) =
                try_lower_event_replacement_static(event, instead, None, ctx)?
            {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(static_ability),
                        duration,
                    ),
                )));
                return Ok(());
            }
            if let v2::TriggerEvent::ZoneChange {
                to: Some(v2::ZoneKind::Graveyard),
                subject,
                ..
            } = event
                && is_replaced_event_anaphora(subject)
                && let [
                    v2::Effect::ZoneOp {
                        op: v2::ZoneOpKind::Move,
                        subject: dest_subj,
                        to:
                            Some(v2::ZoneDest {
                                zone: v2::ZoneKind::Library,
                                library_position: Some(v2::LibraryPosition::Bottom),
                                ..
                            }),
                        ..
                    },
                ] = instead.as_slice()
                && is_replaced_event_anaphora(dest_subj)
            {
                let ability = ZoneReplacementAbility {
                    id: ctx.alloc_replacement_id(),
                    actions: ZoneActionPredicate::Any,
                    objects: ZoneObjectKind::Card,
                    subject: ZoneReplacementSubject::AnyObject,
                    destination: PublicZoneDestination::Graveyard,
                    replace_with: PublicZoneDestination::Library,
                    choice: ZoneReplacementChoice::Mandatory,
                    from_zone: None,
                    exclude_from_zone: None,
                    cast_from_exile: false,
                };
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::TemporaryZoneReplacement {
                            ability: Box::new(ability),
                            extra: None,
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            if let v2::TriggerEvent::ZoneChange {
                from: None,
                exclude_from: None,
                to: Some(v2::ZoneKind::Battlefield),
                subject: v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f),
                ..
            } = event
                && let [
                    v2::Effect::ZoneOp {
                        op: v2::ZoneOpKind::Move,
                        subject: dest_subj,
                        to:
                            Some(v2::ZoneDest {
                                zone: v2::ZoneKind::Battlefield,
                                under_control: Some(v2::ZoneOwner::You),
                                ..
                            }),
                        ..
                    },
                ] = instead.as_slice()
                && is_replaced_event_anaphora(dest_subj)
            {
                let mut stripped = (**f).clone();
                let opponents_only = matches!(
                    stripped.controller,
                    Some(
                        spellwake_oracle_compiler::ast::ControllerRelation::Opponent
                            | spellwake_oracle_compiler::ast::ControllerRelation::Opponents
                    )
                );
                if opponents_only {
                    stripped.controller = None;
                }
                let ef = lower_object_filter(&stripped, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(
                            StaticContinuousAbility::EventReplacement {
                                id: ctx.alloc_static_id(),
                                event: ReplaceableEvent::EnterBattlefield {
                                    filter: ef,
                                    opponents_only,
                                },
                                condition: None,
                                action: StaticReplacementAction::EnterUnderRuleController,
                            },
                        ),
                        duration,
                    ),
                )));
                return Ok(());
            }
            if let v2::TriggerEvent::DealtDamage {
                subject,
                combat_only,
            } = event
                && let v2::SubjectRef::TargetObject { .. } = subject
            {
                let (bt, tc) = super::atoms::lower_subject_to_target(subject, ctx)?;
                acc.register_target(bt, tc)?;
                let prev_target = ctx.has_object_target;
                let prev_in_trigger = ctx.in_trigger;
                ctx.has_object_target = true;
                ctx.in_trigger = false;
                let body_res = lower_effect_body(instead, ctx);
                ctx.has_object_target = prev_target;
                ctx.in_trigger = prev_in_trigger;
                let mut exec_body = body_res?;
                normalize_inline_replacement_body(&mut exec_body);
                if exec_body.target == BodyTarget::None
                    && is_supported_inline_replacement_body(&exec_body)
                {
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::PreventDamageShield {
                                amount: None,
                                source: None,
                                source_chosen_color: false,
                                source_chosen_type: false,
                                source_chosen_object: false,
                                source_is_target: false,
                                recipient: StaticDamageRecipient::TargetAny,
                                combat_only: *combat_only,
                                one_shot: true,
                                half_round_down: false,
                                divided: false,
                                followup: Some(Box::new(DamagePreventFollowup::InlineBody(
                                    Box::new(exec_body),
                                ))),
                            },
                            duration,
                        ),
                    )));
                    return Ok(());
                }
            }
            Err(LoweringError::Unsupported(
                "v2:temp-replacement-event-instead",
            ))
        }
        v2::Replacement::ConditionalEnters { condition, inner } => {
            if is_not_cast_subject_condition(condition)
                && let v2::Replacement::EventInstead { event, instead } = inner.as_ref()
                && let Some((ability, extra)) =
                    try_lower_not_cast_enters_zone_replacement(event, instead, true, false, ctx)?
            {
                if extra.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:temp-zone-replacement-with-extra",
                    ));
                }
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::TemporaryZoneReplacement {
                            ability: Box::new(ability),
                            extra: None,
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            let static_cond = lower_static_source_condition(condition, ctx)?;
            let static_ability = lower_replacement_to_static_ability(inner, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::conditional_temporary_static(static_cond, static_ability),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::ModifyDamage {
            source,
            target,
            add: 0,
            factor,
        } if *factor > 1
            && duration == ResolvedDuration::UntilEndOfTurn
            && acc.target_set
            && matches!(
                acc.target,
                BodyTarget::Object {
                    zone: spellwake_engine::program::TargetZone::Battlefield,
                    ..
                }
            )
            && source.as_ref().is_none_or(|src| {
                matches!(
                    src.predicates.as_slice(),
                    [v2::FilterPredicate::AffectedByPriorAction(
                        v2::PriorActionKind::ChosenThisWay
                    )]
                )
            })
            && target.as_ref().is_none_or(|t| {
                matches!(
                    lower_damage_recipient(t, ctx),
                    Ok(StaticDamageRecipient::Any)
                )
            }) =>
        {
            let mut spec = ApplyContinuousSpec::damage_multiplier(
                spellwake_contracts::RulesInteger::from(i64::from(*factor)),
            );
            spec.selector = Some(spellwake_engine::toolbox::ObjectQuery::Targets);
            acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            Ok(())
        }
        v2::Replacement::LoseLifeInsteadOfGain(_)
        | v2::Replacement::ModifyDamage { .. }
        | v2::Replacement::TokenRule { .. }
        | v2::Replacement::CounterRule { .. }
        | v2::Replacement::DamageRule(_)
        | v2::Replacement::PlayerRule { .. }
        | v2::Replacement::EntersWithCounters {
            subject: Some(_), ..
        }
        | v2::Replacement::TokenControllerOverride { .. }
        | v2::Replacement::RedirectDamageToPlayer { .. }
        | v2::Replacement::PreventDamageThreshold { .. }
        | v2::Replacement::AddCounterPlusOne { .. }
        | v2::Replacement::LandTappedManaOverride { .. }
        | v2::Replacement::PermanentTappedManaMultiply { .. }
        | v2::Replacement::SpellOrAbilityLifeGainBecomesLoss
        | v2::Replacement::Rule(v2::ReplacementRuleKind::ManaOverride(_)) => {
            let static_ability = lower_replacement_to_static_ability_inner(rep, true, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(static_ability),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::BasicLandManaOverride(mappings) => {
            for static_ability in lower_basic_land_mana_overrides(mappings, ctx)? {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(static_ability),
                        duration.clone(),
                    ),
                )));
            }
            Ok(())
        }
        v2::Replacement::DyingDealtDamageExile { source } => {
            let ability = build_damaged_by_matching_dies_exile(source, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::TemporaryZoneReplacement {
                        ability: Box::new(ability),
                        extra: None,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::Rule(_)
        | v2::Replacement::CounterSpellExileInstead { .. }
        | v2::Replacement::ColoredManaOverride { .. }
        | v2::Replacement::TriggerOnPlayerDrawAdditional { .. }
        | v2::Replacement::TriggerOnPlayerGainLifeAdditional { .. }
        | v2::Replacement::ConniveInstead { .. }
        | v2::Replacement::EntersWithFewerCounters { .. } => {
            if let Ok(static_ability) = lower_replacement_to_static_ability_inner(rep, true, ctx) {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(static_ability),
                        duration,
                    ),
                )));
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:temp-replacement-unsupported",
                ))
            }
        }
        v2::Replacement::EntersTapped { unless: None } => {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::NextSpellModifier {
                        player: ResolvingPlayer::Controller,
                        filter: None,
                        cost_override: None,
                        keyword: None,
                        cast_keyword: None,
                        affinity_filter: None,
                        grant_ability: None,
                        entry_counters: Vec::new(),
                        entry_tapped: true,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::EntersWithCounters {
            subject: None,
            kind,
            count,
            ..
        } => {
            let ek = lower_counter_kind(kind)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-nonpermanent-counter",
                ));
            }
            let amt = lower_value_expr(count, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::NextSpellModifier {
                        player: ResolvingPlayer::Controller,
                        filter: None,
                        cost_override: None,
                        keyword: None,
                        cast_keyword: None,
                        affinity_filter: None,
                        grant_ability: None,
                        entry_counters: vec![(ek, amt)],
                        entry_tapped: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::EntersTapped { .. }
        | v2::Replacement::AsEnters(_)
        | v2::Replacement::AsTurnedFaceUp(_)
        | v2::Replacement::EnterAsCopy { .. }
        | v2::Replacement::EnterAsCopyWithRider { .. }
        | v2::Replacement::ExcessDamageRedirect { .. }
        | v2::Replacement::CommanderTaxLifeInstead { .. }
        | v2::Replacement::UntapRemoveCountersInstead { .. }
        | v2::Replacement::ModularCounterPlusOne { .. }
        | v2::Replacement::NoteStatOnZoneChange { .. } => Err(LoweringError::Unsupported(
            "v2:temp-replacement-unsupported",
        )),
        v2::Replacement::EntersFromExileShuffleInstead { filter } => {
            let obj_filter = lower_object_filter(filter, ctx)?;
            let ability = ZoneReplacementAbility {
                id: ctx.alloc_replacement_id(),
                actions: ZoneActionPredicate::OneOf(BTreeSet::from([
                    ZoneActionKind::EffectEnterBattlefield,
                ])),
                objects: ZoneObjectKind::Card,
                subject: ZoneReplacementSubject::Matching {
                    filter: Box::new(obj_filter),
                    owner_relation: None,
                },
                destination: PublicZoneDestination::Battlefield,
                replace_with: PublicZoneDestination::Library,
                choice: ZoneReplacementChoice::Mandatory,
                from_zone: Some(spellwake_engine::program::SourceZoneKind::Exile),
                exclude_from_zone: None,
                cast_from_exile: true,
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::TemporaryZoneReplacement {
                        ability: Box::new(ability),
                        extra: None,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::SpellResolvesToHandInstead { player, filter }
            if *player == v2::PlayerRef::You =>
        {
            let mut stripped = filter.clone();
            stripped.zones.clear();
            let obj_filter = lower_object_filter(&stripped, ctx)?;
            let ability = ZoneReplacementAbility {
                id: ctx.alloc_replacement_id(),
                actions: ZoneActionPredicate::Any,
                objects: ZoneObjectKind::Card,
                subject: ZoneReplacementSubject::Matching {
                    filter: Box::new(obj_filter),
                    owner_relation: Some(PlayerRelation::Controller),
                },
                destination: PublicZoneDestination::Graveyard,
                replace_with: PublicZoneDestination::Hand,
                choice: ZoneReplacementChoice::Mandatory,
                from_zone: Some(spellwake_engine::program::SourceZoneKind::Stack),
                exclude_from_zone: None,
                cast_from_exile: false,
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::TemporaryZoneReplacement {
                        ability: Box::new(ability),
                        extra: None,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::TargetedLandManaColorOverride {
            subject,
            replaced_color,
            produce,
        } => {
            let sel = match subject {
                v2::SubjectRef::TargetObject { filter, .. } => {
                    let _ = crate::v2_lowering::atoms::lower_subject_to_query(subject, acc, ctx)?;
                    crate::v2_lowering::filter::lower_filter_to_permanent_selector(
                        filter, false, ctx,
                    )?
                }
                v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
                    crate::v2_lowering::filter::lower_filter_to_permanent_selector(f, false, ctx)?
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:temp-replacement-unsupported",
                    ));
                }
            };
            let to = match produce {
                v2::ManaSpec::Exact(mc) => match mc.symbols.as_slice() {
                    [v2::ManaSymbol::Colorless] => spellwake_engine::mana::ManaType::Colourless,
                    [v2::ManaSymbol::White] => spellwake_engine::mana::ManaType::White,
                    [v2::ManaSymbol::Blue] => spellwake_engine::mana::ManaType::Blue,
                    [v2::ManaSymbol::Black] => spellwake_engine::mana::ManaType::Black,
                    [v2::ManaSymbol::Red] => spellwake_engine::mana::ManaType::Red,
                    [v2::ManaSymbol::Green] => spellwake_engine::mana::ManaType::Green,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:stage4c:temp-replacement-unsupported",
                        ));
                    }
                },
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:temp-replacement-unsupported",
                    ));
                }
            };
            let effect = if let Some(mask) = replaced_color {
                let colors = lower_color_set(*mask);
                if colors.len() == 1 {
                    let from = match *colors.iter().next().expect("len 1") {
                        Color::White => spellwake_engine::mana::ManaType::White,
                        Color::Blue => spellwake_engine::mana::ManaType::Blue,
                        Color::Black => spellwake_engine::mana::ManaType::Black,
                        Color::Red => spellwake_engine::mana::ManaType::Red,
                        Color::Green => spellwake_engine::mana::ManaType::Green,
                    };
                    spellwake_engine::characteristics::ManaReplacementEffect::ReplaceSpecificType {
                        from,
                        to,
                    }
                } else {
                    spellwake_engine::characteristics::ManaReplacementEffect::OverrideType {
                        mana_type: to,
                        override_amount: false,
                        colored_only: true,
                    }
                }
            } else {
                spellwake_engine::characteristics::ManaReplacementEffect::OverrideType {
                    mana_type: to,
                    override_amount: false,
                    colored_only: false,
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::ManaReplacement {
                        id: ctx.alloc_static_id(),
                        rule: Box::new(
                            spellwake_engine::characteristics::ManaProductionReplacement {
                                source_filter: Some(sel),
                                player: PlayerRelation::AnyParticipant,
                                min_mana: None,
                                tap_only: true,
                                target_object: matches!(
                                    subject,
                                    v2::SubjectRef::TargetObject { .. }
                                ),
                                effect,
                            },
                        ),
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::RollDicePlusOneOpponentIgnores { target } => {
            let affected = match target {
                v2::PlayerRef::TargetPlayer => {
                    acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
                }
                v2::PlayerRef::TargetOpponent => {
                    acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
                }
                v2::PlayerRef::You => AffectedPlayers::One(ResolvingPlayer::Controller),
                v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                    AffectedPlayers::EachOpponent
                }
                v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => AffectedPlayers::EachPlayer,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:temp-replacement-unsupported",
                    ));
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::one_shot_event_replacement(
                        StaticContinuousAbility::EventReplacement {
                            id: ctx.alloc_static_id(),
                            event: ReplaceableEvent::RollDice {
                                player: affected,
                                planar: false,
                                sides: None,
                            },
                            condition: None,
                            action: StaticReplacementAction::RollExtraDieIgnoreHighest,
                        },
                    ),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::DamageFromTargetingSpellPrevented { target } => {
            let recipient = match target {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::It,
                ) if ctx.has_object_target => {
                    spellwake_engine::damage::PreventionRecipientSpec::Target
                }
                v2::SubjectRef::TargetObject { .. } => {
                    let (bt, tc) = crate::v2_lowering::atoms::lower_subject_to_target(target, ctx)?;
                    acc.register_target(bt, tc)?;
                    ctx.has_object_target = true;
                    spellwake_engine::damage::PreventionRecipientSpec::Target
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:temp-replacement-unsupported",
                    ));
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::prevent_damage(spellwake_engine::damage::TurnPreventionSpec {
                    combat_only: false,
                    source: spellwake_engine::damage::PreventionSourceSpec::TargetingRecipient,
                    recipient,
                    both_directions: false,
                }),
            )));
            Ok(())
        }
        v2::Replacement::OneDamageRemoveCounterInstead {
            target,
            counter,
            prevent: _,
        } => {
            let recipient = match target {
                v2::SubjectRef::SelfObject => StaticDamageRecipient::SelfObject,
                v2::SubjectRef::Player(v2::PlayerRef::You) => StaticDamageRecipient::Controller,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:temp-replacement-unsupported",
                    ));
                }
            };
            let ek = lower_counter_kind(counter)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-nonpermanent-counter",
                ));
            }
            let ability = build_modify_damage_ability(
                None,
                None,
                PlayerRelation::AnyParticipant,
                recipient,
                StaticDamageKind::Any,
                StaticDamageOp::PreventAndFollowup {
                    mode: DamagePreventMode::UpToSourceCounters(ek),
                    followup: DamagePreventFollowup::RemoveCountersFromSource {
                        kind: ek,
                        per_prevented: true,
                        use_attempted: false,
                    },
                },
                ctx,
            );
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(ability),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::SubjectEntersTappedAndAttacking { filter } => {
            let sel =
                lower_permanent_selector(&v2::SubjectRef::Group(Box::new(filter.clone())), ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::OthersEnterTappedAndAttacking {
                            selector: Box::new(sel),
                            condition: None,
                        },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::TurnFaceUpBeforeEvents {
            subject: _,
            on_damage,
            on_dealt_damage,
            on_tapped,
        } => {
            let flags = spellwake_engine::face_down::TurnFaceUpBeforeEvents {
                on_damage: *on_damage,
                on_dealt_damage: *on_dealt_damage,
                on_tapped: *on_tapped,
            };
            if flags.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:temp-replacement-unsupported",
                ));
            }
            acc.push(Instruction::StackOp(Box::new(
                spellwake_engine::toolbox::StackOpSpec {
                    target: spellwake_engine::toolbox::StackTargetSelector::Source,
                    op: spellwake_engine::toolbox::StackOpKind::RegisterTurnFaceUpBeforeEvents {
                        flags,
                    },
                },
            )));
            Ok(())
        }
        v2::Replacement::PlaneswalkInstead(_)
        | v2::Replacement::AssembleContraptionMultiply { .. }
        | v2::Replacement::RollDiceWithRider { .. }
        | v2::Replacement::GraveyardToLibraryBottomRevealed { .. }
        | v2::Replacement::CyclingDrawInstead { .. }
        | v2::Replacement::LandEnterWithExcessSacrifice { .. }
        | v2::Replacement::DamageToPlaneswalkerLeavesOneLoyalty { .. }
        | v2::Replacement::DamageHealsPreviousDamage { .. }
        | v2::Replacement::FirstExtraDrawEachTurnInstead { .. }
        | v2::Replacement::EntersOrTurnedFaceUpAsCopy { .. }
        | v2::Replacement::SpellResolvesToHandInstead { .. }
        | v2::Replacement::CycledEnoughTimesEnterBattlefield { .. } => Err(
            LoweringError::Unsupported("v2:stage4c:temp-replacement-unsupported"),
        ),
        v2::Replacement::HalveCounters {
            actor: v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
            include_players: true,
            rounding: spellwake_oracle_compiler::ast::Rounding::Down,
        } => {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::HalveOpponentCounters,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::PlaneswalkFromPlanarDieInstead {
            player: v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
            instead,
        } if {
            let inner = match instead.as_slice() {
                [v2::Effect::ReplacePrevious(inner)] => inner.as_slice(),
                other => other,
            };
            matches!(
                inner,
                [v2::Effect::MutatePlayer {
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::ChaosEnsues),
                    ..
                }]
            )
        } =>
        {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::PlanarDiePlaneswalkIsChaos,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::RerollDieResult {
            player,
            reroller,
            result,
            sides,
            optional,
        } => {
            if *result == 0 || *sides <= 1 || *result > *sides {
                return Err(LoweringError::Unsupported(
                    "v2:replacement:reroll-die-result",
                ));
            }
            let affected = lower_world_affected_players(*player, ctx)?;
            let reroller_affected = lower_world_affected_players(*reroller, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(
                        StaticContinuousAbility::EventReplacement {
                            id: ctx.alloc_static_id(),
                            event: ReplaceableEvent::RollDice {
                                player: affected,
                                planar: false,
                                sides: Some(*sides),
                            },
                            condition: None,
                            action: StaticReplacementAction::RerollDieResult {
                                reroller: reroller_affected,
                                result: *result,
                                sides: *sides,
                                optional: *optional,
                            },
                        },
                    ),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::Replacement::RollMultipleDiceTakeTotal {
            player,
            sides,
            count,
            next_time_only,
        } => {
            if *sides == 0 || *count <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement:roll-multiple-dice-take-total",
                ));
            }
            let affected = lower_world_affected_players(*player, ctx)?;
            let ability = StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::RollDice {
                    player: affected,
                    planar: false,
                    sides: Some(*sides),
                },
                condition: None,
                action: StaticReplacementAction::RollMultipleDiceTakeTotal { count: *count },
            };
            let rule = if *next_time_only {
                TemporaryRuleKind::one_shot_event_replacement(ability)
            } else {
                TemporaryRuleKind::temporary_static(ability)
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(rule, duration),
            )));
            Ok(())
        }
        v2::Replacement::PlaneswalkFromPlanarDieInstead { .. }
        | v2::Replacement::LoseLifePutShieldInHandOr { .. }
        | v2::Replacement::EntersYouBecomeSelf
        | v2::Replacement::EnchantedGraveyardLeavesInstead { .. }
        | v2::Replacement::EntersChooseWord { .. }
        | v2::Replacement::EntersChooseSentence { .. }
        | v2::Replacement::EntersByPhysicalAction { .. }
        | v2::Replacement::HalveCounters { .. }
        | v2::Replacement::EntersWithAttachedTokenCopy { .. }
        | v2::Replacement::ClassLevelGated { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:temp-replacement-unsupported",
        )),
    }
}

/// Returns true only for cast/entry-history conditions whose truth value is fixed once the
/// permanent enters the battlefield and cannot flip later while it remains on the battlefield.
/// Mutable world conditions (e.g. controlling a Forest or having 40+ life) must NOT be lowered
/// from an entry replacement into a continuously re-evaluated conditional static ability.
fn is_immutable_entry_history_condition(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::Not(inner) => is_immutable_entry_history_condition(inner),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            is_immutable_entry_history_condition(a) && is_immutable_entry_history_condition(b)
        }
        v2::ConditionExpr::CastFromZone { .. } | v2::ConditionExpr::ColoredManaSpent { .. } => true,
        v2::ConditionExpr::Flag(
            v2::ConditionFlag::WasKicked
            | v2::ConditionFlag::WasCastFromHand
            | v2::ConditionFlag::YouCastIt
            | v2::ConditionFlag::CastDuringYourMainPhase
            | v2::ConditionFlag::GiftWasPromised
            | v2::ConditionFlag::WasBargained
            | v2::ConditionFlag::TributeNotPaid
            | v2::ConditionFlag::AdditionalCostPaid
            | v2::ConditionFlag::ManaSpentNoColor
            | v2::ConditionFlag::EvidenceWasCollected,
        ) => true,
        v2::ConditionExpr::SubjectCheck {
            kind: v2::SubjectConditionKind::WasCast | v2::SubjectConditionKind::NotCastOrNoManaSpent,
            ..
        } => true,
        v2::ConditionExpr::EventCheck(
            v2::EventCheckKind::ManaCostSpent(_)
            | v2::EventCheckKind::KickedWith(_)
            | v2::EventCheckKind::KeywordCostPaid(_),
        ) => true,
        v2::ConditionExpr::FilterCheck {
            kind: v2::FilterConditionKind::ManaSpentFrom,
            ..
        } => true,
        _ => false,
    }
}

fn lower_replacement_with_condition(
    rep: &v2::Replacement,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match rep {
        v2::Replacement::ClassLevelGated { level, inner } => {
            let prev_ids: BTreeSet<spellwake_engine::characteristics::StaticAbilityId> = program
                .continuous
                .iter()
                .chain(&program.additional_battlefield_abilities)
                .map(StaticContinuousAbility::id)
                .collect();
            lower_replacement_with_condition(inner, condition, program, ctx)?;
            if *level >= 2 {
                let gate =
                    spellwake_engine::toolbox::ConditionExpr::source_class_level_at_least(*level);
                let added_ids: Vec<spellwake_engine::characteristics::StaticAbilityId> = program
                    .continuous
                    .iter()
                    .chain(&program.additional_battlefield_abilities)
                    .map(StaticContinuousAbility::id)
                    .filter(|id| !prev_ids.contains(id))
                    .collect();
                for id in added_ids {
                    let combined = match program.static_conditions.remove(&id) {
                        Some(prev) => {
                            spellwake_engine::toolbox::ConditionExpr::and(gate.clone(), prev)
                        }
                        None => gate.clone(),
                    };
                    program.static_conditions.insert(id, combined);
                }
            }
            Ok(())
        }
        v2::Replacement::EntersTapped { unless } => {
            lower_enters_tapped(unless.as_ref(), condition, program, ctx)
        }
        v2::Replacement::EntersWithCounters {
            subject,
            kind,
            count,
            additional: _,
        } => lower_enters_with_counters(subject.as_ref(), kind, count, condition, program, ctx),
        v2::Replacement::AsTurnedFaceUp(effects) if condition.is_none() => {
            let mut turn_up_counters = Vec::new();
            let all_fixed_self_counters =
                !effects.is_empty()
                    && effects.iter().all(|eff| {
                        if let v2::Effect::MutateObject {
                            subject:
                                v2::SubjectRef::SelfObject
                                | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                            mutation:
                                v2::ObjectMutation::PutCounters {
                                    kind,
                                    count: v2::ValueExpr::Const(n),
                                },
                            ..
                        } = eff
                            && *n > 0
                            && let Ok(ck) = super::atoms::lower_counter_kind(kind)
                            && ck.is_permanent()
                        {
                            turn_up_counters.push((ck, RulesInteger::from(i64::from(*n))));
                            true
                        } else {
                            false
                        }
                    });
            if all_fixed_self_counters {
                for (kind, amount) in turn_up_counters {
                    program
                        .entry_counter_abilities
                        .push(EntryCounterAbility::TurnFaceUpFixed { kind, amount });
                }
                return Ok(());
            }
            lower_as_enters(effects, program, ctx)
        }
        v2::Replacement::AsTurnedFaceUp(_) => Err(LoweringError::Unsupported(
            "v2:replacement-conditional-as-turned-face-up",
        )),
        v2::Replacement::AsEnters(effects) => {
            if let Some(cond) = condition {
                if is_immutable_entry_history_condition(cond)
                    && !effects.is_empty()
                    && effects.iter().all(|eff| {
                        matches!(
                            eff,
                            v2::Effect::ApplyContinuous {
                                duration: v2::Duration::Permanent,
                                ..
                            }
                        )
                    })
                {
                    for eff in effects {
                        if let v2::Effect::ApplyContinuous { effect, .. } = eff {
                            lower_static_into_program(
                                &v2::StaticAbility::Conditional {
                                    condition: cond.clone(),
                                    inner: effect.clone(),
                                },
                                program,
                                ctx,
                            )?;
                        }
                    }
                    return Ok(());
                }
                // CR 603.4 / CR 702.138a: "When it enters this way, <effects>" emitted as
                // `ConditionalEnters { condition, inner: AsEnters([ReflexiveTrigger(body)]) }`
                // (e.g. Pharika's Spawn escape ETB trigger).
                if let [v2::Effect::ReflexiveTrigger(trigger_body)] = effects.as_slice() {
                    let etb_spec = v2::TriggerSpec {
                        events: vec![v2::TriggerEvent::ZoneChange {
                            from: None,
                            exclude_from: None,
                            to: Some(v2::ZoneKind::Battlefield),
                            subject: v2::SubjectRef::SelfObject,
                            by_controller_spell_or_ability: false,
                            entered_tapped: None,
                        }],
                        intervening_if: Some(cond.clone()),
                        trigger_time_cond: None,
                    };
                    let triggers = crate::v2_lowering::trigger::lower_triggered_ability(
                        &etb_spec,
                        trigger_body,
                        false,
                        ctx,
                    )?;
                    program.triggered.extend(triggers);
                    return Ok(());
                }
                return Err(LoweringError::Unsupported(
                    "v2:replacement-conditional-as-enters",
                ));
            }
            lower_as_enters(effects, program, ctx)
        }
        v2::Replacement::EnterAsCopy {
            optional,
            filter,
            exceptions,
        } => lower_enter_as_copy(*optional, filter, exceptions, &[], condition, program, ctx),
        v2::Replacement::EnterAsCopyWithRider {
            optional,
            filter,
            exceptions,
            rider,
        } => lower_enter_as_copy(
            *optional, filter, exceptions, rider, condition, program, ctx,
        ),
        v2::Replacement::PlayerRule {
            player,
            rule: v2::PlayerReplacementKind::DiscardToLibraryTopOptional,
        } => {
            if condition.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-discard-to-library-top-optional",
                ));
            }
            let rel = lower_replacement_player_relation(*player)?;
            let id = ctx.alloc_replacement_id();
            program.zone_replacements.push(ZoneReplacementAbility {
                id,
                actions: ZoneActionPredicate::OneOf(BTreeSet::from([
                    ZoneActionKind::EffectDiscard,
                ])),
                objects: ZoneObjectKind::Card,
                subject: ZoneReplacementSubject::Matching {
                    filter: Box::new(ObjectFilter::any()),
                    owner_relation: Some(rel),
                },
                destination: PublicZoneDestination::Graveyard,
                replace_with: PublicZoneDestination::Library,
                choice: ZoneReplacementChoice::OptionalAffectedPlayer,
                from_zone: None,
                exclude_from_zone: None,
                cast_from_exile: false,
            });
            program.zone_replacement_extras.insert(
                id,
                spellwake_engine::program::ZoneReplacementExtra {
                    exile_counters: None,
                    library_placement: Some(spellwake_engine::program::LibraryPlacement::Top),
                    followup_body: None,
                },
            );
            Ok(())
        }
        v2::Replacement::LoseLifeInsteadOfGain(_)
        | v2::Replacement::ModifyDamage { .. }
        | v2::Replacement::TokenRule { .. }
        | v2::Replacement::CounterRule { .. }
        | v2::Replacement::PlayerRule { .. }
        | v2::Replacement::TokenControllerOverride { .. }
        | v2::Replacement::RedirectDamageToPlayer { .. }
        | v2::Replacement::PreventDamageThreshold { .. }
        | v2::Replacement::AddCounterPlusOne { .. } => {
            let ability = lower_replacement_to_static_ability(rep, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(program, ability, cond)
        }
        v2::Replacement::DamageRule(damage_rep) => {
            lower_damage_replacement_into_program(damage_rep, condition, program, ctx)
        }
        v2::Replacement::Rule(rule_kind) => {
            lower_replacement_rule_kind(rule_kind, condition, program, ctx)
        }
        v2::Replacement::Compound(items) => {
            if items.is_empty() {
                return Err(LoweringError::Unsupported("v2:replacement-empty-compound"));
            }
            if items.iter().any(|item| {
                matches!(
                    item,
                    v2::Replacement::Rule(v2::ReplacementRuleKind::OpeningHandOnBattlefield)
                )
            }) {
                let require_not_starting_player = match condition {
                    None => false,
                    Some(v2::ConditionExpr::Flag(v2::ConditionFlag::NotStartingPlayer)) => true,
                    Some(_) => {
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-conditional-opening-hand",
                        ));
                    }
                };
                if !matches!(program.kind, ProgramKind::Permanent(_)) {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-opening-hand-nonpermanent",
                    ));
                }
                let mut counters = Vec::new();
                let mut exile_from_hand: u8 = 0;
                for item in items {
                    match item {
                        v2::Replacement::Rule(
                            v2::ReplacementRuleKind::OpeningHandOnBattlefield,
                        ) => {}
                        v2::Replacement::EntersWithCounters {
                            subject: None,
                            kind,
                            count,
                            ..
                        } => {
                            let ek = lower_counter_kind(kind)?;
                            if !ek.is_permanent() {
                                return Err(LoweringError::Unsupported(
                                    "v2:replacement-conditional-opening-hand",
                                ));
                            }
                            let n = lower_value_const(count)
                                .and_then(|v| u8::try_from(v).ok())
                                .filter(|&v| v > 0)
                                .ok_or(LoweringError::Unsupported(
                                    "v2:replacement-conditional-opening-hand",
                                ))?;
                            counters.push((ek, n));
                        }
                        v2::Replacement::AsEnters(effects) => {
                            for eff in effects {
                                if let v2::Effect::ZoneOp {
                                    actor: v2::PlayerRef::You,
                                    op:
                                        v2::ZoneOpKind::Exile {
                                            face_down: false,
                                            counters: None,
                                        },
                                    subject,
                                    from,
                                    to: None,
                                    modifiers,
                                    except: None,
                                    count,
                                } = eff
                                    && *modifiers == v2::EntryModifiers::default()
                                    && let Some((flt, eff_count)) = match subject {
                                        v2::SubjectRef::Group(flt) => Some((flt, count.as_ref())),
                                        v2::SubjectRef::Counted {
                                            filter: flt,
                                            count: subj_count,
                                        } => Some((flt, count.as_ref().or(Some(subj_count)))),
                                        _ => None,
                                    }
                                    && {
                                        let v2::ObjectFilter {
                                            all_types,
                                            any_types,
                                            forbidden_types,
                                            required_supertypes,
                                            forbidden_supertypes,
                                            subtypes,
                                            subtypes_match_any: _,
                                            forbidden_subtypes,
                                            any_colors,
                                            forbidden_colors,
                                            color_arity,
                                            controller,
                                            owner,
                                            zones,
                                            combat,
                                            tapped,
                                            token,
                                            required_keywords,
                                            keywords_match_any: _,
                                            forbidden_keywords,
                                            stat_bounds,
                                            flags,
                                            predicates,
                                            any_permanent,
                                            any_card,
                                            any_card_or_token: _,
                                            any_spell,
                                            is_ability,
                                            is_source,
                                            is_triggered_ability,
                                        } = flt.as_ref();
                                        let hand_zone_ok = |zr: &v2::ZoneRef| {
                                            zr.zone == v2::ZoneKind::Hand
                                                && matches!(
                                                    zr.owner,
                                                    v2::ZoneOwner::You | v2::ZoneOwner::Default
                                                )
                                        };
                                        *any_card
                                            && !*any_permanent
                                            && !*any_spell
                                            && !*is_ability
                                            && !*is_source
                                            && !*is_triggered_ability
                                            && all_types.is_empty()
                                            && any_types.is_empty()
                                            && forbidden_types.is_empty()
                                            && required_supertypes.is_empty()
                                            && forbidden_supertypes.is_empty()
                                            && subtypes.is_empty()
                                            && forbidden_subtypes.is_empty()
                                            && any_colors.is_empty()
                                            && forbidden_colors.is_empty()
                                            && color_arity.is_none()
                                            && controller.is_none()
                                            && owner.is_none()
                                            && combat.is_none()
                                            && tapped.is_none()
                                            && token.is_none()
                                            && required_keywords.is_empty()
                                            && forbidden_keywords.is_empty()
                                            && stat_bounds.is_empty()
                                            && flags.0 == 0
                                            && predicates.is_empty()
                                            && ((zones.len() == 1
                                                && hand_zone_ok(&zones[0])
                                                && from.is_empty())
                                                || (from.len() == 1
                                                    && hand_zone_ok(&from[0])
                                                    && zones.is_empty()))
                                    }
                                {
                                    let n = match eff_count {
                                        None => 1u8,
                                        Some(c) if !c.up_to && !c.any_number => {
                                            lower_value_const(&c.count)
                                                .and_then(|v| u8::try_from(v).ok())
                                                .filter(|&v| v > 0)
                                                .ok_or(LoweringError::Unsupported(
                                                    "v2:replacement-conditional-opening-hand",
                                                ))?
                                        }
                                        Some(_) => {
                                            return Err(LoweringError::Unsupported(
                                                "v2:replacement-conditional-opening-hand",
                                            ));
                                        }
                                    };
                                    exile_from_hand = exile_from_hand.saturating_add(n);
                                } else {
                                    return Err(LoweringError::Unsupported(
                                        "v2:replacement-conditional-opening-hand",
                                    ));
                                }
                            }
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:replacement-conditional-opening-hand",
                            ));
                        }
                    }
                }
                program.opening_hand_action =
                    spellwake_engine::program::OpeningHandAction::PutOntoBattlefieldConditional {
                        require_not_starting_player,
                        counters,
                        exile_from_hand,
                    };
                return Ok(());
            }
            for item in items {
                lower_replacement_with_condition(item, condition, program, ctx)?;
            }
            Ok(())
        }
        v2::Replacement::ConditionalEnters {
            condition: inner_cond,
            inner,
        } => {
            if let Some(outer_cond) = condition {
                let merged = v2::ConditionExpr::And(
                    Box::new(outer_cond.clone()),
                    Box::new(inner_cond.clone()),
                );
                lower_replacement_with_condition(inner, Some(&merged), program, ctx)
            } else {
                lower_replacement_with_condition(inner, Some(inner_cond), program, ctx)
            }
        }
        v2::Replacement::SubjectEntersTappedAndAttacking { filter } => {
            let sel =
                lower_permanent_selector(&v2::SubjectRef::Group(Box::new(filter.clone())), ctx)?;
            let cond = match condition {
                Some(c) => Some(Box::new(
                    crate::v2_lowering::condition::lower_condition_expr(c, ctx)?,
                )),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::OthersEnterTappedAndAttacking {
                        selector: Box::new(sel),
                        condition: cond,
                    },
                },
                None,
            )
        }
        v2::Replacement::EventInstead { event, instead } => {
            lower_event_instead_into_program(event, instead, condition, program, ctx)
        }
        v2::Replacement::ExcessDamageRedirect { .. } => Err(LoweringError::Unsupported(
            "v2:replacement-excess-damage-redirect",
        )),
        v2::Replacement::DyingDealtDamageExile { source } => {
            if condition.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-dying-dealt-damage-exile",
                ));
            }
            let ability = build_damaged_by_matching_dies_exile(source, ctx)?;
            program.zone_replacements.push(ability);
            Ok(())
        }
        v2::Replacement::CommanderTaxLifeInstead { life, optional } => {
            if condition.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-commander-tax-life-instead",
                ));
            }
            let life_u8 = u8::try_from(*life).map_err(|_| {
                LoweringError::Unsupported("v2:replacement-commander-tax-life-instead")
            })?;
            program.extra_cast_costs.push(
                spellwake_engine::activated::ExtraActivationCost::PayLife(
                    spellwake_engine::activated::ExtraLifeCost::CommanderTaxInstead {
                        life: life_u8,
                        optional: *optional,
                    },
                ),
            );
            Ok(())
        }
        v2::Replacement::LandTappedManaOverride { .. }
        | v2::Replacement::PermanentTappedManaMultiply { .. }
        | v2::Replacement::ColoredManaOverride { .. }
        | v2::Replacement::CounterSpellExileInstead { .. } => {
            let ability = lower_replacement_to_static_ability(rep, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(program, ability, cond)
        }
        v2::Replacement::UntapRemoveCountersInstead { counter } => {
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            let engine_counter = lower_counter_kind(counter)?;
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::Untap {
                        filter: ObjectFilter::permanent(),
                        during_controllers_untap_step: true,
                    },
                    condition: None,
                    action: StaticReplacementAction::RemoveAllCountersInstead(engine_counter),
                },
                cond,
            )
        }
        v2::Replacement::TriggerOnPlayerDrawAdditional { filter } => {
            let selector =
                lower_permanent_selector(&v2::SubjectRef::All(Box::new(filter.clone())), ctx)?;
            let ability = StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::AdditionalTrigger(Box::new(
                    spellwake_engine::characteristics::TriggerMultiplierRule {
                        additional: 1,
                        event:
                            spellwake_engine::characteristics::TriggerMultiplierEvent::PlayerDraw,
                        triggering_source: Some(selector),
                        exclude_self: false,
                        exclude_sacrifice_triggers: false,
                        target_owned_emblems: false,
                    },
                )),
            };
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(program, ability, cond)
        }
        v2::Replacement::TriggerOnPlayerGainLifeAdditional { player, filter } => {
            if filter.controller != Some(spellwake_oracle_compiler::ast::ControllerRelation::You) {
                return Err(LoweringError::Unsupported(
                    "v2:rep:trigger-gain-life-perm-controller",
                ));
            }
            let relation = match player {
                v2::PlayerRef::You => spellwake_engine::program::PlayerRelation::Controller,
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    spellwake_engine::program::PlayerRelation::AnyParticipant
                }
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    spellwake_engine::program::PlayerRelation::Opponent
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:rep:trigger-gain-life-player",
                    ));
                }
            };
            let selector =
                lower_permanent_selector(&v2::SubjectRef::All(Box::new(filter.clone())), ctx)?;
            let ability = StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::AdditionalTrigger(Box::new(
                    spellwake_engine::characteristics::TriggerMultiplierRule {
                        additional: 1,
                        event:
                            spellwake_engine::characteristics::TriggerMultiplierEvent::PlayerGainsLife(
                                relation,
                            ),
                        triggering_source: Some(selector),
                        exclude_self: false,
                        exclude_sacrifice_triggers: false,
                        target_owned_emblems: false,
                    },
                )),
            };
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(program, ability, cond)
        }
        v2::Replacement::ConniveInstead { .. } => {
            let ability = lower_replacement_to_static_ability(rep, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(program, ability, cond)
        }
        v2::Replacement::SpellOrAbilityLifeGainBecomesLoss => {
            let ability = lower_replacement_to_static_ability(rep, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(program, ability, cond)
        }
        v2::Replacement::BasicLandManaOverride(mappings) => {
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            for ability in lower_basic_land_mana_overrides(mappings, ctx)? {
                push_static_ability(program, ability, cond.clone())?;
            }
            Ok(())
        }
        v2::Replacement::ModularCounterPlusOne { filter } => {
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            let selector = lower_object_filter(filter, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::PutCounters {
                        selector: Some(selector),
                        players: None,
                        kind: Some(EngineCounterKind::PlusOne),
                        modular_only: true,
                    },
                    condition: None,
                    action: StaticReplacementAction::ModifyAmount {
                        add: Box::new(EngineValueExpr::Literal(RulesInteger::from(1))),
                        multiply: 1,
                    },
                },
                cond,
            )
        }
        v2::Replacement::EntersWithFewerCounters { .. } => Err(LoweringError::Unsupported(
            "v2:replacement-enters-with-fewer-counters",
        )),
        v2::Replacement::NoteStatOnZoneChange { stat, zone, filter } => {
            let dest = match zone {
                v2::ZoneKind::Exile => PublicZoneDestination::Exile,
                v2::ZoneKind::Graveyard => PublicZoneDestination::Graveyard,
                v2::ZoneKind::Battlefield => PublicZoneDestination::Battlefield,
                v2::ZoneKind::Hand => PublicZoneDestination::Hand,
                v2::ZoneKind::Library => PublicZoneDestination::Library,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-note-stat-on-zone-change",
                    ));
                }
            };
            let engine_stat = match stat {
                spellwake_oracle_compiler::ast::StatKind::ManaValue => {
                    spellwake_engine::program::ObjectStatKind::ManaValue
                }
                spellwake_oracle_compiler::ast::StatKind::Power => {
                    spellwake_engine::program::ObjectStatKind::Power
                }
                spellwake_oracle_compiler::ast::StatKind::Toughness => {
                    spellwake_engine::program::ObjectStatKind::Toughness
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-note-stat-on-zone-change",
                    ));
                }
            };
            let mut stripped = filter.clone();
            stripped.any_card = false;
            let ef = if stripped.is_empty() {
                ObjectFilter::any()
            } else {
                lower_object_filter(&stripped, ctx)?
            };
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::ZoneChange {
                        to: dest,
                        filter: ef,
                    },
                    condition: None,
                    action: StaticReplacementAction::NoteStatOnZoneChange { stat: engine_stat },
                },
                None,
            )
        }
        v2::Replacement::PlaneswalkInstead(effs) => {
            if let [
                v2::Effect::ZoneOp {
                    actor: v2::PlayerRef::You,
                    op: v2::ZoneOpKind::LookTop { .. },
                    from,
                    count:
                        Some(v2::CountSpec {
                            count: look_val,
                            up_to: false,
                            any_number: false,
                        }),
                    ..
                },
                v2::Effect::ZoneOp {
                    actor: v2::PlayerRef::You,
                    op: v2::ZoneOpKind::Move,
                    subject: v2::SubjectRef::OneOfThem(bottom_val),
                    to:
                        Some(v2::ZoneDest {
                            zone: v2::ZoneKind::PlanarDeck,
                            library_position: Some(v2::LibraryPosition::Bottom),
                            ..
                        }),
                    ..
                },
                v2::Effect::ZoneOp {
                    actor: v2::PlayerRef::You,
                    op: v2::ZoneOpKind::Move,
                    subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheRest),
                    to:
                        Some(v2::ZoneDest {
                            zone: v2::ZoneKind::PlanarDeck,
                            library_position: Some(v2::LibraryPosition::Top),
                            ..
                        }),
                    ..
                },
                v2::Effect::MutatePlayer {
                    player: v2::PlayerRef::You,
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::Planeswalk),
                    ..
                },
            ] = effs.as_slice()
                && from.len() == 1
                && from[0].zone == v2::ZoneKind::PlanarDeck
                && let Some(look_i) = crate::v2_lowering::value::lower_value_const(look_val)
                && let Some(bottom_i) = crate::v2_lowering::value::lower_value_const(bottom_val)
                && let Ok(look) = u8::try_from(look_i)
                && let Ok(bottom) = u8::try_from(bottom_i)
                && look >= 2
                && bottom == 1
            {
                let cond =
                    super::static_ability::lower_opt_static_cond(condition, ctx)?.map(Box::new);
                push_static_ability(
                    program,
                    StaticContinuousAbility::EventReplacement {
                        id: ctx.alloc_static_id(),
                        event: ReplaceableEvent::Planeswalk {
                            player: AffectedPlayers::One(ResolvingPlayer::Controller),
                        },
                        condition: cond,
                        action: StaticReplacementAction::PlaneswalkLookReorder { look, bottom },
                    },
                    None,
                )
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-planeswalk-instead",
                ))
            }
        }
        v2::Replacement::AssembleContraptionMultiply { filter, count } => {
            if *count == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-assemble-contraption-multiply",
                ));
            }
            let obj_filter = super::filter::lower_object_filter(filter, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::AssembleContraption { filter: obj_filter },
                    condition: None,
                    action: StaticReplacementAction::ModifyAmount {
                        add: Box::new(EngineValueExpr::Literal(RulesInteger::from(0))),
                        multiply: *count,
                    },
                },
                None,
            )
        }
        v2::Replacement::RollDiceWithRider { sides, rider } => {
            let is_base_stat_exchange = matches!(
                rider.as_slice(),
                [v2::Effect::Optional {
                    actor: v2::PlayerRef::You,
                    body,
                }] if matches!(
                    body.as_slice(),
                    [v2::Effect::PromptChoice {
                        chooser: v2::PlayerRef::You,
                        kind: v2::ChoiceKind::ChooseBranch(branches),
                    }] if branches.len() == 2
                        && matches!(
                            branches[0].as_slice(),
                            [v2::Effect::MutatePlayer {
                                player: v2::PlayerRef::You,
                                mutation: v2::PlayerMutation::ExchangeDieResultWithBaseStat {
                                    subject,
                                    stat: spellwake_oracle_compiler::ast::StatKind::Power,
                                },
                                ..
                            }] if matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                        )
                        && matches!(
                            branches[1].as_slice(),
                            [v2::Effect::MutatePlayer {
                                player: v2::PlayerRef::You,
                                mutation: v2::PlayerMutation::ExchangeDieResultWithBaseStat {
                                    subject,
                                    stat: spellwake_oracle_compiler::ast::StatKind::Toughness,
                                },
                                ..
                            }] if matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                        )
                )
            );
            if is_base_stat_exchange && *sides > 0 {
                let cond =
                    super::static_ability::lower_opt_static_cond(condition, ctx)?.map(Box::new);
                push_static_ability(
                    program,
                    StaticContinuousAbility::EventReplacement {
                        id: ctx.alloc_static_id(),
                        event: ReplaceableEvent::RollDice {
                            player: AffectedPlayers::One(ResolvingPlayer::Controller),
                            planar: false,
                            sides: Some(*sides),
                        },
                        condition: cond,
                        action: StaticReplacementAction::ExchangeDieResultWithSourceBaseStat,
                    },
                    None,
                )
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-roll-dice-with-rider",
                ))
            }
        }
        v2::Replacement::RollDicePlusOneOpponentIgnores { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:replacement-roll-dice-plus-one-opponent-ignores",
        )),
        v2::Replacement::GraveyardToLibraryBottomRevealed { player, filter } => {
            if condition.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-graveyard-to-library-bottom-revealed",
                ));
            }
            let ef = crate::v2_lowering::filter::lower_object_filter(filter, ctx)?;
            let subject = match player {
                v2::PlayerRef::EnchantedPlayer => ZoneReplacementSubject::MatchingEnchantedPlayer {
                    filter: Box::new(ef),
                },
                _ => {
                    let owner_relation = match player {
                        v2::PlayerRef::You => Some(PlayerRelation::Controller),
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            Some(PlayerRelation::Opponent)
                        }
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => None,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:stage4c:replacement-graveyard-to-library-bottom-revealed",
                            ));
                        }
                    };
                    ZoneReplacementSubject::Matching {
                        filter: Box::new(ef),
                        owner_relation,
                    }
                }
            };
            let id = ctx.alloc_replacement_id();
            program.zone_replacements.push(ZoneReplacementAbility {
                id,
                actions: ZoneActionPredicate::Any,
                objects: ZoneObjectKind::Card,
                subject,
                destination: PublicZoneDestination::Graveyard,
                replace_with: PublicZoneDestination::Library,
                choice: ZoneReplacementChoice::Mandatory,
                from_zone: None,
                exclude_from_zone: None,
                cast_from_exile: false,
            });
            program.zone_replacement_extras.insert(
                id,
                spellwake_engine::program::ZoneReplacementExtra {
                    exile_counters: None,
                    library_placement: Some(spellwake_engine::program::LibraryPlacement::Bottom),
                    followup_body: None,
                },
            );
            Ok(())
        }
        v2::Replacement::CyclingDrawInstead { filter, instead } => {
            let ef = lower_object_filter(filter, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            let prev_in_trigger = ctx.in_trigger;
            ctx.in_trigger = true;
            let body_res = super::effect::lower_effect_body(instead, ctx);
            ctx.in_trigger = prev_in_trigger;
            let body = body_res?;
            if body.instructions.is_empty() || !matches!(body.target, BodyTarget::None) {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-cycling-draw-instead",
                ));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::CyclingDraw {
                        player: AffectedPlayers::One(ResolvingPlayer::Controller),
                        filter: ef,
                    },
                    action: StaticReplacementAction::ReplaceWithBody {
                        optional: false,
                        body: Box::new(body),
                    },
                    condition: cond.map(Box::new),
                },
                None,
            )
        }
        v2::Replacement::LandEnterWithExcessSacrifice { player } => {
            if !matches!(
                player,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-land-enter-with-excess-sacrifice",
                ));
            }
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::EnterBattlefield {
                        filter: ObjectFilter::land(),
                        opponents_only: true,
                    },
                    action: StaticReplacementAction::EnterThenSacrificeExcess {
                        filter: Box::new(ObjectFilter::land()),
                    },
                    condition: cond.map(Box::new),
                },
                None,
            )
        }
        v2::Replacement::DamageToPlaneswalkerLeavesOneLoyalty { filter } => {
            let ef = crate::v2_lowering::filter::lower_object_filter(filter, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::ModifyDamage {
                        source: None,
                        source_controller: PlayerRelation::AnyParticipant,
                        recipient: StaticDamageRecipient::MatchingPermanent(ef),
                        kind: StaticDamageKind::Any,
                        op: StaticDamageOp::LeaveOneLoyalty,
                    },
                },
                cond,
            )
        }
        v2::Replacement::DamageHealsPreviousDamage { target } => {
            let recipient = lower_damage_recipient(target, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            let ability = build_modify_damage_ability(
                cond,
                None,
                PlayerRelation::AnyParticipant,
                recipient,
                StaticDamageKind::Any,
                StaticDamageOp::HealPreviousDamage,
                ctx,
            );
            push_static_ability(program, ability, None)
        }
        v2::Replacement::DamageCombatMultiplyToOpponent { .. } => {
            let ability = lower_replacement_to_static_ability(rep, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(program, ability, cond)
        }
        v2::Replacement::DamageFromTargetingSpellPrevented { .. } => {
            Err(LoweringError::Unsupported(
                "v2:stage4c:replacement-damage-from-targeting-spell-prevented",
            ))
        }
        v2::Replacement::OneDamageRemoveCounterInstead {
            target,
            counter,
            prevent,
        } => {
            if !*prevent || !matches!(target, v2::SubjectRef::SelfObject) {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-one-damage-remove-counter-instead",
                ));
            }
            let ek = lower_counter_kind(counter)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-nonpermanent-counter",
                ));
            }
            let static_cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            let ability = build_modify_damage_ability(
                static_cond,
                None,
                PlayerRelation::AnyParticipant,
                StaticDamageRecipient::SelfObject,
                StaticDamageKind::Any,
                StaticDamageOp::PreventAndFollowup {
                    mode: DamagePreventMode::UpToSourceCounters(ek),
                    followup: DamagePreventFollowup::RemoveCountersFromSource {
                        kind: ek,
                        per_prevented: true,
                        use_attempted: false,
                    },
                },
                ctx,
            );
            push_static_ability(program, ability, None)
        }
        v2::Replacement::FirstExtraDrawEachTurnInstead { player, count } => {
            if *count == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-first-extra-draw-each-turn-instead",
                ));
            }
            let affected = lower_world_affected_players(*player, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::DrawFiltered {
                        player: affected,
                        except_first_in_draw_step: true,
                        only_first_each_turn: true,
                        only_on_opponent_turn: false,
                    },
                    condition: cond.map(Box::new),
                    action: StaticReplacementAction::ModifyAmount {
                        add: Box::new(spellwake_engine::program::ValueExpr::Literal(
                            RulesInteger::from(i64::from(count.saturating_sub(1))),
                        )),
                        multiply: 1,
                    },
                },
                None,
            )
        }
        v2::Replacement::EntersFromExileShuffleInstead { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:replacement-enters-from-exile-shuffle-instead",
        )),
        v2::Replacement::EntersOrTurnedFaceUpAsCopy {
            optional,
            filter,
            exceptions,
            duration,
        } => {
            let until_turned_face_down = matches!(duration, v2::Duration::UntilTurnedFaceDown(_));
            let until_end_of_turn = matches!(duration, v2::Duration::UntilEndOfTurn);
            if !until_turned_face_down
                && !until_end_of_turn
                && !matches!(duration, v2::Duration::Permanent)
            {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-enters-or-turned-face-up-as-copy",
                ));
            }
            lower_enter_as_copy(*optional, filter, exceptions, &[], condition, program, ctx)?;
            if let Some(EntryCopyRule::MatchingExt(spec)) = &mut program.entry_copy {
                spec.on_turn_face_up = true;
                spec.until_turned_face_down = until_turned_face_down;
                if until_end_of_turn {
                    spec.until_end_of_turn = true;
                }
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-enters-or-turned-face-up-as-copy",
                ))
            }
        }
        v2::Replacement::SpellResolvesToHandInstead { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:replacement-spell-resolves-to-hand-instead",
        )),
        v2::Replacement::NextDrawInstead { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:replacement-next-draw-instead",
        )),
        v2::Replacement::CycledEnoughTimesEnterBattlefield { .. } => {
            Err(LoweringError::Unsupported(
                "v2:stage4c:replacement-cycled-enough-times-enter-battlefield",
            ))
        }
        v2::Replacement::CreatureDealtDamageByDiesExile { source } => {
            if condition.is_none()
                && matches!(program.kind, ProgramKind::Permanent(_))
                && matches!(source, v2::SubjectRef::SelfObject)
            {
                program
                    .zone_replacements
                    .push(build_damaged_by_source_dies_exile(ctx));
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-creature-dealt-damage-by-dies-exile",
                ))
            }
        }
        v2::Replacement::TurnFaceUpBeforeEvents { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:replacement-turn-face-up-before-events",
        )),
        v2::Replacement::TargetedLandManaColorOverride { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:replacement-targeted-land-mana-color-override",
        )),
        v2::Replacement::PlaneswalkFromPlanarDieInstead { .. } => Err(LoweringError::Unsupported(
            "v2:replacement:planeswalk-from-planar-die",
        )),
        v2::Replacement::HalveCounters {
            actor: v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
            include_players: true,
            rounding: spellwake_oracle_compiler::ast::Rounding::Down,
        } => {
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::HalveOpponentCounters,
                },
                cond,
            )
        }
        v2::Replacement::RerollDieResult {
            player,
            reroller,
            result,
            sides,
            optional,
        } => {
            if *result == 0 || *sides <= 1 || *result > *sides {
                return Err(LoweringError::Unsupported(
                    "v2:replacement:reroll-die-result",
                ));
            }
            let affected = lower_world_affected_players(*player, ctx)?;
            let reroller_affected = lower_world_affected_players(*reroller, ctx)?;
            let cond = super::static_ability::lower_opt_static_cond(condition, ctx)?.map(Box::new);
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::RollDice {
                        player: affected,
                        planar: false,
                        sides: Some(*sides),
                    },
                    condition: cond,
                    action: StaticReplacementAction::RerollDieResult {
                        reroller: reroller_affected,
                        result: *result,
                        sides: *sides,
                        optional: *optional,
                    },
                },
                None,
            )
        }
        v2::Replacement::RollMultipleDiceTakeTotal {
            player,
            sides,
            count,
            next_time_only: false,
        } => {
            if *sides == 0 || *count <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement:roll-multiple-dice-take-total",
                ));
            }
            let affected = lower_world_affected_players(*player, ctx)?;
            let cond = super::static_ability::lower_opt_static_cond(condition, ctx)?.map(Box::new);
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::RollDice {
                        player: affected,
                        planar: false,
                        sides: Some(*sides),
                    },
                    condition: cond,
                    action: StaticReplacementAction::RollMultipleDiceTakeTotal { count: *count },
                },
                None,
            )
        }
        v2::Replacement::RollMultipleDiceTakeTotal {
            player,
            sides,
            count,
            next_time_only: true,
        } => {
            if *sides < 2 || *count < 2 {
                return Err(LoweringError::Unsupported("v2:replacement:wave5"));
            }
            let affected = lower_world_affected_players(*player, ctx)?;
            let cond = super::static_ability::lower_opt_static_cond(condition, ctx)?.map(Box::new);
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::RollDice {
                        player: affected,
                        planar: false,
                        sides: Some(*sides),
                    },
                    condition: cond,
                    action: StaticReplacementAction::RollMultipleDiceTakeTotal { count: *count },
                },
                None,
            )
        }
        v2::Replacement::LoseLifePutShieldInHandOr { player, fallback } => {
            let affected = lower_world_affected_players(*player, ctx)?;
            let cond = super::static_ability::lower_opt_static_cond(condition, ctx)?.map(Box::new);
            let fallback_body = lower_effect_body(fallback, ctx)?;
            let mut ins = Vec::new();
            let zop = spellwake_engine::toolbox::ZoneOpSpec::simple(
                spellwake_engine::toolbox::ObjectQuery::LinkedExile { group: None },
                spellwake_engine::toolbox::ZoneSelection::Prompt {
                    chooser: spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                    hidden: true,
                },
                EngineZoneDest::Hand,
            );
            ins.push(Instruction::ZoneOp(Box::new(zop)));
            let skip_dest = ins.len() + 1 + fallback_body.instructions.len();
            ins.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Resolution(Box::new(
                    ResolutionCondition {
                        left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                        comparison: Comparison::Equal,
                        right: EngineValueExpr::literal(0),
                    },
                ))),
                destination: skip_dest,
            });
            ins.extend(fallback_body.instructions);
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::LifeLoss { player: affected },
                    condition: cond,
                    action: StaticReplacementAction::ReplaceWithBody {
                        body: Box::new(ExecutableBody::new(BodyTarget::None, ins)),
                        optional: false,
                    },
                },
                None,
            )
        }
        v2::Replacement::EntersYouBecomeSelf => {
            let ins = vec![
                Instruction::AdjustLife(Box::new(spellwake_engine::toolbox::AdjustLifeSpec::set(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ),
                    EngineValueExpr::CounterCount {
                        subject: spellwake_engine::program::CounterSubjectRef::AbilitySource,
                        kind: Some(EngineCounterKind::Loyalty),
                    },
                ))),
                Instruction::UpdateStateTrack {
                    key: Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                ResolvingPlayer::Controller,
                            ),
                        )),
                        name: "v2:became_planeswalker".to_owned(),
                    }),
                    op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                        EngineValueExpr::literal(1),
                    )),
                },
            ];
            append_as_enters_instructions(program, ins)
        }
        v2::Replacement::EnchantedGraveyardLeavesInstead { instead } => {
            let cond = super::static_ability::lower_opt_static_cond(condition, ctx)?.map(Box::new);
            let body = lower_effect_body(instead, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::LeavesBattlefield {
                        filter: ObjectFilter::any(),
                    },
                    condition: cond,
                    action: StaticReplacementAction::ReplaceWithBody {
                        body: Box::new(body),
                        optional: false,
                    },
                },
                None,
            )
        }
        v2::Replacement::EntersChooseWord { min_letters } => {
            let slot = ctx.alloc_binding()?;
            let ins = vec![Instruction::PromptChoice(Box::new(
                spellwake_engine::toolbox::PromptChoiceSpec {
                    chooser: spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ),
                    domain: spellwake_engine::toolbox::PromptDomain::text(format!(
                        "Choose a word with {min_letters} or more letters"
                    )),
                    category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                    bind_to: slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                },
            ))];
            append_as_enters_instructions(program, ins)
        }
        v2::Replacement::EntersChooseSentence { max_words } => {
            ctx.require_tabletop_honor_system()?;
            let slot = ctx.alloc_binding()?;
            let ins = vec![Instruction::PromptChoice(Box::new(
                spellwake_engine::toolbox::PromptChoiceSpec {
                    chooser: spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ),
                    domain: spellwake_engine::toolbox::PromptDomain::text(format!(
                        "Choose a sentence with {max_words} or fewer words"
                    )),
                    category: spellwake_engine::toolbox::ChoiceCategory::TabletopHonorSystem,
                    bind_to: slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                },
            ))];
            append_as_enters_instructions(program, ins)
        }
        v2::Replacement::EntersByPhysicalAction {
            action, fail_body, ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let ok = ctx.alloc_binding()?;
            let fail_exec = if fail_body.is_empty() {
                None
            } else {
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let res = lower_effect_body(fail_body, ctx);
                ctx.self_antecedent = prev_self;
                Some(res?)
            };
            let mut ins = vec![Instruction::PromptChoice(Box::new(
                spellwake_engine::toolbox::PromptChoiceSpec {
                    chooser: spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ),
                    domain: spellwake_engine::toolbox::PromptDomain::yes_no(format!(
                        "Did physical entry action ({action:?}) succeed?"
                    )),
                    category: spellwake_engine::toolbox::ChoiceCategory::TabletopHonorSystem,
                    bind_to: ok,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                },
            ))];
            if let Some(fail) = fail_exec {
                let end_dest = ins.len() + 1 + fail.instructions.len();
                ins.push(Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::Not(Box::new(
                        EngineConditionExpr::BoundBool(ok),
                    ))),
                    destination: end_dest,
                });
                ins.extend(fail.instructions);
            }
            append_as_enters_instructions(program, ins)
        }
        v2::Replacement::HalveCounters { .. } => {
            Err(LoweringError::Unsupported("v2:replacement:wave5"))
        }
        v2::Replacement::EntersWithAttachedTokenCopy { card_name } => {
            let ins = vec![Instruction::MutatePlayer(Box::new(
                spellwake_engine::toolbox::MutatePlayerSpec::new(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ),
                    spellwake_engine::toolbox::PlayerMutation::ConjureCards(Box::new(
                        spellwake_engine::toolbox::ConjureSpec {
                            count: EngineValueExpr::literal(1),
                            card_names: vec![card_name.clone()],
                            random: false,
                            destination: spellwake_engine::toolbox::ConjureDestination::Battlefield,
                            attached_to: Some(Box::new(
                                spellwake_engine::toolbox::ObjectQuery::Source,
                            )),
                            reveal: false,
                        },
                    )),
                ),
            ))];
            append_as_enters_instructions(program, ins)
        }
    }
}

pub(super) fn lower_enters_tapped(
    unless: Option<&v2::ConditionExpr>,
    outer_cond: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let ProgramKind::Permanent(perm) = &mut program.kind else {
        return Err(LoweringError::Unsupported(
            "v2:replacement-enters-tapped-nonpermanent",
        ));
    };

    match (unless, outer_cond) {
        (None, None) => {
            match perm.entry_tap {
                None => perm.entry_tap = Some(EntryTap::Always),
                Some(EntryTap::Always)
                | Some(EntryTap::AlwaysChooseColor)
                | Some(EntryTap::AlwaysChooseColorExcept(_)) => {}
                Some(EntryTap::ChooseColor) => {
                    perm.entry_tap = Some(EntryTap::AlwaysChooseColor);
                }
                Some(EntryTap::ChooseColorExcept(excluded)) => {
                    perm.entry_tap = Some(EntryTap::AlwaysChooseColorExcept(excluded));
                }
                Some(_) => {
                    program.enters_tapped_independent = true;
                }
            }
            Ok(())
        }
        (Some(cond), None) => {
            if program.entry_tap_unless.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-duplicate-entry-tap-unless",
                ));
            }
            let rc = lower_resolution_condition(cond, ctx)?;
            if !rc.is_entry_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-entry-tap-unless-nonworld",
                ));
            }
            program.entry_tap_unless = Some(Box::new(rc));
            Ok(())
        }
        (None, Some(if_cond)) => {
            // "If <cond>, ~ enters tapped" <=> enters untapped unless <cond> is true <=> enters tapped unless !<cond>.
            if program.entry_tap_unless.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-duplicate-entry-tap-unless",
                ));
            }
            let rc = lower_resolution_condition(if_cond, ctx)?;
            if !rc.is_entry_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-conditional-enters-tapped-nonworld",
                ));
            }
            program.entry_tap_unless = Some(Box::new(invert_resolution_condition(rc)));
            Ok(())
        }
        (Some(_), Some(_)) => Err(LoweringError::Unsupported(
            "v2:replacement-nested-enters-tapped-condition",
        )),
    }
}

fn invert_resolution_condition(mut rc: ResolutionCondition) -> ResolutionCondition {
    if rc.comparison == Comparison::IsPrime {
        rc.right = if rc.right == EngineValueExpr::literal(0) {
            EngineValueExpr::literal(1)
        } else {
            EngineValueExpr::literal(0)
        };
        return rc;
    }
    rc.comparison = match rc.comparison {
        Comparison::Equal => Comparison::NotEqual,
        Comparison::NotEqual => Comparison::Equal,
        Comparison::Less => Comparison::GreaterOrEqual,
        Comparison::LessOrEqual => Comparison::Greater,
        Comparison::Greater => Comparison::LessOrEqual,
        Comparison::GreaterOrEqual => Comparison::Less,
        Comparison::IsPrime => Comparison::IsPrime,
    };
    rc
}

fn lower_enters_with_counters(
    subject: Option<&v2::SubjectRef>,
    kind: &v2::CounterKind,
    count: &v2::ValueExpr,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let ek = lower_counter_kind(kind)?;
    if !ek.is_permanent() {
        return Err(LoweringError::Unsupported(
            "v2:replacement-nonpermanent-counter",
        ));
    }

    let is_self = subject.is_none() || matches!(subject, Some(v2::SubjectRef::SelfObject));
    if is_self {
        if !matches!(program.kind, ProgramKind::Permanent(_)) {
            return Err(LoweringError::Unsupported(
                "v2:replacement-entry-counters-nonpermanent",
            ));
        }
        if let Some(cond) = condition {
            let rc = lower_resolution_condition(cond, ctx)?;
            let amt = lower_value_expr(count, ctx)?;
            program
                .entry_counter_abilities
                .push(EntryCounterAbility::ConditionalCounter {
                    condition: Box::new(rc),
                    kind: ek,
                    amount: amt,
                });
            return Ok(());
        }
        let ability = build_self_entry_counter_ability(ek, count, ctx)?;
        program.entry_counter_abilities.push(ability);
        return Ok(());
    }

    let Some(subj) = subject else {
        return Err(LoweringError::Unsupported(
            "v2:replacement-enters-counters-subject",
        ));
    };
    let selector = lower_subject_to_permanent_selector(subj, ctx)?;
    let rule = build_others_enter_with_counters_rule(selector, ek, count, false, ctx)?;
    let static_cond = match condition {
        Some(c) => Some(lower_static_source_condition(c, ctx)?),
        None => None,
    };
    push_static_ability(
        program,
        StaticContinuousAbility::Modifier {
            id: ctx.alloc_static_id(),
            rule,
        },
        static_cond,
    )
}

pub(super) fn build_self_entry_counter_ability(
    ek: EngineCounterKind,
    count: &v2::ValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EntryCounterAbility> {
    if matches!(count, v2::ValueExpr::Var(v2::VarName::X)) && ek == EngineCounterKind::PlusOne {
        return Ok(EntryCounterAbility::ChosenXPlusOne);
    }
    if let Some(n) = lower_value_const(count) {
        if n <= 0 {
            return Err(LoweringError::Unsupported(
                "v2:replacement-nonpositive-entry-counters",
            ));
        }
        let ri = RulesInteger::from(i64::from(n));
        return Ok(match ek {
            EngineCounterKind::PlusOne => EntryCounterAbility::FixedPlusOne(ri),
            EngineCounterKind::MinusOne => EntryCounterAbility::FixedMinusOne(ri),
            EngineCounterKind::Charge => EntryCounterAbility::FixedCharge(ri),
            EngineCounterKind::Loyalty => EntryCounterAbility::FixedLoyalty(ri),
            other
                if other.is_permanent()
                    && !matches!(
                        other,
                        EngineCounterKind::PlusOne | EngineCounterKind::MinusOne
                    ) =>
            {
                EntryCounterAbility::FixedNamed {
                    kind: other,
                    amount: ri,
                }
            }
            other => EntryCounterAbility::DynamicCounter {
                kind: other,
                amount: EngineValueExpr::Literal(ri),
            },
        });
    }
    let expr = lower_value_expr(count, ctx)?;
    Ok(EntryCounterAbility::DynamicCounter {
        kind: ek,
        amount: expr,
    })
}

pub(super) fn build_others_enter_with_counters_rule(
    selector: spellwake_engine::characteristics::PermanentSelector,
    ek: EngineCounterKind,
    count: &v2::ValueExpr,
    allow_resolution_expr: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticModifierRule> {
    if let Some(n) = lower_value_const(count) {
        if n <= 0 {
            return Err(LoweringError::Unsupported(
                "v2:replacement-others-counters-nonpositive",
            ));
        }
        if let Ok(n_u8) = u8::try_from(n) {
            return Ok(StaticModifierRule::OthersEnterWithCounters {
                selector: Box::new(selector),
                kind: ek,
                count: n_u8,
            });
        }
    }
    let expr = lower_value_expr(count, ctx)?;
    if !allow_resolution_expr && !expr.is_world_evaluable() {
        return Err(LoweringError::Unsupported(
            "v2:replacement-others-counters-nonworld",
        ));
    }
    Ok(StaticModifierRule::OthersEnterWithCountersExpr {
        selector: Box::new(selector),
        kind: ek,
        amount: Box::new(expr),
    })
}

fn lower_as_enters(
    effects: &[v2::Effect],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if effects.is_empty() {
        return Err(LoweringError::Unsupported("v2:replacement-as-enters-empty"));
    }
    let mut i = 0usize;
    while i < effects.len() {
        // Two-effect shockland / MDFC bolt-land / reveal-land entry replacement pairs:
        // `[Optional { actor: You, body: [pay_life | reveal_hand] }, IfPrevious { succeeded: false, body: [enters_tapped] }]`
        if let (
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body: opt_body,
            },
            Some(v2::Effect::IfPrevious {
                succeeded: false,
                body: else_body,
            }),
        ) = (&effects[i], effects.get(i + 1))
            && is_self_enters_tapped_body(else_body)
        {
            if let Some(life) = extract_optional_pay_life_u8(opt_body) {
                if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                    set_entry_tap(program, EntryTap::UnlessPayLife(life))
                {
                    if let ProgramKind::Permanent(perm) = &mut program.kind
                        && perm.entry_tap_unless_pay_life.is_none()
                    {
                        perm.entry_tap_unless_pay_life = Some(life);
                    } else {
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-entry-tap-conflict",
                        ));
                    }
                }
                i += 2;
                continue;
            }
            if let Some(tap) = extract_optional_hand_reveal_entry_tap(opt_body, ctx) {
                if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                    set_entry_tap(program, tap)
                {
                    if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                        i += 1;
                        continue;
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-entry-tap-conflict",
                    ));
                }
                i += 2;
                continue;
            }
            if let Some(tap) = extract_optional_behold_entry_tap(opt_body, ctx) {
                if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                    set_entry_tap(program, tap)
                {
                    if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                        i += 1;
                        continue;
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-entry-tap-conflict",
                    ));
                }
                i += 2;
                continue;
            }
        }

        // Reveal-or-control land entry replacement pairs (`Temple of the Dragon Queen`):
        // `[Optional { actor: You, body: [reveal_hand] }, ApplyReplacement { EntersTapped { unless: Some(cond) } }]`
        // or `[Optional { actor: You, body: [reveal_hand] }, Unless { body: [enters_tapped], condition: Some(cond) }]`
        if let (
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body: opt_body,
            },
            Some(next_eff),
        ) = (&effects[i], effects.get(i + 1))
        {
            let unless_cond_opt = match next_eff {
                v2::Effect::ApplyReplacement {
                    replacement,
                    duration:
                        v2::Duration::Permanent | v2::Duration::Instant | v2::Duration::UntilEndOfTurn,
                } => match replacement.as_ref() {
                    v2::Replacement::EntersTapped {
                        unless: Some(unless_cond),
                    } => Some(unless_cond),
                    _ => None,
                },
                v2::Effect::Unless {
                    body,
                    payer: Some(v2::PlayerRef::You) | None,
                    cost: None,
                    condition: Some(unless_cond),
                } if is_self_enters_tapped_body(body) => Some(unless_cond),
                _ => None,
            };
            if let Some(unless_cond) = unless_cond_opt
                && let Some(tap) =
                    try_lower_as_enters_reveal_unless_pair(opt_body, unless_cond, ctx)
            {
                if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                    set_entry_tap(program, tap)
                {
                    if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                        i += 1;
                        continue;
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-entry-tap-conflict",
                    ));
                }
                i += 2;
                continue;
            }
            // Reveal-or-control entry counter pairs (`Dragon's Disciple`, etc.):
            // `[Optional { actor: You, body: [reveal_hand_subtype] }, BranchCondition { condition: Controls(subtype), then_body: [counters], else_body: [IfPrevious { succeeded: true, body: [counters] }] }]`
            // or `[Optional { actor: You, body: [reveal_hand_subtype] }, IfPrevious { succeeded: true, body: [counters] }]`
            if let Some((tap, kind, amount)) =
                try_lower_as_enters_reveal_counter_pair(opt_body, next_eff, ctx)
            {
                if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                    set_entry_tap(program, tap)
                {
                    if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                        i += 1;
                        continue;
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-entry-tap-conflict",
                    ));
                }
                program
                    .entry_counter_abilities
                    .push(EntryCounterAbility::RevealOrControlCounter { kind, amount });
                i += 2;
                continue;
            }
        }

        // Two-player entry choice pair (`As ~ enters, choose two players.`):
        if let (
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseCharacteristic(v2::CharacteristicKind::Color),
            },
            Some(v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseCharacteristic(v2::CharacteristicKind::Color),
            }),
        ) = (&effects[i], effects.get(i + 1))
        {
            const TWO_COLOR_LABELS: &[&str] = &[
                "White and Blue",
                "White and Black",
                "White and Red",
                "White and Green",
                "Blue and Black",
                "Blue and Red",
                "Blue and Green",
                "Black and Red",
                "Black and Green",
                "Red and Green",
            ];
            let masks = vec![
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::WHITE
                        .union(spellwake_engine::program::ColorMask::BLUE),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::WHITE
                        .union(spellwake_engine::program::ColorMask::BLACK),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::WHITE
                        .union(spellwake_engine::program::ColorMask::RED),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::WHITE
                        .union(spellwake_engine::program::ColorMask::GREEN),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::BLUE
                        .union(spellwake_engine::program::ColorMask::BLACK),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::BLUE
                        .union(spellwake_engine::program::ColorMask::RED),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::BLUE
                        .union(spellwake_engine::program::ColorMask::GREEN),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::BLACK
                        .union(spellwake_engine::program::ColorMask::RED),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::BLACK
                        .union(spellwake_engine::program::ColorMask::GREEN),
                ),
                EntryOptionEffect::ChooseColorMask(
                    spellwake_engine::program::ColorMask::RED
                        .union(spellwake_engine::program::ColorMask::GREEN),
                ),
            ];
            set_entry_tap(program, EntryTap::ChooseOptions(TWO_COLOR_LABELS))?;
            program
                .entry_counter_abilities
                .push(EntryCounterAbility::OptionChoiceEffect(masks));
            i += 2;
            continue;
        }

        if let (
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind:
                    v2::ChoiceKind::ChooseObject(v2::SubjectRef::Player(
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
                    )),
            },
            Some(v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind:
                    v2::ChoiceKind::ChooseObject(v2::SubjectRef::Player(
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
                    )),
            }),
        ) = (&effects[i], effects.get(i + 1))
        {
            set_entry_tap(program, EntryTap::ChooseTwoPlayers)?;
            i += 2;
            continue;
        }

        match &effects[i] {
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::EachPlayer,
                kind: v2::ChoiceKind::ChooseNamedOptions(labels),
            } if labels.len() >= 2
                && labels.len() <= usize::from(u8::MAX)
                && program.entry_choice_labels.is_empty() =>
            {
                program.entry_choice_labels = labels.clone();
                ctx.entry_choice_labels = labels.clone();
                if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                    i += 1;
                    continue;
                }
                return Err(LoweringError::Unsupported(
                    "v2:replacement-as-enters-choice",
                ));
            }
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseSharedCardTypeAmongCraftCards { .. },
            } => {
                if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                    i += 1;
                    continue;
                }
                return Err(LoweringError::Unsupported(
                    "v2:replacement-as-enters-choice",
                ));
            }
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind,
            } => {
                let tap = match kind {
                    v2::ChoiceKind::ChooseCharacteristic(ch) => match ch {
                        v2::CharacteristicKind::Color => EntryTap::ChooseColor,
                        v2::CharacteristicKind::CreatureType => EntryTap::ChooseCreatureType,
                        v2::CharacteristicKind::CardType
                        | v2::CharacteristicKind::CardTypeFrom(_) => EntryTap::ChooseCardType,
                        v2::CharacteristicKind::CardName => EntryTap::ChooseCardName,
                        v2::CharacteristicKind::NonlandCardName => EntryTap::ChooseNonlandCardName,
                        v2::CharacteristicKind::BasicLandType => EntryTap::ChooseBasicLandType,
                        v2::CharacteristicKind::OddOrEven => EntryTap::ChooseOddOrEven,
                        v2::CharacteristicKind::ColorWord => EntryTap::ChooseColor,
                        v2::CharacteristicKind::Direction => {
                            EntryTap::ChooseOptions(&["left", "right"])
                        }
                        v2::CharacteristicKind::BinaryMode => {
                            EntryTap::ChooseOptions(&["first", "second"])
                        }
                        v2::CharacteristicKind::PermanentType => EntryTap::ChooseOptions(&[
                            "artifact",
                            "battle",
                            "creature",
                            "enchantment",
                            "land",
                            "planeswalker",
                        ]),
                        v2::CharacteristicKind::NonbasicLandType => EntryTap::ChooseOptions(&[
                            "Cave",
                            "Desert",
                            "Gate",
                            "Lair",
                            "Locus",
                            "Mine",
                            "Power-Plant",
                            "Sphere",
                            "Tower",
                            "Urza's",
                        ]),
                        v2::CharacteristicKind::LandType => EntryTap::ChooseOptions(&[
                            "Plains",
                            "Island",
                            "Swamp",
                            "Mountain",
                            "Forest",
                            "Cave",
                            "Desert",
                            "Gate",
                            "Lair",
                            "Locus",
                            "Mine",
                            "Power-Plant",
                            "Sphere",
                            "Tower",
                            "Urza's",
                        ]),
                        v2::CharacteristicKind::Word => {
                            EntryTap::ChooseText(spellwake_engine::land::EntryTextChoiceKind::Word)
                        }
                        v2::CharacteristicKind::Artist => EntryTap::ChooseText(
                            spellwake_engine::land::EntryTextChoiceKind::Artist,
                        ),
                        v2::CharacteristicKind::Watermark => EntryTap::ChooseText(
                            spellwake_engine::land::EntryTextChoiceKind::Watermark,
                        ),
                        v2::CharacteristicKind::KeywordOrAbilityWord => EntryTap::ChooseText(
                            spellwake_engine::land::EntryTextChoiceKind::KeywordOrAbilityWord,
                        ),
                        v2::CharacteristicKind::PrintedCounterKind => EntryTap::ChooseText(
                            spellwake_engine::land::EntryTextChoiceKind::PrintedCounterKind,
                        ),
                        v2::CharacteristicKind::Rarity => {
                            EntryTap::ChooseOptions(&["Common", "Uncommon", "Rare", "Mythic"])
                        }
                        v2::CharacteristicKind::Border => EntryTap::ChooseOptions(&[
                            "Black",
                            "White",
                            "Silver",
                            "Gold",
                            "Borderless",
                        ]),
                        v2::CharacteristicKind::Consonant => EntryTap::ChooseOptions(&[
                            "B", "C", "D", "F", "G", "H", "J", "K", "L", "M", "N", "P", "Q", "R",
                            "S", "T", "V", "W", "X", "Y", "Z",
                        ]),
                        v2::CharacteristicKind::TurnPhase => EntryTap::ChooseOptions(&[
                            "Beginning",
                            "Precombat Main",
                            "Combat",
                            "Postcombat Main",
                            "Ending",
                        ]),
                        v2::CharacteristicKind::Letter => EntryTap::ChooseOptions(&[
                            "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N",
                            "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
                        ]),
                        v2::CharacteristicKind::NumberInRange { min: 0, max: 7, .. } => {
                            ctx.has_entry_chosen_number = true;
                            EntryTap::ChooseOptions(&["0", "1", "2", "3", "4", "5", "6", "7"])
                        }
                        v2::CharacteristicKind::NumberInRange {
                            min: 1, max: 10, ..
                        } => {
                            ctx.has_entry_chosen_number = true;
                            EntryTap::ChooseOptions(&[
                                "1", "2", "3", "4", "5", "6", "7", "8", "9", "10",
                            ])
                        }
                        v2::CharacteristicKind::NumberInRange { min: 1, max: 6, .. } => {
                            ctx.has_entry_chosen_number = true;
                            EntryTap::ChooseOptions(&["1", "2", "3", "4", "5", "6"])
                        }
                        v2::CharacteristicKind::NumberInRange { min: 1, max: 5, .. } => {
                            ctx.has_entry_chosen_number = true;
                            EntryTap::ChooseOptions(&["1", "2", "3", "4", "5"])
                        }
                        v2::CharacteristicKind::NumberInRange { min: 1, max: 4, .. } => {
                            ctx.has_entry_chosen_number = true;
                            EntryTap::ChooseOptions(&["1", "2", "3", "4"])
                        }
                        v2::CharacteristicKind::NumberInRange { min: 1, max: 3, .. } => {
                            ctx.has_entry_chosen_number = true;
                            EntryTap::ChooseOptions(&["1", "2", "3"])
                        }
                        v2::CharacteristicKind::NumberRange { min: 2, max: 4, .. } => {
                            ctx.has_entry_chosen_number = true;
                            EntryTap::ChooseOptions(&["2", "3", "4"])
                        }
                        v2::CharacteristicKind::BasicLandTypes(2) => EntryTap::ChooseOptions(
                            &spellwake_engine::land::BASIC_LAND_TYPE_PAIR_LABELS,
                        ),
                        v2::CharacteristicKind::BasicLandTypes(_)
                        | v2::CharacteristicKind::Number
                        | v2::CharacteristicKind::NonbasicLandCardName
                        | v2::CharacteristicKind::CreatureCardName
                        | v2::CharacteristicKind::PlaneswalkerType
                        | v2::CharacteristicKind::ArtifactCardName
                        | v2::CharacteristicKind::EnchantmentCardName
                        | v2::CharacteristicKind::InstantOrSorceryCardName
                        | v2::CharacteristicKind::LandCardName
                        | v2::CharacteristicKind::NonartifactNonlandCardName
                        | v2::CharacteristicKind::NumberInRange { .. }
                        | v2::CharacteristicKind::NumberRange { .. }
                        | v2::CharacteristicKind::NumberAtLeast(_)
                        | v2::CharacteristicKind::NumberAtMost(_) => {
                            if try_lower_as_enters_body(&effects[i..], program, ctx)? {
                                return Ok(());
                            }
                            return Err(LoweringError::Unsupported(
                                "v2:replacement-as-enters-choose-characteristic",
                            ));
                        }
                    },
                    v2::ChoiceKind::ChooseObject(v2::SubjectRef::Player(p)) => match p {
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            EntryTap::ChooseOpponent
                        }
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                            EntryTap::ChoosePlayer
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:replacement-as-enters-choose-player",
                            ));
                        }
                    },
                    v2::ChoiceKind::ChooseObject(subj) => {
                        if try_lower_restricted_entry_choice(subj, program, ctx)? {
                            i += 1;
                            continue;
                        }
                        let is_self_attach = |eff: &v2::Effect| {
                            matches!(
                                eff,
                                v2::Effect::MutateObject {
                                    subject,
                                    mutation: v2::ObjectMutation::AttachTo(target),
                                    duration: v2::Duration::Permanent | v2::Duration::Instant,
                                } if is_self_or_entry_anaphora(subject)
                                    && matches!(target.as_ref(), v2::SubjectRef::Anaphora(_))
                            )
                        };
                        let attach_next = match effects.get(i + 1) {
                            Some(eff) if is_self_attach(eff) => true,
                            Some(v2::Effect::IfPrevious {
                                succeeded: true,
                                body,
                            }) if body.len() == 1 && is_self_attach(&body[0]) => true,
                            _ => false,
                        };
                        if (attach_next || i + 1 == effects.len())
                            && try_lower_as_enters_choose_permanent(
                                subj,
                                false,
                                attach_next,
                                program,
                                ctx,
                            )?
                        {
                            i += if attach_next { 2 } else { 1 };
                            continue;
                        }
                        if try_lower_as_enters_body(&effects[i..], program, ctx)? {
                            return Ok(());
                        }
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-as-enters-choice",
                        ));
                    }
                    v2::ChoiceKind::ChooseBranch(branches) => {
                        if try_lower_as_enters_choose_branch(branches, program, ctx)? {
                            i += 1;
                            continue;
                        }
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-as-enters-choice",
                        ));
                    }
                    v2::ChoiceKind::Modal { count, modes } => {
                        if try_lower_as_enters_modal_counters(*count, modes, program)? {
                            i += 1;
                            continue;
                        }
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-as-enters-choice",
                        ));
                    }
                    v2::ChoiceKind::ChooseNamedOptions(labels) => {
                        if labels.len() == 2
                            && labels[0].eq_ignore_ascii_case("Khans")
                            && labels[1].eq_ignore_ascii_case("Dragons")
                        {
                            ctx.entry_choice_labels = labels.clone();
                            EntryTap::ChooseKhansOrDragons
                        } else if labels.len() >= 2
                            && labels.len() <= usize::from(u8::MAX)
                            && program.entry_choice_labels.is_empty()
                        {
                            program.entry_choice_labels = labels.clone();
                            ctx.entry_choice_labels = labels.clone();
                            EntryTap::ChooseProgramOptions { count: 1 }
                        } else {
                            return Err(LoweringError::Unsupported(
                                "v2:replacement-as-enters-choose-named-options",
                            ));
                        }
                    }
                    v2::ChoiceKind::ChooseAbilitiesFromList { count, keywords } => {
                        if let Some((labels, combos)) =
                            build_ability_choice_combos(*count, keywords, ctx)
                            && program.entry_choice_labels.is_empty()
                        {
                            program.entry_choice_labels = labels.clone();
                            ctx.entry_choice_labels = labels;
                            ctx.entry_chosen_ability_combos = combos;
                            EntryTap::ChooseProgramOptions { count: 1 }
                        } else {
                            return Err(LoweringError::Unsupported(
                                "v2:replacement-as-enters-choice",
                            ));
                        }
                    }
                    v2::ChoiceKind::ChooseBorderFrom(borders)
                        if borders.len() >= 2
                            && borders.len() <= usize::from(u8::MAX)
                            && program.entry_choice_labels.is_empty() =>
                    {
                        let mut labels = Vec::with_capacity(borders.len());
                        let mut opt_effects = Vec::with_capacity(borders.len());
                        for b in borders {
                            let (label, bf) = match b {
                                v2::CardBorder::Black => (
                                    "Black-bordered".to_owned(),
                                    spellwake_engine::program::CardBorderFilter::Black,
                                ),
                                v2::CardBorder::White => (
                                    "White-bordered".to_owned(),
                                    spellwake_engine::program::CardBorderFilter::White,
                                ),
                                v2::CardBorder::Silver => (
                                    "Silver-bordered".to_owned(),
                                    spellwake_engine::program::CardBorderFilter::Silver,
                                ),
                                v2::CardBorder::SilverOrAcorn => (
                                    "Silver-bordered or acorn".to_owned(),
                                    spellwake_engine::program::CardBorderFilter::SilverOrAcorn,
                                ),
                            };
                            labels.push(label);
                            opt_effects.push(EntryOptionEffect::ChooseBorder(bf));
                        }
                        program.entry_choice_labels = labels.clone();
                        ctx.entry_choice_labels = labels;
                        program
                            .entry_counter_abilities
                            .push(EntryCounterAbility::OptionChoiceEffect(opt_effects));
                        EntryTap::ChooseProgramOptions { count: 1 }
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-as-enters-choice",
                        ));
                    }
                };
                if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                    set_entry_tap(program, tap)
                {
                    if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                        i += 1;
                        continue;
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-entry-tap-conflict",
                    ));
                }
            }
            v2::Effect::BindVariable { var, expr, body } if !body.is_empty() => {
                let substituted: Vec<v2::Effect> = body
                    .iter()
                    .map(|e| substitute_var_in_as_enters_effect(e, *var, expr))
                    .collect();
                lower_as_enters(&substituted, program, ctx)?;
            }
            v2::Effect::ApplyReplacement {
                replacement,
                duration: v2::Duration::Permanent | v2::Duration::Instant,
            } => {
                lower_replacement_into_program(replacement, program, ctx)?;
            }
            v2::Effect::ApplyReplacement {
                replacement,
                duration: v2::Duration::UntilEndOfTurn,
            } if matches!(
                replacement.as_ref(),
                v2::Replacement::EntersTapped { .. }
                    | v2::Replacement::EntersWithCounters { .. }
                    | v2::Replacement::ConditionalEnters { .. }
            ) =>
            {
                lower_replacement_into_program(replacement, program, ctx)?;
            }
            v2::Effect::ApplyContinuous {
                effect,
                duration: v2::Duration::Permanent,
            } => {
                lower_static_into_program(effect, program, ctx)?;
            }
            v2::Effect::MutateObject {
                subject,
                mutation: v2::ObjectMutation::PutCounters { kind, count },
                duration: v2::Duration::Instant | v2::Duration::Permanent,
            } if is_self_or_entry_anaphora(subject) => {
                lower_enters_with_counters(None, kind, count, None, program, ctx)?;
            }
            v2::Effect::MutateObject {
                subject,
                mutation: v2::ObjectMutation::Tap,
                duration: v2::Duration::Instant | v2::Duration::Permanent,
            } if is_self_or_entry_anaphora(subject) => {
                set_entry_tap(program, EntryTap::Always)?;
            }
            v2::Effect::Unless {
                body,
                payer: Some(v2::PlayerRef::You) | None,
                cost: Some(v2::Cost::PayLife(v2::ValueExpr::Const(n))),
                condition: None,
            } if *n > 0 && *n <= i32::from(u8::MAX) && is_self_enters_tapped_body(body) => {
                set_entry_tap(program, EntryTap::UnlessPayLife(*n as u8))?;
            }
            v2::Effect::Unless {
                body,
                payer: Some(v2::PlayerRef::You) | None,
                cost:
                    Some(v2::Cost::RevealFromHand {
                        count: v2::ValueExpr::Const(1),
                        filter,
                    }),
                condition: None,
            } if is_self_enters_tapped_body(body) => {
                let tap = extract_reveal_filter_entry_tap(filter, true, ctx).ok_or(
                    LoweringError::Unsupported("v2:replacement-as-enters-effect"),
                )?;
                if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                    set_entry_tap(program, tap)
                {
                    if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                        i += 1;
                        continue;
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-entry-tap-conflict",
                    ));
                }
            }
            v2::Effect::Unless {
                body,
                payer: Some(v2::PlayerRef::You) | None,
                cost: None,
                condition: Some(cond),
            } if is_self_enters_tapped_body(body) => {
                lower_enters_tapped(Some(cond), None, program, ctx)?;
            }
            v2::Effect::UnlessEffect { body, unless } if is_self_enters_tapped_body(body) => {
                if let Some(life) = extract_optional_pay_life_u8(unless) {
                    set_entry_tap(program, EntryTap::UnlessPayLife(life))?;
                } else if let Some(tap) = extract_optional_hand_reveal_entry_tap(unless, ctx) {
                    if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                        set_entry_tap(program, tap)
                    {
                        if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                            i += 1;
                            continue;
                        }
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-entry-tap-conflict",
                        ));
                    }
                } else if let Some(tap) = extract_optional_behold_entry_tap(unless, ctx) {
                    if let Err(LoweringError::Unsupported("v2:replacement-entry-tap-conflict")) =
                        set_entry_tap(program, tap)
                    {
                        if try_lower_as_enters_body(&effects[i..=i], program, ctx)? {
                            i += 1;
                            continue;
                        }
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-entry-tap-conflict",
                        ));
                    }
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-as-enters-effect",
                    ));
                }
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } if is_self_enters_tapped_body(then_body) && else_body.is_empty() => {
                lower_enters_tapped(None, Some(condition), program, ctx)?;
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } if then_body.is_empty() && is_self_enters_tapped_body(else_body) => {
                lower_enters_tapped(Some(condition), None, program, ctx)?;
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } if else_body.is_empty() && extract_self_entry_counter_body(then_body).is_some() => {
                if let Some((kind, count)) = extract_self_entry_counter_body(then_body) {
                    lower_enters_with_counters(None, kind, count, Some(condition), program, ctx)?;
                }
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } if then_body.is_empty() && extract_self_entry_counter_body(else_body).is_some() => {
                if let Some((kind, count)) = extract_self_entry_counter_body(else_body) {
                    let negated = v2::ConditionExpr::Not(Box::new(condition.clone()));
                    lower_enters_with_counters(None, kind, count, Some(&negated), program, ctx)?;
                }
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } if else_body.is_empty()
                && is_immutable_entry_history_condition(condition)
                && !then_body.is_empty()
                && then_body.iter().all(|eff| {
                    matches!(
                        eff,
                        v2::Effect::ApplyContinuous {
                            duration: v2::Duration::Permanent,
                            ..
                        }
                    )
                }) =>
            {
                for eff in then_body {
                    if let v2::Effect::ApplyContinuous { effect, .. } = eff {
                        lower_static_into_program(
                            &v2::StaticAbility::Conditional {
                                condition: condition.clone(),
                                inner: effect.clone(),
                            },
                            program,
                            ctx,
                        )?;
                    }
                }
            }
            v2::Effect::MutateObject {
                subject,
                mutation: v2::ObjectMutation::GrantKeywords(kws),
                duration: v2::Duration::Permanent,
            } if is_self_or_entry_anaphora(subject) && !kws.is_empty() => {
                lower_static_into_program(
                    &v2::StaticAbility::GrantKeywords {
                        subject: v2::SubjectRef::SelfObject,
                        keywords: kws.clone(),
                        condition: None,
                    },
                    program,
                    ctx,
                )?;
            }
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body: opt_body,
            } if matches!(
                opt_body.as_slice(),
                [v2::Effect::MutateObject {
                    subject: v2::SubjectRef::SelfObject,
                    mutation: v2::ObjectMutation::BecomeCopy { .. },
                    duration: v2::Duration::Permanent | v2::Duration::UntilEndOfTurn,
                }]
            ) =>
            {
                if let [
                    v2::Effect::MutateObject {
                        subject: v2::SubjectRef::SelfObject,
                        mutation: v2::ObjectMutation::BecomeCopy { source, exceptions },
                        duration,
                    },
                ] = opt_body.as_slice()
                    && let v2::SubjectRef::Group(f)
                    | v2::SubjectRef::Each(f)
                    | v2::SubjectRef::All(f) = source.as_ref()
                {
                    lower_enter_as_copy(true, f, exceptions, &[], None, program, ctx)?;
                    if *duration == v2::Duration::UntilEndOfTurn
                        && let Some(EntryCopyRule::MatchingExt(spec)) = &mut program.entry_copy
                    {
                        spec.until_end_of_turn = true;
                    }
                    i += 1;
                    continue;
                }
                return Err(LoweringError::Unsupported(
                    "v2:replacement-as-enters-effect",
                ));
            }
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body: opt_body,
            } if matches!(
                opt_body.as_slice(),
                [v2::Effect::PromptChoice {
                    chooser: v2::PlayerRef::You,
                    kind: v2::ChoiceKind::ChooseObject(_),
                }]
            ) =>
            {
                if let [
                    v2::Effect::PromptChoice {
                        kind: v2::ChoiceKind::ChooseObject(subj),
                        ..
                    },
                ] = opt_body.as_slice()
                {
                    let attach_next = matches!(
                        effects.get(i + 1),
                        Some(v2::Effect::IfPrevious {
                            succeeded: true,
                            body: follow,
                        }) if matches!(
                            follow.as_slice(),
                            [v2::Effect::MutateObject {
                                subject,
                                mutation: v2::ObjectMutation::AttachTo(target),
                                duration: v2::Duration::Permanent | v2::Duration::Instant,
                            }] if is_self_or_entry_anaphora(subject)
                                && matches!(target.as_ref(), v2::SubjectRef::Anaphora(_))
                        )
                    );
                    if try_lower_as_enters_choose_permanent(subj, true, attach_next, program, ctx)?
                    {
                        i += if attach_next { 2 } else { 1 };
                        continue;
                    }
                }
                if try_lower_as_enters_body(&effects[i..], program, ctx)? {
                    return Ok(());
                }
                return Err(LoweringError::Unsupported(
                    "v2:replacement-as-enters-effect",
                ));
            }
            _ => {
                if try_lower_as_enters_mimeoplasm(effects, i, program, ctx)? {
                    i += 2;
                    continue;
                }
                if try_lower_as_enters_body(&effects[i..], program, ctx)? {
                    return Ok(());
                }
                return Err(LoweringError::Unsupported(
                    "v2:replacement-as-enters-effect",
                ));
            }
        }
        i += 1;
    }
    Ok(())
}

fn try_lower_as_enters_mimeoplasm(
    effects: &[v2::Effect],
    i: usize,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let Some(v2::Effect::Optional {
        actor: v2::PlayerRef::You,
        body: opt_body,
    }) = effects.get(i)
    else {
        return Ok(false);
    };
    let [
        v2::Effect::ZoneOp {
            actor: v2::PlayerRef::You,
            op:
                v2::ZoneOpKind::Exile {
                    face_down: false,
                    counters: None,
                },
            subject:
                v2::SubjectRef::Counted {
                    filter: exile_flt,
                    count:
                        v2::CountSpec {
                            count: v2::ValueExpr::Const(2),
                            up_to: false,
                            any_number: false,
                        },
                },
            ..
        },
    ] = opt_body.as_slice()
    else {
        return Ok(false);
    };
    let Some(v2::Effect::IfPrevious {
        succeeded: true,
        body: follow_body,
    }) = effects.get(i + 1)
    else {
        return Ok(false);
    };
    let [
        v2::Effect::MutateObject {
            subject: v2::SubjectRef::SelfObject,
            mutation: v2::ObjectMutation::BecomeCopy { source, exceptions },
            duration: v2::Duration::Permanent,
        },
    ] = follow_body.as_slice()
    else {
        return Ok(false);
    };
    if !matches!(
        source.as_ref(),
        v2::SubjectRef::OneOfThem(one_expr) if matches!(one_expr, v2::ValueExpr::Const(1))
    ) || exceptions.as_slice() != [v2::CopyException::EntersWithAdditionalCountersOfOtherPower]
    {
        return Ok(false);
    }
    let ProgramKind::Permanent(perm) = &mut program.kind else {
        return Ok(false);
    };
    if perm.as_enters_body.is_some() {
        return Ok(false);
    }
    let mut cleaned = (**exile_flt).clone();
    cleaned.zones.clear();
    cleaned.any_card = false;
    let ef = super::filter::lower_object_filter(&cleaned, ctx)?;
    let gy_query = spellwake_engine::toolbox::ObjectQuery::zone(
        spellwake_engine::toolbox::QueryZone::Graveyard(Box::new(
            spellwake_engine::toolbox::PlayerSelector::Group(
                spellwake_engine::program::AffectedPlayers::EachPlayer,
            ),
        )),
        ef,
    );
    let exiled_slot = ctx.alloc_binding()?;
    let copy_slot = ctx.alloc_binding()?;
    let other_slot = ctx.alloc_binding()?;
    let yes_opt_slot = ctx.alloc_binding()?;
    let you = spellwake_engine::toolbox::PlayerSelector::Resolving(
        spellwake_engine::program::ResolvingPlayer::Controller,
    );
    let mut exile_spec = spellwake_engine::toolbox::ZoneOpSpec::simple(
        gy_query.clone(),
        spellwake_engine::toolbox::ZoneSelection::Prompt {
            chooser: you.clone(),
            min: Box::new(EngineValueExpr::literal(2)),
            max: Box::new(EngineValueExpr::literal(2)),
            constraint: None,
            category: spellwake_engine::toolbox::ChoiceCategory::Generic,
            hidden: false,
        },
        spellwake_engine::toolbox::ZoneDest::Exile {
            face_down: false,
            viewer: None,
            link_to_source: true,
            delayed_return: None,
            link_group: None,
        },
    );
    exile_spec.bind_moved = Some(exiled_slot);
    let yes_branch = spellwake_engine::program::ExecutableBody::new(
        spellwake_engine::program::BodyTarget::None,
        vec![
            spellwake_engine::program::Instruction::ZoneOp(Box::new(exile_spec)),
            spellwake_engine::program::Instruction::PromptChoice(Box::new(
                spellwake_engine::toolbox::PromptChoiceSpec {
                    chooser: you.clone(),
                    domain: spellwake_engine::toolbox::PromptDomain::Objects {
                        query: spellwake_engine::toolbox::ObjectQuery::Bound(exiled_slot),
                        min: Box::new(EngineValueExpr::literal(1)),
                        max: Box::new(EngineValueExpr::literal(1)),
                        constraint: None,
                        max_total_power: None,
                        min_total_power: None,
                        hidden: false,
                        append_bindings: false,
                    },
                    category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                    bind_to: copy_slot,
                    bind_unchosen: Some(other_slot),
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                },
            )),
            spellwake_engine::program::Instruction::ApplyContinuous(Box::new(
                spellwake_engine::toolbox::ApplyContinuousSpec::become_copy(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                    spellwake_engine::toolbox::ObjectQuery::Bound(copy_slot),
                    spellwake_engine::characteristics::ResolvedDuration::NoStatedDuration,
                    spellwake_engine::program::CopyExceptions::default(),
                ),
            )),
            spellwake_engine::program::Instruction::MutateObject(Box::new(
                spellwake_engine::toolbox::MutateObjectSpec::all(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                    spellwake_engine::toolbox::ObjectMutation::Counters(
                        spellwake_engine::toolbox::CounterOp::Add {
                            kind: EngineCounterKind::PlusOne,
                            amount: EngineValueExpr::BoundStat {
                                binding: other_slot,
                                stat: spellwake_engine::program::ObjectStatKind::Power,
                                op: spellwake_engine::program::StatAggregate::Sum,
                            },
                        },
                    ),
                ),
            )),
        ],
    );
    let no_branch = spellwake_engine::program::ExecutableBody::new(
        spellwake_engine::program::BodyTarget::None,
        Vec::new(),
    );
    let prompt = spellwake_engine::program::Instruction::PromptChoice(Box::new(
        spellwake_engine::toolbox::PromptChoiceSpec {
            chooser: you,
            domain: spellwake_engine::toolbox::PromptDomain::Options {
                labels: vec!["Exile two creature cards".to_owned(), "Decline".to_owned()],
                min: 1,
                max: 1,
                allow_repeat: false,
                secret: false,
                exclude_used_on_source: false,
                dynamic_count: None,
            },
            category: spellwake_engine::toolbox::ChoiceCategory::Generic,
            bind_to: yes_opt_slot,
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: false,
            option_branches: vec![yes_branch, no_branch],
        },
    ));
    let skip_if_lt_two = spellwake_engine::program::Instruction::BranchCondition {
        condition: Box::new(spellwake_engine::toolbox::ConditionExpr::Compare {
            left: Box::new(EngineValueExpr::QueryCount(Box::new(gy_query))),
            op: spellwake_engine::program::Comparison::GreaterOrEqual,
            right: Box::new(EngineValueExpr::literal(2)),
        }),
        destination: 2,
    };
    perm.as_enters_body = Some(Box::new(AsEntersSpec {
        body: Box::new(spellwake_engine::program::ExecutableBody::new(
            spellwake_engine::program::BodyTarget::None,
            vec![skip_if_lt_two, prompt],
        )),
        require_condition: None,
        fallback_dest: None,
    }));
    Ok(true)
}

fn try_lower_as_enters_choose_permanent(
    subj: &v2::SubjectRef,
    optional: bool,
    attach_to_chosen: bool,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !matches!(program.kind, ProgramKind::Permanent(_))
        || program.entry_choice_filter.is_some()
        || program.permanent().is_some_and(|p| p.entry_tap.is_some())
    {
        return Ok(false);
    }
    let v2::SubjectRef::Group(flt) = subj else {
        return Ok(false);
    };
    if !flt.zones.is_empty() || flt.any_card || flt.any_spell || flt.is_ability {
        return Ok(false);
    }
    let Ok(ef) = lower_object_filter(flt, ctx) else {
        return Ok(false);
    };
    set_entry_tap(
        program,
        EntryTap::ChoosePermanent {
            optional,
            attach_to_chosen,
        },
    )?;
    program.entry_choice_filter = Some(Box::new(ef));
    Ok(true)
}

fn is_self_put_onto_battlefield_body(body: &[v2::Effect]) -> bool {
    let [
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject,
            to: Some(dest),
            modifiers,
            except: None,
            count: None,
            ..
        },
    ] = body
    else {
        return false;
    };
    is_self_or_entry_anaphora(subject)
        && dest.zone == v2::ZoneKind::Battlefield
        && !modifiers.tapped
        && !modifiers.attacking
        && !modifiers.face_down
        && !modifiers.transformed
        && modifiers.with_counter.is_none()
        && modifiers.attached_to.is_none()
}

fn extract_self_fallback_dest_body(body: &[v2::Effect]) -> Option<EngineZoneDest> {
    let [
        v2::Effect::ZoneOp {
            op,
            subject,
            to,
            modifiers,
            except: None,
            count: None,
            ..
        },
    ] = body
    else {
        return None;
    };
    if !is_self_or_entry_anaphora(subject)
        || modifiers.tapped
        || modifiers.attacking
        || modifiers.face_down
        || modifiers.transformed
        || modifiers.with_counter.is_some()
        || modifiers.attached_to.is_some()
    {
        return None;
    }
    match (op, to.as_ref()) {
        (
            v2::ZoneOpKind::Exile {
                face_down: false,
                counters: None,
            },
            _,
        ) => Some(EngineZoneDest::exile()),
        (v2::ZoneOpKind::Move, Some(dest)) => match dest.zone {
            v2::ZoneKind::Graveyard => Some(EngineZoneDest::Graveyard {
                semantics: GraveyardSemantics::Move,
            }),
            v2::ZoneKind::Exile => Some(EngineZoneDest::exile()),
            v2::ZoneKind::Hand => Some(EngineZoneDest::Hand),
            v2::ZoneKind::Library => {
                let position = match dest.library_position {
                    Some(v2::LibraryPosition::Top) | None => LibraryOrderPos::Top,
                    Some(v2::LibraryPosition::Bottom) => LibraryOrderPos::Bottom,
                    _ => return None,
                };
                Some(EngineZoneDest::Library { position })
            }
            _ => None,
        },
        (v2::ZoneOpKind::Sacrifice, _) => Some(EngineZoneDest::Graveyard {
            semantics: GraveyardSemantics::Sacrifice,
        }),
        _ => None,
    }
}

fn try_lower_as_enters_body(
    effects: &[v2::Effect],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if effects.is_empty() {
        return Ok(false);
    }
    let ProgramKind::Permanent(perm) = &program.kind else {
        return Ok(false);
    };
    let can_append = perm.as_enters_body.as_ref().is_some_and(|existing| {
        existing.require_condition.is_none() && existing.fallback_dest.is_none()
    });
    if perm.as_enters_body.is_some() && !can_append {
        return Ok(false);
    }

    let mut fallback_dest: Option<EngineZoneDest> = None;
    let mut require_succeeded = false;
    let mut owned_core: Option<Vec<v2::Effect>> = None;

    let borrowed_core: &[v2::Effect] = if let [
        v2::Effect::UnlessEffect {
            body: fail_body,
            unless: cost_body,
        },
    ] = effects
        && !cost_body.is_empty()
        && let Some(dest) = extract_self_fallback_dest_body(fail_body)
    {
        fallback_dest = Some(dest);
        require_succeeded = true;
        cost_body.as_slice()
    } else if let [
        v2::Effect::Unless {
            body: fail_body,
            payer,
            cost: Some(cost),
            condition: None,
        },
    ] = effects
        && let Some(dest) = extract_self_fallback_dest_body(fail_body)
    {
        owned_core = Some(vec![v2::Effect::Optional {
            actor: payer.unwrap_or(v2::PlayerRef::You),
            body: vec![v2::Effect::MutatePlayer {
                player: payer.unwrap_or(v2::PlayerRef::You),
                mutation: v2::PlayerMutation::PayCost(cost.clone()),
                duration: v2::Duration::Instant,
            }],
        }]);
        fallback_dest = Some(dest);
        require_succeeded = true;
        &[]
    } else {
        // Peel trailing `If you don't / can't, put ~ into its owner's graveyard/exile`
        // and optional preceding `If you do, put ~ onto the battlefield`.
        let mut end = effects.len();
        if end >= 2
            && let v2::Effect::IfPrevious {
                succeeded: false,
                body: fail_body,
            } = &effects[end - 1]
            && let Some(dest) = extract_self_fallback_dest_body(fail_body)
        {
            fallback_dest = Some(dest);
            require_succeeded = true;
            end -= 1;
            if end >= 2
                && let v2::Effect::IfPrevious {
                    succeeded: true,
                    body: ok_body,
                } = &effects[end - 1]
                && is_self_put_onto_battlefield_body(ok_body)
            {
                end -= 1;
            }
        }
        while end >= 2 && is_self_put_onto_battlefield_body(&effects[end - 1..end]) {
            end -= 1;
        }
        &effects[..end]
    };

    let core_slice: &[v2::Effect] = owned_core.as_deref().unwrap_or(borrowed_core);
    if core_slice.is_empty() {
        return Ok(false);
    }

    let rewritten_core: Vec<v2::Effect> = core_slice
        .iter()
        .map(rewrite_as_enters_self_counters_effect)
        .collect();
    let prev_self = ctx.self_antecedent;
    ctx.self_antecedent = true;
    let body_res = lower_effect_body(&rewritten_core, ctx);
    ctx.self_antecedent = prev_self;
    if ctx.has_chosen_number {
        ctx.has_entry_chosen_number = true;
    }
    ctx.has_chosen_number = false;
    ctx.bindings.last_chosen_number = None;

    let mut exec_body = match body_res {
        Ok(b) => b,
        Err(
            e @ LoweringError::Unsupported(
                "v2:effect:wave5-unsupported" | "v2:honor-system:black-border-forbidden",
            ),
        ) => return Err(e),
        Err(_) => return Ok(false),
    };
    normalize_inline_replacement_body(&mut exec_body);
    let has_sacrifice = exec_body.instructions.iter().any(|ins| {
        matches!(
            ins,
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    EngineZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Sacrifice,
                    }
                )
        )
    });
    if has_sacrifice {
        exec_body.instructions.push(Instruction::UpdateStateTrack {
            key: Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                )),
                name: "v2:as_enters_sacrificed".to_owned(),
            }),
            op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                EngineValueExpr::EventValue(EventValueKind::LastActionCount),
            )),
        });
    }
    if exec_body.target != BodyTarget::None || !is_supported_inline_replacement_body(&exec_body) {
        return Ok(false);
    }
    if has_sacrifice {
        ctx.has_as_enters_sacrifice = true;
    }

    let require_condition = require_succeeded.then(|| {
        Box::new(EngineConditionExpr::Resolution(Box::new(
            ResolutionCondition {
                left: EngineValueExpr::EventValue(EventValueKind::LastActionSucceeded),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::Literal(RulesInteger::from(1)),
            },
        )))
    });

    if let ProgramKind::Permanent(perm) = &mut program.kind {
        if let Some(existing) = perm.as_enters_body.as_mut()
            && require_condition.is_none()
            && fallback_dest.is_none()
        {
            existing.body.instructions.extend(exec_body.instructions);
            return Ok(true);
        }
        perm.as_enters_body = Some(Box::new(AsEntersSpec {
            body: Box::new(exec_body),
            require_condition,
            fallback_dest,
        }));
        return Ok(true);
    }
    Ok(false)
}

pub(super) fn append_as_enters_instructions(
    program: &mut Program,
    instructions: Vec<Instruction>,
) -> LowerResult<()> {
    let ProgramKind::Permanent(perm) = &mut program.kind else {
        return Err(LoweringError::Unsupported(
            "v2:replacement-as-enters-effect",
        ));
    };
    if let Some(existing) = perm.as_enters_body.as_mut() {
        existing.body.instructions.extend(instructions);
        return Ok(());
    }
    perm.as_enters_body = Some(Box::new(AsEntersSpec {
        body: Box::new(ExecutableBody::new(BodyTarget::None, instructions)),
        require_condition: None,
        fallback_dest: None,
    }));
    Ok(())
}

fn is_self_or_entry_anaphora(subject: &v2::SubjectRef) -> bool {
    matches!(
        subject,
        v2::SubjectRef::SelfObject
            | v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatObject
            )
    )
}

fn is_self_enters_tapped_body(body: &[v2::Effect]) -> bool {
    let [eff] = body else {
        return false;
    };
    match eff {
        v2::Effect::ApplyReplacement {
            replacement,
            duration: v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::UntilEndOfTurn,
        } => matches!(
            replacement.as_ref(),
            v2::Replacement::EntersTapped { unless: None }
        ),
        v2::Effect::ApplyContinuous {
            effect,
            duration: v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::UntilEndOfTurn,
        } => matches!(
            effect.as_ref(),
            v2::StaticAbility::SubjectRule {
                subject,
                rule: v2::SubjectStaticRule::EntersTapped,
                condition: None,
            } if is_self_or_entry_anaphora(subject)
        ),
        v2::Effect::MutateObject {
            subject,
            mutation: v2::ObjectMutation::Tap,
            duration: v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::UntilEndOfTurn,
        } if is_self_or_entry_anaphora(subject) => true,
        _ => false,
    }
}

fn extract_self_entry_counter_body(
    body: &[v2::Effect],
) -> Option<(&v2::CounterKind, &v2::ValueExpr)> {
    let [eff] = body else {
        return None;
    };
    match eff {
        v2::Effect::MutateObject {
            subject,
            mutation: v2::ObjectMutation::PutCounters { kind, count },
            duration: v2::Duration::Instant | v2::Duration::Permanent,
        } if is_self_or_entry_anaphora(subject) => Some((kind, count)),
        v2::Effect::ApplyReplacement {
            replacement,
            duration: v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::UntilEndOfTurn,
        } => match replacement.as_ref() {
            v2::Replacement::EntersWithCounters {
                subject: None,
                kind,
                count,
                ..
            } => Some((kind, count)),
            _ => None,
        },
        _ => None,
    }
}

fn build_damaged_by_source_dies_exile(ctx: &mut LowerCtx<'_>) -> ZoneReplacementAbility {
    ZoneReplacementAbility {
        id: ctx.alloc_replacement_id(),
        actions: ZoneActionPredicate::OneOf(BTreeSet::from([
            ZoneActionKind::EffectDestroy,
            ZoneActionKind::EffectSacrifice,
            ZoneActionKind::SacrificeCost,
            ZoneActionKind::StateBased,
        ])),
        objects: ZoneObjectKind::Either,
        subject: ZoneReplacementSubject::DamagedBySourceThisTurn,
        destination: PublicZoneDestination::Graveyard,
        replace_with: PublicZoneDestination::Exile,
        choice: ZoneReplacementChoice::Mandatory,
        from_zone: None,
        exclude_from_zone: None,
        cast_from_exile: false,
    }
}

fn extract_optional_pay_life_u8(body: &[v2::Effect]) -> Option<u8> {
    let [eff] = body else {
        return None;
    };
    match eff {
        v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::PayCost(v2::Cost::PayLife(v2::ValueExpr::Const(n))),
            duration: v2::Duration::Instant | v2::Duration::Permanent,
        } if *n > 0 => u8::try_from(*n).ok(),
        _ => None,
    }
}

fn extract_optional_behold_entry_tap(body: &[v2::Effect], ctx: &LowerCtx<'_>) -> Option<EntryTap> {
    let [eff] = body else {
        return None;
    };
    let v2::Effect::MutatePlayer {
        player: v2::PlayerRef::You,
        mutation: v2::PlayerMutation::Behold(filter),
        duration: v2::Duration::Instant | v2::Duration::Permanent,
    } = eff
    else {
        return None;
    };
    if !filter.zones.is_empty()
        || !filter.forbidden_types.is_empty()
        || !filter.required_supertypes.is_empty()
        || !filter.forbidden_supertypes.is_empty()
        || !filter.forbidden_subtypes.is_empty()
        || !filter.any_colors.is_empty()
        || !filter.forbidden_colors.is_empty()
        || filter.color_arity.is_some()
        || filter.controller.is_some()
        || filter.owner.is_some()
        || filter.combat.is_some()
        || filter.tapped.is_some()
        || filter.token.is_some()
        || !filter.required_keywords.is_empty()
        || !filter.forbidden_keywords.is_empty()
        || !filter.stat_bounds.is_empty()
        || !filter.flags.is_empty()
        || !filter.predicates.is_empty()
    {
        return None;
    }
    let types = filter.all_types.union(filter.any_types);
    if (types.is_empty() || types == AstCardTypeMask::CREATURE)
        && filter.subtypes.len() == 1
        && !filter.subtypes_match_any
        && let Some(ct) = ctx.lookup_creature_type(&filter.subtypes[0])
    {
        return Some(EntryTap::UnlessRevealHandSubtype {
            subtype: ct,
            or_control: true,
        });
    }
    None
}

fn is_unconstrained_revealed_filter(filter: &v2::ObjectFilter) -> bool {
    filter.is_empty()
        || *filter
            == v2::ObjectFilter {
                any_card: true,
                ..Default::default()
            }
}

fn is_revealed_this_way_cond_for_tap(
    cond: &v2::ConditionExpr,
    tap: EntryTap,
    ctx: &LowerCtx<'_>,
) -> bool {
    let filter_matches_tap = |filter: &v2::ObjectFilter| {
        if is_unconstrained_revealed_filter(filter) {
            return true;
        }
        match tap {
            EntryTap::UnlessRevealHandSubtype { subtype, .. } => {
                filter_matches_controller_creature_subtype(filter, subtype, ctx)
            }
            EntryTap::UnlessRevealHandLandType(a, b) => {
                extract_reveal_filter_entry_tap(filter, false, ctx)
                    == Some(EntryTap::UnlessRevealHandLandType(a, b))
            }
            _ => false,
        }
    };
    match cond {
        v2::ConditionExpr::PriorActionMatched {
            action: v2::PriorActionKind::RevealedThisWay,
            filter,
        } => filter_matches_tap(filter),
        v2::ConditionExpr::FilterCheck {
            filter,
            kind: v2::FilterConditionKind::RevealedThisWay,
            value,
        } => *value == 1 && filter_matches_tap(filter),
        _ => false,
    }
}

fn filter_matches_controller_creature_subtype(
    filter: &v2::ObjectFilter,
    expected: spellwake_contracts::creature_types::CreatureTypeId,
    ctx: &LowerCtx<'_>,
) -> bool {
    if !filter.zones.is_empty()
        || !filter.forbidden_types.is_empty()
        || !filter.required_supertypes.is_empty()
        || !filter.forbidden_supertypes.is_empty()
        || !filter.forbidden_subtypes.is_empty()
        || !filter.any_colors.is_empty()
        || !filter.forbidden_colors.is_empty()
        || filter.color_arity.is_some()
        || !matches!(filter.controller, None | Some(ControllerRelation::You))
        || filter.owner.is_some()
        || filter.combat.is_some()
        || filter.tapped.is_some()
        || filter.token.is_some()
        || !filter.required_keywords.is_empty()
        || !filter.forbidden_keywords.is_empty()
        || !filter.stat_bounds.is_empty()
        || !filter.flags.is_empty()
        || !filter.predicates.is_empty()
    {
        return false;
    }
    let types = filter.all_types.union(filter.any_types);
    (types.is_empty() || types == AstCardTypeMask::CREATURE)
        && filter.subtypes.len() == 1
        && !filter.subtypes_match_any
        && ctx.lookup_creature_type(&filter.subtypes[0]) == Some(expected)
}

fn try_lower_as_enters_reveal_unless_pair(
    opt_body: &[v2::Effect],
    unless_cond: &v2::ConditionExpr,
    ctx: &LowerCtx<'_>,
) -> Option<EntryTap> {
    let tap = extract_optional_hand_reveal_entry_tap(opt_body, ctx)?;
    if is_revealed_this_way_cond_for_tap(unless_cond, tap, ctx) {
        return Some(tap);
    }
    if let v2::ConditionExpr::Or(lhs, rhs) = unless_cond {
        let ctrl_side = if is_revealed_this_way_cond_for_tap(lhs, tap, ctx) {
            Some(rhs.as_ref())
        } else if is_revealed_this_way_cond_for_tap(rhs, tap, ctx) {
            Some(lhs.as_ref())
        } else {
            None
        };
        if let Some(v2::ConditionExpr::Controls {
            player: v2::PlayerRef::You,
            filter: ctrl_flt,
            min_count: 1,
        }) = ctrl_side
            && let EntryTap::UnlessRevealHandSubtype { subtype, .. } = tap
            && filter_matches_controller_creature_subtype(ctrl_flt, subtype, ctx)
        {
            return Some(EntryTap::UnlessRevealHandSubtype {
                subtype,
                or_control: true,
            });
        }
    }
    None
}

fn extract_fixed_self_entry_counter(
    body: &[v2::Effect],
) -> Option<(EngineCounterKind, RulesInteger)> {
    let [eff] = body else {
        return None;
    };
    let (kind, count) = match eff {
        v2::Effect::MutateObject {
            subject,
            mutation: v2::ObjectMutation::PutCounters { kind, count },
            duration: v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::UntilEndOfTurn,
        } if is_self_or_entry_anaphora(subject) => (kind, count),
        v2::Effect::ApplyReplacement {
            replacement,
            duration: v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::UntilEndOfTurn,
        } => match replacement.as_ref() {
            v2::Replacement::EntersWithCounters {
                subject: None,
                kind,
                count,
                additional: _,
            } => (kind, count),
            _ => return None,
        },
        _ => return None,
    };
    let n = lower_value_const(count)?;
    if n <= 0 {
        return None;
    }
    let ek = lower_counter_kind(kind).ok()?;
    if !ek.is_permanent() {
        return None;
    }
    Some((ek, RulesInteger::from(i64::from(n))))
}

fn try_lower_as_enters_reveal_counter_pair(
    opt_body: &[v2::Effect],
    next_eff: &v2::Effect,
    ctx: &LowerCtx<'_>,
) -> Option<(EntryTap, EngineCounterKind, RulesInteger)> {
    let EntryTap::UnlessRevealHandSubtype { subtype, .. } =
        extract_optional_hand_reveal_entry_tap(opt_body, ctx)?
    else {
        return None;
    };
    match next_eff {
        v2::Effect::BranchCondition {
            condition:
                v2::ConditionExpr::Controls {
                    player: v2::PlayerRef::You,
                    filter: ctrl_flt,
                    min_count: 1,
                },
            then_body,
            else_body,
        } => {
            let [
                v2::Effect::IfPrevious {
                    succeeded: true,
                    body: else_inner,
                },
            ] = else_body.as_slice()
            else {
                return None;
            };
            if then_body != else_inner
                || !filter_matches_controller_creature_subtype(ctrl_flt, subtype, ctx)
            {
                return None;
            }
            let (kind, amount) = extract_fixed_self_entry_counter(then_body)?;
            Some((
                EntryTap::UnlessRevealHandSubtype {
                    subtype,
                    or_control: true,
                },
                kind,
                amount,
            ))
        }
        v2::Effect::IfPrevious {
            succeeded: true,
            body,
        } => {
            let (kind, amount) = extract_fixed_self_entry_counter(body)?;
            Some((
                EntryTap::UnlessRevealHandSubtype {
                    subtype,
                    or_control: false,
                },
                kind,
                amount,
            ))
        }
        _ => None,
    }
}

const GENERIC_ENTRY_OPTION_LABELS: [&str; 16] = [
    "Option 1",
    "Option 2",
    "Option 3",
    "Option 4",
    "Option 5",
    "Option 6",
    "Option 7",
    "Option 8",
    "Option 9",
    "Option 10",
    "Option 11",
    "Option 12",
    "Option 13",
    "Option 14",
    "Option 15",
    "Option 16",
];

const LORWYN_EIGHT_CREATURE_TYPE_LABELS: [&str; 8] = [
    "Elemental",
    "Elf",
    "Faerie",
    "Giant",
    "Goblin",
    "Kithkin",
    "Merfolk",
    "Treefolk",
];

fn generic_entry_option_labels(len: usize) -> Option<&'static [&'static str]> {
    if (2..=GENERIC_ENTRY_OPTION_LABELS.len()).contains(&len) {
        Some(&GENERIC_ENTRY_OPTION_LABELS[..len])
    } else {
        None
    }
}

fn color_pair_option_labels(a: ManaType, b: ManaType) -> Option<&'static [&'static str]> {
    match (a, b) {
        (ManaType::White, ManaType::Blue) => Some(&["White", "Blue"]),
        (ManaType::White, ManaType::Black) => Some(&["White", "Black"]),
        (ManaType::White, ManaType::Red) => Some(&["White", "Red"]),
        (ManaType::White, ManaType::Green) => Some(&["White", "Green"]),
        (ManaType::Blue, ManaType::Black) => Some(&["Blue", "Black"]),
        (ManaType::Blue, ManaType::Red) => Some(&["Blue", "Red"]),
        (ManaType::Blue, ManaType::Green) => Some(&["Blue", "Green"]),
        (ManaType::Black, ManaType::Red) => Some(&["Black", "Red"]),
        (ManaType::Black, ManaType::Green) => Some(&["Black", "Green"]),
        (ManaType::Red, ManaType::Green) => Some(&["Red", "Green"]),
        (ManaType::Blue, ManaType::White) => Some(&["Blue", "White"]),
        (ManaType::Black, ManaType::White) => Some(&["Black", "White"]),
        (ManaType::Red, ManaType::White) => Some(&["Red", "White"]),
        (ManaType::Green, ManaType::White) => Some(&["Green", "White"]),
        (ManaType::Black, ManaType::Blue) => Some(&["Black", "Blue"]),
        (ManaType::Red, ManaType::Blue) => Some(&["Red", "Blue"]),
        (ManaType::Green, ManaType::Blue) => Some(&["Green", "Blue"]),
        (ManaType::Red, ManaType::Black) => Some(&["Red", "Black"]),
        (ManaType::Green, ManaType::Black) => Some(&["Green", "Black"]),
        (ManaType::Green, ManaType::Red) => Some(&["Green", "Red"]),
        _ => None,
    }
}

fn color_to_mana_type(c: Color) -> ManaType {
    match c {
        Color::White => ManaType::White,
        Color::Blue => ManaType::Blue,
        Color::Black => ManaType::Black,
        Color::Red => ManaType::Red,
        Color::Green => ManaType::Green,
    }
}

fn is_plain_characteristic_choice_filter(f: &v2::ObjectFilter) -> bool {
    f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
        && !f.any_permanent
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
}

pub(crate) fn build_ability_choice_combos(
    count: u8,
    keywords: &[v2::KeywordSpec],
    ctx: &LowerCtx<'_>,
) -> Option<(
    Vec<String>,
    Vec<Vec<spellwake_engine::characteristics::KeywordAbility>>,
)> {
    let k = usize::from(count);
    if k == 0 || k > keywords.len() || keywords.len() > 8 {
        return None;
    }
    let lowered: Vec<spellwake_engine::characteristics::KeywordAbility> = keywords
        .iter()
        .map(|spec| crate::v2_lowering::atoms::lower_keyword_ability(spec, ctx))
        .collect::<LowerResult<Vec<_>>>()
        .ok()?;
    let mut combos = Vec::new();
    let mut cur = Vec::with_capacity(k);
    fn rec(
        start: usize,
        k: usize,
        items: &[spellwake_engine::characteristics::KeywordAbility],
        cur: &mut Vec<spellwake_engine::characteristics::KeywordAbility>,
        out: &mut Vec<Vec<spellwake_engine::characteristics::KeywordAbility>>,
    ) {
        if out.len() > 24 {
            return;
        }
        if cur.len() == k {
            out.push(cur.clone());
            return;
        }
        for i in start..items.len() {
            cur.push(items[i]);
            rec(i + 1, k, items, cur, out);
            cur.pop();
        }
    }
    rec(0, k, &lowered, &mut cur, &mut combos);
    if combos.is_empty() || combos.len() > 24 {
        return None;
    }
    let labels = combos
        .iter()
        .map(|combo| {
            combo
                .iter()
                .map(|kw| format!("{kw:?}"))
                .collect::<Vec<_>>()
                .join(" and ")
        })
        .collect();
    Some((labels, combos))
}

fn try_lower_restricted_entry_choice(
    subj: &v2::SubjectRef,
    program: &mut Program,
    ctx: &LowerCtx<'_>,
) -> LowerResult<bool> {
    if !matches!(program.kind, ProgramKind::Permanent(_)) {
        return Ok(false);
    }
    let mut colors: Vec<ManaType> = Vec::new();
    let mut creature_types: Vec<(String, CreatureTypeId)> = Vec::new();
    let mut color_type_pairs: Vec<(String, ManaType, CreatureTypeId)> = Vec::new();

    let branch_filters: Option<Vec<&v2::ObjectFilter>> = match subj {
        v2::SubjectRef::Compound(parts) if parts.len() >= 2 => {
            let mut out = Vec::with_capacity(parts.len());
            for part in parts {
                let v2::SubjectRef::Group(f) = part else {
                    return Ok(false);
                };
                out.push(f.as_ref());
            }
            Some(out)
        }
        v2::SubjectRef::Group(outer)
            if outer.predicates.len() == 1
                && outer.all_types.is_empty()
                && outer.any_types.is_empty()
                && outer.forbidden_types.is_empty()
                && outer.subtypes.is_empty()
                && outer.any_colors.is_empty()
                && outer.zones.is_empty()
                && outer.controller.is_none() =>
        {
            if let v2::FilterPredicate::AnyOf(branches) = &outer.predicates[0]
                && branches.len() >= 2
            {
                Some(branches.iter().collect())
            } else {
                None
            }
        }
        _ => None,
    };

    if let Some(branches) = branch_filters {
        for f in branches {
            if !is_plain_characteristic_choice_filter(f) {
                return Ok(false);
            }
            if !f.any_colors.is_empty()
                && f.subtypes.is_empty()
                && creature_types.is_empty()
                && color_type_pairs.is_empty()
            {
                for c in lower_color_set(f.any_colors) {
                    let m = color_to_mana_type(c);
                    if !colors.contains(&m) {
                        colors.push(m);
                    }
                }
            } else if f.any_colors.is_empty()
                && !f.subtypes.is_empty()
                && colors.is_empty()
                && color_type_pairs.is_empty()
            {
                for raw in &f.subtypes {
                    let Some(ct) = ctx.lookup_creature_type(raw) else {
                        return Ok(false);
                    };
                    if !creature_types.iter().any(|(_, existing)| *existing == ct) {
                        creature_types.push((raw.clone(), ct));
                    }
                }
            } else if lower_color_set(f.any_colors).len() == 1
                && f.subtypes.len() == 1
                && colors.is_empty()
                && creature_types.is_empty()
            {
                let Some(c) = lower_color_set(f.any_colors).into_iter().next() else {
                    return Ok(false);
                };
                let raw = &f.subtypes[0];
                let Some(ct) = ctx.lookup_creature_type(raw) else {
                    return Ok(false);
                };
                let m = color_to_mana_type(c);
                let label = format!("{c:?} {raw}");
                color_type_pairs.push((label, m, ct));
            } else {
                return Ok(false);
            }
        }
    } else if let v2::SubjectRef::Group(f) = subj {
        if !is_plain_characteristic_choice_filter(f) {
            return Ok(false);
        }
        if !f.any_colors.is_empty() && f.subtypes.is_empty() {
            for c in lower_color_set(f.any_colors) {
                colors.push(color_to_mana_type(c));
            }
        } else if f.any_colors.is_empty() && !f.subtypes.is_empty() {
            for raw in &f.subtypes {
                let Some(ct) = ctx.lookup_creature_type(raw) else {
                    return Ok(false);
                };
                if !creature_types.iter().any(|(_, existing)| *existing == ct) {
                    creature_types.push((raw.clone(), ct));
                }
            }
        } else {
            return Ok(false);
        }
    } else {
        return Ok(false);
    }

    if color_type_pairs.len() >= 2 && program.entry_choice_labels.is_empty() {
        let labels: Vec<String> = color_type_pairs
            .iter()
            .map(|(label, _, _)| label.clone())
            .collect();
        let effects: Vec<EntryOptionEffect> = color_type_pairs
            .into_iter()
            .map(|(_, m, ct)| EntryOptionEffect::ChooseColorAndCreatureType(m, ct))
            .collect();
        program.entry_choice_labels = labels;
        set_entry_tap(program, EntryTap::ChooseProgramOptions { count: 1 })?;
        program
            .entry_counter_abilities
            .push(EntryCounterAbility::OptionChoiceEffect(effects));
        return Ok(true);
    }

    if colors.len() >= 2 {
        let labels = if colors.len() == 2 {
            color_pair_option_labels(colors[0], colors[1])
                .or_else(|| generic_entry_option_labels(colors.len()))
        } else {
            generic_entry_option_labels(colors.len())
        };
        let Some(labels) = labels else {
            return Ok(false);
        };
        let effects: Vec<EntryOptionEffect> = colors
            .into_iter()
            .map(EntryOptionEffect::ChooseColor)
            .collect();
        set_entry_tap(program, EntryTap::ChooseOptions(labels))?;
        program
            .entry_counter_abilities
            .push(EntryCounterAbility::OptionChoiceEffect(effects));
        return Ok(true);
    }

    if creature_types.len() >= 2 {
        let is_lorwyn_eight = creature_types.len() == LORWYN_EIGHT_CREATURE_TYPE_LABELS.len()
            && creature_types
                .iter()
                .zip(LORWYN_EIGHT_CREATURE_TYPE_LABELS.iter())
                .all(|((name, _), expected)| name.eq_ignore_ascii_case(expected));
        let labels = if is_lorwyn_eight {
            Some(&LORWYN_EIGHT_CREATURE_TYPE_LABELS[..])
        } else {
            generic_entry_option_labels(creature_types.len())
        };
        let Some(labels) = labels else {
            return Ok(false);
        };
        let effects: Vec<EntryOptionEffect> = creature_types
            .into_iter()
            .map(|(_, ct)| EntryOptionEffect::ChooseCreatureType(ct))
            .collect();
        set_entry_tap(program, EntryTap::ChooseOptions(labels))?;
        program
            .entry_counter_abilities
            .push(EntryCounterAbility::OptionChoiceEffect(effects));
        return Ok(true);
    }

    Ok(false)
}

fn lower_become_creature_types_resolved_parts(
    subtypes: &[String],
    add_types: AstCardTypeMask,
    keep_existing_types: bool,
    base_pt: Option<(i32, i32)>,
    keywords: &[v2::KeywordSpec],
    ctx: &LowerCtx<'_>,
) -> Option<Vec<ResolvedPart>> {
    let mut creature_subs: BTreeSet<CreatureTypeId> = BTreeSet::new();
    let mut land_subs: BTreeSet<LandType> = BTreeSet::new();
    let mut artifact_subs: BTreeSet<ArtifactSubtype> = BTreeSet::new();
    let mut enchantment_subs: BTreeSet<EnchantmentSubtype> = BTreeSet::new();

    let prefer_creature =
        (add_types.0 & (AstCardTypeMask::CREATURE.0 | AstCardTypeMask::KINDRED.0)) != 0
            && (add_types.0 & AstCardTypeMask::LAND.0) == 0;
    for raw in subtypes {
        if prefer_creature && let Some(ct) = ctx.lookup_creature_type(raw) {
            creature_subs.insert(ct);
        } else if let Some(lt) = LowerCtx::lookup_land_type(raw) {
            land_subs.insert(lt);
        } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
            artifact_subs.insert(at);
        } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
            enchantment_subs.insert(et);
        } else {
            let ct = ctx.lookup_creature_type(raw)?;
            creature_subs.insert(ct);
        }
    }

    let types_op = if add_types.is_empty() {
        TypeOperation::Keep
    } else {
        let set = lower_card_type_set(add_types);
        if set
            .iter()
            .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
        {
            return None;
        }
        if keep_existing_types {
            TypeOperation::Add(set)
        } else {
            TypeOperation::Set(set)
        }
    };
    let creature_op = if creature_subs.is_empty() {
        SubtypeOperation::Keep
    } else if keep_existing_types {
        SubtypeOperation::Add(creature_subs)
    } else {
        SubtypeOperation::Set(creature_subs)
    };
    let land_op = if land_subs.is_empty() {
        SubtypeOperation::Keep
    } else if keep_existing_types {
        SubtypeOperation::Add(land_subs)
    } else {
        SubtypeOperation::Set(land_subs)
    };

    let mut parts = Vec::new();
    let has_type_change = !matches!(types_op, TypeOperation::Keep)
        || !matches!(creature_op, SubtypeOperation::Keep)
        || !matches!(land_op, SubtypeOperation::Keep)
        || !artifact_subs.is_empty()
        || !enchantment_subs.is_empty();
    if has_type_change {
        let base_change = TypeChange {
            land_subtypes: land_op,
            supertypes: TypeOperation::Keep,
            types: types_op,
            subtypes: creature_op,
        };
        if artifact_subs.is_empty() && enchantment_subs.is_empty() {
            parts.push(ResolvedPart::Type(base_change));
        } else {
            let art_op = if artifact_subs.is_empty() {
                SubtypeOperation::Keep
            } else if keep_existing_types {
                SubtypeOperation::Add(artifact_subs)
            } else {
                SubtypeOperation::Set(artifact_subs)
            };
            let ench_op = if enchantment_subs.is_empty() {
                SubtypeOperation::Keep
            } else if keep_existing_types {
                SubtypeOperation::Add(enchantment_subs)
            } else {
                SubtypeOperation::Set(enchantment_subs)
            };
            parts.push(ResolvedPart::TypeWithSubtypes {
                base: base_change,
                artifact_subtypes: art_op,
                enchantment_subtypes: ench_op,
            });
        }
    }

    if !keywords.is_empty() {
        let mut granted: BTreeSet<KeywordAbility> = BTreeSet::new();
        for kw in keywords {
            let lowered = lower_keyword_abilities(kw, ctx).ok()?;
            if lowered.is_empty() {
                return None;
            }
            granted.extend(lowered);
        }
        parts.push(ResolvedPart::Abilities(AbilityChange::grant_keywords(
            granted,
        )));
    }

    if let Some((p, t)) = base_pt {
        parts.push(ResolvedPart::SetPT(PowerToughness {
            power: RulesInteger::from(i64::from(p)),
            toughness: RulesInteger::from(i64::from(t)),
        }));
    }

    if parts.is_empty() { None } else { Some(parts) }
}

fn try_lower_as_enters_choose_branch(
    branches: &[Vec<v2::Effect>],
    program: &mut Program,
    ctx: &LowerCtx<'_>,
) -> LowerResult<bool> {
    if !matches!(program.kind, ProgramKind::Permanent(_)) {
        return Ok(false);
    }
    let Some(labels) = generic_entry_option_labels(branches.len()) else {
        return Ok(false);
    };
    // Case A: every branch puts a fixed permanent counter on self (e.g. Denry Klin).
    let counter_branches: Option<Vec<EntryOptionEffect>> = branches
        .iter()
        .map(|branch| {
            let (kind, amount) = extract_fixed_self_entry_counter(branch)?;
            Some(EntryOptionEffect::PutCounters(vec![(kind, amount)]))
        })
        .collect();
    if let Some(effects) = counter_branches {
        set_entry_tap(program, EntryTap::ChooseOptions(labels))?;
        program
            .entry_counter_abilities
            .push(EntryCounterAbility::OptionChoiceEffect(effects));
        return Ok(true);
    }
    // Case B: every branch applies permanent BecomeCreatureTypes parts to self
    // (e.g. Primal Plasma, Primal Clay, Corrupted Shapeshifter).
    let shape_branches: Option<Vec<EntryOptionEffect>> = branches
        .iter()
        .map(|branch| {
            let [
                v2::Effect::MutateObject {
                    subject,
                    mutation:
                        v2::ObjectMutation::BecomeCreatureTypes {
                            subtypes,
                            add_types,
                            keep_existing_types,
                            base_pt,
                            keywords,
                        },
                    duration: v2::Duration::Permanent,
                },
            ] = branch.as_slice()
            else {
                return None;
            };
            if !is_self_or_entry_anaphora(subject) {
                return None;
            }
            let parts = lower_become_creature_types_resolved_parts(
                subtypes,
                *add_types,
                *keep_existing_types,
                *base_pt,
                keywords,
                ctx,
            )?;
            Some(EntryOptionEffect::ApplySelfParts(parts))
        })
        .collect();
    if let Some(effects) = shape_branches {
        set_entry_tap(program, EntryTap::ChooseOptions(labels))?;
        program
            .entry_counter_abilities
            .push(EntryCounterAbility::OptionChoiceEffect(effects));
        return Ok(true);
    }
    Ok(false)
}

fn collect_index_combinations(
    n: usize,
    k: usize,
    start: usize,
    current: &mut Vec<usize>,
    out: &mut Vec<Vec<usize>>,
    cap: usize,
) -> bool {
    if current.len() == k {
        if out.len() >= cap {
            return false;
        }
        out.push(current.clone());
        return true;
    }
    let remaining = k - current.len();
    if start + remaining > n {
        return true;
    }
    for idx in start..=(n - remaining) {
        current.push(idx);
        if !collect_index_combinations(n, k, idx + 1, current, out, cap) {
            return false;
        }
        current.pop();
    }
    true
}

fn try_lower_as_enters_modal_counters(
    count: v2::ChoiceCount,
    modes: &[v2::ModalMode],
    program: &mut Program,
) -> LowerResult<bool> {
    if !matches!(program.kind, ProgramKind::Permanent(_)) || modes.len() < 2 {
        return Ok(false);
    }
    let v2::ChoiceCount::Exact(k_u8) = count else {
        return Ok(false);
    };
    let k = usize::from(k_u8);
    if k == 0 || k > modes.len() {
        return Ok(false);
    }
    let Some(mode_counters): Option<Vec<(EngineCounterKind, RulesInteger)>> = modes
        .iter()
        .map(|mode| extract_fixed_self_entry_counter(&mode.body))
        .collect()
    else {
        return Ok(false);
    };
    if k == modes.len() {
        for (kind, amount) in mode_counters {
            let ability = match kind {
                EngineCounterKind::PlusOne => EntryCounterAbility::FixedPlusOne(amount),
                EngineCounterKind::MinusOne => EntryCounterAbility::FixedMinusOne(amount),
                EngineCounterKind::Charge => EntryCounterAbility::FixedCharge(amount),
                EngineCounterKind::Loyalty => EntryCounterAbility::FixedLoyalty(amount),
                other => EntryCounterAbility::FixedNamed {
                    kind: other,
                    amount,
                },
            };
            program.entry_counter_abilities.push(ability);
        }
        return Ok(true);
    }
    let mut combos = Vec::new();
    let mut current = Vec::with_capacity(k);
    if !collect_index_combinations(
        mode_counters.len(),
        k,
        0,
        &mut current,
        &mut combos,
        GENERIC_ENTRY_OPTION_LABELS.len(),
    ) {
        return Ok(false);
    }
    let Some(labels) = generic_entry_option_labels(combos.len()) else {
        return Ok(false);
    };
    let effects: Vec<EntryOptionEffect> = combos
        .into_iter()
        .map(|indices| {
            let bundles = indices
                .into_iter()
                .map(|idx| mode_counters[idx].clone())
                .collect();
            EntryOptionEffect::PutCounters(bundles)
        })
        .collect();
    set_entry_tap(program, EntryTap::ChooseOptions(labels))?;
    program
        .entry_counter_abilities
        .push(EntryCounterAbility::OptionChoiceEffect(effects));
    Ok(true)
}

pub(crate) fn substitute_var_in_value_expr(
    expr: &v2::ValueExpr,
    var: v2::VarName,
    replacement: &v2::ValueExpr,
) -> v2::ValueExpr {
    match expr {
        v2::ValueExpr::Var(v) if *v == var => replacement.clone(),
        v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
            Box::new(substitute_var_in_value_expr(a, var, replacement)),
            Box::new(substitute_var_in_value_expr(b, var, replacement)),
        ),
        v2::ValueExpr::Sub(a, b) => v2::ValueExpr::Sub(
            Box::new(substitute_var_in_value_expr(a, var, replacement)),
            Box::new(substitute_var_in_value_expr(b, var, replacement)),
        ),
        v2::ValueExpr::Mul(a, b) => v2::ValueExpr::Mul(
            Box::new(substitute_var_in_value_expr(a, var, replacement)),
            Box::new(substitute_var_in_value_expr(b, var, replacement)),
        ),
        v2::ValueExpr::Div {
            expr: inner,
            denom,
            rounding,
        } => v2::ValueExpr::Div {
            expr: Box::new(substitute_var_in_value_expr(inner, var, replacement)),
            denom: *denom,
            rounding: *rounding,
        },
        v2::ValueExpr::DifferenceBetween(a, b) => v2::ValueExpr::DifferenceBetween(
            Box::new(substitute_var_in_value_expr(a, var, replacement)),
            Box::new(substitute_var_in_value_expr(b, var, replacement)),
        ),
        other => other.clone(),
    }
}

fn substitute_var_in_as_enters_effect(
    eff: &v2::Effect,
    var: v2::VarName,
    replacement: &v2::ValueExpr,
) -> v2::Effect {
    match eff {
        v2::Effect::MutateObject {
            subject,
            mutation: v2::ObjectMutation::PutCounters { kind, count },
            duration,
        } => v2::Effect::MutateObject {
            subject: subject.clone(),
            mutation: v2::ObjectMutation::PutCounters {
                kind: kind.clone(),
                count: substitute_var_in_value_expr(count, var, replacement),
            },
            duration: duration.clone(),
        },
        v2::Effect::ApplyReplacement {
            replacement: rep,
            duration,
        } => {
            let new_rep = match rep.as_ref() {
                v2::Replacement::EntersWithCounters {
                    subject,
                    kind,
                    count,
                    additional,
                } => v2::Replacement::EntersWithCounters {
                    subject: subject.clone(),
                    kind: kind.clone(),
                    count: substitute_var_in_value_expr(count, var, replacement),
                    additional: *additional,
                },
                other => other.clone(),
            };
            v2::Effect::ApplyReplacement {
                replacement: Box::new(new_rep),
                duration: duration.clone(),
            }
        }
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => v2::Effect::BranchCondition {
            condition: condition.clone(),
            then_body: then_body
                .iter()
                .map(|e| substitute_var_in_as_enters_effect(e, var, replacement))
                .collect(),
            else_body: else_body
                .iter()
                .map(|e| substitute_var_in_as_enters_effect(e, var, replacement))
                .collect(),
        },
        other => other.clone(),
    }
}

fn extract_optional_hand_reveal_entry_tap(
    body: &[v2::Effect],
    ctx: &LowerCtx<'_>,
) -> Option<EntryTap> {
    let [eff] = body else {
        return None;
    };
    let v2::Effect::ZoneOp {
        actor: v2::PlayerRef::You,
        op: v2::ZoneOpKind::Reveal,
        subject,
        from,
        to: None,
        modifiers,
        except: None,
        count,
    } = eff
    else {
        return None;
    };
    if modifiers.tapped
        || modifiers.attacking
        || modifiers.face_down
        || modifiers.transformed
        || modifiers.with_counter.is_some()
        || modifiers.attached_to.is_some()
    {
        return None;
    }
    if let Some(c) = count
        && (c.up_to || c.any_number || !matches!(c.count, v2::ValueExpr::Const(1)))
    {
        return None;
    }
    let is_own_hand = |zr: &v2::ZoneRef| {
        zr.zone == v2::ZoneKind::Hand
            && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
    };
    if let v2::SubjectRef::Compound(parts) = subject
        && parts.len() == 2
        && let (
            v2::SubjectRef::Group(f1) | v2::SubjectRef::All(f1) | v2::SubjectRef::Each(f1),
            v2::SubjectRef::Group(f2) | v2::SubjectRef::All(f2) | v2::SubjectRef::Each(f2),
        ) = (&parts[0], &parts[1])
    {
        let from_hand_pair = (from.len() == 1 && is_own_hand(&from[0]))
            || (f1.zones.iter().any(is_own_hand) && f2.zones.iter().any(is_own_hand));
        if from_hand_pair
            && let (
                Some(EntryTap::UnlessRevealHandLandType(b1, _)),
                Some(EntryTap::UnlessRevealHandLandType(b2, _)),
            ) = (
                extract_reveal_filter_entry_tap(f1, true, ctx),
                extract_reveal_filter_entry_tap(f2, true, ctx),
            )
        {
            return Some(EntryTap::UnlessRevealHandLandType(b1, b2));
        }
        return None;
    }
    let filter = match subject {
        v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => f.as_ref(),
        v2::SubjectRef::Counted { filter, count: c }
            if !c.up_to && !c.any_number && matches!(c.count, v2::ValueExpr::Const(1)) =>
        {
            filter.as_ref()
        }
        _ => return None,
    };
    let from_hand = match (from.as_slice(), filter.zones.as_slice()) {
        ([zr], []) if is_own_hand(zr) => true,
        ([], [zr]) if is_own_hand(zr) => true,
        ([zr1], [zr2]) if is_own_hand(zr1) && is_own_hand(zr2) => true,
        _ => false,
    };
    if !from_hand {
        return None;
    }
    extract_reveal_filter_entry_tap(filter, false, ctx)
}

fn extract_reveal_filter_entry_tap(
    filter: &v2::ObjectFilter,
    allow_zones_empty: bool,
    ctx: &LowerCtx<'_>,
) -> Option<EntryTap> {
    if !allow_zones_empty
        && !filter.zones.is_empty()
        && !filter.zones.iter().all(|zr| {
            zr.zone == v2::ZoneKind::Hand
                && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
        })
    {
        return None;
    }
    if !filter.forbidden_types.is_empty()
        || !filter.required_supertypes.is_empty()
        || !filter.forbidden_supertypes.is_empty()
        || !filter.forbidden_subtypes.is_empty()
        || !filter.any_colors.is_empty()
        || !filter.forbidden_colors.is_empty()
        || filter.color_arity.is_some()
        || filter.controller.is_some()
        || !matches!(
            filter.owner,
            None | Some(ControllerRelation::You | ControllerRelation::OwnerYou)
        )
        || filter.combat.is_some()
        || filter.tapped.is_some()
        || filter.token.is_some()
        || !filter.required_keywords.is_empty()
        || !filter.forbidden_keywords.is_empty()
        || !filter.stat_bounds.is_empty()
        || !filter.flags.is_empty()
        || !filter.predicates.is_empty()
    {
        return None;
    }
    let types = filter.all_types.union(filter.any_types);
    if filter.subtypes.len() == 2
        && filter.subtypes_match_any
        && (types.is_empty() || types == AstCardTypeMask::LAND)
    {
        let b1 = LowerCtx::lookup_land_type(&filter.subtypes[0]).and_then(LandType::basic)?;
        let b2 = LowerCtx::lookup_land_type(&filter.subtypes[1]).and_then(LandType::basic)?;
        return Some(EntryTap::UnlessRevealHandLandType(b1, b2));
    }
    if filter.subtypes.len() == 1 && !filter.subtypes_match_any {
        if (types.is_empty() || types == AstCardTypeMask::LAND)
            && let Some(b) =
                LowerCtx::lookup_land_type(&filter.subtypes[0]).and_then(LandType::basic)
        {
            return Some(EntryTap::UnlessRevealHandLandType(b, b));
        }
        if types.is_empty()
            && let Some(ct) = ctx.lookup_creature_type(&filter.subtypes[0])
        {
            return Some(EntryTap::UnlessRevealHandSubtype {
                subtype: ct,
                or_control: false,
            });
        }
    }
    None
}

pub(super) fn set_entry_tap(program: &mut Program, tap: EntryTap) -> LowerResult<()> {
    let ProgramKind::Permanent(perm) = &mut program.kind else {
        return Err(LoweringError::Unsupported(
            "v2:replacement-entry-tap-nonpermanent",
        ));
    };
    match (perm.entry_tap, tap) {
        (None, tap) => {
            perm.entry_tap = Some(tap);
            Ok(())
        }
        (Some(existing), tap) if existing == tap => Ok(()),
        (Some(EntryTap::Always), EntryTap::ChooseColor)
        | (Some(EntryTap::ChooseColor), EntryTap::Always) => {
            perm.entry_tap = Some(EntryTap::AlwaysChooseColor);
            Ok(())
        }
        (Some(EntryTap::Always), EntryTap::ChooseColorExcept(excluded))
        | (Some(EntryTap::ChooseColorExcept(excluded)), EntryTap::Always) => {
            perm.entry_tap = Some(EntryTap::AlwaysChooseColorExcept(excluded));
            Ok(())
        }
        (Some(EntryTap::AlwaysChooseColor), EntryTap::Always | EntryTap::ChooseColor) => Ok(()),
        (Some(EntryTap::AlwaysChooseColorExcept(c)), EntryTap::Always) => {
            let _ = c;
            Ok(())
        }
        (Some(EntryTap::AlwaysChooseColorExcept(c)), EntryTap::ChooseColorExcept(c2))
            if c == c2 =>
        {
            Ok(())
        }

        (Some(EntryTap::Always), other) => {
            perm.entry_tap = Some(other);
            program.enters_tapped_independent = true;
            Ok(())
        }
        (Some(_), EntryTap::Always) => {
            program.enters_tapped_independent = true;
            Ok(())
        }
        (Some(_), _) => Err(LoweringError::Unsupported(
            "v2:replacement-entry-tap-conflict",
        )),
    }
}

fn lower_enter_as_copy(
    optional: bool,
    filter: &v2::ObjectFilter,
    exceptions: &[v2::CopyException],
    rider: &[v2::Effect],
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if !matches!(program.kind, ProgramKind::Permanent(_)) {
        return Err(LoweringError::Unsupported(
            "v2:replacement-enter-copy-nonpermanent",
        ));
    }
    if program.entry_copy.is_some() {
        return Err(LoweringError::Unsupported(
            "v2:replacement-duplicate-entry-copy",
        ));
    }

    let zone = match filter.zones.as_slice() {
        []
        | [
            v2::ZoneRef {
                zone: v2::ZoneKind::Battlefield,
                ..
            },
        ] => EntryCopyZone::Battlefield,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            },
        ] => EntryCopyZone::OwnGraveyard,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents,
            },
        ] => EntryCopyZone::OpponentGraveyard,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer,
            },
        ] => EntryCopyZone::AnyGraveyard,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Exile,
                owner: v2::ZoneOwner::You,
            },
        ] => EntryCopyZone::OwnExile,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Exile,
                owner: v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents,
            },
        ] => EntryCopyZone::OpponentExile,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Exile,
                owner:
                    v2::ZoneOwner::Default
                    | v2::ZoneOwner::Any
                    | v2::ZoneOwner::All
                    | v2::ZoneOwner::EachPlayer,
            },
        ] => EntryCopyZone::AnyExile,
        _ => {
            return Err(LoweringError::Unsupported("v2:replacement-enter-copy-zone"));
        }
    };

    let mut stripped_filter = filter.clone();
    stripped_filter.zones.clear();
    let engine_filter = lower_object_filter(&stripped_filter, ctx)?;
    let mut spec = EntryCopySpecExt::new(zone, engine_filter);
    spec.optional = optional;

    for exc in exceptions {
        match exc {
            v2::CopyException::AddKeywords(kws) => {
                let parts = crate::v2_lowering::keywords::lower_granted_keywords(kws, ctx)?;
                if parts.ability_change.granted_exalted > 0
                    || parts.ability_change.granted_toxic.is_some()
                    || !parts.ability_change.granted_triggers.is_empty()
                    || parts.ability_change.granted_attachment.is_some()
                    || parts.extra_activated.iter().any(|(_, r)| r.is_some())
                    || !parts.extra_activated_restricted.is_empty()
                {
                    return Err(LoweringError::Unsupported("v2:entry-copy-keyword-part"));
                }
                spec.extra_keywords
                    .extend(parts.ability_change.granted_keywords);
                spec.extra_triggered.extend(parts.extra_triggers);
                for kw in parts.ability_change.granted_combat_keywords {
                    spec.extra_triggered.push(
                        spellwake_engine::program::TriggeredAbility::combat_keyword(
                            ctx.alloc_triggered_id(),
                            kw,
                        ),
                    );
                }
                spec.extra_activated
                    .extend(parts.extra_activated.into_iter().map(|(ab, _)| ab));
            }
            v2::CopyException::NotLegendary => {
                spec.nonlegendary = true;
            }
            v2::CopyException::AddTypes(mask) => {
                spec.extra_types.extend(lower_card_type_set(*mask));
            }
            v2::CopyException::AddAbility(face) => {
                let granted = lower_granted_face(face, ctx)?;
                if !granted.static_conditions.is_empty() {
                    return Err(LoweringError::Unsupported(
                        "v2:granted:auxiliary-program-state",
                    ));
                }
                if !granted.zone_replacements.is_empty() {
                    return Err(LoweringError::Unsupported("v2:granted:replacements"));
                }
                spec.extra_keywords.extend(granted.keywords);
                spec.extra_activated.extend(granted.activated);
                spec.extra_triggered.extend(granted.triggered);
                spec.extra_static.extend(granted.statics);
                spec.extra_mana.extend(granted.mana);
            }
            v2::CopyException::KeepOwnName => {
                spec.keep_name = true;
            }
            v2::CopyException::EntersWithCounters {
                kind,
                count,
                condition,
            } => {
                let ek = lower_counter_kind(kind)?;
                if !ek.is_permanent() {
                    return Err(LoweringError::Unsupported(
                        "v2:entry-copy-nonpermanent-counter",
                    ));
                }
                if let Some(n) = lower_value_const(count)
                    .and_then(|v| u8::try_from(v).ok())
                    .filter(|&v| v > 0)
                {
                    if let Some(cond) = condition {
                        let rc = lower_resolution_condition(cond, ctx)?;
                        if !rc.is_world_evaluable() {
                            return Err(LoweringError::Unsupported(
                                "v2:entry-copy-counter-cond-nonworld",
                            ));
                        }
                        spec.conditional_counters.push((rc, ek, n));
                    } else {
                        spec.extra_counters.push((ek, n));
                    }
                } else if condition.is_none()
                    && matches!(count, v2::ValueExpr::Var(v2::VarName::X))
                    && ek == spellwake_engine::effects::CounterKind::PlusOne
                {
                    spec.extra_counter_abilities
                        .push(spellwake_engine::program::EntryCounterAbility::ChosenXPlusOne);
                } else if condition.is_none() {
                    let amount = crate::v2_lowering::value::lower_value_expr(count, ctx)?;
                    spec.extra_counter_abilities.push(
                        spellwake_engine::program::EntryCounterAbility::DynamicCounter {
                            kind: ek,
                            amount,
                        },
                    );
                } else {
                    return Err(LoweringError::Unsupported("v2:entry-copy-counter-count"));
                }
            }
            v2::CopyException::CopyCountersFromCopied => {
                spec.copy_counters_from_copied = true;
            }
            v2::CopyException::AddSupertypes {
                supertypes,
                keep_existing_types,
            } => {
                if !*keep_existing_types {
                    return Err(LoweringError::Unsupported(
                        "v2:entry-copy-replace-supertypes",
                    ));
                }
                spec.extra_supertypes
                    .extend(lower_supertype_set(*supertypes));
            }
            v2::CopyException::SetColor(mask) => {
                spec.extra_colors.clear();
                spec.override_colors = Some(lower_color_set(*mask));
            }
            v2::CopyException::SetBasePTAndTypes {
                power,
                toughness,
                subtypes,
                types,
                keep_existing_types,
            } => {
                match (power, toughness) {
                    (Some(p), Some(t)) => {
                        spec.override_pt = Some((
                            RulesInteger::from(i64::from(*p)),
                            RulesInteger::from(i64::from(*t)),
                        ));
                    }
                    (None, None) => {}
                    _ => {
                        return Err(LoweringError::Unsupported("v2:entry-copy-partial-pt"));
                    }
                }
                let lowered_types = lower_card_type_set(*types);
                if !*keep_existing_types && !lowered_types.is_empty() {
                    spec.extra_types.clear();
                    spec.override_types = Some(lowered_types);
                } else {
                    spec.extra_types.extend(lowered_types);
                }
                for raw in subtypes {
                    if let Some(ct) = ctx.lookup_creature_type(raw) {
                        spec.extra_creature_subtypes.insert(ct);
                    } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
                        spec.extra_artifact_subtypes.insert(at);
                    } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
                        spec.extra_enchantment_subtypes.insert(et);
                    } else if let Some(lt) = LowerCtx::lookup_land_type(raw) {
                        spec.extra_land_subtypes.insert(lt);
                    } else {
                        return Err(LoweringError::Unsupported("v2:entry-copy-unknown-subtype"));
                    }
                }
            }
            v2::CopyException::HasThisAbility => {
                return Err(LoweringError::Unsupported("v2:entry-copy-has-this-ability"));
            }
            v2::CopyException::AddKeywordsConditional {
                keywords,
                condition,
            } => {
                let rc = lower_resolution_condition(condition, ctx)?;
                if !rc.is_world_evaluable() {
                    return Err(LoweringError::Unsupported(
                        "v2:entry-copy-conditional-keywords",
                    ));
                }
                let parts = crate::v2_lowering::keywords::lower_granted_keywords(keywords, ctx)?;
                if parts.ability_change.granted_exalted > 0
                    || parts.ability_change.granted_toxic.is_some()
                    || !parts.ability_change.granted_combat_keywords.is_empty()
                    || !parts.ability_change.granted_triggers.is_empty()
                    || parts.ability_change.granted_attachment.is_some()
                    || parts.extra_activated.iter().any(|(_, r)| r.is_some())
                    || !parts.extra_activated_restricted.is_empty()
                {
                    return Err(LoweringError::Unsupported(
                        "v2:entry-copy-conditional-keywords",
                    ));
                }
                spec.conditional_grants.push(ConditionalEntryCopyGrant {
                    condition: rc,
                    keywords: parts.ability_change.granted_keywords,
                    triggered: parts.extra_triggers,
                    activated: parts
                        .extra_activated
                        .into_iter()
                        .map(|(ab, _)| ab)
                        .collect(),
                });
            }
            v2::CopyException::KeepOwnOtherAbilities => {
                spec.keep_own_other_abilities = true;
            }
            v2::CopyException::SetColorWithKeep {
                colors,
                keep_existing,
            } => {
                let lowered = lower_color_set(*colors);
                if *keep_existing {
                    if let Some(override_set) = &mut spec.override_colors {
                        override_set.extend(lowered);
                    } else {
                        spec.extra_colors.extend(lowered);
                    }
                } else {
                    spec.extra_colors.clear();
                    spec.override_colors = Some(lowered);
                }
            }
            v2::CopyException::SetBasePTColorsAndTypes {
                power,
                toughness,
                colors,
                keep_existing_colors,
                subtypes,
                types,
                keep_existing_types,
            } => {
                match (power, toughness) {
                    (Some(p), Some(t)) => {
                        spec.override_pt = Some((
                            RulesInteger::from(i64::from(*p)),
                            RulesInteger::from(i64::from(*t)),
                        ));
                    }
                    (None, None) => {}
                    _ => {
                        return Err(LoweringError::Unsupported("v2:entry-copy-partial-pt"));
                    }
                }
                let lowered_colors = lower_color_set(*colors);
                if *keep_existing_colors {
                    if let Some(override_set) = &mut spec.override_colors {
                        override_set.extend(lowered_colors);
                    } else {
                        spec.extra_colors.extend(lowered_colors);
                    }
                } else {
                    spec.extra_colors.clear();
                    spec.override_colors = Some(lowered_colors);
                }
                let lowered_types = lower_card_type_set(*types);
                if !*keep_existing_types && !lowered_types.is_empty() {
                    spec.extra_types.clear();
                    spec.override_types = Some(lowered_types);
                } else if !*keep_existing_types && !subtypes.is_empty() {
                    return Err(LoweringError::Unsupported("v2:entry-copy-replace-types"));
                } else {
                    spec.extra_types.extend(lowered_types);
                }
                for raw in subtypes {
                    if let Some(ct) = ctx.lookup_creature_type(raw) {
                        spec.extra_creature_subtypes.insert(ct);
                    } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
                        spec.extra_artifact_subtypes.insert(at);
                    } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
                        spec.extra_enchantment_subtypes.insert(et);
                    } else if let Some(lt) = LowerCtx::lookup_land_type(raw) {
                        spec.extra_land_subtypes.insert(lt);
                    } else {
                        return Err(LoweringError::Unsupported("v2:entry-copy-unknown-subtype"));
                    }
                }
            }
            v2::CopyException::RemoveSubtypes(_) => {
                return Err(LoweringError::Unsupported("v2:entry-copy-remove-subtypes"));
            }
            v2::CopyException::RemoveKeywords(_) => {
                return Err(LoweringError::Unsupported("v2:entry-copy-remove-keywords"));
            }
            v2::CopyException::NoManaCost => {
                spec.no_mana_cost = true;
            }
            v2::CopyException::SetName(_) => {
                return Err(LoweringError::Unsupported("v2:entry-copy-set-name"));
            }
            v2::CopyException::DontCopyColor => {
                spec.keep_own_colors = true;
            }
            v2::CopyException::KeepSelfPowerToughness => {
                spec.keep_own_pt = true;
            }
            v2::CopyException::HalfSourcePowerToughness { .. } => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:entry-copy-half-source-pt",
                ));
            }
            v2::CopyException::TotalPowerToughnessOf(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:entry-copy-total-pt-of",
                ));
            }
            v2::CopyException::StartingLoyalty(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:entry-copy-starting-loyalty",
                ));
            }
            v2::CopyException::ConditionalExceptions {
                condition,
                exceptions: inner_excs,
            } => {
                let mut cond_mod =
                    spellwake_engine::program::ConditionalEntryCopyModifier::default();
                if matches!(
                    condition.as_ref(),
                    v2::ConditionExpr::Flag(v2::ConditionFlag::WasEmbalmed)
                ) {
                    cond_mod.require_embalmed = true;
                } else {
                    let rc = lower_resolution_condition(condition, ctx)?;
                    if !rc.is_world_evaluable() {
                        return Err(LoweringError::Unsupported(
                            "v2:stage4c:entry-copy-conditional-exceptions",
                        ));
                    }
                    cond_mod.condition = Some(rc);
                }
                for inner in inner_excs {
                    match inner {
                        v2::CopyException::NoManaCost => {
                            cond_mod.no_mana_cost = true;
                        }
                        v2::CopyException::SetColor(colors) => {
                            cond_mod.extra_colors.clear();
                            cond_mod.override_colors = Some(lower_color_set(*colors));
                        }
                        v2::CopyException::SetColorWithKeep {
                            colors,
                            keep_existing,
                        } => {
                            let lowered = lower_color_set(*colors);
                            if *keep_existing {
                                if let Some(override_set) = &mut cond_mod.override_colors {
                                    override_set.extend(lowered);
                                } else {
                                    cond_mod.extra_colors.extend(lowered);
                                }
                            } else {
                                cond_mod.extra_colors.clear();
                                cond_mod.override_colors = Some(lowered);
                            }
                        }
                        v2::CopyException::AddSupertypes {
                            supertypes,
                            keep_existing_types: true,
                        } => {
                            cond_mod
                                .extra_supertypes
                                .extend(lower_supertype_set(*supertypes));
                        }
                        v2::CopyException::SetBasePTAndTypes {
                            power,
                            toughness,
                            subtypes,
                            types,
                            keep_existing_types: true,
                        } => {
                            match (power, toughness) {
                                (Some(p), Some(t)) => {
                                    cond_mod.override_pt = Some((
                                        RulesInteger::from(i64::from(*p)),
                                        RulesInteger::from(i64::from(*t)),
                                    ));
                                }
                                (None, None) => {}
                                _ => {
                                    return Err(LoweringError::Unsupported(
                                        "v2:stage4c:entry-copy-conditional-exceptions",
                                    ));
                                }
                            }
                            cond_mod.extra_types.extend(lower_card_type_set(*types));
                            for raw in subtypes {
                                let Some(ct) = ctx.lookup_creature_type(raw) else {
                                    return Err(LoweringError::Unsupported(
                                        "v2:stage4c:entry-copy-conditional-exceptions",
                                    ));
                                };
                                cond_mod.extra_creature_subtypes.insert(ct);
                            }
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:stage4c:entry-copy-conditional-exceptions",
                            ));
                        }
                    }
                }
                spec.conditional_exceptions.push(cond_mod);
            }
            v2::CopyException::EntersWithAdditionalCountersOfOtherPower => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:entry-copy-additional-counters-other-power",
                ));
            }
            v2::CopyException::SetColorToLoopColor => {
                return Err(LoweringError::Unsupported("v2:copy-exception-loop-color"));
            }
        }
    }

    if !rider.is_empty() {
        let mut remaining_rider: Vec<v2::Effect> = Vec::new();
        for eff in rider {
            if matches!(
                eff,
                v2::Effect::MutateObject {
                    subject: v2::SubjectRef::SelfObject,
                    mutation: v2::ObjectMutation::Tap,
                    duration: v2::Duration::Instant,
                }
            ) {
                spec.enters_tapped = true;
            } else if let v2::Effect::MutateObject {
                subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                mutation: v2::ObjectMutation::GrantKeywords(_),
                duration,
            } = eff
            {
                remaining_rider.push(v2::Effect::MutateObject {
                    subject: v2::SubjectRef::SelfObject,
                    mutation: match eff {
                        v2::Effect::MutateObject { mutation, .. } => mutation.clone(),
                        _ => unreachable!(),
                    },
                    duration: duration.clone(),
                });
            } else {
                remaining_rider.push(eff.clone());
            }
        }
        if !remaining_rider.is_empty() {
            let prev_self = ctx.self_antecedent;
            let prev_in_trigger = ctx.in_trigger;
            ctx.self_antecedent = true;
            ctx.in_trigger = true;
            let body_res = lower_effect_body(&remaining_rider, ctx);
            ctx.self_antecedent = prev_self;
            ctx.in_trigger = prev_in_trigger;
            let mut exec_body = body_res?;
            normalize_inline_replacement_body(&mut exec_body);
            if exec_body.target != BodyTarget::None
                || !is_supported_inline_replacement_body_with(&exec_body, true)
            {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-enter-as-copy-rider",
                ));
            }
            spec.on_copy_rider = Some(Box::new(exec_body));
        }
    }

    if let Some(cond) = condition {
        let rc = lower_resolution_condition(cond, ctx)?;
        if !rc.is_world_evaluable() {
            return Err(LoweringError::Unsupported(
                "v2:replacement-conditional-enter-copy",
            ));
        }
        spec.condition = Some(Box::new(rc));
    }

    program.entry_copy = Some(EntryCopyRule::MatchingExt(Box::new(spec)));
    Ok(())
}

fn lower_replacement_to_static_ability(
    rep: &v2::Replacement,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticContinuousAbility> {
    lower_replacement_to_static_ability_inner(rep, false, ctx)
}

fn lower_replacement_to_static_ability_inner(
    rep: &v2::Replacement,
    allow_chosen_x: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticContinuousAbility> {
    match rep {
        v2::Replacement::LoseLifeInsteadOfGain(player) => {
            let rel = lower_replacement_player_relation(*player)?;
            Ok(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::ModifyLifeGain {
                    player: rel,
                    add: 0,
                    multiply: 1,
                    lose_instead: true,
                },
            })
        }
        v2::Replacement::CounterSpellExileInstead { source, rider } => {
            let source_controller = match source.controller {
                Some(ControllerRelation::You) => AffectedPlayers::One(ResolvingPlayer::Controller),
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                    AffectedPlayers::EachOpponent
                }
                None => AffectedPlayers::EachPlayer,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-counter-spell-exile-instead",
                    ));
                }
            };
            let is_exile_and_free_play = match rider.as_slice() {
                [
                    v2::Effect::ZoneOp {
                        op: v2::ZoneOpKind::Exile { .. },
                        subject:
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::ThatCard
                                | v2::AnaphoraRef::ThatObject,
                            ),
                        ..
                    },
                    second,
                ] => {
                    let inner = match second {
                        v2::Effect::Optional {
                            actor: v2::PlayerRef::You,
                            body,
                        } if body.len() == 1 => &body[0],
                        other => other,
                    };
                    matches!(
                        inner,
                        v2::Effect::MutatePlayer {
                            player: v2::PlayerRef::You,
                            mutation: v2::PlayerMutation::GrantPlayPermission { free: true, .. },
                            ..
                        }
                    )
                }
                _ => false,
            };
            if !is_exile_and_free_play {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-counter-spell-exile-instead",
                ));
            }
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::CounterSpell { source_controller },
                condition: None,
                action: StaticReplacementAction::ExileAndPlayWithoutPaying,
            })
        }
        v2::Replacement::ModifyDamage {
            source,
            target,
            add,
            factor,
        } => {
            if source.is_none()
                && *add == 0
                && *factor == 2
                && matches!(
                    target,
                    Some(v2::SubjectRef::Player(v2::PlayerRef::EnchantedPlayer))
                )
            {
                return Ok(StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::DoubleToEnchantedPlayer,
                });
            }
            let op = lower_modify_damage_op(*add, *factor)?;
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            let (src_flt, src_ctrl) = if recipient
                == StaticDamageRecipient::OtherChosenPlayerOrPermanent
                && source
                    .as_ref()
                    .is_some_and(|s| s.controller == Some(ControllerRelation::ChosenPlayer))
            {
                let mut stripped = source.as_ref().expect("checked").clone();
                stripped.controller = None;
                let flt = if stripped.is_empty() {
                    None
                } else {
                    Some(lower_object_filter(&stripped, ctx)?)
                };
                (flt, PlayerRelation::AnyParticipant)
            } else {
                lower_damage_source_filter(source.as_ref(), ctx)?
            };
            Ok(StaticContinuousAbility::DamageRule {
                id: ctx.alloc_static_id(),
                rule: StaticDamageRule::ModifyDamage {
                    source: src_flt,
                    source_controller: src_ctrl,
                    recipient,
                    kind: StaticDamageKind::Any,
                    op,
                },
            })
        }
        v2::Replacement::DamageCombatMultiplyToOpponent {
            source,
            opponent,
            factor,
        } => {
            if *factor <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:replacement-damage-combat-multiply-to-opponent",
                ));
            }
            let (src_flt, src_ctrl) = lower_damage_event_source(Some(source), ctx)?;
            let recipient = lower_damage_recipient(&v2::SubjectRef::Player(*opponent), ctx)?;
            Ok(StaticContinuousAbility::DamageRule {
                id: ctx.alloc_static_id(),
                rule: StaticDamageRule::ModifyDamage {
                    source: src_flt,
                    source_controller: src_ctrl,
                    recipient,
                    kind: StaticDamageKind::CombatOnly,
                    op: StaticDamageOp::Multiply(*factor),
                },
            })
        }
        v2::Replacement::TokenRule {
            controller,
            filter,
            rule,
        } => {
            let ctrl = lower_replacement_player_relation(*controller)?;
            let mod_rule = match rule {
                v2::TokenReplacementKind::Multiply(factor) => {
                    if *factor <= 1 {
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-token-multiply-noop",
                        ));
                    }
                    match filter {
                        None => StaticModifierRule::ModifyTokens {
                            controller: ctrl,
                            add: 0,
                            multiply: *factor,
                        },
                        Some(f) => StaticModifierRule::ModifyTokensFiltered {
                            filter: Box::new(lower_object_filter(f, ctx)?),
                            controller: ctrl,
                            add: 0,
                            multiply: *factor,
                        },
                    }
                }
                v2::TokenReplacementKind::Bonus { spec, count } => {
                    let (n, per_created) = match count {
                        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany) => {
                            (1u8, true)
                        }
                        other => (
                            lower_value_const(other)
                                .and_then(|v| u8::try_from(v).ok())
                                .filter(|&v| v > 0)
                                .ok_or(LoweringError::Unsupported(
                                    "v2:replacement-token-bonus-count",
                                ))?,
                            false,
                        ),
                    };
                    let token_def = lower_static_token_def(spec, ctx)?;
                    match filter {
                        None => StaticModifierRule::BonusTokenOnCreate {
                            controller: ctrl,
                            token: Box::new(token_def),
                            count: n,
                            per_created,
                        },
                        Some(f) => StaticModifierRule::BonusTokenFiltered {
                            filter: Box::new(lower_object_filter(f, ctx)?),
                            controller: ctrl,
                            token: Box::new(token_def),
                            count: n,
                            per_created,
                        },
                    }
                }
                v2::TokenReplacementKind::Replace(spec) => {
                    let token_def = lower_static_token_def(spec, ctx)?;
                    let affected = lower_world_affected_players(*controller, ctx)?;
                    let token_filter = match filter {
                        None => None,
                        Some(f) => Some(lower_object_filter(f, ctx)?),
                    };
                    return Ok(StaticContinuousAbility::EventReplacement {
                        id: ctx.alloc_static_id(),
                        event: ReplaceableEvent::CreateTokens {
                            player: affected,
                            filter: token_filter,
                        },
                        condition: None,
                        action: StaticReplacementAction::ReplaceTokensWith {
                            definitions: vec![token_def],
                            optional: false,
                        },
                    });
                }
                v2::TokenReplacementKind::Halve { rounding } => {
                    let round_up = matches!(rounding, spellwake_oracle_compiler::ast::Rounding::Up);
                    let filter_opt = match filter {
                        None => None,
                        Some(f) => Some(Box::new(lower_object_filter(f, ctx)?)),
                    };
                    StaticModifierRule::HalveTokens {
                        controller: ctrl,
                        filter: filter_opt,
                        round_up,
                    }
                }
            };
            Ok(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: mod_rule,
            })
        }
        v2::Replacement::CounterRule {
            filter,
            include_players,
            kind,
            add,
            factor,
            effect_only,
        } => {
            let multiply = if *factor == 0 { 1 } else { *factor };
            if *add == 0 && multiply == 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-counter-rule-noop",
                ));
            }
            if *include_players {
                let unconstrained_permanent = *filter
                    == v2::ObjectFilter {
                        any_permanent: true,
                        ..Default::default()
                    };
                if unconstrained_permanent
                    && matches!(kind, None | Some(v2::CounterKind::Any))
                    && *add == 0
                    && multiply == 2
                {
                    return Ok(StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::DoubleActorPlacedCounters,
                    });
                }
                let players = match filter.controller {
                    None => AffectedPlayers::EachPlayer,
                    Some(ControllerRelation::You) => {
                        AffectedPlayers::One(ResolvingPlayer::Controller)
                    }
                    Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                        AffectedPlayers::EachOpponent
                    }
                    Some(ControllerRelation::NotYou) => AffectedPlayers::EachOtherPlayer,
                    Some(_) => {
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-counter-rule-player-scope",
                        ));
                    }
                };
                let obj_filter = if filter.is_empty() {
                    None
                } else {
                    Some(lower_object_filter(filter, ctx)?)
                };
                let counter_kind = match kind {
                    None | Some(v2::CounterKind::Any) => None,
                    Some(k) => Some(lower_counter_kind(k)?),
                };
                return Ok(StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::PutCounters {
                        selector: obj_filter,
                        players: Some(players),
                        kind: counter_kind,
                        modular_only: false,
                    },
                    condition: None,
                    action: StaticReplacementAction::ModifyAmount {
                        add: Box::new(EngineValueExpr::Literal(RulesInteger::from(i64::from(
                            *add,
                        )))),
                        multiply,
                    },
                });
            }
            if filter.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-counter-rule-player-scope",
                ));
            }
            if *add < 0 {
                let obj_filter = lower_object_filter(filter, ctx)?;
                let counter_kind = match kind {
                    None | Some(v2::CounterKind::Any) => None,
                    Some(k) => Some(lower_counter_kind(k)?),
                };
                return Ok(StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::PutCounters {
                        selector: Some(obj_filter),
                        players: None,
                        kind: counter_kind,
                        modular_only: false,
                    },
                    condition: None,
                    action: StaticReplacementAction::ModifyAmount {
                        add: Box::new(EngineValueExpr::Literal(RulesInteger::from(i64::from(
                            *add,
                        )))),
                        multiply,
                    },
                });
            }
            let selector =
                lower_permanent_selector(&v2::SubjectRef::All(Box::new(filter.clone())), ctx)?;
            let counter_kind = match kind {
                None | Some(v2::CounterKind::Any) => None,
                Some(k) => {
                    let ek = lower_counter_kind(k)?;
                    if !ek.is_permanent() {
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-counter-rule-nonpermanent",
                        ));
                    }
                    Some(ek)
                }
            };
            let add_u8 = u8::try_from(*add)
                .map_err(|_| LoweringError::Unsupported("v2:replacement-counter-rule-overflow"))?;
            Ok(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::ModifyCounters {
                    selector: Box::new(selector),
                    counter_kind,
                    add: add_u8,
                    multiply,
                    effect_only: *effect_only,
                },
            })
        }
        v2::Replacement::DamageRule(damage_rep) => {
            let rule = lower_damage_replacement_rule(damage_rep, allow_chosen_x, ctx)?;
            Ok(StaticContinuousAbility::DamageRule {
                id: ctx.alloc_static_id(),
                rule,
            })
        }
        v2::Replacement::PlayerRule { player, rule } => {
            lower_player_replacement_static(*player, rule, ctx)
        }
        v2::Replacement::EntersWithCounters {
            subject: Some(subj),
            kind,
            count,
            ..
        } => {
            let ek = lower_counter_kind(kind)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-nonpermanent-counter",
                ));
            }
            let selector = lower_subject_to_permanent_selector(subj, ctx)?;
            let allow_res = ctx.is_spell_body || ctx.in_trigger;
            let rule = build_others_enter_with_counters_rule(selector, ek, count, allow_res, ctx)?;
            Ok(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule,
            })
        }
        v2::Replacement::TokenControllerOverride { from, to } => {
            if *to != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-token-controller-override",
                ));
            }
            let affected = lower_replacement_player_relation(*from)?;
            Ok(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::StealCreatedTokens {
                    affected,
                    token_filter: None,
                },
            })
        }
        v2::Replacement::RedirectDamageToPlayer { from, to, optional } => {
            if *to != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-redirect-damage-to-player",
                ));
            }
            let from_rec = lower_damage_recipient(from, ctx)?;
            Ok(StaticContinuousAbility::DamageRule {
                id: ctx.alloc_static_id(),
                rule: StaticDamageRule::RedirectDamage {
                    source: None,
                    from: from_rec,
                    to: DamageRedirectTarget::Controller,
                    combat_only: false,
                    optional: *optional,
                },
            })
        }
        v2::Replacement::PreventDamageThreshold { max_damage, target } => {
            let max_u8 = u8::try_from(*max_damage).ok().filter(|&v| v > 0).ok_or(
                LoweringError::Unsupported("v2:replacement-prevent-damage-threshold"),
            )?;
            let recipient = lower_damage_recipient(target, ctx)?;
            Ok(StaticContinuousAbility::DamageRule {
                id: ctx.alloc_static_id(),
                rule: StaticDamageRule::ModifyDamage {
                    source: None,
                    source_controller: PlayerRelation::AnyParticipant,
                    recipient,
                    kind: StaticDamageKind::Any,
                    op: StaticDamageOp::PreventAtMost(max_u8),
                },
            })
        }
        v2::Replacement::AddCounterPlusOne {
            filter,
            kind,
            include_player,
        } => {
            if let Some(player) = include_player {
                let players = lower_world_affected_players(*player, ctx)?;
                let obj_filter = if filter.is_empty() {
                    None
                } else {
                    Some(lower_object_filter(filter, ctx)?)
                };
                let counter_kind = match kind {
                    None | Some(v2::CounterKind::Any) => None,
                    Some(k) => Some(lower_counter_kind(k)?),
                };
                return Ok(StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::PutCounters {
                        selector: obj_filter,
                        players: Some(players),
                        kind: counter_kind,
                        modular_only: false,
                    },
                    condition: None,
                    action: StaticReplacementAction::ModifyAmount {
                        add: Box::new(EngineValueExpr::Literal(RulesInteger::from(1))),
                        multiply: 1,
                    },
                });
            }
            let selector =
                lower_permanent_selector(&v2::SubjectRef::All(Box::new(filter.clone())), ctx)?;
            let counter_kind = match kind {
                None | Some(v2::CounterKind::Any) => None,
                Some(k) => {
                    let ek = lower_counter_kind(k)?;
                    if !ek.is_permanent() {
                        return Err(LoweringError::Unsupported(
                            "v2:replacement-counter-rule-nonpermanent",
                        ));
                    }
                    Some(ek)
                }
            };
            Ok(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::ModifyCounters {
                    selector: Box::new(selector),
                    counter_kind,
                    add: 1,
                    multiply: 1,
                    effect_only: false,
                },
            })
        }
        v2::Replacement::SpellOrAbilityLifeGainBecomesLoss => {
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::LifeGain {
                    player: AffectedPlayers::EachPlayer,
                },
                condition: None,
                action: StaticReplacementAction::InvertToLifeLoss {
                    spell_or_ability_controller_only: true,
                },
            })
        }
        v2::Replacement::PermanentTappedManaMultiply { factor } => {
            if *factor <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-permanent-tapped-mana-multiply",
                ));
            }
            Ok(StaticContinuousAbility::ManaReplacement {
                id: ctx.alloc_static_id(),
                rule: Box::new(
                    spellwake_engine::characteristics::ManaProductionReplacement {
                        source_filter: Some(PermanentSelector::default()),
                        player: PlayerRelation::Controller,
                        min_mana: None,
                        tap_only: true,
                        target_object: false,
                        effect: spellwake_engine::characteristics::ManaReplacementEffect::Multiply(
                            *factor,
                        ),
                    },
                ),
            })
        }
        v2::Replacement::ColoredManaOverride { color } => {
            let colors = lower_color_set(*color);
            if colors.len() != 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-colored-mana-override",
                ));
            }
            let mana_type = match *colors.iter().next().unwrap() {
                spellwake_engine::characteristics::Color::White => {
                    spellwake_engine::mana::ManaType::White
                }
                spellwake_engine::characteristics::Color::Blue => {
                    spellwake_engine::mana::ManaType::Blue
                }
                spellwake_engine::characteristics::Color::Black => {
                    spellwake_engine::mana::ManaType::Black
                }
                spellwake_engine::characteristics::Color::Red => {
                    spellwake_engine::mana::ManaType::Red
                }
                spellwake_engine::characteristics::Color::Green => {
                    spellwake_engine::mana::ManaType::Green
                }
            };
            Ok(StaticContinuousAbility::ManaReplacement {
                id: ctx.alloc_static_id(),
                rule: Box::new(
                    spellwake_engine::characteristics::ManaProductionReplacement {
                        source_filter: None,
                        player: PlayerRelation::Controller,
                        min_mana: None,
                        tap_only: false,
                        target_object: false,
                        effect:
                            spellwake_engine::characteristics::ManaReplacementEffect::OverrideType {
                                mana_type,
                                override_amount: false,
                                colored_only: true,
                            },
                    },
                ),
            })
        }
        v2::Replacement::LandTappedManaOverride {
            player,
            filter,
            min_mana,
            produce,
            override_amount,
        } => {
            let selector = if filter.is_empty() {
                PermanentSelector {
                    required_types: BTreeSet::from([CardType::Land]),
                    ..PermanentSelector::default()
                }
            } else {
                lower_permanent_selector(&v2::SubjectRef::All(Box::new(filter.clone())), ctx)?
            };
            let player_rel = match player {
                None => PlayerRelation::AnyParticipant,
                Some(p) => lower_replacement_player_relation(*p)?,
            };
            let effect = match produce {
                v2::ManaSpec::Exact(mc) => {
                    let mana_type = lower_single_mana_type(mc).ok_or(
                        LoweringError::Unsupported("v2:replacement-land-tapped-mana-override"),
                    )?;
                    spellwake_engine::characteristics::ManaReplacementEffect::OverrideType {
                        mana_type,
                        override_amount: *override_amount,
                        colored_only: false,
                    }
                }
                v2::ManaSpec::AnyColor { .. } => {
                    spellwake_engine::characteristics::ManaReplacementEffect::OverrideAnyColor {
                        override_amount: *override_amount,
                    }
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-land-tapped-mana-override",
                    ));
                }
            };
            Ok(StaticContinuousAbility::ManaReplacement {
                id: ctx.alloc_static_id(),
                rule: Box::new(
                    spellwake_engine::characteristics::ManaProductionReplacement {
                        source_filter: Some(selector),
                        player: player_rel,
                        min_mana: *min_mana,
                        tap_only: true,
                        target_object: false,
                        effect,
                    },
                ),
            })
        }
        v2::Replacement::Rule(v2::ReplacementRuleKind::ManaOverride(mc)) => {
            lower_mana_override_static(mc, ctx)
        }
        v2::Replacement::ConniveInstead { filter, instead } => {
            let is_trailing_connive = instead.len() >= 2
                && matches!(
                    instead.last(),
                    Some(v2::Effect::MutateObject {
                        mutation: v2::ObjectMutation::Connive(_),
                        ..
                    })
                );
            if !is_trailing_connive {
                return Err(LoweringError::Unsupported("v2:replacement-connive-instead"));
            }
            let ef = lower_object_filter(filter, ctx)?;
            let mut sub_ctx = LowerCtx::new(ctx.vocab, ctx.face_name, ctx.face_name);
            sub_ctx.in_trigger = true;
            sub_ctx.allow_tabletop_honor_system = ctx.allow_tabletop_honor_system;
            let mut sub_acc = BodyAcc::new();
            crate::v2_lowering::effect::lower_effects_into(
                &instead[..instead.len() - 1],
                &mut sub_acc,
                &mut sub_ctx,
            )?;
            if sub_acc.target_set || sub_acc.instructions.is_empty() {
                return Err(LoweringError::Unsupported("v2:replacement-connive-instead"));
            }
            let body = ExecutableBody::new(BodyTarget::None, sub_acc.instructions);
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::Connive { filter: ef },
                condition: None,
                action: StaticReplacementAction::ReplaceWithBody {
                    optional: false,
                    body: Box::new(body),
                },
            })
        }
        _ => Err(LoweringError::Unsupported(
            "v2:replacement-not-static-ability",
        )),
    }
}

fn lower_damage_replacement_into_program(
    damage_rep: &v2::DamageReplacement,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if let v2::DamageReplacement::UnpreventableBySource(v2::SubjectRef::SelfObject) = damage_rep {
        if condition.is_some() {
            return Err(LoweringError::Unsupported(
                "v2:replacement-conditional-self-unpreventable",
            ));
        }
        program
            .printed_keywords
            .insert(KeywordAbility::DamageCannotBePrevented);
        return Ok(());
    }
    let rule = lower_damage_replacement_rule(damage_rep, false, ctx)?;
    let cond = match condition {
        Some(c) => Some(lower_static_source_condition(c, ctx)?),
        None => None,
    };
    push_static_ability(
        program,
        StaticContinuousAbility::DamageRule {
            id: ctx.alloc_static_id(),
            rule,
        },
        cond,
    )
}

fn lower_damage_replacement_rule(
    damage_rep: &v2::DamageReplacement,
    allow_chosen_x: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticDamageRule> {
    match damage_rep {
        v2::DamageReplacement::ModifyDynamic {
            source,
            target,
            add,
        } => {
            let (src_flt, src_ctrl) = lower_damage_source_filter(source.as_ref(), ctx)?;
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            if let v2::ValueExpr::FreshDieRoll { sides } = *add
                && sides >= 2
                && let Some(nz) = std::num::NonZeroU8::new(sides)
            {
                return Ok(StaticDamageRule::ModifyDamage {
                    source: src_flt,
                    source_controller: src_ctrl,
                    recipient,
                    kind: StaticDamageKind::Any,
                    op: StaticDamageOp::AddDieRoll { sides: nz },
                });
            }
            let expr = lower_value_expr(add, ctx)?;
            if !expr.is_world_evaluable() && !(allow_chosen_x && expr.is_entry_world_evaluable()) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-damage-dynamic-nonworld",
                ));
            }
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient,
                kind: StaticDamageKind::Any,
                op: StaticDamageOp::AddExpr(Box::new(expr)),
            })
        }
        v2::DamageReplacement::ModifyNoncombat {
            source,
            target,
            add,
        } => {
            let (src_flt, src_ctrl) = lower_damage_source_filter(source.as_ref(), ctx)?;
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            let op = if let Some(n) = lower_value_const(add) {
                if n <= 0 {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-damage-noncombat-nonpositive",
                    ));
                }
                let n_u8 = u8::try_from(n).map_err(|_| {
                    LoweringError::Unsupported("v2:replacement-damage-noncombat-overflow")
                })?;
                StaticDamageOp::Add(n_u8)
            } else {
                let expr = lower_value_expr(add, ctx)?;
                if !expr.is_world_evaluable()
                    && !(allow_chosen_x && expr.is_entry_world_evaluable())
                {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-damage-noncombat-nonworld",
                    ));
                }
                StaticDamageOp::AddExpr(Box::new(expr))
            };
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient,
                kind: StaticDamageKind::NoncombatOnly,
                op,
            })
        }
        v2::DamageReplacement::Cap {
            source,
            target,
            threshold,
            capped_to,
        } => {
            let is_fixed_set = *threshold == 1 && *capped_to > 1;
            if *capped_to < 0
                || (!is_fixed_set && *threshold != *capped_to && *threshold != *capped_to + 1)
            {
                return Err(LoweringError::Unsupported("v2:replacement-damage-cap"));
            }
            let cap_u8 = u8::try_from(*capped_to)
                .map_err(|_| LoweringError::Unsupported("v2:replacement-damage-cap-overflow"))?;
            let (src_flt, src_ctrl) = lower_damage_source_filter(source.as_ref(), ctx)?;
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient,
                kind: StaticDamageKind::Any,
                op: if is_fixed_set {
                    StaticDamageOp::SetTo(cap_u8)
                } else {
                    StaticDamageOp::CapAt(cap_u8)
                },
            })
        }
        v2::DamageReplacement::UnpreventableBySource(subj) => match subj {
            v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) if f.is_empty() => {
                Ok(StaticDamageRule::DamageCannotBePrevented)
            }
            _ => Err(LoweringError::Unsupported(
                "v2:replacement-damage-unpreventable-source",
            )),
        },
        v2::DamageReplacement::PreventAll { target } => {
            let recipient = lower_damage_recipient(target, ctx)?;
            Ok(StaticDamageRule::ModifyDamage {
                source: None,
                source_controller: PlayerRelation::AnyParticipant,
                recipient,
                kind: StaticDamageKind::Any,
                op: StaticDamageOp::PreventAll,
            })
        }
        v2::DamageReplacement::PreventWithRider {
            target,
            condition,
            rider,
        } => {
            let recipient = lower_damage_recipient(target, ctx)?;
            let prev_self = ctx.self_antecedent;
            if matches!(target, v2::SubjectRef::SelfObject) {
                ctx.self_antecedent = true;
            }
            let res = (|| -> LowerResult<StaticDamageRule> {
                // Dedicated self-incoming +1/+1 counter removal prevention rules
                // (e.g. Phantom Nishoba, Oathsworn Knight, Protean Hydra).
                if matches!(target, v2::SubjectRef::SelfObject)
                    && let [
                        v2::Effect::MutateObject {
                            subject: rider_subj,
                            mutation:
                                v2::ObjectMutation::RemoveCounters {
                                    kind: v2::CounterKind::PlusOnePlusOne,
                                    count: Some(count_expr),
                                    all: false,
                                },
                            duration: v2::Duration::Instant | v2::Duration::Permanent,
                        },
                    ] = rider.as_slice()
                    && is_recipient_counter_subject(rider_subj, target)
                {
                    let is_remove_one = lower_value_const(count_expr) == Some(1);
                    let is_remove_n = matches!(
                        count_expr,
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::ThatMany
                                | v2::PriorActionKind::DamagePreventedThisWay
                        )
                    );
                    let is_has_plus_one_cond = matches!(
                        condition.as_ref(),
                        Some(v2::ConditionExpr::Compare {
                            lhs,
                            op: spellwake_oracle_compiler::ast::CompareOp::Ge,
                            rhs,
                        }) if matches!(
                            lhs.as_ref(),
                            v2::ValueExpr::CounterCount {
                                subject: cond_subj,
                                kind: v2::CounterKind::PlusOnePlusOne,
                            } if is_recipient_counter_subject(cond_subj.as_ref(), target)
                        ) && lower_value_const(rhs.as_ref()) == Some(1)
                    );
                    if is_remove_one && condition.is_none() {
                        return Ok(StaticDamageRule::PreventIncomingRemovePlusOne);
                    }
                    if is_remove_one && is_has_plus_one_cond {
                        return Ok(StaticDamageRule::PreventIncomingRemovePlusOneIfCounter);
                    }
                    if is_remove_n && condition.is_none() {
                        return Ok(StaticDamageRule::PreventIncomingRemoveNPlusOne);
                    }
                    let use_attempted = matches!(
                        count_expr,
                        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany)
                    );
                    if is_remove_n && let Some(cond) = condition {
                        let sc = lower_static_source_condition(cond, ctx)?;
                        return Ok(StaticDamageRule::ConditionalModifyDamage {
                            condition: Box::new(sc),
                            source: None,
                            source_controller: PlayerRelation::AnyParticipant,
                            recipient,
                            kind: StaticDamageKind::Any,
                            op: StaticDamageOp::PreventAndFollowup {
                                mode: DamagePreventMode::All,
                                followup: DamagePreventFollowup::RemoveCountersFromSource {
                                    kind: EngineCounterKind::PlusOne,
                                    per_prevented: true,
                                    use_attempted,
                                },
                            },
                        });
                    }
                }

                // Counter-addition prevention followup on a permanent recipient
                // (e.g. "If damage would be dealt to ~, prevent that damage and put that many +1/+1 counters on it").
                if !matches!(target, v2::SubjectRef::Player(_))
                    && let [
                        v2::Effect::MutateObject {
                            subject: rider_subj,
                            mutation:
                                v2::ObjectMutation::PutCounters {
                                    kind: ck,
                                    count:
                                        v2::ValueExpr::PriorActionCount(
                                            prior_kind @ (v2::PriorActionKind::ThatMany
                                            | v2::PriorActionKind::DamagePreventedThisWay),
                                        ),
                                },
                            duration: v2::Duration::Instant | v2::Duration::Permanent,
                        },
                    ] = rider.as_slice()
                    && is_recipient_counter_subject(rider_subj, target)
                {
                    let ek = lower_counter_kind(ck)?;
                    if ek.is_permanent() {
                        let op = StaticDamageOp::PreventAndFollowup {
                            mode: DamagePreventMode::All,
                            followup: DamagePreventFollowup::PutCountersOnRecipient {
                                kind: ek,
                                per_prevented: true,
                                use_attempted: matches!(prior_kind, v2::PriorActionKind::ThatMany),
                            },
                        };
                        return if let Some(cond) = condition {
                            let sc = lower_static_source_condition(cond, ctx)?;
                            Ok(StaticDamageRule::ConditionalModifyDamage {
                                condition: Box::new(sc),
                                source: None,
                                source_controller: PlayerRelation::AnyParticipant,
                                recipient,
                                kind: StaticDamageKind::Any,
                                op,
                            })
                        } else {
                            Ok(StaticDamageRule::ModifyDamage {
                                source: None,
                                source_controller: PlayerRelation::AnyParticipant,
                                recipient,
                                kind: StaticDamageKind::Any,
                                op,
                            })
                        };
                    }
                }

                // Reflexive trigger when damage is prevented (e.g. Phyrexian Vindicator):
                // emit `EmitReflexiveTrigger` inside `PreventAndFollowup::InlineBody`, which
                // forwards the prevented damage amount as `chosen_x` on the reflexive trigger.
                if let [
                    v2::Effect::DelayedTrigger {
                        trigger: v2::DelayedTriggerKind::WhenDamagePrevented,
                        body: refl_effects,
                    },
                ] = rider.as_slice()
                {
                    let mut rewritten = refl_effects.clone();
                    rewrite_prevented_damage_count_to_x(&mut rewritten);
                    let prev_in_trigger = ctx.in_trigger;
                    let prev_trigger_has_obj = ctx.trigger_has_object_subject;
                    ctx.in_trigger = true;
                    ctx.trigger_has_object_subject = false;
                    let trig_res = lower_effect_body(&rewritten, ctx);
                    ctx.in_trigger = prev_in_trigger;
                    ctx.trigger_has_object_subject = prev_trigger_has_obj;
                    let trig_body = trig_res?;
                    let inline_body = ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::EmitReflexiveTrigger {
                            body: Box::new(trig_body),
                        }],
                    );
                    let op = StaticDamageOp::PreventAndFollowup {
                        mode: DamagePreventMode::All,
                        followup: DamagePreventFollowup::InlineBody(Box::new(inline_body)),
                    };
                    return if let Some(cond) = condition {
                        let sc = lower_static_source_condition(cond, ctx)?;
                        Ok(StaticDamageRule::ConditionalModifyDamage {
                            condition: Box::new(sc),
                            source: None,
                            source_controller: PlayerRelation::AnyParticipant,
                            recipient,
                            kind: StaticDamageKind::Any,
                            op,
                        })
                    } else {
                        Ok(StaticDamageRule::ModifyDamage {
                            source: None,
                            source_controller: PlayerRelation::AnyParticipant,
                            recipient,
                            kind: StaticDamageKind::Any,
                            op,
                        })
                    };
                }

                let folded_rider: Vec<v2::Effect> = rider
                    .iter()
                    .flat_map(|eff| {
                        if let v2::Effect::ForEach {
                            over:
                                v2::ForEachDomain::Count(expr)
                                | v2::ForEachDomain::EachUnitOfValue(expr),
                            body: loop_body,
                        } = eff
                            && matches!(
                                expr,
                                v2::ValueExpr::PriorActionCount(
                                    v2::PriorActionKind::DamagePreventedThisWay
                                )
                            )
                            && let [
                                v2::Effect::ZoneOp {
                                    actor,
                                    op,
                                    subject,
                                    from,
                                    to,
                                    modifiers,
                                    except,
                                    count,
                                },
                            ] = loop_body.as_slice()
                            && count
                                .as_ref()
                                .is_none_or(|cs| lower_value_const(&cs.count) == Some(1))
                        {
                            let scaled_cs = match count {
                                Some(cs) => {
                                    let mut cloned = cs.clone();
                                    cloned.count = expr.clone();
                                    cloned
                                }
                                None => v2::CountSpec {
                                    count: expr.clone(),
                                    up_to: false,
                                    any_number: false,
                                },
                            };
                            return vec![v2::Effect::ZoneOp {
                                actor: *actor,
                                op: op.clone(),
                                subject: subject.clone(),
                                from: from.clone(),
                                to: to.clone(),
                                modifiers: modifiers.clone(),
                                except: except.clone(),
                                count: Some(scaled_cs),
                            }];
                        }
                        if let v2::Effect::DelayedTrigger {
                            trigger:
                                trigger @ v2::DelayedTriggerKind::WhenCounterRemovedThisWay { .. },
                            body: refl_effects,
                        } = eff
                        {
                            let mut rewritten = refl_effects.clone();
                            rewrite_prevented_damage_count_to_x(&mut rewritten);
                            return vec![v2::Effect::DelayedTrigger {
                                trigger: trigger.clone(),
                                body: rewritten,
                            }];
                        }
                        vec![eff.clone()]
                    })
                    .collect();
                let prev_in_trigger = ctx.in_trigger;
                let prev_trigger_has_obj = ctx.trigger_has_object_subject;
                let prev_dmg_event = ctx.trigger_damage_event;
                ctx.in_trigger = true;
                ctx.trigger_damage_event = Some(EventValueKind::DamageAttemptedThisWay);
                if matches!(target, v2::SubjectRef::SelfObject) {
                    ctx.trigger_has_object_subject = false;
                }
                let body_res = lower_effect_body(&folded_rider, ctx);
                ctx.in_trigger = prev_in_trigger;
                ctx.trigger_has_object_subject = prev_trigger_has_obj;
                ctx.trigger_damage_event = prev_dmg_event;
                let mut body = body_res?;
                normalize_inline_replacement_body(&mut body);
                if body.target != BodyTarget::None {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-prevent-rider-targeted",
                    ));
                }
                if !is_supported_inline_replacement_body_with(&body, true) {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-prevent-rider-body",
                    ));
                }
                let op = StaticDamageOp::PreventAndFollowup {
                    mode: DamagePreventMode::All,
                    followup: DamagePreventFollowup::InlineBody(Box::new(body)),
                };
                if let Some(cond) = condition {
                    let sc = lower_static_source_condition(cond, ctx)?;
                    Ok(StaticDamageRule::ConditionalModifyDamage {
                        condition: Box::new(sc),
                        source: None,
                        source_controller: PlayerRelation::AnyParticipant,
                        recipient,
                        kind: StaticDamageKind::Any,
                        op,
                    })
                } else {
                    Ok(StaticDamageRule::ModifyDamage {
                        source: None,
                        source_controller: PlayerRelation::AnyParticipant,
                        recipient,
                        kind: StaticDamageKind::Any,
                        op,
                    })
                }
            })();
            ctx.self_antecedent = prev_self;
            res
        }
        v2::DamageReplacement::PreventAllBut {
            source,
            target,
            remaining,
        } => {
            let (src_flt, src_ctrl) = lower_damage_source_filter(source.as_ref(), ctx)?;
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            let op = if *remaining == 0 {
                StaticDamageOp::PreventAll
            } else {
                let rem_u8 = u8::try_from(*remaining).map_err(|_| {
                    LoweringError::Unsupported("v2:replacement-damage-prevent-all-but")
                })?;
                StaticDamageOp::PreventAllBut(rem_u8)
            };
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient,
                kind: StaticDamageKind::Any,
                op,
            })
        }
        v2::DamageReplacement::PreventFixed {
            source,
            target,
            amount,
        } => {
            let (src_flt, src_ctrl) = lower_damage_source_filter(source.as_ref(), ctx)?;
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            let op = if let v2::ValueExpr::Div {
                expr,
                denom: 2,
                rounding,
            } = amount
                && matches!(
                    expr.as_ref(),
                    v2::ValueExpr::PriorActionCount(
                        v2::PriorActionKind::ThatMany | v2::PriorActionKind::DealtDamageThisWay
                    )
                ) {
                StaticDamageOp::PreventHalf {
                    round_up: *rounding == spellwake_oracle_compiler::ast::Rounding::Up,
                }
            } else if let Some(n) = lower_value_const(amount) {
                if n <= 0 {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-prevent-fixed-nonpositive",
                    ));
                }
                let n_u8 = u8::try_from(n).map_err(|_| {
                    LoweringError::Unsupported("v2:replacement-prevent-fixed-overflow")
                })?;
                StaticDamageOp::PreventUpTo(n_u8)
            } else {
                let expr = lower_value_expr(amount, ctx)?;
                if !expr.is_world_evaluable() {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-prevent-fixed-nonworld",
                    ));
                }
                StaticDamageOp::PreventUpToExpr(Box::new(expr))
            };
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient,
                kind: StaticDamageKind::Any,
                op,
            })
        }
        v2::DamageReplacement::RedirectAll { from, to } => {
            let from_rec = lower_damage_recipient(from, ctx)?;
            let to_tgt = lower_damage_redirect_target(to, ctx)?;
            Ok(StaticDamageRule::RedirectDamage {
                source: None,
                from: from_rec,
                to: to_tgt,
                combat_only: false,
                optional: false,
            })
        }
        v2::DamageReplacement::DoubleCombatToPlayer { source, target } => {
            let (src_flt, src_ctrl) = match source {
                None => (
                    Some(ObjectFilter::Clause(ObjectClause {
                        source_relation: SourceRelation::SelfObject,
                        ..ObjectClause::any()
                    })),
                    PlayerRelation::AnyParticipant,
                ),
                Some(f) if is_bare_named_self_damage_source(f) => (
                    Some(ObjectFilter::Clause(ObjectClause {
                        source_relation: SourceRelation::SelfObject,
                        ..ObjectClause::any()
                    })),
                    PlayerRelation::AnyParticipant,
                ),
                Some(f) if is_attached_to_self_damage_source(f) => {
                    let mut clause = ObjectClause {
                        source_relation: SourceRelation::AttachedToSelf,
                        ..ObjectClause::any()
                    };
                    if (f.any_types.0 & AstCardTypeMask::CREATURE.0) != 0
                        || (f.all_types.0 & AstCardTypeMask::CREATURE.0) != 0
                    {
                        clause.any_types = EngineCardTypeMask::CREATURE;
                    }
                    (
                        Some(ObjectFilter::Clause(clause)),
                        PlayerRelation::AnyParticipant,
                    )
                }
                Some(f) => lower_damage_source_filter(Some(f), ctx)?,
            };
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient,
                kind: StaticDamageKind::CombatOnly,
                op: StaticDamageOp::Multiply(2),
            })
        }
        v2::DamageReplacement::PreventSourceWithRider {
            source,
            target,
            combat_only,
            rider,
        } => {
            if *combat_only
                && source.is_empty()
                && matches!(target, Some(v2::SubjectRef::SelfObject))
                && is_exile_that_many_top_library_rider(rider)
            {
                return Ok(StaticDamageRule::PreventIncomingCombatAndExile);
            }
            let is_bare_self_source = is_bare_named_self_damage_source(source);
            let (src_flt, src_ctrl) = if is_bare_self_source {
                (
                    Some(ObjectFilter::self_object()),
                    PlayerRelation::AnyParticipant,
                )
            } else if is_attached_to_self_damage_source(source) {
                let mut clause = ObjectClause {
                    source_relation: SourceRelation::AttachedToSelf,
                    ..ObjectClause::any()
                };
                if (source.any_types.0 & AstCardTypeMask::CREATURE.0) != 0
                    || (source.all_types.0 & AstCardTypeMask::CREATURE.0) != 0
                {
                    clause.any_types = EngineCardTypeMask::CREATURE;
                }
                (
                    Some(ObjectFilter::Clause(clause)),
                    PlayerRelation::AnyParticipant,
                )
            } else {
                lower_damage_source_filter(Some(source), ctx)?
            };
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            let rewritten_rider: Vec<v2::Effect> = if is_bare_self_source {
                rider
                    .iter()
                    .map(|eff| {
                        let mut cloned = eff.clone();
                        rewrite_its_controller_to_you_in_effect(&mut cloned);
                        cloned
                    })
                    .collect()
            } else {
                rider.clone()
            };
            let prev_in_trigger = ctx.in_trigger;
            let prev_trigger_has_participant = ctx.trigger_has_participant;
            let prev_trigger_has_obj = ctx.trigger_has_object_subject;
            let prev_self_antecedent = ctx.self_antecedent;
            let prev_dmg_event = ctx.trigger_damage_event;
            if is_bare_self_source {
                ctx.self_antecedent = true;
                ctx.trigger_has_object_subject = false;
            } else {
                ctx.trigger_has_object_subject = true;
            }
            ctx.in_trigger = true;
            ctx.trigger_damage_event = Some(EventValueKind::DamageAttemptedThisWay);
            if matches!(target, Some(v2::SubjectRef::Player(_))) {
                ctx.trigger_has_participant = true;
            }
            let prev_damage_event = ctx.trigger_damage_event;
            if is_bare_self_source {
                ctx.trigger_damage_event = Some(EventValueKind::DamagePreventedThisWay);
            }
            let body_res = lower_effect_body(&rewritten_rider, ctx);
            ctx.trigger_damage_event = prev_damage_event;
            ctx.in_trigger = prev_in_trigger;
            ctx.trigger_has_participant = prev_trigger_has_participant;
            ctx.trigger_has_object_subject = prev_trigger_has_obj;
            ctx.self_antecedent = prev_self_antecedent;
            ctx.trigger_damage_event = prev_dmg_event;
            let mut body = body_res?;
            normalize_inline_replacement_body(&mut body);
            if body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-prevent-rider-targeted",
                ));
            }
            if !is_supported_inline_replacement_body_with(&body, true) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-prevent-rider-body",
                ));
            }
            let kind = if *combat_only {
                StaticDamageKind::CombatOnly
            } else {
                StaticDamageKind::Any
            };
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient,
                kind,
                op: StaticDamageOp::PreventAndFollowup {
                    mode: DamagePreventMode::All,
                    followup: DamagePreventFollowup::InlineBody(Box::new(body)),
                },
            })
        }
        v2::DamageReplacement::PreventCombatFixed {
            source,
            target,
            amount,
        } => {
            let (src_flt, src_ctrl) = lower_damage_source_filter(source.as_ref(), ctx)?;
            let recipient = match target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            let op = if let Some(n) = lower_value_const(amount) {
                if n <= 0 {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-prevent-fixed-nonpositive",
                    ));
                }
                let n_u8 = u8::try_from(n).map_err(|_| {
                    LoweringError::Unsupported("v2:replacement-prevent-fixed-overflow")
                })?;
                StaticDamageOp::PreventUpTo(n_u8)
            } else {
                let expr = lower_value_expr(amount, ctx)?;
                if !expr.is_world_evaluable() {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-prevent-fixed-nonworld",
                    ));
                }
                StaticDamageOp::PreventUpToExpr(Box::new(expr))
            };
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient,
                kind: StaticDamageKind::CombatOnly,
                op,
            })
        }
        v2::DamageReplacement::RedirectNext { .. } => Err(LoweringError::Unsupported(
            "v2:replacement-redirect-next-static",
        )),
        v2::DamageReplacement::ReplaceNext { .. } => Err(LoweringError::Unsupported(
            "v2:replacement-damage-replace-next",
        )),
        v2::DamageReplacement::RemoveCountersInsteadOrSacrifice { kind } => {
            let engine_kind = lower_counter_kind(kind)?;
            if !engine_kind.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-damage-remove-counters-instead-or-sacrifice",
                ));
            }
            let dmg_expr = EngineValueExpr::EventValue(EventValueKind::DamagePreventedThisWay);
            let enough_counters = EngineConditionExpr::Resolution(Box::new(ResolutionCondition {
                left: EngineValueExpr::CounterCount {
                    subject: spellwake_engine::program::CounterSubjectRef::AbilitySource,
                    kind: Some(engine_kind),
                },
                comparison: Comparison::GreaterOrEqual,
                right: dmg_expr.clone(),
            }));
            let remove_ins = Instruction::MutateObject(Box::new(
                spellwake_engine::toolbox::MutateObjectSpec::all(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                    spellwake_engine::toolbox::ObjectMutation::Counters(
                        spellwake_engine::toolbox::CounterOp::Remove {
                            kind: Some(engine_kind),
                            amount: dmg_expr,
                        },
                    ),
                ),
            ));
            let sac_ins =
                Instruction::ZoneOp(Box::new(spellwake_engine::toolbox::ZoneOpSpec::simple(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                    spellwake_engine::toolbox::ZoneSelection::All,
                    EngineZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Sacrifice,
                    },
                )));
            let body = ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::BranchCondition {
                        condition: Box::new(enough_counters),
                        destination: 3,
                    },
                    remove_ins,
                    Instruction::Jump { destination: 4 },
                    sac_ins,
                ],
            );
            Ok(StaticDamageRule::ModifyDamage {
                source: None,
                source_controller: PlayerRelation::AnyParticipant,
                recipient: StaticDamageRecipient::SelfObject,
                kind: StaticDamageKind::Any,
                op: StaticDamageOp::ReplaceWithBody(Box::new(body)),
            })
        }
        v2::DamageReplacement::FloorNoncombatDamageToSelfPower { source } => {
            let mut src_for_damage = source.clone();
            if src_for_damage.any_types.is_empty() && src_for_damage.all_types.is_empty() {
                src_for_damage.any_permanent = false;
            }
            let (src_flt, src_ctrl) = lower_damage_source_filter(Some(&src_for_damage), ctx)?;
            Ok(StaticDamageRule::ModifyDamage {
                source: src_flt,
                source_controller: src_ctrl,
                recipient: StaticDamageRecipient::Opponents,
                kind: StaticDamageKind::NoncombatOnly,
                op: StaticDamageOp::FloorToExpr(Box::new(EngineValueExpr::ObjectStat {
                    subject: spellwake_engine::program::ValueObjectRef::AbilitySource,
                    stat: spellwake_engine::program::ObjectStatKind::Power,
                })),
            })
        }
    }
}

fn lower_player_replacement_static(
    player: v2::PlayerRef,
    rule: &v2::PlayerReplacementKind,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticContinuousAbility> {
    match rule {
        v2::PlayerReplacementKind::SkipStep { step, optional } => {
            if *optional {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-optional-skip-step",
                ));
            }
            let rel = lower_replacement_player_relation(player)?;
            let engine_step = lower_step(*step)?;
            Ok(StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::SkipStep {
                    player: rel,
                    step: engine_step,
                },
            })
        }
        v2::PlayerReplacementKind::SkipExtraTurn => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::ExtraTurn { player: affected },
                condition: None,
                action: StaticReplacementAction::Skip,
            })
        }
        v2::PlayerReplacementKind::LoseLifeMultiply {
            factor,
            during_your_turn,
        } => {
            if *factor <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-lose-life-multiply-noop",
                ));
            }
            let affected = lower_world_affected_players(player, ctx)?;
            let condition = if *during_your_turn {
                Some(Box::new(
                    spellwake_engine::toolbox::ConditionExpr::controllers_turn(),
                ))
            } else {
                None
            };
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::LifeLoss { player: affected },
                condition,
                action: StaticReplacementAction::ModifyAmount {
                    add: Box::new(EngineValueExpr::Literal(RulesInteger::from(0))),
                    multiply: *factor,
                },
            })
        }
        v2::PlayerReplacementKind::ModifyLifeGain { add, factor } => {
            if *add < 0 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-life-gain-negative-add",
                ));
            }
            let add_u8 = u8::try_from(*add)
                .map_err(|_| LoweringError::Unsupported("v2:replacement-life-gain-overflow"))?;
            let multiply = if *factor == 0 && add_u8 > 0 {
                1
            } else {
                *factor
            };
            if add_u8 == 0 && multiply == 1 {
                return Err(LoweringError::Unsupported("v2:replacement-life-gain-noop"));
            }
            if let Ok(rel) = lower_replacement_player_relation(player) {
                Ok(StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::ModifyLifeGain {
                        player: rel,
                        add: add_u8,
                        multiply,
                        lose_instead: false,
                    },
                })
            } else {
                let affected = lower_world_affected_players(player, ctx)?;
                let action = if add_u8 == 0 && multiply == 0 {
                    StaticReplacementAction::Skip
                } else {
                    StaticReplacementAction::ModifyAmount {
                        add: Box::new(EngineValueExpr::Literal(RulesInteger::from(i64::from(
                            add_u8,
                        )))),
                        multiply,
                    }
                };
                Ok(StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::LifeGain { player: affected },
                    condition: None,
                    action,
                })
            }
        }
        v2::PlayerReplacementKind::MultiplyMill { factor } => {
            if *factor <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-multiply-mill-noop",
                ));
            }
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::Mill { player: affected },
                condition: None,
                action: StaticReplacementAction::ModifyAmount {
                    add: Box::new(EngineValueExpr::Literal(RulesInteger::from(0))),
                    multiply: *factor,
                },
            })
        }
        v2::PlayerReplacementKind::SkipDraw => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::Draw { player: affected },
                condition: None,
                action: StaticReplacementAction::Skip,
            })
        }
        v2::PlayerReplacementKind::DrawMultiply {
            factor,
            except_first_draw_step,
        } => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-draw-multiply-player",
                ));
            }
            if *factor <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-draw-multiply-noop",
                ));
            }
            Ok(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::ModifyDraw {
                    add: 0,
                    multiply: *factor,
                    skip_first_draw_step: *except_first_draw_step,
                    require_empty_hand: false,
                },
            })
        }
        v2::PlayerReplacementKind::SplitOpponentsMultipleDraw => match player {
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                Ok(StaticContinuousAbility::DrawRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDrawRule::SplitOpponentsMultipleDraw,
                })
            }
            _ => Err(LoweringError::Unsupported(
                "v2:replacement-split-draw-player",
            )),
        },
        v2::PlayerReplacementKind::ExileDrawnCardsFaceUp => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::ExileDrawn {
                    player: affected,
                    from_opponent_library: false,
                    face_down: false,
                },
            })
        }
        v2::PlayerReplacementKind::DrawExceptFirstInstead { instead } => {
            let affected = lower_world_affected_players(player, ctx)?;
            let (optional, body_slice): (bool, &[v2::Effect]) = match instead.as_slice() {
                [v2::Effect::Optional { body, .. }] => (true, body.as_slice()),
                slice => (false, slice),
            };
            let prev_last_player = ctx
                .last_player_target
                .replace(ResolvingPlayer::UniqueRelatedPlayer);
            let body_res = lower_effect_body(body_slice, ctx);
            ctx.last_player_target = prev_last_player;
            let mut exec_body = body_res?;
            normalize_inline_replacement_body(&mut exec_body);
            if exec_body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-targeted-instead-body",
                ));
            }
            if !is_supported_inline_replacement_body(&exec_body) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-instead-body-unsupported",
                ));
            }
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::DrawFiltered {
                    player: affected,
                    except_first_in_draw_step: true,
                    only_first_each_turn: false,
                    only_on_opponent_turn: false,
                },
                condition: None,
                action: StaticReplacementAction::ReplaceWithBody {
                    optional,
                    body: Box::new(exec_body),
                },
            })
        }
        v2::PlayerReplacementKind::TapLandManaMultiply { basic_only, factor } => {
            if *factor <= 1 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-tap-land-mana-multiply",
                ));
            }
            let controller = lower_player_ref_to_controller_selector(player)?;
            let mut selector = PermanentSelector {
                controller,
                required_types: BTreeSet::from([CardType::Land]),
                ..PermanentSelector::default()
            };
            if *basic_only {
                selector.required_supertypes.insert(Supertype::Basic);
            }
            let player_rel = lower_replacement_player_relation(player)?;
            Ok(StaticContinuousAbility::ManaReplacement {
                id: ctx.alloc_static_id(),
                rule: Box::new(
                    spellwake_engine::characteristics::ManaProductionReplacement {
                        source_filter: Some(selector),
                        player: player_rel,
                        min_mana: None,
                        tap_only: true,
                        target_object: false,
                        effect: spellwake_engine::characteristics::ManaReplacementEffect::Multiply(
                            *factor,
                        ),
                    },
                ),
            })
        }
        v2::PlayerReplacementKind::RollDicePlusOneIgnoreLowest => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::RollDice {
                    player: affected,
                    planar: false,
                    sides: None,
                },
                condition: None,
                action: StaticReplacementAction::RollExtraDieIgnoreLowest,
            })
        }
        v2::PlayerReplacementKind::LoseGameInstead(instead) => {
            let affected = lower_world_affected_players(player, ctx)?;
            let prev_last_player = ctx
                .last_player_target
                .replace(ResolvingPlayer::UniqueRelatedPlayer);
            let body_res = lower_effect_body(instead, ctx);
            ctx.last_player_target = prev_last_player;
            let mut exec_body = body_res?;
            normalize_inline_replacement_body(&mut exec_body);
            if exec_body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-targeted-instead-body",
                ));
            }
            if !is_supported_inline_replacement_body(&exec_body) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-instead-body-unsupported",
                ));
            }
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::LoseGame { player: affected },
                condition: None,
                action: StaticReplacementAction::ReplaceWithBody {
                    optional: false,
                    body: Box::new(exec_body),
                },
            })
        }
        v2::PlayerReplacementKind::FlipTwoCoinsIgnoreOne => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::FlipCoin { player: affected },
                condition: None,
                action: StaticReplacementAction::FlipTwoCoinsIgnoreOne,
            })
        }
        v2::PlayerReplacementKind::FirstCoinFlipHeads { win_flips } => {
            if !*win_flips {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-first-coin-flip-heads",
                ));
            }
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::FlipCoin { player: affected },
                condition: None,
                action: StaticReplacementAction::ForceCoinFlipWin {
                    first_each_turn: true,
                },
            })
        }
        v2::PlayerReplacementKind::DrawFromExiledPile => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::DrawFromExiledPile { player: affected },
            })
        }
        v2::PlayerReplacementKind::LearnInstead(instead) => {
            let affected = lower_world_affected_players(player, ctx)?;
            let (optional, body_slice): (bool, &[v2::Effect]) = match instead.as_slice() {
                [v2::Effect::Optional { body, .. }] => (true, body.as_slice()),
                slice => (false, slice),
            };
            let prev_last_player = ctx
                .last_player_target
                .replace(ResolvingPlayer::UniqueRelatedPlayer);
            let body_res = lower_effect_body(body_slice, ctx);
            ctx.last_player_target = prev_last_player;
            let mut exec_body = body_res?;
            normalize_inline_replacement_body(&mut exec_body);
            if exec_body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-targeted-instead-body",
                ));
            }
            if !is_supported_inline_replacement_body(&exec_body) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-instead-body-unsupported",
                ));
            }
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::Learn { player: affected },
                condition: None,
                action: StaticReplacementAction::ReplaceWithBody {
                    optional,
                    body: Box::new(exec_body),
                },
            })
        }
        v2::PlayerReplacementKind::RollDiceIgnoreOne { planar } => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::RollDice {
                    player: affected,
                    planar: *planar,
                    sides: None,
                },
                condition: None,
                action: StaticReplacementAction::RollExtraDieIgnoreChosen,
            })
        }
        v2::PlayerReplacementKind::SearchLibraryExileInstead {
            play_while_exiled,
            spend_as_any_color,
        } => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::SearchLibrary { player: affected },
                condition: None,
                action: StaticReplacementAction::ExileSearchedCards {
                    play_while_exiled: *play_while_exiled,
                    spend_as_any_color: *spend_as_any_color,
                },
            })
        }
        v2::PlayerReplacementKind::PayLifeExileTopInstead => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::PayLife { player: affected },
                condition: None,
                action: StaticReplacementAction::ExileTopInstead,
            })
        }
        v2::PlayerReplacementKind::SearchTopNInstead(count) => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::SearchLibrary { player: affected },
                condition: None,
                action: StaticReplacementAction::SearchTopN(*count),
            })
        }
        v2::PlayerReplacementKind::SkipDrawStepWithRider(rider) => {
            let affected = lower_world_affected_players(player, ctx)?;
            let mut exec_body = lower_effect_body(rider, ctx)?;
            normalize_inline_replacement_body(&mut exec_body);
            if exec_body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-skip-draw-step-with-rider",
                ));
            }
            let step_owner = match player {
                v2::PlayerRef::You => Some(ResolvingPlayer::Controller),
                _ => Some(ResolvingPlayer::UniqueRelatedPlayer),
            };
            let cond = spellwake_engine::toolbox::ConditionExpr::Compare {
                left: Box::new(spellwake_engine::program::ValueExpr::PlayerStat(
                    spellwake_engine::program::PlayerStatExpr::IsInStep {
                        step: spellwake_engine::turn::Step::Draw,
                        player: step_owner,
                    },
                )),
                op: spellwake_engine::program::Comparison::GreaterOrEqual,
                right: Box::new(spellwake_engine::program::ValueExpr::literal(1)),
            };
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::Draw { player: affected },
                condition: Some(Box::new(cond)),
                action: StaticReplacementAction::ReplaceWithBody {
                    optional: true,
                    body: Box::new(exec_body),
                },
            })
        }
        v2::PlayerReplacementKind::MaySkipTurnIf { condition, rider } => {
            let affected = lower_world_affected_players(player, ctx)?;
            let cond = lower_static_source_condition(condition, ctx)?;
            let mut exec_body = lower_effect_body(rider, ctx)?;
            normalize_inline_replacement_body(&mut exec_body);
            if exec_body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-may-skip-turn-if",
                ));
            }
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::BeginTurn { player: affected },
                condition: Some(Box::new(cond)),
                action: StaticReplacementAction::ReplaceWithBody {
                    optional: true,
                    body: Box::new(exec_body),
                },
            })
        }
        v2::PlayerReplacementKind::LifeToZeroInstead(instead) => {
            let affected = lower_world_affected_players(player, ctx)?;
            let (optional, body_slice): (bool, &[v2::Effect]) = match instead.as_slice() {
                [v2::Effect::Optional { body, .. }] => (true, body.as_slice()),
                slice => (false, slice),
            };
            let prev_last_player = ctx
                .last_player_target
                .replace(ResolvingPlayer::UniqueRelatedPlayer);
            let body_res = lower_effect_body(body_slice, ctx);
            ctx.last_player_target = prev_last_player;
            let mut exec_body = body_res?;
            normalize_inline_replacement_body(&mut exec_body);
            if exec_body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-targeted-instead-body",
                ));
            }
            if !is_supported_inline_replacement_body(&exec_body) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-instead-body-unsupported",
                ));
            }
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::LifeToZeroOrLess { player: affected },
                condition: None,
                action: StaticReplacementAction::ReplaceWithBody {
                    optional,
                    body: Box::new(exec_body),
                },
            })
        }
        v2::PlayerReplacementKind::DiscardToLibraryTopOptional => Err(LoweringError::Unsupported(
            "v2:replacement-discard-to-library-top-optional",
        )),
        v2::PlayerReplacementKind::MaySkipDraw => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::OptionalSkipDraw { player: affected },
            })
        }
        v2::PlayerReplacementKind::PoisonCapOnePerTurn => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::PutCounters {
                    selector: None,
                    players: Some(affected),
                    kind: Some(spellwake_engine::effects::CounterKind::Poison),
                    modular_only: false,
                },
                condition: None,
                action: StaticReplacementAction::CapPerTurn { max: 1 },
            })
        }
        v2::PlayerReplacementKind::DrawRevealOptionalPayDiscard {
            cost,
            otherwise_draw,
        } => {
            if !*otherwise_draw {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-draw-reveal-optional-pay-discard",
                ));
            }
            let v2::Cost::PayLife(v2::ValueExpr::Const(life)) = cost.as_ref() else {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-draw-reveal-optional-pay-discard",
                ));
            };
            let Ok(life_cost) = u8::try_from(*life) else {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-draw-reveal-optional-pay-discard",
                ));
            };
            if life_cost == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-draw-reveal-optional-pay-discard",
                ));
            }
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::RevealOptionalOpponentPayLife {
                    player: affected,
                    life_cost,
                },
            })
        }
        v2::PlayerReplacementKind::DrawExileOpponentLibraryFaceDown => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::ExileDrawn {
                    player: affected,
                    from_opponent_library: true,
                    face_down: true,
                },
            })
        }
        v2::PlayerReplacementKind::CopySpellPlusOne { .. } => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::CopySpell { player: affected },
                condition: None,
                action: StaticReplacementAction::ModifyAmount {
                    add: Box::new(EngineValueExpr::literal(1)),
                    multiply: 1,
                },
            })
        }
        v2::PlayerReplacementKind::VillainousChoiceAdditionalTime => {
            let affected = lower_world_affected_players(player, ctx)?;
            Ok(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::VillainousChoice { player: affected },
                condition: None,
                action: StaticReplacementAction::ModifyAmount {
                    add: Box::new(EngineValueExpr::literal(1)),
                    multiply: 1,
                },
            })
        }
        v2::PlayerReplacementKind::AllPlayersAddMana => Ok(StaticContinuousAbility::Modifier {
            id: ctx.alloc_static_id(),
            rule: StaticModifierRule::AllPlayersAddMana,
        }),
    }
}

fn is_bare_named_self_damage_source(f: &v2::ObjectFilter) -> bool {
    *f == v2::ObjectFilter {
        predicates: vec![v2::FilterPredicate::NamedSelf],
        ..Default::default()
    }
}

fn is_attached_to_self_damage_source(f: &v2::ObjectFilter) -> bool {
    f.predicates.len() == 1
        && matches!(
            &f.predicates[0],
            v2::FilterPredicate::AttachedTo(subj) if matches!(subj.as_ref(), v2::SubjectRef::SelfObject)
        )
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && !f.any_spell
        && !f.any_card
        && !f.is_ability
        && (f.all_types.is_empty() || f.all_types == AstCardTypeMask::CREATURE)
        && (f.any_types.is_empty() || f.any_types == AstCardTypeMask::CREATURE)
}

fn lower_replacement_rule_kind(
    rule_kind: &v2::ReplacementRuleKind,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match rule_kind {
        v2::ReplacementRuleKind::CastSpellGraveyardExileInstead => Err(LoweringError::Unsupported(
            "v2:replacement-cast-spell-gy-exile-static",
        )),
        v2::ReplacementRuleKind::LeaveBattlefieldExileInstead => {
            if condition.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-conditional-leave-bf-exile",
                ));
            }
            if !matches!(program.kind, ProgramKind::Permanent(_)) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-leave-bf-exile-nonpermanent",
                ));
            }
            // Cover graveyard, hand, and library exits to exile.
            program.zone_replacements.push(ZoneReplacementAbility {
                id: ctx.alloc_replacement_id(),
                actions: ZoneActionPredicate::Any,
                objects: ZoneObjectKind::Either,
                subject: ZoneReplacementSubject::SourceSelf,
                destination: PublicZoneDestination::Graveyard,
                replace_with: PublicZoneDestination::Exile,
                choice: ZoneReplacementChoice::Mandatory,
                from_zone: None,
                exclude_from_zone: None,
                cast_from_exile: false,
            });
            program.zone_replacements.push(ZoneReplacementAbility {
                id: ctx.alloc_replacement_id(),
                actions: ZoneActionPredicate::OneOf(BTreeSet::from([
                    ZoneActionKind::EffectReturnSelected,
                ])),
                objects: ZoneObjectKind::Either,
                subject: ZoneReplacementSubject::SourceSelf,
                destination: PublicZoneDestination::Hand,
                replace_with: PublicZoneDestination::Exile,
                choice: ZoneReplacementChoice::Mandatory,
                from_zone: None,
                exclude_from_zone: None,
                cast_from_exile: false,
            });
            program.zone_replacements.push(ZoneReplacementAbility {
                id: ctx.alloc_replacement_id(),
                actions: ZoneActionPredicate::OneOf(BTreeSet::from([
                    ZoneActionKind::EffectPutIntoLibrary,
                ])),
                objects: ZoneObjectKind::Either,
                subject: ZoneReplacementSubject::SourceSelf,
                destination: PublicZoneDestination::Library,
                replace_with: PublicZoneDestination::Exile,
                choice: ZoneReplacementChoice::Mandatory,
                from_zone: None,
                exclude_from_zone: None,
                cast_from_exile: false,
            });
            Ok(())
        }
        v2::ReplacementRuleKind::OpeningHandOnBattlefield => {
            if condition.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-conditional-opening-hand",
                ));
            }
            if !matches!(program.kind, ProgramKind::Permanent(_)) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-opening-hand-nonpermanent",
                ));
            }
            program.opening_hand_action =
                spellwake_engine::program::OpeningHandAction::PutOntoBattlefield;
            Ok(())
        }
        v2::ReplacementRuleKind::BecomesDayOnEnter => {
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::BecomesDayIfNeither,
                },
                cond,
            )
        }
        v2::ReplacementRuleKind::LifeFloor(floor) => {
            if *floor <= 0 {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-life-floor-nonpositive",
                ));
            }
            let floor_u8 = u8::try_from(*floor)
                .map_err(|_| LoweringError::Unsupported("v2:replacement-life-floor-overflow"))?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::MinimumLifeTotal {
                        floor: floor_u8,
                        require_creature: false,
                    },
                },
                cond,
            )
        }
        v2::ReplacementRuleKind::ExploreAgain(flt) => {
            let ef = lower_object_filter(flt, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event: ReplaceableEvent::Explore { filter: ef },
                    condition: cond.map(Box::new),
                    action: StaticReplacementAction::ModifyAmount {
                        add: Box::new(EngineValueExpr::Literal(RulesInteger::from(1))),
                        multiply: 1,
                    },
                },
                None,
            )
        }
        v2::ReplacementRuleKind::EntersWithChoiceCounter { kind1, kind2 } => {
            if condition.is_some() || !matches!(program.kind, ProgramKind::Permanent(_)) {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-enters-with-choice-counter",
                ));
            }
            let ek1 = lower_counter_kind(kind1)?;
            let ek2 = lower_counter_kind(kind2)?;
            if !ek1.is_permanent() || !ek2.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-nonpermanent-counter",
                ));
            }
            set_entry_tap(
                program,
                EntryTap::ChooseOptions(&GENERIC_ENTRY_OPTION_LABELS[..2]),
            )?;
            program
                .entry_counter_abilities
                .push(EntryCounterAbility::OptionChoiceEffect(vec![
                    EntryOptionEffect::PutCounters(vec![(ek1, RulesInteger::from(1))]),
                    EntryOptionEffect::PutCounters(vec![(ek2, RulesInteger::from(1))]),
                ]));
            Ok(())
        }
        v2::ReplacementRuleKind::EntersWithKeywords(kws) => {
            if !matches!(program.kind, ProgramKind::Permanent(_)) || kws.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-enters-with-keywords",
                ));
            }
            if let Some(cond) = condition
                && !is_immutable_entry_history_condition(cond)
            {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-enters-with-keywords",
                ));
            }
            lower_static_into_program(
                &v2::StaticAbility::GrantKeywords {
                    subject: v2::SubjectRef::SelfObject,
                    keywords: kws.clone(),
                    condition: condition.cloned(),
                },
                program,
                ctx,
            )
        }
        v2::ReplacementRuleKind::EscapesWithCounters { kind, count } => {
            if condition.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-escapes-with-counters",
                ));
            }
            let ek = lower_counter_kind(kind)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-nonpermanent-counter",
                ));
            }
            if let Some(n) = lower_value_const(count)
                && n <= 0
            {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-nonpositive-entry-counters",
                ));
            }
            if ek == EngineCounterKind::PlusOne
                && program.has_type(CardType::Creature)
                && let Some(n) = lower_value_const(count)
                && let Ok(n_u16) = u16::try_from(n)
                && let Some(ConditionalCastCost::Escape { entry_counters, .. }) =
                    &mut program.conditional_cost
            {
                *entry_counters =
                    entry_counters
                        .checked_add(n_u16)
                        .ok_or(LoweringError::Unsupported(
                            "v2:replacement-escapes-with-counters",
                        ))?;
                return Ok(());
            }
            if !matches!(program.kind, ProgramKind::Permanent(_))
                || !matches!(
                    program.conditional_cost,
                    Some(ConditionalCastCost::Escape { .. })
                )
            {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-escapes-with-counters",
                ));
            }
            let amt = lower_value_expr(count, ctx)?;
            if !amt.is_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-escapes-with-counters",
                ));
            }
            let escaped_cond = ResolutionCondition {
                left: EngineValueExpr::Add(
                    Box::new(EngineValueExpr::SourceState(
                        SourceStateExpr::CastFromGraveyard,
                    )),
                    Box::new(EngineValueExpr::SourceState(
                        SourceStateExpr::PaidAlternative,
                    )),
                ),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::Literal(RulesInteger::from(2)),
            };
            program
                .entry_counter_abilities
                .push(EntryCounterAbility::ConditionalCounter {
                    condition: Box::new(escaped_cond),
                    kind: ek,
                    amount: amt,
                });
            Ok(())
        }
        v2::ReplacementRuleKind::EscapesWithKeywordCountersFromExiled(kws) => {
            if condition.is_some()
                || !matches!(program.kind, ProgramKind::Permanent(_))
                || !matches!(
                    program.conditional_cost,
                    Some(ConditionalCastCost::Escape { .. })
                )
            {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-escapes-with-counters",
                ));
            }
            for &kw in kws {
                let engine_kw = super::atoms::lower_keyword_kind_plain(kw)?;
                let counter_kind = lower_counter_kind(&v2::CounterKind::StunOrKeyword(kw))?;
                let cond = ResolutionCondition {
                    left: EngineValueExpr::SourceState(
                        SourceStateExpr::EscapeExiledCreatureHadKeyword(engine_kw),
                    ),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::Literal(RulesInteger::from(1)),
                };
                program
                    .entry_counter_abilities
                    .push(EntryCounterAbility::ConditionalCounter {
                        condition: Box::new(cond),
                        kind: counter_kind,
                        amount: EngineValueExpr::Literal(RulesInteger::from(1)),
                    });
            }
            Ok(())
        }
        v2::ReplacementRuleKind::ManaOverride(mc) => {
            let ability = lower_mana_override_static(mc, ctx)?;
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(program, ability, cond)
        }
        v2::ReplacementRuleKind::HalveOpponentCounters => {
            let cond = match condition {
                Some(c) => Some(lower_static_source_condition(c, ctx)?),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::HalveOpponentCounters,
                },
                cond,
            )
        }
    }
}

fn is_not_cast_subject_condition(cond: &v2::ConditionExpr) -> bool {
    matches!(
        cond,
        v2::ConditionExpr::Not(inner)
            if matches!(
                inner.as_ref(),
                v2::ConditionExpr::SubjectCheck {
                    subject,
                    kind: v2::SubjectConditionKind::WasCast,
                } if is_replaced_event_anaphora(subject)
            )
    )
}

fn is_not_cast_or_no_mana_spent_subject_condition(cond: &v2::ConditionExpr) -> bool {
    matches!(
        cond,
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::NotCastOrNoManaSpent,
        } if is_replaced_event_anaphora(subject)
    )
}

fn try_lower_not_cast_enters_zone_replacement(
    event: &v2::TriggerEvent,
    instead: &[v2::Effect],
    is_permanent: bool,
    not_cast_or_no_mana: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(ZoneReplacementAbility, Option<ZoneReplacementExtra>)>> {
    if !is_permanent || instead.is_empty() {
        return Ok(None);
    }
    let (self_subject, filter_opt) = match event {
        v2::TriggerEvent::ZoneChange {
            from: None,
            exclude_from: None,
            to: Some(v2::ZoneKind::Battlefield),
            subject: v2::SubjectRef::SelfObject,
            ..
        } if not_cast_or_no_mana => (true, None),
        v2::TriggerEvent::ZoneChange {
            from: None,
            exclude_from: None,
            to: Some(v2::ZoneKind::Battlefield),
            subject: v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
            ..
        } if !not_cast_or_no_mana => (false, Some(f)),
        _ => return Ok(None),
    };

    let (choice, inner_effects): (ZoneReplacementChoice, &[v2::Effect]) = match instead {
        [
            v2::Effect::Optional {
                actor:
                    v2::PlayerRef::ThatPlayer
                    | v2::PlayerRef::ItsController
                    | v2::PlayerRef::ItsOwner
                    | v2::PlayerRef::ThatObjectController,
                body,
            },
        ] if !body.is_empty() => (
            ZoneReplacementChoice::OptionalAffectedPlayer,
            body.as_slice(),
        ),
        [v2::Effect::Optional { .. }] => {
            return Err(LoweringError::Unsupported(
                "v2:zone-replacement-optional-actor",
            ));
        }
        slice => (ZoneReplacementChoice::Mandatory, slice),
    };
    let first = &inner_effects[0];
    let (replace_with, exile_counters) = match first {
        v2::Effect::ZoneOp {
            op:
                v2::ZoneOpKind::Exile {
                    face_down: false,
                    counters,
                },
            subject: dest_subj,
            from,
            to,
            modifiers,
            except,
            count,
            ..
        } if is_replaced_event_anaphora(dest_subj)
            && from.is_empty()
            && to.is_none()
            && except.is_none()
            && count.is_none()
            && crate::v2_lowering::effect::is_empty_entry_modifiers(modifiers) =>
        {
            let ctr = match counters {
                None => None,
                Some((k, v)) => {
                    let ek = lower_counter_kind(k)?;
                    if !ek.is_permanent() {
                        return Err(LoweringError::Unsupported(
                            "v2:zone-replacement-nonpermanent-counter",
                        ));
                    }
                    let n = lower_value_const(v)
                        .and_then(|c| u8::try_from(c).ok())
                        .filter(|&c| c > 0)
                        .ok_or(LoweringError::Unsupported(
                            "v2:zone-replacement-counter-count",
                        ))?;
                    Some((ek, n))
                }
            };
            (PublicZoneDestination::Exile, ctr)
        }
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject: dest_subj,
            from,
            to: Some(dest),
            modifiers,
            except,
            count,
            ..
        } if is_replaced_event_anaphora(dest_subj)
            && from.is_empty()
            && except.is_none()
            && count.is_none()
            && crate::v2_lowering::effect::is_empty_entry_modifiers(modifiers) =>
        {
            let zone = match dest.zone {
                v2::ZoneKind::Exile => PublicZoneDestination::Exile,
                v2::ZoneKind::Graveyard => PublicZoneDestination::Graveyard,
                v2::ZoneKind::Hand => PublicZoneDestination::Hand,
                _ => return Ok(None),
            };
            (zone, None)
        }
        _ => return Ok(None),
    };

    let (objects, subject) = if self_subject {
        (
            ZoneObjectKind::Either,
            ZoneReplacementSubject::SourceSelfNotCastOrNoManaSpent,
        )
    } else {
        let f = filter_opt.expect("non-self not-cast zone replacement has filter");
        let objects = match f.token {
            Some(false) => ZoneObjectKind::Card,
            Some(true) => ZoneObjectKind::Token,
            None => ZoneObjectKind::Either,
        };
        let ef = lower_object_filter(f, ctx)?;
        (
            objects,
            ZoneReplacementSubject::MatchingNotCast {
                filter: Box::new(ef),
                owner_relation: None,
            },
        )
    };

    let followup_body = if inner_effects.len() > 1 {
        let body = lower_effect_body(&inner_effects[1..], ctx)?;
        if body.target != BodyTarget::None {
            return Err(LoweringError::Unsupported(
                "v2:zone-replacement-targeted-followup",
            ));
        }
        Some(Box::new(body))
    } else {
        None
    };

    let extra = if exile_counters.is_some() || followup_body.is_some() {
        Some(ZoneReplacementExtra {
            exile_counters,
            library_placement: None,
            followup_body,
        })
    } else {
        None
    };

    Ok(Some((
        ZoneReplacementAbility {
            id: ctx.alloc_replacement_id(),
            actions: ZoneActionPredicate::OneOf(BTreeSet::from([
                ZoneActionKind::EffectEnterBattlefield,
            ])),
            objects,
            subject,
            destination: PublicZoneDestination::Battlefield,
            replace_with,
            choice,
            from_zone: None,
            exclude_from_zone: None,
            cast_from_exile: false,
        },
        extra,
    )))
}

fn rewrite_first_time_each_turn_for_event(
    cond: &v2::ConditionExpr,
    event: &v2::TriggerEvent,
) -> v2::ConditionExpr {
    match cond {
        v2::ConditionExpr::Flag(v2::ConditionFlag::FirstTimeEachTurn) => match event {
            v2::TriggerEvent::NthCardDrawn { player, .. }
            | v2::TriggerEvent::PlayerAction {
                player,
                action: v2::PlayerTriggerKind::CardDrawn,
            } => v2::ConditionExpr::Not(Box::new(v2::ConditionExpr::PlayerTurnEvent {
                player: *player,
                event: v2::TurnEventKind::CardDrawn,
                filter: None,
                min_count: 1,
            })),
            v2::TriggerEvent::PlayerObjectEvent {
                player,
                kind: v2::PlayerObjectTriggerKind::CreatesTokens,
                ..
            } => v2::ConditionExpr::Not(Box::new(v2::ConditionExpr::PlayerCheck {
                player: *player,
                kind: v2::PlayerConditionKind::CreatedTokenThisTurn,
            })),
            _ => cond.clone(),
        },
        v2::ConditionExpr::And(a, b) => v2::ConditionExpr::And(
            Box::new(rewrite_first_time_each_turn_for_event(a, event)),
            Box::new(rewrite_first_time_each_turn_for_event(b, event)),
        ),
        v2::ConditionExpr::Or(a, b) => v2::ConditionExpr::Or(
            Box::new(rewrite_first_time_each_turn_for_event(a, event)),
            Box::new(rewrite_first_time_each_turn_for_event(b, event)),
        ),
        v2::ConditionExpr::Not(inner) => v2::ConditionExpr::Not(Box::new(
            rewrite_first_time_each_turn_for_event(inner, event),
        )),
        _ => cond.clone(),
    }
}

fn lower_event_instead_into_program(
    event: &v2::TriggerEvent,
    instead: &[v2::Effect],
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let is_permanent = matches!(program.kind, ProgramKind::Permanent(_));
    if is_permanent
        && matches!(
            condition,
            Some(v2::ConditionExpr::SubjectCheck {
                kind: v2::SubjectConditionKind::NotCastOrNoManaSpent,
                ..
            })
        )
        && matches!(
            event,
            v2::TriggerEvent::ZoneChange {
                from: None,
                to: Some(v2::ZoneKind::Battlefield),
                subject: v2::SubjectRef::SelfObject,
                ..
            }
        )
        && matches!(
            instead,
            [v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Exile { .. },
                subject: v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                ..
            }]
        )
    {
        program.zone_replacements.push(ZoneReplacementAbility {
            id: ctx.alloc_replacement_id(),
            actions: ZoneActionPredicate::OneOf(BTreeSet::from([
                ZoneActionKind::EffectEnterBattlefield,
            ])),
            objects: ZoneObjectKind::Card,
            subject: ZoneReplacementSubject::SourceSelfNotCastOrNoManaSpent,
            destination: PublicZoneDestination::Battlefield,
            replace_with: PublicZoneDestination::Exile,
            choice: ZoneReplacementChoice::Mandatory,
            from_zone: None,
            exclude_from_zone: None,
            cast_from_exile: false,
        });
        return Ok(());
    }
    if condition.is_some_and(is_not_cast_subject_condition)
        && let Some((ability, extra)) =
            try_lower_not_cast_enters_zone_replacement(event, instead, is_permanent, false, ctx)?
    {
        let id = ability.id;
        program.zone_replacements.push(ability);
        if let Some(ex) = extra {
            program.zone_replacement_extras.insert(id, ex);
        }
        return Ok(());
    }
    if condition.is_some_and(is_not_cast_or_no_mana_spent_subject_condition)
        && let Some((ability, extra)) =
            try_lower_not_cast_enters_zone_replacement(event, instead, is_permanent, true, ctx)?
    {
        let id = ability.id;
        program.zone_replacements.push(ability);
        if let Some(ex) = extra {
            program.zone_replacement_extras.insert(id, ex);
        }
        return Ok(());
    }
    if matches!(
        condition,
        Some(v2::ConditionExpr::Not(inner))
            if matches!(
                inner.as_ref(),
                v2::ConditionExpr::EventCheck(v2::EventCheckKind::KeywordCostPaid(
                    v2::KeywordKind::Cycling
                ))
            )
    ) && let Some((mut ability, extra)) =
        try_lower_zone_replacement(event, instead, is_permanent, ctx)?
        && ability.actions == ZoneActionPredicate::Any
        && ability.destination == PublicZoneDestination::Graveyard
    {
        ability.actions = ZoneActionPredicate::AnyExceptCycleDiscard;
        let id = ability.id;
        program.zone_replacements.push(ability);
        if let Some(ex) = extra {
            program.zone_replacement_extras.insert(id, ex);
        }
        return Ok(());
    }
    if condition.is_none()
        && let Some((ability, extra)) =
            try_lower_zone_replacement(event, instead, is_permanent, ctx)?
    {
        let id = ability.id;
        program.zone_replacements.push(ability);
        if let Some(ex) = extra {
            program.zone_replacement_extras.insert(id, ex);
        }
        return Ok(());
    }

    let rewritten_cond = condition.map(|c| rewrite_first_time_each_turn_for_event(c, event));
    let static_cond = match rewritten_cond.as_ref() {
        Some(c) => Some(lower_static_source_condition(c, ctx)?),
        None => None,
    };
    if let Some((ability, outer_cond)) = try_lower_damage_event_instead(
        event,
        instead,
        static_cond.clone(),
        program.has_type(spellwake_engine::program::CardType::Creature),
        ctx,
    )? {
        return push_static_ability(program, ability, outer_cond);
    }
    if let Some(ability) = try_lower_event_replacement_static(event, instead, static_cond, ctx)? {
        return push_static_ability(program, ability, None);
    }
    if condition.is_none()
        && is_permanent
        && matches!(
            event,
            v2::TriggerEvent::ZoneChange {
                from: None,
                exclude_from: None,
                to: Some(v2::ZoneKind::Battlefield),
                subject: v2::SubjectRef::SelfObject,
                ..
            }
        )
        && try_lower_as_enters_body(instead, program, ctx)?
    {
        return Ok(());
    }

    if condition.is_none()
        && is_permanent
        && matches!(
            event,
            v2::TriggerEvent::ZoneChange {
                from: Some(v2::ZoneKind::Battlefield),
                to: None,
                subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedLibrary),
                ..
            }
        )
        && matches!(
            instead,
            [v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Exile { .. },
                subject: v2::SubjectRef::SelfObject,
                ..
            }]
        )
    {
        let exile_self = ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ZoneOp(Box::new(
                spellwake_engine::toolbox::ZoneOpSpec::simple(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                    spellwake_engine::toolbox::ZoneSelection::All,
                    EngineZoneDest::Exile {
                        face_down: false,
                        viewer: None,
                        link_to_source: false,
                        link_group: None,
                        delayed_return: None,
                    },
                ),
            ))],
        );
        return push_static_ability(
            program,
            StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::LeavesBattlefield {
                    filter: ObjectFilter::any().attached_to_self(),
                },
                condition: None,
                action: StaticReplacementAction::ReplaceWithBody {
                    body: Box::new(exile_self),
                    optional: false,
                },
            },
            None,
        );
    }
    if condition.is_none()
        && is_permanent
        && matches!(
            event,
            v2::TriggerEvent::ZoneChange {
                from: None,
                to: Some(v2::ZoneKind::Hand),
                ..
            }
        )
        && instead
            .iter()
            .any(|e| matches!(e, v2::Effect::PlaceInProgram { .. }))
    {
        let mut sub_ctx = LowerCtx::new(ctx.vocab, ctx.face_name, ctx.face_name);
        sub_ctx.in_trigger = true;
        sub_ctx.allow_tabletop_honor_system = ctx.allow_tabletop_honor_system;
        let mut sub_acc = BodyAcc::new();
        crate::v2_lowering::effect::lower_effects_into(instead, &mut sub_acc, &mut sub_ctx)?;
        return push_static_ability(
            program,
            StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: ReplaceableEvent::EnterHand {
                    player: AffectedPlayers::EachPlayer,
                },
                condition: None,
                action: StaticReplacementAction::ReplaceWithBody {
                    body: Box::new(sub_acc.into_body()?),
                    optional: false,
                },
            },
            None,
        );
    }

    if condition.is_none()
        && is_permanent
        && matches!(
            event,
            v2::TriggerEvent::ZoneChange {
                from: Some(v2::ZoneKind::Battlefield),
                exclude_from: None,
                to: None,
                subject: v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                by_controller_spell_or_ability: false,
                ..
            }
        )
        && let [
            v2::Effect::ZoneOp {
                op:
                    v2::ZoneOpKind::Exile {
                        face_down: false,
                        counters: None,
                    },
                subject: v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                from,
                to: None,
                except: None,
                count: None,
                ..
            },
        ] = instead
        && from.is_empty()
    {
        return push_static_ability(
            program,
            StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: spellwake_engine::characteristics::StaticModifierRule::ExileSelfIfWouldLeaveBattlefield,
            },
            None,
        );
    }

    Err(LoweringError::Unsupported("v2:replacement-event-instead"))
}

fn lower_damage_event_source(
    source: Option<&v2::SubjectRef>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Option<ObjectFilter>, PlayerRelation)> {
    match source {
        None => Ok((None, PlayerRelation::AnyParticipant)),
        Some(v2::SubjectRef::SelfObject) => Ok((
            Some(ObjectFilter::self_object()),
            PlayerRelation::AnyParticipant,
        )),
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
        )) => Ok((
            Some(ObjectFilter::creature().attached_to_self()),
            PlayerRelation::AnyParticipant,
        )),
        Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedPermanent)) => Ok((
            Some(ObjectFilter::any().attached_to_self()),
            PlayerRelation::AnyParticipant,
        )),
        Some(v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)) => {
            lower_damage_source_filter(Some(f), ctx)
        }
        Some(_) => Err(LoweringError::Unsupported(
            "v2:replacement-damage-event-source",
        )),
    }
}

fn is_guaranteed_creature_recipient(target: &v2::SubjectRef, is_self_creature: bool) -> bool {
    match target {
        v2::SubjectRef::SelfObject => is_self_creature,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
        ) => true,
        v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
            let types = f.all_types.union(f.any_types);
            types == AstCardTypeMask::CREATURE
        }
        _ => false,
    }
}

fn rewrite_prevented_damage_count_to_x(effects: &mut [v2::Effect]) {
    for eff in effects {
        if let v2::Effect::DealDamage { amount, .. } = eff
            && matches!(
                amount,
                v2::ValueExpr::PriorActionCount(
                    v2::PriorActionKind::DealtDamageThisWay
                        | v2::PriorActionKind::DamagePreventedThisWay
                        | v2::PriorActionKind::ThatMany
                )
            )
        {
            *amount = v2::ValueExpr::Var(v2::VarName::X);
        }
    }
}

fn is_recipient_counter_subject(subject: &v2::SubjectRef, target: &v2::SubjectRef) -> bool {
    match subject {
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject,
        ) => true,
        v2::SubjectRef::SelfObject => matches!(target, v2::SubjectRef::SelfObject),
        _ => false,
    }
}

fn extract_plain_controlled_creature_subtype(
    source: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> Option<spellwake_contracts::creature_types::CreatureTypeId> {
    let (v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)) = source
    else {
        return None;
    };
    let types = f.all_types.union(f.any_types);
    let types_ok = types.is_empty() || types == AstCardTypeMask::CREATURE;
    if f.controller == Some(ControllerRelation::You)
        && types_ok
        && f.subtypes.len() == 1
        && !f.subtypes_match_any
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
    {
        ctx.lookup_creature_type(&f.subtypes[0])
    } else {
        None
    }
}

fn is_supported_inline_player_selector(sel: &spellwake_engine::toolbox::PlayerSelector) -> bool {
    use spellwake_engine::{program::AffectedPlayers, toolbox::PlayerSelector};
    matches!(
        sel,
        PlayerSelector::Resolving(_)
            | PlayerSelector::Fixed(_)
            | PlayerSelector::Bound(_)
            | PlayerSelector::Group(
                AffectedPlayers::One(_)
                    | AffectedPlayers::EachPlayer
                    | AffectedPlayers::EachOpponent
                    | AffectedPlayers::EachOtherPlayer
            )
            | PlayerSelector::EachOtherOpponent
    )
}

fn is_supported_inline_query_zone(zone: &spellwake_engine::toolbox::QueryZone) -> bool {
    use spellwake_engine::toolbox::QueryZone;
    match zone {
        QueryZone::Battlefield | QueryZone::Exile => true,
        QueryZone::BattlefieldControlledBy(p)
        | QueryZone::Library(p)
        | QueryZone::Graveyard(p)
        | QueryZone::Hand(p)
        | QueryZone::ExileOwnedBy(p)
        | QueryZone::OutsideTheGame(p) => is_supported_inline_player_selector(p),
        _ => false,
    }
}

fn is_supported_inline_object_query_with(
    query: &spellwake_engine::toolbox::ObjectQuery,
    allow_trigger_subject: bool,
) -> bool {
    use spellwake_engine::toolbox::{ObjectQuery, QuerySlice};
    match query {
        ObjectQuery::Empty
        | ObjectQuery::Fixed(_)
        | ObjectQuery::Source
        | ObjectQuery::LastMoved
        | ObjectQuery::CreatedTokens
        | ObjectQuery::Revealed
        | ObjectQuery::Bound(_)
        | ObjectQuery::BoundFiltered { .. }
        | ObjectQuery::LinkedExile { .. } => true,
        ObjectQuery::TriggerSubject => allow_trigger_subject,
        ObjectQuery::EffectSubject(subject) => {
            matches!(
                subject.as_ref(),
                EffectSubject::AbilitySource | EffectSubject::Matching(_)
            ) || (allow_trigger_subject
                && matches!(subject.as_ref(), EffectSubject::TriggerSubject))
        }
        ObjectQuery::ZoneScan { zone, slice, .. } => {
            is_supported_inline_query_zone(zone)
                && matches!(
                    slice,
                    QuerySlice::All | QuerySlice::Top(_) | QuerySlice::Bottom(_)
                )
        }
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            is_supported_inline_object_query_with(source, allow_trigger_subject)
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            is_supported_inline_object_query_with(a, allow_trigger_subject)
                && is_supported_inline_object_query_with(b, allow_trigger_subject)
        }
        ObjectQuery::Union(qs) => qs
            .iter()
            .all(|q| is_supported_inline_object_query_with(q, allow_trigger_subject)),
        _ => false,
    }
}

fn is_supported_inline_condition_with(
    cond: &spellwake_engine::toolbox::ConditionExpr,
    allow_trigger_subject: bool,
) -> bool {
    use spellwake_engine::toolbox::ConditionExpr as Ce;
    match cond {
        Ce::Always(_) | Ce::BoundBool(_) | Ce::Resolution(_) | Ce::Compare { .. } => true,
        Ce::NonEmpty(q) | Ce::AllMatch { query: q, .. } | Ce::AnyMatch { query: q, .. } => {
            is_supported_inline_object_query_with(q, allow_trigger_subject)
        }
        Ce::Not(inner) => is_supported_inline_condition_with(inner, allow_trigger_subject),
        Ce::And(cs) | Ce::Or(cs) => cs
            .iter()
            .all(|c| is_supported_inline_condition_with(c, allow_trigger_subject)),
        Ce::RoomDoorUnlocked(_)
        | Ce::ClassLevel { .. }
        | Ce::SelectorCount { .. }
        | Ce::AttachedHostMatches(_)
        | Ce::PreviousTurnCasts(_)
        | Ce::TriggeringAbilityNotMana
        | Ce::ControlsMeldPair
        | Ce::TurnDamageSources { .. }
        | Ce::ControlsSameNameCount { .. }
        | Ce::AnyOpponentLostLifeAtLeast(_) => true,
        Ce::TargetIsPlayer => true,
        Ce::HasTag { .. }
        | Ce::ObjectHasBoundCounterKind { .. }
        | Ce::PlayerCount { .. }
        | Ce::EachCouldExchangeBlockers { .. }
        | Ce::SpellWouldDestroy { .. }
        | Ce::AllShareCardType { .. }
        | Ce::AnyObjectHasActivatedAbility { .. } => false,
    }
}

/// Normalize deterministic top-of-library `ZoneOp`s (`ZoneScan { Library, any, All }` paired
/// with an exact-count unconstrained `Prompt { min == max }`) into `QuerySlice::Top(max)` +
/// `ZoneSelection::All` so inline replacement bodies execute without a spurious selection prompt.
fn normalize_inline_replacement_body(body: &mut ExecutableBody) {
    use spellwake_engine::program::{
        SearchCardMatcher, SearchCount, SearchDestination, SearchSource,
    };
    use spellwake_engine::toolbox::{
        ChoiceCategory, ObjectQuery, PlayerSelector, QuerySlice, QueryZone, ZoneDest, ZoneOpSpec,
        ZoneSelection,
    };
    for ins in &mut body.instructions {
        if let Instruction::SearchLibrary { filter } = ins
            && filter.source == SearchSource::OwnLibrary
            && filter.matcher == SearchCardMatcher::Any
            && filter.mana_value.is_none()
            && filter.pair_constraint.is_none()
            && filter.destination == SearchDestination::Hand
            && matches!(
                filter.count,
                SearchCount::UpTo(1) | SearchCount::Exact(std::num::NonZeroU8::MIN)
            )
        {
            let searcher = PlayerSelector::Resolving(filter.searcher);
            let src = ObjectQuery::ZoneScan {
                zone: QueryZone::Library(Box::new(searcher.clone())),
                filter: Box::new(ObjectFilter::any()),
                slice: QuerySlice::All,
            };
            let selection = ZoneSelection::Prompt {
                chooser: searcher.clone(),
                min: Box::new(EngineValueExpr::literal(0)),
                max: Box::new(EngineValueExpr::literal(1)),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: false,
            };
            let mut spec = ZoneOpSpec::simple(src, selection, ZoneDest::Hand);
            spec.shuffle_library = Some(searcher);
            *ins = Instruction::ZoneOp(Box::new(spec));
            continue;
        }
        let Instruction::ZoneOp(spec) = ins else {
            continue;
        };
        let is_deterministic_top_dest = matches!(
            &spec.destination,
            ZoneDest::Exile {
                delayed_return: None,
                ..
            } | ZoneDest::RevealOnly
                | ZoneDest::LookOnly { .. }
                | ZoneDest::Graveyard { .. }
                | ZoneDest::Hand
        );
        if !is_deterministic_top_dest {
            continue;
        }
        let exact_count = match &spec.selection {
            ZoneSelection::Prompt {
                min,
                max,
                constraint: None,
                ..
            } if min == max => Some(max.clone()),
            _ => None,
        };
        if let Some(count) = exact_count
            && let ObjectQuery::ZoneScan {
                zone: QueryZone::Library(_),
                filter,
                slice,
            } = &mut spec.source
            && **filter == ObjectFilter::any()
            && matches!(slice, QuerySlice::All)
        {
            *slice = QuerySlice::Top(count);
            spec.selection = ZoneSelection::All;
        }
    }
}

fn rewrite_its_controller_to_you_in_effect(eff: &mut v2::Effect) {
    let rewrite_player = |p: &mut v2::PlayerRef| {
        if matches!(
            p,
            v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController
        ) {
            *p = v2::PlayerRef::You;
        }
    };
    let rewrite_subject = |s: &mut v2::SubjectRef| {
        if let v2::SubjectRef::Player(p) = s {
            rewrite_player(p);
        }
    };
    match eff {
        v2::Effect::ZoneOp { actor, subject, .. } => {
            rewrite_player(actor);
            rewrite_subject(subject);
        }
        v2::Effect::MutatePlayer { player, .. } | v2::Effect::AdjustLife { player, .. } => {
            rewrite_player(player);
        }
        v2::Effect::DealDamage { target, .. } => {
            rewrite_subject(target);
        }
        v2::Effect::CreateToken { controller, .. } => {
            rewrite_player(controller);
        }
        v2::Effect::Optional { actor, body } => {
            rewrite_player(actor);
            for inner in body {
                rewrite_its_controller_to_you_in_effect(inner);
            }
        }
        _ => {}
    }
}

fn is_supported_inline_zone_selection(
    selection: &spellwake_engine::toolbox::ZoneSelection,
) -> bool {
    match selection {
        spellwake_engine::toolbox::ZoneSelection::All => true,
        spellwake_engine::toolbox::ZoneSelection::Random { chooser, .. }
        | spellwake_engine::toolbox::ZoneSelection::Prompt { chooser, .. } => {
            is_supported_inline_player_selector(chooser)
        }
    }
}

fn is_supported_inline_damage_recipients_with(
    recipients: &spellwake_engine::toolbox::DamageTargetQuery,
    allow_trigger_subject: bool,
) -> bool {
    match recipients {
        spellwake_engine::toolbox::DamageTargetQuery::Objects(q) => {
            is_supported_inline_object_query_with(q, allow_trigger_subject)
        }
        spellwake_engine::toolbox::DamageTargetQuery::Players(p) => {
            is_supported_inline_player_selector(p)
        }
        spellwake_engine::toolbox::DamageTargetQuery::Both { objects, players } => {
            is_supported_inline_object_query_with(objects, allow_trigger_subject)
                && is_supported_inline_player_selector(players)
        }
        spellwake_engine::toolbox::DamageTargetQuery::BoundTargets(_) => true,
        spellwake_engine::toolbox::DamageTargetQuery::Relative(rel) => {
            (allow_trigger_subject
                && matches!(
                    rel.as_ref(),
                    spellwake_engine::program::DamageRecipientsRef::TriggeringObject
                ))
                || matches!(
                    rel.as_ref(),
                    spellwake_engine::program::DamageRecipientsRef::AbilitySource
                | spellwake_engine::program::DamageRecipientsRef::LastMoved
                | spellwake_engine::program::DamageRecipientsRef::EachOtherPlayer
                | spellwake_engine::program::DamageRecipientsRef::EachOtherOpponent
                | spellwake_engine::program::DamageRecipientsRef::EachSourceToItself
                | spellwake_engine::program::DamageRecipientsRef::EachSourceController
                | spellwake_engine::program::DamageRecipientsRef::OtherCreaturesAndEachPlayer
                | spellwake_engine::program::DamageRecipientsRef::Group(
                    spellwake_engine::program::DamageGroup::Controller
                        | spellwake_engine::program::DamageGroup::RelatedPlayer
                        | spellwake_engine::program::DamageGroup::AbilitySource
                        | spellwake_engine::program::DamageGroup::Opponents
                        | spellwake_engine::program::DamageGroup::Creatures
                        | spellwake_engine::program::DamageGroup::Players
                        | spellwake_engine::program::DamageGroup::CreaturesWithoutFlying
                        | spellwake_engine::program::DamageGroup::CreaturesExcept(_)
                        | spellwake_engine::program::DamageGroup::CreaturesOfSubtype(_)
                        | spellwake_engine::program::DamageGroup::Filtered(_)
                        | spellwake_engine::program::DamageGroup::FilteredAndPlayers { .. }
                        | spellwake_engine::program::DamageGroup::AffectedPlayers(_)
                )
        )
        }
        _ => false,
    }
}

fn is_supported_inline_replacement_body(body: &ExecutableBody) -> bool {
    is_supported_inline_replacement_body_with(body, false)
}

fn is_supported_inline_replacement_body_with(
    body: &ExecutableBody,
    allow_trigger_subject: bool,
) -> bool {
    use spellwake_engine::{
        characteristics::StaticContinuousAbility as Sca,
        program::TemporaryRuleKind as Trk,
        token::{TokenRecipients, TokenSize},
        toolbox::{
            ContinuousPayload, CounterOp, DamageSourceQuery, ObjectMutation, PromptDomain,
            TapStateOp, ZoneController, ZoneDest,
        },
    };
    let query_ok = |q: &spellwake_engine::toolbox::ObjectQuery| {
        is_supported_inline_object_query_with(q, allow_trigger_subject)
    };
    if body.target != BodyTarget::None || body.instructions.is_empty() {
        return false;
    }
    body.instructions.iter().all(|ins| match ins {
        Instruction::BranchCondition { condition, .. } => {
            is_supported_inline_condition_with(condition, allow_trigger_subject)
        }
        Instruction::Jump { .. }
        | Instruction::OptionalSequence { .. }
        | Instruction::DrawCards(_)
        | Instruction::AdjustLife(_)
        | Instruction::MutatePlayer(_)
        | Instruction::UpdateStateTrack { .. }
        | Instruction::EmitReflexiveTrigger { .. } => true,
        Instruction::SetObjectTag { query, .. } => query_ok(query),
        Instruction::RepeatLoop(spec) => {
            spec.continue_if.is_none()
                && spec.optional_repeat_by.is_none()
                && is_supported_inline_replacement_body_with(&spec.body, allow_trigger_subject)
        }
        Instruction::BindEnv { value, .. } => !matches!(
            value.as_ref(),
            spellwake_engine::toolbox::ExecValue::ObjectSnapshots(_)
                | spellwake_engine::toolbox::ExecValue::Piles(_)
                | spellwake_engine::toolbox::ExecValue::Targets(_)
        ),
        Instruction::ForEach { query, body, .. } => {
            query_ok(query) && is_supported_inline_replacement_body_with(body, allow_trigger_subject)
        }
        Instruction::ForEachPlayerQuery { selector, body, .. } => {
            is_supported_inline_player_selector(selector)
                && is_supported_inline_replacement_body_with(body, allow_trigger_subject)
        }
        Instruction::PromptChoice(spec) => {
            is_supported_inline_player_selector(&spec.chooser)
                && spec
                    .option_branches
                    .iter()
                    .all(|b| is_supported_inline_replacement_body_with(b, allow_trigger_subject))
                && match &spec.domain {
                    PromptDomain::Objects { query, .. } => query_ok(query),
                    PromptDomain::Players { selector, .. } => {
                        is_supported_inline_player_selector(selector)
                    }
                    PromptDomain::Options { .. }
                    | PromptDomain::Number { .. }
                    | PromptDomain::Color { .. }
                    | PromptDomain::CardType { .. }
                    | PromptDomain::Subtype { .. }
                    | PromptDomain::CardName { .. }
                    | PromptDomain::YesNo { .. }
                    | PromptDomain::Text { .. }
                    | PromptDomain::Letter { .. }
                    | PromptDomain::Artist
                    | PromptDomain::PrintedCounterKind => true,
                    _ => false,
                }
        }
        Instruction::DealDamage(spec) => {
            let source_ok = match &spec.source {
                DamageSourceQuery::EntrySource => true,
                DamageSourceQuery::Objects(q) => query_ok(q),
            };
            source_ok
                && is_supported_inline_damage_recipients_with(
                    &spec.recipients,
                    allow_trigger_subject,
                )
        }
        Instruction::ZoneOp(spec) => {
            is_supported_inline_zone_selection(&spec.selection)
                && query_ok(&spec.source)
                && spec
                    .shuffle_library
                    .as_ref()
                    .is_none_or(is_supported_inline_player_selector)
                && match &spec.destination {
                    ZoneDest::None
                    | ZoneDest::RevealOnly
                    | ZoneDest::Graveyard { .. }
                    | ZoneDest::Hand => true,
                    ZoneDest::Battlefield {
                        controller,
                        attacking: false,
                        face_down: None,
                        attach_to,
                        ..
                    } => {
                        let ctrl_ok = match controller {
                            ZoneController::Owner => true,
                            ZoneController::Player(p) => is_supported_inline_player_selector(p),
                        };
                        ctrl_ok && attach_to.as_deref().is_none_or(query_ok)
                    }
                    ZoneDest::LookOnly { viewer } => is_supported_inline_player_selector(viewer),
                    ZoneDest::Exile {
                        delayed_return: None,
                        viewer,
                        ..
                    } => viewer
                        .as_ref()
                        .is_none_or(is_supported_inline_player_selector),
                    ZoneDest::Library { position } => matches!(
                        position,
                        LibraryOrderPos::Top
                            | LibraryOrderPos::Bottom
                            | LibraryOrderPos::BottomRandom
                            | LibraryOrderPos::ShuffleInto
                            | LibraryOrderPos::ShuffleIntoTransformed
                            | LibraryOrderPos::NthFromTop(_)
                    ),
                    _ => false,
                }
        }
        Instruction::MutateObject(spec) => {
            is_supported_inline_zone_selection(&spec.selection)
                && query_ok(&spec.source)
                && matches!(
                    &spec.op,
                    ObjectMutation::Counters(
                        CounterOp::Add { .. } | CounterOp::Remove { .. } | CounterOp::Clear { .. }
                    ) | ObjectMutation::TapState(TapStateOp::Set(_))
                        | ObjectMutation::Orientation(
                            spellwake_engine::toolbox::OrientationOp::TurnFaceDown
                                | spellwake_engine::toolbox::OrientationOp::Transform
                        )
                        | ObjectMutation::Regenerate
                        | ObjectMutation::RemoveAllMarkedDamage
                        | ObjectMutation::Attach(
                            spellwake_engine::toolbox::AttachOp::ToObject { ability: None, .. }
                                | spellwake_engine::toolbox::AttachOp::ToPlayer { .. }
                        )
                        | ObjectMutation::Control(
                            spellwake_engine::toolbox::ControlOp::Gain { .. }
                        )
                        | ObjectMutation::StateMarker(
                            spellwake_engine::toolbox::ObjectStateMarkerOp::PutSticker {
                                kind: spellwake_engine::toolbox::StickerKind::Name
                                    | spellwake_engine::toolbox::StickerKind::Art
                                    | spellwake_engine::toolbox::StickerKind::Ability
                                    | spellwake_engine::toolbox::StickerKind::PowerToughness,
                                ..
                            }
                            | spellwake_engine::toolbox::ObjectStateMarkerOp::StoreChosenDieResults {
                                ..
                            }
                            | spellwake_engine::toolbox::ObjectStateMarkerOp::SetBackFaceFromExiled {
                                ..
                            }
                        )
                ) && match &spec.op {
                    ObjectMutation::Control(
                        spellwake_engine::toolbox::ControlOp::Gain { controller, duration },
                    ) => {
                        is_supported_inline_player_selector(controller)
                            && matches!(
                                duration,
                                spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn
                                    | spellwake_engine::characteristics::ResolvedDuration::UntilEndOfCombat
                                    | spellwake_engine::characteristics::ResolvedDuration::NoStatedDuration
                                    | spellwake_engine::characteristics::ResolvedDuration::WhileControllingAbilitySource
                            )
                    }
                    ObjectMutation::StateMarker(
                        spellwake_engine::toolbox::ObjectStateMarkerOp::SetBackFaceFromExiled {
                            source,
                            ..
                        },
                    ) => query_ok(source),
                    _ => true,
                }
        }
        Instruction::SearchLibrary { .. } => true,
        Instruction::ApplyContinuous(spec) => {
            if let Some(emblem_players) = &spec.as_emblem {
                return is_supported_inline_player_selector(emblem_players)
                    && matches!(
                        &spec.payload,
                        ContinuousPayload::Emblem(_) | ContinuousPayload::Static(_)
                    );
            }
            match &spec.payload {
                ContinuousPayload::TemporaryRule(rule) => {
                    matches!(
                        rule.as_ref(),
                        Trk::DamageCantBePrevented | Trk::ZoneCastPermission { .. }
                    ) || matches!(
                        rule.as_ref(),
                        Trk::TemporaryStatic {
                            ability,
                            condition: None,
                            ..
                        } if matches!(
                            ability.as_ref(),
                            Sca::DrawRule { .. } | Sca::EventReplacement { .. }
                        )
                    )
                }
                ContinuousPayload::PlayPermission { player, .. } => {
                    spec.condition.is_none()
                        && spec.as_emblem.is_none()
                        && is_supported_inline_player_selector(player)
                        && spec.selector.as_ref().is_some_and(query_ok)
                }
                ContinuousPayload::BecomeCopy { donor, .. } => query_ok(donor),
                ContinuousPayload::ExchangeTextBox { other } => {
                    spec.condition.is_none()
                        && spec.as_emblem.is_none()
                        && !spec.one_shot
                        && spec.selector.as_ref().is_some_and(query_ok)
                        && other.as_deref().is_none_or(query_ok)
                }
                ContinuousPayload::ResolvedParts(parts_spec) => {
                    spec.condition.is_none()
                        && spec.as_emblem.is_none()
                        && !spec.one_shot
                        && matches!(
                            spec.duration,
                            spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn
                                | spellwake_engine::characteristics::ResolvedDuration::NoStatedDuration
                                | spellwake_engine::characteristics::ResolvedDuration::WhileControllingAbilitySource
                        )
                        && spec.selector.as_ref().is_some_and(query_ok)
                        && !parts_spec.0.is_empty()
                        && parts_spec.0.iter().all(|part| {
                            matches!(
                                part,
                                spellwake_engine::characteristics::ResolvedPartSpec::Abilities(_)
                                    | spellwake_engine::characteristics::ResolvedPartSpec::Type(_)
                                    | spellwake_engine::characteristics::ResolvedPartSpec::SetPT(_)
                                    | spellwake_engine::characteristics::ResolvedPartSpec::SetPTExpr { .. }
                                    | spellwake_engine::characteristics::ResolvedPartSpec::SetPower(_)
                                    | spellwake_engine::characteristics::ResolvedPartSpec::SetToughness(_)
                                    | spellwake_engine::characteristics::ResolvedPartSpec::ModifyPT(_)
                                    | spellwake_engine::characteristics::ResolvedPartSpec::Color(_)
                                    | spellwake_engine::characteristics::ResolvedPartSpec::BlockingRestriction(_)
                            )
                        })
                }
                _ => false,
            }
        }
        Instruction::CreateTokens { creations } => creations.iter().all(|c| {
            matches!(
                c.base_size,
                None | Some(
                    TokenSize::AtCreation(_)
                        | TokenSize::AtCreationPair { .. }
                        | TokenSize::AbilitySourceCounters(_)
                )
            ) && matches!(
                c.recipients,
                TokenRecipients::Controller
                    | TokenRecipients::EachPlayer
                    | TokenRecipients::EachOpponent
                    | TokenRecipients::Player(_)
            )
        }),
        Instruction::ScheduleDelayedEventTrigger {
            expires,
            bind_target,
            bind_player_target,
            bind_objects,
            bind_env_objects,
            ..
        } => {
            !*bind_target
                && !*bind_player_target
                && bind_objects.as_deref().is_none_or(query_ok)
                && bind_env_objects.iter().all(|(_, q)| query_ok(q))
                && matches!(
                    expires,
                    spellwake_engine::characteristics::ResolvedDuration::NoStatedDuration
                        | spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn
                        | spellwake_engine::characteristics::ResolvedDuration::UntilEndOfCombat
                        | spellwake_engine::characteristics::ResolvedDuration::WhileObjectInZone { .. }
                )
        }
        _ => false,
    })
}

fn is_exile_that_many_top_library_rider(rider: &[v2::Effect]) -> bool {
    let [
        v2::Effect::ZoneOp {
            actor: v2::PlayerRef::You,
            op:
                v2::ZoneOpKind::Exile {
                    face_down: false,
                    counters: None,
                },
            subject,
            from,
            to,
            modifiers,
            except: None,
            count:
                Some(v2::CountSpec {
                    count:
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::ThatMany
                            | v2::PriorActionKind::DamagePreventedThisWay,
                        ),
                    up_to: false,
                    any_number: false,
                }),
        },
    ] = rider
    else {
        return false;
    };
    if modifiers.tapped
        || modifiers.attacking
        || modifiers.face_down
        || modifiers.transformed
        || modifiers.with_counter.is_some()
        || modifiers.attached_to.is_some()
    {
        return false;
    }
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Exile
    {
        return false;
    }
    let is_own_library = |z: &v2::ZoneRef| {
        z.zone == v2::ZoneKind::Library
            && matches!(z.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
    };
    let from_own_lib = matches!(from.as_slice(), [z] if is_own_library(z));
    let v2::SubjectRef::Group(f) = subject else {
        return false;
    };
    let subj_own_lib = matches!(f.zones.as_slice(), [z] if is_own_library(z));
    if !from_own_lib && !subj_own_lib {
        return false;
    }
    if (!from.is_empty() && !from_own_lib) || (!f.zones.is_empty() && !subj_own_lib) {
        return false;
    }
    f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
        && !f.any_permanent
        && !f.any_spell
        && !f.is_ability
}

fn build_modify_damage_ability(
    static_cond: Option<spellwake_engine::toolbox::ConditionExpr>,
    source: Option<ObjectFilter>,
    source_controller: PlayerRelation,
    recipient: StaticDamageRecipient,
    kind: StaticDamageKind,
    op: StaticDamageOp,
    ctx: &mut LowerCtx<'_>,
) -> StaticContinuousAbility {
    let rule = match static_cond {
        Some(sc) => StaticDamageRule::ConditionalModifyDamage {
            condition: Box::new(sc),
            source,
            source_controller,
            recipient,
            kind,
            op,
        },
        None => StaticDamageRule::ModifyDamage {
            source,
            source_controller,
            recipient,
            kind,
            op,
        },
    };
    StaticContinuousAbility::DamageRule {
        id: ctx.alloc_static_id(),
        rule,
    }
}

fn try_lower_damage_event_instead(
    event: &v2::TriggerEvent,
    instead: &[v2::Effect],
    static_cond: Option<spellwake_engine::toolbox::ConditionExpr>,
    is_self_creature: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<
    Option<(
        StaticContinuousAbility,
        Option<spellwake_engine::toolbox::ConditionExpr>,
    )>,
> {
    let (damage_kind, event_source, event_target) = match event {
        v2::TriggerEvent::DealsDamage {
            combat_only,
            noncombat_only,
            source,
            target,
        } => {
            if *combat_only && *noncombat_only {
                return Ok(None);
            }
            let kind = if *combat_only {
                StaticDamageKind::CombatOnly
            } else if *noncombat_only {
                StaticDamageKind::NoncombatOnly
            } else {
                StaticDamageKind::Any
            };
            (kind, source.as_ref(), target.as_ref())
        }
        v2::TriggerEvent::DealtDamage {
            subject,
            combat_only,
        } => {
            let kind = if *combat_only {
                StaticDamageKind::CombatOnly
            } else {
                StaticDamageKind::Any
            };
            (kind, None, Some(subject))
        }
        _ => return Ok(None),
    };

    // 1. Subtype combat damage to player replaced by mill (e.g. Undead Alchemist).
    if damage_kind == StaticDamageKind::CombatOnly
        && let Some(src) = event_source
        && let Some(v2::SubjectRef::Player(v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer)) =
            event_target
        && let Some(subtype) = extract_plain_controlled_creature_subtype(src, ctx)
        && let [
            v2::Effect::ZoneOp {
                actor: v2::PlayerRef::ThatPlayer,
                op: v2::ZoneOpKind::Mill,
                count:
                    Some(v2::CountSpec {
                        count: v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany),
                        up_to: false,
                        any_number: false,
                    }),
                except: None,
                ..
            },
        ] = instead
    {
        return Ok(Some((
            StaticContinuousAbility::DamageRule {
                id: ctx.alloc_static_id(),
                rule: StaticDamageRule::ReplaceSubtypeCombatWithMill(subtype),
            },
            static_cond,
        )));
    }

    // 2. Replace damage to a creature with that many -1/-1 counters (e.g. Soul-Scar Mage).
    if let Some(tgt) = event_target
        && is_guaranteed_creature_recipient(tgt, is_self_creature)
        && let [
            v2::Effect::MutateObject {
                subject,
                mutation:
                    v2::ObjectMutation::PutCounters {
                        kind: v2::CounterKind::MinusOneMinusOne,
                        count: v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany),
                    },
                duration: v2::Duration::Instant | v2::Duration::Permanent,
            },
        ] = instead
        && is_recipient_counter_subject(subject, tgt)
    {
        let (src_flt, src_ctrl) = lower_damage_event_source(event_source, ctx)?;
        let recipient = lower_damage_recipient(tgt, ctx)?;
        return Ok(Some((
            build_modify_damage_ability(
                static_cond,
                src_flt,
                src_ctrl,
                recipient,
                damage_kind,
                StaticDamageOp::ReplaceWithMinusOneCounters,
                ctx,
            ),
            None,
        )));
    }

    // 2b. Damage redirect (`If <src> would deal damage to <from>, it deals that damage to <to> instead`, e.g. Harsh Judgment).
    if damage_kind != StaticDamageKind::NoncombatOnly
        && let [
            v2::Effect::DealDamage {
                source: dmg_src,
                target: dmg_tgt,
                amount:
                    v2::ValueExpr::PriorActionCount(
                        v2::PriorActionKind::ThatMany | v2::PriorActionKind::DealtDamageThisWay,
                    ),
                divided_by: None,
            },
        ] = instead
        && (is_replaced_event_anaphora(dmg_src)
            || matches!(
                dmg_src,
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell)
            ))
        && let Ok(to) = lower_damage_redirect_target(dmg_tgt, ctx)
    {
        let src_flt = match event_source {
            None => None,
            Some(v2::SubjectRef::SelfObject) => Some(ObjectFilter::self_object()),
            Some(v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
            )) => Some(ObjectFilter::creature().attached_to_self()),
            Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedPermanent)) => {
                Some(ObjectFilter::any().attached_to_self())
            }
            Some(v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)) => {
                if f.is_empty() {
                    None
                } else {
                    Some(lower_object_filter(f, ctx)?)
                }
            }
            Some(_) => {
                return Err(LoweringError::Unsupported("v2:replacement-damage-source"));
            }
        };
        let from = match event_target {
            Some(t) => lower_damage_recipient(t, ctx)?,
            None => StaticDamageRecipient::Any,
        };
        return Ok(Some((
            StaticContinuousAbility::DamageRule {
                id: ctx.alloc_static_id(),
                rule: StaticDamageRule::RedirectDamage {
                    source: src_flt,
                    from,
                    to,
                    combat_only: damage_kind == StaticDamageKind::CombatOnly,
                    optional: false,
                },
            },
            static_cond,
        )));
    }

    // 2c. Replace damage to a permanent with that many permanent counters on it (e.g. Phytohydra).
    if let Some(tgt) = event_target
        && !matches!(tgt, v2::SubjectRef::Player(_))
        && let [
            v2::Effect::MutateObject {
                subject,
                mutation:
                    v2::ObjectMutation::PutCounters {
                        kind: ck,
                        count:
                            v2::ValueExpr::PriorActionCount(
                                prior_kind @ (v2::PriorActionKind::ThatMany
                                | v2::PriorActionKind::DealtDamageThisWay
                                | v2::PriorActionKind::DamagePreventedThisWay),
                            ),
                    },
                duration: v2::Duration::Instant | v2::Duration::Permanent,
            },
        ] = instead
        && is_recipient_counter_subject(subject, tgt)
    {
        let ek = lower_counter_kind(ck)?;
        if ek.is_permanent() {
            let (src_flt, src_ctrl) = lower_damage_event_source(event_source, ctx)?;
            let recipient = lower_damage_recipient(tgt, ctx)?;
            return Ok(Some((
                build_modify_damage_ability(
                    static_cond,
                    src_flt,
                    src_ctrl,
                    recipient,
                    damage_kind,
                    StaticDamageOp::PreventAndFollowup {
                        mode: DamagePreventMode::All,
                        followup: DamagePreventFollowup::PutCountersOnRecipient {
                            kind: ek,
                            per_prevented: true,
                            use_attempted: !matches!(
                                prior_kind,
                                v2::PriorActionKind::DamagePreventedThisWay
                            ),
                        },
                    },
                    ctx,
                ),
                None,
            )));
        }
    }

    let prev_target_matches =
        |prev_target: &Option<v2::SubjectRef>| match (prev_target, event_target) {
            (None, _) => true,
            (Some(pt), Some(et)) => {
                pt == et
                    || matches!(
                        pt,
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                        )
                    )
            }
            _ => false,
        };

    // 3. Explicit prevention (`PreventDamage`) with optional inline followup
    // (e.g. Stormwild Capridor, Purity).
    if let Some((
        v2::Effect::PreventDamage {
            amount: None,
            combat_only: prev_combat,
            source: None,
            target: prev_target,
            duration: v2::Duration::Instant | v2::Duration::Permanent,
            ..
        },
        rest,
    )) = instead.split_first()
    {
        let kind_ok = !*prev_combat || damage_kind == StaticDamageKind::CombatOnly;
        let target_matches = prev_target_matches(prev_target);
        if kind_ok && target_matches {
            let (src_flt, src_ctrl) = lower_damage_event_source(event_source, ctx)?;
            let recipient = match event_target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            if rest.is_empty() {
                return Ok(Some((
                    build_modify_damage_ability(
                        static_cond,
                        src_flt,
                        src_ctrl,
                        recipient,
                        damage_kind,
                        StaticDamageOp::PreventAll,
                        ctx,
                    ),
                    None,
                )));
            }
            if let Some(tgt) = event_target
                && !matches!(tgt, v2::SubjectRef::Player(_))
                && let [
                    v2::Effect::MutateObject {
                        subject,
                        mutation:
                            v2::ObjectMutation::PutCounters {
                                kind: ck,
                                count:
                                    v2::ValueExpr::PriorActionCount(
                                        prior_kind @ (v2::PriorActionKind::DamagePreventedThisWay
                                        | v2::PriorActionKind::ThatMany),
                                    ),
                            },
                        duration: v2::Duration::Instant | v2::Duration::Permanent,
                    },
                ] = rest
                && is_recipient_counter_subject(subject, tgt)
            {
                let ek = lower_counter_kind(ck)?;
                if ek.is_permanent() {
                    return Ok(Some((
                        build_modify_damage_ability(
                            static_cond,
                            src_flt,
                            src_ctrl,
                            recipient,
                            damage_kind,
                            StaticDamageOp::PreventAndFollowup {
                                mode: DamagePreventMode::All,
                                followup: DamagePreventFollowup::PutCountersOnRecipient {
                                    kind: ek,
                                    per_prevented: true,
                                    use_attempted: matches!(
                                        prior_kind,
                                        v2::PriorActionKind::ThatMany
                                    ),
                                },
                            },
                            ctx,
                        ),
                        None,
                    )));
                }
            }
            let prev_dmg_event = ctx.trigger_damage_event;
            ctx.trigger_damage_event = Some(EventValueKind::DamageAttemptedThisWay);
            let lowered_rest = lower_effect_body(rest, ctx);
            ctx.trigger_damage_event = prev_dmg_event;
            if let Ok(mut body) = lowered_rest {
                normalize_inline_replacement_body(&mut body);
                if is_supported_inline_replacement_body(&body) {
                    return Ok(Some((
                        build_modify_damage_ability(
                            static_cond,
                            src_flt,
                            src_ctrl,
                            recipient,
                            damage_kind,
                            StaticDamageOp::PreventAndFollowup {
                                mode: DamagePreventMode::All,
                                followup: DamagePreventFollowup::InlineBody(Box::new(body)),
                            },
                            ctx,
                        ),
                        None,
                    )));
                }
            }
        }
    }

    // 3b. Damage multiplier (`it deals double that damage instead`, e.g. Solphim, The Rollercrusher Ride).
    if let [
        v2::Effect::DealDamage {
            amount: v2::ValueExpr::Mul(lhs, rhs),
            ..
        },
    ] = instead
    {
        let mult_factor = match (lhs.as_ref(), rhs.as_ref()) {
            (
                v2::ValueExpr::Const(k),
                v2::ValueExpr::PriorActionCount(
                    v2::PriorActionKind::DealtDamageThisWay | v2::PriorActionKind::ThatMany,
                ),
            )
            | (
                v2::ValueExpr::PriorActionCount(
                    v2::PriorActionKind::DealtDamageThisWay | v2::PriorActionKind::ThatMany,
                ),
                v2::ValueExpr::Const(k),
            ) => u8::try_from(*k).ok().filter(|&v| v >= 2),
            _ => None,
        };
        if let Some(factor) = mult_factor {
            let (src_flt, src_ctrl) = lower_damage_event_source(event_source, ctx)?;
            let recipient = match event_target {
                Some(t) => lower_damage_recipient(t, ctx)?,
                None => StaticDamageRecipient::Any,
            };
            return Ok(Some((
                build_modify_damage_ability(
                    static_cond,
                    src_flt,
                    src_ctrl,
                    recipient,
                    damage_kind,
                    StaticDamageOp::Multiply(factor),
                    ctx,
                ),
                None,
            )));
        }
    }

    // 4. Fixed or dynamic prevention cap (`PreventDamage { amount: Some(...) }`, optionally wrapped in `Optional`).
    let unwrapped_instead = match instead {
        [
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body,
            },
        ] => body.as_slice(),
        other => other,
    };
    let prevent_cap_expr = match unwrapped_instead {
        [
            v2::Effect::PreventDamage {
                amount: Some(amt),
                combat_only: prev_combat,
                source: None,
                target: prev_target,
                duration: v2::Duration::Instant | v2::Duration::Permanent,
                ..
            },
        ] if (!*prev_combat || damage_kind == StaticDamageKind::CombatOnly)
            && prev_target_matches(prev_target) =>
        {
            Some(amt)
        }
        [
            v2::Effect::BindVariable {
                var: v2::VarName::X,
                expr,
                body,
            },
        ] => match body.as_slice() {
            [
                v2::Effect::PreventDamage {
                    amount: Some(v2::ValueExpr::Var(v2::VarName::X)),
                    combat_only: prev_combat,
                    source: None,
                    target: prev_target,
                    duration: v2::Duration::Instant | v2::Duration::Permanent,
                    ..
                },
            ] if (!*prev_combat || damage_kind == StaticDamageKind::CombatOnly)
                && prev_target_matches(prev_target) =>
            {
                Some(expr)
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(amt_expr) = prevent_cap_expr {
        let op = if let Some(n) = lower_value_const(amt_expr) {
            let n_u8 =
                u8::try_from(n)
                    .ok()
                    .filter(|&v| v > 0)
                    .ok_or(LoweringError::Unsupported(
                        "v2:replacement-prevent-fixed-nonpositive",
                    ))?;
            StaticDamageOp::PreventUpTo(n_u8)
        } else {
            let ve = lower_value_expr(amt_expr, ctx)?;
            if !ve.is_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-prevent-fixed-nonworld",
                ));
            }
            StaticDamageOp::PreventUpToExpr(Box::new(ve))
        };
        let (src_flt, src_ctrl) = lower_damage_event_source(event_source, ctx)?;
        let recipient = match event_target {
            Some(t) => lower_damage_recipient(t, ctx)?,
            None => StaticDamageRecipient::Any,
        };
        return Ok(Some((
            build_modify_damage_ability(
                static_cond,
                src_flt,
                src_ctrl,
                recipient,
                damage_kind,
                op,
                ctx,
            ),
            None,
        )));
    }

    // 5. General non-optional inline damage replacement body (CR 614.1 / 615.1, e.g. Force Bubble,
    // Szadek, Lord of Secrets, Crumbling Sanctuary).
    if !instead.is_empty()
        && !matches!(
            instead.first(),
            Some(v2::Effect::PreventDamage { .. } | v2::Effect::Optional { .. })
        )
    {
        let prev_dmg_event = ctx.trigger_damage_event;
        let prev_last_player = ctx.last_player_target;
        ctx.trigger_damage_event = Some(EventValueKind::DamagePreventedThisWay);
        if matches!(event_target, Some(v2::SubjectRef::Player(_))) {
            ctx.last_player_target = Some(ResolvingPlayer::TriggerSubjectController);
        }
        let lowered = lower_effect_body(instead, ctx);
        ctx.trigger_damage_event = prev_dmg_event;
        ctx.last_player_target = prev_last_player;
        if let Ok(mut body) = lowered {
            normalize_inline_replacement_body(&mut body);
            if body.target == BodyTarget::None && is_supported_inline_replacement_body(&body) {
                let (src_flt, src_ctrl) = lower_damage_event_source(event_source, ctx)?;
                let recipient = match event_target {
                    Some(t) => lower_damage_recipient(t, ctx)?,
                    None => StaticDamageRecipient::Any,
                };
                return Ok(Some((
                    build_modify_damage_ability(
                        static_cond,
                        src_flt,
                        src_ctrl,
                        recipient,
                        damage_kind,
                        StaticDamageOp::ReplaceWithBody(Box::new(body)),
                        ctx,
                    ),
                    None,
                )));
            }
        }
    }

    Ok(None)
}

fn try_lower_temp_exile_replacement(
    event: &v2::TriggerEvent,
    instead: &[v2::Effect],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<TemporaryRuleKind>> {
    let [
        v2::Effect::ZoneOp {
            op:
                v2::ZoneOpKind::Exile {
                    face_down: false,
                    counters: None,
                },
            subject: dest_subject,
            from,
            to,
            modifiers,
            except,
            count,
            ..
        },
    ] = instead
    else {
        return Ok(None);
    };
    if !from.is_empty()
        || to.is_some()
        || except.is_some()
        || count.is_some()
        || !crate::v2_lowering::effect::is_empty_entry_modifiers(modifiers)
    {
        return Ok(None);
    }
    if !is_replaced_event_anaphora(dest_subject) {
        return Ok(None);
    }
    match event {
        v2::TriggerEvent::Dies { subject } => {
            let eff_subj = lower_replacement_effect_subject(subject, ctx)?;
            Ok(Some(TemporaryRuleKind::exile_if_dies(eff_subj)))
        }
        v2::TriggerEvent::ZoneChange {
            from: Some(v2::ZoneKind::Battlefield),
            exclude_from: None,
            to: None,
            subject,
            ..
        } => {
            let eff_subj = lower_replacement_effect_subject(subject, ctx)?;
            Ok(Some(TemporaryRuleKind::exile_if_leaves_battlefield(
                eff_subj,
            )))
        }
        _ => Ok(None),
    }
}

fn lower_replacement_effect_subject(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EffectSubject> {
    match subject {
        v2::SubjectRef::SelfObject => Ok(EffectSubject::AbilitySource),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject,
        ) => Ok(EffectSubject::TargetObject),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThoseCreatures,
        ) => Ok(EffectSubject::LastMoved),
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
            Ok(EffectSubject::Matching(lower_object_filter(f, ctx)?))
        }
        _ => Err(LoweringError::Unsupported(
            "v2:temp-exile-replacement-subject",
        )),
    }
}

/// Strip an exhaustive `AnyOf([permanent, spell, card (not on the battlefield)])` predicate
/// (e.g. Sanctifier en-Vec: "a black or red permanent, spell, or card not on the battlefield")
/// when lowering a graveyard-from-anywhere replacement with `ZoneObjectKind::Either`.
fn strip_exhaustive_object_kind_any_of(f: &v2::ObjectFilter) -> Option<v2::ObjectFilter> {
    let is_plain_kind_branch = |b: &v2::ObjectFilter| {
        b.all_types.is_empty()
            && b.any_types.is_empty()
            && b.forbidden_types.is_empty()
            && b.required_supertypes.is_empty()
            && b.forbidden_supertypes.is_empty()
            && b.subtypes.is_empty()
            && b.forbidden_subtypes.is_empty()
            && b.any_colors.is_empty()
            && b.forbidden_colors.is_empty()
            && b.color_arity.is_none()
            && b.controller.is_none()
            && b.owner.is_none()
            && b.zones.is_empty()
            && b.combat.is_none()
            && b.tapped.is_none()
            && b.token.is_none()
            && b.required_keywords.is_empty()
            && b.forbidden_keywords.is_empty()
            && b.stat_bounds.is_empty()
            && b.predicates.is_empty()
            && !b.is_ability
    };
    let idx = f.predicates.iter().position(|pred| {
        let v2::FilterPredicate::AnyOf(branches) = pred else {
            return false;
        };
        if branches.len() != 3 {
            return false;
        }
        let mut has_perm = false;
        let mut has_spell = false;
        let mut has_card = false;
        for b in branches {
            if !is_plain_kind_branch(b) {
                return false;
            }
            if b.any_permanent && !b.any_spell && !b.any_card && b.flags.is_empty() {
                has_perm = true;
            } else if b.any_spell && !b.any_permanent && !b.any_card && b.flags.is_empty() {
                has_spell = true;
            } else if b.any_card
                && !b.any_permanent
                && !b.any_spell
                && (b.flags.is_empty() || b.flags == v2::FilterFlags::NOT_ON_BATTLEFIELD)
            {
                has_card = true;
            } else {
                return false;
            }
        }
        has_perm && has_spell && has_card
    })?;
    let mut cleaned = f.clone();
    cleaned.predicates.remove(idx);
    Some(cleaned)
}

fn try_lower_zone_replacement(
    event: &v2::TriggerEvent,
    instead: &[v2::Effect],
    is_permanent: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(ZoneReplacementAbility, Option<ZoneReplacementExtra>)>> {
    if instead.is_empty() {
        return Ok(None);
    }
    let mut exclude_from_zone: Option<spellwake_engine::program::SourceZoneKind> = None;
    let (subject_ir, orig_dest, actions, mut objects) = match event {
        v2::TriggerEvent::Dies { subject } => (
            subject,
            PublicZoneDestination::Graveyard,
            ZoneActionPredicate::OneOf(BTreeSet::from([
                ZoneActionKind::EffectDestroy,
                ZoneActionKind::EffectSacrifice,
                ZoneActionKind::SacrificeCost,
                ZoneActionKind::StateBased,
            ])),
            ZoneObjectKind::Either,
        ),
        v2::TriggerEvent::ZoneChange {
            from: None,
            exclude_from,
            to: Some(dest_zone @ (v2::ZoneKind::Graveyard | v2::ZoneKind::Exile)),
            subject,
            ..
        } => {
            if let Some(excl) = exclude_from {
                exclude_from_zone = Some(match excl {
                    v2::ZoneKind::Battlefield => {
                        spellwake_engine::program::SourceZoneKind::Battlefield
                    }
                    v2::ZoneKind::Graveyard => spellwake_engine::program::SourceZoneKind::Graveyard,
                    v2::ZoneKind::Hand => spellwake_engine::program::SourceZoneKind::Hand,
                    v2::ZoneKind::Exile => spellwake_engine::program::SourceZoneKind::Exile,
                    v2::ZoneKind::CommandZone => spellwake_engine::program::SourceZoneKind::Command,
                    v2::ZoneKind::Stack => spellwake_engine::program::SourceZoneKind::Stack,
                    v2::ZoneKind::Library => spellwake_engine::program::SourceZoneKind::Library,
                    _ => return Ok(None),
                });
            }
            let pub_dest = match dest_zone {
                v2::ZoneKind::Graveyard => PublicZoneDestination::Graveyard,
                v2::ZoneKind::Exile => PublicZoneDestination::Exile,
                _ => unreachable!(),
            };
            (
                subject,
                pub_dest,
                ZoneActionPredicate::Any,
                ZoneObjectKind::Either,
            )
        }
        v2::TriggerEvent::ZoneChange {
            from: Some(v2::ZoneKind::Battlefield),
            exclude_from: None,
            to: Some(v2::ZoneKind::Graveyard),
            subject,
            ..
        } => (
            subject,
            PublicZoneDestination::Graveyard,
            ZoneActionPredicate::OneOf(BTreeSet::from([
                ZoneActionKind::EffectDestroy,
                ZoneActionKind::EffectSacrifice,
                ZoneActionKind::SacrificeCost,
                ZoneActionKind::StateBased,
            ])),
            ZoneObjectKind::Either,
        ),
        v2::TriggerEvent::ForcedDiscard { subject, .. } => (
            subject,
            PublicZoneDestination::Graveyard,
            ZoneActionPredicate::OneOf(BTreeSet::from([ZoneActionKind::EffectDiscard])),
            ZoneObjectKind::Card,
        ),
        _ => return Ok(None),
    };

    // Extract destination replacement from first effect in `instead` (possibly wrapped in Optional
    // or preceded by a pure reveal of the replaced card, e.g. Darksteel Colossus / Progenitus).
    let (choice, raw_effects): (ZoneReplacementChoice, &[v2::Effect]) = match instead {
        [v2::Effect::Optional { body, .. }] if !body.is_empty() => (
            ZoneReplacementChoice::OptionalAffectedPlayer,
            body.as_slice(),
        ),
        slice => (ZoneReplacementChoice::Mandatory, slice),
    };
    let inner_effects = if raw_effects.len() >= 2
        && matches!(
            &raw_effects[0],
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Reveal,
                subject,
                to: None,
                except: None,
                count: None,
                ..
            } if matches!(subject, v2::SubjectRef::SelfObject) || is_replaced_event_anaphora(subject)
        ) {
        &raw_effects[1..]
    } else {
        raw_effects
    };

    let first = &inner_effects[0];
    let self_is_replaced = matches!(subject_ir, v2::SubjectRef::SelfObject);
    let matches_replaced = |s: &v2::SubjectRef| {
        if matches!(s, v2::SubjectRef::SelfObject) {
            self_is_replaced
        } else {
            is_replaced_event_anaphora(s)
        }
    };
    let (replace_with, exile_counters, library_placement) = match first {
        v2::Effect::ZoneOp {
            op:
                v2::ZoneOpKind::Exile {
                    face_down: false,
                    counters,
                },
            subject: dest_subj,
            from,
            to,
            modifiers,
            except,
            count,
            ..
        } if matches_replaced(dest_subj)
            && from.is_empty()
            && to.is_none()
            && except.is_none()
            && count.is_none()
            && crate::v2_lowering::effect::is_empty_entry_modifiers(modifiers) =>
        {
            let ctr = match counters {
                None => None,
                Some((k, v)) => {
                    let ek = lower_counter_kind(k)?;
                    if !ek.is_permanent() {
                        return Err(LoweringError::Unsupported(
                            "v2:zone-replacement-nonpermanent-counter",
                        ));
                    }
                    let n = lower_value_const(v)
                        .and_then(|c| u8::try_from(c).ok())
                        .filter(|&c| c > 0)
                        .ok_or(LoweringError::Unsupported(
                            "v2:zone-replacement-counter-count",
                        ))?;
                    Some((ek, n))
                }
            };
            (PublicZoneDestination::Exile, ctr, None)
        }
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject: dest_subj,
            to: Some(dest),
            ..
        } if matches_replaced(dest_subj) => match dest.zone {
            v2::ZoneKind::Exile => (PublicZoneDestination::Exile, None, None),
            v2::ZoneKind::Hand => (PublicZoneDestination::Hand, None, None),
            v2::ZoneKind::Library => {
                if dest.library_order.is_some()
                    || !matches!(
                        dest.owner,
                        v2::ZoneOwner::Default | v2::ZoneOwner::ItsOwner | v2::ZoneOwner::You
                    )
                {
                    return Ok(None);
                }
                let placement = match dest.library_position {
                    Some(v2::LibraryPosition::Bottom) => {
                        Some(spellwake_engine::program::LibraryPlacement::Bottom)
                    }
                    Some(v2::LibraryPosition::Top) => {
                        Some(spellwake_engine::program::LibraryPlacement::Top)
                    }
                    _ => return Ok(None),
                };
                (PublicZoneDestination::Library, None, placement)
            }
            v2::ZoneKind::Battlefield => (PublicZoneDestination::Battlefield, None, None),
            _ => return Ok(None),
        },
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Shuffle,
            subject: dest_subj,
            to: Some(dest),
            ..
        } if matches_replaced(dest_subj) && dest.zone == v2::ZoneKind::Library => {
            (PublicZoneDestination::Library, None, None)
        }
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject: dest_subj,
            from,
            to: Some(dest),
            modifiers,
            except,
            count,
            ..
        } if matches_replaced(dest_subj)
            && from.is_empty()
            && except.is_none()
            && count.is_none()
            && crate::v2_lowering::effect::is_empty_entry_modifiers(modifiers)
            && dest.zone == v2::ZoneKind::Hand =>
        {
            (PublicZoneDestination::Hand, None, None)
        }
        _ => return Ok(None),
    };

    if replace_with == orig_dest {
        return Ok(None);
    }

    let z_subject = match (event, subject_ir) {
        (v2::TriggerEvent::ForcedDiscard { .. }, v2::SubjectRef::SelfObject) => {
            ZoneReplacementSubject::SourceSelfDiscardByOpponent
        }
        (
            v2::TriggerEvent::ForcedDiscard {
                player: v2::PlayerRef::You,
                ..
            },
            v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
        ) if {
            let mut stripped = f.clone();
            stripped.any_card = false;
            stripped.is_empty()
        } =>
        {
            ZoneReplacementSubject::ControllerDiscardByOpponent
        }
        (_, v2::SubjectRef::SelfObject) => ZoneReplacementSubject::SourceSelf,
        (_, v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)) => {
            let is_unrestricted_card_only = !f.any_card_or_token
                && f.any_card
                && f.token.is_none()
                && objects == ZoneObjectKind::Either
                && {
                    let mut stripped = f.clone();
                    stripped.any_card = false;
                    stripped.is_empty()
                };
            let is_unrestricted_card_or_token = f.is_empty()
                || (f.any_card_or_token
                    && f.token.is_none()
                    && objects == ZoneObjectKind::Either
                    && {
                        let mut stripped = f.clone();
                        stripped.any_card = false;
                        stripped.any_card_or_token = false;
                        stripped.is_empty()
                    });
            if is_unrestricted_card_or_token {
                ZoneReplacementSubject::AnyObject
            } else if is_unrestricted_card_only {
                objects = ZoneObjectKind::Card;
                ZoneReplacementSubject::AnyObject
            } else if f
                .predicates
                .contains(&v2::FilterPredicate::DealtDamageBySelfThisTurn)
            {
                ZoneReplacementSubject::DamagedBySourceThisTurn
            } else {
                let mut cleaned_f = if orig_dest == PublicZoneDestination::Graveyard
                    && actions == ZoneActionPredicate::Any
                    && objects == ZoneObjectKind::Either
                {
                    strip_exhaustive_object_kind_any_of(f)
                } else {
                    None
                };
                let base_f = cleaned_f.as_ref().unwrap_or(f);
                if objects == ZoneObjectKind::Either
                    && base_f.any_card
                    && !base_f.any_card_or_token
                    && !base_f.any_permanent
                    && !base_f.any_spell
                    && base_f.token.is_none()
                {
                    objects = ZoneObjectKind::Card;
                }
                if base_f.flags.contains(v2::FilterFlags::NOT_ON_BATTLEFIELD)
                    && exclude_from_zone.is_none()
                {
                    let mut stripped = base_f.clone();
                    stripped.flags.0 &= !v2::FilterFlags::NOT_ON_BATTLEFIELD.0;
                    exclude_from_zone =
                        Some(spellwake_engine::program::SourceZoneKind::Battlefield);
                    if stripped.any_card && !stripped.any_permanent && !stripped.any_spell {
                        objects = ZoneObjectKind::Card;
                    }
                    cleaned_f = Some(stripped);
                } else if exclude_from_zone.is_none()
                    && let Some(pos) = base_f
                        .predicates
                        .iter()
                        .position(|p| matches!(p, v2::FilterPredicate::NotInZone(_)))
                    && let v2::FilterPredicate::NotInZone(zone_kind) = base_f.predicates[pos]
                {
                    let mapped_excl = match zone_kind {
                        v2::ZoneKind::Battlefield => {
                            Some(spellwake_engine::program::SourceZoneKind::Battlefield)
                        }
                        v2::ZoneKind::Graveyard => {
                            Some(spellwake_engine::program::SourceZoneKind::Graveyard)
                        }
                        v2::ZoneKind::Hand => Some(spellwake_engine::program::SourceZoneKind::Hand),
                        v2::ZoneKind::Exile => {
                            Some(spellwake_engine::program::SourceZoneKind::Exile)
                        }
                        v2::ZoneKind::CommandZone => {
                            Some(spellwake_engine::program::SourceZoneKind::Command)
                        }
                        v2::ZoneKind::Stack => {
                            Some(spellwake_engine::program::SourceZoneKind::Stack)
                        }
                        v2::ZoneKind::Library => {
                            Some(spellwake_engine::program::SourceZoneKind::Library)
                        }
                        _ => None,
                    };
                    if let Some(excl) = mapped_excl {
                        let mut stripped = base_f.clone();
                        stripped.predicates.remove(pos);
                        exclude_from_zone = Some(excl);
                        if stripped.any_card && !stripped.any_permanent && !stripped.any_spell {
                            objects = ZoneObjectKind::Card;
                        }
                        cleaned_f = Some(stripped);
                    }
                }
                let ef = lower_object_filter(cleaned_f.as_ref().unwrap_or(f), ctx)?;
                ZoneReplacementSubject::Matching {
                    filter: Box::new(ef),
                    owner_relation: None,
                }
            }
        }
        _ => return Ok(None),
    };

    // Enforce engine `zone_replacement::validate_ability` scope before emitting.
    if !is_permanent
        && !(matches!(
            z_subject,
            ZoneReplacementSubject::SourceSelf
                | ZoneReplacementSubject::SourceSelfDiscardByOpponent
        ) && orig_dest == PublicZoneDestination::Graveyard
            && matches!(
                replace_with,
                PublicZoneDestination::Exile
                    | PublicZoneDestination::Library
                    | PublicZoneDestination::Hand
            ))
    {
        return Err(LoweringError::Unsupported(
            "v2:zone-replacement-nonpermanent-scope",
        ));
    }
    // Opponent-controlled spell/ability discard replacements (Obstinate Baloth, Loxodon Smiter,
    // Nullhide Ferox, Nephalia Academy) trigger on both effect discards and resolution-time
    // discard costs (CR 118.12, e.g. Ward — Discard a card, Painful Quandary), whereas
    // "If an effect causes you to discard" (Library of Leng) stays EffectDiscard-only.
    let actions = if matches!(
        z_subject,
        ZoneReplacementSubject::SourceSelfDiscardByOpponent
            | ZoneReplacementSubject::ControllerDiscardByOpponent
    ) && actions
        == ZoneActionPredicate::OneOf(BTreeSet::from([ZoneActionKind::EffectDiscard]))
    {
        ZoneActionPredicate::OneOf(BTreeSet::from([
            ZoneActionKind::EffectDiscard,
            ZoneActionKind::DiscardCost,
        ]))
    } else {
        actions
    };
    let is_discard_actions = actions
        == ZoneActionPredicate::OneOf(BTreeSet::from([ZoneActionKind::EffectDiscard]))
        || actions
            == ZoneActionPredicate::OneOf(BTreeSet::from([
                ZoneActionKind::EffectDiscard,
                ZoneActionKind::DiscardCost,
            ]));
    let optional_self_library_any = actions == ZoneActionPredicate::Any
        && choice == ZoneReplacementChoice::OptionalAffectedPlayer
        && z_subject == ZoneReplacementSubject::SourceSelf
        && orig_dest == PublicZoneDestination::Graveyard
        && replace_with == PublicZoneDestination::Library;
    if actions == ZoneActionPredicate::Any
        && choice != ZoneReplacementChoice::Mandatory
        && !optional_self_library_any
    {
        return Err(LoweringError::Unsupported(
            "v2:zone-replacement-optional-any-action",
        ));
    }
    let optional_discard_to_library = choice == ZoneReplacementChoice::OptionalAffectedPlayer
        && orig_dest == PublicZoneDestination::Graveyard
        && is_discard_actions;
    if replace_with == PublicZoneDestination::Library
        && !(matches!(
            orig_dest,
            PublicZoneDestination::Graveyard | PublicZoneDestination::Exile
        ) && (choice == ZoneReplacementChoice::Mandatory
            || (orig_dest == PublicZoneDestination::Graveyard
                && (optional_discard_to_library || optional_self_library_any))))
    {
        return Err(LoweringError::Unsupported(
            "v2:zone-replacement-library-scope",
        ));
    }
    if replace_with == PublicZoneDestination::Battlefield
        && !(matches!(
            z_subject,
            ZoneReplacementSubject::SourceSelf
                | ZoneReplacementSubject::SourceSelfDiscardByOpponent
        ) && orig_dest == PublicZoneDestination::Graveyard
            && is_discard_actions)
    {
        return Err(LoweringError::Unsupported(
            "v2:zone-replacement-battlefield-scope",
        ));
    }

    let mut exile_counters = exile_counters;
    let mut followup_start = 1usize;
    if replace_with == PublicZoneDestination::Exile
        && exile_counters.is_none()
        && let Some(v2::Effect::MutateObject {
            subject: ctr_subj,
            mutation: v2::ObjectMutation::PutCounters { kind, count },
            duration: v2::Duration::Instant | v2::Duration::Permanent,
        }) = inner_effects.get(1)
        && matches_replaced(ctr_subj)
    {
        let ek = lower_counter_kind(kind)?;
        if !ek.is_permanent() {
            return Err(LoweringError::Unsupported(
                "v2:zone-replacement-nonpermanent-counter",
            ));
        }
        let n = lower_value_const(count)
            .and_then(|c| u8::try_from(c).ok())
            .filter(|&c| c > 0)
            .ok_or(LoweringError::Unsupported(
                "v2:zone-replacement-counter-count",
            ))?;
        exile_counters = Some((ek, n));
        followup_start = 2;
    }

    let followup_body = if inner_effects.len() > followup_start {
        let dest_v2_zone = match replace_with {
            PublicZoneDestination::Exile => Some(v2::ZoneKind::Exile),
            PublicZoneDestination::Hand => Some(v2::ZoneKind::Hand),
            PublicZoneDestination::Library => Some(v2::ZoneKind::Library),
            PublicZoneDestination::Battlefield => Some(v2::ZoneKind::Battlefield),
            PublicZoneDestination::Graveyard => Some(v2::ZoneKind::Graveyard),
            PublicZoneDestination::Command => None,
        };
        let prev_moved = ctx
            .last_moved_binding
            .replace(spellwake_engine::toolbox::BindingId::LAST_MOVED);
        let prev_zone = dest_v2_zone.and_then(|zk| {
            ctx.last_zone_put.replace((
                zk,
                crate::v2_lowering::ctx::ZonePutTracker::LastActionSucceeded,
            ))
        });
        let prev_player = ctx.last_player_target.replace(ResolvingPlayer::SourceOwner);
        let body_res = lower_effect_body(&inner_effects[followup_start..], ctx);
        ctx.last_moved_binding = prev_moved;
        if dest_v2_zone.is_some() {
            ctx.last_zone_put = prev_zone;
        }
        ctx.last_player_target = prev_player;
        let body = body_res?;
        if body.target != BodyTarget::None {
            return Err(LoweringError::Unsupported(
                "v2:zone-replacement-targeted-followup",
            ));
        }
        Some(Box::new(body))
    } else {
        None
    };

    let extra =
        if exile_counters.is_some() || library_placement.is_some() || followup_body.is_some() {
            Some(ZoneReplacementExtra {
                exile_counters,
                library_placement,
                followup_body,
            })
        } else {
            None
        };

    Ok(Some((
        ZoneReplacementAbility {
            id: ctx.alloc_replacement_id(),
            actions,
            objects,
            subject: z_subject,
            destination: orig_dest,
            replace_with,
            choice,
            from_zone: None,
            exclude_from_zone,
            cast_from_exile: false,
        },
        extra,
    )))
}

fn try_lower_event_replacement_static(
    event: &v2::TriggerEvent,
    instead: &[v2::Effect],
    condition: Option<spellwake_engine::toolbox::ConditionExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<StaticContinuousAbility>> {
    if condition.is_none()
        && matches!(
            event,
            v2::TriggerEvent::StepBegins {
                step: TurnStepAst::DrawStep,
                owner: v2::StepOwner::Your,
            }
        )
        && matches!(
            instead,
            [v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::SkipNextStep(TurnStepAst::DrawStep),
                ..
            }]
        )
    {
        return Ok(Some(StaticContinuousAbility::DrawRule {
            id: ctx.alloc_static_id(),
            rule: StaticDrawRule::SkipControllerDrawStep,
        }));
    }
    let replaceable = match event {
        v2::TriggerEvent::PlayerAction {
            player,
            action: v2::PlayerTriggerKind::CardDrawn,
        } => ReplaceableEvent::Draw {
            player: lower_world_affected_players(*player, ctx)?,
        },
        v2::TriggerEvent::LifeChanged {
            player,
            gained: true,
            ..
        } => ReplaceableEvent::LifeGain {
            player: lower_world_affected_players(*player, ctx)?,
        },
        v2::TriggerEvent::LifeChanged {
            player,
            gained: false,
            ..
        } => ReplaceableEvent::LifeLoss {
            player: lower_world_affected_players(*player, ctx)?,
        },
        v2::TriggerEvent::PlayerAction {
            player,
            action: v2::PlayerTriggerKind::Scry,
        } => ReplaceableEvent::Scry {
            player: lower_world_affected_players(*player, ctx)?,
        },
        v2::TriggerEvent::PlayerAction {
            player,
            action: v2::PlayerTriggerKind::LosesGame,
        } => ReplaceableEvent::LoseGame {
            player: lower_world_affected_players(*player, ctx)?,
        },
        v2::TriggerEvent::PlayerObjectEvent {
            player,
            kind: v2::PlayerObjectTriggerKind::MillsCard,
            filter: None,
        } => ReplaceableEvent::Mill {
            player: lower_world_affected_players(*player, ctx)?,
        },
        v2::TriggerEvent::NthCardDrawn { player, nth: 1 } => ReplaceableEvent::DrawFiltered {
            player: lower_world_affected_players(*player, ctx)?,
            except_first_in_draw_step: false,
            only_first_each_turn: true,
            only_on_opponent_turn: false,
        },
        v2::TriggerEvent::PlayerObjectEvent {
            player,
            kind: v2::PlayerObjectTriggerKind::CreatesTokens,
            filter,
        } => ReplaceableEvent::CreateTokens {
            player: lower_world_affected_players(*player, ctx)?,
            filter: match filter {
                None => None,
                Some(f) => Some(lower_object_filter(f, ctx)?),
            },
        },
        v2::TriggerEvent::CounterPlaced { subject, kind, .. } => {
            let ek = match kind {
                None | Some(v2::CounterKind::Any) => None,
                Some(k) => Some(lower_counter_kind(k)?),
            };
            match subject {
                v2::SubjectRef::Player(p) => ReplaceableEvent::PutCounters {
                    selector: None,
                    players: Some(lower_world_affected_players(*p, ctx)?),
                    kind: ek,
                    modular_only: false,
                },
                v2::SubjectRef::SelfObject => ReplaceableEvent::PutCounters {
                    selector: Some(ObjectFilter::self_object()),
                    players: None,
                    kind: ek,
                    modular_only: false,
                },
                v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
                    ReplaceableEvent::PutCounters {
                        selector: Some(lower_object_filter(f, ctx)?),
                        players: None,
                        kind: ek,
                        modular_only: false,
                    }
                }
                _ => return Ok(None),
            }
        }
        v2::TriggerEvent::PlayerAction {
            player,
            action: v2::PlayerTriggerKind::CardDiscarded,
        }
        | v2::TriggerEvent::PlayerObjectEvent {
            player,
            kind: v2::PlayerObjectTriggerKind::CardDiscarded,
            filter: None,
        } => ReplaceableEvent::Discard {
            player: lower_world_affected_players(*player, ctx)?,
        },
        v2::TriggerEvent::SubjectState {
            subject,
            event: v2::SubjectTriggerKind::BecomesUntapped,
        } => {
            let filter = match subject {
                v2::SubjectRef::SelfObject => ObjectFilter::self_object(),
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                    lower_object_filter(f, ctx)?
                }
                _ => return Ok(None),
            };
            ReplaceableEvent::Untap {
                filter,
                during_controllers_untap_step: false,
            }
        }
        v2::TriggerEvent::PlayerAction {
            player,
            action: v2::PlayerTriggerKind::Proliferates,
        } => ReplaceableEvent::Proliferate {
            player: lower_world_affected_players(*player, ctx)?,
        },
        v2::TriggerEvent::SubjectState {
            subject,
            event: v2::SubjectTriggerKind::Explores,
        } => {
            let filter = match subject {
                v2::SubjectRef::SelfObject => ObjectFilter::self_object(),
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                    lower_object_filter(f, ctx)?
                }
                _ => return Ok(None),
            };
            ReplaceableEvent::Explore { filter }
        }
        v2::TriggerEvent::StepBegins { step, owner } => {
            let engine_step = lower_step(*step)?;
            let player = match owner {
                v2::StepOwner::Your => AffectedPlayers::One(ResolvingPlayer::Controller),
                v2::StepOwner::EachOpponent | v2::StepOwner::YourOpponents => {
                    AffectedPlayers::EachOpponent
                }
                v2::StepOwner::Each | v2::StepOwner::Next | v2::StepOwner::NextThisTurn => {
                    AffectedPlayers::EachPlayer
                }
                _ => return Ok(None),
            };
            ReplaceableEvent::BeginStep {
                player,
                step: engine_step,
            }
        }
        v2::TriggerEvent::Dies { subject } => {
            let filter = match subject {
                v2::SubjectRef::SelfObject => ObjectFilter::self_object(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
                ) => ObjectFilter::creature().attached_to_self(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedPermanent) => {
                    ObjectFilter::any().attached_to_self()
                }
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                    lower_object_filter(f, ctx)?
                }
                _ => return Ok(None),
            };
            ReplaceableEvent::Destroy { filter }
        }
        v2::TriggerEvent::ZoneChange {
            from: Some(v2::ZoneKind::Battlefield),
            exclude_from: None,
            to: None,
            subject,
            ..
        } => {
            let filter = match subject {
                v2::SubjectRef::SelfObject => ObjectFilter::self_object(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
                ) => ObjectFilter::creature().attached_to_self(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedPermanent) => {
                    ObjectFilter::any().attached_to_self()
                }
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                    lower_object_filter(f, ctx)?
                }
                _ => return Ok(None),
            };
            ReplaceableEvent::LeavesBattlefield { filter }
        }
        _ => return Ok(None),
    };

    let (optional, body_slice): (bool, &[v2::Effect]) = match instead {
        [
            v2::Effect::Optional { body: opt_body, .. },
            v2::Effect::IfPrevious {
                succeeded: true,
                body: follow_body,
            },
        ] if matches!(replaceable, ReplaceableEvent::BeginStep { .. })
            && matches!(
                opt_body.as_slice(),
                [v2::Effect::MutatePlayer {
                    mutation: v2::PlayerMutation::SkipNextStep(_),
                    ..
                }]
            ) =>
        {
            (true, follow_body.as_slice())
        }
        [v2::Effect::Optional { body, .. }] => (true, body.as_slice()),
        slice => (false, slice),
    };
    let body_slice: &[v2::Effect] = if matches!(replaceable, ReplaceableEvent::Explore { .. })
        && body_slice.len() >= 2
        && matches!(
            body_slice.last(),
            Some(v2::Effect::MutateObject {
                mutation: v2::ObjectMutation::KeywordAction {
                    kind: v2::ObjectKeywordAction::Explore,
                    ..
                },
                ..
            })
        ) {
        &body_slice[..body_slice.len() - 1]
    } else {
        body_slice
    };

    // Mill / Draw amount modification: "If <player> would mill/draw one or more cards, they
    // mill/draw that many cards plus <N> instead" (e.g. The Water Crystal, Quantum Riddler).
    // Lower to ModifyAmount so the engine's replacement scaling & CR 616.1 ordering apply cleanly.
    if !optional
        && ((matches!(replaceable, ReplaceableEvent::Mill { .. })
            && matches!(
                body_slice,
                [v2::Effect::ZoneOp {
                    op: v2::ZoneOpKind::Mill,
                    ..
                }]
            ))
            || (matches!(replaceable, ReplaceableEvent::Draw { .. })
                && matches!(
                    body_slice,
                    [v2::Effect::ZoneOp {
                        op: v2::ZoneOpKind::Draw,
                        ..
                    }]
                )))
        && let [
            v2::Effect::ZoneOp {
                count:
                    Some(v2::CountSpec {
                        count: v2::ValueExpr::Add(lhs, rhs),
                        up_to: false,
                        any_number: false,
                    }),
                ..
            },
        ] = body_slice
    {
        let extra = match (lhs.as_ref(), rhs.as_ref()) {
            (v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany), other)
            | (other, v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany)) => {
                Some(other)
            }
            _ => None,
        };
        if let Some(extra_expr) = extra {
            let add = lower_value_expr(extra_expr, ctx)?;
            return Ok(Some(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: replaceable,
                condition: condition.map(Box::new),
                action: StaticReplacementAction::ModifyAmount {
                    add: Box::new(add),
                    multiply: 1,
                },
            }));
        }
    }

    // Abundance: "If you would draw a card, you may instead choose land or nonland and reveal
    // cards from the top of your library until you reveal a card of the chosen kind..."
    if matches!(
        replaceable,
        ReplaceableEvent::Draw {
            player: AffectedPlayers::One(ResolvingPlayer::Controller)
        }
    ) && optional
        && condition.is_none()
        && matches!(
            body_slice.first(),
            Some(v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseNamedOptions(labels),
            }) if labels.len() == 2
                && labels[0].eq_ignore_ascii_case("land")
                && labels[1].eq_ignore_ascii_case("nonland")
        )
    {
        return Ok(Some(StaticContinuousAbility::DrawRule {
            id: ctx.alloc_static_id(),
            rule: spellwake_engine::characteristics::StaticDrawRule::ReplaceWithLandKind,
        }));
    }

    // Mirrormind Crown, Moonlit Meditation, Esix, Fractal Bloom:
    // "The first time you would create one or more tokens ..., you may instead [choose a creature
    // and] create that many tokens that are copies of <attached host / chosen creature>."
    if matches!(replaceable, ReplaceableEvent::CreateTokens { .. }) {
        let donor_query: Option<spellwake_engine::toolbox::ObjectQuery> = match body_slice {
            [
                v2::Effect::CreateToken {
                    controller: v2::PlayerRef::You | v2::PlayerRef::ThatPlayer,
                    count:
                        v2::ValueExpr::Const(1)
                        | v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany),
                    spec: v2::TokenSpec::CopyOf { source, exceptions },
                    modifiers,
                },
            ] if exceptions.is_empty() && *modifiers == v2::EntryModifiers::default() => {
                match source.as_ref() {
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::EquippedCreature
                        | v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EnchantedPermanent,
                    ) => Some(spellwake_engine::toolbox::ObjectQuery::zone(
                        spellwake_engine::toolbox::QueryZone::Battlefield,
                        ObjectFilter::any().attached_to_self(),
                    )),
                    _ => None,
                }
            }
            [
                v2::Effect::PromptChoice {
                    chooser: v2::PlayerRef::You,
                    kind:
                        v2::ChoiceKind::ChooseObject(
                            v2::SubjectRef::Group(f)
                            | v2::SubjectRef::Each(f)
                            | v2::SubjectRef::All(f),
                        ),
                },
                v2::Effect::CreateToken {
                    controller: v2::PlayerRef::You | v2::PlayerRef::ThatPlayer,
                    count:
                        v2::ValueExpr::Const(1)
                        | v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany),
                    spec: v2::TokenSpec::CopyOf { source, exceptions },
                    modifiers,
                },
            ] if matches!(source.as_ref(), v2::SubjectRef::Anaphora(_))
                && exceptions.is_empty()
                && *modifiers == v2::EntryModifiers::default() =>
            {
                let ef = lower_object_filter(f, ctx)?;
                Some(spellwake_engine::toolbox::ObjectQuery::zone(
                    spellwake_engine::toolbox::QueryZone::Battlefield,
                    ef,
                ))
            }
            _ => None,
        };
        if let Some(donor) = donor_query {
            return Ok(Some(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: replaceable,
                condition: condition.map(Box::new),
                action: StaticReplacementAction::ReplaceTokensWithCopyOf {
                    donor: Box::new(donor),
                    optional,
                },
            }));
        }
    }

    if matches!(replaceable, ReplaceableEvent::CreateTokens { .. })
        && !body_slice.is_empty()
        && body_slice.iter().all(|eff| {
            matches!(
                eff,
                v2::Effect::CreateToken {
                    controller: v2::PlayerRef::You | v2::PlayerRef::ThatPlayer,
                    count: v2::ValueExpr::Const(1)
                        | v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany),
                    modifiers,
                    ..
                } if *modifiers == v2::EntryModifiers::default()
            )
        })
    {
        let mut definitions = Vec::with_capacity(body_slice.len());
        let mut all_ok = true;
        for eff in body_slice {
            if let v2::Effect::CreateToken { spec, .. } = eff {
                match lower_static_token_def(spec, ctx) {
                    Ok(def) => definitions.push(def),
                    Err(_) => {
                        all_ok = false;
                        break;
                    }
                }
            }
        }
        if all_ok && !definitions.is_empty() {
            return Ok(Some(StaticContinuousAbility::EventReplacement {
                id: ctx.alloc_static_id(),
                event: replaceable,
                condition: condition.map(Box::new),
                action: StaticReplacementAction::ReplaceTokensWith {
                    definitions,
                    optional,
                },
            }));
        }
    }

    if matches!(replaceable, ReplaceableEvent::Proliferate { .. })
        && !optional
        && body_slice.len() >= 2
        && body_slice.iter().all(|eff| {
            matches!(
                eff,
                v2::Effect::MutatePlayer {
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::Proliferate),
                    ..
                }
            )
        })
    {
        return Ok(Some(StaticContinuousAbility::EventReplacement {
            id: ctx.alloc_static_id(),
            event: replaceable,
            condition: condition.map(Box::new),
            action: StaticReplacementAction::ModifyAmount {
                add: Box::new(spellwake_engine::program::ValueExpr::Literal(0.into())),
                multiply: u8::try_from(body_slice.len()).unwrap_or(2),
            },
        }));
    }

    if let ReplaceableEvent::Untap { filter, .. } = &replaceable
        && !optional
        && let [
            v2::Effect::MutateObject {
                subject,
                mutation:
                    v2::ObjectMutation::PutCounters {
                        kind: counter,
                        count: v2::ValueExpr::Const(n),
                    },
                duration: v2::Duration::Instant,
            },
        ] = body_slice
        && (matches!(
            subject,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
            )
        ) || (matches!(subject, v2::SubjectRef::SelfObject)
            && *filter == ObjectFilter::self_object()))
        && let Ok(n_u8) = u8::try_from(*n)
        && let Some(count) = std::num::NonZeroU8::new(n_u8)
    {
        let kind = lower_counter_kind(counter)?;
        return Ok(Some(StaticContinuousAbility::EventReplacement {
            id: ctx.alloc_static_id(),
            event: replaceable,
            condition: condition.map(Box::new),
            action: StaticReplacementAction::PutCountersInstead { kind, count },
        }));
    }

    let prev_self = ctx.self_antecedent;
    let prev_in_trigger = ctx.in_trigger;
    let prev_last_player = ctx
        .last_player_target
        .replace(ResolvingPlayer::UniqueRelatedPlayer);
    if matches!(replaceable, ReplaceableEvent::Untap { .. }) {
        ctx.self_antecedent = true;
    }
    if matches!(
        replaceable,
        ReplaceableEvent::Destroy { .. } | ReplaceableEvent::LeavesBattlefield { .. }
    ) {
        ctx.in_trigger = true;
    }
    let body_res = lower_effect_body(body_slice, ctx);
    ctx.self_antecedent = prev_self;
    ctx.in_trigger = prev_in_trigger;
    ctx.last_player_target = prev_last_player;
    let mut exec_body = body_res?;
    normalize_inline_replacement_body(&mut exec_body);
    if exec_body.target != BodyTarget::None {
        return Err(LoweringError::Unsupported(
            "v2:replacement-targeted-instead-body",
        ));
    }
    let allow_trigger_subject = matches!(
        replaceable,
        ReplaceableEvent::Destroy { .. } | ReplaceableEvent::LeavesBattlefield { .. }
    );
    if !is_supported_inline_replacement_body_with(&exec_body, allow_trigger_subject) {
        return Err(LoweringError::Unsupported(
            "v2:replacement-instead-body-unsupported",
        ));
    }

    Ok(Some(StaticContinuousAbility::EventReplacement {
        id: ctx.alloc_static_id(),
        event: replaceable,
        condition: condition.map(Box::new),
        action: StaticReplacementAction::ReplaceWithBody {
            optional,
            body: Box::new(exec_body),
        },
    }))
}

fn lower_player_ref_to_controller_selector(
    player: v2::PlayerRef,
) -> LowerResult<ControllerSelector> {
    match player {
        v2::PlayerRef::You => Ok(ControllerSelector::SourceController),
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
            Ok(ControllerSelector::Opponents)
        }
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => Ok(ControllerSelector::Any),
        v2::PlayerRef::EnchantedPlayer => Ok(ControllerSelector::EnchantedPlayer),
        _ => Err(LoweringError::Unsupported("v2:replacement-player-relation")),
    }
}

fn lower_single_mana_type(mc: &v2::ManaCost) -> Option<spellwake_engine::mana::ManaType> {
    use spellwake_engine::mana::ManaType;
    if mc.symbols.len() != 1 {
        return None;
    }
    match mc.symbols[0] {
        v2::ManaSymbol::White => Some(ManaType::White),
        v2::ManaSymbol::Blue => Some(ManaType::Blue),
        v2::ManaSymbol::Black => Some(ManaType::Black),
        v2::ManaSymbol::Red => Some(ManaType::Red),
        v2::ManaSymbol::Green => Some(ManaType::Green),
        v2::ManaSymbol::Colorless | v2::ManaSymbol::Generic(1) => Some(ManaType::Colourless),
        _ => None,
    }
}

fn lower_mana_override_static(
    mc: &v2::ManaCost,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticContinuousAbility> {
    let mana_type = lower_single_mana_type(mc)
        .ok_or(LoweringError::Unsupported("v2:replacement-mana-override"))?;
    Ok(StaticContinuousAbility::ManaReplacement {
        id: ctx.alloc_static_id(),
        rule: Box::new(
            spellwake_engine::characteristics::ManaProductionReplacement {
                source_filter: Some(PermanentSelector {
                    required_types: BTreeSet::from([CardType::Land]),
                    ..PermanentSelector::default()
                }),
                player: PlayerRelation::AnyParticipant,
                min_mana: None,
                tap_only: true,
                target_object: false,
                effect: spellwake_engine::characteristics::ManaReplacementEffect::OverrideType {
                    mana_type,
                    override_amount: false,
                    colored_only: false,
                },
            },
        ),
    })
}

fn lower_basic_land_mana_overrides(
    mappings: &[(String, v2::ManaCost)],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Vec<StaticContinuousAbility>> {
    let mut entries = Vec::with_capacity(mappings.len());
    for (land_name, mc) in mappings {
        let blt = match land_name.to_ascii_lowercase().as_str() {
            "plains" => spellwake_engine::land::BasicLandType::Plains,
            "island" | "islands" => spellwake_engine::land::BasicLandType::Island,
            "swamp" | "swamps" => spellwake_engine::land::BasicLandType::Swamp,
            "mountain" | "mountains" => spellwake_engine::land::BasicLandType::Mountain,
            "forest" | "forests" => spellwake_engine::land::BasicLandType::Forest,
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-basic-land-mana-override",
                ));
            }
        };
        let mana_type = lower_single_mana_type(mc).ok_or(LoweringError::Unsupported(
            "v2:replacement-basic-land-mana-override",
        ))?;
        entries.push((blt, mana_type));
    }
    if entries.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:replacement-basic-land-mana-override",
        ));
    }
    Ok(vec![StaticContinuousAbility::ManaReplacement {
        id: ctx.alloc_static_id(),
        rule: Box::new(
            spellwake_engine::characteristics::ManaProductionReplacement {
                source_filter: Some(PermanentSelector {
                    required_types: BTreeSet::from([CardType::Land]),
                    ..PermanentSelector::default()
                }),
                player: PlayerRelation::AnyParticipant,
                min_mana: None,
                tap_only: true,
                target_object: false,
                effect: spellwake_engine::characteristics::ManaReplacementEffect::BasicLandMap(
                    entries,
                ),
            },
        ),
    }])
}

fn lower_modify_damage_op(add: i16, factor: u8) -> LowerResult<StaticDamageOp> {
    if factor > 1 && add == 0 {
        return Ok(StaticDamageOp::Multiply(factor));
    }
    if factor <= 1 && add > 0 {
        let add_u8 = u8::try_from(add)
            .map_err(|_| LoweringError::Unsupported("v2:replacement-damage-add-overflow"))?;
        return Ok(StaticDamageOp::Add(add_u8));
    }
    if factor <= 1 && add < 0 {
        let sub_u8 = u8::try_from(-add)
            .map_err(|_| LoweringError::Unsupported("v2:replacement-damage-sub-overflow"))?;
        return Ok(StaticDamageOp::Subtract(sub_u8));
    }
    Err(LoweringError::Unsupported(
        "v2:replacement-modify-damage-op",
    ))
}

pub(super) fn lower_damage_source_filter(
    source: Option<&v2::ObjectFilter>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Option<ObjectFilter>, PlayerRelation)> {
    let Some(flt) = source else {
        return Ok((None, PlayerRelation::AnyParticipant));
    };
    let ctrl = match flt.controller {
        None => PlayerRelation::AnyParticipant,
        Some(ControllerRelation::You) => PlayerRelation::Controller,
        Some(
            ControllerRelation::Opponent
            | ControllerRelation::Opponents
            | ControllerRelation::NotYou,
        ) => PlayerRelation::Opponent,
        Some(_) => {
            return Err(LoweringError::Unsupported(
                "v2:replacement-damage-source-controller",
            ));
        }
    };
    let mut stripped = flt.clone();
    stripped.controller = None;
    stripped.any_permanent = false;
    let src_flt = if stripped.is_empty() {
        None
    } else {
        Some(lower_object_filter(&stripped, ctx)?)
    };
    Ok((src_flt, ctrl))
}

pub(super) fn lower_damage_recipient(
    target: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticDamageRecipient> {
    match target {
        v2::SubjectRef::SelfObject => Ok(StaticDamageRecipient::SelfObject),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent
            | v2::AnaphoraRef::EquippedCreature,
        ) => Ok(StaticDamageRecipient::AttachedHost),
        v2::SubjectRef::Player(p) => match p {
            v2::PlayerRef::You => Ok(StaticDamageRecipient::Controller),
            v2::PlayerRef::EnchantedPlayer => Ok(StaticDamageRecipient::AttachedHost),
            v2::PlayerRef::AnyOpponent
            | v2::PlayerRef::EachOpponent
            | v2::PlayerRef::EachOtherPlayer
            | v2::PlayerRef::EachOtherOpponent => Ok(StaticDamageRecipient::Opponents),
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                Ok(StaticDamageRecipient::Players)
            }
            v2::PlayerRef::SubgameNonWinner | v2::PlayerRef::EachSubgameNonWinner => {
                Ok(StaticDamageRecipient::SubgameNonWinners)
            }
            v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent => {
                Ok(StaticDamageRecipient::TargetAny)
            }
            v2::PlayerRef::ThatPlayer
                if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer) =>
            {
                Ok(StaticDamageRecipient::TargetAny)
            }
            _ => Err(LoweringError::Unsupported(
                "v2:replacement-damage-recipient-player",
            )),
        },
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject,
        ) => {
            if ctx.has_object_target {
                Ok(StaticDamageRecipient::TargetObject)
            } else if ctx.attached_host_antecedent {
                Ok(StaticDamageRecipient::AttachedHost)
            } else if ctx.last_antecedent_is_source || ctx.self_antecedent {
                Ok(StaticDamageRecipient::SelfObject)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:replacement-damage-recipient",
                ))
            }
        }
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
            if f.is_empty() {
                Ok(StaticDamageRecipient::Any)
            } else {
                Ok(StaticDamageRecipient::MatchingPermanent(
                    lower_object_filter(f, ctx)?,
                ))
            }
        }
        v2::SubjectRef::Counted { filter, count }
            if count.any_number || matches!(count.count, v2::ValueExpr::Const(1)) =>
        {
            if filter.is_empty() {
                Ok(StaticDamageRecipient::Any)
            } else {
                Ok(StaticDamageRecipient::MatchingPermanent(
                    lower_object_filter(filter, ctx)?,
                ))
            }
        }
        v2::SubjectRef::TargetObject { .. } => Ok(StaticDamageRecipient::TargetObject),
        v2::SubjectRef::TargetPlayer { .. } | v2::SubjectRef::AnyTarget => {
            Ok(StaticDamageRecipient::TargetAny)
        }
        v2::SubjectRef::Compound(parts) if parts.len() == 2 => {
            lower_compound_damage_recipient(&parts[0], &parts[1], ctx)
        }
        v2::SubjectRef::Compound(parts) if parts.len() > 2 => {
            let mut clauses: Vec<ObjectClause> = Vec::new();
            let mut player_rel: Option<spellwake_engine::program::PlayerRelation> = None;
            for part in parts {
                if let v2::SubjectRef::Player(pr) = part {
                    let rel = match pr {
                        v2::PlayerRef::You => {
                            Some(spellwake_engine::program::PlayerRelation::Controller)
                        }
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            Some(spellwake_engine::program::PlayerRelation::Opponent)
                        }
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                            Some(spellwake_engine::program::PlayerRelation::AnyParticipant)
                        }
                        _ => None,
                    };
                    if let Some(r) = rel {
                        if player_rel.is_some_and(|prev| prev != r) {
                            return Err(LoweringError::Unsupported(
                                "v2:replacement-damage-compound-recipient",
                            ));
                        }
                        player_rel = Some(r);
                        continue;
                    }
                }
                let Some(flt) = lower_damage_recipient_permanent_filter(part, ctx) else {
                    return Err(LoweringError::Unsupported(
                        "v2:replacement-damage-compound-recipient",
                    ));
                };
                clauses.extend(flt.iter_clauses().copied());
            }
            let coalesced = coalesce_disjunctive_clauses(clauses);
            let merged = ObjectFilter::any_of(&coalesced).ok_or(LoweringError::Unsupported(
                "v2:replacement-damage-compound-recipient",
            ))?;
            if let Some(players) = player_rel {
                Ok(StaticDamageRecipient::MatchingPermanentOrPlayer {
                    permanent: merged,
                    players,
                })
            } else {
                Ok(StaticDamageRecipient::MatchingPermanent(merged))
            }
        }
        _ => Err(LoweringError::Unsupported(
            "v2:replacement-damage-recipient",
        )),
    }
}

fn is_plain_damage_recipient_filter(f: &v2::ObjectFilter) -> bool {
    f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
}

fn lower_damage_recipient_permanent_filter(
    part: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> Option<ObjectFilter> {
    match part {
        v2::SubjectRef::SelfObject => Some(ObjectFilter::self_object()),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
        ) => Some(ObjectFilter::creature().attached_to_self()),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedPermanent) => {
            Some(ObjectFilter::any().attached_to_self())
        }
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
            lower_object_filter(f, ctx).ok()
        }
        _ => None,
    }
}

fn unwrap_damage_recipient_filter(subj: &v2::SubjectRef) -> Option<&v2::ObjectFilter> {
    match subj {
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => Some(f),
        v2::SubjectRef::Counted { filter, count }
            if count.any_number || matches!(count.count, v2::ValueExpr::Const(1)) =>
        {
            Some(filter)
        }
        _ => None,
    }
}

fn lower_compound_damage_recipient(
    a: &v2::SubjectRef,
    b: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticDamageRecipient> {
    if let Some((player, f)) = match (a, b) {
        (v2::SubjectRef::Player(p), other) => {
            unwrap_damage_recipient_filter(other).map(|f| (*p, f))
        }
        (other, v2::SubjectRef::Player(p)) => {
            unwrap_damage_recipient_filter(other).map(|f| (*p, f))
        }
        _ => None,
    } {
        if player == v2::PlayerRef::You
            && matches!(f.controller, Some(ControllerRelation::You))
            && is_plain_damage_recipient_filter(f)
        {
            if f.any_permanent || (f.all_types.is_empty() && f.any_types.is_empty()) {
                return Ok(StaticDamageRecipient::ControllerOrControlledPermanent);
            }
            if f.all_types.union(f.any_types) == AstCardTypeMask::CREATURE {
                return Ok(StaticDamageRecipient::ControllerOrControlledCreatures);
            }
        }
        if matches!(
            player,
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
        ) && matches!(
            f.controller,
            Some(
                ControllerRelation::Opponent
                    | ControllerRelation::Opponents
                    | ControllerRelation::ThatPlayer
                    | ControllerRelation::ItsController
            )
        ) && is_plain_damage_recipient_filter(f)
            && (f.any_permanent || (f.all_types.is_empty() && f.any_types.is_empty()))
        {
            return Ok(StaticDamageRecipient::OpponentOrOpponentPermanent);
        }
        if player == v2::PlayerRef::ChosenPlayer
            && matches!(
                f.controller,
                Some(
                    ControllerRelation::ThatPlayer
                        | ControllerRelation::ChosenPlayer
                        | ControllerRelation::ItsController
                )
            )
            && is_plain_damage_recipient_filter(f)
            && (f.any_permanent || (f.all_types.is_empty() && f.any_types.is_empty()))
        {
            return Ok(StaticDamageRecipient::ChosenPlayerOrPermanent);
        }
        if player == v2::PlayerRef::OtherChosenPlayer
            && matches!(
                f.controller,
                Some(
                    ControllerRelation::ThatPlayer
                        | ControllerRelation::ChosenPlayer
                        | ControllerRelation::ItsController
                )
            )
            && is_plain_damage_recipient_filter(f)
            && (f.any_permanent || (f.all_types.is_empty() && f.any_types.is_empty()))
        {
            return Ok(StaticDamageRecipient::OtherChosenPlayerOrPermanent);
        }
        if player == v2::PlayerRef::ThatPlayer
            && (ctx.in_trigger || ctx.last_player_target.is_some())
            && matches!(
                f.controller,
                Some(ControllerRelation::ThatPlayer | ControllerRelation::ItsController)
            )
            && is_plain_damage_recipient_filter(f)
            && (f.any_permanent || (f.all_types.is_empty() && f.any_types.is_empty()))
        {
            return Ok(StaticDamageRecipient::TargetPlayerOrPermanent);
        }
        if matches!(player, v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer)
            && f.controller.is_none()
            && is_plain_damage_recipient_filter(f)
            && (f.any_permanent || (f.all_types.is_empty() && f.any_types.is_empty()))
        {
            return Ok(StaticDamageRecipient::Any);
        }
        let player_rel = match player {
            v2::PlayerRef::You => Some(spellwake_engine::program::PlayerRelation::Controller),
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                Some(spellwake_engine::program::PlayerRelation::Opponent)
            }
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                Some(spellwake_engine::program::PlayerRelation::AnyParticipant)
            }
            _ => None,
        };
        if let Some(players) = player_rel
            && let Ok(ef) = lower_object_filter(f, ctx)
        {
            return Ok(StaticDamageRecipient::MatchingPermanentOrPlayer {
                permanent: ef,
                players,
            });
        }
    }
    if let (Some(f1), Some(f2)) = (
        lower_damage_recipient_permanent_filter(a, ctx),
        lower_damage_recipient_permanent_filter(b, ctx),
    ) {
        let clauses: Vec<ObjectClause> = f1
            .iter_clauses()
            .chain(f2.iter_clauses())
            .copied()
            .collect();
        let coalesced = coalesce_disjunctive_clauses(clauses);
        if let Some(merged) = ObjectFilter::any_of(&coalesced) {
            return Ok(StaticDamageRecipient::MatchingPermanent(merged));
        }
    }
    if matches!(
        (a, b),
        (
            v2::SubjectRef::TargetObject { .. },
            v2::SubjectRef::TargetPlayer { .. }
        ) | (
            v2::SubjectRef::TargetPlayer { .. },
            v2::SubjectRef::TargetObject { .. }
        )
    ) {
        return Ok(StaticDamageRecipient::TargetAny);
    }
    Err(LoweringError::Unsupported(
        "v2:replacement-damage-compound-recipient",
    ))
}

fn register_damage_subject_target(
    subj: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match subj {
        v2::SubjectRef::TargetObject { .. } => {
            let (bt, tc) = crate::v2_lowering::atoms::lower_subject_to_target(subj, ctx)?;
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            Ok(())
        }
        v2::SubjectRef::Compound(parts)
            if parts.len() == 2
                && matches!(
                    (&parts[0], &parts[1]),
                    (
                        v2::SubjectRef::TargetObject { .. },
                        v2::SubjectRef::TargetPlayer { .. }
                    ) | (
                        v2::SubjectRef::TargetPlayer { .. },
                        v2::SubjectRef::TargetObject { .. }
                    )
                ) =>
        {
            let (bt, tc) = crate::v2_lowering::atoms::lower_subject_to_target(subj, ctx)?;
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            Ok(())
        }
        v2::SubjectRef::AnyTarget => {
            acc.register_target(BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1))?;
            ctx.has_object_target = true;
            Ok(())
        }
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } => {
            acc.register_target(
                BodyTarget::Player {
                    opponents_only: *opponent_only,
                },
                *count,
            )?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(())
        }
        v2::SubjectRef::Player(
            p @ (v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent),
        ) => {
            acc.register_target(
                BodyTarget::Player {
                    opponents_only: *p == v2::PlayerRef::TargetOpponent,
                },
                v2::TargetCount::Exact(1),
            )?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn damage_redirect_any_target_compound(subj: &v2::SubjectRef) -> Option<bool> {
    match subj {
        v2::SubjectRef::AnyTarget => Some(false),
        v2::SubjectRef::Compound(parts) if parts.len() == 2 => {
            let (obj, pl) = match (&parts[0], &parts[1]) {
                (
                    o @ v2::SubjectRef::TargetObject { .. },
                    p @ v2::SubjectRef::TargetPlayer { .. },
                )
                | (
                    p @ v2::SubjectRef::TargetPlayer { .. },
                    o @ v2::SubjectRef::TargetObject { .. },
                ) => (o, p),
                _ => return None,
            };
            let v2::SubjectRef::TargetObject {
                filter,
                count: v2::TargetCount::Exact(1),
                another,
            } = obj
            else {
                return None;
            };
            let v2::SubjectRef::TargetPlayer {
                opponent_only: false,
                count: v2::TargetCount::Exact(1),
            } = pl
            else {
                return None;
            };
            let mut clean_filter = (**filter).clone();
            if *another {
                clean_filter.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
            }
            if !is_plain_damage_recipient_filter(&clean_filter) {
                return None;
            }
            let creature_pw = spellwake_oracle_compiler::ast::CardTypeMask::CREATURE.0
                | spellwake_oracle_compiler::ast::CardTypeMask::PLANESWALKER.0;
            if filter.any_types.0 == creature_pw || filter.any_permanent {
                Some(*another)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn lower_damage_redirect_target(
    to: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<DamageRedirectTarget> {
    match to {
        v2::SubjectRef::SelfObject => Ok(DamageRedirectTarget::AbilitySource),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent
            | v2::AnaphoraRef::EquippedCreature,
        ) => Ok(DamageRedirectTarget::AttachedHost),
        v2::SubjectRef::Player(v2::PlayerRef::You) => Ok(DamageRedirectTarget::Controller),
        v2::SubjectRef::Player(v2::PlayerRef::ItsOwner) => {
            Ok(DamageRedirectTarget::AbilitySourceOwner)
        }
        v2::SubjectRef::TargetObject { .. } => Ok(DamageRedirectTarget::TargetObject),
        v2::SubjectRef::TargetPlayer { .. }
        | v2::SubjectRef::AnyTarget
        | v2::SubjectRef::Player(v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent) => {
            Ok(DamageRedirectTarget::TargetAny)
        }
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
            if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer) =>
        {
            Ok(DamageRedirectTarget::TargetAny)
        }
        v2::SubjectRef::Player(
            v2::PlayerRef::ItsController
            | v2::PlayerRef::ThatObjectController
            | v2::PlayerRef::ThatSpellController,
        ) => Ok(DamageRedirectTarget::DamageSourceController),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ChosenObject
            | v2::AnaphoraRef::SameTarget
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::It,
        ) => {
            if let Some(bid) = ctx.last_moved_binding {
                Ok(DamageRedirectTarget::BoundTarget(bid))
            } else if ctx.has_object_target {
                Ok(DamageRedirectTarget::TargetObject)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:replacement-damage-redirect-target",
                ))
            }
        }
        v2::SubjectRef::Group(f)
            if f.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ChosenThisWay)
                        | v2::FilterPredicate::AlreadyChosen
                )
            }) =>
        {
            if let Some(bid) = ctx.last_moved_binding {
                Ok(DamageRedirectTarget::BoundTarget(bid))
            } else if ctx.has_object_target {
                Ok(DamageRedirectTarget::TargetObject)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:replacement-damage-redirect-target",
                ))
            }
        }
        _ => Err(LoweringError::Unsupported(
            "v2:replacement-damage-redirect-target",
        )),
    }
}

fn lower_replacement_player_relation(player: v2::PlayerRef) -> LowerResult<PlayerRelation> {
    match player {
        v2::PlayerRef::You => Ok(PlayerRelation::Controller),
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => Ok(PlayerRelation::Opponent),
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => Ok(PlayerRelation::AnyParticipant),
        _ => Err(LoweringError::Unsupported("v2:replacement-player-relation")),
    }
}

/// Fuse `[ZoneOp(Shuffle It from Graveyard to Library), ApplyReplacement(CycledEnoughTimesEnterBattlefield)]`
/// (e.g. Yidaro, Wandering Monster) into a per-player StateTrack counter increment plus a branch
/// that puts the cycled card onto the battlefield once `min_count` is reached, otherwise shuffles it.
pub(crate) fn try_fuse_cycled_enough_times_enter_battlefield(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    _ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::ZoneOp {
        actor: v2::PlayerRef::You,
        op: v2::ZoneOpKind::Shuffle,
        subject,
        from,
        to: Some(v2::ZoneDest {
            zone: v2::ZoneKind::Library,
            ..
        }),
        ..
    } = &effects[i]
    else {
        return Ok(None);
    };
    if !is_replaced_event_anaphora(subject)
        || !from.iter().any(|z| z.zone == v2::ZoneKind::Graveyard)
    {
        return Ok(None);
    }
    let Some(v2::Effect::ApplyReplacement {
        replacement,
        duration: v2::Duration::Instant,
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    let v2::Replacement::CycledEnoughTimesEnterBattlefield { name, min_count } =
        replacement.as_ref()
    else {
        return Ok(None);
    };
    use spellwake_engine::{
        program::{Comparison, ResolutionCondition},
        toolbox::{
            ConditionExpr as EngineConditionExpr, LibraryOrderPos, ObjectQuery, PlayerSelector,
            StateTrackKeySpec, StateTrackOp, StateTrackScope, ZoneController, ZoneDest, ZoneOpSpec,
            ZoneSelection,
        },
    };
    let key = StateTrackKeySpec {
        scope: StateTrackScope::Player(Box::new(PlayerSelector::Resolving(
            ResolvingPlayer::Controller,
        ))),
        name: format!("v2:cycled_named:{name}"),
    };
    acc.push(Instruction::UpdateStateTrack {
        key: Box::new(key.clone()),
        op: StateTrackOp::AddInt(Box::new(EngineValueExpr::literal(1))),
    });
    let cond = EngineConditionExpr::Resolution(Box::new(ResolutionCondition {
        left: EngineValueExpr::StateTrackInt(Box::new(key)),
        comparison: Comparison::GreaterOrEqual,
        right: EngineValueExpr::literal(i64::from(*min_count)),
    }));
    let branch_pc = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(cond),
        destination: 0,
    });
    // Then branch: put onto the battlefield from graveyard.
    acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
        source: ObjectQuery::Source,
        selection: ZoneSelection::All,
        destination: ZoneDest::Battlefield {
            controller: ZoneController::Player(Box::new(PlayerSelector::Resolving(
                ResolvingPlayer::Controller,
            ))),
            tapped: false,
            attacking: false,
            face_down: None,
            entering_counters: Vec::new(),
            attach_to: None,
            transformed: false,
        },
        bind_moved: None,
        bind_snapshots: None,
        bind_unchosen: None,
        bind_succeeded: None,
        tag_moved: None,
        shuffle_library: None,
        attacking_defender: None,
        blocking_attacker: None,
        append_bindings: false,
        conditional_entering_counters: Vec::new(),
        enter_with_noted_counters: false,
        post_exile_grant: None,
        actor: None,
        require_exact_min: false,
    })));
    let jump_pc = acc.instructions.len();
    acc.push(Instruction::Jump { destination: 0 });
    // Else branch: shuffle into library from graveyard.
    let else_pc = acc.instructions.len();
    if let Instruction::BranchCondition { destination, .. } = &mut acc.instructions[branch_pc] {
        *destination = else_pc;
    }
    acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
        source: ObjectQuery::Source,
        selection: ZoneSelection::All,
        destination: ZoneDest::Library {
            position: LibraryOrderPos::ShuffleInto,
        },
        bind_moved: None,
        bind_snapshots: None,
        bind_unchosen: None,
        bind_succeeded: None,
        tag_moved: None,
        shuffle_library: None,
        attacking_defender: None,
        blocking_attacker: None,
        append_bindings: false,
        conditional_entering_counters: Vec::new(),
        enter_with_noted_counters: false,
        post_exile_grant: None,
        actor: None,
        require_exact_min: false,
    })));
    let end_pc = acc.instructions.len();
    if let Instruction::Jump { destination } = &mut acc.instructions[jump_pc] {
        *destination = end_pc;
    }
    Ok(Some(i + 2))
}

fn is_replaced_event_anaphora(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::SelfObject
            | v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::ThoseCards
            )
    )
}

fn rewrite_as_enters_self_counters_effect(eff: &v2::Effect) -> v2::Effect {
    match eff {
        v2::Effect::ApplyReplacement {
            replacement,
            duration: v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::UntilEndOfTurn,
        } => match replacement.as_ref() {
            v2::Replacement::EntersWithCounters {
                subject,
                kind,
                count,
                additional: _,
            } if subject.as_ref().is_none_or(is_self_or_entry_anaphora) => {
                v2::Effect::MutateObject {
                    subject: v2::SubjectRef::SelfObject,
                    mutation: v2::ObjectMutation::PutCounters {
                        kind: kind.clone(),
                        count: count.clone(),
                    },
                    duration: v2::Duration::Instant,
                }
            }
            v2::Replacement::EntersTapped { unless: None } => v2::Effect::MutateObject {
                subject: v2::SubjectRef::SelfObject,
                mutation: v2::ObjectMutation::Tap,
                duration: v2::Duration::Instant,
            },
            _ => eff.clone(),
        },
        v2::Effect::IfPrevious { succeeded, body } => v2::Effect::IfPrevious {
            succeeded: *succeeded,
            body: body
                .iter()
                .map(rewrite_as_enters_self_counters_effect)
                .collect(),
        },
        v2::Effect::Optional { actor, body } => v2::Effect::Optional {
            actor: *actor,
            body: body
                .iter()
                .map(rewrite_as_enters_self_counters_effect)
                .collect(),
        },
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => v2::Effect::BranchCondition {
            condition: condition.clone(),
            then_body: then_body
                .iter()
                .map(rewrite_as_enters_self_counters_effect)
                .collect(),
            else_body: else_body
                .iter()
                .map(rewrite_as_enters_self_counters_effect)
                .collect(),
        },
        v2::Effect::BindVariable { var, expr, body } => v2::Effect::BindVariable {
            var: *var,
            expr: expr.clone(),
            body: body
                .iter()
                .map(rewrite_as_enters_self_counters_effect)
                .collect(),
        },
        v2::Effect::ForEach { over, body } => v2::Effect::ForEach {
            over: over.clone(),
            body: body
                .iter()
                .map(rewrite_as_enters_self_counters_effect)
                .collect(),
        },
        v2::Effect::ScopedDuration { duration, body } => v2::Effect::ScopedDuration {
            duration: duration.clone(),
            body: body
                .iter()
                .map(rewrite_as_enters_self_counters_effect)
                .collect(),
        },
        _ => eff.clone(),
    }
}

fn build_damaged_by_matching_dies_exile(
    source: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ZoneReplacementAbility> {
    let mut clean = source.clone();
    clean.flags.0 &= !v2::FilterFlags::LKI_PAST_TENSE.0;
    let src_filter = lower_object_filter(&clean, ctx)?;
    Ok(ZoneReplacementAbility {
        id: ctx.alloc_replacement_id(),
        actions: ZoneActionPredicate::OneOf(BTreeSet::from([
            ZoneActionKind::EffectDestroy,
            ZoneActionKind::EffectSacrifice,
            ZoneActionKind::SacrificeCost,
            ZoneActionKind::StateBased,
        ])),
        objects: ZoneObjectKind::Either,
        subject: ZoneReplacementSubject::DamagedByMatchingThisTurn(Box::new(src_filter)),
        destination: PublicZoneDestination::Graveyard,
        replace_with: PublicZoneDestination::Exile,
        choice: ZoneReplacementChoice::Mandatory,
        from_zone: None,
        exclude_from_zone: None,
        cast_from_exile: false,
    })
}

/// Lower extended `Effect::NextTimeReplacement` patterns (e.g. Biomancer's Familiar, Eye for an Eye).
pub(crate) fn lower_next_time_replacement_ext(
    event: &v2::TriggerEvent,
    instead: &[v2::Effect],
    dur: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if let v2::TriggerEvent::SubjectState {
        subject,
        event: v2::SubjectTriggerKind::Adapts,
    } = event
    {
        let query = crate::v2_lowering::atoms::lower_subject_to_query(subject, acc, ctx)?;
        acc.push(Instruction::UpdateStateTrack {
            key: Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(query)),
                name: "adapt_ignore_plus_one".to_owned(),
            }),
            op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                EngineValueExpr::literal(1),
            )),
        });
        return Ok(());
    }
    // Eye for an Eye: "The next time a source of your choice would deal damage to you this turn,
    // instead that source deals that much damage to you and ~ deals that much damage to that source's controller."
    if let v2::TriggerEvent::DealsDamage {
        combat_only,
        noncombat_only,
        source: Some(src_subj),
        target: Some(v2::SubjectRef::Player(v2::PlayerRef::You)),
    } = event
        && let v2::SubjectRef::Group(src_flt)
        | v2::SubjectRef::Each(src_flt)
        | v2::SubjectRef::All(src_flt) = src_subj
        && src_flt
            .predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::OfPlayerChoice(v2::PlayerRef::You)))
        && let [
            v2::Effect::DealDamage {
                source: orig_src,
                target: v2::SubjectRef::Player(v2::PlayerRef::You),
                amount:
                    v2::ValueExpr::PriorActionCount(
                        v2::PriorActionKind::ThatMany | v2::PriorActionKind::DealtDamageThisWay,
                    ),
                divided_by: None,
            },
            v2::Effect::DealDamage {
                source: v2::SubjectRef::SelfObject,
                target:
                    v2::SubjectRef::Player(
                        v2::PlayerRef::ItsController
                        | v2::PlayerRef::ThatObjectController
                        | v2::PlayerRef::ThatSpellController,
                    ),
                amount:
                    v2::ValueExpr::PriorActionCount(
                        v2::PriorActionKind::ThatMany | v2::PriorActionKind::DealtDamageThisWay,
                    ),
                divided_by: None,
            },
        ] = instead
        && (is_replaced_event_anaphora(orig_src)
            || matches!(
                orig_src,
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
            ))
    {
        let mut remaining_flt = (**src_flt).clone();
        remaining_flt
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::OfPlayerChoice(v2::PlayerRef::You)));
        if remaining_flt.is_source {
            remaining_flt.any_permanent = false;
        }
        let source_filter = if remaining_flt.is_empty() {
            None
        } else {
            Some(lower_object_filter(&remaining_flt, ctx)?)
        };
        let kind = if *combat_only {
            StaticDamageKind::CombatOnly
        } else if *noncombat_only {
            StaticDamageKind::NoncombatOnly
        } else {
            StaticDamageKind::Any
        };
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::one_shot_chosen_damage_source_replacement(
                    StaticContinuousAbility::DamageRule {
                        id: ctx.alloc_static_id(),
                        rule: StaticDamageRule::ModifyDamage {
                            source: source_filter,
                            source_controller: PlayerRelation::AnyParticipant,
                            recipient: StaticDamageRecipient::Controller,
                            kind,
                            op: StaticDamageOp::PreventAndFollowup {
                                mode: DamagePreventMode::NoneReflect,
                                followup: DamagePreventFollowup::DealPreventedToSourceController,
                            },
                        },
                    },
                ),
                dur,
            ),
        )));
        return Ok(());
    }
    Err(LoweringError::Unsupported(
        "v2:effect-next-time-replacement",
    ))
}

fn is_plain_creature_filter_with_single_exclude(flt: &v2::ObjectFilter) -> Option<&v2::SubjectRef> {
    let only_creatures = (flt.any_types == AstCardTypeMask::CREATURE && flt.all_types.is_empty())
        || (flt.all_types == AstCardTypeMask::CREATURE && flt.any_types.is_empty());
    if !only_creatures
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
    match flt.predicates.as_slice() {
        [v2::FilterPredicate::Exclude(excluded)] => Some(excluded),
        _ => None,
    }
}

/// Lower turn-long damage prevention whose source is either a single target spell
/// (`TargetSpell`) or `"creatures other than target creature / <self>"`
/// (`CreaturesOtherThanTarget` / `CreaturesOtherThanAbilitySource`).
pub(super) fn try_lower_scoped_turn_prevention_source(
    combat_only: bool,
    source: Option<&v2::SubjectRef>,
    target: Option<&v2::SubjectRef>,
    acc: &mut super::ctx::BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    use spellwake_engine::damage::{
        PreventionRecipientSpec, PreventionSourceSpec, TurnPreventionSpec,
    };
    use spellwake_engine::program::TargetZone;

    // Case 1b: `"Prevent all [combat] damage target <spell> would deal this turn"` (e.g. Dromoka's Command).
    if let Some(src @ v2::SubjectRef::TargetObject { .. }) = source
        && let Ok((bt @ BodyTarget::Spell { .. }, tc)) =
            crate::v2_lowering::atoms::lower_subject_to_target(src, ctx)
        && matches!(tc, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
        && let Some(recipient) =
            crate::v2_lowering::effect::lower_turn_prevention_recipient(target, acc, ctx)?
        && !matches!(recipient, PreventionRecipientSpec::Target)
    {
        acc.register_target(bt, tc)?;
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                combat_only,
                source: PreventionSourceSpec::TargetSpell,
                recipient,
                both_directions: false,
            }),
        )));
        return Ok(true);
    }

    // Case 1c: `"Prevent all [combat] damage that would be dealt by creatures other than target creature / <self> this turn"`.
    if let Some(v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt)) =
        source
        && let Some(excluded) = is_plain_creature_filter_with_single_exclude(flt)
    {
        match excluded {
            v2::SubjectRef::TargetObject { .. }
                if let Ok((
                    bt @ BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    },
                    tc,
                )) = crate::v2_lowering::atoms::lower_subject_to_target(excluded, ctx)
                    && matches!(tc, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)) =>
            {
                if let Some(recipient) =
                    crate::v2_lowering::effect::lower_turn_prevention_recipient(target, acc, ctx)?
                    && !matches!(recipient, PreventionRecipientSpec::Target)
                {
                    acc.register_target(bt, tc)?;
                    ctx.has_object_target = true;
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                            combat_only,
                            source: PreventionSourceSpec::CreaturesOtherThanTarget,
                            recipient,
                            both_directions: false,
                        }),
                    )));
                    return Ok(true);
                }
            }
            v2::SubjectRef::SelfObject if !ctx.is_spell_body => {
                if let Some(recipient) =
                    crate::v2_lowering::effect::lower_turn_prevention_recipient(target, acc, ctx)?
                {
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                            combat_only,
                            source: PreventionSourceSpec::CreaturesOtherThanAbilitySource,
                            recipient,
                            both_directions: false,
                        }),
                    )));
                    return Ok(true);
                }
            }
            _ => {}
        }
    }

    Ok(false)
}

pub(super) fn replacement_has_anaphora_exile_event(repl: &v2::Replacement) -> bool {
    match repl {
        v2::Replacement::Compound(items) => items.iter().any(replacement_has_anaphora_exile_event),
        v2::Replacement::EventInstead {
            event:
                v2::TriggerEvent::Dies { subject }
                | v2::TriggerEvent::ZoneChange {
                    from: Some(v2::ZoneKind::Battlefield),
                    exclude_from: None,
                    to: None,
                    subject,
                    ..
                },
            ..
        } => matches!(
            subject,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
        ),
        _ => false,
    }
}
