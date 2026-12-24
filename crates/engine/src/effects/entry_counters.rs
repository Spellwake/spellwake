//! Entry counters are installed on the new incarnation before its first battlefield observation.
use super::*;
use super::{occurrence_flow::RulesSnapshot, permanent_counters::controlled_counter_multiplier};
use crate::program::EntryCounterAbility;

/// A token template may need history from before the token was created.
pub(super) fn definition_or_token_matches(
    program: &Program,
    matches: fn(&Program) -> bool,
) -> bool {
    matches(program)
        || program
            .triggered
            .iter()
            .map(|a| &a.body)
            .chain(program.activated.iter().map(|a| &a.body))
            .chain(match &program.kind {
                ProgramKind::Spell(s) => Some(&s.body),
                ProgramKind::Permanent(_) => None,
            })
            .flat_map(|b| &b.instructions)
            .any(|op| match op {
                Instruction::MutateObject(spec) => match &spec.op {
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateAndAttach { definition }
                        | crate::toolbox::TokenAttachOp::CreateAuraAttached { definition, .. }
                        | crate::toolbox::TokenAttachOp::CreateAuraAttachedToPlayer {
                            definition,
                            ..
                        },
                    ) => definition_or_token_matches(definition.program(), matches),
                    _ => false,
                },
                Instruction::CreateTokens { creations } => creations
                    .iter()
                    .any(|c| definition_or_token_matches(c.definition.program(), matches)),
                _ => false,
            })
}
pub(super) fn needs_damage_history(program: &Program) -> bool {
    definition_or_token_matches(program, |p| {
        p.entry_counter_abilities.iter().any(|a| {
            matches!(
                a,
                EntryCounterAbility::Bloodthirst(_) | EntryCounterAbility::BloodthirstX
            )
        })
    })
}

fn filter_uses_damage_pairs(filter: crate::program::ObjectFilter) -> bool {
    filter.has_flag(crate::program::ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN)
}

fn subject_uses_damage_pairs(subject: &crate::program::EffectSubject) -> bool {
    matches!(
        subject,
        crate::program::EffectSubject::Matching(filter)
            | crate::program::EffectSubject::TargetAndSameNameMatching(filter)
            if filter_uses_damage_pairs(*filter)
    )
}

fn value_expr_uses_damage_pairs(expr: &crate::program::ValueExpr) -> bool {
    use crate::program::{PlayerStatExpr, ValueExpr};
    match expr {
        ValueExpr::Count { filter, .. }
        | ValueExpr::OpponentMaxCount { filter, .. }
        | ValueExpr::OpponentMinCount { filter, .. }
        | ValueExpr::AnyPlayerMaxCount { filter, .. }
        | ValueExpr::DistinctColors { filter }
        | ValueExpr::Aggregate { filter, .. }
        | ValueExpr::StickerStatTotal { filter, .. }
        | ValueExpr::ZoneAggregate { filter, .. }
        | ValueExpr::ObjectMatches { filter, .. } => filter_uses_damage_pairs(**filter),
        ValueExpr::PlayerStat(
            PlayerStatExpr::PlayerControlsMost { filter, .. }
            | PlayerStatExpr::AttackedMatchingThisTurn { filter, .. }
            | PlayerStatExpr::ControlsGreatestStat { filter, .. }
            | PlayerStatExpr::GraveyardArrivalsMatchingThisTurn { filter, .. }
            | PlayerStatExpr::SacrificedMatchingThisTurn { filter, .. },
        ) => filter_uses_damage_pairs(**filter),
        ValueExpr::Scale { expr, .. } | ValueExpr::UnaryMath { expr, .. } => {
            value_expr_uses_damage_pairs(expr)
        }
        ValueExpr::Add(a, b) | ValueExpr::Sub(a, b) | ValueExpr::Mul(a, b) => {
            value_expr_uses_damage_pairs(a) || value_expr_uses_damage_pairs(b)
        }
        ValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            value_expr_uses_damage_pairs(left)
                || value_expr_uses_damage_pairs(right)
                || value_expr_uses_damage_pairs(then_value)
                || value_expr_uses_damage_pairs(else_value)
        }
        _ => false,
    }
}

fn condition_uses_damage_pairs(cond: &crate::program::ResolutionCondition) -> bool {
    value_expr_uses_damage_pairs(&cond.left) || value_expr_uses_damage_pairs(&cond.right)
}

fn condition_expr_uses_damage_pairs(cond: &crate::toolbox::ConditionExpr) -> bool {
    match cond {
        crate::toolbox::ConditionExpr::Resolution(c) => condition_uses_damage_pairs(c),
        crate::toolbox::ConditionExpr::Compare { left, right, .. } => {
            value_expr_uses_damage_pairs(left) || value_expr_uses_damage_pairs(right)
        }
        crate::toolbox::ConditionExpr::And(cs) | crate::toolbox::ConditionExpr::Or(cs) => {
            cs.iter().any(condition_expr_uses_damage_pairs)
        }
        crate::toolbox::ConditionExpr::Not(c) => condition_expr_uses_damage_pairs(c),
        _ => false,
    }
}

fn restriction_uses_damage_pairs(res: &crate::activated::ActivationRestriction) -> bool {
    use crate::activated::ActivationRestriction;
    match res {
        ActivationRestriction::Condition(c) => condition_expr_uses_damage_pairs(c),
        ActivationRestriction::All(list) => list.iter().any(restriction_uses_damage_pairs),
        _ => false,
    }
}

fn body_uses_damage_pairs(body: &crate::program::ExecutableBody) -> bool {
    let target_uses = match *body.target {
        BodyTarget::Object { filter, .. } => filter_uses_damage_pairs(filter),
        _ => false,
    };
    if let Some(modes) = body.triggered_modes()
        && modes.options.iter().any(body_uses_damage_pairs)
    {
        return true;
    }
    target_uses
        || body.instructions.iter().any(|op| match op {
            Instruction::ZoneOp(spec) => match &spec.source {
                crate::toolbox::ObjectQuery::ZoneScan { filter, .. }
                | crate::toolbox::ObjectQuery::Filtered { filter, .. }
                | crate::toolbox::ObjectQuery::BoundFiltered { filter, .. } => {
                    filter_uses_damage_pairs(**filter)
                }
                crate::toolbox::ObjectQuery::EffectSubject(subject) => {
                    subject_uses_damage_pairs(subject)
                }
                _ => false,
            },
            Instruction::MutateObject(spec) => match &spec.source {
                crate::toolbox::ObjectQuery::EffectSubject(subject) => {
                    subject_uses_damage_pairs(subject)
                }
                _ => false,
            },
            Instruction::ApplyContinuous(spec) => {
                let selector_uses = matches!(
                    &spec.selector,
                    Some(crate::toolbox::ObjectQuery::EffectSubject(subject))
                        if subject_uses_damage_pairs(subject)
                );
                let payload_uses = match &spec.payload {
                    crate::toolbox::ContinuousPayload::TemporaryRule(rule) => matches!(
                        rule.as_ref(),
                        crate::program::TemporaryRuleKind::TemporaryZoneReplacement {
                            ability, ..
                        } if zone_replacement_uses_damage_pairs(ability)
                    ),
                    crate::toolbox::ContinuousPayload::Static(static_ab) => {
                        static_uses_damage_pairs(static_ab)
                    }
                    _ => false,
                };
                selector_uses || payload_uses
            }
            Instruction::DealDamage(spec) => {
                let amount_uses = matches!(
                    &spec.amount,
                    crate::program::DamageAmountSpec::Expr(e)
                        | crate::program::DamageAmountSpec::HalfUnits(e)
                        | crate::program::DamageAmountSpec::PiUnits(e)
                        if value_expr_uses_damage_pairs(e)
                );
                let source_uses = match &spec.source {
                    crate::toolbox::DamageSourceQuery::Objects(q) => match q {
                        crate::toolbox::ObjectQuery::ZoneScan { filter, .. }
                        | crate::toolbox::ObjectQuery::Filtered { filter, .. }
                        | crate::toolbox::ObjectQuery::BoundFiltered { filter, .. } => {
                            filter_uses_damage_pairs(**filter)
                        }
                        crate::toolbox::ObjectQuery::EffectSubject(subject) => {
                            subject_uses_damage_pairs(subject)
                        }
                        _ => false,
                    },
                    crate::toolbox::DamageSourceQuery::EntrySource => false,
                };
                let recipient_uses = match &spec.recipients {
                    crate::toolbox::DamageTargetQuery::Objects(q)
                    | crate::toolbox::DamageTargetQuery::Both { objects: q, .. } => match q {
                        crate::toolbox::ObjectQuery::ZoneScan { filter, .. }
                        | crate::toolbox::ObjectQuery::Filtered { filter, .. }
                        | crate::toolbox::ObjectQuery::BoundFiltered { filter, .. } => {
                            filter_uses_damage_pairs(**filter)
                        }
                        crate::toolbox::ObjectQuery::EffectSubject(subject) => {
                            subject_uses_damage_pairs(subject)
                        }
                        _ => false,
                    },
                    crate::toolbox::DamageTargetQuery::Relative(rel) => matches!(
                        rel.as_ref(),
                        crate::program::DamageRecipientsRef::Group(
                            crate::program::DamageGroup::Filtered(f)
                                | crate::program::DamageGroup::FilteredAndPlayers { filter: f, .. }
                        ) if filter_uses_damage_pairs(*f)
                    ),
                    _ => false,
                };
                amount_uses || source_uses || recipient_uses
            }
            Instruction::ScheduleDelayedStepTrigger { body, .. }
            | Instruction::EmitReflexiveTrigger { body, .. }
            | Instruction::FixedTargetClause(body) => body_uses_damage_pairs(body),
            Instruction::ForEachPlayerQuery { body, .. } => body_uses_damage_pairs(body),
            Instruction::MutatePlayer(spec) => match &spec.op {
                crate::toolbox::PlayerMutation::OfferAnyPlayer {
                    cost_body,
                    paid_body,
                    declined_body,
                } => {
                    body_uses_damage_pairs(cost_body)
                        || body_uses_damage_pairs(paid_body)
                        || declined_body.as_deref().is_some_and(body_uses_damage_pairs)
                }
                _ => false,
            },
            Instruction::PromptChoice(spec) => {
                spec.option_branches.iter().any(body_uses_damage_pairs)
            }
            Instruction::ScheduleDelayedEventTrigger { trigger, body, .. } => {
                trigger_event_uses_damage_pairs(&trigger.event)
                    || trigger
                        .intervening_if
                        .as_ref()
                        .is_some_and(condition_expr_uses_damage_pairs)
                    || body_uses_damage_pairs(body)
            }
            Instruction::BranchCondition { condition, .. } => {
                condition_expr_uses_damage_pairs(condition)
            }
            _ => false,
        })
}

fn trigger_event_uses_damage_pairs(event: &crate::program::TriggerEvent) -> bool {
    match event {
        crate::program::TriggerEvent::Dies { mode, subject, .. } => {
            matches!(
                mode,
                crate::program::DiesTriggerMode::DamagedBySource
                    | crate::program::DiesTriggerMode::DamagedByAttachedHost
            ) || filter_uses_damage_pairs(*subject)
        }
        _ => false,
    }
}

fn static_uses_damage_pairs(ability: &crate::characteristics::StaticContinuousAbility) -> bool {
    use crate::characteristics::{
        CastPermissionRule, NumericExpression, StaticContinuousAbility, StaticDamageOp,
        StaticDamageRule, StaticModifierRule, StaticPart, StaticReplacementAction,
    };
    match ability {
        StaticContinuousAbility::EventReplacement {
            condition, action, ..
        } => {
            condition
                .as_deref()
                .is_some_and(condition_expr_uses_damage_pairs)
                || match action {
                    StaticReplacementAction::ReplaceWithBody { body, .. } => {
                        body_uses_damage_pairs(body)
                    }
                    StaticReplacementAction::ModifyAmount { add, .. } => {
                        value_expr_uses_damage_pairs(add)
                    }
                    _ => false,
                }
        }
        StaticContinuousAbility::DamageRule { rule, .. } => match rule {
            StaticDamageRule::ModifyDamage {
                op:
                    StaticDamageOp::AddExpr(e)
                    | StaticDamageOp::FloorToExpr(e)
                    | StaticDamageOp::PreventUpToExpr(e),
                ..
            } => value_expr_uses_damage_pairs(e),
            StaticDamageRule::ConditionalModifyDamage { condition, op, .. } => {
                condition_expr_uses_damage_pairs(condition)
                    || matches!(
                        op,
                        StaticDamageOp::AddExpr(e)
                        | StaticDamageOp::FloorToExpr(e)
                        | StaticDamageOp::PreventUpToExpr(e)
                            if value_expr_uses_damage_pairs(e)
                    )
            }
            _ => false,
        },
        StaticContinuousAbility::Modifier { rule, .. } => match rule {
            StaticModifierRule::ConditionalModifyLifeGain { condition, .. } => {
                condition_uses_damage_pairs(condition)
            }
            StaticModifierRule::OthersEnterWithCountersExpr { amount, .. } => {
                value_expr_uses_damage_pairs(amount)
            }
            _ => false,
        },
        StaticContinuousAbility::CastPermission {
            permission:
                CastPermissionRule::GraveyardSelfConditional { condition, .. }
                | CastPermissionRule::ExileSelfConditional { condition },
            ..
        } => condition_uses_damage_pairs(condition),
        StaticContinuousAbility::Battlefield { parts, .. } => {
            parts.0.iter().any(|part| match part {
                StaticPart::GrantActivated(ab)
                | StaticPart::GrantActivatedRestricted { ability: ab, .. } => {
                    body_uses_damage_pairs(&ab.body)
                }
                StaticPart::GrantTrigger(trig) => {
                    trigger_event_uses_damage_pairs(&trig.condition.event)
                        || trig
                            .condition
                            .intervening_if
                            .as_ref()
                            .is_some_and(condition_expr_uses_damage_pairs)
                        || body_uses_damage_pairs(&trig.body)
                }
                StaticPart::ModifyPT(pair) | StaticPart::SetPT(pair) => {
                    matches!(
                        &pair.power,
                        NumericExpression::Eval(e) if value_expr_uses_damage_pairs(e)
                    ) || matches!(
                        &pair.toughness,
                        NumericExpression::Eval(e) if value_expr_uses_damage_pairs(e)
                    )
                }
                _ => false,
            })
        }
        _ => false,
    }
}

fn zone_replacement_uses_damage_pairs(rep: &crate::program::ZoneReplacementAbility) -> bool {
    match &rep.subject {
        crate::program::ZoneReplacementSubject::DamagedBySourceThisTurn
        | crate::program::ZoneReplacementSubject::DamagedByMatchingThisTurn(_) => true,
        crate::program::ZoneReplacementSubject::Matching { filter, .. }
        | crate::program::ZoneReplacementSubject::MatchingNotCast { filter, .. } => {
            filter_uses_damage_pairs(**filter)
        }
        _ => false,
    }
}

