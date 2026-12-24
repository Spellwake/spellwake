//! Strictly-typed lowering from `v2::ir::TriggerSpec` to `spellwake_engine::program::TriggeredAbility`.
//!
//! Every unhandled `v2::ir::TriggerEvent` variant or modifier fails closed with
//! `Err(LoweringError::Unsupported("v2:..."))`. No raw text inspection is performed.

use std::num::NonZeroU16;

use spellwake_contracts::RulesInteger;
use spellwake_engine::{
    effects::CounterKind as EngineCounterKind,
    life::LifeChangeKind,
    program::{
        ActivatedAbilityKindFilter, ArtifactSubtype, AttackTriggerMode, BlockTriggerKind,
        BodyTarget, CastEntryKind, Comparison, ControllerFilter, CounterSubjectRef,
        CounterTriggerKind as EngineCounterTriggerKind, DamageTriggerRecipient, DiesTriggerMode,
        DynamicModalCount, EventValueKind, ExecutableBody, Instruction, KeywordTag, MatchObjectRef,
        ModalUniqueness, ObjectClause, ObjectFilter, ObjectFilterFlags, PhaseCheck, PlayerRelation,
        PlayerStatExpr, PlayerTriggerAction, ResolutionCondition, ResolvingPlayer,
        SpellCastZoneFilter, SpellFilter, SpellSpecialFilter, SpellTargetShape, StateThresholdKind,
        StatusTriggerKind, TargetSourceKind, TriggerEvent as EngineTriggerEvent, TriggerFromZone,
        TriggerGrouping, TriggerKeywordEvent, TriggerPlayerScope, TriggerSpec as EngineTriggerSpec,
        TriggerZone, TriggeredAbility, TriggeredModes, UpkeepKeyword, ValueExpr as EngineValueExpr,
        ValueZone,
    },
    toolbox::{
        ChoiceCategory, ConditionExpr as EngineConditionExpr, PlayerSelector, PromptChoiceSpec,
        PromptDomain,
    },
    turn::Step,
};
use spellwake_oracle_compiler::{
    ast::{CardTypeMask as AstCardTypeMask, ControllerRelation, TurnStepAst},
    v2::ir as v2,
};

use crate::v2_lowering::{
    atoms::{lower_counter_kind, lower_keyword_kind_plain, lower_step},
    condition::{
        lower_condition_expr, lower_keyword_kind_to_filter_flag, lower_resolution_condition,
    },
    cost::{
        extract_conditional_modal_choice, extract_modal_choice, lower_conditional_modal_choice_spec,
    },
    ctx::{LowerCtx, TriggerEventKind},
    effect::{derive_difference_expr, lower_effect_body, rewrite_difference_in_effects},
    error::{LowerResult, LoweringError},
    filter::{lower_object_filter, lower_spell_filter},
    value::simplify_any_of_predicates,
};

fn lower_inline_restriction_cond(
    restriction: &v2::ActivationRestriction,
) -> LowerResult<Option<v2::ConditionExpr>> {
    match restriction {
        v2::ActivationRestriction::AnywhereAnytime => {
            Err(LoweringError::Unsupported("v2:trigger-inline-restriction"))
        }
        v2::ActivationRestriction::OnlyIf(cond) => Ok(Some(cond.as_ref().clone())),
        v2::ActivationRestriction::DuringYourTurn => {
            Ok(Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)))
        }
        v2::ActivationRestriction::DuringYourUpkeep => Ok(Some(v2::ConditionExpr::And(
            Box::new(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)),
            Box::new(v2::ConditionExpr::EventCheck(
                v2::EventCheckKind::DuringStep(TurnStepAst::Upkeep),
            )),
        ))),
        v2::ActivationRestriction::DuringEndOfCombat => Ok(Some(v2::ConditionExpr::EventCheck(
            v2::EventCheckKind::DuringStep(TurnStepAst::EndOfCombat),
        ))),
        v2::ActivationRestriction::DuringCombatStep(v2::CombatStepKind::DeclareAttackers) => {
            Ok(Some(v2::ConditionExpr::EventCheck(
                v2::EventCheckKind::DuringStep(TurnStepAst::DeclareAttackers),
            )))
        }
        v2::ActivationRestriction::Or(a, b) => {
            let Some(ca) = lower_inline_restriction_cond(a)? else {
                return Err(LoweringError::Unsupported("v2:trigger-inline-restriction"));
            };
            let Some(cb) = lower_inline_restriction_cond(b)? else {
                return Err(LoweringError::Unsupported("v2:trigger-inline-restriction"));
            };
            Ok(Some(v2::ConditionExpr::Or(Box::new(ca), Box::new(cb))))
        }
        v2::ActivationRestriction::DuringCombat
        | v2::ActivationRestriction::DuringCombatStep(
            v2::CombatStepKind::DeclareBlockers | v2::CombatStepKind::CombatDamage,
        ) => Ok(None),
        v2::ActivationRestriction::OnceEachTurn
        | v2::ActivationRestriction::AsSorcery
        | v2::ActivationRestriction::AsInstant
        | v2::ActivationRestriction::BeforeCombat
        | v2::ActivationRestriction::DuringCombatBeforeBlockers
        | v2::ActivationRestriction::BeforeAttackers
        | v2::ActivationRestriction::MaxTimesPerTurn(_)
        | v2::ActivationRestriction::Once
        | v2::ActivationRestriction::PowerUp
        | v2::ActivationRestriction::AllowedPlayer(_)
        | v2::ActivationRestriction::ControlledContinuously
        | v2::ActivationRestriction::Boast
        | v2::ActivationRestriction::TimeOfDay { .. }
        | v2::ActivationRestriction::AnyZone => {
            Err(LoweringError::Unsupported("v2:trigger-inline-restriction"))
        }
    }
}

fn lower_inline_restriction_engine_cond(
    restriction: &v2::ActivationRestriction,
) -> Option<ResolutionCondition> {
    let stat = match restriction {
        v2::ActivationRestriction::DuringCombat => PlayerStatExpr::IsInPhase {
            phase: PhaseCheck::Combat,
            player: None,
        },
        v2::ActivationRestriction::DuringCombatStep(v2::CombatStepKind::DeclareBlockers) => {
            PlayerStatExpr::IsInStep {
                step: Step::DeclareBlockers,
                player: None,
            }
        }
        v2::ActivationRestriction::DuringCombatStep(v2::CombatStepKind::CombatDamage) => {
            PlayerStatExpr::IsInStep {
                step: Step::CombatDamage,
                player: None,
            }
        }
        _ => return None,
    };
    Some(ResolutionCondition {
        left: EngineValueExpr::PlayerStat(stat),
        comparison: Comparison::GreaterOrEqual,
        right: EngineValueExpr::literal(RulesInteger::from(1)),
    })
}

/// Lower a `v2::TriggerSpec` and effect body into one or more engine [`TriggeredAbility`] records.
///
/// Sets `ctx.in_trigger = true` while lowering the trigger body and restores the prior flag
/// afterward. Partitions inline `v2::Effect::Restriction` statements (`OnceEachTurn`, `OnlyIf`,
/// `DuringYourTurn`), lowers modal triggers (`PromptChoice::Modal`) into native [`TriggeredModes`],
/// and guards non-modal and modal bodies with any remaining intervening-if condition.
///
/// # Errors
/// Returns [`LoweringError::Unsupported`] if any trigger event, intervening-if condition,
/// inline restriction, or body effect has no faithful engine representation.
pub(crate) fn lower_triggered_ability(
    spec: &v2::TriggerSpec,
    body: &[v2::Effect],
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Vec<TriggeredAbility>> {
    lower_triggered_ability_with_engine_guards(spec, body, is_attachment, &[], ctx)
}

fn lower_triggered_ability_with_engine_guards(
    spec: &v2::TriggerSpec,
    body: &[v2::Effect],
    is_attachment: bool,
    inherited_engine_conds: &[ResolutionCondition],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Vec<TriggeredAbility>> {
    let mut inline_grouping_cap: Option<TriggerGrouping> = None;
    let mut do_this_only_once_each_turn = false;
    let mut extra_conds: Vec<v2::ConditionExpr> = Vec::new();
    let mut extra_engine_conds: Vec<ResolutionCondition> = inherited_engine_conds.to_vec();
    let mut exec_effects: Vec<v2::Effect> = Vec::with_capacity(body.len());
    for eff in body {
        if let v2::Effect::Restriction(rs) = eff {
            for r in rs {
                match r {
                    v2::ActivationRestriction::OnceEachTurn => {
                        inline_grouping_cap = Some(TriggerGrouping::OneOrMoreOnceEachTurn);
                    }
                    v2::ActivationRestriction::MaxTimesPerTurn(n) if *n > 0 => {
                        inline_grouping_cap = Some(if *n == 1 {
                            TriggerGrouping::OneOrMoreOnceEachTurn
                        } else {
                            TriggerGrouping::MaxPerTurn(*n)
                        });
                    }
                    v2::ActivationRestriction::Once => {
                        inline_grouping_cap = Some(TriggerGrouping::OncePerInstance);
                    }
                    other => {
                        if let Some(rc) = lower_inline_restriction_engine_cond(other) {
                            extra_engine_conds.push(rc);
                        } else if let Some(cond) = lower_inline_restriction_cond(other)? {
                            extra_conds.push(cond);
                        } else {
                            return Err(LoweringError::Unsupported(
                                "v2:trigger-inline-restriction",
                            ));
                        }
                    }
                }
            }
        } else if matches!(
            eff,
            v2::Effect::RestrictionNote(v2::EffectRestrictionNote::TriggerOnceEachTurn)
        ) {
            inline_grouping_cap = Some(TriggerGrouping::OneOrMoreOnceEachTurn);
        } else if matches!(
            eff,
            v2::Effect::RestrictionNote(v2::EffectRestrictionNote::DoThisOnlyOnceEachTurn)
        ) {
            do_this_only_once_each_turn = true;
        } else {
            exec_effects.push(eff.clone());
        }
    }
    if exec_effects.is_empty() {
        return Err(LoweringError::Unsupported("v2:trigger-empty-body"));
    }

    // For state-triggered abilities ("Whenever one or more <filter> are on the battlefield,
    // their controllers sacrifice them"), resolve `Anaphora::Them` to the matching permanent
    // filter so each controller sacrifices all matching permanents rather than the trigger source.
    if let [v2::TriggerEvent::PermanentsOnBattlefield { filter, .. }] = spec.events.as_slice() {
        for eff in &mut exec_effects {
            if let v2::Effect::ZoneOp {
                actor,
                subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them),
                ..
            } = eff
            {
                if *actor == v2::PlayerRef::ItsController {
                    *actor = v2::PlayerRef::EachPlayer;
                }
                if let v2::Effect::ZoneOp { subject, .. } = eff {
                    *subject = v2::SubjectRef::Each(filter.clone());
                }
            }
        }
    }

    let merged_spec_storage;
    let effective_spec = if extra_conds.is_empty() {
        spec
    } else {
        let mut merged_if = spec.intervening_if.clone();
        for cond in extra_conds {
            merged_if = Some(match merged_if {
                Some(existing) => v2::ConditionExpr::And(Box::new(existing), Box::new(cond)),
                None => cond,
            });
        }
        merged_spec_storage = v2::TriggerSpec {
            events: spec.events.clone(),
            intervening_if: merged_if,
            trigger_time_cond: spec.trigger_time_cond.clone(),
        };
        &merged_spec_storage
    };

    // Rewrite `PriorDifference` / `DifferenceThisWay` references in the trigger body using the
    // intervening-if comparison (e.g. `"if that player's program has fewer than five cards, they
    // draw cards equal to the difference"`).
    if let Some(cond) = effective_spec.intervening_if.as_ref()
        && let Some(diff_expr) = super::effect::derive_difference_expr(cond)
    {
        for eff in &mut exec_effects {
            super::effect::rewrite_difference_in_effect(eff, &diff_expr);
        }
    }

    // CR 603.4: a triggered ability of the form `When <event>, if <cond>, <then>. Otherwise, <else>.`
    // is NOT an intervening-if trigger — the ability always triggers, and resolves either `<then>`
    // or `<else>` depending on `<cond>`. Guard strictly so action-failure follow-ups like
    // `"you may pay {2}. If you don't, ..."` keep their CR 603.4 `intervening_if` intact.
    if let Some(cond) = effective_spec.intervening_if.as_ref()
        && let Some(v2::Effect::IfPrevious {
            succeeded: false,
            body: fallback,
        }) = exec_effects.last()
        && exec_effects.len() >= 2
        && !exec_effects[..exec_effects.len() - 1].iter().any(|eff| {
            matches!(
                eff,
                v2::Effect::Optional { .. }
                    | v2::Effect::PromptChoice { .. }
                    | v2::Effect::Unless { .. }
                    | v2::Effect::UnlessEffect { .. }
                    | v2::Effect::IfPrevious { .. }
                    | v2::Effect::BranchCondition { .. }
                    | v2::Effect::Vote { .. }
                    | v2::Effect::FriendOrFoe { .. }
                    | v2::Effect::SecretlyChoose { .. }
                    | v2::Effect::MutatePlayer {
                        mutation: v2::PlayerMutation::PayCost(_),
                        ..
                    }
            )
        })
    {
        let then_body = exec_effects[..exec_effects.len() - 1].to_vec();
        let else_body = fallback.clone();
        let uncond_spec = v2::TriggerSpec {
            events: effective_spec.events.clone(),
            intervening_if: None,
            trigger_time_cond: effective_spec.trigger_time_cond.clone(),
        };
        let branched = vec![v2::Effect::BranchCondition {
            condition: cond.clone(),
            then_body,
            else_body,
        }];
        return lower_triggered_ability_with_engine_guards(
            &uncond_spec,
            &branched,
            is_attachment,
            &extra_engine_conds,
            ctx,
        );
    }

    // CR 603.4: Do NOT hoist a body-level `BranchCondition { condition, then_body, else_body: [] }`
    // into `spec.intervening_if`. True CR 603.4 intervening-if clauses (`When <event>, if <cond>,
    // <effect>`) are parsed into `spec.intervening_if` by the trigger header parser; body-level
    // `BranchCondition` nodes represent trailing or resolution-time `if` clauses (e.g.
    // `"Whenever equipped creature attacks, draw a card if you control three or more attacking
    // creatures"` or `"Whenever Viv Vision attacks, draw a card if her power is 4 or greater"`),
    // which must always trigger and evaluate their condition only on resolution.

    // CR 603.4: a multi-sentence triggered ability whose leading sentence is an intervening-if
    // `BranchCondition` checking the triggering damage event (`DamageEventRecipientDealtExact`)
    // applies that intervening-if to the entire ability body (e.g. Matoc, Lavamancer).
    if let Some(v2::Effect::BranchCondition {
        condition: cond @ v2::ConditionExpr::DamageEventRecipientDealtExact { .. },
        then_body,
        else_body,
    }) = exec_effects.first()
        && exec_effects.len() > 1
        && else_body.is_empty()
        && !then_body.is_empty()
    {
        let merged_if = match effective_spec.intervening_if.as_ref() {
            Some(existing) => {
                v2::ConditionExpr::And(Box::new(existing.clone()), Box::new(cond.clone()))
            }
            None => cond.clone(),
        };
        let hoisted_spec = v2::TriggerSpec {
            events: effective_spec.events.clone(),
            intervening_if: Some(merged_if),
            trigger_time_cond: effective_spec.trigger_time_cond.clone(),
        };
        let mut combined_body = then_body.clone();
        combined_body.extend_from_slice(&exec_effects[1..]);
        if let Ok(hoisted) = lower_triggered_ability_with_engine_guards(
            &hoisted_spec,
            &combined_body,
            is_attachment,
            &extra_engine_conds,
            ctx,
        ) {
            return Ok(hoisted);
        }
    }

    // Split a top-level `BranchCondition { condition, then_body: [Modal], else_body: [Modal] }`
    // (e.g. `Depth Defiler`: "choose one. If it was kicked, choose both instead.") into two
    // mutually exclusive triggered abilities with world-evaluable intervening-if conditions so each
    // branch retains native `TriggeredModes` target selection.
    if let [
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        },
    ] = exec_effects.as_slice()
        && !then_body.is_empty()
        && !else_body.is_empty()
        && extract_modal_choice(then_body).is_some()
        && extract_modal_choice(else_body).is_some()
    {
        let negated = v2::ConditionExpr::Not(Box::new(condition.clone()));
        let merge_cond = |base: Option<v2::ConditionExpr>, extra: v2::ConditionExpr| match base {
            Some(existing) => Some(v2::ConditionExpr::And(Box::new(existing), Box::new(extra))),
            None => Some(extra),
        };
        let then_spec = v2::TriggerSpec {
            events: effective_spec.events.clone(),
            intervening_if: merge_cond(effective_spec.intervening_if.clone(), condition.clone()),
            trigger_time_cond: effective_spec.trigger_time_cond.clone(),
        };
        let else_spec = v2::TriggerSpec {
            events: effective_spec.events.clone(),
            intervening_if: merge_cond(effective_spec.intervening_if.clone(), negated),
            trigger_time_cond: effective_spec.trigger_time_cond.clone(),
        };
        if let (Ok(mut then_trigs), Ok(else_trigs)) = (
            lower_triggered_ability_with_engine_guards(
                &then_spec,
                then_body,
                is_attachment,
                &extra_engine_conds,
                ctx,
            ),
            lower_triggered_ability_with_engine_guards(
                &else_spec,
                else_body,
                is_attachment,
                &extra_engine_conds,
                ctx,
            ),
        ) {
            then_trigs.extend(else_trigs);
            if let Some(cap) = inline_grouping_cap {
                for trig in &mut then_trigs {
                    trig.grouping = cap;
                }
            }
            return Ok(then_trigs);
        }
    }

    if effective_spec.events.len() > 1
        && inline_grouping_cap.is_none()
        && effective_spec.events.iter().any(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::PlayerAction {
                    action: v2::PlayerTriggerKind::CardDrawn,
                    ..
                }
            )
        })
    {
        let (hit_except, rest_cond) = extract_conjunct(
            effective_spec.intervening_if.clone(),
            &is_except_first_draw_step_cond,
        );
        if hit_except.is_some() {
            let mut draw_events = Vec::new();
            let mut other_events = Vec::new();
            for ev in &effective_spec.events {
                if matches!(
                    ev,
                    v2::TriggerEvent::PlayerAction {
                        action: v2::PlayerTriggerKind::CardDrawn,
                        ..
                    }
                ) {
                    draw_events.push(ev.clone());
                } else {
                    other_events.push(ev.clone());
                }
            }
            let mut split_out = Vec::new();
            if !other_events.is_empty() {
                let other_spec = v2::TriggerSpec {
                    events: other_events,
                    intervening_if: rest_cond,
                    trigger_time_cond: effective_spec.trigger_time_cond.clone(),
                };
                split_out.extend(lower_triggered_ability_with_engine_guards(
                    &other_spec,
                    &exec_effects,
                    is_attachment,
                    &extra_engine_conds,
                    ctx,
                )?);
            }
            for draw_ev in draw_events {
                let draw_spec = v2::TriggerSpec {
                    events: vec![draw_ev],
                    intervening_if: effective_spec.intervening_if.clone(),
                    trigger_time_cond: effective_spec.trigger_time_cond.clone(),
                };
                split_out.extend(lower_triggered_ability_with_engine_guards(
                    &draw_spec,
                    &exec_effects,
                    is_attachment,
                    &extra_engine_conds,
                    ctx,
                )?);
            }
            return Ok(split_out);
        }
    }

    let rewritten_dmg_player_cond_spec;
    let effective_spec = if let [
        v2::TriggerEvent::DealsDamage {
            combat_only,
            noncombat_only,
            source,
            target: Some(v2::SubjectRef::PlayerWithCondition { player, condition }),
        },
    ] = effective_spec.events.as_slice()
    {
        let merged_if = match effective_spec.intervening_if.as_ref() {
            Some(prev) => v2::ConditionExpr::And(Box::new(prev.clone()), condition.clone()),
            None => (**condition).clone(),
        };
        rewritten_dmg_player_cond_spec = v2::TriggerSpec {
            events: vec![v2::TriggerEvent::DealsDamage {
                combat_only: *combat_only,
                noncombat_only: *noncombat_only,
                source: source.clone(),
                target: Some(v2::SubjectRef::Player(*player)),
            }],
            intervening_if: Some(merged_if),
            trigger_time_cond: effective_spec.trigger_time_cond.clone(),
        };
        &rewritten_dmg_player_cond_spec
    } else {
        effective_spec
    };

    let mut extracted_extremum_stat: Option<spellwake_engine::toolbox::PlayerExtremumStat> = None;
    let stripped_extremum_spec;
    let effective_spec = if let Some(cond) = effective_spec.intervening_if.as_ref()
        && let Some(stat) = try_extract_unique_max_player_stat(cond, ctx)?
    {
        extracted_extremum_stat = Some(stat);
        stripped_extremum_spec = v2::TriggerSpec {
            events: effective_spec.events.clone(),
            intervening_if: None,
            trigger_time_cond: effective_spec.trigger_time_cond.clone(),
        };
        &stripped_extremum_spec
    } else {
        effective_spec
    };

    let stripped_craft_spec;
    let effective_spec = if matches!(
        effective_spec.events.as_slice(),
        [v2::TriggerEvent::ZoneChange {
            from: Some(v2::ZoneKind::Battlefield),
            exclude_from: None,
            to: Some(v2::ZoneKind::Exile),
            subject: v2::SubjectRef::SelfObject,
            by_controller_spell_or_ability: false,
            ..
        }]
    ) && matches!(
        effective_spec.intervening_if.as_ref(),
        Some(v2::ConditionExpr::EventCheck(
            v2::EventCheckKind::KeywordCostPaid(v2::KeywordKind::Craft)
        ))
    ) {
        stripped_craft_spec = v2::TriggerSpec {
            events: vec![v2::TriggerEvent::KeywordCostPaid {
                keyword: v2::KeywordKind::Craft,
            }],
            intervening_if: None,
            trigger_time_cond: effective_spec.trigger_time_cond.clone(),
        };
        &stripped_craft_spec
    } else {
        effective_spec
    };

    let mut exact_dmg_batch_amount: Option<u16> = None;
    let stripped_exact_dmg_spec;
    let effective_spec = if let Some(v2::ConditionExpr::DamageEventRecipientDealtExact { amount }) =
        effective_spec.intervening_if.as_ref()
        && !effective_spec.events.is_empty()
        && effective_spec
            .events
            .iter()
            .all(|ev| matches!(ev, v2::TriggerEvent::DealsDamage { .. }))
    {
        exact_dmg_batch_amount = Some(u16::try_from(*amount).map_err(|_| {
            LoweringError::Unsupported("v2:cond:damage-event-recipient-dealt-exact")
        })?);
        stripped_exact_dmg_spec = v2::TriggerSpec {
            events: effective_spec.events.clone(),
            intervening_if: None,
            trigger_time_cond: effective_spec.trigger_time_cond.clone(),
        };
        &stripped_exact_dmg_spec
    } else {
        effective_spec
    };

    let (mut specs, mut grouping, _world_cond) =
        match lower_trigger_events_inner(effective_spec, true, is_attachment, ctx) {
            Ok(ok) => ok,
            Err(LoweringError::Unsupported("v2:trigger-incompatible-grouping"))
                if effective_spec.events.len() > 1
                    && inline_grouping_cap.is_none()
                    && !extract_trigger_header_conds(
                        &effective_spec.events,
                        effective_spec.intervening_if.as_ref(),
                        true,
                    )
                    .once_each_turn =>
            {
                let mut split_out = Vec::with_capacity(effective_spec.events.len());
                for ev in &effective_spec.events {
                    let single_spec = v2::TriggerSpec {
                        events: vec![ev.clone()],
                        intervening_if: effective_spec.intervening_if.clone(),
                        trigger_time_cond: effective_spec.trigger_time_cond.clone(),
                    };
                    split_out.extend(lower_triggered_ability_with_engine_guards(
                        &single_spec,
                        &exec_effects,
                        is_attachment,
                        &extra_engine_conds,
                        ctx,
                    )?);
                }
                return Ok(split_out);
            }
            Err(err) => return Err(err),
        };
    if let Some(cap) = inline_grouping_cap {
        grouping = merge_grouping(grouping, cap)?;
    }

    let extracted = extract_trigger_header_conds(
        &effective_spec.events,
        effective_spec.intervening_if.as_ref(),
        true,
    );
    let mut remaining_cond = extracted.remaining.as_ref();

    // Fold intervening-if "if it has a single target" into `TriggerEvent::PutOnStack`
    // (CR 603.4, e.g. Grip of Chaos) and also mark `RetargetAtRandom` to recheck on resolution.
    let mut put_on_stack_single_target = false;
    if !specs.is_empty()
        && specs
            .iter()
            .all(|s| matches!(&*s.event, EngineTriggerEvent::PutOnStack { .. }))
        && let Some(v2::ConditionExpr::SubjectMatches { subject, filter }) = remaining_cond
        && matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell)
        )
        && **filter
            == (v2::ObjectFilter {
                flags: v2::FilterFlags::SINGLE_TARGET,
                ..Default::default()
            })
    {
        for s in &mut specs {
            if let EngineTriggerEvent::PutOnStack {
                single_target_only, ..
            } = &mut *s.event
            {
                *single_target_only = true;
            }
            s.intervening_if = None;
        }
        put_on_stack_single_target = true;
        remaining_cond = None;
    }

    if let Some(min_damage) = exact_dmg_batch_amount {
        if specs.is_empty()
            || !specs.iter().all(|s| {
                matches!(
                    *s.event,
                    EngineTriggerEvent::DealsDamage { .. }
                        | EngineTriggerEvent::DealsNoncombatDamage { .. }
                )
            })
        {
            return Err(LoweringError::Unsupported(
                "v2:cond:damage-event-recipient-dealt-exact",
            ));
        }
        for s in &mut specs {
            if let EngineTriggerEvent::DealsDamage {
                source,
                recipient,
                combat_only,
            } = *s.event
            {
                *s.event = EngineTriggerEvent::DealsAtLeastDamage {
                    source,
                    recipient,
                    min_damage,
                    exact: true,
                    combat_only: combat_only.then_some(true),
                    batch_by_source: true,
                };
            } else if let EngineTriggerEvent::DealsNoncombatDamage { source, recipient } = *s.event
            {
                *s.event = EngineTriggerEvent::DealsAtLeastDamage {
                    source,
                    recipient,
                    min_damage,
                    exact: true,
                    combat_only: Some(false),
                    batch_by_source: true,
                };
            }
        }
    }

    if grouping == TriggerGrouping::OneOrMoreTogether
        && (effects_reference_that_player(&exec_effects)
            || remaining_cond.is_some_and(cond_references_that_player)
            || effective_spec
                .trigger_time_cond
                .as_ref()
                .is_some_and(cond_references_that_player))
        && specs
            .iter()
            .all(|s| trigger_event_captures_subject_player(&s.event))
    {
        grouping = TriggerGrouping::OneOrMoreByPlayer;
    }

    let mut extra_guards: Vec<EngineConditionExpr> = Vec::new();
    if let Some(ref stat) = extracted_extremum_stat {
        extra_guards.push(EngineConditionExpr::PlayerCount {
            selector: Box::new(PlayerSelector::StatExtremum {
                base: Box::new(PlayerSelector::Group(
                    spellwake_engine::program::AffectedPlayers::EachPlayer,
                )),
                stat: stat.clone(),
                highest: true,
            }),
            op: Comparison::Equal,
            count: 1,
        });
    }
    if extracted.self_dies_had_counters {
        if grouping != TriggerGrouping::EachOccurrence {
            return Err(LoweringError::Unsupported(
                "v2:cond:subject:had-counters-on-it",
            ));
        }
        extra_guards.push(EngineConditionExpr::Compare {
            left: Box::new(EngineValueExpr::CounterCount {
                subject: CounterSubjectRef::DyingSource,
                kind: None,
            }),
            op: Comparison::GreaterOrEqual,
            right: Box::new(EngineValueExpr::literal(RulesInteger::from(1))),
        });
    }
    for rc in &extra_engine_conds {
        extra_guards.push(EngineConditionExpr::Resolution(Box::new(rc.clone())));
    }
    let extra_guard = match extra_guards.len() {
        0 => None,
        1 => extra_guards.pop(),
        _ => Some(EngineConditionExpr::And(extra_guards)),
    };

    let prev_has_participant = ctx.trigger_has_participant;
    let prev_has_object_subject = ctx.trigger_has_object_subject;
    let prev_is_spell_cast = ctx.trigger_is_spell_cast;
    let prev_is_self_spell_countered_or_fizzled = ctx.trigger_is_self_spell_countered_or_fizzled;
    let prev_is_saga_final_chapter = ctx.trigger_is_saga_final_chapter;
    let prev_is_scheme_set_in_motion = ctx.trigger_is_scheme_set_in_motion;
    let prev_is_stack_entry = ctx.trigger_is_stack_entry;
    let prev_damage_event = ctx.trigger_damage_event;
    let prev_spell_color_mana_symbols = ctx.trigger_spell_color_mana_symbols;
    let prev_trigger_event_kind = ctx.trigger_event_kind;
    let prev_self_antecedent = ctx.self_antecedent;
    let prev_last_antecedent_is_source = ctx.last_antecedent_is_source;
    let prev_attached_host_antecedent = ctx.attached_host_antecedent;
    let prev_trigger_host_is_attached = ctx.trigger_host_is_attached;
    let self_attached_to_filtered_host =
        all_events_self_becomes_attached_filtered(&effective_spec.events);
    ctx.trigger_has_participant = !specs.is_empty()
        && specs
            .iter()
            .all(|s| trigger_spec_has_participant(s, grouping));
    ctx.trigger_has_object_subject = !self_attached_to_filtered_host
        && !specs.is_empty()
        && specs.iter().all(trigger_spec_has_object_subject);
    ctx.last_antecedent_is_source = false;
    ctx.trigger_is_spell_cast = !effective_spec.events.is_empty()
        && effective_spec
            .events
            .iter()
            .all(|ev| matches!(ev, v2::TriggerEvent::SpellCast { .. }));
    ctx.trigger_is_self_spell_countered_or_fizzled = !effective_spec.events.is_empty()
        && effective_spec.events.iter().all(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::SubjectState {
                    subject: v2::SubjectRef::SelfObject,
                    event: v2::SubjectTriggerKind::IsCounteredOrFizzles,
                }
            )
        });
    ctx.trigger_is_saga_final_chapter = !effective_spec.events.is_empty()
        && effective_spec.events.iter().all(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::PlayerAction {
                    action: v2::PlayerTriggerKind::SagaFinalChapterResolved,
                    ..
                }
            )
        });
    ctx.trigger_is_scheme_set_in_motion = !effective_spec.events.is_empty()
        && effective_spec.events.iter().all(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::PlayerAction {
                    action: v2::PlayerTriggerKind::SetSchemeInMotion { .. }
                        | v2::PlayerTriggerKind::SetSelfInMotion,
                    ..
                }
            )
        });
    ctx.trigger_is_stack_entry = (!effective_spec.events.is_empty()
        && effective_spec
            .events
            .iter()
            .all(trigger_event_is_stack_entry))
        || (!specs.is_empty()
            && specs
                .iter()
                .all(|s| matches!(&*s.event, EngineTriggerEvent::PutOnStack { .. })));
    ctx.trigger_damage_event = infer_trigger_damage_event(&specs);
    ctx.trigger_spell_color_mana_symbols = infer_trigger_spell_color_mana_symbols(&specs);
    ctx.trigger_event_kind = infer_trigger_event_kind(&effective_spec.events);
    if trigger_events_establish_self_antecedent(&effective_spec.events) {
        ctx.self_antecedent = true;
        // For `When this permanent becomes the target of <spell/ability>, sacrifice it`,
        // `TriggerSubject` carries the targeting stack entry (`TriggerRelated::TargetingEntry`)
        // rather than `SelfObject`; resolve permanent/creature/it anaphora to `ObjectQuery::Source`
        // while keeping `ThatSpell`/`StackTargetSelector::Triggering` bound to the targeting entry.
        if ctx.trigger_has_object_subject
            && effective_spec.events.iter().all(|ev| {
                matches!(
                    ev,
                    v2::TriggerEvent::BecomesTarget {
                        subject: v2::SubjectRef::SelfObject,
                        ..
                    }
                )
            })
        {
            ctx.last_antecedent_is_source = true;
        }
    }
    if matches!(
        effective_spec.intervening_if,
        Some(v2::ConditionExpr::Flag(
            v2::ConditionFlag::StartedTurnUntapped
        ))
    ) {
        ctx.self_antecedent = true;
    }
    if !effective_spec.events.is_empty()
        && effective_spec
            .events
            .iter()
            .all(trigger_event_establishes_attached_host_antecedent)
    {
        ctx.attached_host_antecedent = true;
    }
    if !effective_spec.events.is_empty()
        && effective_spec
            .events
            .iter()
            .all(trigger_event_involves_attached_host)
    {
        ctx.trigger_host_is_attached = true;
    }
    if let Some(cond) = effective_spec
        .intervening_if
        .as_ref()
        .or(effective_spec.trigger_time_cond.as_ref())
    {
        match cond_sole_object_antecedent(cond) {
            CondAntecedent::SelfObject => {
                if ctx.trigger_has_object_subject {
                    ctx.last_antecedent_is_source = true;
                } else {
                    ctx.self_antecedent = true;
                }
            }
            CondAntecedent::AttachedHost
                if !ctx.trigger_has_object_subject || ctx.self_antecedent =>
            {
                ctx.attached_host_antecedent = true;
            }
            CondAntecedent::AttachedHost | CondAntecedent::None | CondAntecedent::Ambiguous => {}
        }
    }
    let prev_extremum_stat = ctx.extremum_player_stat.clone();
    if let Some(ref stat) = extracted_extremum_stat {
        ctx.extremum_player_stat = Some(stat.clone());
    }
    let prev_if_filter = ctx.intervening_if_object_filter;
    let prev_if_linked = ctx.intervening_if_linked_exile;
    let prev_if_count = ctx.intervening_if_count_expr.take();
    if let Some(v2::ConditionExpr::SacrificedPermanentThisTurn {
        player: v2::PlayerRef::You,
        filter,
    }) = effective_spec.intervening_if.as_ref()
        && **filter
            == (v2::ObjectFilter {
                any_permanent: true,
                ..Default::default()
            })
    {
        ctx.intervening_if_count_expr = Some(EngineValueExpr::PlayerStat(
            spellwake_engine::program::PlayerStatExpr::ControllerSacrificedThisTurn,
        ));
    }
    let prev_life_paid_to_activate = ctx.trigger_life_paid_to_activate;
    ctx.trigger_life_paid_to_activate = matches!(
        effective_spec.intervening_if.as_ref(),
        Some(v2::ConditionExpr::Flag(
            v2::ConditionFlag::LifePaidToActivate
        ))
    );
    for cond in effective_spec
        .intervening_if
        .as_ref()
        .into_iter()
        .chain(effective_spec.trigger_time_cond.as_ref())
    {
        if ctx.intervening_if_object_filter.is_none() {
            let prev_extract_trig = ctx.in_trigger;
            ctx.in_trigger = true;
            let extracted = extract_intervening_if_battlefield_filter(cond, ctx);
            ctx.in_trigger = prev_extract_trig;
            if let Some(flt) = extracted {
                ctx.intervening_if_object_filter = Some(flt);
            }
        }
        if intervening_if_references_linked_exile(cond) {
            ctx.intervening_if_linked_exile = true;
            ctx.self_antecedent = true;
        }
    }
    // CR 603.4: lower world-evaluable intervening-if BEFORE lowering the trigger body and
    // with `last_antecedent_is_source = false` so `"it"` inside the intervening-if itself
    // (e.g. "Whenever another creature enters, if it has greater toughness than ~") refers
    // to the triggering object rather than `~` (whose antecedent applies to the body after
    // the intervening-if).
    let prev_in_trig = ctx.in_trigger;
    let body_last_ante = ctx.last_antecedent_is_source;
    ctx.in_trigger = true;
    ctx.last_antecedent_is_source = false;
    let prev_intervening_subtypes = ctx.intervening_if_non_self_subject_subtypes.take();
    if ctx.trigger_has_object_subject && !ctx.self_antecedent {
        let mut ev_subtypes: Vec<String> = Vec::new();
        for ev in &effective_spec.events {
            let flt_opt = match ev {
                v2::TriggerEvent::ZoneChange { subject, .. }
                | v2::TriggerEvent::Dies { subject }
                | v2::TriggerEvent::Attacks {
                    subject: Some(subject),
                    ..
                } => match subject {
                    v2::SubjectRef::Group(f)
                    | v2::SubjectRef::All(f)
                    | v2::SubjectRef::Each(f)
                    | v2::SubjectRef::Counted { filter: f, .. } => Some(f),
                    _ => None,
                },
                _ => None,
            };
            if let Some(f) = flt_opt {
                for st in &f.subtypes {
                    if !ev_subtypes.iter().any(|s| s.eq_ignore_ascii_case(st)) {
                        ev_subtypes.push(st.clone());
                    }
                }
            }
        }
        if !ev_subtypes.is_empty() {
            ctx.intervening_if_non_self_subject_subtypes = Some(ev_subtypes);
        }
    }
    let trigger_time_intervening_if = remaining_cond
        .and_then(|rc_ir| lower_condition_expr(rc_ir, ctx).ok())
        .filter(is_trigger_time_evaluable_condition);
    ctx.in_trigger = prev_in_trig;
    ctx.last_antecedent_is_source = body_last_ante;
    let exec_body_res =
        lower_triggered_body_with_extra_guard(&exec_effects, remaining_cond, extra_guard, ctx);
    ctx.intervening_if_non_self_subject_subtypes = prev_intervening_subtypes;
    ctx.extremum_player_stat = prev_extremum_stat;
    ctx.intervening_if_object_filter = prev_if_filter;
    ctx.intervening_if_linked_exile = prev_if_linked;
    ctx.intervening_if_count_expr = prev_if_count;
    ctx.trigger_life_paid_to_activate = prev_life_paid_to_activate;
    ctx.trigger_has_participant = prev_has_participant;
    ctx.trigger_has_object_subject = prev_has_object_subject;
    ctx.trigger_is_spell_cast = prev_is_spell_cast;
    ctx.trigger_is_self_spell_countered_or_fizzled = prev_is_self_spell_countered_or_fizzled;
    ctx.trigger_is_saga_final_chapter = prev_is_saga_final_chapter;
    ctx.trigger_is_scheme_set_in_motion = prev_is_scheme_set_in_motion;
    ctx.trigger_is_stack_entry = prev_is_stack_entry;
    ctx.trigger_damage_event = prev_damage_event;
    ctx.trigger_spell_color_mana_symbols = prev_spell_color_mana_symbols;
    ctx.trigger_event_kind = prev_trigger_event_kind;
    ctx.self_antecedent = prev_self_antecedent;
    ctx.last_antecedent_is_source = prev_last_antecedent_is_source;
    ctx.attached_host_antecedent = prev_attached_host_antecedent;
    ctx.trigger_host_is_attached = prev_trigger_host_is_attached;
    let mut exec_body = exec_body_res?;
    if do_this_only_once_each_turn && !exec_body.instructions.is_empty() {
        let once_slot = ctx.alloc_binding()?;
        let once_key = spellwake_engine::toolbox::StateTrackKeySpec {
            scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                spellwake_engine::toolbox::ObjectQuery::Source,
            )),
            name: format!("v2:do_this_once:{}", once_slot.0),
        };
        let not_done_cond = EngineConditionExpr::Compare {
            left: Box::new(EngineValueExpr::StateTrackInt(Box::new(once_key.clone()))),
            op: spellwake_engine::program::Comparison::Equal,
            right: Box::new(EngineValueExpr::literal(0)),
        };
        let mark_done = Instruction::UpdateStateTrack {
            key: Box::new(once_key),
            op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                EngineValueExpr::literal(1),
            )),
        };
        let opt_pos = exec_body
            .instructions
            .iter()
            .position(|ins| matches!(ins, Instruction::OptionalSequence { .. }));
        if let Some(opt_idx) = opt_pos {
            let orig_len = match exec_body.instructions[opt_idx] {
                Instruction::OptionalSequence { instructions, .. } => instructions,
                _ => 0,
            };
            let insert_at = opt_idx + 1 + orig_len;
            if insert_at <= exec_body.instructions.len() {
                for ins in &mut exec_body.instructions {
                    ins.shift_jumps(1, insert_at);
                }
                if let Instruction::OptionalSequence { instructions, .. } =
                    &mut exec_body.instructions[opt_idx]
                {
                    *instructions += 1;
                }
                exec_body.instructions.insert(insert_at, mark_done);
            }
            let end_dest = exec_body.instructions.len() + 1;
            for ins in &mut exec_body.instructions {
                ins.shift_jumps(1, 0);
            }
            exec_body.instructions.insert(
                0,
                Instruction::BranchCondition {
                    condition: Box::new(not_done_cond),
                    destination: end_dest,
                },
            );
        } else {
            let end_dest = exec_body.instructions.len() + 2;
            for ins in &mut exec_body.instructions {
                ins.shift_jumps(2, 0);
            }
            exec_body.instructions.insert(0, mark_done);
            exec_body.instructions.insert(
                0,
                Instruction::BranchCondition {
                    condition: Box::new(not_done_cond),
                    destination: end_dest,
                },
            );
        }
    }
    if put_on_stack_single_target {
        if exec_body.instructions.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:trigger:put-on-stack-single-target-body",
            ));
        }
        for op in &mut exec_body.instructions {
            if let Instruction::StackOp(spec) = op
                && spec.target == spellwake_engine::toolbox::StackTargetSelector::Triggering
                && let spellwake_engine::toolbox::StackOpKind::RetargetAtRandom {
                    single_target_only,
                    ..
                } = &mut spec.op
            {
                *single_target_only = true;
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:trigger:put-on-stack-single-target-body",
                ));
            }
        }
    }

    let self_in_graveyard = effects_reference_self_in_graveyard(&exec_effects)
        || effective_spec
            .intervening_if
            .as_ref()
            .is_some_and(cond_requires_self_in_graveyard)
        || effective_spec
            .trigger_time_cond
            .as_ref()
            .is_some_and(cond_requires_self_in_graveyard);
    let self_in_exile = effective_spec
        .intervening_if
        .as_ref()
        .is_some_and(cond_requires_self_in_exile)
        || effective_spec
            .trigger_time_cond
            .as_ref()
            .is_some_and(cond_requires_self_in_exile);
    let mut out = Vec::with_capacity(specs.len());
    for mut cond_spec in specs {
        let is_self_or_attached_dies = matches!(
            &*cond_spec.event,
            EngineTriggerEvent::Dies {
                subject: spellwake_engine::program::ObjectFilter::Clause(c),
                ..
            } if matches!(
                c.source_relation,
                spellwake_engine::program::SourceRelation::SelfObject
                    | spellwake_engine::program::SourceRelation::AttachedToSelf
            )
        );
        if self_in_graveyard
            && cond_spec.zone == TriggerZone::Battlefield
            && !is_self_or_attached_dies
        {
            cond_spec.zone = TriggerZone::Graveyard;
        } else if self_in_exile && cond_spec.zone == TriggerZone::Battlefield {
            cond_spec.zone = TriggerZone::Exile;
        }
        if let Some(ref gate) = trigger_time_intervening_if {
            cond_spec.intervening_if = Some(match cond_spec.intervening_if.take() {
                Some(existing) if existing == *gate => existing,
                Some(existing) => EngineConditionExpr::and(existing, gate.clone()),
                None => gate.clone(),
            });
            // Only enable automatic recheck of `cond_spec.intervening_if` when there is no
            // trigger-time-only condition merged into it; when `trigger_time_cond` is present,
            // `remaining_cond` is still re-checked on resolution via `prepend_intervening_if_guard`.
            if effective_spec.trigger_time_cond.is_none() {
                cond_spec.recheck_on_resolution = true;
            }
        }
        for rc in &extra_engine_conds {
            let gate = EngineConditionExpr::from_resolution(rc.clone());
            cond_spec.intervening_if = Some(match cond_spec.intervening_if.take() {
                Some(existing) => EngineConditionExpr::and(existing, gate),
                None => gate,
            });
        }
        if cond_spec.zone == TriggerZone::Battlefield
            && let Some(ref cond) = cond_spec.intervening_if
            && engine_cond_mentions_source_zone(
                cond,
                spellwake_engine::program::SourceZoneKind::Command,
            )
        {
            cond_spec.zone = if engine_cond_mentions_source_zone(
                cond,
                spellwake_engine::program::SourceZoneKind::Battlefield,
            ) {
                TriggerZone::BattlefieldOrCommand
            } else {
                TriggerZone::CommandZone
            };
        }
        let mut body = exec_body.clone();
        // Resolve the name predicate on the revealed search result. Both
        // destinations must describe the same single-card search.
        if let [
            Instruction::BranchCondition {
                condition,
                destination: 3,
            },
            Instruction::SearchLibrary { filter: yes },
            Instruction::Jump { destination: 4 },
            Instruction::SearchLibrary { filter: no },
        ] = body.instructions.as_slice()
            && let EngineConditionExpr::Compare {
                left,
                op: Comparison::GreaterOrEqual,
                right,
            } = condition.as_ref()
            && **right == EngineValueExpr::literal(1)
            && let EngineValueExpr::LastActionMatchingCount(filter) = left.as_ref()
            && let ObjectFilter::Clause(clause) = filter.as_ref()
            && let Some(spellwake_engine::program::ExactNameOrDraft::Exact(name)) =
                clause.name_or_draft
            && matches!(
                yes.destination,
                spellwake_engine::program::SearchDestination::Battlefield {
                    tapped: false,
                    post_entry: spellwake_engine::program::SearchBattlefieldPostEntry::None
                }
            )
            && yes.reveal
            && yes.count == spellwake_engine::program::SearchCount::UpTo(1)
            && no.destination == spellwake_engine::program::SearchDestination::Hand
        {
            let mut search = yes.clone();
            search.destination = no.destination;
            if &search == no {
                search.destination =
                    spellwake_engine::program::SearchDestination::BattlefieldIfNamed(name);
                body.instructions = vec![Instruction::SearchLibrary { filter: search }];
            }
        }
        // An explore qualifier selects the triggering event, including when
        // the revealed card has already moved. Empty libraries match neither.
        if let EngineTriggerEvent::StatusChanged { kind, .. } = &mut *cond_spec.event
            && *kind == StatusTriggerKind::Explored
            && let Some(Instruction::BranchCondition { condition, .. }) =
                body.instructions.first_mut()
            && let EngineConditionExpr::Compare { left, .. } = condition.as_ref()
            && let EngineValueExpr::LastActionMatchingCount(filter) = left.as_ref()
            && let spellwake_engine::program::ObjectFilter::Clause(clause) = filter.as_ref()
        {
            let land = spellwake_engine::program::CardTypeMask::LAND;
            if clause.any_types == land || clause.forbidden_types == land {
                *kind = StatusTriggerKind::ExploredCard {
                    land: clause.any_types == land,
                };
                **condition = EngineConditionExpr::Always(true);
            }
        }
        out.push(TriggeredAbility {
            id: ctx.alloc_triggered_id(),
            condition: cond_spec,
            grouping,
            body,
        });
    }
    Ok(out)
}

fn is_trigger_time_evaluable_condition(cond: &EngineConditionExpr) -> bool {
    match cond {
        EngineConditionExpr::Always(_)
        | EngineConditionExpr::RoomDoorUnlocked(_)
        | EngineConditionExpr::ClassLevel { .. }
        | EngineConditionExpr::SelectorCount { .. }
        | EngineConditionExpr::AttachedHostMatches(_)
        | EngineConditionExpr::PreviousTurnCasts(_)
        | EngineConditionExpr::TriggeringAbilityNotMana
        | EngineConditionExpr::ControlsSameNameCount { .. }
        | EngineConditionExpr::AnyOpponentLostLifeAtLeast(_)
        | EngineConditionExpr::TurnDamageSources { .. } => true,
        EngineConditionExpr::And(cs) | EngineConditionExpr::Or(cs) => {
            cs.iter().all(is_trigger_time_evaluable_condition)
        }
        EngineConditionExpr::Not(c) => is_trigger_time_evaluable_condition(c),
        EngineConditionExpr::Compare { left, right, .. } => {
            left.is_world_evaluable() && right.is_world_evaluable()
        }
        EngineConditionExpr::Resolution(rc) => {
            rc.left.is_world_evaluable() && rc.right.is_world_evaluable()
        }
        EngineConditionExpr::PlayerCount { .. } => true,
        EngineConditionExpr::ControlsMeldPair
        | EngineConditionExpr::BoundBool(_)
        | EngineConditionExpr::TargetIsPlayer
        | EngineConditionExpr::NonEmpty(_)
        | EngineConditionExpr::AllMatch { .. }
        | EngineConditionExpr::AnyMatch { .. }
        | EngineConditionExpr::HasTag { .. }
        | EngineConditionExpr::ObjectHasBoundCounterKind { .. }
        | EngineConditionExpr::EachCouldExchangeBlockers { .. }
        | EngineConditionExpr::SpellWouldDestroy { .. }
        | EngineConditionExpr::AllShareCardType { .. }
        | EngineConditionExpr::AnyObjectHasActivatedAbility { .. } => false,
    }
}

fn effects_reference_self_in_graveyard(effects: &[v2::Effect]) -> bool {
    effects.iter().any(|eff| match eff {
        v2::Effect::ZoneOp { subject, from, .. } => {
            matches!(subject, v2::SubjectRef::SelfObject)
                && from.iter().any(|z| z.zone == v2::ZoneKind::Graveyard)
        }
        v2::Effect::ApplyContinuous { effect, .. } => matches!(
            effect.as_ref(),
            v2::StaticAbility::ZoneCastPermission {
                subject: Some(v2::SubjectRef::SelfObject),
                zone: Some(z),
                ..
            } if z.zone == v2::ZoneKind::Graveyard
        ),
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::Unless { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::ForEach { body, .. } => effects_reference_self_in_graveyard(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            effects_reference_self_in_graveyard(then_body)
                || effects_reference_self_in_graveyard(else_body)
        }
        _ => false,
    })
}

/// Lower a triggered ability effect body (including modal triggered abilities into native
/// [`TriggeredModes`]) with `ctx.in_trigger = true` and an optional intervening-if guard.
pub(crate) fn lower_triggered_body(
    exec_effects: &[v2::Effect],
    remaining_cond: Option<&v2::ConditionExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    lower_triggered_body_with_extra_guard(exec_effects, remaining_cond, None, ctx)
}

fn lower_triggered_body_with_extra_guard(
    exec_effects: &[v2::Effect],
    remaining_cond: Option<&v2::ConditionExpr>,
    extra_guard: Option<EngineConditionExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    let prev_in_trigger = ctx.in_trigger;
    let prev_died_filter = ctx.intervening_died_card_filter;
    ctx.in_trigger = true;
    if let Some(v2::ConditionExpr::PlayerTurnEvent {
        event: v2::TurnEventKind::CreatureDied,
        filter: Some(flt),
        ..
    }) = remaining_cond
        && let Ok(base_flt) = super::filter::lower_object_filter(flt, ctx)
    {
        ctx.intervening_died_card_filter =
            Some(base_flt.with_flags(spellwake_engine::program::ObjectFilterFlags::DIED_THIS_TURN));
    }
    let result = lower_triggered_body_inner(exec_effects, remaining_cond, extra_guard, ctx);
    ctx.in_trigger = prev_in_trigger;
    ctx.intervening_died_card_filter = prev_died_filter;
    result
}

fn lower_triggered_body_inner(
    exec_effects: &[v2::Effect],
    remaining_cond: Option<&v2::ConditionExpr>,
    extra_guard: Option<EngineConditionExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    let parsed_guard = match remaining_cond {
        Some(cond) => {
            let saved_last_ante = ctx.last_antecedent_is_source;
            ctx.last_antecedent_is_source = false;
            let res = lower_condition_expr(cond, ctx);
            ctx.last_antecedent_is_source = saved_last_ante;
            Some(res?)
        }
        None => None,
    };
    let guard_cond = match (parsed_guard, extra_guard) {
        (Some(a), Some(b)) => Some(EngineConditionExpr::And(vec![a, b])),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };

    let rewritten_effects_storage;
    let effective_effects = if let Some(cond) = remaining_cond
        && let Some(diff_expr) = derive_difference_expr(cond)
    {
        let (rewritten, changed) = rewrite_difference_in_effects(exec_effects, &diff_expr);
        if changed {
            rewritten_effects_storage = rewritten;
            rewritten_effects_storage.as_slice()
        } else {
            exec_effects
        }
    } else {
        exec_effects
    };

    let modal_token_storage;
    let effective_effects =
        if let Some(fused) = super::effect::try_normalize_modal_base_token(effective_effects) {
            modal_token_storage = fused;
            modal_token_storage.as_slice()
        } else {
            effective_effects
        };

    let mut bound_dynamic_max: Option<Box<EngineValueExpr>> = None;
    let mut modal_optional = false;
    let mut modal_conditional_alt: Option<(&v2::ConditionExpr, v2::ChoiceCount, bool)> = None;
    let modal_slice = if let Some(mc) = extract_conditional_modal_choice(effective_effects) {
        modal_conditional_alt = mc.conditional_alt;
        Some((mc.prefix, mc.base_count, mc.modes, mc.suffix))
    } else if let [
        v2::Effect::BindVariable {
            var: v2::VarName::X,
            expr,
            body,
        },
    ] = effective_effects
        && let Some((p, v2::ChoiceCount::UpToX, modes, s)) = extract_modal_choice(body)
    {
        let x_val = super::value::lower_value_expr(expr, ctx)?;
        bound_dynamic_max = Some(Box::new(x_val));
        Some((p, v2::ChoiceCount::UpToX, modes, s))
    } else if let [
        v2::Effect::Optional {
            actor: v2::PlayerRef::You,
            body,
        },
    ] = effective_effects
        && let Some((
            p,
            count @ v2::ChoiceCount::EachModeDifferentPlayer { up_to: false, .. },
            modes,
            s,
        )) = extract_modal_choice(body)
    {
        modal_optional = true;
        Some((p, count, modes, s))
    } else {
        None
    };

    let modal_depends_on_prefix_coin_flip =
        modal_slice
            .as_ref()
            .is_some_and(|(prefix_effs, _, modes, _)| {
                let prefix_flips_coin = prefix_effs.iter().any(|e| match e {
                    v2::Effect::MutatePlayer {
                        mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::FlipCoin),
                        ..
                    } => true,
                    v2::Effect::ForEach { body, .. } => body.iter().any(|inner| {
                        matches!(
                            inner,
                            v2::Effect::MutatePlayer {
                                mutation: v2::PlayerMutation::Action(
                                    v2::PlayerActionKind::FlipCoin
                                ),
                                ..
                            }
                        )
                    }),
                    _ => false,
                });
                prefix_flips_coin
                    && modes.iter().any(|m| {
                        m.body.iter().any(|e| match e {
                            v2::Effect::ZoneOp {
                                subject: v2::SubjectRef::TargetObject { filter, .. },
                                ..
                            } => filter.stat_bounds.iter().any(|b| {
                                matches!(
                                    b.value.as_ref(),
                                    v2::ValueExpr::CoinsHeadsCount | v2::ValueExpr::CoinsTailsCount
                                )
                            }),
                            _ => false,
                        })
                    })
            });

    if !modal_depends_on_prefix_coin_flip
        && let Some((prefix_effs, choice_count, modes, suffix_effs)) = modal_slice
    {
        if modes.len() < 2 {
            return Err(LoweringError::Unsupported("v2:trigger:modal-too-few"));
        }
        let modal_spec = lower_conditional_modal_choice_spec(
            choice_count,
            modal_conditional_alt,
            modes.len(),
            ctx,
        )?;
        let triggered_random = matches!(
            modal_spec.dynamic_count.as_deref(),
            Some(DynamicModalCount::Random(n)) if *n == modal_spec.min && *n == modal_spec.max
        );
        let triggered_up_to_x = bound_dynamic_max.is_some()
            || matches!(
                modal_spec.dynamic_count.as_deref(),
                Some(DynamicModalCount::UpToExpr(EngineValueExpr::EventValue(
                    EventValueKind::ChosenX
                )))
            );
        let triggered_distinct_players = matches!(
            modal_spec.dynamic_count.as_deref(),
            Some(DynamicModalCount::EachModeDifferentPlayer)
        );
        let native_triggered_modes =
            triggered_random || triggered_up_to_x || triggered_distinct_players;

        if !native_triggered_modes && let Some(dynamic_count) = modal_spec.dynamic_count {
            if modal_spec.uniqueness != ModalUniqueness::None
                || modal_spec.conditional_maximum.is_some()
            {
                return Err(LoweringError::Unsupported(
                    "v2:modal:unsupported-choice-count",
                ));
            }
            let prefix_ins = if prefix_effs.is_empty() {
                Vec::new()
            } else {
                let pb = lower_effect_body(prefix_effs, ctx)?;
                if *pb.target != BodyTarget::None
                    || pb.triggered_modes().is_some()
                    || pb
                        .instructions
                        .iter()
                        .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
                {
                    return Err(LoweringError::Unsupported("v2:trigger:modal-prefix-target"));
                }
                pb.instructions
            };
            let suffix_ins = if suffix_effs.is_empty() {
                Vec::new()
            } else {
                let sb = lower_effect_body(suffix_effs, ctx)?;
                if *sb.target != BodyTarget::None
                    || sb.triggered_modes().is_some()
                    || sb
                        .instructions
                        .iter()
                        .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
                {
                    return Err(LoweringError::Unsupported("v2:trigger:modal-suffix-target"));
                }
                sb.instructions
            };
            let mut options = Vec::with_capacity(modes.len());
            let mut labels = Vec::with_capacity(modes.len());
            let mode_flow_snap = ctx.snapshot_mode_flow_state();
            for (idx, m) in modes.iter().enumerate() {
                ctx.restore_mode_flow_state(&mode_flow_snap);
                let mb = lower_effect_body(&m.body, ctx)?;
                if mb.instructions.is_empty() || mb.triggered_modes().is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger:modal-option-invalid",
                    ));
                }
                if *mb.target != BodyTarget::None {
                    return Err(LoweringError::Unsupported(
                        "v2:modal:unsupported-choice-count",
                    ));
                }
                labels.push(format!("mode_{}", idx + 1));
                options.push(mb);
            }
            ctx.restore_mode_flow_state(&mode_flow_snap);
            let bind_to = ctx.alloc_binding()?;
            let mut instructions = Vec::with_capacity(prefix_ins.len() + 1 + suffix_ins.len());
            instructions.extend(prefix_ins);
            instructions.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::Options {
                    labels,
                    min: modal_spec.min,
                    max: modal_spec.max,
                    allow_repeat: modal_spec.allow_repeat,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: Some(dynamic_count),
                },
                category: ChoiceCategory::Modal,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: options,
            })));
            let suffix_offset = isize::try_from(instructions.len())
                .map_err(|_| LoweringError::Unsupported("v2:trigger:modal-suffix-offset"))?;
            for mut ins in suffix_ins {
                ins.shift_jumps(suffix_offset, 0);
                instructions.push(ins);
            }
            if let Some(gc) = guard_cond {
                prepend_intervening_if_guard(&mut instructions, gc);
            }
            return Ok(ExecutableBody::new(BodyTarget::None, instructions));
        }
        let prefix = if prefix_effs.is_empty() {
            None
        } else {
            let mut pb = lower_effect_body(prefix_effs, ctx)?;
            if *pb.target != BodyTarget::None
                || pb.triggered_modes().is_some()
                || pb
                    .instructions
                    .iter()
                    .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
            {
                return Err(LoweringError::Unsupported("v2:trigger:modal-prefix-target"));
            }
            if let Some(gc) = guard_cond.clone() {
                prepend_intervening_if_guard(&mut pb.instructions, gc);
            }
            Some(Box::new(pb))
        };
        let suffix = if suffix_effs.is_empty() {
            None
        } else {
            let mut sb = lower_effect_body(suffix_effs, ctx)?;
            if *sb.target != BodyTarget::None
                || sb.triggered_modes().is_some()
                || sb
                    .instructions
                    .iter()
                    .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
            {
                return Err(LoweringError::Unsupported("v2:trigger:modal-suffix-target"));
            }
            if let Some(gc) = guard_cond.clone() {
                prepend_intervening_if_guard(&mut sb.instructions, gc);
            }
            Some(Box::new(sb))
        };
        let mut options = Vec::with_capacity(modes.len());
        let mode_flow_snap = ctx.snapshot_mode_flow_state();
        for m in modes {
            ctx.restore_mode_flow_state(&mode_flow_snap);
            let mut mb = lower_effect_body(&m.body, ctx)?;
            if mb.instructions.is_empty() || mb.triggered_modes().is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:trigger:modal-option-invalid",
                ));
            }
            if let Some(gc) = guard_cond.clone() {
                prepend_intervening_if_guard(&mut mb.instructions, gc);
            }
            options.push(mb);
        }
        ctx.restore_mode_flow_state(&mode_flow_snap);
        return Ok(ExecutableBody::with_triggered_modes(TriggeredModes {
            minimum: modal_spec.min,
            maximum: modal_spec.max,
            distinct_targets: triggered_distinct_players,
            allow_repeat: modal_spec.allow_repeat,
            uniqueness: modal_spec.uniqueness,
            prefix,
            suffix,
            options,
            up_to_x: triggered_up_to_x,
            random: triggered_random,
            dynamic_max: bound_dynamic_max,
            optional: modal_optional,
            conditional_maximum: modal_spec.conditional_maximum,
        }));
    }

    let mut exec_body = lower_effect_body(effective_effects, ctx)?;
    if let Some(gc) = guard_cond {
        prepend_intervening_if_guard(&mut exec_body.instructions, gc);
    }
    Ok(exec_body)
}

/// Lower a `v2::TriggerSpec` into one or more engine [`EngineTriggerSpec`] headers,
/// a [`TriggerGrouping`], and an optional world-evaluable [`ResolutionCondition`].
///
/// Multiple trigger specs are returned when a compound `v2::TriggerSpec` mixes incompatible
/// trigger zones (for example, `"When you cast or cycle ~"` uses `TriggerZone::Stack` and
/// `TriggerZone::Any`). Compatible multi-event specs are merged into `TriggerEvent::AnyOf`.
///
/// # Errors
/// Returns [`LoweringError::Unsupported`] when `spec.events` is empty or any event/condition
/// cannot be faithfully represented in the engine.
pub(crate) fn lower_trigger_events(
    spec: &v2::TriggerSpec,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(
    Vec<EngineTriggerSpec>,
    TriggerGrouping,
    Option<ResolutionCondition>,
)> {
    lower_trigger_events_inner(spec, false, false, ctx)
}

fn lower_trigger_events_inner(
    spec: &v2::TriggerSpec,
    allow_self_dies_had_counters: bool,
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(
    Vec<EngineTriggerSpec>,
    TriggerGrouping,
    Option<ResolutionCondition>,
)> {
    if spec.events.is_empty() {
        return Err(LoweringError::Unsupported("v2:trigger-empty-events"));
    }

    let extracted = extract_trigger_header_conds(
        &spec.events,
        spec.intervening_if.as_ref(),
        allow_self_dies_had_counters,
    );
    let once_each_turn = extracted.once_each_turn;
    let attacking_alone = extracted.attacking_alone;
    let remaining_cond = extracted.remaining.as_ref();

    let mut lowered_specs: Vec<EngineTriggerSpec> = Vec::new();
    let mut grouping = if once_each_turn {
        TriggerGrouping::OneOrMoreOnceEachTurn
    } else {
        TriggerGrouping::EachOccurrence
    };

    let mut idx = 0usize;
    while idx < spec.events.len() {
        // Fold adjacent `SpellCast` + `SpellCopied` with matching caster & spell filter into `include_copy: true`.
        if let (
            v2::TriggerEvent::SpellCast {
                caster,
                spell,
                from_outside_hand,
            },
            Some(v2::TriggerEvent::SpellCopied {
                caster: copy_caster,
                spell: copy_spell,
            }),
        ) = (&spec.events[idx], spec.events.get(idx + 1))
            && caster == copy_caster
            && (copy_spell.is_none() || copy_spell == spell)
        {
            let built = lower_spell_cast_event(
                *caster,
                spell.as_ref(),
                *from_outside_hand,
                true,
                &extracted.spell_cast_keywords,
                is_attachment,
                ctx,
            )?;
            lowered_specs.push(built);
            idx += 2;
            continue;
        }

        // Fold adjacent `Dies` + `ZoneChange { from: None, to: Some(CommandZone) }` on the same
        // subject into `DiesTriggerMode::OrCommandZone` (e.g. `Reyhan, Last of the Abzan`).
        if let (
            v2::TriggerEvent::Dies { subject: dies_subj },
            Some(v2::TriggerEvent::ZoneChange {
                from: None,
                exclude_from: None,
                to: Some(v2::ZoneKind::CommandZone),
                subject: cmd_subj,
                by_controller_spell_or_ability: false,
                ..
            }),
        ) = (&spec.events[idx], spec.events.get(idx + 1))
            && dies_subj == cmd_subj
        {
            let (filters, ev_grouping) = lower_trigger_subject_list(dies_subj, ctx)?;
            grouping = merge_grouping(grouping, ev_grouping)?;
            for mut f in filters {
                if extracted.dies_or_leaves_had_counters {
                    f = f.with_flags(ObjectFilterFlags::WITH_ANY_COUNTER);
                }
                lowered_specs.push(EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                    subject: f,
                    mode: DiesTriggerMode::OrCommandZone,
                }));
            }
            idx += 2;
            continue;
        }

        let (mut ev_specs, ev_grouping) = lower_single_trigger_event(
            &spec.events[idx],
            attacking_alone,
            &extracted,
            is_attachment,
            ctx,
        )?;
        // Multi-event triggers like "Whenever you play a land or cast a spell" pair
        // `PlayerAction(LandPlayed)` with `SpellCast { spell: None }`; in that context
        // `SpellCast` watches any spell cast by the controller from the battlefield rather
        // than self-casting this permanent from the stack.
        if spec.events.len() > 1
            && spec
                .events
                .iter()
                .any(|e| matches!(e, v2::TriggerEvent::PlayerAction { .. }))
        {
            for s in &mut ev_specs {
                if let EngineTriggerEvent::SpellCast {
                    ref mut self_cast, ..
                } = *s.event
                    && *self_cast
                {
                    *self_cast = false;
                    s.zone = TriggerZone::Battlefield;
                }
            }
        }
        grouping = merge_grouping(grouping, ev_grouping)?;
        lowered_specs.append(&mut ev_specs);
        idx += 1;
    }

    if lowered_specs.is_empty() {
        return Err(LoweringError::Unsupported("v2:trigger-empty-lowered"));
    }

    if grouping == TriggerGrouping::OneOrMoreTogether
        && (remaining_cond.is_some_and(cond_references_that_player)
            || spec
                .trigger_time_cond
                .as_ref()
                .is_some_and(cond_references_that_player))
        && lowered_specs
            .iter()
            .all(|s| trigger_event_captures_subject_player(&s.event))
    {
        grouping = TriggerGrouping::OneOrMoreByPlayer;
    }

    let (trigger_cond, world_res_cond, trigger_time_only_cond) = if remaining_cond.is_none()
        && spec.trigger_time_cond.is_none()
    {
        (None, None, None)
    } else {
        let prev = ctx.in_trigger;
        let prev_is_spell_cast = ctx.trigger_is_spell_cast;
        let prev_is_self_spell_countered_or_fizzled =
            ctx.trigger_is_self_spell_countered_or_fizzled;
        let prev_is_saga_final_chapter = ctx.trigger_is_saga_final_chapter;
        let prev_is_stack_entry = ctx.trigger_is_stack_entry;
        let prev_has_participant = ctx.trigger_has_participant;
        let prev_has_object_subject = ctx.trigger_has_object_subject;
        let prev_damage_event = ctx.trigger_damage_event;
        let prev_spell_color_mana_symbols = ctx.trigger_spell_color_mana_symbols;
        let prev_trigger_event_kind = ctx.trigger_event_kind;
        let prev_self_antecedent = ctx.self_antecedent;
        let prev_last_antecedent_is_source = ctx.last_antecedent_is_source;
        let prev_attached_host_antecedent = ctx.attached_host_antecedent;
        let prev_trigger_host_is_attached = ctx.trigger_host_is_attached;
        ctx.in_trigger = true;
        ctx.trigger_is_spell_cast = !spec.events.is_empty()
            && spec
                .events
                .iter()
                .all(|ev| matches!(ev, v2::TriggerEvent::SpellCast { .. }));
        ctx.trigger_is_saga_final_chapter = !spec.events.is_empty()
            && spec.events.iter().all(|ev| {
                matches!(
                    ev,
                    v2::TriggerEvent::PlayerAction {
                        action: v2::PlayerTriggerKind::SagaFinalChapterResolved,
                        ..
                    }
                )
            });
        ctx.trigger_is_stack_entry =
            !spec.events.is_empty() && spec.events.iter().all(trigger_event_is_stack_entry);
        let self_attached_to_filtered_host =
            all_events_self_becomes_attached_filtered(&spec.events);
        ctx.trigger_has_participant = lowered_specs
            .iter()
            .all(|s| trigger_spec_has_participant(s, grouping));
        ctx.trigger_has_object_subject = !self_attached_to_filtered_host
            && !lowered_specs.is_empty()
            && lowered_specs.iter().all(trigger_spec_has_object_subject);
        ctx.last_antecedent_is_source = false;
        ctx.trigger_damage_event = infer_trigger_damage_event(&lowered_specs);
        ctx.trigger_event_kind = infer_trigger_event_kind(&spec.events);
        if trigger_events_establish_self_antecedent(&spec.events) {
            ctx.self_antecedent = true;
            if ctx.trigger_has_object_subject
                && spec.events.iter().all(|ev| {
                    matches!(
                        ev,
                        v2::TriggerEvent::BecomesTarget {
                            subject: v2::SubjectRef::SelfObject,
                            ..
                        }
                    )
                })
            {
                ctx.last_antecedent_is_source = true;
            }
        }
        if spec
            .events
            .iter()
            .all(trigger_event_establishes_attached_host_antecedent)
        {
            ctx.attached_host_antecedent = true;
        }
        if !spec.events.is_empty() && spec.events.iter().all(trigger_event_involves_attached_host) {
            ctx.trigger_host_is_attached = true;
        }
        if !ctx.trigger_has_object_subject
            && let Some(cond) = remaining_cond.or(spec.trigger_time_cond.as_ref())
        {
            match cond_sole_object_antecedent(cond) {
                CondAntecedent::SelfObject => ctx.self_antecedent = true,
                CondAntecedent::AttachedHost => ctx.attached_host_antecedent = true,
                CondAntecedent::None | CondAntecedent::Ambiguous => {}
            }
        }
        let prev_intervening_subtypes = ctx.intervening_if_non_self_subject_subtypes.take();
        if ctx.trigger_has_object_subject && !ctx.self_antecedent {
            let mut ev_subtypes: Vec<String> = Vec::new();
            for ev in &spec.events {
                let flt_opt = match ev {
                    v2::TriggerEvent::ZoneChange { subject, .. }
                    | v2::TriggerEvent::Dies { subject }
                    | v2::TriggerEvent::Attacks {
                        subject: Some(subject),
                        ..
                    } => match subject {
                        v2::SubjectRef::Group(f)
                        | v2::SubjectRef::All(f)
                        | v2::SubjectRef::Each(f)
                        | v2::SubjectRef::Counted { filter: f, .. } => Some(f),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(f) = flt_opt {
                    for st in &f.subtypes {
                        if !ev_subtypes.iter().any(|s| s.eq_ignore_ascii_case(st)) {
                            ev_subtypes.push(st.clone());
                        }
                    }
                }
            }
            if !ev_subtypes.is_empty() {
                ctx.intervening_if_non_self_subject_subtypes = Some(ev_subtypes);
            }
        }
        let intervening_res = remaining_cond.map(|cond| {
            let res = lower_resolution_condition(cond, ctx);
            let expr_check = if res.is_err() {
                lower_condition_expr(cond, ctx).map(|_| ())
            } else {
                Ok(())
            };
            (res, expr_check)
        });
        let ttc_res = spec.trigger_time_cond.as_ref().map(|cond| {
            if let Ok(rc) = lower_resolution_condition(cond, ctx)
                && rc.is_trigger_world_evaluable()
            {
                return Ok(spellwake_engine::toolbox::ConditionExpr::from_resolution(
                    rc,
                ));
            }
            let ce = lower_condition_expr(cond, ctx)?;
            if is_trigger_time_evaluable_condition(&ce) {
                Ok(ce)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:trigger:trigger-time-cond-not-world-evaluable",
                ))
            }
        });
        ctx.intervening_if_non_self_subject_subtypes = prev_intervening_subtypes;
        ctx.in_trigger = prev;
        ctx.trigger_is_spell_cast = prev_is_spell_cast;
        ctx.trigger_is_self_spell_countered_or_fizzled = prev_is_self_spell_countered_or_fizzled;
        ctx.trigger_is_saga_final_chapter = prev_is_saga_final_chapter;
        ctx.trigger_is_stack_entry = prev_is_stack_entry;
        ctx.trigger_has_participant = prev_has_participant;
        ctx.trigger_has_object_subject = prev_has_object_subject;
        ctx.trigger_damage_event = prev_damage_event;
        ctx.trigger_spell_color_mana_symbols = prev_spell_color_mana_symbols;
        ctx.trigger_event_kind = prev_trigger_event_kind;
        ctx.self_antecedent = prev_self_antecedent;
        ctx.last_antecedent_is_source = prev_last_antecedent_is_source;
        ctx.attached_host_antecedent = prev_attached_host_antecedent;
        ctx.trigger_host_is_attached = prev_trigger_host_is_attached;

        let (tc, wrc) = match intervening_res {
            None => (None, None),
            Some((Ok(rc), _)) if rc.is_trigger_world_evaluable() => (
                Some(spellwake_engine::toolbox::ConditionExpr::from_resolution(
                    rc.clone(),
                )),
                Some(rc),
            ),
            Some((Ok(rc), _)) => (None, Some(rc)),
            Some((Err(_), expr_check)) => {
                // Fail closed if the intervening-if cannot even lower to ConditionExpr.
                expr_check?;
                (None, None)
            }
        };
        let ttc = ttc_res.transpose()?;
        (tc, wrc, ttc)
    };

    // Attach any world-evaluable intervening-if condition to each emitted TriggerSpec.
    if let Some(cond) = trigger_cond {
        for s in &mut lowered_specs {
            let had_existing = s.intervening_if.is_some();
            s.intervening_if = Some(match s.intervening_if.take() {
                Some(existing) => {
                    spellwake_engine::toolbox::ConditionExpr::and(existing, cond.clone())
                }
                None => cond.clone(),
            });
            if !had_existing && trigger_time_only_cond.is_none() {
                s.recheck_on_resolution = true;
            }
        }
    }

    // CR 603.4 / CR 702.171a: attach trigger-time-only conditions (e.g. `while saddled`,
    // `attacks while ...`) without enabling `recheck_on_resolution`.
    if let Some(cond) = trigger_time_only_cond {
        for s in &mut lowered_specs {
            s.intervening_if = Some(match s.intervening_if.take() {
                Some(existing) if existing == cond => existing,
                Some(existing) => {
                    spellwake_engine::toolbox::ConditionExpr::and(existing, cond.clone())
                }
                None => cond.clone(),
            });
            s.recheck_on_resolution = false;
        }
    }

    // Merge specs that share identical zone and intervening-if into a single AnyOf TriggerSpec.
    let merged = merge_compatible_trigger_specs(lowered_specs);
    // When lowering an event-driven delayed trigger (called with `ctx.in_trigger = true`),
    // propagate the damage-event kind and high-level event family so `that much` inside the
    // delayed body binds accurately.
    if ctx.in_trigger {
        ctx.trigger_has_object_subject =
            !merged.is_empty() && merged.iter().all(trigger_spec_has_object_subject);
        if let Some(ev) = infer_trigger_damage_event(&merged) {
            ctx.trigger_damage_event = Some(ev);
        }
        if let Some(kind) = infer_trigger_event_kind(&spec.events) {
            ctx.trigger_event_kind = Some(kind);
        }
    }
    Ok((merged, grouping, world_res_cond))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CondAntecedent {
    None,
    SelfObject,
    AttachedHost,
    Ambiguous,
}

impl CondAntecedent {
    const fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::None, x) | (x, Self::None) => x,
            (Self::SelfObject, Self::SelfObject) => Self::SelfObject,
            (Self::AttachedHost, Self::AttachedHost) => Self::AttachedHost,
            _ => Self::Ambiguous,
        }
    }
}

fn subject_sole_object_antecedent(subject: &v2::SubjectRef) -> CondAntecedent {
    match subject {
        v2::SubjectRef::SelfObject => CondAntecedent::SelfObject,
        v2::SubjectRef::GrantingSource => CondAntecedent::Ambiguous,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent,
        ) => CondAntecedent::AttachedHost,
        v2::SubjectRef::Player(_)
        | v2::SubjectRef::HandOf(_)
        | v2::SubjectRef::TargetPlayer { .. }
        | v2::SubjectRef::PlayersDealtCombatDamageBy { .. }
        | v2::SubjectRef::PlayerWhoControls { .. }
        | v2::SubjectRef::PlayerWithCondition { .. }
        | v2::SubjectRef::TargetPlayersWithCondition { .. }
        | v2::SubjectRef::PlayerOtherThanController { .. }
        | v2::SubjectRef::Anaphora(_) => CondAntecedent::None,
        v2::SubjectRef::AnyTarget
        | v2::SubjectRef::AnyTargetCounted { .. }
        | v2::SubjectRef::TargetObject { .. }
        | v2::SubjectRef::BothPairedCreatures
        | v2::SubjectRef::AttackedPlayerOrPlaneswalker { .. }
        | v2::SubjectRef::OneOfThem(_)
        | v2::SubjectRef::Each(_)
        | v2::SubjectRef::All(_)
        | v2::SubjectRef::Group(_)
        | v2::SubjectRef::Counted { .. }
        | v2::SubjectRef::Compound(_)
        | v2::SubjectRef::CompoundChoice { .. }
        | v2::SubjectRef::TopCardOf(_)
        | v2::SubjectRef::BottomCardOf(_)
        | v2::SubjectRef::LastChosenCard
        | v2::SubjectRef::ExiledCardsUsedToCraft
        | v2::SubjectRef::LastDamageSourceController { .. }
        | v2::SubjectRef::DroppedCards
        | v2::SubjectRef::ClosestPermanentPointedTo
        | v2::SubjectRef::CardFromOutsideGame => CondAntecedent::Ambiguous,
    }
}

fn value_sole_object_antecedent(expr: &v2::ValueExpr) -> CondAntecedent {
    match expr {
        v2::ValueExpr::Count(f) if f.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) => {
            CondAntecedent::SelfObject
        }
        v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::StatDifference(subject)
        | v2::ValueExpr::ModesChosenCount(subject)
        | v2::ValueExpr::ChromaInManaCost { subject, .. }
        | v2::ValueExpr::ChromaInActivationCosts { subject, .. }
        | v2::ValueExpr::DistinctSubtypesOfSubject(subject)
        | v2::ValueExpr::DistinctCounterKindsOfSubject(subject)
        | v2::ValueExpr::TotalTypesAndSubtypes(subject)
        | v2::ValueExpr::GenericManaInCost(subject)
        | v2::ValueExpr::DamageDealtToSubjectThisTurn {
            target: subject, ..
        }
        | v2::ValueExpr::TimesAttackedThisTurn(subject)
        | v2::ValueExpr::MatchingChosenColorsCount(subject)
        | v2::ValueExpr::KeywordNumericValue { subject, .. }
        | v2::ValueExpr::LetterCountInNameStickers { subject, .. }
        | v2::ValueExpr::GreatestStoredResultsOfSameValue(subject)
        | v2::ValueExpr::LifeLostWhenEntered(subject)
        | v2::ValueExpr::ManaProducedBySubject(subject)
        | v2::ValueExpr::LifeTotalBeforeDamage(subject)
        | v2::ValueExpr::LoyaltyBeforeDamage(subject)
        | v2::ValueExpr::TimesRegeneratedThisTurn(subject)
        | v2::ValueExpr::DamageMarkedOn(subject)
        | v2::ValueExpr::StickerCountOn { subject, .. } => subject_sole_object_antecedent(subject),
        v2::ValueExpr::TargetsMatchingCount { spell, .. } => subject_sole_object_antecedent(spell),
        v2::ValueExpr::NotedTypesCount { subject, .. } => subject
            .as_deref()
            .map_or(CondAntecedent::None, subject_sole_object_antecedent),
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b)
        | v2::ValueExpr::Min(a, b) => {
            value_sole_object_antecedent(a).join(value_sole_object_antecedent(b))
        }
        v2::ValueExpr::Div { expr, .. } | v2::ValueExpr::Pow { exp: expr, .. } => {
            value_sole_object_antecedent(expr)
        }
        v2::ValueExpr::CappedBy { expr, caps } => caps
            .iter()
            .fold(value_sole_object_antecedent(expr), |acc, cap| {
                acc.join(value_sole_object_antecedent(cap))
            }),
        v2::ValueExpr::CountPlayersWithCondition { condition, .. } => {
            cond_sole_object_antecedent(condition)
        }
        v2::ValueExpr::Const(_)
        | v2::ValueExpr::Var(_)
        | v2::ValueExpr::PriorActionCount(_)
        | v2::ValueExpr::Count(_)
        | v2::ValueExpr::PlayerCounterCount { .. }
        | v2::ValueExpr::DistinctCardTypes(_)
        | v2::ValueExpr::DomainCount(_)
        | v2::ValueExpr::Devotion(_)
        | v2::ValueExpr::PartySize(_)
        | v2::ValueExpr::TimesKicked
        | v2::ValueExpr::AggregateStat { .. }
        | v2::ValueExpr::PlayerStat { .. }
        | v2::ValueExpr::OpponentsCount
        | v2::ValueExpr::EventCountThisTurn { .. }
        | v2::ValueExpr::ManaSpentFromFilter(_)
        | v2::ValueExpr::Speed(_)
        | v2::ValueExpr::SnowManaSpent
        | v2::ValueExpr::DistinctManaValues(_)
        | v2::ValueExpr::ManaPaidThisWay
        | v2::ValueExpr::ColorsOfManaSpent
        | v2::ValueExpr::TargetsBeyondFirst
        | v2::ValueExpr::CommanderCastCount(_)
        | v2::ValueExpr::DamageDealtToOpponentsThisTurn { .. }
        | v2::ValueExpr::MutatedCount
        | v2::ValueExpr::ObjectIntensity(_)
        | v2::ValueExpr::DistinctCounterKinds(_)
        | v2::ValueExpr::DistinctCardTypesAmong(_)
        | v2::ValueExpr::PlayersWhoDidThisTurn { .. }
        | v2::ValueExpr::DamageDealtToPlayerThisTurn(_)
        | v2::ValueExpr::HighestLifeTotal
        | v2::ValueExpr::ConvokedCount
        | v2::ValueExpr::VisitedAttractionsThisTurn
        | v2::ValueExpr::StartingLifeTotal(_)
        | v2::ValueExpr::HalfStartingLifeTotal { .. }
        | v2::ValueExpr::CoinsHeadsCount
        | v2::ValueExpr::CoinsTailsCount
        | v2::ValueExpr::VotesCount { .. }
        | v2::ValueExpr::ManaSymbolSpentOnX(_)
        | v2::ValueExpr::ChromaInZone { .. }
        | v2::ValueExpr::MaxPlayerCount { .. }
        | v2::ValueExpr::MinPlayerCount { .. }
        | v2::ValueExpr::MaxOpponentEventThisTurn { .. }
        | v2::ValueExpr::HighestOpponentLife
        | v2::ValueExpr::LowestOpponentLife
        | v2::ValueExpr::PlayerPriorActionCount { .. }
        | v2::ValueExpr::CountersPutThisTurn { .. }
        | v2::ValueExpr::EnergyTurnCount { .. }
        | v2::ValueExpr::ExiledUnderOpponentsControlThisTurn(_)
        | v2::ValueExpr::RingTemptedCount(_)
        | v2::ValueExpr::SpellsCastByPlayerThisTurn { .. }
        | v2::ValueExpr::DieRollDistinctResults
        | v2::ValueExpr::PriorDifference
        | v2::ValueExpr::HighBid
        | v2::ValueExpr::PlayersBeingAttackedCount { .. }
        | v2::ValueExpr::TargetCount
        | v2::ValueExpr::MaxSharedCreatureTypeCount(_)
        | v2::ValueExpr::TokensCreatedThisTurn { .. }
        | v2::ValueExpr::PermanentsSacrificedThisTurn { .. }
        | v2::ValueExpr::CardsPutIntoGraveyardThisTurn { .. }
        | v2::ValueExpr::PlayersAttackedThisCombat { .. }
        | v2::ValueExpr::PlayersAttackedThisTurn { .. }
        | v2::ValueExpr::AttackingPlayersTargetsCount { .. }
        | v2::ValueExpr::TimesDescendedThisTurn(_)
        | v2::ValueExpr::DistinctColorPairsAmong(_)
        | v2::ValueExpr::DistinctSubtypesAmong { .. }
        | v2::ValueExpr::MaxDamageDealtBySingleSourceThisTurn { .. }
        | v2::ValueExpr::SpellsCastOutsideHandThisTurn(_)
        | v2::ValueExpr::CrimesCommittedThisTurn(_)
        | v2::ValueExpr::SharedCardTypesWithExiledBySelf
        | v2::ValueExpr::DistinctCardTypesSacrificedThisTurn { .. }
        | v2::ValueExpr::DistinctManaCostsAmong(_)
        | v2::ValueExpr::DungeonsCompleted { .. }
        | v2::ValueExpr::KeywordsAmongListCount { .. }
        | v2::ValueExpr::GreatestNotedNumber
        | v2::ValueExpr::ExtremeChosenNumber(_)
        | v2::ValueExpr::ManaGroupSpentToCast(_)
        | v2::ValueExpr::ExcessOverYourCount { .. }
        | v2::ValueExpr::UnspentManaCount { .. }
        | v2::ValueExpr::PlayersWhoLostGame
        | v2::ValueExpr::ManaColorsSpentThisWay(_)
        | v2::ValueExpr::OpponentsDealtDamageThisWay { .. }
        | v2::ValueExpr::CreaturesLeftBattlefieldThisTurn(_)
        | v2::ValueExpr::DevotionToChosenColor
        | v2::ValueExpr::RingBearerPower(_)
        | v2::ValueExpr::MinimumDeckSize
        | v2::ValueExpr::ManaByPlayerThisWay { .. }
        | v2::ValueExpr::UniqueVowelsOnSticker
        | v2::ValueExpr::StickerStatTotal { .. }
        | v2::ValueExpr::HighestNotedNumberForCardsNamed(_)
        | v2::ValueExpr::CardsRemovedFromDraftWithCardsNamed(_)
        | v2::ValueExpr::DieRollResultIndex(_)
        | v2::ValueExpr::DieRollMatchingCount { .. }
        | v2::ValueExpr::LifeTotalAtTurnStart(_)
        | v2::ValueExpr::LastNotedLifeTotal
        | v2::ValueExpr::ItemsRevealed(_)
        | v2::ValueExpr::NumberGuessed(_)
        | v2::ValueExpr::CreaturesChosenBeforeIt
        | v2::ValueExpr::AdditionalCostPaidCount(_)
        | v2::ValueExpr::ThoseCardTypesCount
        | v2::ValueExpr::PlayerStatDifferenceFromMax { .. }
        | v2::ValueExpr::CountersChangedThisWay { .. }
        | v2::ValueExpr::DamageDealtBySourceThisTurn { .. }
        | v2::ValueExpr::DilemmasFacedThisTurn
        | v2::ValueExpr::HalfUnits(_)
        | v2::ValueExpr::WordsInName(_)
        | v2::ValueExpr::ManaPaidForTax
        | v2::ValueExpr::FreshDieRoll { .. }
        | v2::ValueExpr::LinesOfRulesText(_)
        | v2::ValueExpr::CountWatermarks { .. }
        | v2::ValueExpr::ChosenNumber
        | v2::ValueExpr::CountInThatBand
        | v2::ValueExpr::TurnsTakenThisGame(_)
        | v2::ValueExpr::DistinctNonCreatureSubtypesInZone(_)
        | v2::ValueExpr::MaxWordsInNameAmong(_)
        | v2::ValueExpr::UniqueVowelsInName(_)
        | v2::ValueExpr::LinesOfFlavorText(_)
        | v2::ValueExpr::Pi
        | v2::ValueExpr::CapitalLettersInRulesText(_)
        | v2::ValueExpr::PunctuationMarksInTextBox(_)
        | v2::ValueExpr::LetterCountInName(_)
        | v2::ValueExpr::NumberInTextBox(_)
        | v2::ValueExpr::DistinctExpansionSymbols(_)
        | v2::ValueExpr::MaxSimultaneousDistinctStackSourcesThisTurn(_)
        | v2::ValueExpr::BingoRowsWithCounter(_)
        | v2::ValueExpr::ChosenLetterOccurrencesInSpellName
        | v2::ValueExpr::StoredDieResultsOnSource
        | v2::ValueExpr::CurrentHourTwelveHour
        | v2::ValueExpr::Squared(_)
        | v2::ValueExpr::LettersInSpelledWord
        | v2::ValueExpr::GamesLostToOpponentSinceLastWin
        | v2::ValueExpr::CardsRevealedThisTurn { .. }
        | v2::ValueExpr::PlayerAge { .. }
        | v2::ValueExpr::FoldsOnNamedPermanent { .. }
        | v2::ValueExpr::VisibleFromSeatCount { .. }
        | v2::ValueExpr::CountPeopleWhoSigned { .. }
        | v2::ValueExpr::PlayerAgeInDecades { .. }
        | v2::ValueExpr::PlayerHeightInFeet { .. }
        | v2::ValueExpr::PlayerAmericanShoeSize { .. }
        | v2::ValueExpr::MagicBrandedItemsWorn { .. }
        | v2::ValueExpr::ChosenDieResult { .. }
        | v2::ValueExpr::DiceStackedAbove { .. }
        | v2::ValueExpr::UntouchedItemsInArt { .. }
        | v2::ValueExpr::PeopleWhoHighFived { .. }
        | v2::ValueExpr::DiceInStack { .. }
        | v2::ValueExpr::OutsidePeopleWhoApplauded
        | v2::ValueExpr::DeckChoiceSlotCount(_)
        | v2::ValueExpr::DistinctArtists(_) => CondAntecedent::None,
    }
}

fn cond_sole_object_antecedent(cond: &v2::ConditionExpr) -> CondAntecedent {
    match cond {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            value_sole_object_antecedent(lhs).join(value_sole_object_antecedent(rhs))
        }
        v2::ConditionExpr::Flag(
            v2::ConditionFlag::CardsExiledWithSelf | v2::ConditionFlag::StartedTurnUntapped,
        ) => CondAntecedent::SelfObject,
        v2::ConditionExpr::ZoneHasCount { filter, .. }
            if filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) =>
        {
            CondAntecedent::SelfObject
        }
        v2::ConditionExpr::DealtDamageByAnyOf { target, source, .. } => {
            if source.flags.contains(v2::FilterFlags::EQUIPPED)
                || source.flags.contains(v2::FilterFlags::ENCHANTED)
            {
                CondAntecedent::AttachedHost
            } else {
                subject_sole_object_antecedent(target)
            }
        }
        v2::ConditionExpr::SubjectAttachedTo { subject, .. }
            if matches!(subject.as_ref(), v2::SubjectRef::SelfObject) =>
        {
            CondAntecedent::AttachedHost
        }
        v2::ConditionExpr::ValueParity { expr, .. } | v2::ConditionExpr::ValueIsPrime(expr) => {
            value_sole_object_antecedent(expr)
        }
        v2::ConditionExpr::ControlsSubject { subject, .. }
        | v2::ConditionExpr::HasKeyword { subject, .. }
        | v2::ConditionExpr::SubjectState { subject, .. }
        | v2::ConditionExpr::SubjectMatches { subject, .. }
        | v2::ConditionExpr::AttachedCount { subject, .. }
        | v2::ConditionExpr::ManaCostContains { subject, .. }
        | v2::ConditionExpr::InZone { subject, .. }
        | v2::ConditionExpr::CastFromZone { subject, .. }
        | v2::ConditionExpr::SubjectCheck { subject, .. }
        | v2::ConditionExpr::HasNegativePower(subject)
        | v2::ConditionExpr::CounterPutOnPermanentThisTurn { subject, .. }
        | v2::ConditionExpr::CounterRemovedThisTurn { subject, .. }
        | v2::ConditionExpr::DealtNoncombatDamageThisTurn(subject)
        | v2::ConditionExpr::OwnsSubject(subject)
        | v2::ConditionExpr::PlayerPutCardIntoZoneThisWay { subject, .. }
        | v2::ConditionExpr::SubjectHasAnotherActivatedAbility(subject)
        | v2::ConditionExpr::AnySubjectStatEqualsChosenNumber {
            subjects: subject, ..
        }
        | v2::ConditionExpr::BlockingComposition {
            target: subject, ..
        }
        | v2::ConditionExpr::EachCouldExchangeBlockers { subject, .. }
        | v2::ConditionExpr::SubjectAttackingOrBlockingAlone(subject)
        | v2::ConditionExpr::SubjectBlockedOrBeenBlockedSinceLastUpkeep(subject)
        | v2::ConditionExpr::SubjectRegeneratedThisTurn(subject)
        | v2::ConditionExpr::SubjectHasMinColoredManaSymbols { subject, .. }
        | v2::ConditionExpr::SubjectAndOthersAttackedThisCombat { subject, .. }
        | v2::ConditionExpr::SubjectIsOnlyControllerChosenColor(subject)
        | v2::ConditionExpr::SubjectNotTurnedFaceUp(subject)
        | v2::ConditionExpr::CantPerformAction { subject, .. } => {
            subject_sole_object_antecedent(subject)
        }
        v2::ConditionExpr::SharesTypeWith { subject, other, .. }
        | v2::ConditionExpr::HasGreaterStatThan { subject, other, .. }
        | v2::ConditionExpr::SubjectExploited(subject, other) => {
            subject_sole_object_antecedent(subject).join(subject_sole_object_antecedent(other))
        }
        v2::ConditionExpr::SubjectCombatWith { .. }
        | v2::ConditionExpr::SubjectAttachedTo { .. }
        | v2::ConditionExpr::TargetsFilter { .. }
        | v2::ConditionExpr::SubjectHadFilter(_, _) => CondAntecedent::Ambiguous,
        v2::ConditionExpr::Not(inner) => cond_sole_object_antecedent(inner),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            cond_sole_object_antecedent(a).join(cond_sole_object_antecedent(b))
        }
        v2::ConditionExpr::Controls { .. }
        | v2::ConditionExpr::ControlsMoreThan { .. }
        | v2::ConditionExpr::ZoneHasCount { .. }
        | v2::ConditionExpr::TopCardMatches { .. }
        | v2::ConditionExpr::LibraryHasAtMost { .. }
        | v2::ConditionExpr::DealtExcessDamageThisWay
        | v2::ConditionExpr::ZoneMetric { .. }
        | v2::ConditionExpr::PlayerTurnEvent { .. }
        | v2::ConditionExpr::PlayerHasCounters { .. }
        | v2::ConditionExpr::PermanentEnteredThisTurn { .. }
        | v2::ConditionExpr::SacrificedPermanentThisTurn { .. }
        | v2::ConditionExpr::PriorActionMatched { .. }
        | v2::ConditionExpr::ColoredManaSpent { .. }
        | v2::ConditionExpr::Flag(_)
        | v2::ConditionExpr::PlayerCheck { .. }
        | v2::ConditionExpr::FilterCheck { .. }
        | v2::ConditionExpr::EventCheck(_)
        | v2::ConditionExpr::RingTemptedAtLeast { .. }
        | v2::ConditionExpr::VoteOutcome { .. }
        | v2::ConditionExpr::PlayerChoseOption { .. }
        | v2::ConditionExpr::PlayerPaysCost { .. }
        | v2::ConditionExpr::SourcesDealtDamageThisTurn { .. }
        | v2::ConditionExpr::CardsPutIntoGraveyardsThisTurn { .. }
        | v2::ConditionExpr::TwoCardsSharedPropertyMilled { .. }
        | v2::ConditionExpr::AttackedWithFilterThisTurn { .. }
        | v2::ConditionExpr::CompletedNamedDungeon(_)
        | v2::ConditionExpr::CardsLeftGraveyardThisTurn { .. }
        | v2::ConditionExpr::SacrificedCountThisTurn { .. }
        | v2::ConditionExpr::CardsWithDifferentManaValues { .. }
        | v2::ConditionExpr::BothFiltersAttackedThisCombat(_, _)
        | v2::ConditionExpr::EitherColorOtherIsnt
        | v2::ConditionExpr::CardsPutIntoGraveyardExcludingBattlefield { .. }
        | v2::ConditionExpr::DidntDiscardCountThisWay { .. }
        | v2::ConditionExpr::SubjectEntersThisWay(_)
        | v2::ConditionExpr::CastSpellOrPutPermanentLastTurn { .. }
        | v2::ConditionExpr::MostCommonColorMatches { .. }
        | v2::ConditionExpr::DeckNoCardExceedsDuplicateManaSymbol(_)
        | v2::ConditionExpr::DieRollExtremeResult { .. }
        | v2::ConditionExpr::UnlockedDoorsAtLeast { .. }
        | v2::ConditionExpr::PermanentDestroyedByControllerThisTurn { .. }
        | v2::ConditionExpr::ReturnedToHandFromBattlefieldThisTurn { .. }
        | v2::ConditionExpr::DealtDamageByFilterCountThisTurn { .. }
        | v2::ConditionExpr::AttackedWithExactlyOneOther { .. }
        | v2::ConditionExpr::EnteredUnderYourControlLastTurn(_)
        | v2::ConditionExpr::PutCountersOnObjectsThisWay { .. }
        | v2::ConditionExpr::PutCountersCountThisWay { .. }
        | v2::ConditionExpr::PutObjectsIntoZoneThisWay { .. }
        | v2::ConditionExpr::FirstLandPlayedFilterThisTurn(_)
        | v2::ConditionExpr::SacrificedFilterToActivate(_)
        | v2::ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn { .. }
        | v2::ConditionExpr::CastAnotherSpellNamedThisGame(_)
        | v2::ConditionExpr::RolledExactValueCount { .. }
        | v2::ConditionExpr::PlayerCycledThisTurn { .. }
        | v2::ConditionExpr::CycledCardNamedThisGame { .. }
        | v2::ConditionExpr::PlayerRemovedLoyaltyCountersToActivate { .. }
        | v2::ConditionExpr::SourcesDealtNoncombatDamageThisTurn { .. }
        | v2::ConditionExpr::CreatureLeftBattlefieldUnderControlThisTurn(_)
        | v2::ConditionExpr::PlayerWasDealtCombatDamageThisTurn { .. }
        | v2::ConditionExpr::EachOpponentChoseOption(_)
        | v2::ConditionExpr::EntersAsFilter(_)
        | v2::ConditionExpr::LibraryContainsExactChosenCount { .. }
        | v2::ConditionExpr::PlayerPaidOnlyCost { .. }
        | v2::ConditionExpr::SubjectUnattachedFrom(_)
        | v2::ConditionExpr::PlayerGuessedForCardsNamed { .. }
        | v2::ConditionExpr::RemovedFromDraftWithCardsNamed { .. }
        | v2::ConditionExpr::CostPaidTimesAtLeast { .. }
        | v2::ConditionExpr::RevealedExactChosenCount { .. }
        | v2::ConditionExpr::FilteredCardsLeftGraveyardThisTurn { .. }
        | v2::ConditionExpr::PutIntoZoneUntilFilterOrCount { .. }
        | v2::ConditionExpr::ChosenModeLabel(_)
        | v2::ConditionExpr::DamageEventRecipientDealtExact { .. }
        | v2::ConditionExpr::PlayerChoseOrdinalObject { .. }
        | v2::ConditionExpr::PlayerLastChoseNamedOption { .. }
        | v2::ConditionExpr::ControlledCreatureAttackedAloneThisTurn { .. }
        | v2::ConditionExpr::BountyTargetDealtCombatDamageThisTurn(_)
        | v2::ConditionExpr::ObjectArtBy { .. }
        | v2::ConditionExpr::ObjectHasWatermark { .. }
        | v2::ConditionExpr::ControlDistinctCreaturesFromList { .. }
        | v2::ConditionExpr::ObjectRefersToAnyCounter(_)
        | v2::ConditionExpr::ZoneCardCount { .. }
        | v2::ConditionExpr::PlayerCount { .. }
        | v2::ConditionExpr::PlayerHasEmblems { .. }
        | v2::ConditionExpr::MaximumHandSizeNot { .. }
        | v2::ConditionExpr::WasPlayedFromZone { .. }
        | v2::ConditionExpr::ObjectHasNonKeywordAbilities(_)
        | v2::ConditionExpr::ObjectHasRarity { .. }
        | v2::ConditionExpr::StartingLibraryOverMinimum { .. }
        | v2::ConditionExpr::DoesntShareExpansionSymbolWith { .. }
        | v2::ConditionExpr::PlayerWayBehind(_)
        | v2::ConditionExpr::LostGameThisMatch(_)
        | v2::ConditionExpr::ControlsAllAlphabetLetters(_)
        | v2::ConditionExpr::StartingDeckNoExpansionSymbolColors
        | v2::ConditionExpr::NotStartingPlayer(_)
        | v2::ConditionExpr::PlayerHasNoCardsWithChosenNameInHand(_)
        | v2::ConditionExpr::PlayerDidNotRevealHand(_)
        | v2::ConditionExpr::RevealedTotalManaValue { .. }
        | v2::ConditionExpr::PlayerDidNotTapPermanentThisTurn { .. }
        | v2::ConditionExpr::PlayerAfraidOf { .. }
        | v2::ConditionExpr::SharesManaValueWithUncrossedDigit
        | v2::ConditionExpr::AllChosenDigitsCrossedOut { .. }
        | v2::ConditionExpr::ObjectCreatureTypeOnBuddyList
        | v2::ConditionExpr::ItemInArt { .. }
        | v2::ConditionExpr::NotedLetterNotAlreadyNoted
        | v2::ConditionExpr::DieRollResultNotStoredOnSource
        | v2::ConditionExpr::ObjectSwitchState { .. }
        | v2::ConditionExpr::ChosenFaceDownCardIsSelf
        | v2::ConditionExpr::AllChecklistItemsMarked { .. }
        | v2::ConditionExpr::RolledAnyOf(_)
        | v2::ConditionExpr::RolledAnyOtherTotal
        | v2::ConditionExpr::RolledNotedTotal
        | v2::ConditionExpr::NamedCardsCorrectly
        | v2::ConditionExpr::CurrentSeason(_)
        | v2::ConditionExpr::CoolnessAtLeast { .. }
        | v2::ConditionExpr::SinglePlayerWonMostGamesToday
        | v2::ConditionExpr::PlayerWearingHat { .. }
        | v2::ConditionExpr::ObjectHasHat { .. }
        | v2::ConditionExpr::PlayerStanding { .. }
        | v2::ConditionExpr::PlayerEating { .. }
        | v2::ConditionExpr::DarkOutdoors
        | v2::ConditionExpr::HeldAboveBattlefield { .. }
        | v2::ConditionExpr::PlayerHeightComparison { .. }
        | v2::ConditionExpr::BystanderAnswered { .. }
        | v2::ConditionExpr::BystanderChoseSameObject { .. }
        | v2::ConditionExpr::BystanderGuessInCardName
        | v2::ConditionExpr::CanSeePlayerFromSeat { .. }
        | v2::ConditionExpr::FlipTurnedOver { .. }
        | v2::ConditionExpr::CaughtWithOneHand { .. }
        | v2::ConditionExpr::PlayerTouchingCards { .. }
        | v2::ConditionExpr::PlayerSwatsTableWithinSeconds { .. }
        | v2::ConditionExpr::ExternalObjectHasTrait(_)
        | v2::ConditionExpr::BystanderLaughed
        | v2::ConditionExpr::MorePeopleInRoomOfDifferentGender { .. }
        | v2::ConditionExpr::HandsTouchingAtLeast { .. }
        | v2::ConditionExpr::PlayerTouchingOwnHand { .. }
        | v2::ConditionExpr::DroppedCardsCompletelyCover { .. }
        | v2::ConditionExpr::ThrownCardTouches { .. }
        | v2::ConditionExpr::StackedDiceAtLeast { .. }
        | v2::ConditionExpr::ClearedJumpedObjects
        | v2::ConditionExpr::SangSongWhileSearchingAndShuffling { .. }
        | v2::ConditionExpr::OpponentGuessedWrong
        | v2::ConditionExpr::GuessedCorrectly { .. }
        | v2::ConditionExpr::SpelledWordCorrectly { .. }
        | v2::ConditionExpr::ArtCracksCompletelyCovered { .. }
        | v2::ConditionExpr::PlayerSees { .. }
        | v2::ConditionExpr::SubjectHasNoBodyPart { .. } => CondAntecedent::None,
    }
}

fn value_expr_mentions_source_zone(
    v: &EngineValueExpr,
    zone: spellwake_engine::program::SourceZoneKind,
) -> bool {
    match v {
        EngineValueExpr::SourceState(spellwake_engine::program::SourceStateExpr::InZone(z)) => {
            *z == zone
        }
        EngineValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            value_expr_mentions_source_zone(left, zone)
                || value_expr_mentions_source_zone(right, zone)
                || value_expr_mentions_source_zone(then_value, zone)
                || value_expr_mentions_source_zone(else_value, zone)
        }
        _ => false,
    }
}

fn engine_cond_mentions_source_zone(
    cond: &EngineConditionExpr,
    zone: spellwake_engine::program::SourceZoneKind,
) -> bool {
    match cond {
        EngineConditionExpr::Compare { left, right, .. } => {
            value_expr_mentions_source_zone(left, zone)
                || value_expr_mentions_source_zone(right, zone)
        }
        EngineConditionExpr::Resolution(res) => {
            value_expr_mentions_source_zone(&res.left, zone)
                || value_expr_mentions_source_zone(&res.right, zone)
        }
        EngineConditionExpr::And(parts) | EngineConditionExpr::Or(parts) => parts
            .iter()
            .any(|p| engine_cond_mentions_source_zone(p, zone)),
        _ => false,
    }
}

fn cond_requires_self_in_exile(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::InZone { subject, zone } => {
            matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                && zone.zone == v2::ZoneKind::Exile
        }
        v2::ConditionExpr::SubjectMatches { subject, filter } => {
            matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                && (filter.flags.contains(v2::FilterFlags::SUSPENDED)
                    || filter.zones.iter().any(|z| z.zone == v2::ZoneKind::Exile)
                    || filter.predicates.iter().any(|p| {
                        matches!(
                            p,
                            v2::FilterPredicate::AffectedByPriorAction(
                                v2::PriorActionKind::ExiledThisWay
                            )
                        )
                    }))
        }
        v2::ConditionExpr::And(a, b) => {
            cond_requires_self_in_exile(a) || cond_requires_self_in_exile(b)
        }
        _ => false,
    }
}

fn cond_requires_self_in_graveyard(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::InZone { subject, zone } => {
            matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                && zone.zone == v2::ZoneKind::Graveyard
        }
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::CardsAboveInGraveyard { .. },
        } => matches!(subject.as_ref(), v2::SubjectRef::SelfObject),
        v2::ConditionExpr::And(a, b) => {
            cond_requires_self_in_graveyard(a) || cond_requires_self_in_graveyard(b)
        }
        _ => false,
    }
}

fn all_events_self_becomes_attached_filtered(events: &[v2::TriggerEvent]) -> bool {
    !events.is_empty()
        && events.iter().all(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::BecomesAttached {
                    subject: v2::SubjectRef::SelfObject,
                    target,
                } if !target.is_empty()
            )
        })
}

fn trigger_event_is_objectless_step_or_phase(ev: &v2::TriggerEvent) -> bool {
    matches!(
        ev,
        v2::TriggerEvent::StepBegins { .. } | v2::TriggerEvent::StepEnds { .. }
    )
}

fn trigger_events_establish_self_antecedent(events: &[v2::TriggerEvent]) -> bool {
    !events.is_empty()
        && events.iter().any(trigger_event_establishes_self_antecedent)
        && events.iter().all(|ev| {
            trigger_event_establishes_self_antecedent(ev)
                || trigger_event_is_objectless_step_or_phase(ev)
        })
}

fn trigger_event_establishes_self_antecedent(ev: &v2::TriggerEvent) -> bool {
    match ev {
        v2::TriggerEvent::Attacks {
            subject: Some(subj),
            ..
        }
        | v2::TriggerEvent::DealsDamage {
            source: Some(subj), ..
        } => matches!(subj, v2::SubjectRef::SelfObject),
        v2::TriggerEvent::AttacksWithOthers { subject, .. } => {
            matches!(subject, None | Some(v2::SubjectRef::SelfObject))
        }
        v2::TriggerEvent::ZoneChange { subject, .. }
        | v2::TriggerEvent::ZoneChangeExcluding { subject, .. }
        | v2::TriggerEvent::Dies { subject }
        | v2::TriggerEvent::Blocks { subject, .. }
        | v2::TriggerEvent::BecomesBlocked { subject, .. }
        | v2::TriggerEvent::DealtDamage { subject, .. }
        | v2::TriggerEvent::CounterPlaced { subject, .. }
        | v2::TriggerEvent::CounterEvent { subject, .. }
        | v2::TriggerEvent::LastCounterRemoved { subject, .. }
        | v2::TriggerEvent::BecomesTarget { subject, .. }
        | v2::TriggerEvent::ForcedDiscard { subject, .. }
        | v2::TriggerEvent::LoseControl { subject, .. }
        | v2::TriggerEvent::PermanentSacrificed { subject, .. }
        | v2::TriggerEvent::SubjectState { subject, .. } => {
            matches!(subject, v2::SubjectRef::SelfObject)
        }
        v2::TriggerEvent::Cycled {
            self_card: true, ..
        }
        | v2::TriggerEvent::ClassBecomesLevel { .. }
        | v2::TriggerEvent::UnlockDoor {
            fully_unlocked: false,
            ..
        }
        | v2::TriggerEvent::TargetsOnlySelf { .. }
        | v2::TriggerEvent::PlayerAction {
            action:
                v2::PlayerTriggerKind::SetSelfInMotion
                | v2::PlayerTriggerKind::PlaneswalkToSelf
                | v2::PlayerTriggerKind::PlaneswalkAwayFromSelf
                | v2::PlayerTriggerKind::EncounterSelf
                | v2::PlayerTriggerKind::CrankSelf,
            ..
        } => true,
        v2::TriggerEvent::StateTrigger { condition } => {
            cond_sole_object_antecedent(condition) == CondAntecedent::SelfObject
        }
        _ => false,
    }
}

fn trigger_event_involves_attached_host(ev: &v2::TriggerEvent) -> bool {
    if trigger_event_establishes_attached_host_antecedent(ev) {
        return true;
    }
    let is_host = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EquippedCreature
                    | v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EnchantedPermanent
            )
        )
    };
    match ev {
        v2::TriggerEvent::DealsDamage {
            source: Some(subj), ..
        } => is_host(subj),
        v2::TriggerEvent::Blocks { subject, .. }
        | v2::TriggerEvent::BecomesBlocked { subject, .. }
        | v2::TriggerEvent::SubjectState {
            subject,
            event: v2::SubjectTriggerKind::Mentors,
        } => is_host(subject),
        _ => false,
    }
}

fn trigger_event_establishes_attached_host_antecedent(ev: &v2::TriggerEvent) -> bool {
    let is_host = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EquippedCreature
                    | v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EnchantedPermanent
            )
        )
    };
    match ev {
        v2::TriggerEvent::Attacks {
            subject: Some(subj),
            ..
        } => is_host(subj),
        // Only establish AttachedHost antecedent on DealsDamage / Blocks / BecomesBlocked when
        // there is no distinct second creature object (`recipient` / `blocked` / `blocker`), so
        // triggers like "Whenever equipped creature deals combat damage to a creature, destroy
        // that creature" resolve `that creature` to `TriggerSubject`, not `AttachedHost`.
        v2::TriggerEvent::DealsDamage {
            source: Some(subj),
            target,
            ..
        } => {
            is_host(subj)
                && !matches!(
                    target,
                    Some(
                        v2::SubjectRef::Group(_)
                            | v2::SubjectRef::All(_)
                            | v2::SubjectRef::Each(_)
                            | v2::SubjectRef::Counted { .. }
                            | v2::SubjectRef::TargetObject { .. }
                    )
                )
        }
        v2::TriggerEvent::Blocks {
            subject, blocked, ..
        } => is_host(subject) && blocked.is_none(),
        v2::TriggerEvent::BecomesBlocked { subject, by, .. } => is_host(subject) && by.is_none(),
        // The mentor is the host, but "that creature" is the recipient of the counter.
        v2::TriggerEvent::SubjectState {
            event: v2::SubjectTriggerKind::Mentors,
            ..
        } => false,
        // `Dies` and `BecomesTarget` have distinct/LKI `TriggerSubject` (the dying permanent's LKI
        // after leaving battlefield, or the targeting spell/ability) — do not shadow with AttachedHost.
        v2::TriggerEvent::ZoneChange { subject, .. }
        | v2::TriggerEvent::ZoneChangeExcluding { subject, .. }
        | v2::TriggerEvent::DealtDamage { subject, .. }
        | v2::TriggerEvent::CounterPlaced { subject, .. }
        | v2::TriggerEvent::CounterEvent { subject, .. }
        | v2::TriggerEvent::LastCounterRemoved { subject, .. }
        | v2::TriggerEvent::LoseControl { subject, .. }
        | v2::TriggerEvent::PermanentSacrificed { subject, .. }
        | v2::TriggerEvent::SubjectState { subject, .. } => is_host(subject),
        v2::TriggerEvent::BecomesAttached {
            subject: v2::SubjectRef::SelfObject,
            target,
        } => !target.is_empty(),
        v2::TriggerEvent::StepBegins {
            owner: v2::StepOwner::EnchantedController,
            ..
        } => true,
        v2::TriggerEvent::StateTrigger { condition } => {
            cond_sole_object_antecedent(condition) == CondAntecedent::AttachedHost
        }
        _ => false,
    }
}

fn is_player_damage_recipient(recipient: DamageTriggerRecipient) -> bool {
    matches!(
        recipient,
        DamageTriggerRecipient::AnyPlayer
            | DamageTriggerRecipient::Opponent
            | DamageTriggerRecipient::OtherPlayer
            | DamageTriggerRecipient::Controller
            | DamageTriggerRecipient::EnchantedPlayer
            | DamageTriggerRecipient::PlayerOrPlaneswalker
            | DamageTriggerRecipient::OpponentOrPlaneswalker
            | DamageTriggerRecipient::ControllerOrPlaneswalker
            | DamageTriggerRecipient::PlayerOrBattle
            | DamageTriggerRecipient::OpponentOrBattle
            | DamageTriggerRecipient::PlayerPlaneswalkerOrBattle
            | DamageTriggerRecipient::Grantor(_)
    )
}

fn trigger_event_captures_subject_player(event: &EngineTriggerEvent) -> bool {
    match event {
        EngineTriggerEvent::AnyOf(events) => {
            !events.is_empty() && events.iter().all(trigger_event_captures_subject_player)
        }
        EngineTriggerEvent::DealsDamage { .. }
        | EngineTriggerEvent::DealsNoncombatDamage { .. }
        | EngineTriggerEvent::DealsAtLeastDamage { .. }
        | EngineTriggerEvent::SpellCast { .. }
        | EngineTriggerEvent::PlayerAction { .. }
        | EngineTriggerEvent::ScopedPlayerAction { .. }
        | EngineTriggerEvent::LifeChanged { .. }
        | EngineTriggerEvent::LifeLossFromControllerSpellOrAbility { .. }
        | EngineTriggerEvent::PlayerTargeted { .. }
        | EngineTriggerEvent::PlayerLosesGame(_)
        | EngineTriggerEvent::ScopedPlayerLosesGame(_)
        | EngineTriggerEvent::AbilityActivated { .. }
        | EngineTriggerEvent::StepBegan { .. }
        | EngineTriggerEvent::PutIntoGraveyard { .. }
        | EngineTriggerEvent::LeavesGraveyard { .. }
        | EngineTriggerEvent::Targeted { .. }
        | EngineTriggerEvent::TargetedByController { .. }
        | EngineTriggerEvent::ChoiceMade { .. }
        | EngineTriggerEvent::Dies { .. }
        | EngineTriggerEvent::LeavesBattlefield { .. }
        | EngineTriggerEvent::LeavesBattlefieldWithoutDying { .. }
        | EngineTriggerEvent::Exiled { .. }
        | EngineTriggerEvent::ReturnedToHand { .. }
        | EngineTriggerEvent::Enters {
            from_zone: spellwake_engine::program::TriggerFromZone::Any,
            ..
        }
        | EngineTriggerEvent::StatusChanged {
            kind: StatusTriggerKind::LostControl(_),
            ..
        }
        | EngineTriggerEvent::StateThreshold(StateThresholdKind::Eval(_)) => true,
        EngineTriggerEvent::BlocksOrBlocked { kind, .. } => matches!(
            kind,
            BlockTriggerKind::BlocksMatching(_)
                | BlockTriggerKind::BlockedByMatching(_)
                | BlockTriggerKind::BlocksOrBlockedByMatching(_)
                | BlockTriggerKind::BlocksOrBlockedByEach { .. }
                | BlockTriggerKind::BlockedByEach { .. }
                | BlockTriggerKind::Unblocked
                | BlockTriggerKind::BecomesBlocked {
                    capture_defender: true,
                }
        ),
        EngineTriggerEvent::DealtDamage { linked_player, .. } => *linked_player,
        EngineTriggerEvent::Attacks { mode, .. } => matches!(
            mode,
            AttackTriggerMode::AtController
                | AttackTriggerMode::AtOpponent
                | AttackTriggerMode::AtOtherPlayer
                | AttackTriggerMode::AtPlayer
                | AttackTriggerMode::AtEnchantedPlayer
                | AttackTriggerMode::AtMonarch
                | AttackTriggerMode::AtInitiative
                | AttackTriggerMode::AtControllerOrPlaneswalker
                | AttackTriggerMode::AtOpponentOrPlaneswalker
                | AttackTriggerMode::AtEnchantedPlayerOrPlaneswalker
                | AttackTriggerMode::OpponentsAtController { .. }
                | AttackTriggerMode::GroupAtLeast(_)
                | AttackTriggerMode::GroupAtLeastAtPlayer(_)
                | AttackTriggerMode::GroupAtLeastAtController(_)
        ),
        _ => false,
    }
}

const fn player_ref_is_that_player(player: v2::PlayerRef) -> bool {
    matches!(player, v2::PlayerRef::ThatPlayer)
}

const fn zone_owner_is_that_player(owner: v2::ZoneOwner) -> bool {
    matches!(owner, v2::ZoneOwner::ThatPlayer)
}

const fn controller_rel_is_that_player(rel: ControllerRelation) -> bool {
    matches!(
        rel,
        ControllerRelation::ThatPlayer
            | ControllerRelation::OwnerThatPlayer
            | ControllerRelation::ThatPlayerOrPlaneswalkerController
    )
}

fn filter_references_that_player(filter: &v2::ObjectFilter) -> bool {
    if filter.controller.is_some_and(controller_rel_is_that_player)
        || filter.owner.is_some_and(controller_rel_is_that_player)
        || filter
            .zones
            .iter()
            .any(|z| zone_owner_is_that_player(z.owner))
        || filter
            .stat_bounds
            .iter()
            .any(|b| value_references_that_player(&b.value))
    {
        return true;
    }
    filter.predicates.iter().any(|p| match p {
        v2::FilterPredicate::AnyOf(sub) => sub.iter().any(filter_references_that_player),
        v2::FilterPredicate::FromSource(f) => filter_references_that_player(f),
        v2::FilterPredicate::AttachedTo(s)
        | v2::FilterPredicate::Exclude(s)
        | v2::FilterPredicate::TargetsSubject(s) => subject_references_that_player(s),
        v2::FilterPredicate::SharesPropertyWith { reference, .. } => {
            subject_references_that_player(reference)
        }
        v2::FilterPredicate::AttackedPlayerThisTurn(p)
        | v2::FilterPredicate::DealtDamageToPlayerThisTurn(p)
        | v2::FilterPredicate::OfChosenPlayer(p)
        | v2::FilterPredicate::OfPlayerChoice(p) => player_ref_is_that_player(*p),
        _ => false,
    })
}

fn subject_references_that_player(subject: &v2::SubjectRef) -> bool {
    match subject {
        v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => player_ref_is_that_player(*p),
        v2::SubjectRef::TargetObject { filter, .. }
        | v2::SubjectRef::Each(filter)
        | v2::SubjectRef::All(filter)
        | v2::SubjectRef::Group(filter) => filter_references_that_player(filter),
        v2::SubjectRef::Counted { filter, count } => {
            filter_references_that_player(filter) || value_references_that_player(&count.count)
        }
        v2::SubjectRef::OneOfThem(val) => value_references_that_player(val),
        v2::SubjectRef::Compound(parts) => parts.iter().any(subject_references_that_player),
        v2::SubjectRef::PlayersDealtCombatDamageBy { player, source, .. } => {
            player_ref_is_that_player(*player) || filter_references_that_player(source)
        }
        v2::SubjectRef::PlayerWhoControls { player, filter, .. } => {
            player_ref_is_that_player(*player) || filter_references_that_player(filter)
        }
        _ => false,
    }
}

fn value_references_that_player(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::Count(f)
        | v2::ValueExpr::AggregateStat { filter: f, .. }
        | v2::ValueExpr::ManaSpentFromFilter(f)
        | v2::ValueExpr::DistinctCounterKinds(f)
        | v2::ValueExpr::DistinctCardTypesAmong(f) => filter_references_that_player(f),
        v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::StatDifference(subject) => subject_references_that_player(subject),
        v2::ValueExpr::PlayerCounterCount { player, .. }
        | v2::ValueExpr::DomainCount(player)
        | v2::ValueExpr::PartySize(player)
        | v2::ValueExpr::PlayerStat { player, .. }
        | v2::ValueExpr::Speed(player)
        | v2::ValueExpr::CommanderCastCount(player)
        | v2::ValueExpr::DamageDealtToPlayerThisTurn(player) => player_ref_is_that_player(*player),
        v2::ValueExpr::EventCountThisTurn {
            player: Some(p), ..
        } => player_ref_is_that_player(*p),
        v2::ValueExpr::DistinctCardTypes(z) | v2::ValueExpr::DistinctManaValues(z) => {
            zone_owner_is_that_player(z.owner)
        }
        v2::ValueExpr::CountPlayersWithCondition { condition, .. } => {
            cond_references_that_player(condition)
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_references_that_player(a) || value_references_that_player(b)
        }
        v2::ValueExpr::Div { expr: inner, .. } => value_references_that_player(inner),
        _ => false,
    }
}

fn cond_references_that_player(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            value_references_that_player(lhs) || value_references_that_player(rhs)
        }
        v2::ConditionExpr::Controls { player, filter, .. }
        | v2::ConditionExpr::SacrificedPermanentThisTurn { player, filter } => {
            player_ref_is_that_player(*player) || filter_references_that_player(filter)
        }
        v2::ConditionExpr::ControlsSubject { player, subject } => {
            player_ref_is_that_player(*player) || subject_references_that_player(subject)
        }
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } => {
            player_ref_is_that_player(*player)
                || player_ref_is_that_player(*other)
                || filter_references_that_player(filter)
        }
        v2::ConditionExpr::HasKeyword { subject, .. }
        | v2::ConditionExpr::SubjectState { subject, .. }
        | v2::ConditionExpr::ManaCostContains { subject, .. }
        | v2::ConditionExpr::SubjectCheck { subject, .. } => {
            subject_references_that_player(subject)
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
        | v2::ConditionExpr::SubjectCombatWith {
            subject,
            other: filter,
        }
        | v2::ConditionExpr::SubjectAttachedTo {
            subject,
            target: filter,
        }
        | v2::ConditionExpr::AttachedCount {
            subject, filter, ..
        }
        | v2::ConditionExpr::TargetsFilter { subject, filter } => {
            subject_references_that_player(subject) || filter_references_that_player(filter)
        }
        v2::ConditionExpr::SharesTypeWith { subject, other, .. }
        | v2::ConditionExpr::HasGreaterStatThan { subject, other, .. } => {
            subject_references_that_player(subject) || subject_references_that_player(other)
        }
        v2::ConditionExpr::InZone { subject, zone }
        | v2::ConditionExpr::CastFromZone { subject, zone } => {
            subject_references_that_player(subject) || zone_owner_is_that_player(zone.owner)
        }
        v2::ConditionExpr::ZoneHasCount { filter, zone, .. }
        | v2::ConditionExpr::TopCardMatches { zone, filter } => {
            zone_owner_is_that_player(zone.owner) || filter_references_that_player(filter)
        }
        v2::ConditionExpr::ZoneMetric { zone, .. } => zone_owner_is_that_player(zone.owner),
        v2::ConditionExpr::PlayerTurnEvent { player, filter, .. } => {
            player_ref_is_that_player(*player)
                || filter.as_deref().is_some_and(filter_references_that_player)
        }
        v2::ConditionExpr::PlayerHasCounters { player, .. }
        | v2::ConditionExpr::PlayerCheck { player, .. } => player_ref_is_that_player(*player),
        v2::ConditionExpr::PermanentEnteredThisTurn {
            filter, controller, ..
        } => player_ref_is_that_player(*controller) || filter_references_that_player(filter),
        v2::ConditionExpr::PriorActionMatched { filter, .. }
        | v2::ConditionExpr::FilterCheck { filter, .. } => filter_references_that_player(filter),
        v2::ConditionExpr::Flag(
            v2::ConditionFlag::IsTheirTurn | v2::ConditionFlag::IsNotTheirTurn,
        ) => true,
        v2::ConditionExpr::Not(inner) => cond_references_that_player(inner),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            cond_references_that_player(a) || cond_references_that_player(b)
        }
        _ => false,
    }
}

fn effects_reference_that_player(effects: &[v2::Effect]) -> bool {
    effects.iter().any(|eff| match eff {
        v2::Effect::ZoneOp {
            actor,
            subject,
            from,
            to,
            except,
            count,
            ..
        } => {
            player_ref_is_that_player(*actor)
                || subject_references_that_player(subject)
                || from.iter().any(|z| zone_owner_is_that_player(z.owner))
                || to.as_ref().is_some_and(|d| {
                    zone_owner_is_that_player(d.owner)
                        || d.under_control.is_some_and(zone_owner_is_that_player)
                })
                || except
                    .as_deref()
                    .is_some_and(subject_references_that_player)
                || count
                    .as_ref()
                    .is_some_and(|c| value_references_that_player(&c.count))
        }
        v2::Effect::DealDamage {
            source,
            target,
            amount,
            divided_by,
        } => {
            subject_references_that_player(source)
                || subject_references_that_player(target)
                || value_references_that_player(amount)
                || divided_by.is_some_and(player_ref_is_that_player)
        }
        v2::Effect::PreventDamage {
            amount,
            source,
            target,
            ..
        } => {
            amount.as_ref().is_some_and(value_references_that_player)
                || source.as_ref().is_some_and(subject_references_that_player)
                || target.as_ref().is_some_and(subject_references_that_player)
        }
        v2::Effect::AdjustLife { player, amount, .. } => {
            player_ref_is_that_player(*player) || value_references_that_player(amount)
        }
        v2::Effect::MutateObject { subject, .. } | v2::Effect::ExchangeControl { subject } => {
            subject_references_that_player(subject)
        }
        v2::Effect::MutatePlayer { player, .. } => player_ref_is_that_player(*player),
        v2::Effect::CreateToken {
            controller, count, ..
        } => player_ref_is_that_player(*controller) || value_references_that_player(count),
        v2::Effect::CopyObject {
            actor,
            subject,
            count,
            ..
        } => {
            player_ref_is_that_player(*actor)
                || subject_references_that_player(subject)
                || value_references_that_player(count)
        }
        v2::Effect::PromptChoice { chooser, kind } => {
            player_ref_is_that_player(*chooser)
                || match kind {
                    v2::ChoiceKind::Modal { modes, .. } => {
                        modes.iter().any(|m| effects_reference_that_player(&m.body))
                    }
                    v2::ChoiceKind::Spree { modes } => {
                        modes.iter().any(|m| effects_reference_that_player(&m.body))
                    }
                    v2::ChoiceKind::VillainousChoice { options }
                    | v2::ChoiceKind::ChooseBranch(options) => {
                        options.iter().any(|o| effects_reference_that_player(o))
                    }
                    v2::ChoiceKind::ChooseObject(s)
                    | v2::ChoiceKind::ChooseKeywordAndGrant { subject: s, .. } => {
                        subject_references_that_player(s)
                    }
                    _ => false,
                }
        }
        v2::Effect::Optional { actor, body }
        | v2::Effect::StartingWith {
            player: actor,
            body,
        } => player_ref_is_that_player(*actor) || effects_reference_that_player(body),
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => {
            cond_references_that_player(condition)
                || effects_reference_that_player(then_body)
                || effects_reference_that_player(else_body)
        }
        v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ReplacePrevious(body)
        | v2::Effect::DelayedTrigger { body, .. }
        | v2::Effect::ScopedDuration { body, .. } => effects_reference_that_player(body),
        v2::Effect::Unless {
            body,
            payer,
            condition,
            ..
        } => {
            payer.is_some_and(player_ref_is_that_player)
                || condition.as_ref().is_some_and(cond_references_that_player)
                || effects_reference_that_player(body)
        }
        v2::Effect::UnlessEffect { body, unless } => {
            effects_reference_that_player(body) || effects_reference_that_player(unless)
        }
        v2::Effect::ForEach { over, body } => {
            effects_reference_that_player(body)
                || match over {
                    v2::ForEachDomain::Player(p)
                    | v2::ForEachDomain::EachPlayerWhoCant(p)
                    | v2::ForEachDomain::EachPlayerWhoDoes(p) => player_ref_is_that_player(*p),
                    v2::ForEachDomain::EachPlayerWhoDidnt {
                        player,
                        prior_action,
                    } => {
                        player_ref_is_that_player(*player)
                            || effects_reference_that_player(prior_action)
                    }
                    v2::ForEachDomain::EachPlayerWhoDidntMoveMatching { player, filter } => {
                        player_ref_is_that_player(*player) || filter_references_that_player(filter)
                    }
                    v2::ForEachDomain::PlayersMatching(s) => subject_references_that_player(s),
                    v2::ForEachDomain::GraveyardWith(f)
                    | v2::ForEachDomain::Object(f)
                    | v2::ForEachDomain::ColorAmong(f) => filter_references_that_player(f),
                    v2::ForEachDomain::Count(v) | v2::ForEachDomain::EachUnitOfValue(v) => {
                        value_references_that_player(v)
                    }
                    v2::ForEachDomain::EachOpponentWithCondition(c) => {
                        cond_references_that_player(c)
                    }
                    v2::ForEachDomain::CardType
                    | v2::ForEachDomain::VoteFor(_)
                    | v2::ForEachDomain::DieResultValue(_)
                    | v2::ForEachDomain::DieResultParity { .. }
                    | v2::ForEachDomain::DistinctDieResult
                    | v2::ForEachDomain::ColorPair
                    | v2::ForEachDomain::CoinFlipOutcome { .. }
                    | v2::ForEachDomain::PlayerBeingAttacked { .. }
                    | v2::ForEachDomain::NonlandCardType
                    | v2::ForEachDomain::AdditionalManaPaid(_) => false,
                    v2::ForEachDomain::VoteReceived(s)
                    | v2::ForEachDomain::ColoredManaSymbolIn(s)
                    | v2::ForEachDomain::KindOfCounterOn(s) => subject_references_that_player(s),
                    v2::ForEachDomain::CardMovedToZoneThisWay { player, zone, .. } => {
                        player.is_some_and(player_ref_is_that_player)
                            || zone.owner == v2::ZoneOwner::ThatPlayer
                    }
                    v2::ForEachDomain::CounterPutThisTurn { filter, .. }
                    | v2::ForEachDomain::TargetObjects { filter, .. }
                    | v2::ForEachDomain::CardTypeAmong(filter)
                    | v2::ForEachDomain::BasicLandTypeAmong(filter) => {
                        filter_references_that_player(filter)
                    }
                    v2::ForEachDomain::PermanentType
                    | v2::ForEachDomain::PlayerWhoChoseOption(_)
                    | v2::ForEachDomain::CardLessThanDrawn { .. }
                    | v2::ForEachDomain::ManaGroupSpentToCastSpell(_)
                    | v2::ForEachDomain::OtherDieResult
                    | v2::ForEachDomain::ManaInActivationCost
                    | v2::ForEachDomain::CreatureWithVotes => false,
                    v2::ForEachDomain::DifferentPowerAmong(filter)
                    | v2::ForEachDomain::OpponentWhoDidntDiscard { filter, .. } => {
                        filter_references_that_player(filter)
                    }
                    v2::ForEachDomain::ExcessOverYourFilter {
                        target_player,
                        filter,
                    } => {
                        player_ref_is_that_player(*target_player)
                            || filter_references_that_player(filter)
                    }
                    v2::ForEachDomain::ColoredManaSymbolInSubjectCost { subject, .. }
                    | v2::ForEachDomain::ColorsOfSubject(subject) => {
                        subject_references_that_player(subject)
                    }
                    v2::ForEachDomain::EachPlayerExcept { base, excluded } => {
                        player_ref_is_that_player(*base) || player_ref_is_that_player(*excluded)
                    }
                }
        }
        v2::Effect::BindVariable { expr, body, .. } => {
            value_references_that_player(expr) || effects_reference_that_player(body)
        }
        _ => false,
    })
}

fn trigger_event_has_participant(event: &EngineTriggerEvent) -> bool {
    match event {
        EngineTriggerEvent::AnyOf(events) => {
            !events.is_empty() && events.iter().all(trigger_event_has_participant)
        }
        EngineTriggerEvent::DealsDamage { recipient, .. }
        | EngineTriggerEvent::DealsNoncombatDamage { recipient, .. }
        | EngineTriggerEvent::DealsAtLeastDamage { recipient, .. } => {
            is_player_damage_recipient(*recipient)
        }
        EngineTriggerEvent::SpellCast { .. }
        | EngineTriggerEvent::PlayerAction { .. }
        | EngineTriggerEvent::ScopedPlayerAction { .. }
        | EngineTriggerEvent::LifeChanged { .. }
        | EngineTriggerEvent::LifeLossFromControllerSpellOrAbility { .. }
        | EngineTriggerEvent::PlayerTargeted { .. }
        | EngineTriggerEvent::PlayerLosesGame(_)
        | EngineTriggerEvent::ScopedPlayerLosesGame(_)
        | EngineTriggerEvent::AbilityActivated { .. }
        | EngineTriggerEvent::StepBegan { .. }
        | EngineTriggerEvent::PutIntoGraveyard { .. }
        | EngineTriggerEvent::LeavesGraveyard { .. }
        | EngineTriggerEvent::Targeted { .. }
        | EngineTriggerEvent::TargetedByController { .. }
        | EngineTriggerEvent::ChoiceMade { .. }
        | EngineTriggerEvent::AttractionVisited
        | EngineTriggerEvent::ContraptionCranked
        | EngineTriggerEvent::PutSticker { .. }
        | EngineTriggerEvent::EnchantedZoneChanged { .. }
        | EngineTriggerEvent::PlayerCountersChanged { .. }
        | EngineTriggerEvent::DealsExcessDamage { .. }
        | EngineTriggerEvent::PlayerTapsPermanent { .. }
        | EngineTriggerEvent::Keyword(TriggerKeywordEvent::UpkeepOutcome { .. }) => true,
        EngineTriggerEvent::DealtDamage { linked_player, .. } => *linked_player,
        EngineTriggerEvent::Attacks { mode, .. } => matches!(
            mode,
            AttackTriggerMode::AtController
                | AttackTriggerMode::AtOpponent
                | AttackTriggerMode::AtOtherPlayer
                | AttackTriggerMode::AtPlayer
                | AttackTriggerMode::AtEnchantedPlayer
                | AttackTriggerMode::AtMonarch
                | AttackTriggerMode::AtInitiative
                | AttackTriggerMode::AtControllerOrPlaneswalker
                | AttackTriggerMode::AtOpponentOrPlaneswalker
                | AttackTriggerMode::AtEnchantedPlayerOrPlaneswalker
                | AttackTriggerMode::OpponentsAtController { .. }
                | AttackTriggerMode::GroupAtLeast(_)
                | AttackTriggerMode::GroupAtLeastAtPlayer(_)
                | AttackTriggerMode::GroupAtLeastAtController(_)
        ),
        EngineTriggerEvent::StatusChanged { kind, .. } => {
            matches!(
                kind,
                StatusTriggerKind::LostControl(_) | StatusTriggerKind::BecomesUnattached
            )
        }
        EngineTriggerEvent::StateThreshold(kind) => {
            matches!(kind, StateThresholdKind::Eval(_))
        }
        EngineTriggerEvent::ManualTabletopClaim { .. }
        | EngineTriggerEvent::PlayerAugmentsEnchantsOrMutates { .. }
        | EngineTriggerEvent::PlayerPaysTax { .. }
        | EngineTriggerEvent::SpellCausesCardAdvantage { .. }
        | EngineTriggerEvent::AmbiguitySpellPlayed
        | EngineTriggerEvent::ChecklistObjectiveCompleted { .. }
        | EngineTriggerEvent::NotedWordGuessed
        | EngineTriggerEvent::PutHatStickerOn { .. }
        | EngineTriggerEvent::DrawsSpecificCard { .. } => true,
        EngineTriggerEvent::CounterTrackMoved { player, .. } => player.is_some(),
        EngineTriggerEvent::BlocksOrBlocked { kind, .. } => matches!(
            kind,
            BlockTriggerKind::Unblocked
                | BlockTriggerKind::BecomesBlocked {
                    capture_defender: true
                }
        ),
        EngineTriggerEvent::Enters { .. }
        | EngineTriggerEvent::LeavesBattlefield { .. }
        | EngineTriggerEvent::LeavesBattlefieldWithoutDying { .. }
        | EngineTriggerEvent::Dies { .. }
        | EngineTriggerEvent::Exiled { .. }
        | EngineTriggerEvent::ReturnedToHand { .. }
        | EngineTriggerEvent::PutIntoLibrary { .. }
        | EngineTriggerEvent::CountersChanged { .. }
        | EngineTriggerEvent::DoorUnlocked { .. }
        | EngineTriggerEvent::EntersWithoutBeingPlayed { .. }
        | EngineTriggerEvent::BecomesAttached { .. }
        | EngineTriggerEvent::Exploits { .. }
        | EngineTriggerEvent::Keyword(_)
        | EngineTriggerEvent::Planar(_)
        | EngineTriggerEvent::DayNightChanged
        | EngineTriggerEvent::SchemeSetInMotion
        | EngineTriggerEvent::ThatManaIsSpent
        | EngineTriggerEvent::PutOnStack { .. } => false,
    }
}

pub(super) fn trigger_spec_has_participant(
    spec: &EngineTriggerSpec,
    grouping: TriggerGrouping,
) -> bool {
    if matches!(grouping, TriggerGrouping::OneOrMoreTogether) {
        return false;
    }
    trigger_event_has_participant(&spec.event)
}

pub(super) fn trigger_spec_has_object_subject(spec: &EngineTriggerSpec) -> bool {
    trigger_event_has_object_subject(&spec.event)
}

/// True iff every runtime trigger cause emitted for `event` populates
/// `TriggerCause::subject_object_id()` (matching `crates/engine/src/occurrence/causes.rs`).
fn trigger_event_has_object_subject(event: &EngineTriggerEvent) -> bool {
    match event {
        EngineTriggerEvent::AnyOf(events) => {
            !events.is_empty() && events.iter().all(trigger_event_has_object_subject)
        }
        EngineTriggerEvent::StepBegan { .. }
        | EngineTriggerEvent::LifeChanged { .. }
        | EngineTriggerEvent::PlayerLosesGame(_)
        | EngineTriggerEvent::ScopedPlayerLosesGame(_)
        | EngineTriggerEvent::PlayerTargeted { .. }
        | EngineTriggerEvent::Planar(_)
        | EngineTriggerEvent::SchemeSetInMotion
        | EngineTriggerEvent::ManualTabletopClaim { .. }
        | EngineTriggerEvent::PlayerAugmentsEnchantsOrMutates { .. }
        | EngineTriggerEvent::PlayerPaysTax { .. }
        | EngineTriggerEvent::SpellCausesCardAdvantage { .. }
        | EngineTriggerEvent::AmbiguitySpellPlayed
        | EngineTriggerEvent::CounterTrackMoved { .. }
        | EngineTriggerEvent::ChecklistObjectiveCompleted { .. }
        | EngineTriggerEvent::NotedWordGuessed
        | EngineTriggerEvent::PutHatStickerOn { .. }
        | EngineTriggerEvent::ThatManaIsSpent
        | EngineTriggerEvent::DrawsSpecificCard { .. }
        | EngineTriggerEvent::PlayerCountersChanged { .. } => false,
        EngineTriggerEvent::Attacks { mode, .. } => {
            !matches!(mode, AttackTriggerMode::GroupTotalPowerAtLeast(_))
        }
        EngineTriggerEvent::CountersChanged { kind, .. } => {
            !matches!(kind, EngineCounterTriggerKind::SagaChapter(_))
        }
        EngineTriggerEvent::Keyword(kw) => !matches!(
            kw,
            spellwake_engine::program::TriggerKeywordEvent::Upkeep(_)
        ),
        EngineTriggerEvent::PlayerAction { action, .. }
        | EngineTriggerEvent::ScopedPlayerAction { action, .. } => !matches!(
            action,
            PlayerTriggerAction::Scried
                | PlayerTriggerAction::Surveilled
                | PlayerTriggerAction::SagaFinalChapterResolved
        ),
        EngineTriggerEvent::Enters { .. }
        | EngineTriggerEvent::EntersWithoutBeingPlayed { .. }
        | EngineTriggerEvent::LeavesBattlefield { .. }
        | EngineTriggerEvent::LeavesBattlefieldWithoutDying { .. }
        | EngineTriggerEvent::Dies { .. }
        | EngineTriggerEvent::PutIntoGraveyard { .. }
        | EngineTriggerEvent::Exiled { .. }
        | EngineTriggerEvent::ReturnedToHand { .. }
        | EngineTriggerEvent::LeavesGraveyard { .. }
        | EngineTriggerEvent::PutIntoLibrary { .. }
        | EngineTriggerEvent::BlocksOrBlocked { .. }
        | EngineTriggerEvent::DealsDamage { .. }
        | EngineTriggerEvent::DealsNoncombatDamage { .. }
        | EngineTriggerEvent::DealsAtLeastDamage { .. }
        | EngineTriggerEvent::DealtDamage { .. }
        | EngineTriggerEvent::StatusChanged { .. }
        | EngineTriggerEvent::AbilityActivated { .. }
        | EngineTriggerEvent::BecomesAttached { .. }
        | EngineTriggerEvent::DoorUnlocked { .. }
        | EngineTriggerEvent::Exploits { .. }
        | EngineTriggerEvent::DayNightChanged
        | EngineTriggerEvent::ChoiceMade { .. }
        | EngineTriggerEvent::StateThreshold(_)
        | EngineTriggerEvent::SpellCast { .. }
        | EngineTriggerEvent::Targeted { .. }
        | EngineTriggerEvent::TargetedByController { .. }
        | EngineTriggerEvent::AttractionVisited
        | EngineTriggerEvent::ContraptionCranked
        | EngineTriggerEvent::PutSticker { .. }
        | EngineTriggerEvent::EnchantedZoneChanged { .. }
        | EngineTriggerEvent::DealsExcessDamage { .. }
        | EngineTriggerEvent::PlayerTapsPermanent { .. }
        | EngineTriggerEvent::LifeLossFromControllerSpellOrAbility { .. }
        | EngineTriggerEvent::PutOnStack { .. } => true,
    }
}

fn trigger_event_damage_kind(event: &EngineTriggerEvent) -> Option<EventValueKind> {
    match event {
        EngineTriggerEvent::DealtDamage { .. }
        | EngineTriggerEvent::Keyword(
            spellwake_engine::program::TriggerKeywordEvent::DamagePrevented { .. },
        ) => Some(EventValueKind::DamageReceived),
        EngineTriggerEvent::DealsDamage { .. }
        | EngineTriggerEvent::DealsNoncombatDamage { .. }
        | EngineTriggerEvent::DealsAtLeastDamage { .. } => {
            Some(EventValueKind::CombatDamageToPlayer)
        }
        EngineTriggerEvent::AnyOf(events) => {
            let first = trigger_event_damage_kind(events.first()?)?;
            events
                .iter()
                .all(|e| trigger_event_damage_kind(e) == Some(first))
                .then_some(first)
        }
        _ => None,
    }
}

fn infer_trigger_spell_color_mana_symbols(
    specs: &[EngineTriggerSpec],
) -> Option<spellwake_engine::characteristics::Color> {
    use spellwake_engine::characteristics::Color;
    use spellwake_engine::program::{DynamicBoundValue, ObjectFilter};

    let [spec] = specs else {
        return None;
    };
    let EngineTriggerEvent::SpellCast { filter, .. } = &*spec.event else {
        return None;
    };
    let ObjectFilter::Clause(clause) = filter.object else {
        return None;
    };
    let bound = clause.dynamic_stat_bound?;
    let DynamicBoundValue::CandidateColorManaSymbols(colors) = bound.value else {
        return None;
    };
    let single = [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ]
    .into_iter()
    .filter(|&c| colors.contains(c))
    .collect::<Vec<_>>();
    if single.len() == 1 {
        Some(single[0])
    } else {
        None
    }
}

fn infer_trigger_damage_event(specs: &[EngineTriggerSpec]) -> Option<EventValueKind> {
    let first = trigger_event_damage_kind(&specs.first()?.event)?;
    specs
        .iter()
        .all(|s| trigger_event_damage_kind(&s.event) == Some(first))
        .then_some(first)
}

fn classify_trigger_event(ev: &v2::TriggerEvent) -> TriggerEventKind {
    match ev {
        v2::TriggerEvent::DealsDamage { .. }
        | v2::TriggerEvent::DealsExcessDamage { .. }
        | v2::TriggerEvent::DealtDamage { .. } => TriggerEventKind::Damage,
        v2::TriggerEvent::Dies { .. }
        | v2::TriggerEvent::ZoneChange {
            from: Some(v2::ZoneKind::Battlefield),
            exclude_from: None,
            to: Some(v2::ZoneKind::Graveyard),
            ..
        } => TriggerEventKind::Dies,
        v2::TriggerEvent::ZoneChange { .. }
        | v2::TriggerEvent::PermanentSacrificed { .. }
        | v2::TriggerEvent::Cycled { .. }
        | v2::TriggerEvent::ForcedDiscard { .. }
        | v2::TriggerEvent::NthCardDrawn { .. }
        | v2::TriggerEvent::PlayerAction {
            action:
                v2::PlayerTriggerKind::CardDiscarded
                | v2::PlayerTriggerKind::OneOrMoreCardsDiscarded
                | v2::PlayerTriggerKind::CardDrawn
                | v2::PlayerTriggerKind::LandPlayed
                | v2::PlayerTriggerKind::CreateOrSacrificeToken,
            ..
        }
        | v2::TriggerEvent::PlayerObjectEvent { .. } => TriggerEventKind::ZoneChange,
        v2::TriggerEvent::SpellCast { .. } | v2::TriggerEvent::SpellCopied { .. } => {
            TriggerEventKind::SpellCast
        }
        v2::TriggerEvent::LifeChanged { .. }
        | v2::TriggerEvent::LifeLossFromControllerSpellOrAbility { .. } => {
            TriggerEventKind::LifeChange
        }
        v2::TriggerEvent::Attacks { .. }
        | v2::TriggerEvent::Blocks { .. }
        | v2::TriggerEvent::BecomesBlocked { .. }
        | v2::TriggerEvent::AttacksWithOthers { .. }
        | v2::TriggerEvent::PlayerAttacksWith { .. } => TriggerEventKind::AttackOrBlock,
        v2::TriggerEvent::CounterPlaced { .. }
        | v2::TriggerEvent::CounterEvent { .. }
        | v2::TriggerEvent::LastCounterRemoved { .. } => TriggerEventKind::Counter,
        v2::TriggerEvent::SubjectState { .. } => TriggerEventKind::StatusChange,
        _ => TriggerEventKind::Other,
    }
}

fn infer_trigger_event_kind(events: &[v2::TriggerEvent]) -> Option<TriggerEventKind> {
    let first = classify_trigger_event(events.first()?);
    if events.iter().all(|ev| classify_trigger_event(ev) == first) {
        Some(first)
    } else {
        Some(TriggerEventKind::Other)
    }
}

fn prepend_intervening_if_guard(instructions: &mut Vec<Instruction>, cond: EngineConditionExpr) {
    for ins in instructions.iter_mut() {
        ins.shift_jumps(1, 0);
    }
    let end_dest = instructions.len() + 1;
    instructions.insert(
        0,
        Instruction::BranchCondition {
            condition: Box::new(cond),
            destination: end_dest,
        },
    );
}

fn merge_grouping(
    current: TriggerGrouping,
    incoming: TriggerGrouping,
) -> LowerResult<TriggerGrouping> {
    match (current, incoming) {
        (a, b) if a == b => Ok(a),
        (TriggerGrouping::EachOccurrence, other) | (other, TriggerGrouping::EachOccurrence) => {
            Ok(other)
        }
        (TriggerGrouping::OneOrMoreOnceEachTurn, TriggerGrouping::OneOrMoreTogether)
        | (TriggerGrouping::OneOrMoreTogether, TriggerGrouping::OneOrMoreOnceEachTurn)
        | (TriggerGrouping::OneOrMoreOnceEachTurn, TriggerGrouping::OneOrMoreByPlayer)
        | (TriggerGrouping::OneOrMoreByPlayer, TriggerGrouping::OneOrMoreOnceEachTurn) => {
            Ok(TriggerGrouping::OneOrMoreOnceEachTurn)
        }
        (TriggerGrouping::MaxPerTurn(n), _) | (_, TriggerGrouping::MaxPerTurn(n)) => {
            Ok(TriggerGrouping::MaxPerTurn(n))
        }
        (TriggerGrouping::OncePerInstance, _) | (_, TriggerGrouping::OncePerInstance) => {
            Ok(TriggerGrouping::OncePerInstance)
        }
        _ => Err(LoweringError::Unsupported(
            "v2:trigger-incompatible-grouping",
        )),
    }
}

fn merge_compatible_trigger_specs(specs: Vec<EngineTriggerSpec>) -> Vec<EngineTriggerSpec> {
    if specs.len() <= 1 {
        return specs;
    }
    let first_zone = specs[0].zone;
    let first_if = &specs[0].intervening_if;
    let first_recheck = specs[0].recheck_on_resolution;
    let all_compatible = specs.iter().all(|s| {
        s.zone == first_zone
            && &s.intervening_if == first_if
            && s.recheck_on_resolution == first_recheck
    });
    if !all_compatible {
        return specs;
    }
    let intervening_if = specs[0].intervening_if.clone();
    let mut events = Vec::new();
    for s in specs {
        match *s.event {
            EngineTriggerEvent::AnyOf(inner) => events.extend(inner),
            other => events.push(other),
        }
    }
    vec![EngineTriggerSpec {
        event: Box::new(EngineTriggerEvent::AnyOf(events)),
        zone: first_zone,
        intervening_if,
        recheck_on_resolution: first_recheck,
    }]
}

/// Extracted trigger-header qualifiers folded from `intervening_if` into native engine fields.
struct ExtractedTriggerHeaderConds {
    once_each_turn: bool,
    attacking_alone: bool,
    ability_non_mana_only: bool,
    ability_mana_only: bool,
    ability_source_attached_host: bool,
    ability_source_filter: Option<v2::ObjectFilter>,
    except_first_draw_step: bool,
    damaged_by_attached_host: bool,
    self_dies_had_counters: bool,
    dies_or_leaves_had_counters: bool,
    leaves_without_dying: bool,
    entry_origin: Option<CastEntryKind>,
    dealt_damage_by_source_filter: Option<v2::ObjectFilter>,
    spell_cast_keywords: Vec<v2::KeywordKind>,
    spell_or_ability_has_x_in_cost: bool,
    assisted_by_another_player: bool,
    remaining: Option<v2::ConditionExpr>,
}

fn extract_conjunct(
    cond: Option<v2::ConditionExpr>,
    pred: &impl Fn(&v2::ConditionExpr) -> bool,
) -> (Option<v2::ConditionExpr>, Option<v2::ConditionExpr>) {
    let Some(c) = cond else {
        return (None, None);
    };
    if pred(&c) {
        return (Some(c), None);
    }
    if let v2::ConditionExpr::And(lhs, rhs) = c {
        if let (Some(hit), rem_l) = extract_conjunct(Some(lhs.as_ref().clone()), pred) {
            let rest = match rem_l {
                Some(l) => v2::ConditionExpr::And(Box::new(l), rhs),
                None => *rhs,
            };
            return (Some(hit), Some(rest));
        }
        if let (Some(hit), rem_r) = extract_conjunct(Some(rhs.as_ref().clone()), pred) {
            let rest = match rem_r {
                Some(r) => v2::ConditionExpr::And(lhs, Box::new(r)),
                None => *lhs,
            };
            return (Some(hit), Some(rest));
        }
        return (None, Some(v2::ConditionExpr::And(lhs, rhs)));
    }
    (None, Some(c))
}

fn is_except_first_draw_step_cond(c: &v2::ConditionExpr) -> bool {
    matches!(
        c,
        v2::ConditionExpr::Not(inner)
            if matches!(
                inner.as_ref(),
                v2::ConditionExpr::And(a, b)
                    if matches!(a.as_ref(), v2::ConditionExpr::Flag(v2::ConditionFlag::FirstTimeEachTurn))
                        && matches!(
                            b.as_ref(),
                            v2::ConditionExpr::EventCheck(v2::EventCheckKind::DuringStep(
                                TurnStepAst::DrawStep
                            ))
                        )
            )
    )
}

fn extract_trigger_header_conds(
    events: &[v2::TriggerEvent],
    cond: Option<&v2::ConditionExpr>,
    allow_self_dies_had_counters: bool,
) -> ExtractedTriggerHeaderConds {
    let mut rem = cond.cloned();

    let (hit_first, next_rem) = extract_conjunct(rem, &|c| {
        matches!(
            c,
            v2::ConditionExpr::Flag(v2::ConditionFlag::FirstTimeEachTurn)
        )
    });
    let once_each_turn = hit_first.is_some();
    rem = next_rem;

    let all_attacks = !events.is_empty()
        && events
            .iter()
            .all(|ev| matches!(ev, v2::TriggerEvent::Attacks { .. }));
    let attacking_alone = if all_attacks {
        let (hit, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::SubjectState {
                    state: v2::ObjectStateKind::AttackingAlone,
                    ..
                }
            )
        });
        rem = next_rem;
        hit.is_some()
    } else {
        false
    };

    let all_ability_activated = !events.is_empty()
        && events
            .iter()
            .all(|ev| matches!(ev, v2::TriggerEvent::AbilityActivated { .. }));
    let mut ability_non_mana_only = false;
    let mut ability_mana_only = false;
    let mut ability_source_attached_host = false;
    let mut ability_source_filter = None;
    if all_ability_activated {
        let (hit_nm, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::Flag(v2::ConditionFlag::IsNotManaAbility)
            )
        });
        ability_non_mana_only = hit_nm.is_some();
        rem = next_rem;

        let (hit_mana, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::Not(inner)
                    if matches!(
                        inner.as_ref(),
                        v2::ConditionExpr::Flag(v2::ConditionFlag::IsNotManaAbility)
                    )
            )
        });
        ability_mana_only = hit_mana.is_some();
        rem = next_rem;

        let (hit_src, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::SubjectMatches { subject, .. }
                    if matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::EquippedCreature
                                | v2::AnaphoraRef::EnchantedCreature
                                | v2::AnaphoraRef::ThatPermanent
                        )
                    )
            )
        });
        rem = next_rem;
        if let Some(v2::ConditionExpr::SubjectMatches { subject, filter }) = hit_src {
            match subject.as_ref() {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EquippedCreature | v2::AnaphoraRef::EnchantedCreature,
                ) => {
                    ability_source_attached_host = true;
                }
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatPermanent) => {
                    ability_source_filter = Some(*filter);
                }
                _ => {}
            }
        }
    }

    let is_single_card_drawn = events.len() == 1
        && matches!(
            events[0],
            v2::TriggerEvent::PlayerAction {
                action: v2::PlayerTriggerKind::CardDrawn,
                ..
            }
        );
    let except_first_draw_step = if is_single_card_drawn {
        let (hit, next_rem) = extract_conjunct(rem, &is_except_first_draw_step_cond);
        rem = next_rem;
        hit.is_some()
    } else {
        false
    };

    let is_single_dies = events.len() == 1 && matches!(events[0], v2::TriggerEvent::Dies { .. });
    let damaged_by_attached_host = if is_single_dies {
        let (hit, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::SubjectCheck {
                    subject,
                    kind: v2::SubjectConditionKind::DealtDamageThisTurn { combat_only: false, .. },
                } if matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::EquippedCreature | v2::AnaphoraRef::EnchantedCreature
                    )
                )
            )
        });
        rem = next_rem;
        hit.is_some()
    } else {
        false
    };

    let is_single_self_dies = events.len() == 1
        && matches!(
            events[0],
            v2::TriggerEvent::Dies {
                subject: v2::SubjectRef::SelfObject
            }
        );
    let self_dies_had_counters = if allow_self_dies_had_counters && is_single_self_dies {
        let (hit, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::SubjectCheck {
                    subject,
                    kind: v2::SubjectConditionKind::HadCountersOnIt,
                } if matches!(
                    subject.as_ref(),
                    v2::SubjectRef::SelfObject
                        | v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                        )
                )
            )
        });
        rem = next_rem;
        hit.is_some()
    } else {
        false
    };

    let all_dies_or_leaves_battlefield = !events.is_empty()
        && events.iter().all(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::Dies { .. }
                    | v2::TriggerEvent::ZoneChange {
                        from: Some(v2::ZoneKind::Battlefield),
                        exclude_from: None,
                        to: None | Some(v2::ZoneKind::Graveyard),
                        ..
                    }
            )
        });
    let dies_or_leaves_had_counters = if !self_dies_had_counters && all_dies_or_leaves_battlefield {
        let (hit, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::SubjectCheck {
                    subject,
                    kind: v2::SubjectConditionKind::HadCountersOnIt,
                } if matches!(
                    subject.as_ref(),
                    v2::SubjectRef::SelfObject
                        | v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                        )
                )
            )
        });
        rem = next_rem;
        hit.is_some()
    } else {
        false
    };

    let is_single_player_dealt_damage = events.len() == 1
        && matches!(
            events[0],
            v2::TriggerEvent::DealtDamage {
                subject: v2::SubjectRef::Player(_),
                ..
            }
        );
    let dealt_damage_by_source_filter = if is_single_player_dealt_damage {
        let (hit, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::PriorActionMatched {
                    action: v2::PriorActionKind::DealtDamageThisWay,
                    ..
                }
            )
        });
        rem = next_rem;
        match hit {
            Some(v2::ConditionExpr::PriorActionMatched { filter, .. }) => Some(*filter),
            _ => None,
        }
    } else {
        None
    };

    let all_filtered_spell_cast = !events.is_empty()
        && events
            .iter()
            .all(|ev| matches!(ev, v2::TriggerEvent::SpellCast { spell: Some(_), .. }));
    let mut spell_cast_keywords = Vec::new();
    if all_filtered_spell_cast {
        loop {
            let (hit, next_rem) = extract_conjunct(rem, &|c| {
                matches!(
                    c,
                    v2::ConditionExpr::HasKeyword { subject, keyword }
                        if matches!(
                            subject.as_ref(),
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell
                            )
                        ) && (lower_keyword_kind_plain(*keyword).is_ok()
                            || lower_keyword_kind_to_filter_flag(*keyword).is_some())
                )
            });
            rem = next_rem;
            if let Some(v2::ConditionExpr::HasKeyword { keyword, .. }) = hit {
                if !spell_cast_keywords.contains(&keyword) {
                    spell_cast_keywords.push(keyword);
                }
            } else {
                break;
            }
        }
    }

    let all_spell_or_ability_cast = !events.is_empty()
        && events.iter().all(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::SpellCast { .. } | v2::TriggerEvent::AbilityActivated { .. }
            )
        });
    let mut spell_or_ability_has_x_in_cost = false;
    if all_spell_or_ability_cast {
        let (hit_x, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::Flag(v2::ConditionFlag::SpellOrAbilityHasXInCost)
            )
        });
        spell_or_ability_has_x_in_cost = hit_x.is_some();
        rem = next_rem;
    }

    let all_spell_cast = !events.is_empty()
        && events
            .iter()
            .all(|ev| matches!(ev, v2::TriggerEvent::SpellCast { .. }));
    let mut assisted_by_another_player = false;
    if all_spell_cast {
        let (hit_assist, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::Flag(v2::ConditionFlag::AnotherPlayerSpentManaToCast)
            )
        });
        assisted_by_another_player = hit_assist.is_some();
        rem = next_rem;
    }

    let all_leaves_battlefield = !events.is_empty()
        && events.iter().all(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::ZoneChange {
                    from: Some(v2::ZoneKind::Battlefield),
                    exclude_from: None,
                    to: None,
                    ..
                }
            )
        });
    let leaves_without_dying = if all_leaves_battlefield {
        let (hit, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::Not(inner)
                    if matches!(
                        inner.as_ref(),
                        v2::ConditionExpr::InZone {
                            subject,
                            zone: v2::ZoneRef {
                                zone: v2::ZoneKind::Graveyard,
                                owner: v2::ZoneOwner::Any,
                            },
                        } if matches!(
                            subject.as_ref(),
                            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                        )
                    )
            )
        });
        rem = next_rem;
        hit.is_some()
    } else {
        false
    };

    let all_enters_battlefield = !events.is_empty()
        && events.iter().all(|ev| {
            matches!(
                ev,
                v2::TriggerEvent::ZoneChange {
                    to: Some(v2::ZoneKind::Battlefield),
                    ..
                }
            )
        });
    let entry_origin = if all_enters_battlefield {
        let (hit, next_rem) = extract_conjunct(rem, &|c| {
            matches!(
                c,
                v2::ConditionExpr::Flag(
                    v2::ConditionFlag::NotPutOntoBattlefieldWithThisAbility
                        | v2::ConditionFlag::ItEmerged
                )
            )
        });
        rem = next_rem;
        match hit {
            Some(v2::ConditionExpr::Flag(v2::ConditionFlag::ItEmerged)) => {
                Some(CastEntryKind::Emerged)
            }
            Some(_) => Some(CastEntryKind::NotPutByThisAbility),
            None => None,
        }
    } else {
        None
    };

    ExtractedTriggerHeaderConds {
        once_each_turn,
        attacking_alone,
        ability_non_mana_only,
        ability_mana_only,
        ability_source_attached_host,
        ability_source_filter,
        except_first_draw_step,
        damaged_by_attached_host,
        self_dies_had_counters,
        dies_or_leaves_had_counters,
        leaves_without_dying,
        entry_origin,
        dealt_damage_by_source_filter,
        spell_cast_keywords,
        spell_or_ability_has_x_in_cost,
        assisted_by_another_player,
        remaining: rem,
    }
}

/// Lower one `v2::TriggerEvent` into one or more engine [`EngineTriggerSpec`] values.
fn lower_single_trigger_event(
    event: &v2::TriggerEvent,
    attacking_alone: bool,
    extracted: &ExtractedTriggerHeaderConds,
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    match event {
        v2::TriggerEvent::ZoneChange {
            from,
            exclude_from,
            to,
            subject,
            by_controller_spell_or_ability,
            entered_tapped,
        } => lower_zone_change_trigger(
            *from,
            *exclude_from,
            *to,
            subject,
            *by_controller_spell_or_ability,
            *entered_tapped,
            extracted,
            ctx,
        ),
        v2::TriggerEvent::Dies { subject } => lower_dies_trigger(
            subject,
            extracted.damaged_by_attached_host,
            extracted.dies_or_leaves_had_counters,
            is_attachment,
            ctx,
        ),
        v2::TriggerEvent::SpellCast {
            caster,
            spell,
            from_outside_hand,
        } => {
            let mut spec = lower_spell_cast_event(
                *caster,
                spell.as_ref(),
                *from_outside_hand,
                false,
                &extracted.spell_cast_keywords,
                is_attachment,
                ctx,
            )?;
            if extracted.spell_or_ability_has_x_in_cost
                && let EngineTriggerEvent::SpellCast { ref mut filter, .. } = *spec.event
            {
                filter.object = filter.object.with_flags(ObjectFilterFlags::HAS_X_IN_COST);
            }
            if extracted.assisted_by_another_player {
                let EngineTriggerEvent::SpellCast { ref mut filter, .. } = *spec.event else {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger:assisted-non-spell-cast",
                    ));
                };
                if filter.special != spellwake_engine::program::SpellSpecialFilter::None {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger:assisted-special-conflict",
                    ));
                }
                filter.special =
                    spellwake_engine::program::SpellSpecialFilter::AssistedByAnotherPlayer;
            }
            Ok((vec![spec], TriggerGrouping::EachOccurrence))
        }
        v2::TriggerEvent::SpellCopied { caster, spell } => {
            let spell_filter = match spell {
                None => None,
                Some(f) => {
                    let is_plain_any_spell = f.any_spell
                        && f.all_types.is_empty()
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
                        && f.zones.is_empty()
                        && f.combat.is_none()
                        && f.tapped.is_none()
                        && f.token.is_none()
                        && f.required_keywords.is_empty()
                        && f.forbidden_keywords.is_empty()
                        && f.stat_bounds.is_empty()
                        && f.flags.is_empty()
                        && f.predicates.is_empty();
                    if is_plain_any_spell {
                        None
                    } else {
                        Some(lower_spell_filter(f, ctx)?)
                    }
                }
            };
            let scope = lower_trigger_player_scope(*caster, is_attachment)?;
            Ok((
                vec![player_action_spec(
                    scope,
                    PlayerTriggerAction::CopiedSpellOrAbility(spell_filter),
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::Attacks {
            subject,
            player,
            or_planeswalker,
        } => lower_attacks_trigger(
            subject.as_ref(),
            *player,
            *or_planeswalker,
            attacking_alone,
            is_attachment,
            ctx,
        ),
        v2::TriggerEvent::DealsDamage {
            combat_only,
            noncombat_only,
            source,
            target,
        } => lower_deals_damage_trigger(
            *combat_only,
            *noncombat_only,
            source.as_ref(),
            target.as_ref(),
            ctx,
        ),
        v2::TriggerEvent::DealsThresholdDamage {
            combat_only,
            noncombat_only,
            source,
            target,
            exact,
            amount,
        } => {
            let (mut specs, grouping) = lower_deals_damage_trigger(
                *combat_only,
                *noncombat_only,
                source.as_ref(),
                target.as_ref(),
                ctx,
            )?;
            for s in &mut specs {
                if let EngineTriggerEvent::DealsDamage {
                    source,
                    recipient,
                    combat_only,
                } = *s.event
                {
                    *s.event = EngineTriggerEvent::DealsAtLeastDamage {
                        source,
                        recipient,
                        min_damage: *amount,
                        exact: *exact,
                        combat_only: combat_only.then_some(true),
                        batch_by_source: false,
                    };
                } else if let EngineTriggerEvent::DealsNoncombatDamage { source, recipient } =
                    *s.event
                {
                    *s.event = EngineTriggerEvent::DealsAtLeastDamage {
                        source,
                        recipient,
                        min_damage: *amount,
                        exact: *exact,
                        combat_only: Some(false),
                        batch_by_source: false,
                    };
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-deals-threshold-damage",
                    ));
                }
            }
            Ok((specs, grouping))
        }
        v2::TriggerEvent::LifeLossFromControllerSpellOrAbility {
            player,
            exact_amount,
        } => {
            let rel = lower_trigger_player_relation(*player)?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::LifeLossFromControllerSpellOrAbility {
                        player: rel,
                        exact_amount: *exact_amount,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::StepBegins { step, owner } => {
            let (player_scope, owner_cond) = lower_step_owner_with_cond(*owner)?;
            let with_cond = |mut s: EngineTriggerSpec| {
                if let Some(cond) = owner_cond.clone() {
                    s = s.only_if(cond);
                }
                s
            };
            if *step == TurnStepAst::MainPhase {
                return Ok((
                    vec![
                        with_cond(EngineTriggerSpec::new(EngineTriggerEvent::StepBegan {
                            step: Step::PrecombatMain,
                            player: player_scope,
                        })),
                        with_cond(EngineTriggerSpec::new(EngineTriggerEvent::StepBegan {
                            step: Step::PostcombatMain,
                            player: player_scope,
                        })),
                    ],
                    TriggerGrouping::EachOccurrence,
                ));
            }
            let engine_step = lower_step(*step)?;
            Ok((
                vec![with_cond(EngineTriggerSpec::new(
                    EngineTriggerEvent::StepBegan {
                        step: engine_step,
                        player: player_scope,
                    },
                ))],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::StepEnds { step, owner } => match step {
            TurnStepAst::EndOfCombat | TurnStepAst::BeginningOfCombat => {
                let engine_step = lower_step(TurnStepAst::EndOfCombat)?;
                let (player_scope, owner_cond) = lower_step_owner_with_cond(*owner)?;
                let mut spec = EngineTriggerSpec::new(EngineTriggerEvent::StepBegan {
                    step: engine_step,
                    player: player_scope,
                });
                if let Some(cond) = owner_cond {
                    spec = spec.only_if(cond);
                }
                Ok((vec![spec], TriggerGrouping::EachOccurrence))
            }
            _ => Err(LoweringError::Unsupported("v2:trigger-step-ends")),
        },
        v2::TriggerEvent::PermanentSacrificed {
            player,
            subject,
            one_or_more,
        } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            let (filters, raw_grouping) = lower_trigger_subject_list(subject, ctx)?;
            let grouping = if *one_or_more {
                TriggerGrouping::OneOrMoreByPlayer
            } else if matches!(subject, v2::SubjectRef::Group(_)) {
                TriggerGrouping::EachOccurrence
            } else if raw_grouping == TriggerGrouping::OneOrMoreTogether {
                TriggerGrouping::OneOrMoreByPlayer
            } else {
                raw_grouping
            };
            let specs = filters
                .into_iter()
                .map(|f| player_action_spec(scope, PlayerTriggerAction::Sacrificed(f)))
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::LifeChanged {
            player,
            gained,
            exact_amount,
            one_or_more,
        } => {
            let rel = lower_trigger_player_relation(*player)?;
            let kind = if *gained {
                LifeChangeKind::Gain
            } else {
                LifeChangeKind::Loss
            };
            let grouping = if *one_or_more {
                TriggerGrouping::OneOrMoreTogether
            } else {
                TriggerGrouping::EachOccurrence
            };
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::LifeChanged {
                    kind,
                    player: rel,
                    exact_amount: *exact_amount,
                })],
                grouping,
            ))
        }
        v2::TriggerEvent::CounterPlaced {
            subject,
            kind,
            by_controller_only,
        } => lower_counter_placed_trigger(
            subject,
            kind.as_ref(),
            *by_controller_only,
            is_attachment,
            ctx,
        ),
        v2::TriggerEvent::CounterEvent {
            subject,
            kind,
            event: counter_ev,
        } => lower_counter_event_trigger(subject, kind, *counter_ev, is_attachment, ctx),
        v2::TriggerEvent::LastCounterRemoved { subject, kind } => {
            let ek = lower_counter_kind(kind)?;
            if matches!(subject, v2::SubjectRef::SelfObject) && ek == EngineCounterKind::Defense {
                Ok((
                    vec![EngineTriggerSpec::counters_changed(
                        ObjectFilter::self_object(),
                        EngineCounterTriggerKind::LastDefenseRemoved,
                    )],
                    TriggerGrouping::EachOccurrence,
                ))
            } else {
                let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
                let specs = filters
                    .into_iter()
                    .map(|f| {
                        EngineTriggerSpec::counters_changed(
                            f,
                            EngineCounterTriggerKind::LastCounterRemoved(Some(ek)),
                        )
                    })
                    .collect();
                Ok((specs, grouping))
            }
        }
        v2::TriggerEvent::BecomesTarget { subject, source } => {
            lower_becomes_target_trigger(subject, source, ctx)
        }
        v2::TriggerEvent::Blocks { subject, blocked } => {
            let (filters, mut grouping) = lower_trigger_subject_list(subject, ctx)?;
            let block_kind = match blocked {
                None => BlockTriggerKind::Blocks,
                Some(other) => {
                    if let v2::SubjectRef::Counted { filter, count } = other.as_ref()
                        && !count.up_to
                        && let v2::ValueExpr::Const(n) = count.count
                        && n >= 1
                    {
                        if n == 1 {
                            grouping = TriggerGrouping::OneOrMoreTogether;
                            BlockTriggerKind::BlocksMatching(Box::new(lower_object_filter(
                                filter, ctx,
                            )?))
                        } else {
                            let min_count = u8::try_from(n).map_err(|_| {
                                LoweringError::Unsupported("v2:trigger-counted-subject")
                            })?;
                            let attacker_filter = if is_simple_type_only_filter(filter)
                                && filter.all_types.union(filter.any_types)
                                    == AstCardTypeMask::CREATURE
                            {
                                None
                            } else {
                                Some(Box::new(lower_object_filter(filter, ctx)?))
                            };
                            BlockTriggerKind::BlocksAtLeast {
                                min_count,
                                attacker_filter,
                            }
                        }
                    } else {
                        let (other_flts, _) = lower_trigger_subject_list(other, ctx)?;
                        if other_flts.len() != 1 {
                            return Err(LoweringError::Unsupported(
                                "v2:trigger-blocks-compound-other",
                            ));
                        }
                        BlockTriggerKind::BlocksMatching(Box::new(other_flts[0]))
                    }
                }
            };
            let specs = filters
                .into_iter()
                .map(|f| EngineTriggerSpec::blocks_or_blocked(f, block_kind.clone()))
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::BecomesBlocked { subject, by } => {
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let block_kind = match by {
                None => BlockTriggerKind::BecomesBlocked {
                    capture_defender: false,
                },
                Some(other) => {
                    if let v2::SubjectRef::Counted { filter, count } = other.as_ref()
                        && !count.up_to
                        && let v2::ValueExpr::Const(n) = count.count
                        && n >= 1
                    {
                        let min_count = u8::try_from(n).map_err(|_| {
                            LoweringError::Unsupported("v2:trigger-becomes-blocked-count")
                        })?;
                        let blocker_filter = if is_simple_type_only_filter(filter)
                            && filter.all_types.union(filter.any_types) == AstCardTypeMask::CREATURE
                        {
                            None
                        } else {
                            Some(Box::new(lower_object_filter(filter, ctx)?))
                        };
                        BlockTriggerKind::BlockedByAtLeast {
                            min_count,
                            blocker_filter,
                        }
                    } else {
                        let (other_flts, _) = lower_trigger_subject_list(other, ctx)?;
                        if other_flts.len() != 1 {
                            return Err(LoweringError::Unsupported(
                                "v2:trigger-becomes-blocked-compound-by",
                            ));
                        }
                        BlockTriggerKind::BlockedByMatching(Box::new(other_flts[0]))
                    }
                }
            };
            let specs = filters
                .into_iter()
                .map(|f| EngineTriggerSpec::blocks_or_blocked(f, block_kind.clone()))
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::DealtDamage {
            subject,
            combat_only,
        } => lower_dealt_damage_trigger(
            subject,
            *combat_only,
            extracted.dealt_damage_by_source_filter.as_ref(),
            ctx,
        ),
        v2::TriggerEvent::Cycled { player, self_card } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            let mut spec = player_action_spec(
                scope,
                PlayerTriggerAction::Cycled {
                    self_only: *self_card,
                },
            );
            if *self_card {
                spec = spec.in_zone(TriggerZone::Any);
            }
            Ok((vec![spec], TriggerGrouping::EachOccurrence))
        }
        v2::TriggerEvent::NthCardDrawn { player, nth } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            let nz = NonZeroU16::new(u16::from(*nth))
                .ok_or(LoweringError::Unsupported("v2:trigger-nth-draw-zero"))?;
            Ok((
                vec![player_action_spec(
                    scope,
                    PlayerTriggerAction::DrewCard {
                        nth_each_turn: Some(nz),
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::UnlockDoor {
            player,
            fully_unlocked,
        } => {
            let subject = if *fully_unlocked {
                match player {
                    v2::PlayerRef::You => ObjectFilter::any().controlled(),
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        ObjectFilter::any().opposing()
                    }
                    v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => ObjectFilter::any(),
                    _ => return Err(LoweringError::Unsupported("v2:trigger-unlock-door-player")),
                }
            } else {
                if *player != v2::PlayerRef::You {
                    return Err(LoweringError::Unsupported("v2:trigger-unlock-door-player"));
                }
                ObjectFilter::self_object()
            };
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::DoorUnlocked {
                    subject,
                    fully_unlocked_only: *fully_unlocked,
                    door: None,
                })],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::AbilityActivated {
            player,
            non_mana_only,
            has_x_mana_in_cost,
        } => {
            let rel = lower_trigger_player_relation(*player)?;
            let mut filter_had_not_mana = false;
            let source_filter = if extracted.ability_source_attached_host {
                ObjectFilter::creature().attached_to_self()
            } else if let Some(ref f) = extracted.ability_source_filter {
                let mut cleaned = f.clone();
                if cleaned.zones.iter().all(|z| {
                    z.zone == v2::ZoneKind::Battlefield && z.owner == v2::ZoneOwner::Default
                }) {
                    cleaned.zones.clear();
                }
                // `RulesOccurrence::ActivatedAbility` is never emitted for mana abilities
                // (CR 605.3b; mana abilities emit `RulesOccurrence::ManaAbility`), and
                // `TriggerCondition::TriggeringAbilityNotMana` enforces the same guard.
                let before_len = cleaned.predicates.len();
                cleaned
                    .predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::NotManaAbility));
                if cleaned.predicates.len() != before_len {
                    filter_had_not_mana = true;
                }
                let is_bare_named_self = matches!(
                    cleaned.predicates.as_slice(),
                    [v2::FilterPredicate::NamedSelf]
                ) && cleaned.all_types.is_empty()
                    && cleaned.any_types.is_empty()
                    && cleaned.forbidden_types.is_empty()
                    && cleaned.required_supertypes.is_empty()
                    && cleaned.forbidden_supertypes.is_empty()
                    && cleaned.subtypes.is_empty()
                    && cleaned.forbidden_subtypes.is_empty()
                    && cleaned.any_colors.is_empty()
                    && cleaned.forbidden_colors.is_empty()
                    && cleaned.controller.is_none()
                    && cleaned.owner.is_none()
                    && cleaned.zones.is_empty()
                    && cleaned.combat.is_none()
                    && cleaned.tapped.is_none()
                    && cleaned.token.is_none()
                    && cleaned.required_keywords.is_empty()
                    && cleaned.forbidden_keywords.is_empty()
                    && cleaned.stat_bounds.is_empty()
                    && cleaned.flags.is_empty();
                if is_bare_named_self {
                    // CR 201.5: "of this creature" / "of this permanent" refers to the
                    // ability's source object itself, not another permanent sharing its name.
                    ObjectFilter::self_object()
                } else {
                    lower_object_filter(&cleaned, ctx)?
                }
            } else {
                ObjectFilter::any()
            };
            let non_mana = *non_mana_only || extracted.ability_non_mana_only || filter_had_not_mana;
            if extracted.ability_mana_only
                && (non_mana || extracted.spell_or_ability_has_x_in_cost || *has_x_mana_in_cost)
            {
                return Err(LoweringError::Unsupported(
                    "v2:cond:flag:is-not-mana-ability",
                ));
            }
            let kind = if extracted.ability_mana_only {
                ActivatedAbilityKindFilter::ManaAbility
            } else if *has_x_mana_in_cost {
                ActivatedAbilityKindFilter::HasXManaInCost
            } else if extracted.spell_or_ability_has_x_in_cost {
                ActivatedAbilityKindFilter::HasXInCost
            } else {
                ActivatedAbilityKindFilter::Any
            };
            let mut spec = EngineTriggerSpec::new(EngineTriggerEvent::AbilityActivated {
                player: rel,
                source_filter,
                kind,
            });
            if non_mana {
                spec = spec
                    .only_if(spellwake_engine::toolbox::ConditionExpr::TriggeringAbilityNotMana);
            }
            Ok((vec![spec], TriggerGrouping::EachOccurrence))
        }
        v2::TriggerEvent::AttacksWithOthers { subject, min_count } => {
            if *min_count == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-attacks-with-others-zero",
                ));
            }
            let (filters, grouping) = match subject {
                None => (
                    vec![ObjectFilter::self_object()],
                    TriggerGrouping::EachOccurrence,
                ),
                Some(subj) => lower_trigger_subject_list(subj, ctx)?,
            };
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::attacks(f, AttackTriggerMode::WithAtLeastOthers(*min_count))
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::PlayerAttacksWith {
            player,
            defender,
            filter,
            min_count,
        } => {
            if *min_count == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-player-attacks-with-zero",
                ));
            }
            if let Some(def) = defender {
                if *def == v2::PlayerRef::You
                    && matches!(
                        player,
                        v2::PlayerRef::AnyOpponent
                            | v2::PlayerRef::EachOpponent
                            | v2::PlayerRef::EachOtherPlayer
                    )
                    && filter.all_types.is_empty()
                    && filter.any_types == AstCardTypeMask::CREATURE
                    && filter.forbidden_types.is_empty()
                    && filter.subtypes.is_empty()
                    && filter.any_colors.is_empty()
                    && filter.predicates.is_empty()
                    && filter.flags.is_empty()
                    && filter.stat_bounds.is_empty()
                    && filter.required_keywords.is_empty()
                    && filter.forbidden_keywords.is_empty()
                {
                    return Ok((
                        vec![EngineTriggerSpec::attacks(
                            ObjectFilter::creature(),
                            AttackTriggerMode::OpponentsAtController {
                                minimum: *min_count,
                                include_planeswalkers: false,
                            },
                        )],
                        TriggerGrouping::OneOrMoreByPlayer,
                    ));
                }
                if *min_count == 1 {
                    let mode = match def {
                        v2::PlayerRef::You => AttackTriggerMode::AtController,
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            AttackTriggerMode::AtOpponent
                        }
                        v2::PlayerRef::EachOtherPlayer => AttackTriggerMode::AtOtherPlayer,
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                            AttackTriggerMode::AtPlayer
                        }
                        v2::PlayerRef::EnchantedPlayer => AttackTriggerMode::AtEnchantedPlayer,
                        v2::PlayerRef::Monarch => AttackTriggerMode::AtMonarch,
                        v2::PlayerRef::ChosenPlayer => AttackTriggerMode::AtChosenPlayer,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:trigger-player-attacks-with-defender",
                            ));
                        }
                    };
                    let mut ef = lower_object_filter(filter, ctx)?;
                    ef = apply_player_controller_to_filter(ef, *player)?;
                    return Ok((
                        vec![EngineTriggerSpec::attacks(ef, mode)],
                        TriggerGrouping::OneOrMoreByPlayer,
                    ));
                }
                if *min_count >= 2 && matches!(def, v2::PlayerRef::You) {
                    let mut ef = lower_object_filter(filter, ctx)?;
                    ef = apply_player_controller_to_filter(ef, *player)?;
                    return Ok((
                        vec![EngineTriggerSpec::attacks(
                            ef,
                            AttackTriggerMode::GroupAtLeastAtController(*min_count),
                        )],
                        TriggerGrouping::OneOrMoreByPlayer,
                    ));
                }
                if *min_count >= 2
                    && matches!(
                        def,
                        v2::PlayerRef::AnyPlayer
                            | v2::PlayerRef::EachPlayer
                            | v2::PlayerRef::AnyOpponent
                            | v2::PlayerRef::EachOpponent
                            | v2::PlayerRef::EachOtherPlayer
                    )
                {
                    let mut ef = lower_object_filter(filter, ctx)?;
                    ef = apply_player_controller_to_filter(ef, *player)?;
                    return Ok((
                        vec![EngineTriggerSpec::attacks(
                            ef,
                            AttackTriggerMode::GroupAtLeastAtPlayer(*min_count),
                        )],
                        TriggerGrouping::OneOrMoreByPlayer,
                    ));
                }
                return Err(LoweringError::Unsupported(
                    "v2:trigger-player-attacks-with-defender",
                ));
            }
            if *player == v2::PlayerRef::You
                && *min_count == 1
                && let Some((min_total, cleaned)) = extract_attack_min_total_power(filter)
            {
                let mut ef = lower_object_filter(&cleaned, ctx)?;
                ef = apply_player_controller_to_filter(ef, *player)?;
                return Ok((
                    vec![EngineTriggerSpec::attacks(
                        ef,
                        AttackTriggerMode::GroupTotalPowerAtLeast(min_total),
                    )],
                    TriggerGrouping::OneOrMoreTogether,
                ));
            }
            let mut ef = lower_object_filter(filter, ctx)?;
            ef = apply_player_controller_to_filter(ef, *player)?;
            Ok((
                vec![EngineTriggerSpec::attacks(
                    ef,
                    AttackTriggerMode::GroupAtLeast(*min_count),
                )],
                TriggerGrouping::OneOrMoreByPlayer,
            ))
        }
        v2::TriggerEvent::RolledDie {
            player,
            value,
            at_least,
        } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            let filter = (*value > 0).then_some(if *at_least {
                spellwake_engine::program::DieRollTriggerFilter::AtLeast(u16::from(*value))
            } else {
                spellwake_engine::program::DieRollTriggerFilter::Exact(u16::from(*value))
            });
            Ok((
                vec![player_action_spec(
                    scope,
                    PlayerTriggerAction::RolledDie { filter },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::ClassBecomesLevel { level } => Ok((
            vec![EngineTriggerSpec::status_changed(
                ObjectFilter::self_object(),
                StatusTriggerKind::ClassLevelReached(*level),
            )],
            TriggerGrouping::EachOccurrence,
        )),
        v2::TriggerEvent::LoseControl { player, subject } => {
            if matches!(player, v2::PlayerRef::AnyPlayer)
                && matches!(subject, v2::SubjectRef::SelfObject)
            {
                // State-triggered ability (CR 603.8), e.g. Bronze Bombshell:
                // "When a player other than this creature's owner controls it, ..."
                let filter = ObjectFilter::self_object().with_owner(ControllerFilter::NotYou);
                let cond = ResolutionCondition {
                    left: EngineValueExpr::object_matches(MatchObjectRef::AbilitySource, filter),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::literal(RulesInteger::from(1)),
                };
                return Ok((
                    vec![EngineTriggerSpec::state_threshold(
                        StateThresholdKind::Eval(Box::new(cond)),
                    )],
                    TriggerGrouping::EachOccurrence,
                ));
            }
            let relation = match player {
                v2::PlayerRef::You => PlayerRelation::Controller,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    PlayerRelation::Opponent
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    PlayerRelation::AnyParticipant
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:trigger-lose-control-player"));
                }
            };
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::status_changed(f, StatusTriggerKind::LostControl(relation))
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::Expend { player, amount } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            Ok((
                vec![player_action_spec(
                    scope,
                    PlayerTriggerAction::Expend(u16::from(*amount)),
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::BecomesAttached { subject, target } => {
            let target_filter = if target.is_empty() {
                None
            } else {
                Some(lower_object_filter(target, ctx)?)
            };
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::new(EngineTriggerEvent::BecomesAttached {
                        subject: f,
                        target_filter,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::ForcedDiscard { player, subject } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            let is_self = matches!(subject, v2::SubjectRef::SelfObject);
            let card_filter = match subject {
                v2::SubjectRef::SelfObject => Some(ObjectFilter::self_object()),
                v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
                    if is_any_card_filter(f) =>
                {
                    None
                }
                v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
                    Some(lower_object_filter(f, ctx)?)
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-forced-discard-subject",
                    ));
                }
            };
            let mut spec =
                player_action_spec(scope, PlayerTriggerAction::DiscardedByOpponent(card_filter));
            if is_self {
                spec = spec.in_zone(TriggerZone::Any);
            }
            Ok((vec![spec], TriggerGrouping::EachOccurrence))
        }
        v2::TriggerEvent::PlayerAction { player, action } => lower_player_action_trigger(
            *player,
            *action,
            extracted.except_first_draw_step,
            is_attachment,
            ctx,
        ),
        v2::TriggerEvent::SubjectState { subject, event: ev } => {
            lower_subject_state_trigger(subject, *ev, ctx)
        }
        v2::TriggerEvent::PlayerObjectEvent {
            player,
            kind,
            filter,
        } => lower_player_object_trigger(*player, *kind, filter.as_ref(), is_attachment, ctx),
        v2::TriggerEvent::LandAbilityAddsMana {
            chosen_color_only: true,
            ..
        } => Err(LoweringError::Unsupported(
            "v2:trigger-land-ability-adds-mana-chosen-color",
        )),
        v2::TriggerEvent::LandAbilityAddsMana {
            chosen_color_only: false,
            ..
        } => Err(LoweringError::Unsupported(
            "v2:trigger-land-ability-adds-mana",
        )),
        v2::TriggerEvent::TargetsOnlySelf { source } => {
            lower_becomes_target_trigger_ex(&v2::SubjectRef::SelfObject, source, true, ctx)
        }
        v2::TriggerEvent::StateTrigger { condition } => {
            if let v2::ConditionExpr::Not(inner) = condition.as_ref()
                && let v2::ConditionExpr::EventCheck(v2::EventCheckKind::KeywordCostPaid(kw)) =
                    inner.as_ref()
            {
                let upkeep_kw = match kw {
                    v2::KeywordKind::Echo => Some(UpkeepKeyword::Echo),
                    v2::KeywordKind::CumulativeUpkeep => Some(UpkeepKeyword::CumulativeUpkeep),
                    _ => None,
                };
                if let Some(keyword) = upkeep_kw {
                    return Ok((
                        vec![EngineTriggerSpec::new(EngineTriggerEvent::Keyword(
                            TriggerKeywordEvent::UpkeepOutcome {
                                keyword,
                                paid: false,
                            },
                        ))],
                        TriggerGrouping::EachOccurrence,
                    ));
                }
            }
            let mut rc = lower_resolution_condition(condition, ctx)?;
            if !rc.is_world_evaluable() {
                super::static_ability::bind_chosen_player_in_world_expr(&mut rc.left);
                super::static_ability::bind_chosen_player_in_world_expr(&mut rc.right);
            }
            if !rc.is_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-state-trigger-non-world",
                ));
            }
            Ok((
                vec![EngineTriggerSpec::state_threshold(
                    StateThresholdKind::Eval(Box::new(rc)),
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::KeywordCostPaid { keyword } => match keyword {
            v2::KeywordKind::Gift => Ok((
                vec![EngineTriggerSpec::player_action(
                    PlayerRelation::Controller,
                    PlayerTriggerAction::GaveGift,
                )],
                TriggerGrouping::EachOccurrence,
            )),
            v2::KeywordKind::Echo => Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::Keyword(
                    TriggerKeywordEvent::UpkeepOutcome {
                        keyword: UpkeepKeyword::Echo,
                        paid: true,
                    },
                ))],
                TriggerGrouping::EachOccurrence,
            )),
            v2::KeywordKind::CumulativeUpkeep => Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::Keyword(
                    TriggerKeywordEvent::UpkeepOutcome {
                        keyword: UpkeepKeyword::CumulativeUpkeep,
                        paid: true,
                    },
                ))],
                TriggerGrouping::EachOccurrence,
            )),
            v2::KeywordKind::Craft => Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::Keyword(
                    spellwake_engine::program::TriggerKeywordEvent::KeywordCostOutcome {
                        keyword: spellwake_engine::program::KeywordCostKind::Craft,
                        paid: true,
                    },
                ))],
                TriggerGrouping::EachOccurrence,
            )),
            _ => Err(LoweringError::Unsupported("v2:trigger-keyword-cost-paid")),
        },
        v2::TriggerEvent::PlayerShufflesLibrary { player } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            Ok((
                vec![player_action_spec(
                    scope,
                    PlayerTriggerAction::ShuffledLibrary,
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::DealsExcessDamage {
            combat_only,
            noncombat_only,
            source,
            target,
        } => lower_deals_excess_damage_trigger(
            *combat_only,
            *noncombat_only,
            source.as_ref(),
            target.as_ref(),
            ctx,
        ),
        v2::TriggerEvent::Global(kind) => lower_global_trigger(*kind),
        v2::TriggerEvent::ActivateKeywordAbility {
            player,
            category,
            source,
        } => {
            if source.is_none()
                && matches!(
                    category,
                    v2::ActivationAbilityCategory::Exhaust | v2::ActivationAbilityCategory::Cycling
                )
            {
                let scope = lower_trigger_player_scope(*player, is_attachment)?;
                let action = match category {
                    v2::ActivationAbilityCategory::Exhaust => PlayerTriggerAction::Exhausted,
                    v2::ActivationAbilityCategory::Cycling => {
                        PlayerTriggerAction::Cycled { self_only: false }
                    }
                    _ => unreachable!(),
                };
                return Ok((
                    vec![player_action_spec(scope, action)],
                    TriggerGrouping::EachOccurrence,
                ));
            }
            let kind = match category {
                v2::ActivationAbilityCategory::Boast => ActivatedAbilityKindFilter::Boast,
                v2::ActivationAbilityCategory::Ninjutsu => ActivatedAbilityKindFilter::Ninjutsu,
                v2::ActivationAbilityCategory::PowerUp => ActivatedAbilityKindFilter::PowerUp,
                v2::ActivationAbilityCategory::Exhaust
                | v2::ActivationAbilityCategory::ExhaustNonMana => {
                    ActivatedAbilityKindFilter::Exhaust
                }
                v2::ActivationAbilityCategory::Eternalize
                | v2::ActivationAbilityCategory::Embalm => {
                    ActivatedAbilityKindFilter::EternalizeOrEmbalm
                }
                v2::ActivationAbilityCategory::Equip => ActivatedAbilityKindFilter::Equip,
                v2::ActivationAbilityCategory::Unearth => ActivatedAbilityKindFilter::Unearth,
                v2::ActivationAbilityCategory::Encore => ActivatedAbilityKindFilter::Encore,
                v2::ActivationAbilityCategory::Outlast => ActivatedAbilityKindFilter::Outlast,
                v2::ActivationAbilityCategory::Loyalty => ActivatedAbilityKindFilter::Loyalty,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-activate-keyword-ability",
                    ));
                }
            };
            let rel = lower_trigger_player_relation(*player)?;
            let (filters, grouping) = match source {
                Some(subj) => lower_trigger_subject_list(subj, ctx)?,
                None => (vec![ObjectFilter::any()], TriggerGrouping::EachOccurrence),
            };
            let specs = filters
                .into_iter()
                .map(|source_filter| {
                    EngineTriggerSpec::new(EngineTriggerEvent::AbilityActivated {
                        player: rel,
                        source_filter,
                        kind,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::ZoneChangeExcluding {
            subject,
            from,
            exclude_from,
            to,
            entered_tapped,
        } => {
            if exclude_from.as_slice() == [v2::ZoneKind::Battlefield] {
                lower_zone_change_trigger(
                    *from,
                    Some(v2::ZoneKind::Battlefield),
                    *to,
                    subject,
                    false,
                    *entered_tapped,
                    extracted,
                    ctx,
                )
            } else if from.is_none()
                && *to == Some(v2::ZoneKind::Battlefield)
                && exclude_from.len() == 2
                && exclude_from.contains(&v2::ZoneKind::Graveyard)
                && exclude_from.contains(&v2::ZoneKind::Exile)
            {
                let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
                let cast_origin = infer_cast_entry_kind(subject)?;
                let specs = filters
                    .into_iter()
                    .map(|f| {
                        let f = match *entered_tapped {
                            Some(true) => f.tapped(),
                            Some(false) => f.untapped(),
                            None => f,
                        };
                        EngineTriggerSpec::new(EngineTriggerEvent::Enters {
                            subject: f,
                            from_zone:
                                spellwake_engine::program::TriggerFromZone::NotGraveyardOrExile,
                            cast_origin,
                            attached_to_creature: false,
                        })
                    })
                    .collect();
                Ok((specs, grouping))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:trigger-zone-change-excluding",
                ))
            }
        }
        v2::TriggerEvent::ScryToBottom {
            player,
            batch,
            filter,
        } => {
            if filter.is_some() {
                return Err(LoweringError::Unsupported("v2:trigger-scry-to-bottom"));
            }
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            let grouping = if *batch {
                TriggerGrouping::OneOrMoreTogether
            } else {
                TriggerGrouping::EachOccurrence
            };
            Ok((
                vec![player_action_spec(scope, PlayerTriggerAction::ScryToBottom)],
                grouping,
            ))
        }
        v2::TriggerEvent::ActivateLoyaltyAbilityOf { player, subject } => {
            let rel = lower_trigger_player_relation(*player)?;
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let specs = filters
                .into_iter()
                .map(|source_filter| {
                    EngineTriggerSpec::new(EngineTriggerEvent::AbilityActivated {
                        player: rel,
                        source_filter,
                        kind: ActivatedAbilityKindFilter::Loyalty,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::ActivateAbilityWithoutTap { player, subject } => {
            let rel = lower_trigger_player_relation(*player)?;
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let specs = filters
                .into_iter()
                .map(|source_filter| {
                    EngineTriggerSpec::new(EngineTriggerEvent::AbilityActivated {
                        player: rel,
                        source_filter,
                        kind: ActivatedAbilityKindFilter::WithoutTapCost,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::AbilityActivatedMatching {
            player,
            source,
            required_cost,
        } => {
            let rel = lower_trigger_player_relation(*player)?;
            let kind = match required_cost {
                None => ActivatedAbilityKindFilter::Any,
                Some(mc) => {
                    let (mana, x_count, hybrids, snow) = super::cost::lower_v2_mana_cost(mc)?;
                    if x_count > 0
                        && mana.total() == RulesInteger::from(0)
                        && hybrids.is_empty()
                        && snow == 0
                    {
                        ActivatedAbilityKindFilter::HasXManaInCost
                    } else {
                        return Err(LoweringError::Unsupported(
                            "v2:trigger-ability-activated-matching",
                        ));
                    }
                }
            };
            let (filters, grouping) = match source {
                Some(subj) => lower_trigger_subject_list(subj, ctx)?,
                None => (vec![ObjectFilter::any()], TriggerGrouping::EachOccurrence),
            };
            let specs = filters
                .into_iter()
                .map(|source_filter| {
                    EngineTriggerSpec::new(EngineTriggerEvent::AbilityActivated {
                        player: rel,
                        source_filter,
                        kind,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::TriggeredAbilityCausedBy {
            cause,
            permanent_filter,
            self_ability_only,
        } => {
            let engine_cause = match cause {
                v2::TriggerCauseKind::Entering => {
                    spellwake_engine::program::TriggeredAbilityCause::Entering
                }
                v2::TriggerCauseKind::Attacking => {
                    spellwake_engine::program::TriggeredAbilityCause::Attacking
                }
                v2::TriggerCauseKind::TurningFaceUp => {
                    spellwake_engine::program::TriggeredAbilityCause::TurningFaceUp
                }
            };
            let engine_filter = lower_object_filter(permanent_filter, ctx)?;
            Ok((
                vec![EngineTriggerSpec::keyword(
                    spellwake_engine::program::TriggerKeywordEvent::TriggeredAbilityCausedBy {
                        cause: engine_cause,
                        permanent_filter: engine_filter,
                        self_ability_only: *self_ability_only,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::DamagePrevented { target } => {
            if let v2::SubjectRef::Player(player) = target {
                let rel = lower_trigger_player_relation(*player)?;
                Ok((
                    vec![EngineTriggerSpec::keyword(
                        spellwake_engine::program::TriggerKeywordEvent::DamagePrevented {
                            target: rel,
                        },
                    )],
                    TriggerGrouping::EachOccurrence,
                ))
            } else {
                Err(LoweringError::Unsupported("v2:trigger-damage-prevented"))
            }
        }
        v2::TriggerEvent::Destroys {
            source,
            target,
            batch,
        } => {
            if !*batch
                && source.any_spell
                && source.is_ability
                && matches!(
                    source.controller,
                    Some(ControllerRelation::Opponent | ControllerRelation::Opponents)
                )
            {
                let target_filter = lower_object_filter(target, ctx)?;
                ctx.trigger_has_object_subject = true;
                ctx.trigger_has_participant = true;
                Ok((
                    vec![EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                        subject: target_filter,
                        mode: DiesTriggerMode::DestroyedByOpponentSpellOrAbility,
                    })],
                    TriggerGrouping::EachOccurrence,
                ))
            } else {
                Err(LoweringError::Unsupported("v2:trigger-destroys"))
            }
        }
        v2::TriggerEvent::WouldBeDestroyed(_) => {
            Err(LoweringError::Unsupported("v2:trigger-would-be-destroyed"))
        }
        v2::TriggerEvent::RolledNaturalDie { player, value } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            Ok((
                vec![player_action_spec(
                    scope,
                    PlayerTriggerAction::RolledDie {
                        filter: Some(spellwake_engine::program::DieRollTriggerFilter::Exact(
                            u16::from(*value),
                        )),
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::MultiAttackTargetRelation { .. } => Err(LoweringError::Unsupported(
            "v2:trigger-multi-attack-target-relation",
        )),
        v2::TriggerEvent::PutStickerOn {
            player,
            kind,
            subject,
        } => {
            let player_rel = match player {
                v2::PlayerRef::You => PlayerRelation::Controller,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    PlayerRelation::Opponent
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    PlayerRelation::AnyParticipant
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:trigger-put-sticker-on",
                    ));
                }
            };
            let kind_filter = match kind {
                v2::StickerKind::Any => spellwake_engine::program::StickerKindFilter::Any,
                v2::StickerKind::Name => spellwake_engine::program::StickerKindFilter::Name,
                v2::StickerKind::Art => spellwake_engine::program::StickerKindFilter::Art,
                v2::StickerKind::Ability => spellwake_engine::program::StickerKindFilter::Ability,
                v2::StickerKind::PowerToughness => {
                    spellwake_engine::program::StickerKindFilter::PowerToughness
                }
            };
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let mut specs = Vec::with_capacity(filters.len());
            for f in filters {
                specs.push(EngineTriggerSpec::new(EngineTriggerEvent::PutSticker {
                    player: player_rel,
                    kind: kind_filter,
                    subject: f,
                }));
            }
            Ok((specs, grouping))
        }
        v2::TriggerEvent::VisitSubject { player, subject } => {
            if matches!(player, v2::PlayerRef::You) && matches!(subject, v2::SubjectRef::SelfObject)
            {
                Ok((
                    vec![EngineTriggerSpec::new(
                        EngineTriggerEvent::AttractionVisited,
                    )],
                    TriggerGrouping::EachOccurrence,
                ))
            } else if ctx.bindings.in_delayed_trigger
                && matches!(
                    subject,
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                )
            {
                let player_rel = match player {
                    v2::PlayerRef::You => PlayerRelation::Controller,
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        PlayerRelation::Opponent
                    }
                    v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                        PlayerRelation::AnyParticipant
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:stage4c:trigger-visit-subject",
                        ));
                    }
                };
                Ok((
                    vec![EngineTriggerSpec::new(EngineTriggerEvent::PlayerAction {
                        player: player_rel,
                        action: PlayerTriggerAction::VisitedAttraction,
                    })],
                    TriggerGrouping::EachOccurrence,
                ))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:trigger-visit-subject",
                ))
            }
        }
        v2::TriggerEvent::PermanentsOnBattlefield { filter, min_count } => {
            let threshold = match min_count {
                None => 1i32,
                Some(v2::CountSpec {
                    count: v2::ValueExpr::Const(n),
                    up_to: false,
                    any_number: false,
                }) if *n >= 1 => *n,
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:trigger-permanents-on-battlefield",
                    ));
                }
            };
            let ef = lower_object_filter(filter, ctx)?;
            let cond = ResolutionCondition {
                left: EngineValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(ef),
                    controller_scope: None,
                },
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::Literal(RulesInteger::from(i64::from(threshold))),
            };
            if !cond.is_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:trigger-permanents-on-battlefield",
                ));
            }
            Ok((
                vec![EngineTriggerSpec::state_threshold(
                    StateThresholdKind::Eval(Box::new(cond)),
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::SubjectAndOthersAttackRelation {
            subject,
            filter,
            min_others,
            same_target,
        } => {
            let (subjects, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let other_obj = super::filter::lower_object_filter(filter, ctx)?;
            let Some(other_filter) =
                spellwake_engine::program::SpellTargetObjectFilter::try_from_object_filter(
                    other_obj,
                )
            else {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:trigger-subject-and-others-attack-relation",
                ));
            };
            let min_others = *min_others;
            let specs = subjects
                .into_iter()
                .map(|subj| {
                    EngineTriggerSpec::new(EngineTriggerEvent::Attacks {
                        subject: subj,
                        mode: AttackTriggerMode::WithOthersTargetRelation {
                            min_others,
                            same_target: *same_target,
                            other_filter,
                        },
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::PayOptionalCostTimes { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:trigger-pay-optional-cost-times",
        )),
        v2::TriggerEvent::CardDrawnThisWay => Err(LoweringError::Unsupported(
            "v2:stage4c:trigger-card-drawn-this-way",
        )),
        v2::TriggerEvent::CreatureFoughtThisWayDiesThisTurn => Ok((
            vec![EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                subject: ObjectFilter::creature(),
                mode: DiesTriggerMode::Permanent,
            })],
            TriggerGrouping::EachOccurrence,
        )),
        v2::TriggerEvent::CreatureDealtDamageByDiesThisTurn { source } => {
            let mode = match source {
                v2::SubjectRef::SelfObject => DiesTriggerMode::DamagedBySource,
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EquippedCreature | v2::AnaphoraRef::EnchantedCreature,
                ) => DiesTriggerMode::DamagedByAttachedHost,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:trigger-creature-dealt-damage-by-dies-this-turn",
                    ));
                }
            };
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                    subject: ObjectFilter::creature(),
                    mode,
                })],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PlayerCastsFirstSpellOfGame(player_ref) => {
            let caster = lower_trigger_player_scope(
                *player_ref,
                ctx.source_is_aura || ctx.source_is_equipment,
            )?;
            let mut filter = SpellFilter::any();
            filter.special = spellwake_engine::program::SpellSpecialFilter::FirstSpellOfGame;
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::SpellCast {
                    caster,
                    filter,
                    self_cast: false,
                    include_copy: false,
                    min_mana_value: None,
                })],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::NextSpellCastTargetingSingleOpponent { player, filter } => {
            let caster =
                lower_trigger_player_scope(*player, ctx.source_is_aura || ctx.source_is_equipment)?;
            let mut spell_filter = super::filter::lower_spell_filter(filter, ctx)?;
            let opp_perm = spellwake_engine::program::SpellTargetObjectFilter {
                controller: ControllerFilter::Opponent,
                ..Default::default()
            };
            spell_filter.target_shape =
                spellwake_engine::program::SpellTargetShape::TargetingPlayerOrObject {
                    player: spellwake_engine::program::PlayerRelation::Opponent,
                    object: opp_perm,
                    single_target_only: true,
                };
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::SpellCast {
                    caster,
                    filter: spell_filter,
                    self_cast: false,
                    include_copy: false,
                    min_mana_value: None,
                })],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::EquipmentAttachedThisWay { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:trigger-equipment-attached-this-way",
        )),
        v2::TriggerEvent::ObjectPutIntoZoneThisWay { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:trigger-object-put-into-zone-this-way",
        )),
        v2::TriggerEvent::SubjectPutIntoZoneThisTurn { subject, dest } => {
            lower_zone_change_trigger(
                None,
                None,
                Some(*dest),
                subject,
                false,
                None,
                extracted,
                ctx,
            )
        }
        v2::TriggerEvent::DieRolledValue { value, sides } => {
            if *value == 0 || sides.is_some_and(|s| s == 0) {
                return Err(LoweringError::Unsupported("v2:trigger:die-rolled-value"));
            }
            let filter = match sides {
                Some(s) => spellwake_engine::program::DieRollTriggerFilter::ExactWithSides {
                    value: u16::from(*value),
                    sides: u16::from(*s),
                },
                None => spellwake_engine::program::DieRollTriggerFilter::Exact(u16::from(*value)),
            };
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::PlayerAction {
                    player: PlayerRelation::AnyParticipant,
                    action: PlayerTriggerAction::RolledDie {
                        filter: Some(filter),
                    },
                })],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::ActivateAbilityWithTap {
            player,
            subject,
            non_mana_only,
        } => {
            let rel = lower_trigger_player_relation(*player)?;
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let specs = filters
                .into_iter()
                .map(|source_filter| {
                    EngineTriggerSpec::new(EngineTriggerEvent::AbilityActivated {
                        player: rel,
                        source_filter,
                        kind: ActivatedAbilityKindFilter::WithTapCost {
                            non_mana_only: *non_mana_only,
                        },
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::TriggerEvent::AttackInBand { filter, min_count } => {
            let min = u8::try_from(*min_count)
                .ok()
                .filter(|&n| n >= 2)
                .ok_or(LoweringError::Unsupported("v2:trigger:attack-in-band-min"))?;
            let subject = lower_object_filter(filter, ctx)?;
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::Attacks {
                    subject,
                    mode: AttackTriggerMode::Band { min_count: min },
                })],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PermanentsShareStartingLetter { min_count, filter } => {
            if *min_count < 2 {
                return Err(LoweringError::Unsupported(
                    "v2:trigger:shared-starting-letter-min",
                ));
            }
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::StateThreshold(
                    StateThresholdKind::SharedStartingLetter {
                        min_count: *min_count,
                        filter: Box::new(obj_filter),
                    },
                ))],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PlayerTapsPermanent { player, filter } => {
            let rel = lower_trigger_player_relation(*player)?;
            let subject = lower_object_filter(filter, ctx)?;
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::StatusChanged {
                    subject,
                    kind: StatusTriggerKind::PlayerTaps(rel),
                })],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PlayerAugmentsEnchantsOrMutates { player, filter } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            let ef = lower_object_filter(filter, ctx)?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::PlayerAugmentsEnchantsOrMutates {
                        player: scope,
                        filter: ef,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::ThatManaIsSpent => Ok((
            vec![EngineTriggerSpec::new(EngineTriggerEvent::ThatManaIsSpent)],
            TriggerGrouping::EachOccurrence,
        )),
        v2::TriggerEvent::PlayerPaysTax { payer, source } => {
            let scope = lower_trigger_player_scope(*payer, is_attachment)?;
            let ef = lower_object_filter(source, ctx)?;
            Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::PlayerPaysTax {
                    payer: scope,
                    source: Box::new(ef),
                })],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::SpellCausesCardAdvantage { spell_filter } => {
            let ef = lower_object_filter(spell_filter, ctx)?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::SpellCausesCardAdvantage {
                        spell_filter: Box::new(ef),
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::AmbiguitySpellPlayed => Ok((
            vec![EngineTriggerSpec::new(
                EngineTriggerEvent::AmbiguitySpellPlayed,
            )],
            TriggerGrouping::EachOccurrence,
        )),
        v2::TriggerEvent::PutHatStickerOn { subject } => {
            let ef = match subject {
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                    lower_object_filter(f, ctx)?
                }
                v2::SubjectRef::SelfObject => ObjectFilter::self_object(),
                _ => ObjectFilter::any(),
            };
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::PutHatStickerOn { subject: ef },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::CounterMovesFromPosition {
            counter_type,
            position,
        } => Ok((
            vec![EngineTriggerSpec::new(
                EngineTriggerEvent::CounterTrackMoved {
                    counter_type: counter_type.clone().into_boxed_str(),
                    from_position: Some(position.clone().into_boxed_str()),
                    to_position: None,
                    player: None,
                },
            )],
            TriggerGrouping::EachOccurrence,
        )),
        v2::TriggerEvent::PlayerCounterHitsPosition {
            player,
            counter_type,
            position,
        } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::CounterTrackMoved {
                        counter_type: counter_type.clone().into_boxed_str(),
                        from_position: None,
                        to_position: Some(position.clone().into_boxed_str()),
                        player: Some(scope),
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::CompleteChecklistObjective { player } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ChecklistObjectiveCompleted { player: scope },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PlayerGuessesNotedWordOrAllLetters => Ok((
            vec![EngineTriggerSpec::new(EngineTriggerEvent::NotedWordGuessed)],
            TriggerGrouping::EachOccurrence,
        )),
        v2::TriggerEvent::DrawsSpecificCard { player, .. } => {
            let scope = lower_trigger_player_scope(*player, is_attachment)?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::DrawsSpecificCard { player: scope },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PlayerSpeaks { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let any_player = !matches!(player, v2::PlayerRef::You);
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ManualTabletopClaim {
                        prompt: "Player spoke matching trigger condition".into(),
                        any_player_can_trigger: any_player,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PhysicalTouch {
            actor,
            body_part,
            negated,
            ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let any_player = !matches!(actor, v2::PlayerRef::You);
            let verb = if *negated {
                "stopped touching"
            } else {
                "touched"
            };
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ManualTabletopClaim {
                        prompt: format!("Physical touch ({body_part:?} {verb})").into_boxed_str(),
                        any_player_can_trigger: any_player,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PhysicalBalanceLost { subject } => {
            ctx.require_tabletop_honor_system()?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ManualTabletopClaim {
                        prompt: format!("Physical balance lost ({subject:?})").into_boxed_str(),
                        any_player_can_trigger: true,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PhysicalPostureBroken { action, .. } => {
            ctx.require_tabletop_honor_system()?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ManualTabletopClaim {
                        prompt: format!("Physical posture broken ({action:?})").into_boxed_str(),
                        any_player_can_trigger: true,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::ReadsSource { .. } => {
            ctx.require_tabletop_honor_system()?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ManualTabletopClaim {
                        prompt: "A player read this permanent".into(),
                        any_player_can_trigger: true,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::ChosenBodyPartPositionLost { part, position } => {
            ctx.require_tabletop_honor_system()?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ManualTabletopClaim {
                        prompt: format!("Chosen {part:?} left required position ({position:?})")
                            .into_boxed_str(),
                        any_player_can_trigger: true,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::CastSpellWithoutPermission { .. } => {
            ctx.require_tabletop_honor_system()?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ManualTabletopClaim {
                        prompt: "A player cast a spell without asking your permission".into(),
                        any_player_can_trigger: true,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::TriggerEvent::PermissionRefusedForSpell { .. } => {
            ctx.require_tabletop_honor_system()?;
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::ManualTabletopClaim {
                        prompt: "A player asked permission to cast a spell and you refused".into(),
                        any_player_can_trigger: true,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_zone_change_trigger(
    from: Option<v2::ZoneKind>,
    exclude_from: Option<v2::ZoneKind>,
    to: Option<v2::ZoneKind>,
    subject: &v2::SubjectRef,
    by_controller_spell_or_ability: bool,
    entered_tapped: Option<bool>,
    extracted: &ExtractedTriggerHeaderConds,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    if by_controller_spell_or_ability && to != Some(v2::ZoneKind::Exile) {
        return Err(LoweringError::Unsupported(
            "v2:trigger-zone-change-by-controller-cause",
        ));
    }
    let leaves_without_dying = extracted.leaves_without_dying;
    let had_counters = extracted.dies_or_leaves_had_counters;
    if !leaves_without_dying
        && !had_counters
        && extracted.entry_origin.is_none()
        && from.is_none()
        && exclude_from.is_none()
        && to == Some(v2::ZoneKind::Stack)
    {
        let is_plain_stack_filter = |f: &v2::ObjectFilter| -> Option<(bool, bool)> {
            let bare = v2::ObjectFilter {
                any_spell: f.any_spell,
                is_ability: f.is_ability,
                ..Default::default()
            };
            ((f.any_spell || f.is_ability) && *f == bare).then_some((f.any_spell, f.is_ability))
        };
        let stack_kinds = match subject {
            v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                is_plain_stack_filter(f)
            }
            v2::SubjectRef::Compound(parts) if !parts.is_empty() => {
                let mut spells = false;
                let mut abilities = false;
                let mut all_ok = true;
                for part in parts {
                    if let v2::SubjectRef::Group(f)
                    | v2::SubjectRef::Each(f)
                    | v2::SubjectRef::All(f) = part
                        && let Some((s, a)) = is_plain_stack_filter(f)
                    {
                        spells |= s;
                        abilities |= a;
                    } else {
                        all_ok = false;
                        break;
                    }
                }
                (all_ok && (spells || abilities)).then_some((spells, abilities))
            }
            _ => None,
        };
        if let Some((include_spells, include_abilities)) = stack_kinds {
            return Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::PutOnStack {
                    include_spells,
                    include_abilities,
                    single_target_only: false,
                })],
                TriggerGrouping::EachOccurrence,
            ));
        }
    }
    let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
    let is_self_only = matches!(subject, v2::SubjectRef::SelfObject);
    let subject_owner_rel = infer_subject_owner_relation(subject);

    let exclude_supported = from.is_none()
        && ((exclude_from == Some(v2::ZoneKind::Battlefield)
            && matches!(
                to,
                Some(v2::ZoneKind::Graveyard | v2::ZoneKind::Battlefield | v2::ZoneKind::Exile)
            ))
            || (exclude_from == Some(v2::ZoneKind::Hand) && to == Some(v2::ZoneKind::Battlefield)));
    if exclude_from.is_some() && !exclude_supported {
        return Err(LoweringError::Unsupported(
            "v2:trigger-zone-change-exclude-from",
        ));
    }

    match (from, to) {
        (from_opt, Some(v2::ZoneKind::Battlefield)) => {
            let from_zone = match exclude_from {
                Some(v2::ZoneKind::Battlefield) => {
                    spellwake_engine::program::TriggerFromZone::NotBattlefield
                }
                Some(v2::ZoneKind::Hand) => spellwake_engine::program::TriggerFromZone::NotHand,
                _ => lower_trigger_from_zone(from_opt)?,
            };
            let cast_origin = match (infer_cast_entry_kind(subject)?, extracted.entry_origin) {
                (None, origin) => origin,
                (Some(_), Some(_)) => {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-cast-origin-conflict",
                    ));
                }
                (other, None) => other,
            };
            let specs = filters
                .into_iter()
                .map(|f| {
                    let f = match entered_tapped {
                        Some(true) => f.tapped(),
                        Some(false) => f.untapped(),
                        None => f,
                    };
                    EngineTriggerSpec::new(EngineTriggerEvent::Enters {
                        subject: f,
                        from_zone,
                        cast_origin,
                        attached_to_creature: false,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        (Some(v2::ZoneKind::Battlefield), None) => {
            let specs = filters
                .into_iter()
                .map(|f| {
                    let f = if had_counters {
                        f.with_flags(ObjectFilterFlags::WITH_ANY_COUNTER)
                    } else {
                        f
                    };
                    if leaves_without_dying {
                        EngineTriggerSpec::new(EngineTriggerEvent::LeavesBattlefieldWithoutDying {
                            subject: f,
                        })
                    } else {
                        EngineTriggerSpec::leaves_battlefield(f)
                    }
                })
                .collect();
            Ok((specs, grouping))
        }
        (Some(v2::ZoneKind::Battlefield), Some(v2::ZoneKind::Graveyard)) => {
            let specs = filters
                .into_iter()
                .map(|f| {
                    let f = if had_counters {
                        f.with_flags(ObjectFilterFlags::WITH_ANY_COUNTER)
                    } else {
                        f
                    };
                    EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                        subject: f,
                        mode: DiesTriggerMode::Permanent,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        (Some(v2::ZoneKind::Battlefield), Some(v2::ZoneKind::Hand)) => {
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::new(EngineTriggerEvent::ReturnedToHand {
                        subject: f,
                        from_zone: spellwake_engine::program::TriggerFromZone::Battlefield,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        (Some(v2::ZoneKind::Graveyard), Some(v2::ZoneKind::Hand)) => {
            let specs = filters
                .into_iter()
                .map(|f| {
                    let mut spec = EngineTriggerSpec::new(EngineTriggerEvent::ReturnedToHand {
                        subject: f,
                        from_zone: spellwake_engine::program::TriggerFromZone::Graveyard,
                    });
                    if is_self_only {
                        spec.zone = TriggerZone::Graveyard;
                    }
                    spec
                })
                .collect();
            Ok((specs, grouping))
        }
        (None, Some(v2::ZoneKind::Hand)) if subject_is_permanent_bounce(subject) => {
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::new(EngineTriggerEvent::ReturnedToHand {
                        subject: f,
                        from_zone: spellwake_engine::program::TriggerFromZone::Battlefield,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        (from_opt, Some(v2::ZoneKind::Exile)) => {
            let from_zone = if exclude_from == Some(v2::ZoneKind::Battlefield) {
                spellwake_engine::program::TriggerFromZone::NotBattlefield
            } else {
                lower_trigger_from_zone(from_opt)?
            };
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::new(EngineTriggerEvent::Exiled {
                        subject: f,
                        from_zone,
                        by_controller_spell_or_ability,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        (Some(v2::ZoneKind::Graveyard), None) => {
            let player = subject_owner_rel.unwrap_or(PlayerRelation::AnyParticipant);
            let effective_grouping =
                if grouping == TriggerGrouping::OneOrMoreTogether && subject_owner_rel.is_some() {
                    TriggerGrouping::OneOrMoreByPlayer
                } else {
                    grouping
                };
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::new(EngineTriggerEvent::LeavesGraveyard {
                        subject: f,
                        player,
                    })
                })
                .collect();
            Ok((specs, effective_grouping))
        }
        (Some(v2::ZoneKind::Hand), Some(v2::ZoneKind::Graveyard)) => {
            let player = subject_owner_rel.unwrap_or(PlayerRelation::AnyParticipant);
            let effective_grouping =
                if grouping == TriggerGrouping::OneOrMoreTogether && subject_owner_rel.is_some() {
                    TriggerGrouping::OneOrMoreByPlayer
                } else {
                    grouping
                };
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::player_action(
                        player,
                        PlayerTriggerAction::DiscardedMatching(f),
                    )
                })
                .collect();
            Ok((specs, effective_grouping))
        }
        (from_opt, Some(v2::ZoneKind::Graveyard)) => {
            let from_library = match from_opt {
                None => false,
                Some(v2::ZoneKind::Library) => true,
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-put-into-gy-from-zone",
                    ));
                }
            };
            let player = subject_owner_rel.unwrap_or(PlayerRelation::AnyParticipant);
            let effective_grouping =
                if grouping == TriggerGrouping::OneOrMoreTogether && subject_owner_rel.is_some() {
                    TriggerGrouping::OneOrMoreByPlayer
                } else {
                    grouping
                };
            let specs = filters
                .into_iter()
                .map(|f| {
                    let mut spec = EngineTriggerSpec::new(EngineTriggerEvent::PutIntoGraveyard {
                        subject: f,
                        player,
                        from_library,
                        own_turn_only: false,
                        exclude_battlefield: exclude_from == Some(v2::ZoneKind::Battlefield),
                    });
                    if is_self_only {
                        spec = spec.in_zone(TriggerZone::Any);
                    }
                    spec
                })
                .collect();
            Ok((specs, effective_grouping))
        }
        (None, Some(v2::ZoneKind::Library)) => {
            // CR 401.1 + CR 603.2c: Each player has their own library; "whenever one or more
            // cards are put into a library from anywhere" batches per library (one trigger for
            // each player's library that receives cards simultaneously).
            let effective_grouping = if grouping == TriggerGrouping::OneOrMoreTogether {
                TriggerGrouping::OneOrMoreByPlayer
            } else {
                grouping
            };
            let specs = filters
                .into_iter()
                .map(|f| EngineTriggerSpec::new(EngineTriggerEvent::PutIntoLibrary { subject: f }))
                .collect();
            Ok((specs, effective_grouping))
        }
        (None, Some(v2::ZoneKind::CommandZone)) => {
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                        subject: f,
                        mode: DiesTriggerMode::CommandZoneFromAnywhere,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        (Some(v2::ZoneKind::EnchantedZone), None) => {
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::new(EngineTriggerEvent::EnchantedZoneChanged {
                        enter: false,
                        leave: true,
                        subject: f,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        (None, Some(v2::ZoneKind::EnchantedZone)) => {
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::new(EngineTriggerEvent::EnchantedZoneChanged {
                        enter: true,
                        leave: false,
                        subject: f,
                    })
                })
                .collect();
            Ok((specs, grouping))
        }
        _ => Err(LoweringError::Unsupported("v2:trigger-zone-change")),
    }
}

fn lower_dies_trigger(
    subject: &v2::SubjectRef,
    damaged_by_attached_host: bool,
    had_counters: bool,
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    // Haunt spells ("When the creature this card haunts dies") compile as
    // `Dies { subject: Group(ObjectFilter { any_types: Creature, predicates: [AttachedTo(SelfObject)] }) }`
    // on a non-attachment card; route to `Dies { mode: HauntedCreature }` in exile (CR 702.55c).
    if !is_attachment
        && !damaged_by_attached_host
        && !had_counters
        && let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) = subject
        && matches!(
            f.predicates.as_slice(),
            [v2::FilterPredicate::AttachedTo(target)]
                if matches!(target.as_ref(), v2::SubjectRef::SelfObject)
        )
    {
        return Ok((
            vec![EngineTriggerSpec {
                event: Box::new(EngineTriggerEvent::Dies {
                    subject: ObjectFilter::permanent(),
                    mode: spellwake_engine::program::DiesTriggerMode::HauntedCreature,
                }),
                zone: TriggerZone::Exile,
                intervening_if: None,
                recheck_on_resolution: false,
            }],
            TriggerGrouping::EachOccurrence,
        ));
    }
    // Detect "Whenever a creature dealt damage by equipped/enchanted creature this turn dies".
    if damaged_by_attached_host
        && let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) = subject
        && f.flags.contains(v2::FilterFlags::DEALT_DAMAGE_THIS_TURN)
    {
        if had_counters {
            return Err(LoweringError::Unsupported(
                "v2:cond:subject:had-counters-on-it",
            ));
        }
        let mut stripped = f.as_ref().clone();
        stripped.flags.0 &= !v2::FilterFlags::DEALT_DAMAGE_THIS_TURN.0;
        let ef = lower_object_filter(&stripped, ctx)?;
        let grouping = TriggerGrouping::EachOccurrence;
        return Ok((
            vec![EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                subject: ef,
                mode: DiesTriggerMode::DamagedByAttachedHost,
            })],
            grouping,
        ));
    }

    // Detect "Whenever a creature dealt damage by ~ this turn dies".
    if let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) = subject
        && f.predicates
            .contains(&v2::FilterPredicate::DealtDamageBySelfThisTurn)
    {
        if had_counters {
            return Err(LoweringError::Unsupported(
                "v2:cond:subject:had-counters-on-it",
            ));
        }
        let mut stripped = f.as_ref().clone();
        stripped
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::DealtDamageBySelfThisTurn));
        let ef = lower_object_filter(&stripped, ctx)?;
        let grouping = TriggerGrouping::EachOccurrence;
        return Ok((
            vec![EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                subject: ef,
                mode: DiesTriggerMode::DamagedBySource,
            })],
            grouping,
        ));
    }

    let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
    let mode = if subject_is_creature_or_self(subject) {
        DiesTriggerMode::Creature
    } else {
        DiesTriggerMode::Permanent
    };
    let specs = filters
        .into_iter()
        .map(|f| {
            let f = if had_counters {
                f.with_flags(ObjectFilterFlags::WITH_ANY_COUNTER)
            } else {
                f
            };
            EngineTriggerSpec::new(EngineTriggerEvent::Dies { subject: f, mode })
        })
        .collect();
    Ok((specs, grouping))
}

fn lower_dealt_damage_trigger(
    subject: &v2::SubjectRef,
    combat_only: bool,
    source_filter: Option<&v2::ObjectFilter>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    if let v2::SubjectRef::Compound(parts) = subject {
        if parts.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:trigger-empty-compound-subject",
            ));
        }
        let mut out = Vec::new();
        let mut grouping = TriggerGrouping::EachOccurrence;
        for part in parts {
            let (mut sub_specs, sub_grouping) =
                lower_dealt_damage_trigger(part, combat_only, source_filter, ctx)?;
            grouping = merge_grouping(grouping, sub_grouping)?;
            out.append(&mut sub_specs);
        }
        return Ok((out, grouping));
    }
    if let v2::SubjectRef::Player(player) = subject {
        if *player == v2::PlayerRef::ChosenPlayer && !combat_only && source_filter.is_none() {
            return Ok((
                vec![EngineTriggerSpec::new(EngineTriggerEvent::DealtDamage {
                    subject: ObjectFilter::any(),
                    linked_player: true,
                })],
                TriggerGrouping::EachOccurrence,
            ));
        }
        let (recipient, recipient_cond) = match player {
            v2::PlayerRef::You => (DamageTriggerRecipient::Controller, None),
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                (DamageTriggerRecipient::Opponent, None)
            }
            v2::PlayerRef::EachOtherPlayer => (DamageTriggerRecipient::OtherPlayer, None),
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                (DamageTriggerRecipient::AnyPlayer, None)
            }
            v2::PlayerRef::EnchantedPlayer => (DamageTriggerRecipient::EnchantedPlayer, None),
            v2::PlayerRef::ActivePlayer => (
                DamageTriggerRecipient::AnyPlayer,
                Some(EngineConditionExpr::from_resolution(ResolutionCondition {
                    left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerIsActivePlayer(
                        ResolvingPlayer::UniqueRelatedPlayer,
                    )),
                    comparison: Comparison::GreaterOrEqual,
                    right: EngineValueExpr::literal(RulesInteger::from(1)),
                })),
            ),
            _ => {
                return Err(LoweringError::Unsupported("v2:trigger-subject-kind"));
            }
        };
        let (src_ef, grouping) = if let Some(src_flt) = source_filter {
            (
                lower_object_filter(src_flt, ctx)?,
                TriggerGrouping::OneOrMoreByPlayer,
            )
        } else {
            (ObjectFilter::any(), TriggerGrouping::EachOccurrence)
        };
        let mut spec = EngineTriggerSpec::deals_damage(src_ef, recipient, combat_only);
        if let Some(cond) = recipient_cond {
            spec = spec.only_if(cond);
        }
        return Ok((vec![spec], grouping));
    }
    if source_filter.is_some() {
        return Err(LoweringError::Unsupported(
            "v2:trigger-dealt-damage-source-filter",
        ));
    }
    if combat_only {
        if matches!(subject, v2::SubjectRef::SelfObject) {
            return Ok((
                vec![EngineTriggerSpec::deals_damage(
                    ObjectFilter::any(),
                    DamageTriggerRecipient::SelfObject,
                    true,
                )],
                TriggerGrouping::EachOccurrence,
            ));
        }
        if let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) = subject
            && f.zones.is_empty()
        {
            let ef = lower_object_filter(f, ctx)?;
            return Ok((
                vec![EngineTriggerSpec::deals_damage(
                    ObjectFilter::any(),
                    DamageTriggerRecipient::MatchingObject(ef),
                    true,
                )],
                TriggerGrouping::EachOccurrence,
            ));
        }
        return Err(LoweringError::Unsupported(
            "v2:trigger-dealt-combat-damage-non-self",
        ));
    }
    let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
    let specs = filters
        .into_iter()
        .map(|f| {
            EngineTriggerSpec::new(EngineTriggerEvent::DealtDamage {
                subject: f,
                linked_player: false,
            })
        })
        .collect();
    Ok((specs, grouping))
}

fn lower_keyword_kind_to_tag(kind: v2::KeywordKind) -> Option<KeywordTag> {
    match kind {
        v2::KeywordKind::Riot => Some(KeywordTag::Riot),
        v2::KeywordKind::ReadAhead => Some(KeywordTag::ReadAhead),
        v2::KeywordKind::Harmonize => Some(KeywordTag::Harmonize),
        v2::KeywordKind::Undaunted => Some(KeywordTag::Undaunted),
        v2::KeywordKind::Flashback => Some(KeywordTag::Flashback),
        v2::KeywordKind::Cascade => Some(KeywordTag::Cascade),
        v2::KeywordKind::Affinity => Some(KeywordTag::Affinity),
        v2::KeywordKind::DoubleTeam => Some(KeywordTag::DoubleTeam),
        v2::KeywordKind::Intensity => Some(KeywordTag::Intensity),
        v2::KeywordKind::Dredge => Some(KeywordTag::Dredge),
        v2::KeywordKind::Exalted => Some(KeywordTag::Exalted),
        v2::KeywordKind::Persist => Some(KeywordTag::Persist),
        v2::KeywordKind::Undying => Some(KeywordTag::Undying),
        v2::KeywordKind::Prowess => Some(KeywordTag::Prowess),
        v2::KeywordKind::LivingWeapon => Some(KeywordTag::LivingWeapon),
        v2::KeywordKind::Myriad => Some(KeywordTag::Myriad),
        v2::KeywordKind::Melee => Some(KeywordTag::Melee),
        v2::KeywordKind::Flanking => Some(KeywordTag::Flanking),
        v2::KeywordKind::Annihilator => Some(KeywordTag::Annihilator),
        v2::KeywordKind::Toxic => Some(KeywordTag::Toxic),
        v2::KeywordKind::Poisonous => Some(KeywordTag::Poisonous),
        v2::KeywordKind::Ward => Some(KeywordTag::Ward),
        v2::KeywordKind::Exploit => Some(KeywordTag::Exploit),
        v2::KeywordKind::Encore => Some(KeywordTag::Encore),
        v2::KeywordKind::Unearth => Some(KeywordTag::Unearth),
        v2::KeywordKind::Ninjutsu => Some(KeywordTag::Ninjutsu),
        v2::KeywordKind::Cycling => Some(KeywordTag::Cycling),
        v2::KeywordKind::Suspend => Some(KeywordTag::Suspend),
        v2::KeywordKind::Convoke => Some(KeywordTag::Convoke),
        v2::KeywordKind::Delve => Some(KeywordTag::Delve),
        v2::KeywordKind::Improvise => Some(KeywordTag::Improvise),
        v2::KeywordKind::Rebound => Some(KeywordTag::Rebound),
        v2::KeywordKind::Storm => Some(KeywordTag::Storm),
        v2::KeywordKind::Escape => Some(KeywordTag::Escape),
        v2::KeywordKind::Blitz => Some(KeywordTag::Blitz),
        v2::KeywordKind::Dash => Some(KeywordTag::Dash),
        v2::KeywordKind::Prowl => Some(KeywordTag::Prowl),
        v2::KeywordKind::Freerunning => Some(KeywordTag::Freerunning),
        v2::KeywordKind::Conspire => Some(KeywordTag::Conspire),
        v2::KeywordKind::Demonstrate => Some(KeywordTag::Demonstrate),
        v2::KeywordKind::Casualty => Some(KeywordTag::Casualty),
        v2::KeywordKind::Kicker => Some(KeywordTag::Kicker),
        v2::KeywordKind::Emerge => Some(KeywordTag::Emerge),
        v2::KeywordKind::Warp => Some(KeywordTag::Warp),
        v2::KeywordKind::Extort => Some(KeywordTag::Extort),
        v2::KeywordKind::Evolve => Some(KeywordTag::Evolve),
        v2::KeywordKind::Mentor => Some(KeywordTag::Mentor),
        v2::KeywordKind::Enlist => Some(KeywordTag::Enlist),
        v2::KeywordKind::Outlast => Some(KeywordTag::Outlast),
        v2::KeywordKind::Modular => Some(KeywordTag::Modular),
        v2::KeywordKind::Vanishing => Some(KeywordTag::Vanishing),
        v2::KeywordKind::Tribute => Some(KeywordTag::Tribute),
        v2::KeywordKind::Unleash => Some(KeywordTag::Unleash),
        v2::KeywordKind::Crew => Some(KeywordTag::Crew),
        v2::KeywordKind::Saddle => Some(KeywordTag::Saddle),
        v2::KeywordKind::Equip => Some(KeywordTag::Equip),
        v2::KeywordKind::Morph => Some(KeywordTag::Morph),
        v2::KeywordKind::Disguise => Some(KeywordTag::Disguise),
        v2::KeywordKind::Foretell => Some(KeywordTag::Foretell),
        v2::KeywordKind::Plot => Some(KeywordTag::Plot),
        v2::KeywordKind::Craft => Some(KeywordTag::Craft),
        v2::KeywordKind::Banding => Some(KeywordTag::Banding),
        v2::KeywordKind::Haunt => Some(KeywordTag::Haunt),
        v2::KeywordKind::Cleave => Some(KeywordTag::Cleave),
        v2::KeywordKind::Mutate => Some(KeywordTag::Mutate),
        v2::KeywordKind::Buyback => Some(KeywordTag::Buyback),
        v2::KeywordKind::Madness => Some(KeywordTag::Madness),
        v2::KeywordKind::Bestow => Some(KeywordTag::Bestow),
        v2::KeywordKind::Transmute => Some(KeywordTag::Transmute),
        v2::KeywordKind::CumulativeUpkeep => Some(KeywordTag::CumulativeUpkeep),
        v2::KeywordKind::Echo => Some(KeywordTag::Echo),
        v2::KeywordKind::Compleated => Some(KeywordTag::Compleated),
        _ => None,
    }
}

fn apply_spell_cast_keywords(
    mut sf: SpellFilter,
    keywords: &[v2::KeywordKind],
) -> LowerResult<SpellFilter> {
    if keywords.is_empty() {
        return Ok(sf);
    }
    if sf.special != SpellSpecialFilter::None {
        return Err(LoweringError::Unsupported(
            "v2:spell-filter:special-with-keyword",
        ));
    }
    for &kw in keywords {
        if let Some(flag) = lower_keyword_kind_to_filter_flag(kw) {
            sf.object = sf.object.with_flags(flag);
        } else if let Ok(ab) = lower_keyword_kind_plain(kw) {
            let apply_clause = |mut clause: ObjectClause| -> LowerResult<ObjectClause> {
                if let Some(existing) = clause.keyword
                    && existing != ab
                {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-required-keywords",
                    ));
                }
                clause.keyword = Some(ab);
                Ok(clause)
            };
            sf.object = sf.object.try_map_clauses(apply_clause)?;
        } else if let Some(tag) = lower_keyword_kind_to_tag(kw) {
            let apply_clause = |mut clause: ObjectClause| -> LowerResult<ObjectClause> {
                if let Some(existing) = clause.required_keyword_tag
                    && existing != tag
                {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-required-keywords",
                    ));
                }
                clause.required_keyword_tag = Some(tag);
                Ok(clause)
            };
            sf.object = sf.object.try_map_clauses(apply_clause)?;
        } else {
            let _ = lower_keyword_kind_plain(kw)?;
        }
    }
    Ok(sf)
}

fn lower_spell_cast_any_of_filter(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(
    SpellFilter,
    Option<spellwake_engine::toolbox::ConditionExpr>,
)> {
    let any_of_indices: Vec<usize> = filter
        .predicates
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            matches!(p, v2::FilterPredicate::AnyOf(subs) if subs.len() >= 3).then_some(i)
        })
        .collect();
    let [idx] = any_of_indices.as_slice() else {
        return Err(LoweringError::Unsupported("v2:filter:pred:any-of-arity"));
    };
    let v2::FilterPredicate::AnyOf(subs) = &filter.predicates[*idx] else {
        return Err(LoweringError::Unsupported("v2:filter:pred:any-of-arity"));
    };
    let mut base = filter.clone();
    base.predicates.remove(*idx);
    let sf = lower_spell_filter(&base, ctx)?;
    let mut combined: Option<spellwake_engine::toolbox::ConditionExpr> = None;
    for sub in subs {
        let sub_ef = lower_object_filter(sub, ctx)?;
        let rc = ResolutionCondition {
            left: EngineValueExpr::object_matches(MatchObjectRef::TriggerSubject, sub_ef),
            comparison: Comparison::GreaterOrEqual,
            right: EngineValueExpr::literal(RulesInteger::from(1)),
        };
        if !rc.is_trigger_world_evaluable() {
            return Err(LoweringError::Unsupported("v2:filter:pred:any-of-arity"));
        }
        let arm = spellwake_engine::toolbox::ConditionExpr::from_resolution(rc);
        combined = Some(match combined {
            None => arm,
            Some(prev) => spellwake_engine::toolbox::ConditionExpr::or(prev, arm),
        });
    }
    Ok((sf, combined))
}

fn lower_spell_cast_event(
    caster: v2::PlayerRef,
    spell: Option<&v2::ObjectFilter>,
    from_outside_hand: bool,
    include_copy: bool,
    extra_keywords: &[v2::KeywordKind],
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineTriggerSpec> {
    let scope =
        if caster == v2::PlayerRef::ThatPlayer && ctx.bindings.in_bound_player_delayed_trigger {
            TriggerPlayerScope::Specific(None)
        } else {
            lower_trigger_player_scope(caster, is_attachment)?
        };
    if spell.is_none() && caster == v2::PlayerRef::You {
        let mut sf = SpellFilter::any();
        if from_outside_hand {
            sf = sf.not_from_owners_hand();
        }
        sf = apply_spell_cast_keywords(sf, extra_keywords)?;
        return Ok(EngineTriggerSpec::new(EngineTriggerEvent::SpellCast {
            caster: TriggerPlayerScope::Relation(PlayerRelation::Controller),
            filter: sf,
            self_cast: true,
            include_copy,
            min_mana_value: None,
        })
        .in_zone(TriggerZone::Stack));
    }
    let (mut sf, any_of_cond) = match spell {
        Some(f) => {
            let simplified = simplify_any_of_predicates(f);
            match lower_spell_filter(&simplified, ctx) {
                Ok(sf) => (sf, None),
                Err(LoweringError::Unsupported("v2:filter:pred:any-of-arity")) => {
                    lower_spell_cast_any_of_filter(&simplified, ctx)?
                }
                Err(err) => return Err(err),
            }
        }
        None => (SpellFilter::any(), None),
    };
    if from_outside_hand {
        sf = sf.not_from_owners_hand();
    }
    sf = apply_spell_cast_keywords(sf, extra_keywords)?;
    let mut spec = EngineTriggerSpec::new(EngineTriggerEvent::SpellCast {
        caster: scope,
        filter: sf,
        self_cast: false,
        include_copy,
        min_mana_value: None,
    });
    if let Some(cond) = any_of_cond {
        spec.intervening_if = Some(cond);
    }
    Ok(spec)
}

fn lower_attacks_trigger(
    subject: Option<&v2::SubjectRef>,
    player: Option<v2::PlayerRef>,
    or_planeswalker: bool,
    attacking_alone: bool,
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    match (subject, player) {
        // "Whenever you attack" / "Whenever an opponent attacks"
        (None, Some(attacker_player)) => {
            if or_planeswalker {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-attacks-player-or-planeswalker",
                ));
            }
            let ef = apply_player_controller_to_filter(ObjectFilter::creature(), attacker_player)?;
            let mode = if attacking_alone {
                AttackTriggerMode::Alone
            } else {
                AttackTriggerMode::GroupAtLeast(1)
            };
            let grouping = if attacking_alone {
                TriggerGrouping::EachOccurrence
            } else {
                TriggerGrouping::OneOrMoreByPlayer
            };
            Ok((vec![EngineTriggerSpec::attacks(ef, mode)], grouping))
        }
        // "Whenever you attack a player" / "Whenever a player attacks one of your opponents"
        (Some(v2::SubjectRef::Player(defender)), Some(attacker)) => {
            if attacking_alone {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-attacks-alone-with-defender",
                ));
            }
            let effective_attacker = if attacker == v2::PlayerRef::ThatPlayer && is_attachment {
                v2::PlayerRef::EnchantedPlayer
            } else {
                attacker
            };
            let ef =
                apply_player_controller_to_filter(ObjectFilter::creature(), effective_attacker)?;
            let mode = if or_planeswalker {
                match defender {
                    v2::PlayerRef::You => AttackTriggerMode::AtControllerOrPlaneswalker,
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        AttackTriggerMode::AtOpponentOrPlaneswalker
                    }
                    v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer
                        if attacker == v2::PlayerRef::You =>
                    {
                        AttackTriggerMode::AtOpponentOrPlaneswalker
                    }
                    v2::PlayerRef::EnchantedPlayer => {
                        AttackTriggerMode::AtEnchantedPlayerOrPlaneswalker
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:trigger-attacks-or-planeswalker-defender",
                        ));
                    }
                }
            } else {
                match defender {
                    v2::PlayerRef::You => AttackTriggerMode::AtController,
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        AttackTriggerMode::AtOpponent
                    }
                    v2::PlayerRef::EachOtherPlayer => AttackTriggerMode::AtOtherPlayer,
                    v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                        AttackTriggerMode::AtPlayer
                    }
                    v2::PlayerRef::EnchantedPlayer => AttackTriggerMode::AtEnchantedPlayer,
                    v2::PlayerRef::Monarch => AttackTriggerMode::AtMonarch,
                    v2::PlayerRef::HighestLifePlayer => AttackTriggerMode::HighestLifeDefender,
                    _ => {
                        return Err(LoweringError::Unsupported("v2:trigger-attacks-defender"));
                    }
                }
            };
            let grouping = TriggerGrouping::OneOrMoreByPlayer;
            Ok((vec![EngineTriggerSpec::attacks(ef, mode)], grouping))
        }
        (None, None) => Err(LoweringError::Unsupported("v2:trigger-attacks-unbounded")),
        (Some(subj), defender_opt) => {
            let (filters, base_grouping) = lower_trigger_subject_list(subj, ctx)?;
            let subj_controlled_by_you = matches!(
                subj,
                v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                    if f.controller == Some(ControllerRelation::You)
            );
            let mode = if attacking_alone {
                if or_planeswalker {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-attacks-alone-with-defender",
                    ));
                }
                match defender_opt {
                    None => AttackTriggerMode::Alone,
                    Some(v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer)
                        if subj_controlled_by_you =>
                    {
                        AttackTriggerMode::AloneAtPlayer
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:trigger-attacks-alone-with-defender",
                        ));
                    }
                }
            } else if or_planeswalker {
                match defender_opt {
                    Some(v2::PlayerRef::You) => AttackTriggerMode::AtControllerOrPlaneswalker,
                    Some(v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent) => {
                        AttackTriggerMode::AtOpponentOrPlaneswalker
                    }
                    Some(v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer)
                        if subj_controlled_by_you =>
                    {
                        AttackTriggerMode::AtOpponentOrPlaneswalker
                    }
                    Some(v2::PlayerRef::EnchantedPlayer) => {
                        AttackTriggerMode::AtEnchantedPlayerOrPlaneswalker
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:trigger-attacks-or-planeswalker-defender",
                        ));
                    }
                }
            } else {
                match defender_opt {
                    None => match base_grouping {
                        TriggerGrouping::OneOrMoreTogether => AttackTriggerMode::GroupAtLeast(1),
                        _ => AttackTriggerMode::Individual {
                            capture_defender: true,
                        },
                    },
                    Some(v2::PlayerRef::You) => match base_grouping {
                        TriggerGrouping::OneOrMoreTogether => {
                            AttackTriggerMode::GroupAtLeastAtController(1)
                        }
                        _ => AttackTriggerMode::AtController,
                    },
                    Some(v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent) => {
                        AttackTriggerMode::AtOpponent
                    }
                    Some(v2::PlayerRef::EachOtherPlayer) => AttackTriggerMode::AtOtherPlayer,
                    Some(v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer) => {
                        match base_grouping {
                            TriggerGrouping::OneOrMoreTogether => {
                                AttackTriggerMode::GroupAtLeastAtPlayer(1)
                            }
                            _ => AttackTriggerMode::AtPlayer,
                        }
                    }
                    Some(v2::PlayerRef::EnchantedPlayer) => AttackTriggerMode::AtEnchantedPlayer,
                    Some(v2::PlayerRef::Monarch) => AttackTriggerMode::AtMonarch,
                    Some(v2::PlayerRef::HighestLifePlayer) => {
                        AttackTriggerMode::HighestLifeDefender
                    }
                    Some(_) => {
                        return Err(LoweringError::Unsupported("v2:trigger-attacks-defender"));
                    }
                }
            };
            let grouping = if base_grouping == TriggerGrouping::OneOrMoreTogether
                && matches!(
                    mode,
                    AttackTriggerMode::GroupAtLeast(_)
                        | AttackTriggerMode::GroupAtLeastAtPlayer(_)
                        | AttackTriggerMode::GroupAtLeastAtController(_)
                        | AttackTriggerMode::AtController
                        | AttackTriggerMode::AtOpponent
                        | AttackTriggerMode::AtOtherPlayer
                        | AttackTriggerMode::AtPlayer
                        | AttackTriggerMode::AtEnchantedPlayer
                        | AttackTriggerMode::AtMonarch
                        | AttackTriggerMode::AtInitiative
                        | AttackTriggerMode::AtControllerOrPlaneswalker
                        | AttackTriggerMode::AtOpponentOrPlaneswalker
                        | AttackTriggerMode::AtEnchantedPlayerOrPlaneswalker
                ) {
                TriggerGrouping::OneOrMoreByPlayer
            } else {
                base_grouping
            };
            let specs = filters
                .into_iter()
                .map(|f| EngineTriggerSpec::attacks(f, mode))
                .collect();
            Ok((specs, grouping))
        }
    }
}

fn lower_deals_damage_trigger(
    combat_only: bool,
    noncombat_only: bool,
    source: Option<&v2::SubjectRef>,
    target: Option<&v2::SubjectRef>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    let (sources, raw_grouping) = match source {
        None => (vec![ObjectFilter::any()], TriggerGrouping::EachOccurrence),
        Some(subj) => lower_trigger_subject_list(subj, ctx)?,
    };
    let (recipient, recipient_cond) = match target {
        None => (DamageTriggerRecipient::Any, None),
        Some(tgt) => match lower_damage_trigger_recipient(tgt, ctx.in_granted_ability) {
            Ok(rec) => (rec, None),
            Err(err) => {
                if combat_only
                    && !noncombat_only
                    && matches!(tgt, v2::SubjectRef::Player(v2::PlayerRef::DefendingPlayer))
                {
                    (DamageTriggerRecipient::AnyPlayer, None)
                } else if matches!(tgt, v2::SubjectRef::Player(v2::PlayerRef::ActivePlayer)) {
                    let rc = ResolutionCondition {
                        left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerIsActivePlayer(
                            ResolvingPlayer::UniqueRelatedPlayer,
                        )),
                        comparison: Comparison::GreaterOrEqual,
                        right: EngineValueExpr::literal(RulesInteger::from(1)),
                    };
                    (
                        DamageTriggerRecipient::AnyPlayer,
                        Some(EngineConditionExpr::from_resolution(rc)),
                    )
                } else if let v2::SubjectRef::All(f)
                | v2::SubjectRef::Each(f)
                | v2::SubjectRef::Group(f) = tgt
                    && f.zones.is_empty()
                {
                    let recipient_ef = lower_object_filter(f, ctx)?;
                    (DamageTriggerRecipient::MatchingObject(recipient_ef), None)
                } else if let v2::SubjectRef::Compound(parts) = tgt
                    && parts.len() == 2
                {
                    let ctrl_and_filter = match (&parts[0], &parts[1]) {
                        (
                            v2::SubjectRef::Player(v2::PlayerRef::You),
                            v2::SubjectRef::All(f)
                            | v2::SubjectRef::Each(f)
                            | v2::SubjectRef::Group(f),
                        )
                        | (
                            v2::SubjectRef::All(f)
                            | v2::SubjectRef::Each(f)
                            | v2::SubjectRef::Group(f),
                            v2::SubjectRef::Player(v2::PlayerRef::You),
                        ) => Some(f),
                        _ => None,
                    };
                    if let Some(f) = ctrl_and_filter {
                        let recipient_ef = lower_object_filter(f, ctx)?;
                        (
                            DamageTriggerRecipient::ControllerOrMatchingPermanent(recipient_ef),
                            None,
                        )
                    } else if let Ok(recs) = parts
                        .iter()
                        .map(|p| lower_damage_trigger_recipient(p, ctx.in_granted_ability))
                        .collect::<LowerResult<Vec<_>>>()
                    {
                        let mut specs = Vec::with_capacity(sources.len() * recs.len());
                        for src in sources {
                            for &rec in &recs {
                                let spec = if noncombat_only {
                                    EngineTriggerSpec::new(
                                        EngineTriggerEvent::DealsNoncombatDamage {
                                            source: src,
                                            recipient: rec,
                                        },
                                    )
                                } else {
                                    EngineTriggerSpec::deals_damage(src, rec, combat_only)
                                };
                                specs.push(spec);
                            }
                        }
                        return Ok((specs, raw_grouping));
                    } else {
                        return Err(err);
                    }
                } else {
                    return Err(err);
                }
            }
        },
    };
    let single_source_any_recipient = recipient == DamageTriggerRecipient::Any
        && matches!(
            source,
            Some(
                v2::SubjectRef::SelfObject
                    | v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::EnchantedCreature
                            | v2::AnaphoraRef::EquippedCreature
                            | v2::AnaphoraRef::EnchantedPermanent
                    )
            )
        );
    let recipient_is_one_or_more_group = matches!(
        target,
        Some(v2::SubjectRef::Player(
            v2::PlayerRef::EachOpponent | v2::PlayerRef::EachPlayer
        ))
    );
    let grouping = if raw_grouping == TriggerGrouping::OneOrMoreTogether
        && is_player_damage_recipient(recipient)
    {
        TriggerGrouping::OneOrMoreByPlayer
    } else if raw_grouping == TriggerGrouping::OneOrMoreTogether
        && !combat_only
        && recipient == DamageTriggerRecipient::Any
    {
        TriggerGrouping::EachOccurrence
    } else if raw_grouping == TriggerGrouping::EachOccurrence
        && (single_source_any_recipient || recipient_is_one_or_more_group)
    {
        // CR 603.2c: "Whenever [this creature / enchanted creature / equipped creature] deals
        // [combat] damage, ..." with no specific recipient, or "Whenever one or more
        // opponents/players are dealt [noncombat] damage, ...", triggers ONCE per simultaneous
        // damage event.
        TriggerGrouping::OneOrMoreTogether
    } else {
        raw_grouping
    };
    let specs = sources
        .into_iter()
        .map(|src| {
            let mut spec = if noncombat_only {
                EngineTriggerSpec::new(EngineTriggerEvent::DealsNoncombatDamage {
                    source: src,
                    recipient,
                })
            } else {
                EngineTriggerSpec::deals_damage(src, recipient, combat_only)
            };
            if let Some(cond) = recipient_cond.clone() {
                spec.intervening_if = Some(cond);
            }
            spec
        })
        .collect();
    Ok((specs, grouping))
}

fn lower_deals_excess_damage_trigger(
    combat_only: bool,
    noncombat_only: bool,
    source: Option<&v2::SubjectRef>,
    target: Option<&v2::SubjectRef>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    let combat_flag = match (combat_only, noncombat_only) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
        (true, true) => {
            return Err(LoweringError::Unsupported("v2:trigger-deals-excess-damage"));
        }
    };
    let (sources, raw_grouping) = match source {
        None => (vec![ObjectFilter::any()], TriggerGrouping::EachOccurrence),
        Some(subj) => lower_trigger_subject_list(subj, ctx)?,
    };
    let grouping = if raw_grouping == TriggerGrouping::EachOccurrence
        && source.is_none()
        && matches!(target, Some(v2::SubjectRef::Group(_)))
    {
        TriggerGrouping::OneOrMoreTogether
    } else {
        raw_grouping
    };
    let (recipient, recipient_cond) = match target {
        None => (DamageTriggerRecipient::Any, None),
        Some(tgt) => match lower_damage_trigger_recipient(tgt, ctx.in_granted_ability) {
            Ok(rec) if !is_player_damage_recipient(rec) => (rec, None),
            Ok(_) => {
                return Err(LoweringError::Unsupported("v2:trigger-deals-excess-damage"));
            }
            Err(_) => {
                if let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) =
                    tgt
                    && f.zones.is_empty()
                {
                    let recipient_ef = lower_object_filter(f, ctx)?;
                    let rc = ResolutionCondition {
                        left: EngineValueExpr::object_matches(
                            MatchObjectRef::TriggerSubject,
                            recipient_ef,
                        ),
                        comparison: Comparison::GreaterOrEqual,
                        right: EngineValueExpr::literal(RulesInteger::from(1)),
                    };
                    if !rc.is_trigger_world_evaluable() {
                        return Err(LoweringError::Unsupported("v2:trigger-deals-excess-damage"));
                    }
                    (
                        DamageTriggerRecipient::Any,
                        Some(spellwake_engine::toolbox::ConditionExpr::from_resolution(
                            rc,
                        )),
                    )
                } else {
                    return Err(LoweringError::Unsupported("v2:trigger-deals-excess-damage"));
                }
            }
        },
    };
    let specs = sources
        .into_iter()
        .map(|src| {
            let mut spec = EngineTriggerSpec::new(EngineTriggerEvent::DealsExcessDamage {
                source: src,
                recipient,
                combat_only: combat_flag,
            });
            if let Some(cond) = recipient_cond.clone() {
                spec.intervening_if = Some(cond);
            }
            spec
        })
        .collect();
    Ok((specs, grouping))
}

fn lower_damage_trigger_recipient(
    target: &v2::SubjectRef,
    in_granted_ability: bool,
) -> LowerResult<DamageTriggerRecipient> {
    match target {
        v2::SubjectRef::SelfObject => Ok(DamageTriggerRecipient::SelfObject),
        v2::SubjectRef::Player(p) => match p {
            v2::PlayerRef::You => Ok(DamageTriggerRecipient::Controller),
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                Ok(DamageTriggerRecipient::Opponent)
            }
            v2::PlayerRef::EachOtherPlayer => Ok(DamageTriggerRecipient::OtherPlayer),
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                Ok(DamageTriggerRecipient::AnyPlayer)
            }
            v2::PlayerRef::EnchantedPlayer => Ok(DamageTriggerRecipient::EnchantedPlayer),
            v2::PlayerRef::ChallengeDeck(
                v2::ChallengeDeckPlayer::Heroes | v2::ChallengeDeckPlayer::EachHero,
            ) => Ok(DamageTriggerRecipient::ChallengeHeroes),
            v2::PlayerRef::ChallengeDeck(_) => Ok(DamageTriggerRecipient::ChallengeDeck),
            v2::PlayerRef::ItsOwner => Ok(DamageTriggerRecipient::SourceOwner),
            v2::PlayerRef::ThatPlayer if in_granted_ability => {
                Ok(DamageTriggerRecipient::Grantor(None))
            }
            _ => Err(LoweringError::Unsupported(
                "v2:trigger-deals-damage-recipient-player",
            )),
        },
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
            if !is_simple_type_only_filter(f) {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-deals-damage-filtered-recipient",
                ));
            }
            let types = f.all_types.union(f.any_types);
            if types == AstCardTypeMask::CREATURE {
                Ok(DamageTriggerRecipient::Creature)
            } else if types == AstCardTypeMask::PLANESWALKER {
                Ok(DamageTriggerRecipient::Planeswalker)
            } else if types == AstCardTypeMask::BATTLE {
                Ok(DamageTriggerRecipient::Battle)
            } else if types == AstCardTypeMask::PLANESWALKER.union(AstCardTypeMask::BATTLE) {
                Ok(DamageTriggerRecipient::PlaneswalkerOrBattle)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:trigger-deals-damage-recipient-type",
                ))
            }
        }
        v2::SubjectRef::Compound(parts) => {
            if parts.len() == 2 {
                let is_any_perm = |s: &v2::SubjectRef| {
                    matches!(
                        s,
                        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
                            if f.any_permanent
                                && is_simple_type_only_filter(f)
                                && f.all_types.is_empty()
                                && f.any_types.is_empty()
                    )
                };
                let is_any_player = |s: &v2::SubjectRef| {
                    matches!(
                        s,
                        v2::SubjectRef::Player(
                            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer
                        )
                    )
                };
                if (is_any_perm(&parts[0]) && is_any_player(&parts[1]))
                    || (is_any_player(&parts[0]) && is_any_perm(&parts[1]))
                {
                    return Ok(DamageTriggerRecipient::Any);
                }
            }
            let mut has_any_player = false;
            let mut has_opponent = false;
            let mut has_controller = false;
            let mut has_pw = false;
            let mut has_battle = false;
            for part in parts {
                match lower_damage_trigger_recipient(part, in_granted_ability)? {
                    DamageTriggerRecipient::AnyPlayer => has_any_player = true,
                    DamageTriggerRecipient::Opponent => has_opponent = true,
                    DamageTriggerRecipient::Controller => has_controller = true,
                    DamageTriggerRecipient::Planeswalker => has_pw = true,
                    DamageTriggerRecipient::Battle => has_battle = true,
                    DamageTriggerRecipient::PlaneswalkerOrBattle => {
                        has_pw = true;
                        has_battle = true;
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:trigger-deals-damage-compound-recipient",
                        ));
                    }
                }
            }
            match (
                has_any_player,
                has_opponent,
                has_controller,
                has_pw,
                has_battle,
            ) {
                (true, false, false, true, false) => {
                    Ok(DamageTriggerRecipient::PlayerOrPlaneswalker)
                }
                (false, true, false, true, false) => {
                    Ok(DamageTriggerRecipient::OpponentOrPlaneswalker)
                }
                (false, false, true, true, false) => {
                    Ok(DamageTriggerRecipient::ControllerOrPlaneswalker)
                }
                (true, false, false, false, true) => Ok(DamageTriggerRecipient::PlayerOrBattle),
                (false, true, false, false, true) => Ok(DamageTriggerRecipient::OpponentOrBattle),
                (true, false, false, true, true) => {
                    Ok(DamageTriggerRecipient::PlayerPlaneswalkerOrBattle)
                }
                (false, false, false, true, true) => {
                    Ok(DamageTriggerRecipient::PlaneswalkerOrBattle)
                }
                _ => Err(LoweringError::Unsupported(
                    "v2:trigger-deals-damage-compound-recipient",
                )),
            }
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedPermanent
            | v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EquippedCreature,
        ) => Ok(DamageTriggerRecipient::AttachedPermanent),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent,
        ) => Ok(DamageTriggerRecipient::TargetOfSource),
        _ => Err(LoweringError::Unsupported(
            "v2:trigger-deals-damage-recipient",
        )),
    }
}

fn lower_counter_event_trigger(
    subject: &v2::SubjectRef,
    kind: &v2::CounterKind,
    event: v2::CounterTriggerKind,
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    if let v2::SubjectRef::Player(player) = subject
        && matches!(
            event,
            v2::CounterTriggerKind::Removed {
                while_exiled: false,
                ..
            }
        )
    {
        let scope = lower_trigger_player_scope(*player, is_attachment)?;
        let engine_kind = if matches!(kind, v2::CounterKind::Any) {
            None
        } else {
            let ek = lower_counter_kind(kind)?;
            if !ek.is_player_counter() {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-counter-event-nonpermanent",
                ));
            }
            Some(ek)
        };
        return Ok((
            vec![EngineTriggerSpec::new(
                EngineTriggerEvent::PlayerCountersChanged {
                    player: scope,
                    kind: engine_kind,
                    added: false,
                },
            )],
            TriggerGrouping::EachOccurrence,
        ));
    }
    let ek = lower_counter_kind(kind)?;
    if !ek.is_permanent() {
        return Err(LoweringError::Unsupported(
            "v2:trigger-counter-event-nonpermanent",
        ));
    }
    match event {
        v2::CounterTriggerKind::Removed {
            while_exiled,
            last_counter,
        } => {
            if while_exiled && !matches!(subject, v2::SubjectRef::SelfObject) {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-counter-removed-exiled",
                ));
            }
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let trigger_kind = if last_counter {
                EngineCounterTriggerKind::LastCounterRemoved(Some(ek))
            } else {
                EngineCounterTriggerKind::CounterChanged {
                    kind: Some(ek),
                    added: false,
                    by_controller_only: false,
                }
            };
            let specs = filters
                .into_iter()
                .map(|f| {
                    let spec = EngineTriggerSpec::counters_changed(f, trigger_kind);
                    if while_exiled {
                        spec.in_zone(TriggerZone::Exile)
                    } else {
                        spec
                    }
                })
                .collect();
            Ok((specs, grouping))
        }
        v2::CounterTriggerKind::Threshold { min_count } => {
            if matches!(subject, v2::SubjectRef::SelfObject) {
                let amount = min_count;
                Ok((
                    vec![EngineTriggerSpec::state_threshold(
                        StateThresholdKind::SourceCounters {
                            kind: ek,
                            comparison: Comparison::GreaterOrEqual,
                            amount,
                        },
                    )],
                    TriggerGrouping::EachOccurrence,
                ))
            } else if let Some(threshold) = u8::try_from(min_count).ok().filter(|&n| n > 0)
                && let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) =
                    subject
            {
                let engine_filter = lower_object_filter(f, ctx)?;
                ctx.trigger_has_object_subject = true;
                ctx.trigger_has_participant = true;
                Ok((
                    vec![EngineTriggerSpec::new(
                        EngineTriggerEvent::CountersChanged {
                            subject: engine_filter,
                            kind: EngineCounterTriggerKind::NthCounterPlaced {
                                kind: ek,
                                threshold,
                            },
                        },
                    )],
                    TriggerGrouping::EachOccurrence,
                ))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:trigger-counter-threshold-non-self",
                ))
            }
        }
        v2::CounterTriggerKind::HasNone => {
            if !matches!(subject, v2::SubjectRef::SelfObject) {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-counter-has-none-non-self",
                ));
            }
            Ok((
                vec![EngineTriggerSpec::state_threshold(
                    StateThresholdKind::SourceCounters {
                        kind: ek,
                        comparison: Comparison::Equal,
                        amount: 0,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::CounterTriggerKind::NthPut { nth } => {
            if nth == 0 {
                return Err(LoweringError::Unsupported("v2:trigger-counter-nth-put"));
            }
            let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
            let specs = filters
                .into_iter()
                .map(|f| {
                    EngineTriggerSpec::counters_changed(
                        f,
                        EngineCounterTriggerKind::NthCounterPlaced {
                            kind: ek,
                            threshold: nth,
                        },
                    )
                })
                .collect();
            Ok((specs, grouping))
        }
    }
}

fn lower_counter_placed_trigger(
    subject: &v2::SubjectRef,
    kind: Option<&v2::CounterKind>,
    by_controller_only: bool,
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    if let v2::SubjectRef::Compound(items) = subject {
        if items.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:trigger-empty-compound-subject",
            ));
        }
        let mut specs = Vec::new();
        let mut grouping = TriggerGrouping::EachOccurrence;
        for item in items {
            let (mut sub_specs, sub_grouping) =
                lower_counter_placed_trigger(item, kind, by_controller_only, is_attachment, ctx)?;
            grouping = merge_grouping(grouping, sub_grouping)?;
            specs.append(&mut sub_specs);
        }
        return Ok((specs, grouping));
    }
    if let v2::SubjectRef::Player(player) = subject {
        let scope = lower_trigger_player_scope(*player, is_attachment)?;
        if matches!(kind, Some(v2::CounterKind::Energy)) {
            return Ok((
                vec![player_action_spec(scope, PlayerTriggerAction::GainedEnergy)],
                TriggerGrouping::EachOccurrence,
            ));
        }
        let engine_kind = match kind {
            None | Some(v2::CounterKind::Any) => None,
            Some(k) => {
                let ek = lower_counter_kind(k)?;
                if !ek.is_player_counter() {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-counter-placed-nonplayer",
                    ));
                }
                Some(ek)
            }
        };
        return Ok((
            vec![EngineTriggerSpec::new(
                EngineTriggerEvent::PlayerCountersChanged {
                    player: scope,
                    kind: engine_kind,
                    added: true,
                },
            )],
            TriggerGrouping::EachOccurrence,
        ));
    }
    let (filters, mut grouping) = lower_trigger_subject_list(subject, ctx)?;
    // CR 603.2c: "Whenever you put one or more counters on a creature you control" triggers
    // once per creature (each `CountersPlaced` occurrence already batches simultaneous counters
    // placed on a single permanent), whereas plural "one or more creatures" (`Counted`) stays batched.
    if matches!(subject, v2::SubjectRef::Group(_)) {
        grouping = TriggerGrouping::EachOccurrence;
    }
    let engine_kind = match kind {
        None | Some(v2::CounterKind::Any) => None,
        Some(k) => {
            let ek = lower_counter_kind(k)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-counter-placed-nonpermanent",
                ));
            }
            Some(ek)
        }
    };
    let specs = filters
        .into_iter()
        .map(|f| {
            EngineTriggerSpec::counters_changed(
                f,
                EngineCounterTriggerKind::CounterChanged {
                    kind: engine_kind,
                    added: true,
                    by_controller_only,
                },
            )
        })
        .collect();
    Ok((specs, grouping))
}

fn subject_is_permanent_bounce(subject: &v2::SubjectRef) -> bool {
    let filter_is_permanent = |f: &v2::ObjectFilter| {
        f.zones.is_empty()
            && !f.any_card
            && !f.any_spell
            && (f.any_permanent
                || (!f.all_types.is_empty()
                    && (f.all_types.0 & (AstCardTypeMask::INSTANT.0 | AstCardTypeMask::SORCERY.0))
                        == 0)
                || (!f.any_types.is_empty()
                    && (f.any_types.0 & (AstCardTypeMask::INSTANT.0 | AstCardTypeMask::SORCERY.0))
                        == 0)
                || !f.forbidden_types.is_empty())
    };
    match subject {
        v2::SubjectRef::Group(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Counted { filter: f, .. } => filter_is_permanent(f),
        v2::SubjectRef::Compound(items) => {
            !items.is_empty() && items.iter().all(subject_is_permanent_bounce)
        }
        _ => false,
    }
}

fn lower_becomes_target_trigger(
    subject: &v2::SubjectRef,
    source: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    lower_becomes_target_trigger_ex(subject, source, false, ctx)
}

fn lower_becomes_target_trigger_ex(
    subject: &v2::SubjectRef,
    source: &v2::ObjectFilter,
    mut only_target: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    let mut cleaned = source.clone();
    let before_pred_len = cleaned.predicates.len();
    cleaned.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::TargetsSubject(subj)
                if matches!(
                    subj.as_ref(),
                    v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                )
        )
    });
    if cleaned.predicates.len() != before_pred_len {
        only_target = true;
    }

    let (by_controller, by_opponent) = match cleaned.controller {
        None => (false, false),
        Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => (false, true),
        Some(ControllerRelation::You) => (true, false),
        Some(_) => {
            return Err(LoweringError::Unsupported(
                "v2:trigger-becomes-target-source-controller",
            ));
        }
    };

    let has_extra_predicates = !cleaned.forbidden_types.is_empty()
        || !cleaned.required_supertypes.is_empty()
        || !cleaned.forbidden_supertypes.is_empty()
        || !cleaned.subtypes.is_empty()
        || !cleaned.forbidden_subtypes.is_empty()
        || !cleaned.any_colors.is_empty()
        || !cleaned.forbidden_colors.is_empty()
        || cleaned.color_arity.is_some()
        || cleaned.owner.is_some()
        || !cleaned.zones.is_empty()
        || cleaned.combat.is_some()
        || cleaned.tapped.is_some()
        || cleaned.token.is_some()
        || !cleaned.required_keywords.is_empty()
        || !cleaned.forbidden_keywords.is_empty()
        || !cleaned.stat_bounds.is_empty()
        || !cleaned.flags.is_empty()
        || !cleaned.predicates.is_empty();

    let types = cleaned.all_types.union(cleaned.any_types);
    let instant_sorcery_mask = AstCardTypeMask::INSTANT.union(AstCardTypeMask::SORCERY);

    let (source_kind, source_filter) = if !has_extra_predicates {
        let kind = if types == instant_sorcery_mask {
            TargetSourceKind::InstantOrSorcery
        } else if types.is_empty() {
            if cleaned.any_spell && !cleaned.is_ability {
                TargetSourceKind::SpellOnly
            } else if !cleaned.any_spell && cleaned.is_ability {
                TargetSourceKind::AbilityOnly
            } else {
                TargetSourceKind::Any
            }
        } else {
            return Err(LoweringError::Unsupported(
                "v2:trigger-becomes-target-source-type",
            ));
        };
        (kind, None)
    } else if cleaned.subtypes.as_slice() == ["Aura"]
        && types.is_empty()
        && cleaned.any_spell
        && !cleaned.is_ability
        && cleaned.predicates.is_empty()
        && cleaned.flags.is_empty()
    {
        (TargetSourceKind::AuraSpell, None)
    } else if cleaned.is_ability
        && !cleaned.any_spell
        && cleaned.all_types.is_empty()
        && cleaned.any_types.is_empty()
        && cleaned.forbidden_types.is_empty()
        && cleaned.subtypes.is_empty()
        && cleaned.any_colors.is_empty()
        && cleaned.flags.is_empty()
        && cleaned.predicates.as_slice()
            == [v2::FilterPredicate::HasNamedAbility(
                v2::KeywordKind::Backup,
            )]
    {
        (TargetSourceKind::BackupAbility, None)
    } else {
        let kind = if cleaned.any_spell && !cleaned.is_ability {
            TargetSourceKind::SpellOnly
        } else if !cleaned.any_spell && cleaned.is_ability {
            TargetSourceKind::AbilityOnly
        } else {
            TargetSourceKind::Any
        };
        let mut obj_src = cleaned.clone();
        obj_src.any_spell = false;
        obj_src.is_ability = false;
        obj_src.controller = None;
        let sf = lower_object_filter(&obj_src, ctx)
            .map_err(|_| LoweringError::Unsupported("v2:trigger-becomes-target-source-filter"))?;
        (kind, Some(sf))
    };

    lower_becomes_target_subject(
        subject,
        by_controller,
        by_opponent,
        source_kind,
        source_filter,
        only_target,
        ctx,
    )
}

fn lower_becomes_target_subject(
    subject: &v2::SubjectRef,
    by_controller: bool,
    by_opponent: bool,
    source_kind: TargetSourceKind,
    source_filter: Option<ObjectFilter>,
    only_target: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    if let v2::SubjectRef::Compound(parts) = subject {
        if parts.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:trigger-empty-compound-subject",
            ));
        }
        let mut out = Vec::new();
        let mut grouping = TriggerGrouping::EachOccurrence;
        for part in parts {
            let (mut sub_specs, sub_grouping) = lower_becomes_target_subject(
                part,
                by_controller,
                by_opponent,
                source_kind,
                source_filter,
                only_target,
                ctx,
            )?;
            grouping = merge_grouping(grouping, sub_grouping)?;
            out.append(&mut sub_specs);
        }
        return Ok((out, grouping));
    }

    if let v2::SubjectRef::Player(player) = subject {
        if source_filter.is_some() || only_target {
            return Err(LoweringError::Unsupported(
                "v2:trigger-becomes-target-source-filter",
            ));
        }
        let scope =
            lower_trigger_player_scope(*player, ctx.source_is_aura || ctx.source_is_equipment)?;
        let source_controller = if by_controller {
            Some(PlayerRelation::Controller)
        } else if by_opponent {
            Some(PlayerRelation::Opponent)
        } else {
            None
        };
        return Ok((
            vec![EngineTriggerSpec::new(EngineTriggerEvent::PlayerTargeted {
                player: scope,
                source_controller,
                source_kind,
            })],
            TriggerGrouping::EachOccurrence,
        ));
    }

    let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
    let specs = filters
        .into_iter()
        .map(|f| {
            let ev = if by_controller {
                EngineTriggerEvent::TargetedByController {
                    subject: f,
                    source_kind,
                    source_filter,
                    only_target,
                }
            } else {
                EngineTriggerEvent::Targeted {
                    subject: f,
                    by_opponent,
                    source_kind,
                    source_filter,
                    only_target,
                }
            };
            EngineTriggerSpec::new(ev)
        })
        .collect();
    Ok((specs, grouping))
}

fn lower_player_action_trigger(
    player: v2::PlayerRef,
    action: v2::PlayerTriggerKind,
    except_first_draw_step: bool,
    is_attachment: bool,
    ctx: &LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    if matches!(action, v2::PlayerTriggerKind::IsAttacked) {
        let mode = match player {
            v2::PlayerRef::You => AttackTriggerMode::AtController,
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                AttackTriggerMode::AtOpponent
            }
            v2::PlayerRef::EachOtherPlayer => AttackTriggerMode::AtOtherPlayer,
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => AttackTriggerMode::AtPlayer,
            v2::PlayerRef::EnchantedPlayer => AttackTriggerMode::AtEnchantedPlayer,
            v2::PlayerRef::Monarch => AttackTriggerMode::AtMonarch,
            v2::PlayerRef::ChosenPlayer => AttackTriggerMode::AtChosenPlayer,
            _ => return Err(LoweringError::Unsupported("v2:trigger-player-relation")),
        };
        return Ok((
            vec![EngineTriggerSpec::attacks(ObjectFilter::creature(), mode)],
            TriggerGrouping::OneOrMoreByPlayer,
        ));
    }
    if matches!(action, v2::PlayerTriggerKind::InvestigatesFirstTime) {
        let scope = if player == v2::PlayerRef::ThatPlayer
            && ctx.bindings.in_bound_player_delayed_trigger
        {
            TriggerPlayerScope::Specific(None)
        } else {
            lower_trigger_player_scope(player, is_attachment)?
        };
        return Ok((
            vec![player_action_spec(scope, PlayerTriggerAction::Investigated)],
            TriggerGrouping::OneOrMoreOnceEachTurn,
        ));
    }
    if matches!(action, v2::PlayerTriggerKind::OneOrMoreCardsDiscarded) {
        let scope = if player == v2::PlayerRef::ThatPlayer
            && ctx.bindings.in_bound_player_delayed_trigger
        {
            TriggerPlayerScope::Specific(None)
        } else {
            lower_trigger_player_scope(player, is_attachment)?
        };
        return Ok((
            vec![player_action_spec(scope, PlayerTriggerAction::Discarded)],
            TriggerGrouping::OneOrMoreTogether,
        ));
    }
    let scope =
        if player == v2::PlayerRef::ThatPlayer && ctx.bindings.in_bound_player_delayed_trigger {
            TriggerPlayerScope::Specific(None)
        } else {
            lower_trigger_player_scope(player, is_attachment)?
        };
    let spec = match action {
        v2::PlayerTriggerKind::CardDrawn => {
            let engine_action = if except_first_draw_step {
                PlayerTriggerAction::DrewCardExceptFirstInDrawStep
            } else {
                PlayerTriggerAction::DrewCard {
                    nth_each_turn: None,
                }
            };
            player_action_spec(scope, engine_action)
        }
        v2::PlayerTriggerKind::CardDiscarded => {
            player_action_spec(scope, PlayerTriggerAction::Discarded)
        }
        v2::PlayerTriggerKind::OneOrMoreCardsDiscarded => unreachable!("handled above"),
        v2::PlayerTriggerKind::LandPlayed => {
            player_action_spec(scope, PlayerTriggerAction::LandPlayed)
        }
        v2::PlayerTriggerKind::CommitCrime => {
            player_action_spec(scope, PlayerTriggerAction::CommittedCrime)
        }
        v2::PlayerTriggerKind::ScryOrSurveil => EngineTriggerSpec::any_of(vec![
            player_action_event(scope, PlayerTriggerAction::Scried),
            player_action_event(scope, PlayerTriggerAction::Surveilled),
        ]),
        v2::PlayerTriggerKind::Scry => player_action_spec(scope, PlayerTriggerAction::Scried),
        v2::PlayerTriggerKind::Surveil => {
            player_action_spec(scope, PlayerTriggerAction::Surveilled)
        }
        v2::PlayerTriggerKind::ActivateExhaust => {
            player_action_spec(scope, PlayerTriggerAction::Exhausted)
        }
        v2::PlayerTriggerKind::CreateOrSacrificeToken => EngineTriggerSpec::any_of(vec![
            player_action_event(scope, PlayerTriggerAction::TokenCreated),
            player_action_event(
                scope,
                PlayerTriggerAction::Sacrificed(ObjectFilter::any().token()),
            ),
        ]),
        v2::PlayerTriggerKind::SearchesLibrary => {
            player_action_spec(scope, PlayerTriggerAction::SearchedLibrary)
        }
        v2::PlayerTriggerKind::ExertsCreature => {
            player_action_spec(scope, PlayerTriggerAction::Exerted)
        }
        v2::PlayerTriggerKind::CompletesDungeon => {
            player_action_spec(scope, PlayerTriggerAction::CompletedDungeon)
        }
        v2::PlayerTriggerKind::ShufflesLibrary => {
            player_action_spec(scope, PlayerTriggerAction::ShuffledLibrary)
        }
        v2::PlayerTriggerKind::LosesGame => player_loses_game_spec(scope),
        v2::PlayerTriggerKind::BecomesMonarch => {
            player_action_spec(scope, PlayerTriggerAction::BecameMonarch)
        }
        v2::PlayerTriggerKind::IsAttacked => unreachable!("handled above"),
        v2::PlayerTriggerKind::WinClash => player_action_spec(scope, PlayerTriggerAction::WonClash),
        v2::PlayerTriggerKind::WinCoinFlip => {
            player_action_spec(scope, PlayerTriggerAction::FlippedCoin { won: Some(true) })
        }
        v2::PlayerTriggerKind::DiscardAtRandom => {
            player_action_spec(scope, PlayerTriggerAction::DiscardedAtRandom)
        }
        v2::PlayerTriggerKind::SelectTargetsAtRandom => {
            player_action_spec(scope, PlayerTriggerAction::SelectedTargetsAtRandom)
        }
        v2::PlayerTriggerKind::ChooseModesAtRandom => {
            player_action_spec(scope, PlayerTriggerAction::ChoseModesAtRandom)
        }
        v2::PlayerTriggerKind::FlipOneOrMoreCoins => {
            player_action_spec(scope, PlayerTriggerAction::FlippedOneOrMoreCoins)
        }
        v2::PlayerTriggerKind::RollOneOrMoreDice => {
            player_action_spec(scope, PlayerTriggerAction::RolledOneOrMoreDice)
        }
        v2::PlayerTriggerKind::CountersSpell => {
            player_action_spec(scope, PlayerTriggerAction::SpellCountered)
        }
        v2::PlayerTriggerKind::LoyaltyAbilityActivated => {
            let TriggerPlayerScope::Relation(rel) = scope else {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-loyalty-ability-activated",
                ));
            };
            EngineTriggerSpec::new(EngineTriggerEvent::AbilityActivated {
                player: rel,
                source_filter: ObjectFilter::any(),
                kind: ActivatedAbilityKindFilter::Loyalty,
            })
        }
        v2::PlayerTriggerKind::SaddlesOrCrews => {
            let TriggerPlayerScope::Relation(rel) = scope else {
                return Err(LoweringError::Unsupported("v2:trigger-saddles-or-crews"));
            };
            let vehicle_filter = match rel {
                PlayerRelation::Controller => ObjectFilter::any()
                    .with_artifact_subtype(ArtifactSubtype::Vehicle)
                    .controlled(),
                PlayerRelation::Opponent => ObjectFilter::any()
                    .with_artifact_subtype(ArtifactSubtype::Vehicle)
                    .opposing(),
                PlayerRelation::OtherPlayer => ObjectFilter::any()
                    .with_artifact_subtype(ArtifactSubtype::Vehicle)
                    .not_controlled(),
                PlayerRelation::AnyParticipant => {
                    ObjectFilter::any().with_artifact_subtype(ArtifactSubtype::Vehicle)
                }
            };
            EngineTriggerSpec::any_of(vec![
                player_action_event(scope, PlayerTriggerAction::Saddled),
                EngineTriggerEvent::StatusChanged {
                    subject: vehicle_filter,
                    kind: StatusTriggerKind::Crewed,
                },
            ])
        }
        v2::PlayerTriggerKind::SagaFinalChapterResolved => {
            player_action_spec(scope, PlayerTriggerAction::SagaFinalChapterResolved)
        }
        v2::PlayerTriggerKind::Proliferates => {
            player_action_spec(scope, PlayerTriggerAction::Proliferated)
        }
        v2::PlayerTriggerKind::ForetellsCard => {
            player_action_spec(scope, PlayerTriggerAction::Foretold)
        }
        v2::PlayerTriggerKind::Discovers => {
            player_action_spec(scope, PlayerTriggerAction::Discovered)
        }
        v2::PlayerTriggerKind::Clashes => player_action_spec(scope, PlayerTriggerAction::Clashed),
        v2::PlayerTriggerKind::ActivatesBoast => {
            let TriggerPlayerScope::Relation(rel) = scope else {
                return Err(LoweringError::Unsupported("v2:trigger-activates-boast"));
            };
            EngineTriggerSpec::new(EngineTriggerEvent::AbilityActivated {
                player: rel,
                source_filter: ObjectFilter::any(),
                kind: ActivatedAbilityKindFilter::Boast,
            })
        }
        v2::PlayerTriggerKind::GainsControlOfSelf => {
            let TriggerPlayerScope::Relation(rel) = scope else {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-gains-control-of-self",
                ));
            };
            EngineTriggerSpec::new(EngineTriggerEvent::StatusChanged {
                subject: ObjectFilter::self_object(),
                kind: StatusTriggerKind::GainedControl(rel),
            })
        }
        v2::PlayerTriggerKind::FinishesVoting => {
            player_action_spec(scope, PlayerTriggerAction::FinishedVoting)
        }
        v2::PlayerTriggerKind::Forages => player_action_spec(scope, PlayerTriggerAction::Foraged),
        v2::PlayerTriggerKind::InvestigatesFirstTime => unreachable!("handled above"),
        v2::PlayerTriggerKind::ManifestDread => {
            player_action_spec(scope, PlayerTriggerAction::ManifestedDread)
        }
        v2::PlayerTriggerKind::GiveGift => player_action_spec(scope, PlayerTriggerAction::GaveGift),
        v2::PlayerTriggerKind::CollectEvidence => {
            player_action_spec(scope, PlayerTriggerAction::CollectedEvidence)
        }
        v2::PlayerTriggerKind::SolveCase => {
            let filter = match player {
                v2::PlayerRef::You => ObjectFilter::any().controlled(),
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    ObjectFilter::any().opposing()
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => ObjectFilter::any(),
                _ => return Err(LoweringError::Unsupported("v2:trigger-solve-case-player")),
            };
            EngineTriggerSpec::status_changed(filter, StatusTriggerKind::CaseSolved)
        }
        v2::PlayerTriggerKind::LoseCoinFlip => {
            player_action_spec(scope, PlayerTriggerAction::FlippedCoin { won: Some(false) })
        }
        v2::PlayerTriggerKind::Waterbend => {
            player_action_spec(scope, PlayerTriggerAction::Waterbended)
        }
        v2::PlayerTriggerKind::Earthbend => {
            player_action_spec(scope, PlayerTriggerAction::Earthbent)
        }
        v2::PlayerTriggerKind::ChooseRingBearer => {
            let filter = match player {
                v2::PlayerRef::You => ObjectFilter::any().controlled(),
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    ObjectFilter::any().opposing()
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => ObjectFilter::any(),
                _ => return Err(LoweringError::Unsupported("v2:trigger-choose-ring-bearer")),
            };
            EngineTriggerSpec::status_changed(filter, StatusTriggerKind::ChosenAsRingBearer)
        }
        v2::PlayerTriggerKind::RollHighestDieResult => player_action_spec(
            scope,
            PlayerTriggerAction::RolledDie {
                filter: Some(spellwake_engine::program::DieRollTriggerFilter::HighestNatural),
            },
        ),
        v2::PlayerTriggerKind::RollNthDie(n) => player_action_spec(
            scope,
            PlayerTriggerAction::RolledDie {
                filter: Some(
                    spellwake_engine::program::DieRollTriggerFilter::NthThisTurn(u16::from(n)),
                ),
            },
        ),
        v2::PlayerTriggerKind::ChooseTargets => {
            player_action_spec(scope, PlayerTriggerAction::ChoseTargets)
        }
        v2::PlayerTriggerKind::Firebend => {
            player_action_spec(scope, PlayerTriggerAction::Firebended)
        }
        v2::PlayerTriggerKind::Airbend => player_action_spec(scope, PlayerTriggerAction::Airbended),
        v2::PlayerTriggerKind::OpenAttraction => {
            player_action_spec(scope, PlayerTriggerAction::OpenedAttraction)
        }
        v2::PlayerTriggerKind::VisitAttraction => {
            player_action_spec(scope, PlayerTriggerAction::VisitedAttraction)
        }
        v2::PlayerTriggerKind::ClaimAttractionPrize => {
            player_action_spec(scope, PlayerTriggerAction::ClaimedAttractionPrize)
        }
        v2::PlayerTriggerKind::RollToVisitAttractions => {
            player_action_spec(scope, PlayerTriggerAction::RolledToVisitAttractions)
        }
        v2::PlayerTriggerKind::PlaceSticker => {
            let player_rel = match player {
                v2::PlayerRef::You => PlayerRelation::Controller,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    PlayerRelation::Opponent
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    PlayerRelation::AnyParticipant
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:trigger-place-sticker",
                    ));
                }
            };
            EngineTriggerSpec::new(EngineTriggerEvent::PutSticker {
                player: player_rel,
                kind: spellwake_engine::program::StickerKindFilter::Any,
                subject: ObjectFilter::any(),
            })
        }
        v2::PlayerTriggerKind::FaceDilemma => {
            EngineTriggerSpec::new(EngineTriggerEvent::ChoiceMade {
                category: Some(spellwake_engine::toolbox::ChoiceCategory::Modal),
                player: scope,
            })
        }
        v2::PlayerTriggerKind::PlaneswalkToSelf => {
            EngineTriggerSpec::new(EngineTriggerEvent::Planar(
                spellwake_engine::program::PlanarTriggerEvent::PlaneswalkToSelf,
            ))
            .in_zone(spellwake_engine::program::TriggerZone::CommandZone)
        }
        v2::PlayerTriggerKind::PlaneswalkAwayFromSelf => {
            EngineTriggerSpec::new(EngineTriggerEvent::Planar(
                spellwake_engine::program::PlanarTriggerEvent::PlaneswalkAwayFromSelf,
            ))
            .in_zone(spellwake_engine::program::TriggerZone::CommandZone)
        }
        v2::PlayerTriggerKind::EncounterSelf => EngineTriggerSpec::new(EngineTriggerEvent::Planar(
            spellwake_engine::program::PlanarTriggerEvent::EncounterPhenomenon,
        ))
        .in_zone(spellwake_engine::program::TriggerZone::CommandZone),
        v2::PlayerTriggerKind::SetSelfInMotion => {
            EngineTriggerSpec::new(EngineTriggerEvent::SchemeSetInMotion)
                .in_zone(spellwake_engine::program::TriggerZone::CommandZone)
        }
        v2::PlayerTriggerKind::Planeswalks => {
            player_action_spec(scope, PlayerTriggerAction::Planeswalked)
        }
        v2::PlayerTriggerKind::RollPlanarDie => player_action_spec(
            scope,
            PlayerTriggerAction::RolledPlanarDie { blank_only: false },
        ),
        v2::PlayerTriggerKind::RollPlanarDieBlank => player_action_spec(
            scope,
            PlayerTriggerAction::RolledPlanarDie { blank_only: true },
        ),
        v2::PlayerTriggerKind::CrankSelf => {
            EngineTriggerSpec::new(EngineTriggerEvent::ContraptionCranked)
        }
        v2::PlayerTriggerKind::CrankContraption => {
            player_action_spec(scope, PlayerTriggerAction::CrankedContraption)
        }
        v2::PlayerTriggerKind::CrankOneOrMoreContraptions => {
            player_action_spec(scope, PlayerTriggerAction::CrankedOneOrMoreContraptions)
        }
        v2::PlayerTriggerKind::AssembleContraption => {
            player_action_spec(scope, PlayerTriggerAction::AssembledContraption)
        }
        v2::PlayerTriggerKind::SetSchemeInMotion { non_ongoing_only } => player_action_spec(
            scope,
            PlayerTriggerAction::SetSchemeInMotion { non_ongoing_only },
        ),
        v2::PlayerTriggerKind::TakeInitiative => {
            player_action_spec(scope, PlayerTriggerAction::TookInitiative)
        }
    };
    Ok((vec![spec], TriggerGrouping::EachOccurrence))
}

fn is_plain_spell_filter(filter: &v2::ObjectFilter) -> bool {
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
        controller: _,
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
        is_source: _,
        is_triggered_ability: _,
    } = filter;
    *any_spell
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
        && owner.is_none()
        && zones.is_empty()
        && combat.is_none()
        && tapped.is_none()
        && token.is_none()
        && required_keywords.is_empty()
        && forbidden_keywords.is_empty()
        && stat_bounds.is_empty()
        && (flags.0 & !v2::FilterFlags::CAST_BY_CONTROLLER.0) == 0
        && predicates.is_empty()
        && !*any_permanent
        && !*any_card
        && !*is_ability
}

fn plain_creature_subject_player_rel(subject: &v2::SubjectRef) -> Option<PlayerRelation> {
    let (v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt)) =
        subject
    else {
        return None;
    };
    if flt.all_types.union(flt.any_types) != AstCardTypeMask::CREATURE
        || !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.subtypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
        || !flt.any_colors.is_empty()
        || !flt.forbidden_colors.is_empty()
        || flt.color_arity.is_some()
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
    {
        return None;
    }
    match flt.controller {
        None => Some(PlayerRelation::AnyParticipant),
        Some(ControllerRelation::You) => Some(PlayerRelation::Controller),
        Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
            Some(PlayerRelation::Opponent)
        }
        Some(_) => None,
    }
}

fn plain_card_subject_player_rel(subject: &v2::SubjectRef) -> Option<PlayerRelation> {
    let (v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt)) =
        subject
    else {
        return None;
    };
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
        || !flt.zones.is_empty()
        || flt.combat.is_some()
        || flt.tapped.is_some()
        || flt.token.is_some()
        || !flt.required_keywords.is_empty()
        || !flt.forbidden_keywords.is_empty()
        || !flt.stat_bounds.is_empty()
        || !flt.flags.is_empty()
        || !flt.predicates.is_empty()
        || flt.any_permanent
        || flt.any_spell
        || flt.is_ability
    {
        return None;
    }
    match flt.owner.or(flt.controller) {
        None => Some(PlayerRelation::AnyParticipant),
        Some(ControllerRelation::You | ControllerRelation::OwnerYou) => {
            Some(PlayerRelation::Controller)
        }
        Some(
            ControllerRelation::Opponent
            | ControllerRelation::Opponents
            | ControllerRelation::OwnerOpponent,
        ) => Some(PlayerRelation::Opponent),
        Some(ControllerRelation::NotYou) => Some(PlayerRelation::OtherPlayer),
        Some(_) => None,
    }
}

fn lower_subject_state_trigger(
    subject: &v2::SubjectRef,
    event: v2::SubjectTriggerKind,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    if matches!(event, v2::SubjectTriggerKind::IsCounteredOrFizzles)
        && matches!(subject, v2::SubjectRef::SelfObject)
    {
        return Ok((
            vec![
                EngineTriggerSpec::player_action(
                    PlayerRelation::AnyParticipant,
                    PlayerTriggerAction::SelfSpellCounteredOrFizzled,
                )
                .in_zone(TriggerZone::Any),
            ],
            TriggerGrouping::EachOccurrence,
        ));
    }
    if matches!(event, v2::SubjectTriggerKind::IsCountered) {
        if let v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) | v2::SubjectRef::Group(flt) =
            subject
            && is_plain_spell_filter(flt)
        {
            let rel = match flt.controller {
                None => PlayerRelation::AnyParticipant,
                Some(ControllerRelation::You) => PlayerRelation::Controller,
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                    PlayerRelation::Opponent
                }
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-subject-is-countered",
                    ));
                }
            };
            let grouping = if matches!(subject, v2::SubjectRef::Group(_)) {
                TriggerGrouping::OneOrMoreByPlayer
            } else {
                TriggerGrouping::EachOccurrence
            };
            let action = if flt.flags.contains(v2::FilterFlags::CAST_BY_CONTROLLER) {
                PlayerTriggerAction::OwnSpellCountered
            } else {
                PlayerTriggerAction::SpellCountered
            };
            return Ok((
                vec![EngineTriggerSpec::player_action(rel, action)],
                grouping,
            ));
        }
        return Err(LoweringError::Unsupported(
            "v2:trigger-subject-is-countered",
        ));
    }
    let (filters, grouping) = lower_trigger_subject_list(subject, ctx)?;
    let mut specs = Vec::with_capacity(filters.len());
    for f in filters {
        let spec = match event {
            v2::SubjectTriggerKind::AttacksAndNotBlocked => {
                EngineTriggerSpec::blocks_or_blocked(f, BlockTriggerKind::Unblocked)
            }
            v2::SubjectTriggerKind::IsCounteredOrFizzles => {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-subject-is-countered",
                ));
            }
            v2::SubjectTriggerKind::BecomesTapped => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::BecomesTapped)
            }
            v2::SubjectTriggerKind::BecomesUntapped => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::BecomesUntapped)
            }
            v2::SubjectTriggerKind::TurnedFaceUp => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::TurnsFaceUp)
            }
            v2::SubjectTriggerKind::Transforms => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Transforms)
            }
            v2::SubjectTriggerKind::Exploits => {
                EngineTriggerSpec::new(EngineTriggerEvent::Exploits { subject: f })
            }
            v2::SubjectTriggerKind::BecomesMonstrous => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::BecomesMonstrous)
            }
            v2::SubjectTriggerKind::BecomesCrewed => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Crewed)
            }
            v2::SubjectTriggerKind::BecomesUnattached => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::BecomesUnattached)
            }
            v2::SubjectTriggerKind::DiesOrHauntedDies => EngineTriggerSpec {
                event: Box::new(EngineTriggerEvent::Dies {
                    subject: ObjectFilter::permanent(),
                    mode: spellwake_engine::program::DiesTriggerMode::HauntedCreature,
                }),
                zone: TriggerZone::Exile,
                intervening_if: None,
                recheck_on_resolution: false,
            },
            v2::SubjectTriggerKind::Mutates => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Mutated)
            }
            v2::SubjectTriggerKind::CrewsVehicle => {
                if matches!(subject, v2::SubjectRef::SelfObject) {
                    EngineTriggerSpec::status_changed(f, StatusTriggerKind::Crewed)
                } else {
                    return Err(LoweringError::Unsupported("v2:trigger-crews-vehicle"));
                }
            }
            v2::SubjectTriggerKind::PhasesIn => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Phased { out: false })
            }
            v2::SubjectTriggerKind::PhasesOut => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Phased { out: true })
            }
            v2::SubjectTriggerKind::Exerted => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Exerted)
            }
            v2::SubjectTriggerKind::Regenerates => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Regenerated)
            }
            v2::SubjectTriggerKind::Connives => {
                if let Some(rel) = plain_creature_subject_player_rel(subject) {
                    EngineTriggerSpec::player_action(rel, PlayerTriggerAction::Connived)
                } else {
                    return Err(LoweringError::Unsupported("v2:trigger-subject-connives"));
                }
            }
            v2::SubjectTriggerKind::Explores => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Explored)
            }
            v2::SubjectTriggerKind::Trains => {
                if let v2::SubjectRef::Group(flt)
                | v2::SubjectRef::All(flt)
                | v2::SubjectRef::Each(flt) = subject
                    && flt.controller == Some(ControllerRelation::You)
                    && flt.all_types.union(flt.any_types) == AstCardTypeMask::CREATURE
                    && flt.forbidden_types.is_empty()
                    && flt.required_supertypes.is_empty()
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
                    && flt.stat_bounds.is_empty()
                    && flt.flags.is_empty()
                    && flt.predicates.is_empty()
                {
                    EngineTriggerSpec::player_action(
                        PlayerRelation::Controller,
                        PlayerTriggerAction::Trained,
                    )
                } else {
                    EngineTriggerSpec::status_changed(f, StatusTriggerKind::Trained)
                }
            }
            v2::SubjectTriggerKind::IsMilled => {
                let owner_rel =
                    infer_subject_owner_relation(subject).unwrap_or(PlayerRelation::AnyParticipant);
                EngineTriggerSpec::new(EngineTriggerEvent::PutIntoGraveyard {
                    subject: f,
                    player: owner_rel,
                    from_library: true,
                    own_turn_only: false,
                    exclude_battlefield: false,
                })
            }
            v2::SubjectTriggerKind::IsSacrificedOrDestroyed => {
                specs.push(EngineTriggerSpec::player_action(
                    PlayerRelation::AnyParticipant,
                    PlayerTriggerAction::Sacrificed(f),
                ));
                EngineTriggerSpec::new(EngineTriggerEvent::Dies {
                    subject: f,
                    mode: spellwake_engine::program::DiesTriggerMode::Destroyed,
                })
            }
            v2::SubjectTriggerKind::BecomesRenowned => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::BecomesRenowned)
            }
            v2::SubjectTriggerKind::EnlistsCreature => {
                if let v2::SubjectRef::Group(flt)
                | v2::SubjectRef::All(flt)
                | v2::SubjectRef::Each(flt) = subject
                    && flt.controller == Some(ControllerRelation::You)
                    && flt.all_types.union(flt.any_types) == AstCardTypeMask::CREATURE
                    && flt.forbidden_types.is_empty()
                    && flt.required_supertypes.is_empty()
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
                    && flt.stat_bounds.is_empty()
                    && flt.flags.is_empty()
                    && flt.predicates.is_empty()
                {
                    EngineTriggerSpec::player_action(
                        PlayerRelation::Controller,
                        PlayerTriggerAction::Enlisted,
                    )
                } else {
                    EngineTriggerSpec::status_changed(f, StatusTriggerKind::Enlisted)
                }
            }
            v2::SubjectTriggerKind::BecomesSaddledFirstTime => {
                return Ok((
                    vec![EngineTriggerSpec::status_changed(
                        f,
                        StatusTriggerKind::Saddled,
                    )],
                    TriggerGrouping::OneOrMoreOnceEachTurn,
                ));
            }
            v2::SubjectTriggerKind::Evolves => {
                if let Some(rel) = plain_creature_subject_player_rel(subject) {
                    EngineTriggerSpec::player_action(rel, PlayerTriggerAction::Evolved)
                } else {
                    EngineTriggerSpec::status_changed(f, StatusTriggerKind::Evolves)
                }
            }
            v2::SubjectTriggerKind::Fights => {
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Fought)
            }
            v2::SubjectTriggerKind::IsCountered => unreachable!("handled above"),
            v2::SubjectTriggerKind::BecomesPlotted => {
                if let Some(rel) = plain_card_subject_player_rel(subject) {
                    EngineTriggerSpec::player_action(rel, PlayerTriggerAction::Plotted)
                } else {
                    EngineTriggerSpec::status_changed(f, StatusTriggerKind::BecomesPlotted)
                        .in_zone(TriggerZone::Any)
                }
            }
            v2::SubjectTriggerKind::IsChampioned => {
                ctx.trigger_has_object_subject = true;
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Championed)
            }
            v2::SubjectTriggerKind::Mentors => {
                ctx.trigger_has_object_subject = true;
                ctx.trigger_has_participant = true;
                EngineTriggerSpec::status_changed(f, StatusTriggerKind::Mentored)
            }
            v2::SubjectTriggerKind::Adapts => {
                return Err(LoweringError::Unsupported("v2:trigger-subject-adapts"));
            }
        };
        specs.push(spec);
    }
    Ok((specs, grouping))
}

fn lower_player_object_trigger(
    player: v2::PlayerRef,
    kind: v2::PlayerObjectTriggerKind,
    filter: Option<&v2::ObjectFilter>,
    is_attachment: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    let scope =
        if player == v2::PlayerRef::ThatPlayer && ctx.bindings.in_bound_player_delayed_trigger {
            TriggerPlayerScope::Specific(None)
        } else {
            lower_trigger_player_scope(player, is_attachment)?
        };
    match kind {
        v2::PlayerObjectTriggerKind::ControlNo => {
            let Some(f) = filter else {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-control-no-unfiltered",
                ));
            };
            let (ef, controller_scope) = match player {
                v2::PlayerRef::You => (lower_object_filter(f, ctx)?.controlled(), None),
                v2::PlayerRef::ChosenPlayer => (
                    lower_object_filter(f, ctx)?,
                    Some(ResolvingPlayer::SourceChosenPlayer),
                ),
                v2::PlayerRef::EnchantedPlayer if is_attachment => (
                    lower_object_filter(f, ctx)?,
                    Some(ResolvingPlayer::EnchantedPlayer),
                ),
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:trigger-control-no-non-controller",
                    ));
                }
            };
            let cond = ResolutionCondition {
                left: EngineValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(ef),
                    controller_scope,
                },
                comparison: Comparison::Equal,
                right: EngineValueExpr::Literal(RulesInteger::from(0)),
            };
            Ok((
                vec![EngineTriggerSpec::state_threshold(
                    StateThresholdKind::Eval(Box::new(cond)),
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::PlayerObjectTriggerKind::TappedForMana => {
            let ef = match filter {
                Some(f) => lower_object_filter(f, ctx)?,
                None => ObjectFilter::any(),
            };
            Ok((
                vec![player_action_spec(
                    scope,
                    PlayerTriggerAction::PermanentTappedForMana(ef),
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::PlayerObjectTriggerKind::CardDrawn => {
            let action = match filter {
                Some(f) if !is_any_card_filter(f) => {
                    PlayerTriggerAction::DrewMatchingCard(lower_object_filter(f, ctx)?)
                }
                _ => PlayerTriggerAction::DrewCard {
                    nth_each_turn: None,
                },
            };
            Ok((
                vec![player_action_spec(scope, action)],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::PlayerObjectTriggerKind::CardDiscarded => {
            let action = match filter {
                Some(f) if !is_any_card_filter(f) => {
                    PlayerTriggerAction::DiscardedMatching(lower_object_filter(f, ctx)?)
                }
                _ => PlayerTriggerAction::Discarded,
            };
            Ok((
                vec![player_action_spec(scope, action)],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::PlayerObjectTriggerKind::CardPlayed => {
            let Some(f) = filter else {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-card-played-unfiltered",
                ));
            };
            let types = f.all_types.union(f.any_types);
            let is_land_subtype_only = types.is_empty()
                && f.forbidden_types.is_empty()
                && f.zones.is_empty()
                && !f.subtypes.is_empty()
                && f.subtypes
                    .iter()
                    .all(|s| LowerCtx::lookup_land_type(s).is_some());
            if (types == AstCardTypeMask::LAND && f.zones.is_empty() && f.predicates.is_empty())
                || is_land_subtype_only
            {
                let ef = lower_object_filter(f, ctx)?;
                Ok((
                    vec![player_action_spec(
                        scope,
                        PlayerTriggerAction::LandPlayedFiltered {
                            filter: ef,
                            from_zone: TriggerFromZone::Any,
                        },
                    )],
                    TriggerGrouping::EachOccurrence,
                ))
            } else if types == AstCardTypeMask::LAND
                && f.zones.len() == 1
                && f.zones[0].zone == v2::ZoneKind::Exile
                && f.predicates.is_empty()
            {
                let mut bare = f.clone();
                bare.zones.clear();
                let ef = lower_object_filter(&bare, ctx)?;
                Ok((
                    vec![player_action_spec(
                        scope,
                        PlayerTriggerAction::LandPlayedFiltered {
                            filter: ef,
                            from_zone: TriggerFromZone::Exile,
                        },
                    )],
                    TriggerGrouping::EachOccurrence,
                ))
            } else if types == AstCardTypeMask::LAND
                && f.zones.is_empty()
                && f.predicates == [v2::FilterPredicate::NotInZone(v2::ZoneKind::Hand)]
            {
                let mut bare = f.clone();
                bare.predicates.clear();
                let ef = lower_object_filter(&bare, ctx)?;
                Ok((
                    vec![player_action_spec(
                        scope,
                        PlayerTriggerAction::LandPlayedFiltered {
                            filter: ef,
                            from_zone: TriggerFromZone::NotHand,
                        },
                    )],
                    TriggerGrouping::EachOccurrence,
                ))
            } else if (f.forbidden_types.0 & AstCardTypeMask::LAND.0) != 0
                || (!types.is_empty()
                    && (types.0 & !(AstCardTypeMask::INSTANT.0 | AstCardTypeMask::SORCERY.0)) == 0)
            {
                let spell_spec =
                    lower_spell_cast_event(player, Some(f), false, false, &[], is_attachment, ctx)?;
                Ok((vec![spell_spec], TriggerGrouping::EachOccurrence))
            } else if is_any_card_filter(f) {
                let spell_spec = EngineTriggerSpec::new(EngineTriggerEvent::SpellCast {
                    caster: scope,
                    filter: SpellFilter::any(),
                    self_cast: false,
                    include_copy: false,
                    min_mana_value: None,
                });
                let land_spec = player_action_spec(scope, PlayerTriggerAction::LandPlayed);
                Ok((vec![spell_spec, land_spec], TriggerGrouping::EachOccurrence))
            } else if f.zones.is_empty()
                && f.combat.is_none()
                && f.tapped.is_none()
                && f.token.is_none()
            {
                let sf = lower_spell_filter(f, ctx)?;
                if sf.cast_zone == SpellCastZoneFilter::Any
                    && sf.target_shape == SpellTargetShape::Any
                    && sf.ordinal_this_turn.is_none()
                    && sf.special == SpellSpecialFilter::None
                {
                    let ef = lower_object_filter(f, ctx)?;
                    let spell_spec = EngineTriggerSpec::new(EngineTriggerEvent::SpellCast {
                        caster: scope,
                        filter: sf,
                        self_cast: false,
                        include_copy: false,
                        min_mana_value: None,
                    });
                    let land_spec = player_action_spec(
                        scope,
                        PlayerTriggerAction::LandPlayedFiltered {
                            filter: ef,
                            from_zone: TriggerFromZone::Any,
                        },
                    );
                    Ok((vec![spell_spec, land_spec], TriggerGrouping::EachOccurrence))
                } else {
                    Err(LoweringError::Unsupported("v2:trigger-card-played-nonland"))
                }
            } else if f.zones.len() == 1
                && f.zones[0].zone == v2::ZoneKind::Exile
                && f.combat.is_none()
                && f.tapped.is_none()
                && f.token.is_none()
            {
                let mut bare = f.clone();
                bare.zones.clear();
                let mut sf = lower_spell_filter(&bare, ctx)?;
                sf.cast_zone = SpellCastZoneFilter::Exile;
                let spell_spec = EngineTriggerSpec::new(EngineTriggerEvent::SpellCast {
                    caster: scope,
                    filter: sf,
                    self_cast: false,
                    include_copy: false,
                    min_mana_value: None,
                });
                let land_ef = if is_any_card_filter(&bare) {
                    ObjectFilter::land()
                } else {
                    lower_object_filter(&bare, ctx)?
                };
                let land_spec = player_action_spec(
                    scope,
                    PlayerTriggerAction::LandPlayedFiltered {
                        filter: land_ef,
                        from_zone: TriggerFromZone::Exile,
                    },
                );
                Ok((vec![spell_spec, land_spec], TriggerGrouping::EachOccurrence))
            } else {
                Err(LoweringError::Unsupported("v2:trigger-card-played-nonland"))
            }
        }
        v2::PlayerObjectTriggerKind::TapOpponentCreature => {
            let ef = match filter {
                Some(f) => lower_object_filter(f, ctx)?,
                None => ObjectFilter::creature().opposing(),
            };
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::PlayerTapsPermanent {
                        actor: scope,
                        subject: ef,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::PlayerObjectTriggerKind::CreatesTokens => {
            let action = match filter {
                Some(f) => {
                    let ef = lower_object_filter(f, ctx)?;
                    PlayerTriggerAction::TokenCreatedFiltered(Box::new(ef))
                }
                None => PlayerTriggerAction::TokenCreated,
            };
            Ok((
                vec![player_action_spec(scope, action)],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::PlayerObjectTriggerKind::MillsCard => {
            let TriggerPlayerScope::Relation(rel) = scope else {
                return Err(LoweringError::Unsupported("v2:trigger-player-relation"));
            };
            let ef = match filter {
                Some(f) => lower_object_filter(f, ctx)?,
                None => ObjectFilter::any(),
            };
            Ok((
                vec![EngineTriggerSpec::new(
                    EngineTriggerEvent::PutIntoGraveyard {
                        subject: ef,
                        player: rel,
                        from_library: true,
                        own_turn_only: false,
                        exclude_battlefield: false,
                    },
                )],
                TriggerGrouping::EachOccurrence,
            ))
        }
    }
}

fn lower_global_trigger(
    kind: v2::GlobalTriggerKind,
) -> LowerResult<(Vec<EngineTriggerSpec>, TriggerGrouping)> {
    let spec = match kind {
        v2::GlobalTriggerKind::DayNightChanged => {
            EngineTriggerSpec::new(EngineTriggerEvent::DayNightChanged)
        }
        v2::GlobalTriggerKind::RingTemptsYou => EngineTriggerSpec::player_action(
            PlayerRelation::Controller,
            PlayerTriggerAction::RingTemptsYou,
        ),
        v2::GlobalTriggerKind::NoCreaturesOnBattlefield => {
            let cond = ResolutionCondition {
                left: EngineValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(ObjectFilter::creature()),
                    controller_scope: None,
                },
                comparison: Comparison::Equal,
                right: EngineValueExpr::Literal(RulesInteger::from(0)),
            };
            EngineTriggerSpec::state_threshold(StateThresholdKind::Eval(Box::new(cond)))
        }
        v2::GlobalTriggerKind::ChaosEnsues => EngineTriggerSpec::new(EngineTriggerEvent::Planar(
            spellwake_engine::program::PlanarTriggerEvent::ChaosEnsues,
        ))
        .in_zone(spellwake_engine::program::TriggerZone::CommandZone),
    };
    Ok((vec![spec], TriggerGrouping::EachOccurrence))
}

fn lower_trigger_from_zone(
    zone: Option<v2::ZoneKind>,
) -> LowerResult<spellwake_engine::program::TriggerFromZone> {
    use spellwake_engine::program::TriggerFromZone;
    match zone {
        None => Ok(TriggerFromZone::Any),
        Some(v2::ZoneKind::Graveyard) => Ok(TriggerFromZone::Graveyard),
        Some(v2::ZoneKind::Hand) => Ok(TriggerFromZone::Hand),
        Some(v2::ZoneKind::Exile) => Ok(TriggerFromZone::Exile),
        Some(v2::ZoneKind::Library) => Ok(TriggerFromZone::Library),
        Some(v2::ZoneKind::Battlefield) => Ok(TriggerFromZone::Battlefield),
        Some(
            v2::ZoneKind::Stack
            | v2::ZoneKind::CommandZone
            | v2::ZoneKind::OutsideTheGame
            | v2::ZoneKind::PlanarDeck
            | v2::ZoneKind::DraftPool
            | v2::ZoneKind::BoosterPack
            | v2::ZoneKind::Ante
            | v2::ZoneKind::Sideboard
            | v2::ZoneKind::Program
            | v2::ZoneKind::EnchantedZone
            | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
            | v2::ZoneKind::WhammyDeck,
        ) => Err(LoweringError::Unsupported("v2:trigger-from-zone")),
    }
}

fn lower_trigger_player_relation(player: v2::PlayerRef) -> LowerResult<PlayerRelation> {
    match player {
        v2::PlayerRef::You => Ok(PlayerRelation::Controller),
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => Ok(PlayerRelation::Opponent),
        v2::PlayerRef::EachOtherPlayer => Ok(PlayerRelation::OtherPlayer),
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => Ok(PlayerRelation::AnyParticipant),
        _ => Err(LoweringError::Unsupported("v2:trigger-player-relation")),
    }
}

fn lower_trigger_player_scope(
    player: v2::PlayerRef,
    is_attachment: bool,
) -> LowerResult<TriggerPlayerScope> {
    match player {
        v2::PlayerRef::You => Ok(TriggerPlayerScope::Relation(PlayerRelation::Controller)),
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
            Ok(TriggerPlayerScope::Relation(PlayerRelation::Opponent))
        }
        v2::PlayerRef::EachOtherPlayer => {
            Ok(TriggerPlayerScope::Relation(PlayerRelation::OtherPlayer))
        }
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
            Ok(TriggerPlayerScope::Relation(PlayerRelation::AnyParticipant))
        }
        v2::PlayerRef::EnchantedPlayer => Ok(TriggerPlayerScope::EnchantedPlayer),
        v2::PlayerRef::Monarch => Ok(TriggerPlayerScope::Monarch),
        v2::PlayerRef::ChosenPlayer => Ok(TriggerPlayerScope::ChosenPlayer),
        v2::PlayerRef::ChallengeDeck(
            v2::ChallengeDeckPlayer::Bosses
            | v2::ChallengeDeckPlayer::Hydra
            | v2::ChallengeDeckPlayer::Horde
            | v2::ChallengeDeckPlayer::Xenagos,
        ) => Ok(TriggerPlayerScope::ChallengeDeck),
        v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController if is_attachment => {
            Ok(TriggerPlayerScope::AttachedHostController)
        }
        v2::PlayerRef::ThatPlayer => {
            Ok(TriggerPlayerScope::Relation(PlayerRelation::AnyParticipant))
        }
        _ => Err(LoweringError::Unsupported("v2:trigger-player-scope")),
    }
}

fn player_action_event(
    scope: TriggerPlayerScope,
    action: PlayerTriggerAction,
) -> EngineTriggerEvent {
    match scope {
        TriggerPlayerScope::Relation(player) => EngineTriggerEvent::PlayerAction { player, action },
        other => EngineTriggerEvent::ScopedPlayerAction {
            player: other,
            action,
        },
    }
}

fn player_action_spec(scope: TriggerPlayerScope, action: PlayerTriggerAction) -> EngineTriggerSpec {
    EngineTriggerSpec::new(player_action_event(scope, action))
}

fn player_loses_game_spec(scope: TriggerPlayerScope) -> EngineTriggerSpec {
    match scope {
        TriggerPlayerScope::Relation(rel) => {
            EngineTriggerSpec::new(EngineTriggerEvent::PlayerLosesGame(rel))
        }
        other => EngineTriggerSpec::new(EngineTriggerEvent::ScopedPlayerLosesGame(other)),
    }
}

fn lower_step_owner_with_cond(
    owner: v2::StepOwner,
) -> LowerResult<(TriggerPlayerScope, Option<EngineConditionExpr>)> {
    match owner {
        v2::StepOwner::Your | v2::StepOwner::YourNext => Ok((
            TriggerPlayerScope::Relation(PlayerRelation::Controller),
            None,
        )),
        v2::StepOwner::Each
        | v2::StepOwner::EachPlayer
        | v2::StepOwner::Next
        | v2::StepOwner::NextThisTurn
        | v2::StepOwner::NextTurn
        | v2::StepOwner::The
        | v2::StepOwner::ThatTurn
        | v2::StepOwner::ThatCombat => Ok((
            TriggerPlayerScope::Relation(PlayerRelation::AnyParticipant),
            None,
        )),
        v2::StepOwner::EachOpponent => {
            Ok((TriggerPlayerScope::Relation(PlayerRelation::Opponent), None))
        }
        v2::StepOwner::EachOtherPlayer => Ok((
            TriggerPlayerScope::Relation(PlayerRelation::OtherPlayer),
            None,
        )),
        v2::StepOwner::YourOpponents => Ok((TriggerPlayerScope::OpponentsTeam, None)),
        v2::StepOwner::EnchantedController => {
            Ok((TriggerPlayerScope::AttachedHostController, None))
        }
        v2::StepOwner::ChallengeDeck(_) => Ok((TriggerPlayerScope::ChallengeDeck, None)),
        v2::StepOwner::ChosenPlayer => Ok((
            TriggerPlayerScope::Relation(PlayerRelation::AnyParticipant),
            Some(EngineConditionExpr::from_resolution(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerIsActivePlayer(
                    ResolvingPlayer::SourceChosenPlayer,
                )),
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(RulesInteger::from(1)),
            })),
        )),
        v2::StepOwner::FirstOfTheGame => Ok((
            TriggerPlayerScope::Relation(PlayerRelation::AnyParticipant),
            Some(EngineConditionExpr::from_resolution(ResolutionCondition {
                left: EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                    ResolvingPlayer::Controller,
                    spellwake_engine::program::TrackedPlayerStat::CurrentTurnNumber,
                )),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(RulesInteger::from(1)),
            })),
        )),
        v2::StepOwner::ExiledCardOwner => Ok((TriggerPlayerScope::ExiledCardOwner, None)),
        v2::StepOwner::ThatPlayer
        | v2::StepOwner::DefendingPlayer
        | v2::StepOwner::FirstInNextGameWith(_) => {
            Err(LoweringError::Unsupported("v2:trigger-step-owner"))
        }
    }
}

fn apply_player_controller_to_filter(
    filter: ObjectFilter,
    player: v2::PlayerRef,
) -> LowerResult<ObjectFilter> {
    match player {
        v2::PlayerRef::You => Ok(filter.controlled()),
        v2::PlayerRef::YourTeam => Ok(filter.your_team()),
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => Ok(filter.opposing()),
        v2::PlayerRef::EachOtherPlayer => Ok(filter.not_controlled()),
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => Ok(filter),
        v2::PlayerRef::EnchantedPlayer => Ok(filter.of_enchanted_player()),
        v2::PlayerRef::ChallengeDeck(
            v2::ChallengeDeckPlayer::Heroes | v2::ChallengeDeckPlayer::EachHero,
        ) => Ok(filter.of_challenge_heroes()),
        v2::PlayerRef::ChallengeDeck(_) => Ok(filter.of_challenge_deck()),
        _ => Err(LoweringError::Unsupported(
            "v2:trigger-subject-controller-player",
        )),
    }
}

/// Lower a `v2::SubjectRef` occurring in trigger-event subject position into one or more
/// engine [`ObjectFilter`] values and a [`TriggerGrouping`].
fn lower_trigger_subject_list(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<ObjectFilter>, TriggerGrouping)> {
    match subject {
        v2::SubjectRef::SelfObject => Ok((
            vec![ObjectFilter::self_object()],
            TriggerGrouping::EachOccurrence,
        )),
        v2::SubjectRef::GrantingSource => Err(LoweringError::Unsupported(
            "v2:trigger-subject-granting-source",
        )),
        v2::SubjectRef::Anaphora(anaphora) => match anaphora {
            v2::AnaphoraRef::ChosenObject => Ok((
                vec![ObjectFilter::any().chosen_by_source()],
                TriggerGrouping::EachOccurrence,
            )),
            v2::AnaphoraRef::SameTarget => {
                if ctx.has_object_target
                    || ctx.in_trigger
                    || ctx.last_moved_binding.is_some()
                    || ctx.delayed_tag_key.is_some()
                {
                    Ok((vec![ObjectFilter::any()], TriggerGrouping::EachOccurrence))
                } else {
                    Ok((
                        vec![ObjectFilter::any().chosen_by_source()],
                        TriggerGrouping::EachOccurrence,
                    ))
                }
            }
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::OneOfEnchantedObjects => Ok((
                vec![ObjectFilter::creature().attached_to_self()],
                TriggerGrouping::EachOccurrence,
            )),
            v2::AnaphoraRef::EnchantedPermanent => Ok((
                vec![ObjectFilter::any().attached_to_self()],
                TriggerGrouping::EachOccurrence,
            )),
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatToken => {
                if ctx.has_object_target || ctx.in_trigger {
                    Ok((vec![ObjectFilter::any()], TriggerGrouping::EachOccurrence))
                } else {
                    Ok((
                        vec![ObjectFilter::self_object()],
                        TriggerGrouping::EachOccurrence,
                    ))
                }
            }
            v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThoseCreatures => {
                if ctx.has_object_target
                    || ctx.in_trigger
                    || ctx.last_moved_binding.is_some()
                    || ctx.delayed_tag_key.is_some()
                {
                    Ok((
                        vec![ObjectFilter::creature()],
                        TriggerGrouping::EachOccurrence,
                    ))
                } else {
                    Err(LoweringError::Unsupported("v2:trigger-subject-anaphora"))
                }
            }
            v2::AnaphoraRef::ThosePermanents => {
                if ctx.has_object_target
                    || ctx.in_trigger
                    || ctx.last_moved_binding.is_some()
                    || ctx.delayed_tag_key.is_some()
                {
                    Ok((vec![ObjectFilter::any()], TriggerGrouping::EachOccurrence))
                } else {
                    Err(LoweringError::Unsupported("v2:trigger-subject-anaphora"))
                }
            }
            v2::AnaphoraRef::ThatLand => {
                if ctx.has_object_target || ctx.in_trigger {
                    Ok((vec![ObjectFilter::land()], TriggerGrouping::EachOccurrence))
                } else {
                    Err(LoweringError::Unsupported("v2:trigger-subject-anaphora"))
                }
            }
            _ => Err(LoweringError::Unsupported("v2:trigger-subject-anaphora")),
        },
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
            let ef = lower_object_filter(f, ctx)?;
            Ok((vec![ef], TriggerGrouping::EachOccurrence))
        }
        v2::SubjectRef::Group(f) => {
            let ef = lower_object_filter(f, ctx)?;
            Ok((vec![ef], TriggerGrouping::OneOrMoreTogether))
        }
        v2::SubjectRef::Counted { filter, count } => {
            let is_one_or_more = !count.up_to && matches!(count.count, v2::ValueExpr::Const(1));
            if !is_one_or_more {
                return Err(LoweringError::Unsupported("v2:trigger-counted-subject"));
            }
            let ef = lower_object_filter(filter, ctx)?;
            Ok((vec![ef], TriggerGrouping::OneOrMoreTogether))
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } => {
            if parts.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:trigger-empty-compound-subject",
                ));
            }
            let mut out = Vec::new();
            let mut grouping = TriggerGrouping::EachOccurrence;
            for part in parts {
                let (mut sub_filters, sub_grouping) = lower_trigger_subject_list(part, ctx)?;
                grouping = merge_grouping(grouping, sub_grouping)?;
                out.append(&mut sub_filters);
            }
            Ok((out, grouping))
        }
        v2::SubjectRef::BothPairedCreatures => Ok((
            vec![
                ObjectFilter::self_object(),
                ObjectFilter::creature().with_flags(ObjectFilterFlags::PAIRED_WITH_SELF),
            ],
            TriggerGrouping::EachOccurrence,
        )),
        v2::SubjectRef::OneOfThem(_)
            if ctx.has_object_target
                || ctx.in_trigger
                || ctx.last_moved_binding.is_some()
                || ctx.delayed_tag_key.is_some() =>
        {
            Ok((
                vec![ObjectFilter::creature()],
                TriggerGrouping::EachOccurrence,
            ))
        }
        v2::SubjectRef::AnyTarget
        | v2::SubjectRef::AnyTargetCounted { .. }
        | v2::SubjectRef::TargetPlayer { .. }
        | v2::SubjectRef::TargetObject { .. }
        | v2::SubjectRef::Player(_)
        | v2::SubjectRef::AttackedPlayerOrPlaneswalker { .. }
        | v2::SubjectRef::HandOf(_)
        | v2::SubjectRef::OneOfThem(_)
        | v2::SubjectRef::PlayersDealtCombatDamageBy { .. }
        | v2::SubjectRef::PlayerWhoControls { .. }
        | v2::SubjectRef::PlayerWithCondition { .. }
        | v2::SubjectRef::TargetPlayersWithCondition { .. }
        | v2::SubjectRef::PlayerOtherThanController { .. }
        | v2::SubjectRef::TopCardOf(_)
        | v2::SubjectRef::BottomCardOf(_)
        | v2::SubjectRef::LastChosenCard
        | v2::SubjectRef::ExiledCardsUsedToCraft
        | v2::SubjectRef::LastDamageSourceController { .. }
        | v2::SubjectRef::DroppedCards
        | v2::SubjectRef::ClosestPermanentPointedTo
        | v2::SubjectRef::CardFromOutsideGame => {
            Err(LoweringError::Unsupported("v2:trigger-subject-kind"))
        }
    }
}

fn infer_cast_entry_kind(subject: &v2::SubjectRef) -> LowerResult<Option<CastEntryKind>> {
    match subject {
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
            if f.flags.contains(v2::FilterFlags::KICKED) {
                Ok(Some(CastEntryKind::Kicked))
            } else {
                Ok(None)
            }
        }
        _ => Ok(None),
    }
}

fn infer_subject_owner_relation(subject: &v2::SubjectRef) -> Option<PlayerRelation> {
    let filter = match subject {
        v2::SubjectRef::All(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Counted { filter: f, .. } => f.as_ref(),
        _ => return None,
    };
    if let Some(owner) = filter.owner.or(filter.controller) {
        return match owner {
            ControllerRelation::You | ControllerRelation::OwnerYou => {
                Some(PlayerRelation::Controller)
            }
            ControllerRelation::Opponent
            | ControllerRelation::Opponents
            | ControllerRelation::OwnerOpponent => Some(PlayerRelation::Opponent),
            ControllerRelation::NotYou => Some(PlayerRelation::OtherPlayer),
            _ => None,
        };
    }
    if let Some(zr) = filter.zones.first() {
        return match zr.owner {
            v2::ZoneOwner::You => Some(PlayerRelation::Controller),
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => Some(PlayerRelation::Opponent),
            v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => {
                Some(PlayerRelation::AnyParticipant)
            }
            _ => None,
        };
    }
    None
}

fn subject_is_creature_or_self(subject: &v2::SubjectRef) -> bool {
    match subject {
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::ThatCreature,
        ) => true,
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
            let types = f.all_types.union(f.any_types);
            types == AstCardTypeMask::CREATURE
        }
        v2::SubjectRef::Compound(parts) => parts.iter().all(subject_is_creature_or_self),
        _ => false,
    }
}

fn is_any_card_filter(f: &v2::ObjectFilter) -> bool {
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
        && !f.any_spell
        && !f.is_ability
}

fn is_simple_type_only_filter(f: &v2::ObjectFilter) -> bool {
    f.forbidden_types.is_empty()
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
        && f.predicates.is_empty()
}

pub(crate) fn trigger_event_is_stack_entry(ev: &v2::TriggerEvent) -> bool {
    match ev {
        v2::TriggerEvent::SpellCast { .. }
        | v2::TriggerEvent::PlayerCastsFirstSpellOfGame(_)
        | v2::TriggerEvent::SpellCopied { .. }
        | v2::TriggerEvent::AbilityActivated { .. }
        | v2::TriggerEvent::AbilityActivatedMatching { .. }
        | v2::TriggerEvent::ActivateKeywordAbility { .. }
        | v2::TriggerEvent::ActivateLoyaltyAbilityOf { .. }
        | v2::TriggerEvent::ActivateAbilityWithoutTap { .. }
        | v2::TriggerEvent::ActivateAbilityWithTap { .. }
        | v2::TriggerEvent::TriggeredAbilityCausedBy { .. } => true,
        v2::TriggerEvent::TargetsOnlySelf { source } => source.any_spell || source.is_ability,
        v2::TriggerEvent::PlayerAction { action, .. } => {
            matches!(
                action,
                v2::PlayerTriggerKind::ActivateExhaust
                    | v2::PlayerTriggerKind::LoyaltyAbilityActivated
            )
        }
        _ => false,
    }
}

fn try_extract_unique_max_player_stat(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<spellwake_engine::toolbox::PlayerExtremumStat>> {
    use spellwake_engine::toolbox::PlayerExtremumStat;
    match cond {
        v2::ConditionExpr::Compare {
            lhs,
            op: spellwake_oracle_compiler::ast::CompareOp::Gt,
            rhs,
        } => match (lhs.as_ref(), rhs.as_ref()) {
            (
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::AnyPlayer,
                    stat: lhs_stat,
                },
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::EachOtherPlayer,
                    stat: rhs_stat,
                },
            ) if lhs_stat == rhs_stat => match lhs_stat {
                spellwake_oracle_compiler::ast::PlayerStatKind::LifeTotal => {
                    Ok(Some(PlayerExtremumStat::LifeTotal))
                }
                spellwake_oracle_compiler::ast::PlayerStatKind::CardsInHand => {
                    Ok(Some(PlayerExtremumStat::CardsInHand))
                }
                _ => Ok(None),
            },
            _ => Ok(None),
        },
        v2::ConditionExpr::ControlsMoreThan {
            player: v2::PlayerRef::AnyPlayer,
            other: v2::PlayerRef::EachOtherPlayer,
            filter,
        } => {
            let ef = super::filter::lower_object_filter(filter, ctx)?;
            Ok(Some(PlayerExtremumStat::ControlledObjects(Box::new(ef))))
        }
        _ => Ok(None),
    }
}

fn is_implicit_or_battlefield_zone(zones: &[v2::ZoneRef]) -> bool {
    zones.is_empty()
        || matches!(
            zones,
            [v2::ZoneRef {
                zone: v2::ZoneKind::Battlefield,
                owner: v2::ZoneOwner::Default | v2::ZoneOwner::Any,
            }]
        )
}

fn extract_intervening_if_battlefield_filter(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> Option<spellwake_engine::program::ObjectFilter> {
    match cond {
        v2::ConditionExpr::Compare { lhs, .. } => match lhs.as_ref() {
            v2::ValueExpr::Count(flt) if is_implicit_or_battlefield_zone(&flt.zones) => {
                super::filter::lower_object_filter(flt, ctx).ok()
            }
            _ => None,
        },
        v2::ConditionExpr::SubjectMatches { subject, .. } => match subject.as_ref() {
            v2::SubjectRef::All(flt) | v2::SubjectRef::Group(flt) | v2::SubjectRef::Each(flt)
                if is_implicit_or_battlefield_zone(&flt.zones) =>
            {
                super::filter::lower_object_filter(flt, ctx).ok()
            }
            _ => None,
        },
        v2::ConditionExpr::Controls { player, filter, .. }
            if is_implicit_or_battlefield_zone(&filter.zones) =>
        {
            let lowered = super::filter::lower_object_filter(filter, ctx).ok()?;
            Some(match player {
                v2::PlayerRef::EachOtherOpponent => lowered.other_opposing(),
                _ => lowered,
            })
        }
        v2::ConditionExpr::TargetsFilter { filter, .. } => {
            super::filter::lower_object_filter(filter, ctx).ok()
        }
        v2::ConditionExpr::SubjectAttachedTo { subject, target }
            if is_implicit_or_battlefield_zone(&target.zones)
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::EnchantedCreature
                            | v2::AnaphoraRef::EnchantedPermanent
                            | v2::AnaphoraRef::EquippedCreature
                    )
                )
                || matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Group(f)
                        if f.flags.contains(v2::FilterFlags::ENCHANTED)
                            || f.flags.contains(v2::FilterFlags::EQUIPPED)
                ) =>
        {
            let lowered = super::filter::lower_object_filter(target, ctx).ok()?;
            if let spellwake_engine::program::ObjectFilter::Clause(mut c) = lowered
                && c.relation_predicate.is_none()
            {
                c.relation_predicate = Some(spellwake_engine::program::ObjectRelationPredicate {
                    property: spellwake_engine::program::SharedObjectProperty::AttachedBy,
                    reference: spellwake_engine::program::RelationReference::AttachedHost,
                    negated: false,
                    match_all: false,
                });
                Some(spellwake_engine::program::ObjectFilter::Clause(c))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn extract_attack_min_total_power(filter: &v2::ObjectFilter) -> Option<(u16, v2::ObjectFilter)> {
    use spellwake_oracle_compiler::ast;
    let is_sum_power = |e: &v2::ValueExpr| {
        matches!(
            e,
            v2::ValueExpr::AggregateStat {
                op: v2::AggregateOp::Sum,
                stat: ast::StatKind::Power,
                filter,
            } if filter.is_empty()
        )
    };
    let idx = filter.stat_bounds.iter().position(|sb| {
        sb.stat == ast::StatKind::Power
            && matches!(sb.op, ast::CompareOp::Ge | ast::CompareOp::Gt)
            && matches!(
                sb.value.as_ref(),
                v2::ValueExpr::Add(a, b) if is_sum_power(a) || is_sum_power(b)
            )
    })?;
    let mut cleaned = filter.clone();
    let sb = cleaned.stat_bounds.remove(idx);
    let v2::ValueExpr::Add(a, b) = *sb.value else {
        return None;
    };
    let bound_val = if is_sum_power(&b) { *a } else { *b };
    let v2::ValueExpr::Const(n) = bound_val else {
        return None;
    };
    let adjusted = match sb.op {
        ast::CompareOp::Ge => n,
        ast::CompareOp::Gt => n.saturating_add(1),
        _ => return None,
    };
    let min_total = u16::try_from(adjusted).ok()?;
    Some((min_total, cleaned))
}

fn intervening_if_references_linked_exile(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::Flag(v2::ConditionFlag::CardsExiledWithSelf) => true,
        v2::ConditionExpr::Compare { lhs, .. } => match lhs.as_ref() {
            v2::ValueExpr::Count(flt) => flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF),
            _ => false,
        },
        v2::ConditionExpr::And(a, b) => {
            intervening_if_references_linked_exile(a) || intervening_if_references_linked_exile(b)
        }
        _ => false,
    }
}