fn program_tree_uses_damage_pairs(program: &Program) -> bool {
    let direct = definition_or_token_matches(program, |p| {
        p.triggered.iter().any(|ability| {
            trigger_event_uses_damage_pairs(&ability.condition.event)
                || ability
                    .condition
                    .intervening_if
                    .as_ref()
                    .is_some_and(condition_expr_uses_damage_pairs)
                || body_uses_damage_pairs(&ability.body)
        }) || p
            .activated
            .iter()
            .any(|ability| body_uses_damage_pairs(&ability.body))
            || p.activation_tables.modes.values().any(|modes| {
                modes.prefix.as_deref().is_some_and(body_uses_damage_pairs)
                    || modes.suffix.as_deref().is_some_and(body_uses_damage_pairs)
                    || modes.additional.iter().any(body_uses_damage_pairs)
            })
            || match &p.kind {
                ProgramKind::Spell(spell) => {
                    body_uses_damage_pairs(&spell.body)
                        || spell.modes.as_ref().is_some_and(|modes| {
                            modes.prefix.as_deref().is_some_and(body_uses_damage_pairs)
                                || modes.suffix.as_deref().is_some_and(body_uses_damage_pairs)
                                || modes.additional.iter().any(body_uses_damage_pairs)
                        })
                }
                ProgramKind::Permanent(_) => false,
            }
            || p.continuous
                .as_deref()
                .into_iter()
                .chain(&p.additional_battlefield_abilities)
                .any(static_uses_damage_pairs)
            || p.static_conditions
                .values()
                .any(condition_expr_uses_damage_pairs)
            || p.activation_tables
                .restrictions
                .values()
                .any(restriction_uses_damage_pairs)
            || p.conditional_cost.as_ref().is_some_and(|cc| match cc {
                crate::program::ConditionalCastCost::Alternative { condition, .. } => condition
                    .as_deref()
                    .is_some_and(condition_uses_damage_pairs),
                crate::program::ConditionalCastCost::Condition { condition, .. } => {
                    condition_uses_damage_pairs(condition)
                }
                _ => false,
            })
            || p.cast_timing.as_ref().is_some_and(|r| match r {
                crate::program::CastTimingRestriction::Condition(c) => {
                    condition_uses_damage_pairs(c)
                }
                _ => false,
            })
            || p.zone_replacements
                .iter()
                .any(zone_replacement_uses_damage_pairs)
    });
    if direct {
        return true;
    }
    let sub_programs = [
        program.nightbound_back.as_deref(),
        program.transform_back.as_deref(),
        program.modal_back.as_deref(),
        program.flip_back.as_deref(),
        program.prototype.as_deref(),
        program.adventure.as_deref(),
        program.prepare_spell.as_deref(),
        program.split.as_ref().map(|s| &s.right),
        program.siege_back.as_deref(),
        program.disturb.as_ref().map(|d| &d.back),
    ];
    sub_programs
        .into_iter()
        .flatten()
        .any(program_tree_uses_damage_pairs)
}

/// Whether this program (or any face/token it can create) reads `creature_damage_pairs`.
pub(super) fn needs_creature_damage_pairs(program: &Program) -> bool {
    program_tree_uses_damage_pairs(program)
}

fn value_expr_uses_damage_dealt_by(expr: &crate::program::ValueExpr) -> bool {
    use crate::program::{PlayerStatExpr, ValueExpr};
    match expr {
        ValueExpr::PlayerStat(PlayerStatExpr::DamageDealtThisTurn { .. }) => true,
        ValueExpr::Scale { expr, .. } | ValueExpr::UnaryMath { expr, .. } => {
            value_expr_uses_damage_dealt_by(expr)
        }
        ValueExpr::Add(a, b) | ValueExpr::Sub(a, b) | ValueExpr::Mul(a, b) => {
            value_expr_uses_damage_dealt_by(a) || value_expr_uses_damage_dealt_by(b)
        }
        ValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            value_expr_uses_damage_dealt_by(left)
                || value_expr_uses_damage_dealt_by(right)
                || value_expr_uses_damage_dealt_by(then_value)
                || value_expr_uses_damage_dealt_by(else_value)
        }
        _ => false,
    }
}

fn condition_uses_damage_dealt_by(cond: &crate::program::ResolutionCondition) -> bool {
    value_expr_uses_damage_dealt_by(&cond.left) || value_expr_uses_damage_dealt_by(&cond.right)
}

fn condition_expr_uses_damage_dealt_by(cond: &crate::toolbox::ConditionExpr) -> bool {
    match cond {
        crate::toolbox::ConditionExpr::Resolution(c) => condition_uses_damage_dealt_by(c),
        crate::toolbox::ConditionExpr::Compare { left, right, .. } => {
            value_expr_uses_damage_dealt_by(left) || value_expr_uses_damage_dealt_by(right)
        }
        crate::toolbox::ConditionExpr::And(cs) | crate::toolbox::ConditionExpr::Or(cs) => {
            cs.iter().any(condition_expr_uses_damage_dealt_by)
        }
        crate::toolbox::ConditionExpr::Not(c) => condition_expr_uses_damage_dealt_by(c),
        _ => false,
    }
}

fn restriction_uses_damage_dealt_by(res: &crate::activated::ActivationRestriction) -> bool {
    use crate::activated::ActivationRestriction;
    match res {
        ActivationRestriction::Condition(c) => condition_expr_uses_damage_dealt_by(c),
        ActivationRestriction::All(list) => list.iter().any(restriction_uses_damage_dealt_by),
        _ => false,
    }
}

fn static_uses_damage_dealt_by(ability: &crate::characteristics::StaticContinuousAbility) -> bool {
    use crate::characteristics::{
        CastPermissionRule, NumericExpression, StaticContinuousAbility, StaticDamageOp,
        StaticDamageRule, StaticModifierRule, StaticPart, StaticReplacementAction,
    };
    match ability {
        StaticContinuousAbility::EventReplacement { action, .. } => match action {
            StaticReplacementAction::ReplaceWithBody { body, .. } => {
                body_uses_damage_dealt_by(body)
            }
            StaticReplacementAction::ModifyAmount { add, .. } => {
                value_expr_uses_damage_dealt_by(add)
            }
            _ => false,
        },
        StaticContinuousAbility::DamageRule { rule, .. } => match rule {
            StaticDamageRule::ModifyDamage {
                op:
                    StaticDamageOp::AddExpr(e)
                    | StaticDamageOp::FloorToExpr(e)
                    | StaticDamageOp::PreventUpToExpr(e),
                ..
            } => value_expr_uses_damage_dealt_by(e),
            StaticDamageRule::ConditionalModifyDamage { condition, op, .. } => {
                condition_expr_uses_damage_dealt_by(condition)
                    || matches!(
                        op,
                        StaticDamageOp::AddExpr(e)
                        | StaticDamageOp::FloorToExpr(e)
                        | StaticDamageOp::PreventUpToExpr(e)
                            if value_expr_uses_damage_dealt_by(e)
                    )
            }
            _ => false,
        },
        StaticContinuousAbility::Modifier { rule, .. } => match rule {
            StaticModifierRule::ConditionalModifyLifeGain { condition, .. } => {
                condition_uses_damage_dealt_by(condition)
            }
            StaticModifierRule::OthersEnterWithCountersExpr { amount, .. } => {
                value_expr_uses_damage_dealt_by(amount)
            }
            _ => false,
        },
        StaticContinuousAbility::CastPermission {
            permission:
                CastPermissionRule::GraveyardSelfConditional { condition, .. }
                | CastPermissionRule::ExileSelfConditional { condition },
            ..
        } => condition_uses_damage_dealt_by(condition),
        StaticContinuousAbility::Battlefield { parts, .. } => {
            parts.0.iter().any(|part| match part {
                StaticPart::GrantActivated(ab)
                | StaticPart::GrantActivatedRestricted { ability: ab, .. } => {
                    body_uses_damage_dealt_by(&ab.body)
                }
                StaticPart::GrantTrigger(trig) => {
                    trig.condition
                        .intervening_if
                        .as_ref()
                        .is_some_and(condition_expr_uses_damage_dealt_by)
                        || body_uses_damage_dealt_by(&trig.body)
                }
                StaticPart::ModifyPT(pair) | StaticPart::SetPT(pair) => {
                    matches!(
                        &pair.power,
                        NumericExpression::Eval(e) if value_expr_uses_damage_dealt_by(e)
                    ) || matches!(
                        &pair.toughness,
                        NumericExpression::Eval(e) if value_expr_uses_damage_dealt_by(e)
                    )
                }
                _ => false,
            })
        }
        _ => false,
    }
}

fn body_uses_damage_dealt_by(body: &crate::program::ExecutableBody) -> bool {
    if let Some(modes) = body.triggered_modes()
        && modes.options.iter().any(body_uses_damage_dealt_by)
    {
        return true;
    }
    body.instructions.iter().any(|op| match op {
        Instruction::BranchCondition { condition, .. } => condition_expr_uses_damage_dealt_by(condition),
        Instruction::ForEachPlayerQuery { body, .. } => body_uses_damage_dealt_by(body),
        Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body, .. }
        | Instruction::FixedTargetClause(body) => body_uses_damage_dealt_by(body),
        Instruction::PromptChoice(spec) => {
            spec.option_branches.iter().any(body_uses_damage_dealt_by)
        }
        Instruction::DrawCards(spec) => value_expr_uses_damage_dealt_by(&spec.amount),
        Instruction::AdjustLife(spec) => match &spec.op {
            crate::toolbox::LifeOp::Gain(v)
            | crate::toolbox::LifeOp::Lose(v)
            | crate::toolbox::LifeOp::GainHalfUnits(v)
            | crate::toolbox::LifeOp::LoseHalfUnits(v)
            | crate::toolbox::LifeOp::Set(v)
            | crate::toolbox::LifeOp::Pay(v)
            | crate::toolbox::LifeOp::Drain { amount: v, .. } => value_expr_uses_damage_dealt_by(v),
            crate::toolbox::LifeOp::LoseHalf { .. }
            | crate::toolbox::LifeOp::ExchangeTotals { .. }
            | crate::toolbox::LifeOp::ExchangeWithStat { .. }
            | crate::toolbox::LifeOp::RedistributeTotals { .. } => false,
        },
        Instruction::DealDamage(spec) => {
            matches!(
                &spec.amount,
                crate::program::DamageAmountSpec::Expr(v)
                    | crate::program::DamageAmountSpec::HalfUnits(v)
                    | crate::program::DamageAmountSpec::PiUnits(v)
                    if value_expr_uses_damage_dealt_by(v)
            ) || matches!(
                &spec.recipients,
                crate::toolbox::DamageTargetQuery::Divided { total, .. } if value_expr_uses_damage_dealt_by(total)
            )
        }
        Instruction::MutatePlayer(spec) => match &spec.op {
            crate::toolbox::PlayerMutation::Counter { amount, .. }
            | crate::toolbox::PlayerMutation::BindResolutionX(amount) => {
                value_expr_uses_damage_dealt_by(amount)
            }
            crate::toolbox::PlayerMutation::OfferAnyPlayer {
                cost_body,
                paid_body,
                declined_body,
            } => {
                body_uses_damage_dealt_by(cost_body)
                    || body_uses_damage_dealt_by(paid_body)
                    || declined_body
                        .as_deref()
                        .is_some_and(body_uses_damage_dealt_by)
            }
            _ => false,
        },
        Instruction::MutateObject(spec) => match &spec.op {
            crate::toolbox::ObjectMutation::Counters(
                crate::toolbox::CounterOp::Add { amount, .. }
                | crate::toolbox::CounterOp::Remove { amount, .. }
                | crate::toolbox::CounterOp::Move {
                    amount: Some(amount),
                    ..
                },
            ) => value_expr_uses_damage_dealt_by(amount),
            _ => false,
        },
        Instruction::ApplyContinuous(spec) => match &spec.payload {
            crate::toolbox::ContinuousPayload::DynamicBoost {
                power, toughness, ..
            } => {
                value_expr_uses_damage_dealt_by(power) || value_expr_uses_damage_dealt_by(toughness)
            }
            _ => false,
        },
        Instruction::CreateTokens { creations } => creations
            .iter()
            .any(|c| value_expr_uses_damage_dealt_by(&c.amount)),
        _ => false,
    })
}

fn program_tree_uses_damage_dealt_by(program: &Program) -> bool {
    let direct = definition_or_token_matches(program, |p| {
        p.triggered.iter().any(|ability| {
            ability
                .condition
                .intervening_if
                .as_ref()
                .is_some_and(condition_expr_uses_damage_dealt_by)
                || body_uses_damage_dealt_by(&ability.body)
        }) || p
            .activated
            .iter()
            .any(|ability| body_uses_damage_dealt_by(&ability.body))
            || p.activation_tables.modes.values().any(|modes| {
                modes
                    .prefix
                    .as_deref()
                    .is_some_and(body_uses_damage_dealt_by)
                    || modes
                        .suffix
                        .as_deref()
                        .is_some_and(body_uses_damage_dealt_by)
                    || modes.additional.iter().any(body_uses_damage_dealt_by)
            })
            || match &p.kind {
                ProgramKind::Spell(spell) => {
                    body_uses_damage_dealt_by(&spell.body)
                        || spell.modes.as_ref().is_some_and(|modes| {
                            modes
                                .prefix
                                .as_deref()
                                .is_some_and(body_uses_damage_dealt_by)
                                || modes
                                    .suffix
                                    .as_deref()
                                    .is_some_and(body_uses_damage_dealt_by)
                                || modes.additional.iter().any(body_uses_damage_dealt_by)
                        })
                }
                ProgramKind::Permanent(_) => false,
            }
            || p.continuous
                .as_deref()
                .into_iter()
                .chain(&p.additional_battlefield_abilities)
                .any(static_uses_damage_dealt_by)
            || p.static_conditions
                .values()
                .any(condition_expr_uses_damage_dealt_by)
            || p.activation_tables
                .restrictions
                .values()
                .any(restriction_uses_damage_dealt_by)
            || p.activation_tables
                .cost_reductions
                .values()
                .any(value_expr_uses_damage_dealt_by)
            || p.activation_tables
                .mana_cost_reductions
                .values()
                .any(|(_, cond)| cond.as_ref().is_some_and(condition_uses_damage_dealt_by))
            || p.zone_replacement_extras.values().any(|extra| {
                extra
                    .followup_body
                    .as_deref()
                    .is_some_and(body_uses_damage_dealt_by)
            })
            || p.conditional_cost.as_ref().is_some_and(|cc| match cc {
                crate::program::ConditionalCastCost::Alternative { condition, .. } => condition
                    .as_deref()
                    .is_some_and(condition_uses_damage_dealt_by),
                _ => false,
            })
            || p.cast_timing.as_ref().is_some_and(|r| match r {
                crate::program::CastTimingRestriction::Condition(c) => {
                    condition_uses_damage_dealt_by(c)
                }
                _ => false,
            })
    });
    if direct {
        return true;
    }
    let sub_programs = [
        program.nightbound_back.as_deref(),
        program.transform_back.as_deref(),
        program.modal_back.as_deref(),
        program.flip_back.as_deref(),
        program.prototype.as_deref(),
        program.adventure.as_deref(),
        program.prepare_spell.as_deref(),
        program.split.as_ref().map(|s| &s.right),
        program.siege_back.as_deref(),
        program.disturb.as_ref().map(|d| &d.back),
    ];
    sub_programs
        .into_iter()
        .flatten()
        .any(program_tree_uses_damage_dealt_by)
}

/// Whether this program (or any face/token it can create) reads per-source `DamageDealtThisTurn`.
pub(super) fn needs_damage_dealt_by(program: &Program) -> bool {
    program_tree_uses_damage_dealt_by(program)
}

impl EffectWindow {
    /// Actual damage dealt to each player this turn in games with a printed bloodthirst ability.
    pub fn damage_to_players_this_turn(&self) -> Option<&BTreeMap<SeatId, RulesInteger>> {
        self.damage_to_players_this_turn.as_ref()
    }
    /// Loyalty counters on current permanent incarnations.
    pub fn loyalty_counters(&self) -> &BTreeMap<ObjectId, RulesInteger> {
        &self.characteristics.loyalty
    }
    /// Player designated to protect this current battle incarnation.
    pub fn battle_protector(&self, battle: ObjectId) -> Option<SeatId> {
        self.characteristics.battle_protectors.get(&battle).copied()
    }
    /// Lore counters on current permanent incarnations.
    pub fn lore_counters(&self) -> &BTreeMap<ObjectId, RulesInteger> {
        &self.characteristics.lore
    }
    /// Storage counters on live objects.
    pub fn storage_counters(&self) -> &BTreeMap<ObjectId, RulesInteger> {
        &self.characteristics.storage
    }
    /// Suspect counters by current incarnation.
    pub fn suspect_counters(&self) -> &BTreeMap<ObjectId, RulesInteger> {
        &self.characteristics.suspect_counters
    }
    /// Charge counters by current incarnation.
    pub fn charge_counters(&self) -> &BTreeMap<ObjectId, RulesInteger> {
        &self.characteristics.charge
    }

    fn granted_entry_taps(
        &self,
        before: &RulesSnapshot,
        object: ObjectId,
    ) -> Result<Vec<crate::land::EntryTap>, EffectError> {
        let previous = before.view();
        let has_rule = previous.evaluated.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.object != object
                && perm.active_battlefield_rules().any(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::OtherPermanentsEntryTap { .. },
                            ..
                        }
                    )
                })
        }) || self.temporary_rules.iter().any(|active| {
            self.active_temporary_static(active, &previous.evaluated)
                .is_some_and(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::OtherPermanentsEntryTap { .. },
                            ..
                        }
                    )
                })
        });
        if !has_rule {
            return Ok(Vec::new());
        }
        let evaluated_now = self.evaluated_characteristics()?;
        let mut granted = Vec::new();
        for perm in previous.evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield || perm.object == object {
                continue;
            }
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::OtherPermanentsEntryTap {
                            selector,
                            entry_tap,
                        },
                    ..
                } = ab
                    && crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        &evaluated_now,
                        perm.object,
                        perm_ctrl,
                        selector,
                        object,
                        &self.name_rules,
                    )
                {
                    granted.push(*entry_tap);
                }
            }
        }
        for active in &self.temporary_rules {
            let Some(crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::OtherPermanentsEntryTap {
                        selector,
                        entry_tap,
                    },
                ..
            }) = self.active_temporary_static(active, &previous.evaluated)
            else {
                continue;
            };
            let src = active.source_object.unwrap_or(object);
            if crate::characteristics::selector_matches_permanent(
                self.window.cards(),
                &evaluated_now,
                src,
                active.controller,
                selector,
                object,
                &self.name_rules,
            ) {
                granted.push(*entry_tap);
            }
        }
        Ok(granted)
    }

    fn pay_entry_tap_life(
        &mut self,
        before: &RulesSnapshot,
        object: ObjectId,
        controller: SeatId,
        amount: u8,
    ) -> Result<(), EffectError> {
        let settled_global = std::mem::take(&mut self.entry_life_payment_already_settled);
        let settled_obj = self.entry_life_payment_settled_objects.remove(&object);
        let mut declined = std::mem::take(&mut self.entry_declined_life_replacements);
        if let Some(obj_declined) = self
            .entry_declined_life_replacements_by_object
            .remove(&object)
        {
            declined.extend(obj_declined);
        }
        if settled_global || settled_obj {
            return Ok(());
        }
        let cost: RulesInteger = i64::from(amount).into();
        let evaluated = &before.view().evaluated;
        if !cost.is_positive() || !self.can_pay_life_at(evaluated, controller, &cost) {
            return Err(EffectError::InvalidCastResource);
        }
        if self.pay_life_exile_top_active(evaluated, controller, &cost)
            && let Some(needed) = cost.to_usize()
        {
            let top_ids: Vec<ObjectId> = self
                .window
                .cards()
                .library(controller)
                .iter()
                .take(needed)
                .copied()
                .collect();
            if top_ids.len() == needed {
                let (next_window, movements) =
                    self.window.exile_library_cards_for_replacement(&top_ids)?;
                self.window = next_window;
                self.pending_entry_exile_movements.extend(movements);
                return Ok(());
            }
        }
        let mut adjustments =
            BTreeMap::from([(controller, crate::life::LifeAdjustment::Lose(cost))]);
        let outcome = self.restrict_life_gains_with_mode(
            evaluated,
            &mut adjustments,
            &declined,
            Some(controller),
            false,
        )?;
        let changes = self
            .life
            .apply_adjustments(&adjustments)
            .map_err(|_| EffectError::InconsistentProgram)?;
        self.pending_entry_life_changes.extend(changes);
        self.pending_entry_life_replacements
            .extend(outcome.mandatory);
        Ok(())
    }

    fn apply_entry_status(
        &mut self,
        object: ObjectId,
        before: &RulesSnapshot,
        chosen_x: Option<&RulesInteger>,
    ) -> Result<bool, EffectError> {
        use crate::land::EntryTap;
        let has_entry_tap = self
            .copiable_program(object)
            .and_then(Program::permanent)
            .and_then(|p| p.entry_tap)
            .is_some();
        let mut tapped = false;
        let mut reveal_condition_met = false;
        if has_entry_tap {
            let current = self
                .current_characteristics(object)?
                .ok_or(EffectError::InconsistentProgram)?;
            if let Some(rule) = current.abilities.entry_tap {
                let controller = current.controller.ok_or(EffectError::InconsistentProgram)?;
                let previous = before.view();
                let lands =
                    previous.evaluated.objects.values().filter(|p| {
                        p.zone == ObjectZone::Battlefield && p.has_type(CardType::Land)
                    });
                let mut controlled = lands.clone().filter(|p| p.controller == Some(controller));
                let opponents_cached =
                    self.opponents_of_in(previous.window.participants(), controller);
                let opponents = || opponents_cached.clone();
                tapped = match rule {
                    EntryTap::ReadAhead { .. } => false,
                    EntryTap::Tribute(_) => {
                        if matches!(
                            self.entry_choices.get(&object).cloned(),
                            Some(crate::land::EntryChoice::OptionIndex(0))
                        ) {
                            self.characteristics.tribute_paid.insert(object);
                        }
                        false
                    }
                    EntryTap::Always => true,
                    EntryTap::AlwaysChooseColor => {
                        let chosen = self
                            .entry_color_choices
                            .get(&object)
                            .ok_or(EffectError::EntryColorChoiceRequired)?;
                        if *chosen == ManaType::Colourless {
                            return Err(EffectError::IllegalEntryColor);
                        }
                        true
                    }
                    EntryTap::AlwaysChooseColorExcept(excluded) => {
                        let chosen = self
                            .entry_color_choices
                            .get(&object)
                            .ok_or(EffectError::EntryColorChoiceRequired)?;
                        if *chosen == excluded || *chosen == ManaType::Colourless {
                            return Err(EffectError::IllegalEntryColor);
                        }
                        true
                    }
                    EntryTap::ChooseColor => {
                        let chosen = self
                            .entry_color_choices
                            .get(&object)
                            .ok_or(EffectError::EntryColorChoiceRequired)?;
                        if *chosen == ManaType::Colourless {
                            return Err(EffectError::IllegalEntryColor);
                        }
                        false
                    }
                    EntryTap::ChooseColorExcept(excluded) => {
                        let chosen = self
                            .entry_color_choices
                            .get(&object)
                            .ok_or(EffectError::EntryColorChoiceRequired)?;
                        if *chosen == excluded || *chosen == ManaType::Colourless {
                            return Err(EffectError::IllegalEntryColor);
                        }
                        false
                    }
                    EntryTap::ChooseProgramOptions { count } => {
                        let label_count = self
                            .copiable_program(object)
                            .map_or(0, |p| p.entry_choice_labels.len());
                        if count > 0 && label_count > 0 {
                            let Some(crate::land::EntryChoice::OptionIndex(idx)) =
                                self.entry_choices.get(&object).cloned()
                            else {
                                return Err(EffectError::SelectionRequired);
                            };
                            if usize::from(idx) >= label_count {
                                return Err(EffectError::IllegalTarget);
                            }
                            self.characteristics
                                .entry_option_choices
                                .insert(object, idx);
                            for ability in &current.printed_text.entry_counter_abilities {
                                if let EntryCounterAbility::OptionChoiceEffect(effects) = ability
                                    && let Some(effect) = effects.get(usize::from(idx))
                                {
                                    match effect {
                                        crate::program::EntryOptionEffect::ChooseColor(mana) => {
                                            self.entry_color_choices.insert(object, *mana);
                                            if let Some(color) = mana.color() {
                                                self.characteristics
                                                    .entry_color_choices
                                                    .insert(object, color);
                                            }
                                        }
                                        crate::program::EntryOptionEffect::ChooseColorMask(
                                            mask,
                                        ) => {
                                            self.characteristics
                                                .entry_color_masks
                                                .insert(object, *mask);
                                        }
                                        crate::program::EntryOptionEffect::ChooseCreatureType(
                                            ct,
                                        ) => {
                                            self.entry_creature_type_choices.insert(object, *ct);
                                        }
                                        crate::program::EntryOptionEffect::ChooseColorAndCreatureType(
                                            mana,
                                            ct,
                                        ) => {
                                            self.entry_color_choices.insert(object, *mana);
                                            if let Some(color) = mana.color() {
                                                self.characteristics
                                                    .entry_color_choices
                                                    .insert(object, color);
                                            }
                                            self.entry_creature_type_choices.insert(object, *ct);
                                        }
                                        crate::program::EntryOptionEffect::ChooseBorder(border) => {
                                            self.characteristics
                                                .entry_chosen_borders
                                                .insert(object, *border);
                                        }
                                        crate::program::EntryOptionEffect::PutCounters(_)
                                        | crate::program::EntryOptionEffect::ApplySelfParts(_) => {}
                                    }
                                }
                            }
                        }
                        false
                    }
                    EntryTap::ChoosePermanent {
                        optional,
                        attach_to_chosen,
                    } => {
                        let filter = self
                            .copiable_program(object)
                            .and_then(|p| p.entry_choice_filter.as_deref().copied());
                        let excluded = BTreeSet::new();
                        let eligible: Vec<ObjectId> = previous
                            .evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && p.object != object
                                    && filter.is_none_or(|f| {
                                        self.matches_object_filter(
                                            f,
                                            p,
                                            controller,
                                            Some(object),
                                            &excluded,
                                            &previous.evaluated,
                                        )
                                    })
                            })
                            .map(|p| p.object)
                            .collect();
                        let chosen = match self.entry_choices.get(&object).cloned() {
                            Some(crate::land::EntryChoice::Reveal(Some(id))) => {
                                if !eligible.contains(&id) {
                                    return Err(EffectError::IllegalTarget);
                                }
                                Some(id)
                            }
                            Some(crate::land::EntryChoice::Reveal(None)) => {
                                if !optional && !eligible.is_empty() {
                                    return Err(EffectError::IllegalTarget);
                                }
                                None
                            }
                            Some(crate::land::EntryChoice::OptionIndex(idx)) => {
                                let Some(&id) = eligible.get(usize::from(idx)) else {
                                    return Err(EffectError::IllegalTarget);
                                };
                                Some(id)
                            }
                            None if optional || eligible.is_empty() => None,
                            _ => return Err(EffectError::SelectionRequired),
                        };
                        if let Some(chosen_id) = chosen {
                            self.characteristics
                                .record_entry_chosen_permanent(object, chosen_id);
                            if let Some(donor_program) = self.copiable_program(chosen_id).cloned() {
                                self.characteristics
                                    .record_entry_chosen_permanent_snapshot(object, donor_program);
                            }
                            self.object_tags.set(
                                object,
                                crate::toolbox::TagKey::Label("as_enters_chosen".to_owned()),
                                crate::toolbox::TagValue::Object(chosen_id),
                            );
                            if attach_to_chosen {
                                self.characteristics.attach(
                                    object,
                                    TargetRef::Object(chosen_id),
                                    true,
                                )?;
                                self.queue_as_becomes_attached_choices_now(object);
                            }
                        }
                        false
                    }
                    EntryTap::ChooseLinkedExileCard { creature_only } => {
                        let eligible = self.linked_exile_choice_candidates(object, creature_only);
                        let chosen = match self.entry_choices.get(&object).cloned() {
                            Some(crate::land::EntryChoice::Reveal(Some(id))) => {
                                if !eligible.contains(&id) {
                                    return Err(EffectError::IllegalTarget);
                                }
                                Some(id)
                            }
                            None if eligible.is_empty() => None,
                            _ => return Err(EffectError::SelectionRequired),
                        };
                        if let Some(chosen_id) = chosen
                            && let Some(donor_program) = self
                                .window
                                .cards()
                                .get(chosen_id)
                                .and_then(|c| c.base_program(&self.programs).cloned())
                        {
                            self.characteristics
                                .record_entry_chosen_permanent(object, chosen_id);
                            self.characteristics
                                .record_entry_chosen_permanent_snapshot(object, donor_program);
                        }
                        false
                    }
                    EntryTap::ChooseOpponent => {
                        let Some(crate::land::EntryChoice::Opponent(player)) =
                            self.entry_choices.get(&object).cloned()
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if !opponents()?.contains(&player) {
                            return Err(EffectError::IllegalTarget);
                        }
                        self.characteristics
                            .entry_player_choices
                            .insert(object, player);
                        false
                    }
                    EntryTap::ChoosePlayer => {
                        let Some(crate::land::EntryChoice::Opponent(player)) =
                            self.entry_choices.get(&object).cloned()
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if !previous.window.participants().contains(&player) {
                            return Err(EffectError::IllegalTarget);
                        }
                        self.characteristics
                            .entry_player_choices
                            .insert(object, player);
                        false
                    }
                    EntryTap::ChooseCardType
                    | EntryTap::ChooseBasicLandType
                    | EntryTap::ChooseOddOrEven
                    | EntryTap::ChooseKhansOrDragons
                    | EntryTap::ChooseOptions(_)
                    | EntryTap::Unleash
                    | EntryTap::Riot => {
                        let Some(crate::land::EntryChoice::OptionIndex(idx)) =
                            self.entry_choices.get(&object).cloned()
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if !rule
                            .option_labels()
                            .is_some_and(|labels| usize::from(idx) < labels.len())
                        {
                            return Err(EffectError::IllegalTarget);
                        }
                        self.characteristics
                            .entry_option_choices
                            .insert(object, idx);
                        if let EntryTap::ChooseOptions(opts) = rule {
                            if let Some(n) = opts
                                .get(usize::from(idx))
                                .and_then(|label| label.parse::<u32>().ok())
                            {
                                self.characteristics.entry_chosen_numbers.insert(object, n);
                            }
                            for ability in &current.printed_text.entry_counter_abilities {
                                if let EntryCounterAbility::OptionChoiceEffect(effects) = ability
                                    && let Some(effect) = effects.get(usize::from(idx))
                                {
                                    match effect {
                                        crate::program::EntryOptionEffect::ChooseColor(mana) => {
                                            self.entry_color_choices.insert(object, *mana);
                                            if let Some(color) = mana.color() {
                                                self.characteristics
                                                    .entry_color_choices
                                                    .insert(object, color);
                                            }
                                        }
                                        crate::program::EntryOptionEffect::ChooseColorMask(
                                            mask,
                                        ) => {
                                            self.characteristics
                                                .entry_color_masks
                                                .insert(object, *mask);
                                        }
                                        crate::program::EntryOptionEffect::ChooseCreatureType(
                                            ct,
                                        ) => {
                                            self.entry_creature_type_choices.insert(object, *ct);
                                        }
                                        crate::program::EntryOptionEffect::ChooseColorAndCreatureType(
                                            mana,
                                            ct,
                                        ) => {
                                            self.entry_color_choices.insert(object, *mana);
                                            if let Some(color) = mana.color() {
                                                self.characteristics
                                                    .entry_color_choices
                                                    .insert(object, color);
                                            }
                                            self.entry_creature_type_choices.insert(object, *ct);
                                        }
                                        crate::program::EntryOptionEffect::ChooseBorder(border) => {
                                            self.characteristics
                                                .entry_chosen_borders
                                                .insert(object, *border);
                                        }
                                        crate::program::EntryOptionEffect::PutCounters(_)
                                        | crate::program::EntryOptionEffect::ApplySelfParts(_) => {}
                                    }
                                }
                            }
                        }
                        false
                    }
                    EntryTap::ChooseModalFace => {
                        if let Some(crate::land::EntryChoice::OptionIndex(idx)) =
                            self.entry_choices.get(&object).cloned()
                        {
                            if idx >= 2 {
                                return Err(EffectError::IllegalTarget);
                            }
                            if idx == 1 {
                                self.window.enter_transformed(object)?;
                            }
                        }
                        false
                    }
                    EntryTap::ChosenOpponentControls => {
                        if let Some(crate::land::EntryChoice::Opponent(player)) =
                            self.entry_choices.remove(&object)
                        {
                            self.window.set_entering_controller(object, player)?;
                        } else if !opponents()?.is_empty() {
                            return Err(EffectError::SelectionRequired);
                        }
                        false
                    }
                    EntryTap::ChooseCardName
                    | EntryTap::ChooseNonlandCardName
                    | EntryTap::ChooseCreatureCardName => {
                        let Some(crate::land::EntryChoice::CardName(index)) =
                            self.entry_choices.get(&object).cloned()
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if let Some(card_name) = self.resolve_entry_card_name(object, index) {
                            self.characteristics
                                .named_cards
                                .insert(object, card_name.as_str().to_owned());
                        }
                        false
                    }
                    EntryTap::ChooseText(_) => {
                        let Some(crate::land::EntryChoice::Text(text)) =
                            self.entry_choices.get(&object).cloned()
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if text.trim().is_empty() {
                            return Err(EffectError::IllegalTarget);
                        }
                        self.characteristics.record_entry_chosen_text(object, text);
                        false
                    }
                    EntryTap::ChooseCreatureType => {
                        let chosen = self
                            .entry_creature_type_choices
                            .get(&object)
                            .ok_or(EffectError::SelectionRequired)?;
                        if self.creature_vocabulary.label(*chosen).is_none() {
                            return Err(EffectError::IllegalTarget);
                        }
                        false
                    }
                    EntryTap::SiegeProtector => {
                        let Some(crate::land::EntryChoice::Opponent(player)) =
                            self.entry_choices.remove(&object)
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if !opponents()?.contains(&player) {
                            return Err(EffectError::IllegalTarget);
                        }
                        self.characteristics
                            .battle_protectors
                            .insert(object, player);
                        false
                    }
                    EntryTap::ChooseTwoPlayers => {
                        let Some(crate::land::EntryChoice::Players(players)) =
                            self.entry_choices.remove(&object)
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if !self.valid_distinct_players(players) {
                            return Err(EffectError::IllegalTarget);
                        }
                        self.characteristics
                            .chosen_entry_players
                            .insert(object, players);
                        false
                    }
                    EntryTap::UnlessTwoOtherLands => controlled.count() < 2,
                    EntryTap::UnlessTwoOrFewerOtherLands => controlled.count() > 2,
                    EntryTap::UnlessTwoBasicLands => {
                        controlled
                            .filter(|p| {
                                p.current_supertypes
                                    .contains(&crate::program::Supertype::Basic)
                            })
                            .count()
                            < 2
                    }
                    EntryTap::UnlessLandType(a, b) => !controlled.any(|p| {
                        p.current_land_subtypes.contains(&a.land_type())
                            || p.current_land_subtypes.contains(&b.land_type())
                    }),
                    EntryTap::UnlessRevealHandSubtype {
                        subtype,
                        or_control,
                    } => {
                        let counter_reward_only = current
                            .printed_text
                            .entry_counter_abilities
                            .iter()
                            .any(|a| {
                                matches!(a, EntryCounterAbility::RevealOrControlCounter { .. })
                            });
                        if or_control
                            && previous.evaluated.objects.values().any(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && p.controller == Some(controller)
                                    && p.current_creature_subtypes.contains(&subtype)
                            })
                        {
                            self.entry_choices.remove(&object);
                            reveal_condition_met = true;
                            false
                        } else {
                            let revealed = match self.entry_choices.remove(&object) {
                                Some(crate::land::EntryChoice::Reveal(revealed)) => revealed,
                                None if self.entry_color_choices.contains_key(&object) => None,
                                _ => return Err(EffectError::SelectionRequired),
                            };
                            if let Some(revealed) = revealed {
                                let card = previous
                                    .cards
                                    .get(revealed)
                                    .ok_or(EffectError::IllegalTarget)?;
                                let current_card = self
                                    .window
                                    .cards()
                                    .get(revealed)
                                    .ok_or(EffectError::IllegalTarget)?;
                                let characteristics = previous
                                    .evaluated
                                    .get(revealed)
                                    .ok_or(EffectError::IllegalTarget)?;
                                if card.card_id().is_none()
                                    || card.zone() != ObjectZone::Hand(controller)
                                    || current_card.zone() != ObjectZone::Hand(controller)
                                    || !characteristics.current_creature_subtypes.contains(&subtype)
                                {
                                    return Err(EffectError::IllegalTarget);
                                }
                                self.pending_entry_reveals.push(card.clone());
                                reveal_condition_met = true;
                                false
                            } else {
                                !counter_reward_only
                            }
                        }
                    }
                    EntryTap::UnlessRevealHandLandType(a, b) => {
                        let Some(crate::land::EntryChoice::Reveal(revealed)) =
                            self.entry_choices.remove(&object)
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if let Some(revealed) = revealed {
                            let card = previous
                                .cards
                                .get(revealed)
                                .ok_or(EffectError::IllegalTarget)?;
                            let current_card = self
                                .window
                                .cards()
                                .get(revealed)
                                .ok_or(EffectError::IllegalTarget)?;
                            let characteristics = previous
                                .evaluated
                                .get(revealed)
                                .ok_or(EffectError::IllegalTarget)?;
                            if card.card_id().is_none()
                                || card.zone() != ObjectZone::Hand(controller)
                                || current_card.zone() != ObjectZone::Hand(controller)
                                || !characteristics.has_type(CardType::Land)
                                || !(characteristics
                                    .current_land_subtypes
                                    .contains(&a.land_type())
                                    || characteristics
                                        .current_land_subtypes
                                        .contains(&b.land_type()))
                            {
                                return Err(EffectError::IllegalTarget);
                            }
                            self.pending_entry_reveals.push(card.clone());
                            false
                        } else {
                            true
                        }
                    }
                    EntryTap::UnlessTwoOpponents => opponents()?.len() < 2,
                    EntryTap::UnlessOpponentLandsEight => {
                        let opponents = opponents()?;
                        lands
                            .filter(|p| p.controller.is_some_and(|seat| opponents.contains(&seat)))
                            .count()
                            < 8
                    }
                    EntryTap::UnlessPlayerLifeThirteenOrLess => {
                        !previous.window.participants().iter().any(|seat| {
                            previous
                                .life
                                .get(*seat)
                                .is_some_and(|life| *life <= 13.into())
                        })
                    }
                    EntryTap::UnlessPayLife(amount) => {
                        let Some(crate::land::EntryChoice::PayLife(pay)) =
                            self.entry_choices.remove(&object)
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        if pay {
                            self.pay_entry_tap_life(before, object, controller, amount)?;
                            false
                        } else {
                            true
                        }
                    }
                    EntryTap::MayEnterTapped => {
                        let Some(crate::land::EntryChoice::OptionIndex(idx)) =
                            self.entry_choices.remove(&object)
                        else {
                            return Err(EffectError::SelectionRequired);
                        };
                        match idx {
                            0 => false,
                            1 => {
                                let riders = self
                                    .copiable_program(object)
                                    .map(|p| p.entry_tap_riders.clone())
                                    .unwrap_or_default();
                                for rider in riders {
                                    match rider {
                                        crate::land::EntryTapRider::GainPlayerCounters {
                                            kind,
                                            amount,
                                        } => {
                                            let current = self.evaluated_characteristics()?;
                                            if !self.player_counter_prevented(
                                                &current, controller, kind,
                                            )? {
                                                let delta: RulesInteger = i64::from(amount).into();
                                                match kind {
                                                    crate::effects::CounterKind::Poison => {
                                                        let before =
                                                            self.poison_counters(controller);
                                                        let after = before.plus(&delta);
                                                        self.set_poison_counters(controller, after);
                                                    }
                                                    crate::effects::CounterKind::Experience => {
                                                        let before =
                                                            self.experience_counters(controller);
                                                        let after = before.plus(&delta);
                                                        self.characteristics
                                                            .experience
                                                            .insert(controller, after);
                                                    }
                                                    crate::effects::CounterKind::Energy
                                                    | crate::effects::CounterKind::Rad
                                                    | crate::effects::CounterKind::Acorn
                                                    | crate::effects::CounterKind::Custom(_) => {
                                                        let before = self.player_counters_of_kind(
                                                            controller, kind,
                                                        );
                                                        let after = before.plus(&delta);
                                                        self.characteristics
                                                            .player_counters
                                                            .entry(kind)
                                                            .or_default()
                                                            .insert(controller, after);
                                                    }
                                                    _ => {
                                                        return Err(
                                                            EffectError::InconsistentProgram,
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                        crate::land::EntryTapRider::GainLife(amount) => {
                                            let current = self.evaluated_characteristics()?;
                                            if !self
                                                .life_gain_prohibitions(&current)?
                                                .contains(&controller)
                                                && !self
                                                    .life_total_cant_change_players(&current)
                                                    .contains(&controller)
                                            {
                                                let delta: RulesInteger = i64::from(amount).into();
                                                let changes = self
                                                    .life
                                                    .apply_adjustments(&BTreeMap::from([(
                                                        controller,
                                                        crate::life::LifeAdjustment::Gain(
                                                            delta.clone(),
                                                        ),
                                                    )]))
                                                    .map_err(|_| {
                                                        EffectError::InconsistentProgram
                                                    })?;
                                                self.pending_entry_life_changes.extend(changes);
                                                let gained = self
                                                    .characteristics
                                                    .life_gained_this_turn
                                                    .entry(controller)
                                                    .or_insert_with(|| 0.into());
                                                *gained = gained.plus(&delta);
                                            }
                                        }
                                        crate::land::EntryTapRider::LoseLife(amount) => {
                                            let current = self.evaluated_characteristics()?;
                                            if !self
                                                .life_total_cant_change_players(&current)
                                                .contains(&controller)
                                                && !self
                                                    .life_loss_prohibitions()
                                                    .contains(&controller)
                                            {
                                                let delta: RulesInteger = i64::from(amount).into();
                                                let changes = self
                                                    .life
                                                    .apply_adjustments(&BTreeMap::from([(
                                                        controller,
                                                        crate::life::LifeAdjustment::Lose(
                                                            delta.clone(),
                                                        ),
                                                    )]))
                                                    .map_err(|_| {
                                                        EffectError::InconsistentProgram
                                                    })?;
                                                self.pending_entry_life_changes.extend(changes);
                                                let lost = self
                                                    .characteristics
                                                    .life_lost_this_turn
                                                    .entry(controller)
                                                    .or_insert_with(|| 0.into());
                                                *lost = lost.plus(&delta);
                                            }
                                        }
                                    }
                                }
                                true
                            }
                            _ => return Err(EffectError::IllegalTarget),
                        }
                    }
                };
            }
        }
        let land_abilities_stripped =
            self.entering_land_loses_printed_abilities(&before.view().evaluated, object);
        if !tapped
            && !land_abilities_stripped
            && self
                .copiable_program(object)
                .is_some_and(|p| p.enters_tapped_independent)
        {
            tapped = true;
        }
        if !land_abilities_stripped
            && let Some(amount) = self
                .copiable_program(object)
                .and_then(Program::permanent)
                .and_then(|p| p.entry_tap_unless_pay_life)
        {
            let pay = self.entry_pay_life_choices.remove(&object).unwrap_or(false);
            if pay {
                let controller = self
                    .window
                    .cards()
                    .get(object)
                    .and_then(GameObject::controller)
                    .ok_or(EffectError::InconsistentProgram)?;
                self.pay_entry_tap_life(before, object, controller, amount)?;
            } else {
                tapped = true;
            }
        }
        let granted_taps = self.granted_entry_taps(before, object)?;
        for granted in &granted_taps {
            match *granted {
                EntryTap::Always
                | EntryTap::AlwaysChooseColor
                | EntryTap::AlwaysChooseColorExcept(_) => {
                    tapped = true;
                }
                EntryTap::Tribute(_) => {
                    if matches!(
                        self.entry_choices.get(&object).cloned(),
                        Some(crate::land::EntryChoice::OptionIndex(0))
                    ) {
                        self.characteristics.tribute_paid.insert(object);
                    }
                }
                EntryTap::Riot | EntryTap::Unleash => {
                    if let Some(crate::land::EntryChoice::OptionIndex(idx)) =
                        self.entry_choices.get(&object).cloned()
                    {
                        if idx >= 2 {
                            return Err(EffectError::IllegalTarget);
                        }
                        self.characteristics
                            .entry_option_choices
                            .insert(object, idx);
                    }
                }
                _ => {}
            }
        }
        if !tapped
            && let Some(cond) = self
                .copiable_program(object)
                .and_then(|p| p.entry_tap_unless.as_deref())
                .cloned()
            && let Some(current) = self.current_characteristics(object)?
            && let Some(controller) = current.controller
        {
            let previous = before.view();
            let ctx = crate::characteristics::WorldEvalCtx {
                active_player: previous.window.active_player(),
                step: self.current_step,
                participants: previous.window.participants(),
                life: Some(previous.life),
                combat: self.combat.as_ref(),
                cards: previous.cards,
                programs: &self.programs,
                state: &self.characteristics,
                objects: &previous.evaluated.objects,
                source: object,
                controller,
                name_rules: &self.name_rules,
                trigger_subject: None,
                related_player: None,
                defending_player: None,
                mana: Some(&self.mana),
            };
            let resolved_cond = match chosen_x {
                Some(x) => cond.substitute_chosen_x(x),
                None => cond.substitute_chosen_x(&RulesInteger::from(0)),
            };
            if !crate::characteristics::eval_world_condition(&ctx, &resolved_cond) {
                tapped = true;
            }
        }
        if !tapped {
            let previous = before.view();
            let has_others_tapped_rule = previous.evaluated.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield
                    && perm.object != object
                    && Self::permanent_has_restriction(perm, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::OthersEnterTapped(_)
                        )
                    })
            }) || self.temporary_rules.iter().any(|active| {
                self.active_temporary_static(active, &previous.evaluated)
                    .is_some_and(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Restriction {
                                rule: crate::characteristics::StaticRestriction::OthersEnterTapped(
                                    _
                                ),
                                ..
                            }
                        )
                    })
            });
            if has_others_tapped_rule {
                let mut evaluated_now = self.evaluated_characteristics()?;
                // CR 614.12: Static abilities on the entering permanent that depend on battlefield
                // devotion (e.g. Theros Gods) look at the battlefield *before* the permanent enters,
                // excluding the entering permanent's own mana symbols.
                if let Some(entering) = evaluated_now.get(object).cloned()
                    && entering.is_creature()
                    && let Some(ctrl) = entering.controller
                {
                    // CR 614.12: Inspect the entering permanent's printed static abilities (unless
                    // stripped in Layer 6) rather than `active_battlefield_rules()`, because
                    // `evaluation.rs` disables devotion-gated abilities using post-entry devotion.
                    let strips_creature_on_lookahead = !entering.abilities.layer6_all_removed
                        && entering
                            .printed_text
                            .continuous
                            .as_deref()
                            .into_iter()
                            .chain(&entering.printed_text.additional_battlefield_abilities)
                            .any(|ab| {
                                let crate::characteristics::StaticContinuousAbility::Battlefield {
                                    id,
                                    selector,
                                    parts,
                                    ..
                                } = ab
                                else {
                                    return false;
                                };
                                let removes_creature = parts.0.iter().any(|p| {
                                    matches!(
                                        p,
                                        crate::characteristics::StaticPart::Type(tc)
                                            if matches!(
                                                &tc.types,
                                                crate::characteristics::TypeOperation::Remove(rem)
                                                    if rem.contains(&CardType::Creature)
                                            )
                                    )
                                });
                                if !removes_creature {
                                    return false;
                                }
                                if let Some((color, minimum)) = selector.devotion_below {
                                    let mut prev_devotion: RulesInteger = 0.into();
                                    for perm in previous.evaluated.objects.values() {
                                        if perm.zone == ObjectZone::Battlefield
                                            && perm.controller == Some(ctrl)
                                            && perm.object != object
                                            && let Some(count) =
                                                perm.defined.colored_mana_symbols.get(&color)
                                        {
                                            prev_devotion = prev_devotion.plus(count);
                                        }
                                    }
                                    prev_devotion = prev_devotion.plus(&RulesInteger::from_usize(
                                        crate::characteristics::devotion_bonus_for(
                                            ctrl,
                                            &previous.evaluated.objects,
                                        ),
                                    ));
                                    return prev_devotion < i64::from(minimum).into();
                                }
                                if let Some(cond) = &selector.source_condition {
                                    return self.eval_static_source_condition_at(
                                        &previous.evaluated,
                                        cond,
                                        Some(object),
                                        ctrl,
                                        None,
                                    );
                                }
                                if let Some(cond) = entering.printed_text.static_conditions.get(id)
                                {
                                    return self.eval_static_source_condition_at(
                                        &previous.evaluated,
                                        cond,
                                        Some(object),
                                        ctrl,
                                        None,
                                    );
                                }
                                false
                            });
                    if strips_creature_on_lookahead
                        && let Some(mut_entering) = evaluated_now.objects.get_mut(&object)
                    {
                        mut_entering.current_types.remove(&CardType::Creature);
                    }
                }
                tapped = previous.evaluated.objects.values().any(|perm| {
                    if perm.zone != ObjectZone::Battlefield || perm.object == object {
                        return false;
                    }
                    let Some(perm_ctrl) = perm.controller else {
                        return false;
                    };
                    Self::permanent_has_restriction(perm, |rule| {
                        if let crate::characteristics::StaticRestriction::OthersEnterTapped(
                            selector,
                        ) = rule
                        {
                            crate::characteristics::selector_matches_permanent(
                                self.window.cards(),
                                &evaluated_now,
                                perm.object,
                                perm_ctrl,
                                selector,
                                object,
                                &self.name_rules,
                            )
                        } else {
                            false
                        }
                    })
                }) || self.temporary_rules.iter().any(|active| {
                    let Some(crate::characteristics::StaticContinuousAbility::Restriction {
                        rule:
                            crate::characteristics::StaticRestriction::OthersEnterTapped(selector),
                        ..
                    }) = self.active_temporary_static(active, &previous.evaluated)
                    else {
                        return false;
                    };
                    let src = active.source_object.unwrap_or(object);
                    crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        &evaluated_now,
                        src,
                        active.controller,
                        selector,
                        object,
                        &self.name_rules,
                    )
                });
            }
        }
        if tapped {
            let previous = before.view();
            let has_enter_untapped_rule = previous.evaluated.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield
                    && Self::permanent_has_restriction(perm, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::EnterUntapped(_)
                        )
                    })
            }) || self.temporary_rules.iter().any(|active| {
                self.active_temporary_static(active, &previous.evaluated)
                    .is_some_and(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Restriction {
                                rule: crate::characteristics::StaticRestriction::EnterUntapped(_),
                                ..
                            }
                        )
                    })
            });
            if has_enter_untapped_rule {
                let evaluated_now = self.evaluated_characteristics()?;
                let forced_untapped = previous.evaluated.objects.values().any(|perm| {
                    if perm.zone != ObjectZone::Battlefield {
                        return false;
                    }
                    let Some(perm_ctrl) = perm.controller else {
                        return false;
                    };
                    Self::permanent_has_restriction(perm, |rule| {
                        if let crate::characteristics::StaticRestriction::EnterUntapped(selector) =
                            rule
                        {
                            crate::characteristics::selector_matches_permanent(
                                self.window.cards(),
                                &evaluated_now,
                                perm.object,
                                perm_ctrl,
                                selector,
                                object,
                                &self.name_rules,
                            )
                        } else {
                            false
                        }
                    })
                }) || self.temporary_rules.iter().any(|active| {
                    let Some(crate::characteristics::StaticContinuousAbility::Restriction {
                        rule: crate::characteristics::StaticRestriction::EnterUntapped(selector),
                        ..
                    }) = self.active_temporary_static(active, &previous.evaluated)
                    else {
                        return false;
                    };
                    let src = active.source_object.unwrap_or(object);
                    crate::characteristics::selector_matches_permanent(
                        self.window.cards(),
                        &evaluated_now,
                        src,
                        active.controller,
                        selector,
                        object,
                        &self.name_rules,
                    )
                });
                if forced_untapped {
                    tapped = false;
                }
            }
        }
        let mut enters_attacking_by_rule = false;
        {
            let previous = before.view();
            let has_others_tapped_and_attacking = previous.evaluated.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield
                    && perm.object != object
                    && Self::permanent_has_restriction(perm, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::OthersEnterTappedAndAttacking { .. }
                        )
                    })
            }) || self.temporary_rules.iter().any(|active| {
                self.active_temporary_static(active, &previous.evaluated)
                    .is_some_and(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Restriction {
                                rule: crate::characteristics::StaticRestriction::OthersEnterTappedAndAttacking { .. },
                                ..
                            }
                        )
                    })
            });
            if has_others_tapped_and_attacking {
                let evaluated_now = self.evaluated_characteristics()?;
                let matched_battlefield = previous.evaluated.objects.values().any(|perm| {
                    if perm.zone != ObjectZone::Battlefield || perm.object == object {
                        return false;
                    }
                    let Some(perm_ctrl) = perm.controller else {
                        return false;
                    };
                    Self::permanent_has_restriction(perm, |rule| {
                        let crate::characteristics::StaticRestriction::OthersEnterTappedAndAttacking {
                            selector,
                            condition,
                        } = rule
                        else {
                            return false;
                        };
                        let cond_ok = condition.as_deref().is_none_or(|cond| {
                            self.eval_static_source_condition_at(
                                &previous.evaluated,
                                cond,
                                Some(perm.object),
                                perm_ctrl,
                                None,
                            )
                        });
                        cond_ok
                            && crate::characteristics::selector_matches_permanent(
                                self.window.cards(),
                                &evaluated_now,
                                perm.object,
                                perm_ctrl,
                                selector,
                                object,
                                &self.name_rules,
                            )
                    })
                });
                let matched_temp = self.temporary_rules.iter().any(|active| {
                    let Some(crate::characteristics::StaticContinuousAbility::Restriction {
                        rule:
                            crate::characteristics::StaticRestriction::OthersEnterTappedAndAttacking {
                                selector,
                                condition,
                            },
                        ..
                    }) = self.active_temporary_static(active, &previous.evaluated)
                    else {
                        return false;
                    };
                    let src = active.source_object.unwrap_or(object);
                    let cond_ok = condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            &previous.evaluated,
                            cond,
                            active.source_object,
                            active.controller,
                            None,
                        )
                    });
                    cond_ok
                        && crate::characteristics::selector_matches_permanent(
                            self.window.cards(),
                            &evaluated_now,
                            src,
                            active.controller,
                            selector,
                            object,
                            &self.name_rules,
                        )
                });
                if matched_battlefield || matched_temp {
                    tapped = true;
                    enters_attacking_by_rule = true;
                }
            }
        }
        if tapped {
            self.window.enter_tapped(object)?;
        }
        if enters_attacking_by_rule && self.combat.is_some() {
            let evaluated_now = self.evaluated_characteristics()?;
            if let Some(obj_view) = evaluated_now.get(object)
                && obj_view.is_creature()
                && let Some(obj_ctrl) = obj_view.controller
                && self.is_active_seat(obj_ctrl)
            {
                let defenders = self.attack_destinations(obj_ctrl, &evaluated_now)?;
                if defenders.len() == 1 {
                    if let Some((&target, &seat)) = defenders.first_key_value() {
                        self.put_attacking_at(object, seat, target)?;
                    }
                } else if defenders.len() > 1 {
                    // CR 508.4: When multiple legal attack destinations exist (multiplayer or
                    // planeswalkers/battles), pause for the controller to choose which one it attacks.
                    self.pending_entering_attackers
                        .push_back((object, obj_ctrl));
                }
            }
        }
        Ok(reveal_condition_met)
    }

    pub(super) fn apply_entry_counters(
        &mut self,
        before: &RulesSnapshot,
        object: ObjectId,
        placement: PowerToughnessCounters,
        mana_colors: u8,
    ) -> Result<PowerToughnessCounters, EffectError> {
        self.apply_spell_entry_counters(before, object, placement, mana_colors, None)
    }
    pub(super) fn apply_return_entry_counters(
        &mut self,
        before: &RulesSnapshot,
        object: ObjectId,
    ) -> Result<PowerToughnessCounters, EffectError> {
        self.apply_entry_counter_batch(
            before,
            object,
            PowerToughnessCounters::default(),
            0,
            None,
            true,
        )
    }
    pub(super) fn apply_spell_entry_counters(
        &mut self,
        before: &RulesSnapshot,
        object: ObjectId,
        placement: PowerToughnessCounters,
        mana_colors: u8,
        spell: Option<&crate::stack_window::StackEntry>,
    ) -> Result<PowerToughnessCounters, EffectError> {
        self.apply_entry_counter_batch(before, object, placement, mana_colors, spell, false)
    }
    fn apply_entry_counter_batch(
        &mut self,
        before: &RulesSnapshot,
        object: ObjectId,
        mut placement: PowerToughnessCounters,
        mana_colors: u8,
        spell: Option<&crate::stack_window::StackEntry>,
        return_with_counters: bool,
    ) -> Result<PowerToughnessCounters, EffectError> {
        let grant_entry = spell
            .map(crate::stack_window::StackEntry::id)
            .or_else(|| {
                self.window
                    .resolving()
                    .map(crate::stack_window::StackEntry::id)
            })
            .unwrap_or_else(StackEntryId::entry_replacement_creator);
        if let Some(count) = self.prospective_devour_counters.remove(&object) {
            // Card and token entrants now have their battlefield identities.
            // Filter the pre-sacrifice objects, since devour can consume
            // noncreatures and can give multiple counters per sacrifice.
            let creatures = self
                .devoured_objects
                .get(&object)
                .ok_or(EffectError::InconsistentProgram)?
                .iter()
                .filter(|before| before.is_creature())
                .count();
            self.characteristics.record_devoured_count(
                object,
                u32::try_from(creatures).map_err(|_| EffectError::InconsistentProgram)?,
            );
            placement.plus_one = placement.plus_one.plus(&RulesInteger::from_usize(count));
        }
        if let Some(entry) = spell
            && let Some(staged) = self.pending_next_spell_entry_counters.remove(&entry.id())
        {
            for (kind, amount) in staged {
                if !amount.is_positive() {
                    continue;
                }
                match kind {
                    CounterKind::PlusOne => {
                        placement.plus_one = placement.plus_one.plus(&amount);
                    }
                    CounterKind::MinusOne => {
                        placement.minus_one = placement.minus_one.plus(&amount);
                    }
                    other => {
                        if let Some(map) = self.characteristics.named_permanent_counters_mut(other)
                        {
                            let next = map
                                .get(&object)
                                .cloned()
                                .unwrap_or_else(|| 0.into())
                                .plus(&amount);
                            map.insert(object, next);
                        }
                        if other.keyword_counter_ability().is_some() {
                            self.characteristics.refresh_keyword_counter_grant(
                                grant_entry,
                                object,
                                other,
                            )?;
                        }
                    }
                }
            }
        }
        if let Some(entry) = spell
            && self.pending_permanent_exile_on_leave.remove(&entry.id())
        {
            let id = self.next_temp_rule_id;
            self.next_temp_rule_id = self.next_temp_rule_id.saturating_add(1);
            let mut resolved_objects = BTreeSet::new();
            resolved_objects.insert(object);
            let timestamp = self.characteristics.allocate_timestamp();
            self.temporary_rules.push(super::ActiveTemporaryRule {
                id,
                controller: entry.controller(),
                source_object: Some(object),
                source_damage: None,
                source_entry: Some(entry.id()),
                rule: crate::program::TemporaryRuleKind::exile_if_leaves_battlefield(
                    crate::program::EffectSubject::AbilitySource,
                ),
                duration: crate::characteristics::ResolvedDuration::NoStatedDuration,
                resolved_players: BTreeSet::new(),
                resolved_objects,
                target: None,
                second_target: None,
                consumed: false,
                spell_cast_baselines: BTreeMap::new(),
                chosen_card_name: None,
                chosen_damage_sources: None,
                timestamp,
            });
        }
        if let Some(entry) = spell
            && let Some(granted_triggers) =
                self.pending_permanent_granted_triggers.remove(&entry.id())
            && !granted_triggers.is_empty()
        {
            let parts = crate::characteristics::ResolvedParts(
                granted_triggers
                    .into_iter()
                    .map(|t| crate::characteristics::ResolvedPart::GrantTrigger(Box::new(t)))
                    .collect(),
            );
            let _ = self.characteristics.add_effect(
                entry.id(),
                object,
                parts,
                crate::characteristics::ResolvedDuration::NoStatedDuration,
            )?;
        }
        if let Some(staged) = self.prospective_as_enters_counters.remove(&object) {
            for (kind, amount) in staged {
                if !amount.is_positive() {
                    continue;
                }
                match kind {
                    CounterKind::PlusOne => {
                        placement.plus_one = placement.plus_one.plus(&amount);
                    }
                    CounterKind::MinusOne => {
                        placement.minus_one = placement.minus_one.plus(&amount);
                    }
                    other => {
                        if let Some(map) = self.characteristics.named_permanent_counters_mut(other)
                        {
                            let next = map
                                .get(&object)
                                .cloned()
                                .unwrap_or_else(|| 0.into())
                                .plus(&amount);
                            map.insert(object, next);
                        }
                        if other.keyword_counter_ability().is_some() {
                            self.characteristics.refresh_keyword_counter_grant(
                                grant_entry,
                                object,
                                other,
                            )?;
                        }
                    }
                }
            }
        }
        let reveal_condition_met =
            self.apply_entry_status(object, before, spell.and_then(|entry| entry.chosen_x()))?;
        if self
            .copiable_program(object)
            .is_some_and(|program| program.enters_prepared)
        {
            self.characteristics.prepared.insert(object);
            self.sync_prepared_exile_copy(object)?;
        }
        let controller = self
            .current_characteristics(object)?
            .and_then(|current| current.controller)
            .ok_or(EffectError::InconsistentProgram)?;
        let extra_counters = self.copy_entry_counters.remove(&object).unwrap_or(0)
            + usize::from(return_with_counters);
        if let Some((rider_body, donor)) = self.pending_copy_riders.remove(&object) {
            let rider_entry = spell
                .map(crate::stack_window::StackEntry::id)
                .or_else(|| {
                    self.window
                        .resolving()
                        .map(crate::stack_window::StackEntry::id)
                })
                .unwrap_or_else(StackEntryId::entry_replacement_creator);
            let rep = super::event_replacement::EventBodyReplacement {
                source: Some(object),
                ability: crate::characteristics::StaticAbilityId(0),
                controller,
                affected_player: controller,
                optional: false,
                body: *rider_body,
            };
            let mut rider_append = RulesJournal::default();
            self.execute_inline_replacement_body_with_subject(
                &rep,
                Some(donor),
                None,
                crate::occurrence::EventCause::Instruction {
                    entry: rider_entry,
                    instruction: 0,
                },
                &mut rider_append,
            )?;
        }
        if extra_counters > 0
            && self
                .current_characteristics(object)?
                .is_some_and(|current| current.is_creature())
        {
            placement.plus_one = placement
                .plus_one
                .plus(&RulesInteger::from_usize(extra_counters));
        }
        let granted_taps = self.granted_entry_taps(before, object)?;
        let own_entry_tap = self
            .copiable_program(object)
            .and_then(|p| p.permanent())
            .and_then(|p| p.entry_tap);
        for entry_tap in own_entry_tap
            .into_iter()
            .chain(granted_taps.iter().copied())
        {
            match (entry_tap, self.entry_choices.get(&object).cloned()) {
                (
                    crate::land::EntryTap::Unleash,
                    Some(crate::land::EntryChoice::OptionIndex(1)),
                )
                | (crate::land::EntryTap::Riot, Some(crate::land::EntryChoice::OptionIndex(0))) => {
                    placement.plus_one = placement.plus_one.plus(&1.into());
                }
                (crate::land::EntryTap::Riot, Some(crate::land::EntryChoice::OptionIndex(1))) => {
                    self.characteristics.add_effect_for_objects(
                        grant_entry,
                        BTreeSet::from([object]),
                        crate::characteristics::ResolvedParts(vec![
                            crate::characteristics::ResolvedPart::Abilities(
                                crate::characteristics::AbilityChange::grant_keywords([
                                    KeywordAbility::Haste,
                                ]),
                            ),
                        ]),
                        crate::characteristics::ResolvedDuration::NoStatedDuration,
                    )?;
                }
                _ => {}
            }
        }
        let previous = before.view();
        if let Some(entrant) = self.current_characteristics(object)? {
            let current_eval = self.evaluated_characteristics()?;
            for source in previous.evaluated.objects.values() {
                if source.object == object
                    || (source.zone != ObjectZone::Battlefield
                        && !source.is_active_command_conspiracy())
                {
                    continue;
                }
                let Some(source_controller) = source.active_rule_controller() else {
                    continue;
                };
                if entrant.is_creature()
                    && source_controller == controller
                    && source.has_battlefield_rule(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule: crate::characteristics::StaticModifierRule::OtherCreaturesEnterWithSourceCounters,
                                ..
                            }
                        )
                    })
                {
                    placement.plus_one = placement.plus_one.plus(&source.plus_one_counters);
                }
                for ability in source.active_battlefield_rules() {
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::AsFilterEntersBecome {
                                filter,
                                add_types,
                                subtypes,
                                keep_existing_types,
                                base_pt,
                            },
                        ..
                    } = ability
                    {
                        let excluded = BTreeSet::new();
                        if self.matches_object_filter(
                            **filter,
                            &entrant,
                            source_controller,
                            Some(source.object),
                            &excluded,
                            &current_eval,
                        ) {
                            let mut parts = Vec::new();
                            if !add_types.is_empty() || !subtypes.is_empty() {
                                let types_op = if add_types.is_empty() {
                                    crate::characteristics::TypeOperation::Keep
                                } else if *keep_existing_types {
                                    crate::characteristics::TypeOperation::Add(
                                        add_types.iter().copied().collect(),
                                    )
                                } else {
                                    crate::characteristics::TypeOperation::Set(
                                        add_types.iter().copied().collect(),
                                    )
                                };
                                let subtypes_op = if subtypes.is_empty() {
                                    crate::characteristics::SubtypeOperation::Keep
                                } else if *keep_existing_types {
                                    crate::characteristics::SubtypeOperation::Add(
                                        subtypes.iter().copied().collect(),
                                    )
                                } else {
                                    crate::characteristics::SubtypeOperation::Set(
                                        subtypes.iter().copied().collect(),
                                    )
                                };
                                parts.push(crate::characteristics::ResolvedPart::Type(
                                    crate::characteristics::TypeChange {
                                        land_subtypes:
                                            crate::characteristics::SubtypeOperation::Keep,
                                        supertypes: crate::characteristics::TypeOperation::Keep,
                                        types: types_op,
                                        subtypes: subtypes_op,
                                    },
                                ));
                            }
                            if let Some((power, toughness)) = *base_pt {
                                parts.push(crate::characteristics::ResolvedPart::SetPT(
                                    crate::characteristics::PowerToughness {
                                        power: RulesInteger::from(i64::from(power)),
                                        toughness: RulesInteger::from(i64::from(toughness)),
                                    },
                                ));
                            }
                            if !parts.is_empty() {
                                self.characteristics.add_effect(
                                    grant_entry,
                                    object,
                                    crate::characteristics::ResolvedParts(parts),
                                    crate::characteristics::ResolvedDuration::NoStatedDuration,
                                )?;
                            }
                        }
                    }
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::OthersEnterWithCopyOfEachCounterKindOnSelf {
                                selector,
                            },
                        ..
                    } = ability
                        && crate::characteristics::selector_matches_permanent_with_state(
                            self.window.cards(),
                            &current_eval,
                            source.object,
                            source_controller,
                            selector,
                            object,
                            &self.name_rules,
                            Some(&self.characteristics),
                        )
                    {
                        let kinds = self
                            .characteristics
                            .present_permanent_counter_kinds(source.object);
                        let one: RulesInteger = 1.into();
                        for kind in kinds {
                            if !kind.is_permanent()
                                || self.permanent_counter_prevented(&current_eval, object, kind)
                            {
                                continue;
                            }
                            match kind {
                                CounterKind::PlusOne => {
                                    placement.plus_one = placement.plus_one.plus(&one);
                                }
                                CounterKind::MinusOne => {
                                    placement.minus_one = placement.minus_one.plus(&one);
                                }
                                other => {
                                    let added = self.apply_static_counter_modifiers(
                                        &previous.evaluated,
                                        object,
                                        other,
                                        one.clone(),
                                        Some(&entrant),
                                    );
                                    if added.is_positive() {
                                        if let Some(map) =
                                            self.characteristics.named_permanent_counters_mut(other)
                                        {
                                            let entry =
                                                map.entry(object).or_insert_with(|| 0.into());
                                            *entry = entry.plus(&added);
                                        }
                                        self.characteristics.refresh_keyword_counter_grant(
                                            grant_entry,
                                            object,
                                            other,
                                        )?;
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    let entry_spec: Option<(
                        &crate::characteristics::PermanentSelector,
                        CounterKind,
                        RulesInteger,
                    )> = match ability {
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::OthersEnterWithCounters {
                                    selector,
                                    kind,
                                    count,
                                },
                            ..
                        } => Some((selector.as_ref(), *kind, i64::from(*count).into())),
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::OthersEnterWithCountersExpr {
                                    selector,
                                    kind,
                                    amount,
                                },
                            ..
                        } => {
                            let ctx = crate::characteristics::WorldEvalCtx {
                                active_player: previous.window.active_player(),
                                step: self.current_step,
                                participants: previous.window.participants(),
                                life: Some(previous.life),
                                combat: self.combat.as_ref(),
                                cards: previous.cards,
                                programs: &self.programs,
                                state: &self.characteristics,
                                objects: &previous.evaluated.objects,
                                source: source.object,
                                controller: source_controller,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            let val = crate::characteristics::eval_world_value_expr(&ctx, amount)
                                .max(0.into());
                            Some((selector.as_ref(), *kind, val))
                        }
                        _ => None,
                    };
                    if let Some((selector, kind, n)) = entry_spec
                        && n.is_positive()
                        && (!selector.not_cast_from_hand
                            || !spell.is_some_and(|e| e.cast_from_hand_of(e.controller())))
                        && crate::characteristics::selector_matches_permanent_with_state(
                            self.window.cards(),
                            &current_eval,
                            source.object,
                            source_controller,
                            selector,
                            object,
                            &self.name_rules,
                            Some(&self.characteristics),
                        )
                        && !self.permanent_counter_prevented(&current_eval, object, kind)
                    {
                        match kind {
                            CounterKind::PlusOne => {
                                placement.plus_one = placement.plus_one.plus(&n);
                            }
                            CounterKind::MinusOne => {
                                placement.minus_one = placement.minus_one.plus(&n);
                            }
                            other => {
                                let mult =
                                    controlled_counter_multiplier(&previous.evaluated, controller);
                                let added = n.times(&mult);
                                if let Some(map) =
                                    self.characteristics.named_permanent_counters_mut(other)
                                {
                                    let entry = map.entry(object).or_insert_with(|| 0.into());
                                    *entry = entry.plus(&added);
                                }
                                self.characteristics.refresh_keyword_counter_grant(
                                    grant_entry,
                                    object,
                                    other,
                                )?;
                            }
                        }
                    }
                }
            }
            // Apply duration-scoped `TemporaryStatic` entry-counter rules (`OthersEnterWithCounters`
            // and `OthersEnterWithCountersExpr`, CR 611.2a / 614.1c).
            let temp_entry_specs: Vec<(
                ObjectId,
                SeatId,
                crate::characteristics::PermanentSelector,
                CounterKind,
                RulesInteger,
            )> = self
                .temporary_rules
                .iter()
                .filter_map(|active| {
                    let ability = self.active_temporary_static(active, &previous.evaluated)?;
                    let src = active.source_object.unwrap_or(object);
                    match ability {
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::OthersEnterWithCounters {
                                    selector,
                                    kind,
                                    count,
                                },
                            ..
                        } => Some((
                            src,
                            active.controller,
                            selector.as_ref().clone(),
                            *kind,
                            i64::from(*count).into(),
                        )),
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::OthersEnterWithCountersExpr {
                                    selector,
                                    kind,
                                    amount,
                                },
                            ..
                        } => {
                            let ctx = crate::characteristics::WorldEvalCtx {
                                active_player: previous.window.active_player(),
                                step: self.current_step,
                                participants: previous.window.participants(),
                                life: Some(previous.life),
                                combat: self.combat.as_ref(),
                                cards: previous.cards,
                                programs: &self.programs,
                                state: &self.characteristics,
                                objects: &previous.evaluated.objects,
                                source: src,
                                controller: active.controller,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            let val = crate::characteristics::eval_world_value_expr(&ctx, amount)
                                .max(0.into());
                            Some((
                                src,
                                active.controller,
                                selector.as_ref().clone(),
                                *kind,
                                val,
                            ))
                        }
                        _ => None,
                    }
                })
                .collect();
            for (src, source_controller, selector, kind, n) in temp_entry_specs {
                if n.is_positive()
                    && (!selector.not_cast_from_hand
                        || !spell.is_some_and(|e| e.cast_from_hand_of(e.controller())))
                    && crate::characteristics::selector_matches_permanent_with_state(
                        self.window.cards(),
                        &current_eval,
                        src,
                        source_controller,
                        &selector,
                        object,
                        &self.name_rules,
                        Some(&self.characteristics),
                    )
                    && !self.permanent_counter_prevented(&current_eval, object, kind)
                {
                    match kind {
                        CounterKind::PlusOne => {
                            placement.plus_one = placement.plus_one.plus(&n);
                        }
                        CounterKind::MinusOne => {
                            placement.minus_one = placement.minus_one.plus(&n);
                        }
                        other => {
                            let mult =
                                controlled_counter_multiplier(&previous.evaluated, controller);
                            let added = n.times(&mult);
                            if let Some(map) =
                                self.characteristics.named_permanent_counters_mut(other)
                            {
                                let entry = map.entry(object).or_insert_with(|| 0.into());
                                *entry = entry.plus(&added);
                            }
                            self.characteristics.refresh_keyword_counter_grant(
                                grant_entry,
                                object,
                                other,
                            )?;
                        }
                    }
                }
            }
            if entrant.is_creature() {
                let extra = previous
                    .evaluated
                    .objects
                    .values()
                    .filter(|source| {
                        source.zone == ObjectZone::Graveyard(controller)
                            && source.abilities.entry_counter_abilities
                    })
                    .flat_map(|source| &source.printed_text.entry_counter_abilities)
                    .filter(|ability| {
                        matches!(ability,
                            EntryCounterAbility::GraveyardControlledSubtypePlusOne(subtype)
                                if entrant.current_creature_subtypes.contains(subtype)
                        )
                    })
                    .count();
                placement.plus_one = placement.plus_one.plus(&RulesInteger::from_usize(extra));
            }
        }
        let multiplier = controlled_counter_multiplier(&previous.evaluated, controller);
        // CR 614.12: Evaluate entering-counter prevention (e.g. Solemnity) against the
        // pre-entry battlefield plus ONLY this entering permanent, so a Solemnity entering
        // simultaneously in the same batch does not prevent counters on co-entrants.
        let current_entering = self.current_characteristics(object)?;
        let entry_eval = if let Some(ref entering_obj) = current_entering
            && !previous.evaluated.objects.contains_key(&object)
        {
            let mut with_entering = (*previous.evaluated).clone();
            with_entering.objects.insert(object, entering_obj.clone());
            std::borrow::Cow::Owned(with_entering)
        } else {
            std::borrow::Cow::Borrowed(previous.evaluated.as_ref())
        };
        if let Some(ref current) = current_entering
            && current
                .current_enchantment_subtypes
                .contains(&crate::program::EnchantmentSubtype::Saga)
            && !current.abilities.layer6_all_removed
            && !current.has_keyword(KeywordAbility::BedtimeStory)
        {
            let last_opt = current.final_saga_chapter();
            let own_read_ahead = matches!(
                current.abilities.entry_tap,
                Some(crate::land::EntryTap::ReadAhead { .. })
            );
            let granted_read_ahead = granted_taps
                .iter()
                .any(|tap| matches!(tap, crate::land::EntryTap::ReadAhead { .. }));
            let number = if (own_read_ahead || granted_read_ahead)
                && let Some(last) = last_opt
            {
                if let Some(crate::land::EntryChoice::Chapter(value)) =
                    self.entry_choices.remove(&object)
                {
                    if !(1..=last).contains(&value) {
                        return Err(EffectError::IllegalTarget);
                    }
                    value
                } else if own_read_ahead {
                    return Err(EffectError::SelectionRequired);
                } else {
                    1
                }
            } else {
                1
            };
            let base_lore = RulesInteger::from(i64::from(number)).times(&multiplier);
            let final_lore = self.apply_static_counter_modifiers(
                &previous.evaluated,
                object,
                CounterKind::Lore,
                base_lore,
                Some(current),
            );
            if final_lore.is_positive() {
                self.characteristics.lore.insert(object, final_lore);
            }
        }
        if let Some(entry) = spell
            && entry.paid_conditional_cost()
            && self.characteristics.impending_paid.contains(&object)
            && !current_entering
                .as_ref()
                .is_some_and(|c| c.abilities.layer6_all_removed)
            && let Some(crate::program::ConditionalCastCost::Impending { counters, .. }) = self
                .copiable_program(object)
                .and_then(|p| p.conditional_cost.as_ref())
            && !self.permanent_counter_prevented(&entry_eval, object, CounterKind::Time)
        {
            let base_time = RulesInteger::from(i64::from(*counters)).times(&multiplier);
            let final_time = self.apply_static_counter_modifiers(
                &previous.evaluated,
                object,
                CounterKind::Time,
                base_time,
                None,
            );
            if final_time.is_positive()
                && let Some(map) = self
                    .characteristics
                    .named_permanent_counters_mut(CounterKind::Time)
            {
                let slot = map.entry(object).or_insert_with(|| 0.into());
                *slot = slot.plus(&final_time);
            }
        }
        if let Some(current) = self.current_characteristics(object)?
            && current.has_type(CardType::Battle)
        {
            self.characteristics
                .battle_protectors
                .entry(object)
                .or_insert(controller);
            if let Some(printed) = self
                .copiable_program(object)
                .and_then(|program| program.printed_defense.as_ref())
            {
                let base_defense = printed.times(&multiplier);
                let final_defense = self.apply_static_counter_modifiers(
                    &previous.evaluated,
                    object,
                    CounterKind::Defense,
                    base_defense,
                    Some(&current),
                );
                if final_defense.is_positive() {
                    self.characteristics.defense.insert(object, final_defense);
                }
            }
        }
        if let Some(current) = self.current_characteristics(object)?
            && current.has_type(CardType::Planeswalker)
            && !current.abilities.layer6_all_removed
        {
            let controller = current.controller.ok_or(EffectError::InconsistentProgram)?;
            let extra = before
                .view()
                .evaluated
                .controlled_rules(controller, |ability| {
                    matches!(
                        ability,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::ExtraEntryLoyalty,
                            ..
                        }
                    )
                });
            let base_loyalty = if current.defined.loyalty_is_x {
                spell
                    .and_then(|entry| entry.chosen_x().cloned())
                    .unwrap_or_else(|| 0.into())
            } else {
                current
                    .defined
                    .printed_loyalty
                    .clone()
                    .unwrap_or_else(|| 0.into())
            };
            let mut loyalty = base_loyalty.plus(&RulesInteger::from_usize(extra + extra_counters));
            if let Some(program) = self.copiable_program(object)
                && program.compleated
                && let Some(entry) = spell
                && !entry.cast_summary().paid_alternative
            {
                let phyrexian_symbols = program
                    .hybrid_symbols
                    .iter()
                    .filter(|sym| {
                        matches!(
                            sym.alternative,
                            crate::mana::HybridAlternative::TwoLife
                                | crate::mana::HybridAlternative::ManaOrTwoLife(_)
                        )
                    })
                    .count();
                if phyrexian_symbols > 0
                    && let Some(printed_cost) = program.printed_mana_cost()
                {
                    let total_printed = printed_cost
                        .required
                        .values()
                        .fold(printed_cost.generic.clone(), |acc, amt| acc.plus(amt));
                    let missing_total = total_printed
                        .minus(&entry.cast_summary().total_mana)
                        .max(0.into());
                    let max_from_life = self
                        .characteristics
                        .life_lost_this_turn
                        .get(&controller)
                        .map_or_else(|| 0.into(), RulesInteger::nonnegative_half_rounded_down);
                    let phyrexian_life_paid_count = missing_total
                        .min(RulesInteger::from_usize(phyrexian_symbols))
                        .min(max_from_life);
                    if phyrexian_life_paid_count.is_positive() {
                        loyalty = loyalty
                            .minus(&phyrexian_life_paid_count.times(&2.into()))
                            .max(0.into());
                    }
                }
            }
            if loyalty.is_positive() {
                let base_loyalty_total = loyalty.times(&multiplier);
                let final_loyalty = self.apply_static_counter_modifiers(
                    &previous.evaluated,
                    object,
                    CounterKind::Loyalty,
                    base_loyalty_total,
                    Some(&current),
                );
                if final_loyalty.is_positive() {
                    self.characteristics.loyalty.insert(object, final_loyalty);
                }
            }
        }
        let has_entry_ability = !self
            .copiable_program(object)
            .ok_or(EffectError::InconsistentProgram)?
            .entry_counter_abilities
            .is_empty();
        let mut charge = RulesInteger::from(0);
        let mut suspect = RulesInteger::from(0);
        let mut extra_loyalty = RulesInteger::from(0);
        if has_entry_ability
            && let Some(current) = self.current_characteristics(object)?
            && current.abilities.entry_counter_abilities
        {
            let controller = current.controller.ok_or(EffectError::InconsistentProgram)?;
            let total_damage = self
                .damage_to_players_this_turn
                .iter()
                .flat_map(|map| map.iter())
                .filter(|(player, _)| {
                    self.characteristics.is_opponent_of(
                        self.window.participants(),
                        controller,
                        **player,
                    )
                })
                .fold(RulesInteger::from(0), |total, (_, damage)| {
                    total.plus(damage)
                });
            for ability in &current.printed_text.entry_counter_abilities {
                match ability {
                    EntryCounterAbility::KickedOpposingNonbasicLands(index) => {
                        if spell
                            .and_then(|entry| entry.kicker_choices().get(index))
                            .is_some_and(RulesInteger::is_positive)
                        {
                            let opponents =
                                self.opponents_of_in(previous.window.participants(), controller)?;
                            let count = previous
                                .evaluated
                                .objects
                                .values()
                                .filter(|object| {
                                    object.zone == ObjectZone::Battlefield
                                        && object.has_type(CardType::Land)
                                        && !object
                                            .current_supertypes
                                            .contains(&crate::program::Supertype::Basic)
                                        && object
                                            .controller
                                            .is_some_and(|seat| opponents.contains(&seat))
                                })
                                .count();
                            placement.plus_one =
                                placement.plus_one.plus(&RulesInteger::from_usize(count));
                        }
                    }
                    EntryCounterAbility::ChargePerKicker(index) => {
                        if let Some(times) =
                            spell.and_then(|entry| entry.kicker_choices().get(index))
                        {
                            charge = charge.plus(times);
                        }
                    }
                    EntryCounterAbility::Devour(_) | EntryCounterAbility::DevourFiltered { .. } => {
                    } // Counters bound to the completed sacrifices are staged before movement.
                    EntryCounterAbility::ChosenXPlusOne => {
                        if let Some(x) = spell.and_then(|entry| entry.chosen_x()) {
                            placement.plus_one = placement.plus_one.plus(x);
                        }
                    }
                    EntryCounterAbility::SuspectForGreatestCreatureCount => {
                        let mut counts = BTreeMap::<SeatId, usize>::new();
                        for permanent in before
                            .view()
                            .evaluated
                            .objects
                            .values()
                            .filter(|o| o.zone == ObjectZone::Battlefield && o.is_creature())
                        {
                            if let Some(player) = permanent.controller {
                                *counts.entry(player).or_default() += 1;
                            }
                        }
                        suspect = suspect.plus(&RulesInteger::from_usize(
                            counts.values().copied().max().unwrap_or(0),
                        ));
                    }
                    EntryCounterAbility::FixedCharge(n) => charge = charge.plus(n),
                    EntryCounterAbility::FixedLoyalty(n) => extra_loyalty = extra_loyalty.plus(n),
                    EntryCounterAbility::FixedNamed { kind, amount } => {
                        if amount.is_positive() {
                            let added = self.apply_static_counter_modifiers(
                                &previous.evaluated,
                                object,
                                *kind,
                                amount.times(&multiplier),
                                Some(&current),
                            );
                            if added.is_positive() {
                                if let Some(map) =
                                    self.characteristics.named_permanent_counters_mut(*kind)
                                {
                                    let entry = map.entry(object).or_insert_with(|| 0.into());
                                    *entry = entry.plus(&added);
                                }
                                self.characteristics.refresh_keyword_counter_grant(
                                    grant_entry,
                                    object,
                                    *kind,
                                )?;
                            }
                        }
                    }
                    EntryCounterAbility::TurnFaceUpFixed { .. } => {}
                    EntryCounterAbility::FixedPlusOne(n) => {
                        placement.plus_one = placement.plus_one.plus(n)
                    }
                    EntryCounterAbility::FixedMinusOne(n) => {
                        placement.minus_one = placement.minus_one.plus(n)
                    }
                    EntryCounterAbility::DynamicCounter { kind, amount }
                    | EntryCounterAbility::ConditionalCounter { kind, amount, .. } => {
                        let chosen_x = spell
                            .and_then(|entry| entry.chosen_x().cloned())
                            .unwrap_or_else(|| 0.into());
                        if let EntryCounterAbility::ConditionalCounter { condition, .. } = ability {
                            let left = if let (
                                Some(entry),
                                crate::program::ValueExpr::SourceState(
                                    crate::program::SourceStateExpr::WasCast {
                                        by_controller,
                                        from_hand,
                                    },
                                ),
                            ) = (spell, &condition.left)
                            {
                                let was_cast = matches!(entry.kind(), StackKind::CardSpell(_));
                                let ctrl_ok = !*by_controller || entry.controller() == controller;
                                let hand_ok =
                                    !*from_hand || entry.cast_from_hand_of(entry.controller());
                                i64::from(was_cast && ctrl_ok && hand_ok).into()
                            } else {
                                let left_expr = condition.left.substitute_chosen_x(&chosen_x);
                                self.resolve_value_expr_with_source(
                                    controller,
                                    &left_expr,
                                    None,
                                    Some(object),
                                )?
                            };
                            let right_expr = condition.right.substitute_chosen_x(&chosen_x);
                            let right = self.resolve_value_expr_with_source(
                                controller,
                                &right_expr,
                                None,
                                Some(object),
                            )?;
                            if !condition.comparison.evaluate(&left, &right) {
                                continue;
                            }
                        }
                        let resolved_expr = amount.substitute_chosen_x(&chosen_x);
                        let resolved = self.resolve_value_expr_with_source(
                            controller,
                            &resolved_expr,
                            None,
                            Some(object),
                        )?;
                        if resolved.is_positive() {
                            match *kind {
                                CounterKind::PlusOne => {
                                    placement.plus_one = placement.plus_one.plus(&resolved);
                                }
                                CounterKind::MinusOne => {
                                    placement.minus_one = placement.minus_one.plus(&resolved);
                                }
                                CounterKind::Charge => {
                                    charge = charge.plus(&resolved);
                                }
                                CounterKind::Loyalty => {
                                    extra_loyalty = extra_loyalty.plus(&resolved);
                                }
                                other => {
                                    let added = resolved.times(&multiplier);
                                    if let Some(map) =
                                        self.characteristics.named_permanent_counters_mut(other)
                                    {
                                        let entry = map.entry(object).or_insert_with(|| 0.into());
                                        *entry = entry.plus(&added);
                                    }
                                    self.characteristics.refresh_keyword_counter_grant(
                                        grant_entry,
                                        object,
                                        other,
                                    )?;
                                }
                            }
                        }
                    }
                    EntryCounterAbility::Bloodthirst(n) if total_damage.is_positive() => {
                        placement.plus_one = placement.plus_one.plus(n)
                    }
                    EntryCounterAbility::Bloodthirst(_) => {}
                    EntryCounterAbility::MorbidPlusOne(n) => {
                        if self.creatures_died_this_turn.is_positive() {
                            placement.plus_one = placement.plus_one.plus(n);
                        }
                    }
                    EntryCounterAbility::GraveyardControlledSubtypePlusOne(_) => {}
                    EntryCounterAbility::ControlledAndGraveyardSubtypePlusOne(subtype) => {
                        let count = previous
                            .evaluated
                            .objects
                            .values()
                            .filter(|object| {
                                object.current_creature_subtypes.contains(subtype)
                                    && (object.zone == ObjectZone::Graveyard(controller)
                                        || object.zone == ObjectZone::Battlefield
                                            && object.controller == Some(controller))
                            })
                            .count();
                        placement.plus_one =
                            placement.plus_one.plus(&RulesInteger::from_usize(count));
                    }
                    EntryCounterAbility::BloodthirstX => {
                        placement.plus_one = placement.plus_one.plus(&total_damage)
                    }
                    EntryCounterAbility::Sunburst => {
                        let color_count = i64::from(mana_colors).into();
                        if current.has_type(CardType::Creature) {
                            placement.plus_one = placement.plus_one.plus(&color_count);
                        } else {
                            charge = charge.plus(&color_count);
                        }
                    }
                    EntryCounterAbility::Amplify(_) => {
                        if let Some(count) = self.prospective_amplify_counters.remove(&object)
                            && count > 0
                        {
                            placement.plus_one =
                                placement.plus_one.plus(&RulesInteger::from_usize(count));
                        }
                    }
                    EntryCounterAbility::OptionChoiceEffect(effects) => {
                        if let Some(idx) = self
                            .characteristics
                            .entry_option_choices
                            .get(&object)
                            .copied()
                            && let Some(effect) = effects.get(usize::from(idx))
                        {
                            match effect {
                                crate::program::EntryOptionEffect::PutCounters(bundles) => {
                                    for (kind, amount) in bundles {
                                        if !amount.is_positive() {
                                            continue;
                                        }
                                        match *kind {
                                            CounterKind::PlusOne => {
                                                placement.plus_one =
                                                    placement.plus_one.plus(amount);
                                            }
                                            CounterKind::MinusOne => {
                                                placement.minus_one =
                                                    placement.minus_one.plus(amount);
                                            }
                                            CounterKind::Charge => {
                                                charge = charge.plus(amount);
                                            }
                                            CounterKind::Loyalty => {
                                                extra_loyalty = extra_loyalty.plus(amount);
                                            }
                                            other => {
                                                let added = amount.times(&multiplier);
                                                if let Some(map) = self
                                                    .characteristics
                                                    .named_permanent_counters_mut(other)
                                                {
                                                    let entry = map
                                                        .entry(object)
                                                        .or_insert_with(|| 0.into());
                                                    *entry = entry.plus(&added);
                                                }
                                                self.characteristics
                                                    .refresh_keyword_counter_grant(
                                                        grant_entry,
                                                        object,
                                                        other,
                                                    )?;
                                            }
                                        }
                                    }
                                }
                                crate::program::EntryOptionEffect::ApplySelfParts(parts) => {
                                    self.characteristics.add_effect_for_objects(
                                        grant_entry,
                                        BTreeSet::from([object]),
                                        crate::characteristics::ResolvedParts(parts.clone()),
                                        crate::characteristics::ResolvedDuration::NoStatedDuration,
                                    )?;
                                }
                                crate::program::EntryOptionEffect::ChooseColor(_)
                                | crate::program::EntryOptionEffect::ChooseColorMask(_)
                                | crate::program::EntryOptionEffect::ChooseCreatureType(_)
                                | crate::program::EntryOptionEffect::ChooseColorAndCreatureType(
                                    _,
                                    _,
                                )
                                | crate::program::EntryOptionEffect::ChooseBorder(_) => {}
                            }
                        }
                    }
                    EntryCounterAbility::RevealOrControlCounter { kind, amount } => {
                        if reveal_condition_met && amount.is_positive() {
                            match *kind {
                                CounterKind::PlusOne => {
                                    placement.plus_one = placement.plus_one.plus(amount);
                                }
                                CounterKind::MinusOne => {
                                    placement.minus_one = placement.minus_one.plus(amount);
                                }
                                CounterKind::Charge => {
                                    charge = charge.plus(amount);
                                }
                                CounterKind::Loyalty => {
                                    extra_loyalty = extra_loyalty.plus(amount);
                                }
                                other => {
                                    let added = amount.times(&multiplier);
                                    if let Some(map) =
                                        self.characteristics.named_permanent_counters_mut(other)
                                    {
                                        let entry = map.entry(object).or_insert_with(|| 0.into());
                                        *entry = entry.plus(&added);
                                    }
                                    self.characteristics.refresh_keyword_counter_grant(
                                        grant_entry,
                                        object,
                                        other,
                                    )?;
                                }
                            }
                        }
                    }
                }
            }
        }
        if self.characteristics.tribute_paid.contains(&object) {
            if let Some(current) = self.current_characteristics(object)?
                && let Some(crate::land::EntryTap::Tribute(n)) = current.abilities.entry_tap
            {
                placement.plus_one = placement.plus_one.plus(&RulesInteger::from(i64::from(n)));
            }
            for tap in &granted_taps {
                if let crate::land::EntryTap::Tribute(n) = *tap {
                    placement.plus_one = placement.plus_one.plus(&RulesInteger::from(i64::from(n)));
                }
            }
        }
        if let Some(entry) = spell {
            for (kind, amount) in &entry.cast_summary().static_entering_counters {
                if !amount.is_positive() {
                    continue;
                }
                match *kind {
                    CounterKind::PlusOne => {
                        placement.plus_one = placement.plus_one.plus(amount);
                    }
                    CounterKind::MinusOne => {
                        placement.minus_one = placement.minus_one.plus(amount);
                    }
                    CounterKind::Charge => {
                        charge = charge.plus(amount);
                    }
                    CounterKind::Loyalty => {
                        extra_loyalty = extra_loyalty.plus(amount);
                    }
                    other => {
                        if !self.permanent_counter_prevented(&entry_eval, object, other) {
                            let added = amount.times(&multiplier);
                            if let Some(map) =
                                self.characteristics.named_permanent_counters_mut(other)
                            {
                                let counter_entry = map.entry(object).or_insert_with(|| 0.into());
                                *counter_entry = counter_entry.plus(&added);
                            }
                            self.characteristics.refresh_keyword_counter_grant(
                                grant_entry,
                                object,
                                other,
                            )?;
                        }
                    }
                }
            }
        }
        if let Some(typed_counters) = self.copy_entry_typed_counters.remove(&object) {
            for (kind, amount) in typed_counters {
                if !amount.is_positive() {
                    continue;
                }
                match kind {
                    CounterKind::PlusOne => placement.plus_one = placement.plus_one.plus(&amount),
                    CounterKind::MinusOne => {
                        placement.minus_one = placement.minus_one.plus(&amount)
                    }
                    CounterKind::Charge => charge = charge.plus(&amount),
                    CounterKind::Loyalty => extra_loyalty = extra_loyalty.plus(&amount),
                    other => {
                        if !self.permanent_counter_prevented(&entry_eval, object, other) {
                            let added = amount.times(&multiplier);
                            if let Some(map) =
                                self.characteristics.named_permanent_counters_mut(other)
                            {
                                let entry = map.entry(object).or_insert_with(|| 0.into());
                                *entry = entry.plus(&added);
                            }
                            self.characteristics.refresh_keyword_counter_grant(
                                grant_entry,
                                object,
                                other,
                            )?;
                        }
                    }
                }
            }
        }
        self.apply_fading_vanishing_entry(object, &multiplier)?;
        let entering_for_mod = self.current_characteristics(object)?;
        if placement.valid_placement() {
            let entering = entering_for_mod
                .clone()
                .ok_or(EffectError::InconsistentProgram)?;
            placement =
                self.adjusted_pt_counters(&previous.evaluated, object, placement, Some(&entering))?;
            if placement.valid_placement() {
                self.characteristics.place_counters(object, &placement)?;
            }
        }
        if suspect.is_positive()
            && !self.permanent_counter_prevented(&entry_eval, object, CounterKind::Suspect)
        {
            let final_suspect = self.apply_static_counter_modifiers(
                &previous.evaluated,
                object,
                CounterKind::Suspect,
                suspect.times(&multiplier),
                entering_for_mod.as_ref(),
            );
            if final_suspect.is_positive() {
                self.characteristics
                    .suspect_counters
                    .insert(object, final_suspect);
            }
        }
        if charge.is_positive()
            && !self.permanent_counter_prevented(&entry_eval, object, CounterKind::Charge)
        {
            let final_charge = self.apply_static_counter_modifiers(
                &previous.evaluated,
                object,
                CounterKind::Charge,
                charge.times(&multiplier),
                entering_for_mod.as_ref(),
            );
            if final_charge.is_positive() {
                self.characteristics.charge.insert(object, final_charge);
            }
        }
        if extra_loyalty.is_positive()
            && !self.permanent_counter_prevented(&entry_eval, object, CounterKind::Loyalty)
        {
            let final_extra_loyalty = self.apply_static_counter_modifiers(
                &previous.evaluated,
                object,
                CounterKind::Loyalty,
                extra_loyalty.times(&multiplier),
                entering_for_mod.as_ref(),
            );
            if final_extra_loyalty.is_positive() {
                let loyalty = self
                    .characteristics
                    .loyalty
                    .entry(object)
                    .or_insert_with(|| 0.into());
                *loyalty = loyalty.plus(&final_extra_loyalty);
            }
        }
        Ok(placement)
    }
}

fn static_ability_needs_cast_history(ab: &crate::characteristics::StaticContinuousAbility) -> bool {
    matches!(
        ab,
        crate::characteristics::StaticContinuousAbility::CastPermission {
            permission:
                crate::characteristics::CastPermissionRule::GrantSpellAbility { grant, .. },
            ..
        } if matches!(
            grant.as_ref(),
            crate::characteristics::GrantedSpellKeyword::Mayhem(_)
                | crate::characteristics::GrantedSpellKeyword::Storm
                | crate::characteristics::GrantedSpellKeyword::Prowl(_)
                | crate::characteristics::GrantedSpellKeyword::Freerunning(_)
        )
    )
}

fn static_ability_needs_discard_history(
    ab: &crate::characteristics::StaticContinuousAbility,
) -> bool {
    matches!(
        ab,
        crate::characteristics::StaticContinuousAbility::CastPermission {
            permission:
                crate::characteristics::CastPermissionRule::GrantSpellAbility { grant, .. },
            ..
        } if matches!(
            grant.as_ref(),
            crate::characteristics::GrantedSpellKeyword::Mayhem(_)
        )
    )
}

fn body_grants_next_spell_storm(body: &crate::program::ExecutableBody) -> bool {
    if let Some(modes) = body.triggered_modes()
        && modes.options.iter().any(body_grants_next_spell_storm)
    {
        return true;
    }
    body.instructions.iter().any(|op| match op {
        Instruction::ApplyContinuous(spec) => match &spec.payload {
            crate::toolbox::ContinuousPayload::TemporaryRule(rule) => match rule.as_ref() {
                crate::program::TemporaryRuleKind::NextSpellModifier {
                    cast_keyword: Some(crate::program::NextSpellCastKeyword::Storm),
                    ..
                } => true,
                crate::program::TemporaryRuleKind::TemporaryStatic { ability, .. } => {
                    static_ability_needs_cast_history(ability)
                }
                _ => false,
            },
            crate::toolbox::ContinuousPayload::Emblem(emblem) => match emblem.as_ref() {
                crate::emblem::EmblemDefinition::Authored {
                    continuous,
                    triggered,
                    activated,
                    ..
                } => {
                    continuous.iter().any(static_ability_needs_cast_history)
                        || triggered.iter().any(|t| {
                            t.cast_copy_keyword().is_some() || body_grants_next_spell_storm(&t.body)
                        })
                        || activated
                            .iter()
                            .any(|a| body_grants_next_spell_storm(&a.ability.body))
                }
                _ => false,
            },
            _ => false,
        },
        Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body, .. }
        | Instruction::FixedTargetClause(body)
        | Instruction::ForEach { body, .. }
        | Instruction::ForEachPlayerQuery { body, .. } => body_grants_next_spell_storm(body),
        Instruction::PromptChoice(spec) => spec
            .option_branches
            .iter()
            .any(body_grants_next_spell_storm),
        Instruction::MutatePlayer(spec) => match &spec.op {
            crate::toolbox::PlayerMutation::OfferAnyPlayer {
                cost_body,
                paid_body,
                declined_body,
            } => {
                body_grants_next_spell_storm(cost_body)
                    || body_grants_next_spell_storm(paid_body)
                    || declined_body
                        .as_deref()
                        .is_some_and(body_grants_next_spell_storm)
            }
            _ => false,
        },
        _ => false,
    })
}

/// Whether this program (or any face/token it can create) needs `CastTurnHistory`.
pub(super) fn needs_cast_history(program: &Program) -> bool {
    let direct = definition_or_token_matches(program, |p| {
        p.triggered
            .iter()
            .any(|t| t.cast_copy_keyword().is_some() || body_grants_next_spell_storm(&t.body))
            || p.activated
                .iter()
                .any(|a| body_grants_next_spell_storm(&a.body))
            || p.activation_tables.modes.values().any(|modes| {
                modes
                    .prefix
                    .as_deref()
                    .is_some_and(body_grants_next_spell_storm)
                    || modes
                        .suffix
                        .as_deref()
                        .is_some_and(body_grants_next_spell_storm)
                    || modes.additional.iter().any(body_grants_next_spell_storm)
            })
            || match &p.kind {
                ProgramKind::Spell(spell) => {
                    body_grants_next_spell_storm(&spell.body)
                        || spell.modes.as_ref().is_some_and(|modes| {
                            modes
                                .prefix
                                .as_deref()
                                .is_some_and(body_grants_next_spell_storm)
                                || modes
                                    .suffix
                                    .as_deref()
                                    .is_some_and(body_grants_next_spell_storm)
                                || modes.additional.iter().any(body_grants_next_spell_storm)
                        })
                }
                ProgramKind::Permanent(_) => false,
            }
            || matches!(
                p.conditional_cost,
                Some(
                    crate::program::ConditionalCastCost::Prowl(_)
                        | crate::program::ConditionalCastCost::Freerunning { .. }
                        | crate::program::ConditionalCastCost::Mayhem(_)
                        | crate::program::ConditionalCastCost::MayhemHybrid(_)
                        | crate::program::ConditionalCastCost::Surge { .. }
                        | crate::program::ConditionalCastCost::Spectacle(_)
                )
            )
            || p.continuous
                .as_deref()
                .into_iter()
                .chain(p.additional_battlefield_abilities.iter())
                .any(static_ability_needs_cast_history)
    });
    if direct {
        return true;
    }
    let sub_programs = [
        program.nightbound_back.as_deref(),
        program.transform_back.as_deref(),
        program.modal_back.as_deref(),
        program.flip_back.as_deref(),
        program.prototype.as_deref(),
        program.adventure.as_deref(),
        program.prepare_spell.as_deref(),
        program.split.as_ref().map(|s| &s.left),
        program.split.as_ref().map(|s| &s.right),
        program.siege_back.as_deref(),
        program.disturb.as_ref().map(|d| &d.back),
    ];
    sub_programs.into_iter().flatten().any(needs_cast_history)
}

/// True if `program` (or any nested/alternative face or token) needs per-turn discard history
/// for printed or granted Mayhem casting permissions.
pub(crate) fn needs_discard_history(program: &Program) -> bool {
    let direct = definition_or_token_matches(program, |p| {
        matches!(
            p.conditional_cost,
            Some(
                crate::program::ConditionalCastCost::Mayhem(_)
                    | crate::program::ConditionalCastCost::MayhemHybrid(_)
            )
        ) || p
            .continuous
            .as_deref()
            .into_iter()
            .chain(p.additional_battlefield_abilities.iter())
            .any(static_ability_needs_discard_history)
    });
    if direct {
        return true;
    }
    let sub_programs = [
        program.nightbound_back.as_deref(),
        program.transform_back.as_deref(),
        program.modal_back.as_deref(),
        program.flip_back.as_deref(),
        program.prototype.as_deref(),
        program.adventure.as_deref(),
        program.prepare_spell.as_deref(),
        program.split.as_ref().map(|s| &s.left),
        program.split.as_ref().map(|s| &s.right),
        program.siege_back.as_deref(),
        program.disturb.as_ref().map(|d| &d.back),
    ];
    sub_programs
        .into_iter()
        .flatten()
        .any(needs_discard_history)
}
