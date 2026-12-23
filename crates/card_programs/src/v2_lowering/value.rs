//! Numeric expression lowerers from `v2::ir::ValueExpr` and `v2::ir::PtDelta` into
//! `spellwake_engine::program::ValueExpr`.

use std::num::NonZeroU16;

use spellwake_contracts::RulesInteger;
use spellwake_engine::{
    program::{
        AffectedPlayers, BodyTarget, Comparison, CounterSubjectRef, EventValueKind,
        ObjectFilter as EngineObjectFilter, ObjectStatKind, PlayerStatExpr, ResolvingPlayer,
        SourceStateExpr, SourceZoneFilter, SourceZoneKind, StatAggregate, TurnEventAggregate,
        TurnEventMetric, TurnEventQuery, ValueExpr as EngineValueExpr, ValueObjectRef, ValueZone,
    },
    toolbox::ObjectQuery,
};
use spellwake_oracle_compiler::{ast, v2::ir as v2};

use crate::v2_lowering::{
    atoms::{
        lower_color_mask, lower_counter_kind, lower_source_zone_filter, lower_stat_kind,
        lower_value_zone, lower_world_affected_players, lower_world_query_zone,
        lower_world_resolving_player,
    },
    ctx::{LowerCtx, TriggerEventKind},
    error::{LowerResult, LoweringError},
    filter::{lower_object_filter, scan_filter_player_target},
};

fn scan_player_ref_target(player: v2::PlayerRef) -> Option<BodyTarget> {
    match player {
        v2::PlayerRef::TargetOpponent => Some(BodyTarget::SINGLE_OPPONENT),
        v2::PlayerRef::TargetPlayer => Some(BodyTarget::SINGLE_PLAYER),
        _ => None,
    }
}

fn scan_zone_owner_target(owner: v2::ZoneOwner) -> Option<BodyTarget> {
    match owner {
        v2::ZoneOwner::TargetOpponent => Some(BodyTarget::SINGLE_OPPONENT),
        v2::ZoneOwner::TargetPlayer => Some(BodyTarget::SINGLE_PLAYER),
        _ => None,
    }
}

pub(crate) fn scan_subject_player_target(subject: &v2::SubjectRef) -> Option<BodyTarget> {
    match subject {
        v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => scan_player_ref_target(*p),
        v2::SubjectRef::TopCardOf(z) | v2::SubjectRef::BottomCardOf(z) => {
            scan_zone_owner_target(z.owner)
        }
        v2::SubjectRef::TargetPlayer { opponent_only, .. } => Some(if *opponent_only {
            BodyTarget::SINGLE_OPPONENT
        } else {
            BodyTarget::SINGLE_PLAYER
        }),
        v2::SubjectRef::Each(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Group(flt) => {
            scan_filter_player_target(flt)
        }
        v2::SubjectRef::Counted { filter, count } => scan_filter_player_target(filter)
            .or_else(|| scan_value_expr_player_target(&count.count)),
        v2::SubjectRef::Compound(parts) => parts.iter().find_map(scan_subject_player_target),
        _ => None,
    }
}

/// Scan a [`v2::ValueExpr`] for an embedded `TargetOpponent` or `TargetPlayer` reference
/// that must be registered on the enclosing [`crate::v2_lowering::ctx::BodyAcc`].
#[must_use]
pub(crate) fn scan_value_expr_player_target(expr: &v2::ValueExpr) -> Option<BodyTarget> {
    match expr {
        v2::ValueExpr::Count(flt)
        | v2::ValueExpr::AggregateStat { filter: flt, .. }
        | v2::ValueExpr::ManaSpentFromFilter(flt)
        | v2::ValueExpr::DistinctCounterKinds(flt)
        | v2::ValueExpr::DistinctCardTypesAmong(flt)
        | v2::ValueExpr::MaxPlayerCount { filter: flt, .. }
        | v2::ValueExpr::MinPlayerCount { filter: flt, .. }
        | v2::ValueExpr::KeywordsAmongListCount { filter: flt, .. } => {
            scan_filter_player_target(flt)
        }
        v2::ValueExpr::PlayerStat { player, .. }
        | v2::ValueExpr::PlayerCounterCount { player, .. }
        | v2::ValueExpr::DomainCount(player)
        | v2::ValueExpr::PartySize(player)
        | v2::ValueExpr::Speed(player)
        | v2::ValueExpr::CommanderCastCount(player)
        | v2::ValueExpr::DamageDealtToPlayerThisTurn(player)
        | v2::ValueExpr::StartingLifeTotal(player)
        | v2::ValueExpr::HalfStartingLifeTotal { player, .. }
        | v2::ValueExpr::DungeonsCompleted { player, .. }
        | v2::ValueExpr::TokensCreatedThisTurn { player, .. }
        | v2::ValueExpr::SpellsCastOutsideHandThisTurn(player)
        | v2::ValueExpr::CrimesCommittedThisTurn(player)
        | v2::ValueExpr::PlayerStatDifferenceFromMax { player, .. } => {
            scan_player_ref_target(*player)
        }
        v2::ValueExpr::SpellsCastByPlayerThisTurn { player, filter }
        | v2::ValueExpr::PermanentsSacrificedThisTurn { player, filter } => {
            scan_player_ref_target(*player).or_else(|| scan_filter_player_target(filter))
        }
        v2::ValueExpr::ExcessOverYourCount {
            player,
            filter,
            your_filter,
        } => scan_player_ref_target(*player)
            .or_else(|| scan_filter_player_target(filter))
            .or_else(|| scan_filter_player_target(your_filter)),
        v2::ValueExpr::CardsPutIntoGraveyardThisTurn { zone_owner, .. } => {
            scan_zone_owner_target(*zone_owner)
        }
        v2::ValueExpr::DamageDealtToSubjectThisTurn { target, source } => {
            scan_subject_player_target(target)
                .or_else(|| source.as_deref().and_then(scan_filter_player_target))
        }
        v2::ValueExpr::EventCountThisTurn {
            player: Some(p), ..
        } => scan_player_ref_target(*p),
        v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::DamageMarkedOn(subject)
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::StatDifference(subject) => scan_subject_player_target(subject),
        v2::ValueExpr::DistinctCardTypes(zone) | v2::ValueExpr::DistinctManaValues(zone) => {
            scan_zone_owner_target(zone.owner)
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::Min(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            scan_value_expr_player_target(a).or_else(|| scan_value_expr_player_target(b))
        }
        v2::ValueExpr::Div { expr: inner, .. } | v2::ValueExpr::Pow { exp: inner, .. } => {
            scan_value_expr_player_target(inner)
        }
        v2::ValueExpr::CappedBy { expr: inner, caps } => scan_value_expr_player_target(inner)
            .or_else(|| caps.iter().find_map(scan_value_expr_player_target)),
        _ => None,
    }
}

/// Constant-fold a [`v2::ValueExpr`] when it depends solely on integer literals.
#[must_use]
pub(crate) fn lower_value_const(expr: &v2::ValueExpr) -> Option<i32> {
    match expr {
        v2::ValueExpr::Const(n) => Some(*n),
        v2::ValueExpr::Add(a, b) => lower_value_const(a)?.checked_add(lower_value_const(b)?),
        v2::ValueExpr::Sub(a, b) => lower_value_const(a)?.checked_sub(lower_value_const(b)?),
        v2::ValueExpr::Mul(a, b) => lower_value_const(a)?.checked_mul(lower_value_const(b)?),
        v2::ValueExpr::Min(a, b) => Some(lower_value_const(a)?.min(lower_value_const(b)?)),
        v2::ValueExpr::CappedBy { expr: inner, caps } => {
            let mut val = lower_value_const(inner)?;
            for cap in caps {
                val = val.min(lower_value_const(cap)?);
            }
            Some(val)
        }
        v2::ValueExpr::Pow { base, exp } => {
            let e = lower_value_const(exp)?;
            let e_u32 = u32::try_from(e).ok()?;
            if e_u32 > 30 {
                return None;
            }
            base.checked_pow(e_u32)
        }
        v2::ValueExpr::Div {
            expr: inner,
            denom,
            rounding,
        } => {
            let num = lower_value_const(inner)?;
            if *denom <= 0 {
                return None;
            }
            match rounding {
                ast::Rounding::Down => Some(num.div_euclid(*denom)),
                ast::Rounding::Up => {
                    let adjusted = num.checked_add(denom.checked_sub(1)?)?;
                    Some(adjusted.div_euclid(*denom))
                }
            }
        }
        _ => None,
    }
}

fn is_plain_revealed_card_filter(f: &v2::ObjectFilter) -> bool {
    matches!(
        f.predicates.as_slice(),
        [v2::FilterPredicate::AffectedByPriorAction(
            v2::PriorActionKind::RevealedThisWay
        )]
    ) && f.zones.is_empty()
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
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && !f.is_ability
}

fn is_bare_trigger_antecedent_filter(f: &v2::ObjectFilter) -> bool {
    let single_noun = f.any_permanent
        || f.any_card
        || f.any_spell
        || (f.all_types.is_empty() && f.any_types.0.count_ones() == 1)
        || (f.any_types.is_empty() && f.all_types.0.count_ones() == 1);
    single_noun
        && f.zones.is_empty()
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
        && (f.flags.is_empty() || f.flags == v2::FilterFlags::LKI_PAST_TENSE)
        && f.predicates.is_empty()
        && !f.is_ability
}

/// Lower a [`v2::SubjectRef`] into an engine [`ValueObjectRef`] for reading an object statistic.
pub(crate) fn lower_value_object_ref(
    subject: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ValueObjectRef> {
    match subject {
        v2::SubjectRef::SelfObject => Ok(ValueObjectRef::AbilitySource),
        v2::SubjectRef::TargetObject { .. } if ctx.has_object_target || ctx.has_spell_target => {
            Ok(ValueObjectRef::TargetObject)
        }
        v2::SubjectRef::Group(f) if is_plain_revealed_card_filter(f) => {
            Ok(ValueObjectRef::RevealedTop)
        }
        v2::SubjectRef::Anaphora(anaph) => match anaph {
            v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent => Ok(ValueObjectRef::AttachedHost),
            v2::AnaphoraRef::SacrificedObject => {
                if ctx.last_moved_binding.is_some() {
                    Ok(ValueObjectRef::LastSacrificedCreature)
                } else {
                    Ok(ValueObjectRef::SacrificedCreature)
                }
            }
            v2::AnaphoraRef::ReturnedObject => {
                if let Some(slot) = ctx.in_loop_object {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if let Some(slot) = ctx.last_moved_binding {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if ctx.last_zone_put.is_some() {
                    Ok(ValueObjectRef::LastMoved)
                } else {
                    Ok(ValueObjectRef::ReturnedCostObject)
                }
            }
            v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard => {
                if let Some(slot) = ctx.last_moved_binding {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if let Some(slot) = ctx.in_loop_object {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if ctx.last_zone_put.is_some() {
                    Ok(ValueObjectRef::LastMoved)
                } else if !ctx.in_trigger {
                    Ok(ValueObjectRef::ExiledCostCreature)
                } else {
                    Err(LoweringError::Unsupported("v2:value:exiled-object-stat"))
                }
            }
            v2::AnaphoraRef::DiscardedObject => {
                if let Some(slot) = ctx.last_moved_binding {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if let Some(slot) = ctx.in_loop_object {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if ctx.last_zone_put.is_some() {
                    Ok(ValueObjectRef::LastMoved)
                } else if ctx.has_discard_cost_card {
                    Ok(ValueObjectRef::DiscardedCostCard)
                } else {
                    Err(LoweringError::Unsupported("v2:value:object-stat-anaphora"))
                }
            }
            v2::AnaphoraRef::RevealedCard => Ok(ValueObjectRef::RevealedTop),
            v2::AnaphoraRef::DestroyedObject => {
                if ctx.has_object_target {
                    Ok(ValueObjectRef::DestructionTarget)
                } else if let Some(slot) = ctx.last_moved_binding {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else {
                    Ok(ValueObjectRef::LastDestroyed)
                }
            }
            v2::AnaphoraRef::ThatSpell => {
                if let Some(slot) = ctx.in_loop_object {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if ctx.trigger_is_spell_cast {
                    Ok(ValueObjectRef::TriggeringSpell)
                } else if ctx.has_object_target || ctx.has_spell_target {
                    Ok(ValueObjectRef::TargetObject)
                } else if let Some(slot) = ctx.last_moved_binding {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if ctx.in_trigger && ctx.trigger_is_saga_final_chapter {
                    Ok(ValueObjectRef::FinalSaga)
                } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                    Ok(ValueObjectRef::TriggerSubject)
                } else if ctx.is_spell_body && ctx.self_antecedent {
                    Ok(ValueObjectRef::AbilitySource)
                } else {
                    Err(LoweringError::Unsupported("v2:value:that-spell-unbound"))
                }
            }
            v2::AnaphoraRef::SameTarget => {
                if ctx.is_spell_body && ctx.has_revealed_cost_card {
                    Ok(ValueObjectRef::RevealedCostCard)
                } else {
                    Ok(ValueObjectRef::TargetObject)
                }
            }
            v2::AnaphoraRef::ThatSource => Ok(ValueObjectRef::AbilitySource),
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatObject => {
                if let Some(slot) = ctx.in_loop_object {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if ctx.last_amassed_army
                    && !ctx.has_object_target
                    && ctx.last_moved_binding.is_none()
                {
                    Ok(ValueObjectRef::LastAmassedArmy)
                } else if ctx.last_sacrificed_selected_cost
                    && !ctx.has_object_target
                    && (ctx.last_moved_binding.is_none()
                        || (ctx.last_moved_binding == ctx.bindings.last_drawn_binding
                            && !matches!(anaph, v2::AnaphoraRef::ThatCard)))
                    && matches!(
                        anaph,
                        v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThatObject
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::It
                    )
                {
                    if matches!(anaph, v2::AnaphoraRef::ThatCreature) {
                        Ok(ValueObjectRef::SacrificedCreature)
                    } else {
                        Ok(ValueObjectRef::SacrificedPermanent)
                    }
                } else if ctx.has_object_target {
                    Ok(ValueObjectRef::TargetObject)
                } else if let Some(slot) = ctx.last_moved_binding {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else if ctx.has_spell_target {
                    Ok(ValueObjectRef::TargetObject)
                } else if ctx.attached_host_antecedent {
                    Ok(ValueObjectRef::AttachedHost)
                } else if matches!(anaph, v2::AnaphoraRef::ThatCard) && ctx.last_zone_put.is_some()
                {
                    Ok(ValueObjectRef::LastMoved)
                } else if ctx.in_trigger && ctx.trigger_is_saga_final_chapter {
                    Ok(ValueObjectRef::FinalSaga)
                } else if ctx.in_trigger
                    && ctx.last_antecedent_is_source
                    && matches!(anaph, v2::AnaphoraRef::It)
                {
                    Ok(ValueObjectRef::AbilitySource)
                } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                    Ok(ValueObjectRef::TriggerSubject)
                } else if ctx.in_trigger {
                    if matches!(
                        anaph,
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThatObject
                    ) && (ctx.last_antecedent_is_source || ctx.self_antecedent)
                    {
                        Ok(ValueObjectRef::AbilitySource)
                    } else {
                        Err(LoweringError::Unsupported(
                            "v2:value:unbound-trigger-object-stat",
                        ))
                    }
                } else if ctx.is_spell_body {
                    if ctx.last_zone_put.is_some() {
                        Ok(ValueObjectRef::LastMoved)
                    } else if ctx.has_exiled_cost_card {
                        Ok(ValueObjectRef::ExiledCostCreature)
                    } else if ctx.has_revealed_cost_card {
                        Ok(ValueObjectRef::RevealedCostCard)
                    } else {
                        Err(LoweringError::Unsupported(
                            "v2:value:unbound-spell-object-stat",
                        ))
                    }
                } else {
                    Ok(ValueObjectRef::AbilitySource)
                }
            }
            v2::AnaphoraRef::SecondPermanent => {
                if let Some(slot) = ctx.bindings.second_permanent_binding {
                    Ok(ValueObjectRef::BoundObject(slot))
                } else {
                    Err(LoweringError::Unsupported("v2:value:object-stat-anaphora"))
                }
            }
            _ => Err(LoweringError::Unsupported("v2:value:object-stat-anaphora")),
        },
        v2::SubjectRef::Compound(_) if ctx.is_spell_body && ctx.has_revealed_cost_card => {
            Ok(ValueObjectRef::RevealedCostCard)
        }
        _ => Err(LoweringError::Unsupported("v2:value:object-stat-subject")),
    }
}

/// Lower a graveyard distinct-card-types count for any supported [`v2::ZoneOwner`].
pub(crate) fn lower_graveyard_distinct_card_types(
    owner: v2::ZoneOwner,
    ctx: &LowerCtx<'_>,
) -> Option<EngineValueExpr> {
    let players = match owner {
        v2::ZoneOwner::Default | v2::ZoneOwner::You => {
            spellwake_engine::program::AffectedPlayers::One(ResolvingPlayer::Controller)
        }
        v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => {
            spellwake_engine::program::AffectedPlayers::EachPlayer
        }
        v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => {
            spellwake_engine::program::AffectedPlayers::EachOpponent
        }
        v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
            spellwake_engine::program::AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
        }
        v2::ZoneOwner::DefendingPlayer => {
            spellwake_engine::program::AffectedPlayers::One(ResolvingPlayer::DefendingPlayer)
        }
        v2::ZoneOwner::EnchantedPlayer => {
            spellwake_engine::program::AffectedPlayers::One(ResolvingPlayer::EnchantedPlayer)
        }
        v2::ZoneOwner::ThatPlayer => spellwake_engine::program::AffectedPlayers::One(
            lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx).ok()?,
        ),
        _ => return None,
    };
    Some(EngineValueExpr::PlayerStat(
        PlayerStatExpr::GraveyardDistinctCardTypes(players),
    ))
}

/// Lower a [`v2::ValueExpr`] into an engine [`EngineValueExpr`].
pub(crate) fn lower_value_expr(
    expr: &v2::ValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    match expr {
        v2::ValueExpr::Const(n) => Ok(EngineValueExpr::literal(RulesInteger::from(i64::from(*n)))),
        v2::ValueExpr::Var(v2::VarName::X) => {
            if let Some(slot) = ctx.bound_x_slot {
                Ok(EngineValueExpr::BoundInt(slot))
            } else {
                Ok(EngineValueExpr::EventValue(EventValueKind::ChosenX))
            }
        }
        v2::ValueExpr::Var(v2::VarName::Y) => Err(LoweringError::Unsupported("v2:value:var-y")),
        v2::ValueExpr::PriorActionCount(kind) => lower_prior_action_count(*kind, ctx),
        v2::ValueExpr::Count(filter) => lower_count_expr(filter, ctx),
        v2::ValueExpr::CounterCount { subject, kind } => {
            lower_counter_count_expr(subject, kind, ctx)
        }
        v2::ValueExpr::PlayerCounterCount { player, kind } => {
            lower_player_counter_count_expr(*player, kind, ctx)
        }
        v2::ValueExpr::DistinctCardTypes(zone) => {
            if zone.zone == v2::ZoneKind::Graveyard
                && let Some(expr) = lower_graveyard_distinct_card_types(zone.owner, ctx)
            {
                Ok(expr)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:value:distinct-card-types-zone",
                ))
            }
        }
        v2::ValueExpr::DomainCount(player) => {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:domain-other-player"))?;
            Ok(EngineValueExpr::DomainCount(rp))
        }
        v2::ValueExpr::Devotion(colors) => Ok(EngineValueExpr::Devotion(lower_color_mask(*colors))),
        v2::ValueExpr::PartySize(player) => {
            if *player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported("v2:value:party-other-player"));
            }
            let roles = lookup_party_roles(ctx)?;
            Ok(EngineValueExpr::PartyCount(Box::new(roles)))
        }
        v2::ValueExpr::TimesKicked => {
            Ok(EngineValueExpr::EventValue(EventValueKind::KickerCount(0)))
        }
        v2::ValueExpr::ColorCount(subject) => match subject.as_ref() {
            v2::SubjectRef::Each(filter)
            | v2::SubjectRef::All(filter)
            | v2::SubjectRef::Group(filter) => {
                if filter
                    .zones
                    .iter()
                    .any(|z| z.zone != v2::ZoneKind::Battlefield)
                {
                    return Err(LoweringError::Unsupported(
                        "v2:value:color-count-non-battlefield",
                    ));
                }
                let lowered = lower_object_filter(filter, ctx)?;
                Ok(EngineValueExpr::DistinctColors {
                    filter: Box::new(lowered),
                })
            }
            other => lower_single_object_color_count(other, ctx),
        },
        v2::ValueExpr::ObjectStat { subject, stat } => {
            let stat_kind = lower_stat_kind(*stat);
            if let v2::SubjectRef::Anaphora(
                anaph @ (v2::AnaphoraRef::FirstCreature | v2::AnaphoraRef::SecondCreature),
            ) = subject.as_ref()
                && let Some(ref key) = ctx.player_chosen_objects_track
            {
                let idx = usize::from(matches!(anaph, v2::AnaphoraRef::SecondCreature));
                return Ok(EngineValueExpr::QueryAggregate {
                    query: Box::new(ObjectQuery::StateTrackObjects {
                        key: Box::new(key.clone()),
                        index: Some(idx),
                    }),
                    op: spellwake_engine::program::QueryAggregateOp::Stat {
                        stat: stat_kind,
                        op: StatAggregate::Sum,
                    },
                });
            }
            if matches!(subject.as_ref(), v2::SubjectRef::ExiledCardsUsedToCraft) {
                return Ok(EngineValueExpr::ZoneAggregate {
                    zone: ValueZone::LinkedExile,
                    filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            if let v2::SubjectRef::Group(flt) = subject.as_ref()
                && let Some(revealed_by) = flt.predicates.iter().find_map(|p| match p {
                    v2::FilterPredicate::RevealedBy(pr) => Some(*pr),
                    _ => None,
                })
            {
                let mut stripped = flt.clone();
                stripped
                    .predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::RevealedBy(_)));
                stripped.zones.clear();
                let ef = lower_object_filter(&stripped, ctx)?;
                let rp = lower_world_resolving_player(revealed_by, ctx)?;
                let base_q = ObjectQuery::RevealedByPlayer(Box::new(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                ));
                let q = if ef == spellwake_engine::program::ObjectFilter::any() {
                    base_q
                } else {
                    ObjectQuery::filtered(base_q, ef)
                };
                return Ok(EngineValueExpr::QueryAggregate {
                    query: Box::new(q),
                    op: spellwake_engine::program::QueryAggregateOp::Stat {
                        stat: stat_kind,
                        op: StatAggregate::Sum,
                    },
                });
            }
            if let v2::SubjectRef::Group(flt) = subject.as_ref()
                && flt
                    .predicates
                    .iter()
                    .any(|p| matches!(p, v2::FilterPredicate::UsedToCraft))
            {
                let mut stripped = flt.clone();
                stripped
                    .predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::UsedToCraft));
                stripped.zones.clear();
                let ef = lower_object_filter(&stripped, ctx)?;
                return Ok(EngineValueExpr::ZoneAggregate {
                    zone: ValueZone::LinkedExile,
                    filter: Box::new(ef),
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            if let Some(binding) = ctx.in_loop_object
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::ThatToken
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThatObject
                    )
                )
            {
                return Ok(EngineValueExpr::BoundStat {
                    binding,
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            if let Some(binding) = ctx.last_moved_binding
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ThoseCards
                            | v2::AnaphoraRef::ThoseCreatures
                            | v2::AnaphoraRef::ThosePermanents
                            | v2::AnaphoraRef::Them
                    )
                )
            {
                return Ok(EngineValueExpr::BoundStat {
                    binding,
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            if let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) =
                subject.as_ref()
            {
                if let Some(agg) =
                    try_lower_prior_set_aggregate(f, stat_kind, StatAggregate::Sum, ctx)?
                {
                    return Ok(agg);
                }
                // Unzoned owner-scoped commander stat lookup across all zones (e.g. "your commander's mana value").
                if f.controller.is_none()
                    && f.owner.is_some()
                    && **f
                        == (v2::ObjectFilter {
                            flags: v2::FilterFlags::IS_COMMANDER,
                            owner: f.owner,
                            ..Default::default()
                        })
                {
                    let player = match f.owner {
                        Some(ast::ControllerRelation::You | ast::ControllerRelation::OwnerYou) => {
                            Some(ResolvingPlayer::Controller)
                        }
                        Some(
                            ast::ControllerRelation::ThatPlayer
                            | ast::ControllerRelation::OwnerThatPlayer,
                        ) => Some(ResolvingPlayer::UniqueRelatedPlayer),
                        Some(
                            ast::ControllerRelation::TargetPlayer
                            | ast::ControllerRelation::TargetOpponent,
                        ) => Some(ResolvingPlayer::TargetPlayer),
                        Some(ast::ControllerRelation::DefendingPlayer) => {
                            Some(ResolvingPlayer::DefendingPlayer)
                        }
                        Some(ast::ControllerRelation::ActivePlayer) => {
                            Some(ResolvingPlayer::ActivePlayer)
                        }
                        Some(ast::ControllerRelation::EnchantedPlayer) => {
                            Some(ResolvingPlayer::EnchantedPlayer)
                        }
                        _ => None,
                    };
                    if let Some(player) = player {
                        return Ok(EngineValueExpr::CommanderStat {
                            player,
                            stat: stat_kind,
                        });
                    }
                }
                // Multi-zone commander stat lookup (e.g. Stinging Study: "the mana value of a
                // commander you own on the battlefield or in the command zone").
                if f.zones.len() == 2
                    && f.zones.iter().any(|z| z.zone == v2::ZoneKind::Battlefield)
                    && f.zones.iter().any(|z| z.zone == v2::ZoneKind::CommandZone)
                {
                    let mut bf_flt = f.clone();
                    bf_flt.zones.clear();
                    let bf_ef = lower_object_filter(&bf_flt, ctx)?;
                    let bf_expr = EngineValueExpr::Aggregate {
                        filter: Box::new(bf_ef),
                        stat: stat_kind,
                        op: StatAggregate::Max,
                    };
                    let cmd_expr = EngineValueExpr::QueryAggregate {
                        query: Box::new(ObjectQuery::zone(
                            spellwake_engine::toolbox::QueryZone::Command,
                            bf_ef,
                        )),
                        op: spellwake_engine::program::QueryAggregateOp::Stat {
                            stat: stat_kind,
                            op: StatAggregate::Max,
                        },
                    };
                    return Ok(EngineValueExpr::conditional(
                        bf_expr.clone(),
                        Comparison::GreaterOrEqual,
                        cmd_expr.clone(),
                        bf_expr,
                        cmd_expr,
                    ));
                }
            }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::SacrificedObject)
            ) {
                if let Some(binding) = ctx.last_moved_binding
                    && Some(binding) != ctx.bindings.last_drawn_binding
                {
                    return Ok(EngineValueExpr::BoundStat {
                        binding,
                        stat: stat_kind,
                        op: StatAggregate::Sum,
                    });
                }
                let cost_subject = match stat_kind {
                    ObjectStatKind::ManaValue
                    | ObjectStatKind::ColorCount
                    | ObjectStatKind::MutatedCount
                    | ObjectStatKind::Intensity
                    | ObjectStatKind::TimesAttackedThisTurn
                    | ObjectStatKind::EntryChosenNumber
                    | ObjectStatKind::ColoredManaSymbols
                    | ObjectStatKind::ManaSymbolsOfColor(_)
                    | ObjectStatKind::TimesRegeneratedThisTurn
                    | ObjectStatKind::TotalToxic
                    | ObjectStatKind::ModesChosen
                    | ObjectStatKind::HasNonKeywordAbilities
                    | ObjectStatKind::WordsInName
                    | ObjectStatKind::UniqueVowelsInName
                    | ObjectStatKind::ChosenLetterCountInName(_)
                    | ObjectStatKind::LinesOfRulesText
                    | ObjectStatKind::LinesOfFlavorText
                    | ObjectStatKind::CapitalLettersInRulesText
                    | ObjectStatKind::PunctuationMarksInTextBox
                    | ObjectStatKind::MaxNumberInTextBox
                    | ObjectStatKind::RefersToAnyCounter
                    | ObjectStatKind::ChecklistAllMarked
                    | ObjectStatKind::TriggeredAbilityCount
                    | ObjectStatKind::HasHat
                    | ObjectStatKind::HeldAboveBattlefield
                    | ObjectStatKind::HandsTouchingCount
                    | ObjectStatKind::ArtCracksCovered
                    | ObjectStatKind::SignaturesCount
                    | ObjectStatKind::UntouchedItemsInArtCount
                    | ObjectStatKind::StoredDieResultsCount
                    | ObjectStatKind::StoredDieResultAt(_)
                    | ObjectStatKind::BingoRowsCompleted
                    | ObjectStatKind::HasRarityMask(_)
                    | ObjectStatKind::SharedCardTypesWithSourceExiled
                    | ObjectStatKind::SharedColorsWithSourceChosen
                    | ObjectStatKind::ExcessDamageDealtThisResolution
                    | ObjectStatKind::MarkedDamage
                    | ObjectStatKind::DiceInStack => ValueObjectRef::SacrificedPermanent,
                    ObjectStatKind::Power
                    | ObjectStatKind::Toughness
                    | ObjectStatKind::BasePower
                    | ObjectStatKind::BaseToughness => ValueObjectRef::SacrificedCreature,
                    ObjectStatKind::Loyalty => {
                        return Err(LoweringError::Unsupported("v2:value:sacrificed-loyalty"));
                    }
                };
                return Ok(EngineValueExpr::ObjectStat {
                    subject: cost_subject,
                    stat: stat_kind,
                });
            }
            if matches!(subject.as_ref(), v2::SubjectRef::ExiledCardsUsedToCraft)
                || matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Group(f)
                        if f.predicates
                            .iter()
                            .any(|p| matches!(p, v2::FilterPredicate::UsedToCraft))
                )
            {
                return Ok(EngineValueExpr::ZoneAggregate {
                    zone: ValueZone::LinkedExile,
                    filter: Box::new(EngineObjectFilter::any()),
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            if ctx.last_moved_binding.is_none()
                && ctx.in_loop_object.is_none()
                && ctx.last_zone_put.is_none()
                && !ctx.has_exiled_cost_card
                && !ctx.is_spell_body
                && ctx.link_exiles_to_source
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard
                    )
                )
            {
                return Ok(EngineValueExpr::ZoneAggregate {
                    zone: ValueZone::LinkedExile,
                    filter: Box::new(EngineObjectFilter::any()),
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            if let Some(binding) = ctx.last_moved_binding
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ExiledObject
                            | v2::AnaphoraRef::TheExiledCard
                            | v2::AnaphoraRef::DiscardedObject
                    )
                )
            {
                return Ok(EngineValueExpr::BoundStat {
                    binding,
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            if ctx.last_moved_binding.is_some()
                && ctx.last_moved_binding == ctx.bindings.last_drawn_binding
                && let Some(rev_b) = ctx.last_reveal_binding
                && Some(rev_b) != ctx.bindings.last_drawn_binding
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::RevealedCard
                            | v2::AnaphoraRef::ThatObject
                    )
                )
            {
                return Ok(EngineValueExpr::BoundStat {
                    binding: rev_b,
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            let drawn_hijacks_sacrificed = ctx.last_sacrificed_selected_cost
                && !ctx.has_object_target
                && ctx.last_moved_binding.is_some()
                && ctx.last_moved_binding == ctx.bindings.last_drawn_binding
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThatObject
                    )
                );
            if !drawn_hijacks_sacrificed
                && let Some(binding) = ctx.last_moved_binding
                && ((!ctx.in_trigger
                    && !ctx.has_object_target
                    && matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatCard
                                | v2::AnaphoraRef::ThatToken
                                | v2::AnaphoraRef::ThatLand
                                | v2::AnaphoraRef::ThatObject
                        )
                    ))
                    || (ctx.last_unchosen_binding.is_some()
                        && matches!(
                            subject.as_ref(),
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::RevealedCard
                            )
                        ))
                    || (ctx.last_reveal_binding == Some(binding)
                        && matches!(
                            subject.as_ref(),
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::ThatCard
                                    | v2::AnaphoraRef::RevealedCard
                                    | v2::AnaphoraRef::ThatObject
                            )
                        )))
            {
                return Ok(EngineValueExpr::BoundStat {
                    binding,
                    stat: stat_kind,
                    op: StatAggregate::Sum,
                });
            }
            if ctx.in_trigger
                && !ctx.trigger_has_participant
                && !ctx.has_object_target
                && ctx.last_moved_binding.is_none()
                && let v2::SubjectRef::Group(f) = subject.as_ref()
                && is_bare_trigger_antecedent_filter(f)
            {
                return Ok(EngineValueExpr::ObjectStat {
                    subject: ValueObjectRef::TriggerSubject,
                    stat: stat_kind,
                });
            }
            let subj = match lower_value_object_ref(subject, ctx)? {
                ValueObjectRef::SacrificedCreature => ValueObjectRef::SacrificedPermanent,
                other => other,
            };
            Ok(EngineValueExpr::ObjectStat {
                subject: subj,
                stat: stat_kind,
            })
        }
        v2::ValueExpr::AggregateStat { op, stat, filter } => {
            lower_aggregate_stat_expr(*op, *stat, filter, ctx)
        }
        v2::ValueExpr::PlayerStat { player, stat } => lower_player_stat_expr(*player, *stat, ctx),
        v2::ValueExpr::OpponentsCount => Ok(EngineValueExpr::OpponentsCount),
        v2::ValueExpr::EventCountThisTurn {
            event,
            player,
            exclude_first,
        } => lower_event_count_this_turn(*event, *player, *exclude_first, ctx),
        v2::ValueExpr::ManaSpentFromFilter(filter) => lower_mana_spent_from_filter(filter, ctx),
        v2::ValueExpr::Speed(player) => {
            let ap = lower_world_affected_players(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:speed-other-player"))?;
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerSpeed(ap)))
        }
        v2::ValueExpr::SnowManaSpent => Ok(EngineValueExpr::EventValue(
            EventValueKind::ManaSpentFromTrait {
                source: spellwake_engine::program::ManaSourceTrait::Snow,
                triggering_spell: ctx.trigger_is_spell_cast,
            },
        )),
        v2::ValueExpr::DistinctManaValues(zone) => {
            if zone.zone == v2::ZoneKind::Graveyard {
                let single_player = match zone.owner {
                    v2::ZoneOwner::Default | v2::ZoneOwner::You => {
                        Some(ResolvingPlayer::Controller)
                    }
                    v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                        Some(ResolvingPlayer::TargetPlayer)
                    }
                    v2::ZoneOwner::DefendingPlayer => Some(ResolvingPlayer::DefendingPlayer),
                    v2::ZoneOwner::EnchantedPlayer => Some(ResolvingPlayer::EnchantedPlayer),
                    v2::ZoneOwner::ThatPlayer => Some(lower_world_resolving_player(
                        v2::PlayerRef::ThatPlayer,
                        ctx,
                    )?),
                    v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers => Some(
                        lower_world_resolving_player(v2::PlayerRef::ItsController, ctx)?,
                    ),
                    _ => None,
                };
                if let Some(player) = single_player {
                    return Ok(EngineValueExpr::DistinctManaValuesInGraveyard(player));
                }
            }
            let vz = lower_value_zone(*zone, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DistinctManaValuesMatching {
                    zone: vz,
                    filter: Box::new(EngineObjectFilter::any()),
                },
            ))
        }
        v2::ValueExpr::ManaPaidThisWay => {
            if let Some(expr) = ctx.last_paid_mana_expr.clone() {
                Ok(expr)
            } else {
                Ok(EngineValueExpr::EventValue(if ctx.trigger_is_spell_cast {
                    EventValueKind::TriggeringSpellManaSpent
                } else {
                    EventValueKind::ManaSpentToCast
                }))
            }
        }
        v2::ValueExpr::ColorsOfManaSpent => Ok(EngineValueExpr::EventValue(
            EventValueKind::ColorsSpentToCast,
        )),
        v2::ValueExpr::TargetsBeyondFirst => {
            Err(LoweringError::Unsupported("v2:value:targets-beyond-first"))
        }
        v2::ValueExpr::CommanderCastCount(player) => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CommanderCastCount(rp),
            ))
        }
        v2::ValueExpr::DamageDealtToOpponentsThisTurn { noncombat_only } => {
            Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::DamageDealtToPlayer {
                    combat_only: false,
                    noncombat_only: *noncombat_only,
                    source_filter: None,
                    any_recipient: false,
                },
                AffectedPlayers::EachOpponent,
                TurnEventAggregate::Sum,
            ))))
        }
        v2::ValueExpr::MutatedCount => Ok(EngineValueExpr::ObjectStat {
            subject: ValueObjectRef::AbilitySource,
            stat: ObjectStatKind::MutatedCount,
        }),
        v2::ValueExpr::ObjectIntensity(subject) => Ok(EngineValueExpr::ObjectStat {
            subject: lower_value_object_ref(subject, ctx)?,
            stat: ObjectStatKind::Intensity,
        }),
        v2::ValueExpr::DistinctCounterKinds(filter) => {
            if filter
                .zones
                .iter()
                .any(|z| z.zone != v2::ZoneKind::Battlefield)
            {
                return Err(LoweringError::Unsupported(
                    "v2:value:distinct-counter-kinds",
                ));
            }
            let ef = lower_object_filter(filter, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(ObjectQuery::zone(
                    spellwake_engine::toolbox::QueryZone::Battlefield,
                    ef,
                )),
                op: spellwake_engine::program::QueryAggregateOp::DistinctCounterKinds,
            })
        }
        v2::ValueExpr::DistinctCardTypesAmong(filter) => {
            lower_distinct_card_types_among(filter, ctx)
        }
        v2::ValueExpr::PlayersWhoDidThisTurn {
            event,
            opponents_only,
        } => {
            let players = if *opponents_only {
                AffectedPlayers::EachOpponent
            } else {
                AffectedPlayers::EachPlayer
            };
            let metric = match event {
                v2::TurnEventKind::SpellCast => TurnEventMetric::SpellsCast {
                    filter: None,
                    from_zone: None,
                },
                v2::TurnEventKind::CardDrawn => TurnEventMetric::CardsDrawn,
                v2::TurnEventKind::CardDiscarded => TurnEventMetric::CardsDiscarded,
                v2::TurnEventKind::LifeGained => TurnEventMetric::LifeGained,
                v2::TurnEventKind::LifeLost => TurnEventMetric::LifeLost,
                v2::TurnEventKind::CreatureDied => TurnEventMetric::GraveyardArrivals {
                    filter: Some(Box::new(EngineObjectFilter::creature())),
                    from_zones: vec![SourceZoneKind::Battlefield],
                },
            };
            Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                metric,
                players,
                TurnEventAggregate::CountAtLeast(1),
            ))))
        }
        v2::ValueExpr::DamageDealtToPlayerThisTurn(player) => {
            let (players, aggregate) = match player {
                v2::PlayerRef::AnyOpponent => {
                    (AffectedPlayers::EachOpponent, TurnEventAggregate::Max)
                }
                v2::PlayerRef::AnyPlayer => (AffectedPlayers::EachPlayer, TurnEventAggregate::Max),
                other => (
                    lower_world_affected_players(*other, ctx)?,
                    TurnEventAggregate::Sum,
                ),
            };
            Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::DamageDealtToPlayer {
                    combat_only: false,
                    noncombat_only: false,
                    source_filter: None,
                    any_recipient: false,
                },
                players,
                aggregate,
            ))))
        }
        v2::ValueExpr::StatDifference(subject) => {
            let power = lower_value_expr(
                &v2::ValueExpr::ObjectStat {
                    subject: subject.clone(),
                    stat: ast::StatKind::Power,
                },
                ctx,
            )?;
            let toughness = lower_value_expr(
                &v2::ValueExpr::ObjectStat {
                    subject: subject.clone(),
                    stat: ast::StatKind::Toughness,
                },
                ctx,
            )?;
            Ok(EngineValueExpr::conditional(
                power.clone(),
                Comparison::GreaterOrEqual,
                toughness.clone(),
                EngineValueExpr::Sub(Box::new(power.clone()), Box::new(toughness.clone())),
                EngineValueExpr::Sub(Box::new(toughness), Box::new(power)),
            ))
        }
        v2::ValueExpr::HighestLifeTotal => {
            let you = EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLife);
            let opp = EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxLife);
            Ok(EngineValueExpr::conditional(
                you.clone(),
                Comparison::GreaterOrEqual,
                opp.clone(),
                you,
                opp,
            ))
        }
        v2::ValueExpr::ConvokedCount => Ok(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                )),
                name: "convoked_count".to_owned(),
            },
        ))),
        v2::ValueExpr::VisitedAttractionsThisTurn => Ok(EngineValueExpr::TurnEvent(Box::new(
            spellwake_engine::program::TurnEventQuery::new(
                spellwake_engine::program::TurnEventMetric::AttractionsVisited,
                AffectedPlayers::One(ResolvingPlayer::Controller),
                spellwake_engine::program::TurnEventAggregate::Sum,
            ),
        ))),
        v2::ValueExpr::DifferenceBetween(a, b) => {
            if a == b {
                if let v2::ValueExpr::ObjectStat { subject, stat } = a.as_ref()
                    && let Some(binding) = ctx.last_moved_binding
                    && matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::Them
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::ThoseCreatures
                                | v2::AnaphoraRef::ThosePermanents
                                | v2::AnaphoraRef::ThoseCards
                                | v2::AnaphoraRef::ChosenObject
                                | v2::AnaphoraRef::It
                        )
                    )
                {
                    let stat_kind = lower_stat_kind(*stat);
                    return Ok(EngineValueExpr::Sub(
                        Box::new(EngineValueExpr::BoundStat {
                            binding,
                            stat: stat_kind,
                            op: StatAggregate::Max,
                        }),
                        Box::new(EngineValueExpr::BoundStat {
                            binding,
                            stat: stat_kind,
                            op: StatAggregate::Min,
                        }),
                    ));
                }
                return Err(LoweringError::Unsupported("v2:value:difference-between"));
            }
            let va = lower_value_expr(a, ctx)?;
            let vb = lower_value_expr(b, ctx)?;
            Ok(EngineValueExpr::conditional(
                va.clone(),
                Comparison::GreaterOrEqual,
                vb.clone(),
                EngineValueExpr::Sub(Box::new(va.clone()), Box::new(vb.clone())),
                EngineValueExpr::Sub(Box::new(vb), Box::new(va)),
            ))
        }
        v2::ValueExpr::CountPlayersWithCondition {
            opponents_only,
            condition,
        } => lower_count_players_with_condition(*opponents_only, condition, ctx),
        v2::ValueExpr::Add(a, b) => Ok(EngineValueExpr::Add(
            Box::new(lower_value_expr(a, ctx)?),
            Box::new(lower_value_expr(b, ctx)?),
        )),
        v2::ValueExpr::Sub(a, b) => Ok(EngineValueExpr::Sub(
            Box::new(lower_value_expr(a, ctx)?),
            Box::new(lower_value_expr(b, ctx)?),
        )),
        v2::ValueExpr::Mul(a, b) => {
            if let Some(k) = lower_value_const(b) {
                Ok(EngineValueExpr::Scale {
                    expr: Box::new(lower_value_expr(a, ctx)?),
                    factor: RulesInteger::from(i64::from(k)),
                })
            } else if let Some(k) = lower_value_const(a) {
                Ok(EngineValueExpr::Scale {
                    expr: Box::new(lower_value_expr(b, ctx)?),
                    factor: RulesInteger::from(i64::from(k)),
                })
            } else {
                Ok(EngineValueExpr::Mul(
                    Box::new(lower_value_expr(a, ctx)?),
                    Box::new(lower_value_expr(b, ctx)?),
                ))
            }
        }
        v2::ValueExpr::Div {
            expr: inner,
            denom,
            rounding,
        } => {
            let d = u16::try_from(*denom)
                .ok()
                .and_then(NonZeroU16::new)
                .ok_or(LoweringError::Unsupported("v2:value:invalid-divisor"))?;
            Ok(EngineValueExpr::div_const(
                lower_value_expr(inner, ctx)?,
                d,
                matches!(rounding, ast::Rounding::Up),
            ))
        }
        // --- Stage 4B Pillar 5 ---
        v2::ValueExpr::StartingLifeTotal(player) => {
            let rp = match player {
                v2::PlayerRef::ThatPlayer if ctx.last_player_target.is_some() => {
                    ctx.last_player_target.expect("checked is_some")
                }
                other => super::atoms::lower_world_resolving_player(*other, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:value:starting-life-other"))?,
            };
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::StartingLife(
                rp,
            )))
        }
        v2::ValueExpr::HalfStartingLifeTotal { player, rounding } => {
            let rp = match player {
                v2::PlayerRef::TargetPlayer
                | v2::PlayerRef::TargetOpponent
                | v2::PlayerRef::Targeted { .. } => ResolvingPlayer::TargetPlayer,
                v2::PlayerRef::ThatPlayer => ctx
                    .last_player_target
                    .unwrap_or(ResolvingPlayer::TargetPlayer),
                other => super::atoms::lower_world_resolving_player(*other, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:value:half-starting-life-other"))?,
            };
            const TWO: NonZeroU16 = match NonZeroU16::new(2) {
                Some(v) => v,
                None => unreachable!(),
            };
            Ok(EngineValueExpr::div_const(
                EngineValueExpr::PlayerStat(PlayerStatExpr::StartingLife(rp)),
                TWO,
                matches!(rounding, ast::Rounding::Up),
            ))
        }
        v2::ValueExpr::CoinsHeadsCount => {
            Ok(EngineValueExpr::EventValue(EventValueKind::CoinFlipsWon))
        }
        v2::ValueExpr::CoinsTailsCount => {
            Ok(EngineValueExpr::EventValue(EventValueKind::CoinFlipsLost))
        }
        v2::ValueExpr::MaxPlayerCount {
            filter,
            opponents_only,
        } => lower_extreme_player_count(filter, *opponents_only, true, ctx),
        v2::ValueExpr::MinPlayerCount {
            filter,
            opponents_only,
        } => lower_extreme_player_count(filter, *opponents_only, false, ctx),
        v2::ValueExpr::HighestOpponentLife => {
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxLife))
        }
        v2::ValueExpr::LowestOpponentLife => {
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMinLife))
        }
        v2::ValueExpr::PlayerPriorActionCount { player, action } => {
            if matches!(player, v2::PlayerRef::ThatPlayer)
                && ctx.in_loop_player
                && let Some((bound_action, ref key)) = ctx.player_prior_action_track
                && bound_action == *action
            {
                Ok(EngineValueExpr::StateTrackInt(Box::new(key.clone())))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:value:player-prior-action-count",
                ))
            }
        }
        v2::ValueExpr::CountersPutThisTurn {
            player,
            kind,
            filter,
        } => {
            if *player == Some(v2::PlayerRef::You)
                && *kind == v2::CounterKind::Any
                && is_plain_creature_filter_no_ctrl(filter)
            {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::CountersPlacedOnCreaturesThisTurn,
                ))
            } else {
                let players = match player {
                    None => AffectedPlayers::EachPlayer,
                    Some(v2::PlayerRef::AnyOpponent) => AffectedPlayers::EachOpponent,
                    Some(v2::PlayerRef::AnyPlayer) => AffectedPlayers::EachPlayer,
                    Some(other) => lower_world_affected_players(*other, ctx)?,
                };
                let ck = match kind {
                    v2::CounterKind::Any => None,
                    other => Some(lower_counter_kind(other)?),
                };
                let obj_filter = if filter.is_empty() {
                    None
                } else {
                    Some(Box::new(lower_object_filter(filter, ctx)?))
                };
                Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::CountersPlaced {
                        kind: ck,
                        filter: obj_filter,
                    },
                    players,
                    TurnEventAggregate::Sum,
                ))))
            }
        }
        v2::ValueExpr::SpellsCastByPlayerThisTurn { player, filter } => {
            if matches!(
                player,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::AnyPlayer
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:value:spells-cast-by-player-quantifier",
                ));
            }
            let mut cleaned = filter.as_ref().clone();
            let from_zone = match cleaned.zones.as_slice() {
                [] => None,
                [only] => {
                    let z = *only;
                    cleaned.zones.clear();
                    Some(lower_source_zone_filter(z)?)
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:value:spells-cast-multi-zone",
                    ));
                }
            };
            let players = lower_world_affected_players(*player, ctx)?;
            let obj_filter = lower_object_filter(&cleaned, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::SpellsCastMatchingThisTurn {
                    players,
                    filter: Box::new(obj_filter),
                    from_zone,
                },
            ))
        }
        v2::ValueExpr::PlayersBeingAttackedCount { opponents_only } => {
            let players = if *opponents_only {
                spellwake_engine::program::AffectedPlayers::EachOpponent
            } else {
                spellwake_engine::program::AffectedPlayers::EachPlayer
            };
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::PlayersBeingAttacked(players),
            ))
        }
        v2::ValueExpr::TokensCreatedThisTurn { player, filter } => {
            if *player == v2::PlayerRef::You && filter.is_none() {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::CreatedTokensThisTurn,
                ))
            } else {
                let (players, aggregate) = match player {
                    v2::PlayerRef::AnyOpponent => {
                        (AffectedPlayers::EachOpponent, TurnEventAggregate::Max)
                    }
                    v2::PlayerRef::AnyPlayer => {
                        (AffectedPlayers::EachPlayer, TurnEventAggregate::Max)
                    }
                    other => (
                        lower_world_affected_players(*other, ctx)?,
                        TurnEventAggregate::Sum,
                    ),
                };
                let obj_filter = filter
                    .as_ref()
                    .map(|f| lower_object_filter(f, ctx).map(Box::new))
                    .transpose()?;
                Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::TokensCreated { filter: obj_filter },
                    players,
                    aggregate,
                ))))
            }
        }
        v2::ValueExpr::PermanentsSacrificedThisTurn { player, filter } => {
            let players = lower_world_affected_players(*player, ctx)?;
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::SacrificedMatchingThisTurn {
                    players,
                    filter: Box::new(obj_filter),
                },
            ))
        }
        v2::ValueExpr::CardsPutIntoGraveyardThisTurn {
            zone_owner,
            from,
            exclude_from,
        } => {
            if matches!(zone_owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                && from.is_none()
                && exclude_from.is_none()
            {
                return Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::CardsEnteredGraveyardThisTurn,
                ));
            }
            if matches!(*zone_owner, v2::ZoneOwner::Opponent)
                && from.is_none()
                && exclude_from.is_none()
            {
                return Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::GraveyardArrivals {
                        filter: None,
                        from_zones: Vec::new(),
                    },
                    AffectedPlayers::EachOpponent,
                    TurnEventAggregate::Max,
                ))));
            }
            let controller = match *zone_owner {
                v2::ZoneOwner::You | v2::ZoneOwner::Default => Some(ResolvingPlayer::Controller),
                v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => None,
                v2::ZoneOwner::ThatPlayer => Some(lower_world_resolving_player(
                    v2::PlayerRef::ThatPlayer,
                    ctx,
                )?),
                v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                    Some(ResolvingPlayer::TargetPlayer)
                }
                v2::ZoneOwner::DefendingPlayer => Some(ResolvingPlayer::DefendingPlayer),
                v2::ZoneOwner::EnchantedPlayer => Some(ResolvingPlayer::EnchantedPlayer),
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:value:cards-put-into-graveyard-this-turn",
                    ));
                }
            };
            match (*from, *exclude_from) {
                (None, None) => Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                        filter: Box::new(EngineObjectFilter::any()),
                        from_battlefield_only: false,
                        controller,
                    },
                )),
                (Some(v2::ZoneKind::Battlefield), None) => Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                        filter: Box::new(EngineObjectFilter::any()),
                        from_battlefield_only: true,
                        controller,
                    },
                )),
                (None, Some(v2::ZoneKind::Battlefield)) => Ok(EngineValueExpr::Sub(
                    Box::new(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                            filter: Box::new(EngineObjectFilter::any()),
                            from_battlefield_only: false,
                            controller,
                        },
                    )),
                    Box::new(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                            filter: Box::new(EngineObjectFilter::any()),
                            from_battlefield_only: true,
                            controller,
                        },
                    )),
                )),
                (Some(z), None) => {
                    let from_zone = match z {
                        v2::ZoneKind::Battlefield => SourceZoneKind::Battlefield,
                        v2::ZoneKind::Graveyard => SourceZoneKind::Graveyard,
                        v2::ZoneKind::Hand => SourceZoneKind::Hand,
                        v2::ZoneKind::Library => SourceZoneKind::Library,
                        v2::ZoneKind::Exile => SourceZoneKind::Exile,
                        v2::ZoneKind::CommandZone => SourceZoneKind::Command,
                        v2::ZoneKind::Stack => SourceZoneKind::Stack,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:value:cards-put-into-graveyard-this-turn",
                            ));
                        }
                    };
                    let players =
                        controller.map_or(AffectedPlayers::EachPlayer, AffectedPlayers::One);
                    Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::GraveyardArrivals {
                            filter: None,
                            from_zones: vec![from_zone],
                        },
                        players,
                        TurnEventAggregate::Sum,
                    ))))
                }
                _ => Err(LoweringError::Unsupported(
                    "v2:value:cards-put-into-graveyard-this-turn",
                )),
            }
        }
        v2::ValueExpr::PlayersAttackedThisCombat {
            attacker,
            opponents_only: _,
        } => {
            if *attacker == v2::PlayerRef::You {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentsAttackedThisCombat,
                ))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:value:players-attacked-this-combat",
                ))
            }
        }
        v2::ValueExpr::DistinctCardTypesSacrificedThisTurn { player, filter } => {
            let filter_ok = filter.as_deref().is_none_or(is_plain_any_permanent_filter);
            if *player == v2::PlayerRef::You && filter_ok {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::DistinctCardTypesSacrificedThisTurn,
                ))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:value:distinct-card-types-sacrificed",
                ))
            }
        }
        v2::ValueExpr::DungeonsCompleted { player, distinct } => {
            if *distinct {
                let rp = super::atoms::lower_world_resolving_player(*player, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:value:dungeons-completed"))?;
                Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                    rp,
                    spellwake_engine::program::TrackedPlayerStat::DistinctCompletedDungeons,
                )))
            } else if *player == v2::PlayerRef::You {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::CompletedDungeons,
                ))
            } else {
                Err(LoweringError::Unsupported("v2:value:dungeons-completed"))
            }
        }
        v2::ValueExpr::ExcessOverYourCount {
            player,
            filter,
            your_filter,
        } => lower_excess_over_your_count(*player, filter, your_filter, ctx),
        v2::ValueExpr::DamageDealtToSubjectThisTurn { target, source } => {
            if let Some(src_flt) = source {
                let (players, cleaned_src) = match src_flt.controller {
                    Some(ast::ControllerRelation::ThatPlayer) => {
                        let mut f = src_flt.as_ref().clone();
                        f.controller = Some(ast::ControllerRelation::You);
                        let rp = lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)?;
                        (AffectedPlayers::One(rp), f)
                    }
                    _ => (
                        AffectedPlayers::One(ResolvingPlayer::Controller),
                        src_flt.as_ref().clone(),
                    ),
                };
                let eng_src = lower_object_filter(&cleaned_src, ctx)?;
                if let v2::SubjectRef::Player(p) = target.as_ref() {
                    let target_players = lower_world_affected_players(*p, ctx)?;
                    return Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                        TurnEventMetric::DamageDealtToPlayer {
                            combat_only: false,
                            noncombat_only: false,
                            source_filter: Some(Box::new(eng_src)),
                            any_recipient: false,
                        },
                        target_players,
                        TurnEventAggregate::Sum,
                    ))));
                }
                let vr = lower_value_object_ref(target, ctx)?;
                return Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::DamageDealtToObject {
                        subject: vr,
                        combat_only: false,
                        noncombat_only: false,
                        source_filter: Some(Box::new(eng_src)),
                    },
                    players,
                    TurnEventAggregate::Sum,
                ))));
            }
            if let v2::SubjectRef::Player(p) = target.as_ref() {
                let target_players = lower_world_affected_players(*p, ctx)?;
                return Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    TurnEventMetric::DamageDealtToPlayer {
                        combat_only: false,
                        noncombat_only: false,
                        source_filter: None,
                        any_recipient: false,
                    },
                    target_players,
                    TurnEventAggregate::Sum,
                ))));
            }
            let vr = lower_value_object_ref(target, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DamageReceivedThisTurn {
                    subject: vr,
                    excess_only: false,
                },
            ))
        }
        v2::ValueExpr::RingTemptedCount(v2::PlayerRef::You) => {
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::RingLevel))
        }
        v2::ValueExpr::AttackingPlayersTargetsCount {
            attacker: v2::PlayerRef::You,
            opponents_only: true,
        } => Ok(EngineValueExpr::PlayerStat(
            PlayerStatExpr::OpponentsAttackedThisCombat,
        )),
        v2::ValueExpr::CrimesCommittedThisTurn(player) => {
            let role = super::atoms::lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CrimesCommittedThisTurn(role),
            ))
        }
        v2::ValueExpr::SpellsCastOutsideHandThisTurn(player) => match player {
            v2::PlayerRef::You => Ok(EngineValueExpr::Sub(
                Box::new(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::ControllerSpellsCastThisTurn,
                )),
                Box::new(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::CastSpellsFromHandThisTurn,
                )),
            )),
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::AnyPlayer => {
                Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
            }
            other => {
                let players = lower_world_affected_players(*other, ctx)?;
                Ok(EngineValueExpr::Sub(
                    Box::new(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::SpellsCastMatchingThisTurn {
                            players,
                            filter: Box::new(EngineObjectFilter::any()),
                            from_zone: None,
                        },
                    )),
                    Box::new(EngineValueExpr::PlayerStat(
                        PlayerStatExpr::SpellsCastMatchingThisTurn {
                            players,
                            filter: Box::new(EngineObjectFilter::any()),
                            from_zone: Some(SourceZoneFilter::Hand),
                        },
                    )),
                ))
            }
        },
        v2::ValueExpr::KeywordsAmongListCount { filter, keywords } => {
            if !filter.required_keywords.is_empty() || keywords.is_empty() {
                return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"));
            }
            let mut seen = Vec::with_capacity(keywords.len());
            for kw in keywords {
                if !seen.contains(kw) {
                    seen.push(*kw);
                }
            }
            let mut sum_expr: Option<EngineValueExpr> = None;
            for kw in seen {
                let mut f_kw = filter.as_ref().clone();
                f_kw.required_keywords.push(kw);
                f_kw.keywords_match_any = false;
                let cnt = lower_count_expr(&f_kw, ctx)?;
                let present = EngineValueExpr::conditional(
                    cnt,
                    Comparison::GreaterOrEqual,
                    EngineValueExpr::literal(1),
                    EngineValueExpr::literal(1),
                    EngineValueExpr::literal(0),
                );
                sum_expr = Some(match sum_expr {
                    None => present,
                    Some(prev) => EngineValueExpr::Add(Box::new(prev), Box::new(present)),
                });
            }
            sum_expr.ok_or(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::RingTemptedCount(_) => {
            Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::TimesDescendedThisTurn(v2::PlayerRef::You) => Ok(
            EngineValueExpr::PlayerStat(PlayerStatExpr::DescendedThisTurn),
        ),
        v2::ValueExpr::TimesDescendedThisTurn(_) => {
            Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::VotesCount {
            option_name: Some(name),
            for_player: None,
        } => {
            let idx = ctx
                .lookup_vote_option_label(name)
                .ok_or(LoweringError::Unsupported("v2:value:unsupported-pillar5"))?;
            Ok(EngineValueExpr::EventValue(EventValueKind::VoteCount(idx)))
        }
        v2::ValueExpr::VotesCount {
            option_name: None,
            for_player: Some(player),
        } => {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:unsupported-pillar5"))?;
            Ok(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                    )),
                    name: "vote_count".to_owned(),
                },
            )))
        }
        v2::ValueExpr::PlayersWhoLostGame => {
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::PlayersLostGame,
            )))
        }
        v2::ValueExpr::MaxOpponentEventThisTurn { event } => {
            use spellwake_engine::program::OpponentTurnStat;
            let stat = match event {
                v2::TurnEventKind::SpellCast => OpponentTurnStat::CastSpells,
                v2::TurnEventKind::CardDrawn => OpponentTurnStat::DrewCards,
                v2::TurnEventKind::CardDiscarded => OpponentTurnStat::Discarded,
                v2::TurnEventKind::LifeGained => OpponentTurnStat::GainedLife,
                v2::TurnEventKind::LifeLost => OpponentTurnStat::LostLife,
                v2::TurnEventKind::CreatureDied => {
                    return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"));
                }
            };
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::OpponentMaxTurnStat(stat),
            )))
        }
        v2::ValueExpr::MaxDamageDealtBySingleSourceThisTurn {
            source,
            target,
            include_players,
        } => {
            let is_unconstrained = |f: &v2::ObjectFilter| {
                let mut stripped = f.clone();
                stripped.any_permanent = false;
                stripped.is_empty()
            };
            if *include_players && is_unconstrained(source) && is_unconstrained(target) {
                Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                    ResolvingPlayer::Controller,
                    spellwake_engine::program::TrackedPlayerStat::MaxDamageDealtBySingleSourceThisTurn,
                )))
            } else {
                Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
            }
        }
        v2::ValueExpr::TimesAttackedThisTurn(subj) => {
            let subject = lower_value_object_ref(subj, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:unsupported-pillar5"))?;
            Ok(EngineValueExpr::ObjectStat {
                subject,
                stat: ObjectStatKind::TimesAttackedThisTurn,
            })
        }
        v2::ValueExpr::PriorDifference => {
            if let Some((high, low)) = ctx.prior_compare_diff.clone() {
                Ok(EngineValueExpr::Sub(Box::new(high), Box::new(low)))
            } else {
                Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
            }
        }
        v2::ValueExpr::ManaByPlayerThisWay { lost: false, .. } => {
            if let Some(expr) = ctx.last_paid_mana_expr.clone() {
                Ok(expr)
            } else {
                Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
            }
        }
        v2::ValueExpr::ManaGroupSpentToCast(mana) => {
            let mut single: Option<(spellwake_engine::mana::ManaType, u16)> = None;
            let mut valid = !mana.symbols.is_empty();
            for sym in &mana.symbols {
                let mt = match sym {
                    v2::ManaSymbol::White => Some(spellwake_engine::mana::ManaType::White),
                    v2::ManaSymbol::Blue => Some(spellwake_engine::mana::ManaType::Blue),
                    v2::ManaSymbol::Black => Some(spellwake_engine::mana::ManaType::Black),
                    v2::ManaSymbol::Red => Some(spellwake_engine::mana::ManaType::Red),
                    v2::ManaSymbol::Green => Some(spellwake_engine::mana::ManaType::Green),
                    v2::ManaSymbol::Colorless => Some(spellwake_engine::mana::ManaType::Colourless),
                    _ => None,
                };
                match (mt, single) {
                    (Some(t), None) => single = Some((t, 1)),
                    (Some(t), Some((prev, n))) if t == prev => single = Some((prev, n + 1)),
                    _ => {
                        valid = false;
                        break;
                    }
                }
            }
            if valid && let Some((mt, count)) = single {
                let base = EngineValueExpr::SourceState(SourceStateExpr::ManaSpentFromTrait(
                    spellwake_engine::program::ManaSourceTrait::ManaType(mt),
                ));
                if count == 1 {
                    Ok(base)
                } else if let Some(divisor) = NonZeroU16::new(count) {
                    Ok(EngineValueExpr::div_const(base, divisor, false))
                } else {
                    Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
                }
            } else {
                Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
            }
        }
        v2::ValueExpr::ManaSymbolSpentOnX(sym) => {
            let tag = match sym {
                v2::ManaSymbol::White => "W",
                v2::ManaSymbol::Blue => "U",
                v2::ManaSymbol::Black => "B",
                v2::ManaSymbol::Red => "R",
                v2::ManaSymbol::Green => "G",
                _ => return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5")),
            };
            Ok(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                        spellwake_engine::toolbox::ObjectQuery::Source,
                    )),
                    name: format!("mana_spent_on_x_{tag}"),
                },
            )))
        }
        v2::ValueExpr::MatchingChosenColorsCount(subject) => {
            let obj_ref = match subject.as_ref() {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatPermanent,
                ) => ValueObjectRef::TriggerSubject,
                other => lower_value_object_ref(other, ctx)?,
            };
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::SharedColorsWithSourceChosen,
            })
        }
        v2::ValueExpr::ModesChosenCount(subject) => {
            let obj_ref = match subject.as_ref() {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatObject,
                ) if ctx.in_trigger && ctx.trigger_has_object_subject => {
                    ValueObjectRef::TriggerSubject
                }
                other => lower_value_object_ref(other, ctx)?,
            };
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::ModesChosen,
            })
        }
        v2::ValueExpr::DevotionToChosenColor => Ok(EngineValueExpr::DevotionToChosenColor),
        v2::ValueExpr::VotesCount { .. }
        | v2::ValueExpr::ChromaInActivationCosts { .. }
        | v2::ValueExpr::DieRollDistinctResults
        | v2::ValueExpr::AttackingPlayersTargetsCount { .. }
        | v2::ValueExpr::MinimumDeckSize => {
            Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::GreatestNotedNumber => Ok(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                )),
                name: "noted_number_this_turn".to_owned(),
            },
        ))),
        v2::ValueExpr::ManaByPlayerThisWay { lost: true, .. } => {
            Ok(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Global,
                    name: "mana_lost_this_way".to_owned(),
                },
            )))
        }
        v2::ValueExpr::SharedCardTypesWithExiledBySelf => Ok(EngineValueExpr::ObjectStat {
            subject: ValueObjectRef::TriggerSubject,
            stat: ObjectStatKind::SharedCardTypesWithSourceExiled,
        }),
        v2::ValueExpr::KeywordNumericValue {
            subject,
            keyword: v2::KeywordKind::Toxic,
        } => {
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::TotalToxic,
            })
        }
        v2::ValueExpr::KeywordNumericValue { .. } => {
            Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::ExtremeChosenNumber(op) => Ok(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Global,
                name: match op {
                    v2::AggregateOp::Max => "secret_number_max".to_owned(),
                    v2::AggregateOp::Min => "secret_number_min".to_owned(),
                    _ => return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5")),
                },
            },
        ))),
        v2::ValueExpr::HighBid => Ok(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Global,
                name: "high_bid".to_owned(),
            },
        ))),
        v2::ValueExpr::ManaColorsSpentThisWay(mask) => {
            const BITS: [(u8, &str); 5] = [
                (1, "upkeep_mana_W"),
                (2, "upkeep_mana_U"),
                (4, "upkeep_mana_B"),
                (8, "upkeep_mana_R"),
                (16, "upkeep_mana_G"),
            ];
            let mut acc: Option<EngineValueExpr> = None;
            for (bit, name) in BITS {
                if (mask.0 & bit) != 0 {
                    let term = EngineValueExpr::StateTrackInt(Box::new(
                        spellwake_engine::toolbox::StateTrackKeySpec {
                            scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                                ObjectQuery::Source,
                            )),
                            name: name.to_owned(),
                        },
                    ));
                    acc = Some(match acc {
                        None => term,
                        Some(prev) => EngineValueExpr::Add(Box::new(prev), Box::new(term)),
                    });
                }
            }
            acc.ok_or(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::OpponentsDealtDamageThisWay { combat_only } => {
            Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::DamageDealtToPlayer {
                    combat_only: *combat_only,
                    noncombat_only: false,
                    source_filter: None,
                    any_recipient: false,
                },
                AffectedPlayers::EachOpponent,
                TurnEventAggregate::CountAtLeast(1),
            ))))
        }
        v2::ValueExpr::EnergyTurnCount {
            player,
            paid: true,
            lost: true,
        } => {
            let rp = super::atoms::lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:unsupported-pillar5"))?;
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                rp,
                spellwake_engine::program::TrackedPlayerStat::EnergyPaidOrLostThisTurn,
            )))
        }
        v2::ValueExpr::EnergyTurnCount { .. } => {
            Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::ExiledUnderOpponentsControlThisTurn(flt)
            if is_plain_creature_filter_no_ctrl(flt) =>
        {
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                ResolvingPlayer::Controller,
                spellwake_engine::program::TrackedPlayerStat::OpponentsCreaturesExiledThisTurn,
            )))
        }
        v2::ValueExpr::ExiledUnderOpponentsControlThisTurn(_) => {
            Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::PlayersAttackedThisTurn {
            attacker: v2::PlayerRef::You,
            opponents_only: true,
        } => Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
            ResolvingPlayer::Controller,
            spellwake_engine::program::TrackedPlayerStat::OpponentsAttackedThisTurn,
        ))),
        v2::ValueExpr::PlayersAttackedThisTurn { .. } => {
            Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::UnspentManaCount { player, color } => {
            let rp = super::atoms::lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:unsupported-pillar5"))?;
            let col = match color {
                None => None,
                Some(mask) => {
                    use spellwake_engine::characteristics::Color;
                    let c = match mask.0 {
                        1 => Some(Color::White),
                        2 => Some(Color::Blue),
                        4 => Some(Color::Black),
                        8 => Some(Color::Red),
                        16 => Some(Color::Green),
                        _ => None,
                    };
                    Some(c.ok_or(LoweringError::Unsupported("v2:value:unsupported-pillar5"))?)
                }
            };
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                rp,
                spellwake_engine::program::TrackedPlayerStat::UnspentMana(col),
            )))
        }
        v2::ValueExpr::CreaturesLeftBattlefieldThisTurn(player) => {
            let rp = super::atoms::lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:unsupported-pillar5"))?;
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                rp,
                spellwake_engine::program::TrackedPlayerStat::CreaturesLeftBattlefieldThisTurn,
            )))
        }
        v2::ValueExpr::RingBearerPower(player) => {
            let ctrl = match player {
                v2::PlayerRef::You => spellwake_engine::program::ControllerFilter::You,
                v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                    spellwake_engine::program::ControllerFilter::Opponent
                }
                v2::PlayerRef::ThatPlayer => {
                    spellwake_engine::program::ControllerFilter::RelatedPlayer
                }
                v2::PlayerRef::TargetPlayer => {
                    spellwake_engine::program::ControllerFilter::TargetPlayer
                }
                v2::PlayerRef::TargetOpponent => {
                    spellwake_engine::program::ControllerFilter::TargetOpponent
                }
                _ => return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5")),
            };
            let filter = EngineObjectFilter::creature()
                .map_clauses(|mut c| {
                    c.controller = ctrl;
                    c
                })
                .with_flags(spellwake_engine::program::ObjectFilterFlags::IS_RING_BEARER);
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(ObjectQuery::ZoneScan {
                    zone: spellwake_engine::toolbox::QueryZone::Battlefield,
                    filter: Box::new(filter),
                    slice: spellwake_engine::toolbox::QuerySlice::All,
                }),
                op: spellwake_engine::program::QueryAggregateOp::Stat {
                    stat: ObjectStatKind::Power,
                    op: spellwake_engine::program::StatAggregate::Max,
                },
            })
        }
        v2::ValueExpr::TargetCount => {
            Ok(EngineValueExpr::QueryCount(Box::new(ObjectQuery::Targets)))
        }
        v2::ValueExpr::TargetsMatchingCount { spell, filter } => {
            let is_self_spell = matches!(
                spell.as_ref(),
                v2::SubjectRef::SelfObject
                    | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell)
            );
            if !is_self_spell || !filter.zones.is_empty() {
                return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"));
            }
            let ef = lower_object_filter(filter, ctx)?;
            Ok(EngineValueExpr::QueryCount(Box::new(
                ObjectQuery::Filtered {
                    source: Box::new(ObjectQuery::Targets),
                    filter: Box::new(ef),
                },
            )))
        }
        v2::ValueExpr::ChromaInManaCost { color, subject } => {
            if let Ok(q) = lower_subject_to_value_object_query(subject, ctx) {
                return Ok(EngineValueExpr::QueryAggregate {
                    query: Box::new(q),
                    op: spellwake_engine::program::QueryAggregateOp::Chroma(lower_color_mask(
                        *color,
                    )),
                });
            }
            let subj = lower_value_object_ref(subject, ctx)?;
            let mask = lower_color_mask(*color);
            let mut sum: Option<EngineValueExpr> = None;
            for c in [
                spellwake_engine::characteristics::Color::White,
                spellwake_engine::characteristics::Color::Blue,
                spellwake_engine::characteristics::Color::Black,
                spellwake_engine::characteristics::Color::Red,
                spellwake_engine::characteristics::Color::Green,
            ] {
                if mask.contains(c) {
                    let term = EngineValueExpr::ObjectStat {
                        subject: subj,
                        stat: ObjectStatKind::ManaSymbolsOfColor(c),
                    };
                    sum = Some(match sum {
                        None => term,
                        Some(prev) => EngineValueExpr::Add(Box::new(prev), Box::new(term)),
                    });
                }
            }
            sum.ok_or(LoweringError::Unsupported("v2:value:unsupported-pillar5"))
        }
        v2::ValueExpr::ChromaInZone { color, filter } => {
            let q = lower_filter_to_value_object_query(filter, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::Chroma(lower_color_mask(*color)),
            })
        }
        v2::ValueExpr::MaxSharedCreatureTypeCount(filter) => {
            let q = lower_filter_to_value_object_query(filter, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::MaxSharedCreatureType,
            })
        }
        v2::ValueExpr::DistinctColorPairsAmong(filter) => {
            let q = lower_filter_to_value_object_query(filter, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::DistinctColorPairs,
            })
        }
        v2::ValueExpr::DistinctSubtypesAmong { filter, category } => {
            let q = lower_filter_to_value_object_query(filter, ctx)?;
            let ct = match category {
                None => None,
                Some(mask) => {
                    let cts = super::atoms::lower_card_type_set(*mask);
                    if cts.len() == 1 {
                        cts.into_iter().next()
                    } else {
                        return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"));
                    }
                }
            };
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::DistinctSubtypes(ct),
            })
        }
        v2::ValueExpr::DistinctSubtypesOfSubject(subject) => {
            let q = lower_subject_to_value_object_query(subject, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::DistinctSubtypes(None),
            })
        }
        v2::ValueExpr::DistinctCounterKindsOfSubject(subject) => {
            let q = lower_subject_to_value_object_query(subject, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::DistinctCounterKinds,
            })
        }
        v2::ValueExpr::TotalTypesAndSubtypes(subject) => {
            let q = lower_subject_to_value_object_query(subject, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::TotalTypesAndSubtypes,
            })
        }
        v2::ValueExpr::GenericManaInCost(subject) => {
            let q = lower_subject_to_value_object_query(subject, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::GenericManaInCost,
            })
        }
        v2::ValueExpr::DistinctManaCostsAmong(filter) => {
            let q = lower_filter_to_value_object_query(filter, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(q),
                op: spellwake_engine::program::QueryAggregateOp::DistinctManaCosts,
            })
        }
        v2::ValueExpr::CountersChangedThisWay {
            kind: _,
            removed: true,
            filter: None,
        } => lower_prior_action_count(v2::PriorActionKind::CountersRemovedThisWay, ctx),
        v2::ValueExpr::CountersChangedThisWay { removed: false, .. }
            if ctx.bindings.last_counters_placed_key.is_some() =>
        {
            let key = ctx
                .bindings
                .last_counters_placed_key
                .clone()
                .expect("checked is_some above");
            Ok(EngineValueExpr::StateTrackInt(Box::new(key)))
        }
        v2::ValueExpr::CountersChangedThisWay { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:value:counters-changed",
        )),
        v2::ValueExpr::Min(a, b) => {
            let va = lower_value_expr(a, ctx)?;
            let vb = lower_value_expr(b, ctx)?;
            Ok(EngineValueExpr::conditional(
                va.clone(),
                Comparison::LessOrEqual,
                vb.clone(),
                va,
                vb,
            ))
        }
        v2::ValueExpr::CappedBy { expr: inner, caps } => {
            let mut acc = lower_value_expr(inner, ctx)?;
            let mut emitted_damage_target_cap = false;
            let has_damage_target_cap_bundle = caps
                .iter()
                .any(|c| matches!(c, v2::ValueExpr::LifeTotalBeforeDamage(_)))
                && caps
                    .iter()
                    .any(|c| matches!(c, v2::ValueExpr::LoyaltyBeforeDamage(_)));
            for cap_expr in caps {
                let cap = if has_damage_target_cap_bundle
                    && matches!(
                        cap_expr,
                        v2::ValueExpr::LifeTotalBeforeDamage(_)
                            | v2::ValueExpr::LoyaltyBeforeDamage(_)
                            | v2::ValueExpr::ObjectStat {
                                stat: ast::StatKind::Toughness,
                                ..
                            }
                    ) {
                    if emitted_damage_target_cap {
                        continue;
                    }
                    emitted_damage_target_cap = true;
                    EngineValueExpr::StateTrackInt(Box::new(
                        spellwake_engine::toolbox::StateTrackKeySpec {
                            scope: spellwake_engine::toolbox::StateTrackScope::Global,
                            name: "last_damage_target_cap".to_owned(),
                        },
                    ))
                } else {
                    lower_value_expr(cap_expr, ctx)?
                };
                acc = EngineValueExpr::conditional(
                    acc.clone(),
                    Comparison::LessOrEqual,
                    cap.clone(),
                    acc,
                    cap,
                );
            }
            Ok(acc)
        }
        v2::ValueExpr::Pow { base, exp } => {
            if let Some(e) = lower_value_const(exp)
                && let Ok(e_u32) = u32::try_from(e)
                && e_u32 <= 30
                && let Some(val) = i64::from(*base).checked_pow(e_u32)
            {
                return Ok(EngineValueExpr::literal(RulesInteger::from(val)));
            }
            let exp_expr = lower_value_expr(exp, ctx)?;
            Ok(EngineValueExpr::pow_base(*base, exp_expr))
        }
        v2::ValueExpr::PlayerStatDifferenceFromMax { player, stat } => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            match stat {
                ast::PlayerStatKind::CardsInHand => Ok(EngineValueExpr::Sub(
                    Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::LargestHandSize)),
                    Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerHandSize(
                        rp,
                    ))),
                )),
                ast::PlayerStatKind::LifeTotal => {
                    let you = EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLife);
                    let opp = EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxLife);
                    let max_life = EngineValueExpr::conditional(
                        you.clone(),
                        Comparison::GreaterOrEqual,
                        opp.clone(),
                        you,
                        opp,
                    );
                    Ok(EngineValueExpr::Sub(
                        Box::new(max_life),
                        Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(rp))),
                    ))
                }
                ast::PlayerStatKind::CardsInGraveyard => {
                    let you = EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerGraveyardSize(
                        ResolvingPlayer::Controller,
                    ));
                    let opp = EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxGraveyardSize);
                    let max_gy = EngineValueExpr::conditional(
                        you.clone(),
                        Comparison::GreaterOrEqual,
                        opp.clone(),
                        you,
                        opp,
                    );
                    Ok(EngineValueExpr::Sub(
                        Box::new(max_gy),
                        Box::new(EngineValueExpr::PlayerStat(
                            PlayerStatExpr::PlayerGraveyardSize(rp),
                        )),
                    ))
                }
                ast::PlayerStatKind::CardsInLibrary => {
                    let rp = lower_world_resolving_player(*player, ctx)?;
                    Ok(EngineValueExpr::Sub(
                        Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::MinLibrarySize)),
                        Box::new(EngineValueExpr::PlayerStat(
                            PlayerStatExpr::PlayerLibrarySize(rp),
                        )),
                    ))
                }
            }
        }
        v2::ValueExpr::UniqueVowelsOnSticker => Ok(EngineValueExpr::QueryAggregate {
            query: Box::new(ObjectQuery::Source),
            op: spellwake_engine::program::QueryAggregateOp::StickerMetadata(
                spellwake_engine::program::StickerMetadataQuery::UniqueVowels,
            ),
        }),
        v2::ValueExpr::LetterCountInNameStickers { subject, letter } => {
            if !letter.is_ascii_alphabetic() {
                return Err(LoweringError::Unsupported("v2:stage4c:value"));
            }
            let query = match subject.as_ref() {
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It) => {
                    ObjectQuery::Source
                }
                _ => return Err(LoweringError::Unsupported("v2:stage4c:value")),
            };
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(query),
                op: spellwake_engine::program::QueryAggregateOp::StickerMetadata(
                    spellwake_engine::program::StickerMetadataQuery::LetterCount(*letter as u8),
                ),
            })
        }
        v2::ValueExpr::StickerCountOn {
            subject,
            kind: v2::StickerKind::Name,
            min_letters,
            max_letters,
            starts_with_chosen_letter,
        } => {
            let starts_with_letter_binding = if *starts_with_chosen_letter {
                let Some(slot) = ctx.bindings.last_chosen_letter else {
                    return Err(LoweringError::Unsupported("v2:stage4c:value"));
                };
                Some(slot)
            } else {
                None
            };
            let query = match subject.as_ref() {
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It) => {
                    ObjectQuery::Source
                }
                _ => return Err(LoweringError::Unsupported("v2:stage4c:value")),
            };
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(query),
                op: spellwake_engine::program::QueryAggregateOp::StickerMetadata(
                    spellwake_engine::program::StickerMetadataQuery::NameStickerCount {
                        min_letters: *min_letters,
                        max_letters: *max_letters,
                        starts_with_letter_binding,
                    },
                ),
            })
        }
        v2::ValueExpr::LifeTotalAtTurnStart(player) => {
            let rp = lower_world_resolving_player(*player, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:stage4c:value"))?;
            Ok(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                    )),
                    name: "life_at_turn_start".to_owned(),
                },
            )))
        }
        v2::ValueExpr::LifeLostWhenEntered(_) => Ok(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                    ObjectQuery::Source,
                )),
                name: "life_lost_on_entry".to_owned(),
            },
        ))),
        v2::ValueExpr::AdditionalCostPaidCount(_) => {
            Ok(EngineValueExpr::EventValue(EventValueKind::KickerCount(0)))
        }
        v2::ValueExpr::DieRollResultIndex(idx) => Ok(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Global,
                name: format!("last_roll_index_{idx}"),
            },
        ))),
        v2::ValueExpr::DieRollMatchingCount { parity_even, exact } => {
            let name = match (parity_even, exact) {
                (Some(true), None) => "last_roll_even_count".to_owned(),
                (Some(false), None) => "last_roll_odd_count".to_owned(),
                (None, Some(v)) => format!("last_roll_value_{v}"),
                _ => return Err(LoweringError::Unsupported("v2:stage4c:value")),
            };
            Ok(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Global,
                    name,
                },
            )))
        }
        v2::ValueExpr::DamageDealtBySourceThisTurn {
            source,
            single_source,
        } => {
            let mut cleaned = (**source).clone();
            cleaned
                .predicates
                .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
            let player_rp = match cleaned.controller {
                Some(ast::ControllerRelation::You) => {
                    cleaned.controller = None;
                    ResolvingPlayer::Controller
                }
                Some(ast::ControllerRelation::ThatPlayer) => {
                    cleaned.controller = None;
                    super::atoms::lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)?
                }
                None => ctx
                    .last_player_target
                    .unwrap_or(ResolvingPlayer::Controller),
                _ => return Err(LoweringError::Unsupported("v2:stage4c:value")),
            };
            let ef = super::filter::lower_object_filter(&cleaned, ctx)?;
            let bound_source = if *single_source {
                let Some(slot) = ctx.last_damage_source_binding else {
                    return Err(LoweringError::Unsupported("v2:stage4c:value"));
                };
                Some(slot)
            } else {
                None
            };
            Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::DamageDealtBySource {
                    source_filter: Some(Box::new(ef)),
                    bound_source,
                },
                AffectedPlayers::One(player_rp),
                TurnEventAggregate::Sum,
            ))))
        }
        v2::ValueExpr::ItemsRevealed(player) => {
            let rp = super::atoms::lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(rp),
                    )),
                    name: "secret_number".to_owned(),
                },
            )))
        }
        v2::ValueExpr::StickerStatTotal { filter, stat } => {
            let ef = lower_object_filter(filter, ctx)?;
            let toughness = match stat {
                spellwake_oracle_compiler::ast::StatKind::Power => false,
                spellwake_oracle_compiler::ast::StatKind::Toughness => true,
                _ => return Err(LoweringError::Unsupported("v2:stage4c:value")),
            };
            Ok(EngineValueExpr::StickerStatTotal {
                filter: Box::new(ef),
                toughness,
            })
        }
        v2::ValueExpr::GreatestStoredResultsOfSameValue(subject) => {
            let query = match subject.as_ref() {
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It) => {
                    ObjectQuery::Source
                }
                _ => return Err(LoweringError::Unsupported("v2:stage4c:value")),
            };
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(query),
                op: spellwake_engine::program::QueryAggregateOp::GreatestStoredDieResultModeCount,
            })
        }
        v2::ValueExpr::HighestNotedNumberForCardsNamed(card_name) => Ok(
            EngineValueExpr::PlayerStat(PlayerStatExpr::DraftNotedMaxNumber {
                player: ResolvingPlayer::Controller,
                card_name: card_name.clone(),
            }),
        ),
        v2::ValueExpr::CardsRemovedFromDraftWithCardsNamed(card_name) => Ok(
            EngineValueExpr::PlayerStat(PlayerStatExpr::DraftRemovedCardCount {
                player: ResolvingPlayer::Controller,
                card_name: card_name.clone(),
            }),
        ),
        v2::ValueExpr::LifeTotalBeforeDamage(_)
        | v2::ValueExpr::LoyaltyBeforeDamage(_)
        | v2::ValueExpr::CreaturesChosenBeforeIt
        | v2::ValueExpr::StickerCountOn { .. } => {
            Err(LoweringError::Unsupported("v2:stage4c:value"))
        }
        v2::ValueExpr::NumberGuessed(_) => ctx
            .last_guessed_number_binding
            .map(|binding| EngineValueExpr::BoundCount {
                binding,
                filter: None,
            })
            .ok_or(LoweringError::Unsupported("v2:stage4c:value")),
        v2::ValueExpr::ManaProducedBySubject(subject) => {
            let query = match subject.as_ref() {
                v2::SubjectRef::SelfObject => ObjectQuery::Source,
                _ => return Err(LoweringError::Unsupported("v2:stage4c:value")),
            };
            Ok(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(query)),
                    name: "last_mana_produced".to_owned(),
                },
            )))
        }
        v2::ValueExpr::NotedTypesCount { subject, .. } => {
            let query = match subject.as_deref() {
                None | Some(v2::SubjectRef::SelfObject) => ObjectQuery::Source,
                Some(v2::SubjectRef::TargetObject { .. }) => ObjectQuery::Targets,
                Some(v2::SubjectRef::Anaphora(_)) => ObjectQuery::Targets,
                _ => return Err(LoweringError::Unsupported("v2:stage4c:value")),
            };
            Ok(EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(query)),
                    name: "noted_creature_types".to_owned(),
                },
            )))
        }
        v2::ValueExpr::ThoseCardTypesCount => match ctx.bindings.prior_zone_card_types {
            Some(v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner,
            }) => lower_graveyard_distinct_card_types(owner, ctx)
                .ok_or(LoweringError::Unsupported("v2:stage4c:value")),
            _ => Err(LoweringError::Unsupported("v2:stage4c:value")),
        },
        v2::ValueExpr::LastNotedLifeTotal => Ok(EngineValueExpr::StateTrackInt(Box::new(
            spellwake_engine::toolbox::StateTrackKeySpec {
                scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                )),
                name: "noted_life_total".to_string(),
            },
        ))),
        v2::ValueExpr::TimesRegeneratedThisTurn(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::TimesRegeneratedThisTurn,
            })
        }
        v2::ValueExpr::DamageMarkedOn(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::MarkedDamage,
            })
        }
        v2::ValueExpr::DilemmasFacedThisTurn => Ok(EngineValueExpr::ChoiceHistoryCount {
            category: Some(spellwake_engine::toolbox::ChoiceCategory::Modal),
            chooser: Some(Box::new(
                spellwake_engine::toolbox::PlayerSelector::Resolving(ResolvingPlayer::Controller),
            )),
            this_turn_only: true,
        }),
        v2::ValueExpr::TurnsTakenThisGame(player) => {
            let affected = match *player {
                v2::PlayerRef::EachPlayer => AffectedPlayers::EachPlayer,
                v2::PlayerRef::EachOpponent => AffectedPlayers::EachOpponent,
                v2::PlayerRef::EachOtherPlayer => AffectedPlayers::EachOtherPlayer,
                other => AffectedPlayers::One(lower_world_resolving_player(other, ctx)?),
            };
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TurnsTakenThisGame(affected),
            ))
        }
        v2::ValueExpr::DistinctNonCreatureSubtypesInZone(zone) => {
            let vz = lower_value_zone(*zone, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DistinctNonCreatureSubtypesInZone(vz),
            ))
        }
        v2::ValueExpr::WordsInName(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::WordsInName,
            })
        }
        v2::ValueExpr::MaxWordsInNameAmong(filter) => {
            if !filter.zones.is_empty()
                && !matches!(
                    filter.zones.as_slice(),
                    [z] if z.zone == v2::ZoneKind::Battlefield
                )
            {
                return Err(LoweringError::Unsupported("v2:value:fresh-die-roll"));
            }
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(EngineValueExpr::Aggregate {
                filter: Box::new(obj_filter),
                stat: ObjectStatKind::WordsInName,
                op: StatAggregate::Max,
            })
        }
        v2::ValueExpr::UniqueVowelsInName(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::UniqueVowelsInName,
            })
        }
        v2::ValueExpr::ChosenLetterOccurrencesInSpellName => Ok(EngineValueExpr::ObjectStat {
            subject: ValueObjectRef::TriggeringSpell,
            stat: ObjectStatKind::ChosenLetterCountInName(ctx.bindings.last_chosen_letter),
        }),
        v2::ValueExpr::LetterCountInName(subj) => {
            let Some(slot) = ctx.bindings.last_chosen_letter else {
                return Err(LoweringError::Unsupported("v2:value:fresh-die-roll"));
            };
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::ChosenLetterCountInName(Some(slot)),
            })
        }
        v2::ValueExpr::MaxSimultaneousDistinctStackSourcesThisTurn(filter) => {
            if !filter.predicates.is_empty()
                || !filter.all_types.is_empty()
                || !filter.any_types.is_empty()
                || !filter.forbidden_types.is_empty()
                || !filter.any_colors.is_empty()
                || !filter.forbidden_colors.is_empty()
                || filter.color_arity.is_some()
                || !filter.subtypes.is_empty()
                || !filter.forbidden_subtypes.is_empty()
                || filter.controller.is_some()
                || filter.owner.is_some()
                || !filter.stat_bounds.is_empty()
                || !filter.required_keywords.is_empty()
                || !filter.forbidden_keywords.is_empty()
            {
                return Err(LoweringError::Unsupported("v2:value:fresh-die-roll"));
            }
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::MaxSimultaneousDistinctStackSourcesThisTurn,
            ))
        }
        v2::ValueExpr::ChosenNumber => {
            if let Some(slot) = ctx.bindings.last_chosen_number {
                Ok(EngineValueExpr::BoundInt(slot))
            } else if ctx.has_chosen_number || ctx.has_entry_chosen_number {
                Ok(EngineValueExpr::ObjectStat {
                    subject: ValueObjectRef::AbilitySource,
                    stat: ObjectStatKind::EntryChosenNumber,
                })
            } else {
                Err(LoweringError::Unsupported("v2:value:fresh-die-roll"))
            }
        }
        v2::ValueExpr::LinesOfRulesText(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::LinesOfRulesText,
            })
        }
        v2::ValueExpr::LinesOfFlavorText(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::LinesOfFlavorText,
            })
        }
        v2::ValueExpr::CapitalLettersInRulesText(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::CapitalLettersInRulesText,
            })
        }
        v2::ValueExpr::PunctuationMarksInTextBox(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::PunctuationMarksInTextBox,
            })
        }
        v2::ValueExpr::NumberInTextBox(subj) => {
            let obj_ref = lower_value_object_ref(subj, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::MaxNumberInTextBox,
            })
        }
        v2::ValueExpr::CountWatermarks { watermark, filter } => {
            if filter.controller != Some(ast::ControllerRelation::You)
                || !filter.all_types.is_empty()
                || !filter.any_types.is_empty()
                || !filter.forbidden_types.is_empty()
                || !filter.subtypes.is_empty()
                || !filter.predicates.is_empty()
            {
                return Err(LoweringError::Unsupported("v2:value:fresh-die-roll"));
            }
            let wm = match watermark {
                v2::WatermarkSpec::Named(s) => Some(s.clone()),
                v2::WatermarkSpec::Chosen => None,
                v2::WatermarkSpec::Any => {
                    return Err(LoweringError::Unsupported("v2:value:fresh-die-roll"));
                }
            };
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CountWatermarkAmongControlled { watermark: wm },
            ))
        }
        v2::ValueExpr::DistinctExpansionSymbols(filter) => {
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(ObjectQuery::zone(
                    spellwake_engine::toolbox::QueryZone::Battlefield,
                    obj_filter,
                )),
                op: spellwake_engine::program::QueryAggregateOp::DistinctExpansionSymbols,
            })
        }
        v2::ValueExpr::DistinctArtists(filter) => {
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(ObjectQuery::zone(
                    spellwake_engine::toolbox::QueryZone::Battlefield,
                    obj_filter,
                )),
                op: spellwake_engine::program::QueryAggregateOp::DistinctArtists,
            })
        }
        v2::ValueExpr::BingoRowsWithCounter(_) => Ok(EngineValueExpr::ObjectStat {
            subject: ValueObjectRef::AbilitySource,
            stat: ObjectStatKind::BingoRowsCompleted,
        }),
        v2::ValueExpr::StoredDieResultsOnSource => Ok(EngineValueExpr::ObjectStat {
            subject: ValueObjectRef::AbilitySource,
            stat: ObjectStatKind::StoredDieResultsCount,
        }),
        v2::ValueExpr::CardsRevealedThisTurn { player } => {
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CardsRevealedThisTurn(rp),
            ))
        }
        v2::ValueExpr::FoldsOnNamedPermanent { name } => Ok(EngineValueExpr::PlayerStat(
            PlayerStatExpr::FoldsOnNamedPermanent(name.clone()),
        )),
        // --- Strictly isolated Tabletop Honor System ValueExprs (!required_by_base_formats) ---
        v2::ValueExpr::CurrentHourTwelveHour => {
            ctx.require_tabletop_honor_system()?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CurrentHourTwelveHour,
            ))
        }
        v2::ValueExpr::GamesLostToOpponentSinceLastWin => {
            ctx.require_tabletop_honor_system()?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerCount {
                    player: ResolvingPlayer::Controller,
                    metric: spellwake_engine::program::TabletopPlayerMetric::GamesLostSinceLastWin,
                },
            ))
        }
        v2::ValueExpr::PlayerAge { player } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerCount {
                    player: rp,
                    metric: spellwake_engine::program::TabletopPlayerMetric::AgeYears,
                },
            ))
        }
        v2::ValueExpr::PlayerAgeInDecades { player } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerCount {
                    player: rp,
                    metric: spellwake_engine::program::TabletopPlayerMetric::AgeDecades,
                },
            ))
        }
        v2::ValueExpr::VisibleFromSeatCount { item } => {
            ctx.require_tabletop_honor_system()?;
            let eng_item = match item {
                v2::VisibleSeatItem::ElectricalSocketInWallOrFloor => {
                    spellwake_engine::characteristics::VisibleRoomItem::ElectricalSocketInWallOrFloor
                }
                v2::VisibleSeatItem::FireExtinguisher => {
                    spellwake_engine::characteristics::VisibleRoomItem::FireExtinguisher
                }
                v2::VisibleSeatItem::MirrorOnWall => {
                    spellwake_engine::characteristics::VisibleRoomItem::MirrorOnWall
                }
                v2::VisibleSeatItem::TrashCan => {
                    spellwake_engine::characteristics::VisibleRoomItem::TrashCan
                }
                v2::VisibleSeatItem::Door => {
                    spellwake_engine::characteristics::VisibleRoomItem::Door
                }
            };
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerCount {
                    player: ResolvingPlayer::Controller,
                    metric: spellwake_engine::program::TabletopPlayerMetric::VisibleRoomItem(
                        eng_item,
                    ),
                },
            ))
        }
        v2::ValueExpr::CountPeopleWhoSigned { subject } => {
            ctx.require_tabletop_honor_system()?;
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::SignaturesCount,
            })
        }
        v2::ValueExpr::UntouchedItemsInArt { subject } => {
            ctx.require_tabletop_honor_system()?;
            let obj_ref = lower_value_object_ref(subject, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::UntouchedItemsInArtCount,
            })
        }
        v2::ValueExpr::PeopleWhoHighFived { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerCount {
                    player: rp,
                    metric: spellwake_engine::program::TabletopPlayerMetric::PeopleWhoHighFived,
                },
            ))
        }
        v2::ValueExpr::MagicBrandedItemsWorn { player } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerCount {
                    player: rp,
                    metric: spellwake_engine::program::TabletopPlayerMetric::MagicBrandedItemsWorn,
                },
            ))
        }
        v2::ValueExpr::OutsidePeopleWhoApplauded => {
            ctx.require_tabletop_honor_system()?;
            let Some(slot) = ctx.bindings.last_tabletop_number_binding else {
                return Err(LoweringError::Unsupported("v2:value:fresh-die-roll"));
            };
            Ok(EngineValueExpr::BoundInt(slot))
        }
        v2::ValueExpr::DiceStackedAbove { threshold, .. } => {
            ctx.require_tabletop_honor_system()?;
            let Some(slot) = ctx.bindings.last_tabletop_number_binding else {
                return Err(LoweringError::Unsupported("v2:value:fresh-die-roll"));
            };
            let thresh = EngineValueExpr::literal(i64::from(*threshold));
            Ok(EngineValueExpr::Conditional {
                left: Box::new(EngineValueExpr::BoundInt(slot)),
                comparison: spellwake_engine::program::Comparison::Greater,
                right: Box::new(thresh.clone()),
                then_value: Box::new(EngineValueExpr::Sub(
                    Box::new(EngineValueExpr::BoundInt(slot)),
                    Box::new(thresh),
                )),
                else_value: Box::new(EngineValueExpr::literal(0)),
            })
        }
        v2::ValueExpr::Squared(inner) => {
            let v = lower_value_expr(inner, ctx)?;
            Ok(EngineValueExpr::Mul(Box::new(v.clone()), Box::new(v)))
        }
        v2::ValueExpr::ManaPaidForTax => Ok(EngineValueExpr::EventValue(
            spellwake_engine::program::EventValueKind::ManaPaidForTax,
        )),
        v2::ValueExpr::PlayerHeightInFeet { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerCount {
                    player: rp,
                    metric: spellwake_engine::program::TabletopPlayerMetric::HeightHalfFeet,
                },
            ))
        }
        v2::ValueExpr::PlayerAmericanShoeSize { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let rp = lower_world_resolving_player(*player, ctx)?;
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::TabletopPlayerCount {
                    player: rp,
                    metric: spellwake_engine::program::TabletopPlayerMetric::ShoeSizeHalves,
                },
            ))
        }
        v2::ValueExpr::DiceInStack { target } => {
            ctx.require_tabletop_honor_system()?;
            let obj_ref = lower_value_object_ref(target, ctx)?;
            Ok(EngineValueExpr::ObjectStat {
                subject: obj_ref,
                stat: ObjectStatKind::DiceInStack,
            })
        }
        v2::ValueExpr::CountInThatBand => Ok(EngineValueExpr::EventValue(
            EventValueKind::AttackGroupCount,
        )),
        v2::ValueExpr::ChosenDieResult { index } => {
            let idx = u8::try_from(*index)
                .map_err(|_| LoweringError::Unsupported("v2:value:fresh-die-roll"))?;
            Ok(EngineValueExpr::ObjectStat {
                subject: ValueObjectRef::AbilitySource,
                stat: ObjectStatKind::StoredDieResultAt(idx),
            })
        }
        v2::ValueExpr::DeckChoiceSlotCount(ch) if ch.is_ascii_alphabetic() => {
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::DeckChoiceSlotCount(ch.to_ascii_uppercase() as u8),
            ))
        }
        v2::ValueExpr::LettersInSpelledWord => {
            if let Some(slot) = ctx.bindings.last_spelled_word_len_binding {
                Ok(EngineValueExpr::BoundInt(slot))
            } else {
                Err(LoweringError::Unsupported("v2:value:fresh-die-roll"))
            }
        }
        // Fail-closed: fractional quantities (`HalfUnits`, `Pi`) must only be lowered through
        // fractional-aware consumers (`extract_half_units_expr`, `DamageAmountSpec::PiUnits`, etc.),
        // never truncated to integers.
        v2::ValueExpr::FreshDieRoll { .. }
        | v2::ValueExpr::HalfUnits(_)
        | v2::ValueExpr::Pi
        | v2::ValueExpr::DeckChoiceSlotCount(_) => {
            Err(LoweringError::Unsupported("v2:value:fresh-die-roll"))
        }
    }
}

/// Extract an exact half-unit `EngineValueExpr` from a fractional `v2::ValueExpr`
/// (`HalfUnits(h)` or `Mul(HalfUnits(h), expr)` / `Mul(expr, HalfUnits(h))`).
/// Returns `None` if `expr` is not a half-unit expression.
pub(crate) fn extract_half_units_expr(
    expr: &v2::ValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> Option<LowerResult<EngineValueExpr>> {
    match expr {
        v2::ValueExpr::HalfUnits(h) => Some(Ok(EngineValueExpr::literal(i64::from(*h)))),
        v2::ValueExpr::Mul(a, b) => {
            if let v2::ValueExpr::HalfUnits(h) = a.as_ref() {
                Some(lower_value_expr(b, ctx).map(|inner| {
                    if *h == 1 {
                        inner
                    } else {
                        EngineValueExpr::Scale {
                            expr: Box::new(inner),
                            factor: RulesInteger::from(i64::from(*h)),
                        }
                    }
                }))
            } else if let v2::ValueExpr::HalfUnits(h) = b.as_ref() {
                Some(lower_value_expr(a, ctx).map(|inner| {
                    if *h == 1 {
                        inner
                    } else {
                        EngineValueExpr::Scale {
                            expr: Box::new(inner),
                            factor: RulesInteger::from(i64::from(*h)),
                        }
                    }
                }))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// True when `expr` contains an inline `LetterCountInName` ("the letter of your choice")
/// that requires emitting a `PromptDomain::Letter` choice before evaluating the expression.
pub(crate) fn value_expr_needs_inline_letter_choice(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::LetterCountInName(_) => true,
        v2::ValueExpr::Squared(inner) => value_expr_needs_inline_letter_choice(inner),
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::Min(a, b) => {
            value_expr_needs_inline_letter_choice(a) || value_expr_needs_inline_letter_choice(b)
        }
        _ => false,
    }
}

fn lower_extreme_player_count(
    filter: &v2::ObjectFilter,
    opponents_only: bool,
    is_max: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    if filter.controller.is_some() {
        return Err(LoweringError::Unsupported("v2:value:extreme-player-count"));
    }
    let mut cleaned = filter.clone();
    let zone = match cleaned.zones.as_slice() {
        [] => ValueZone::Battlefield,
        [z] if matches!(
            z.owner,
            v2::ZoneOwner::Default
                | v2::ZoneOwner::Any
                | v2::ZoneOwner::All
                | v2::ZoneOwner::EachPlayer
                | v2::ZoneOwner::ThatPlayer
                | v2::ZoneOwner::Opponent
                | v2::ZoneOwner::Opponents
        ) =>
        {
            let vz = match z.zone {
                v2::ZoneKind::Battlefield => ValueZone::Battlefield,
                v2::ZoneKind::Graveyard => ValueZone::Graveyard(ResolvingPlayer::Controller),
                v2::ZoneKind::Hand => ValueZone::Hand(ResolvingPlayer::Controller),
                v2::ZoneKind::Library => ValueZone::Library(ResolvingPlayer::Controller),
                v2::ZoneKind::Exile => ValueZone::Exile(Some(ResolvingPlayer::Controller)),
                v2::ZoneKind::CommandZone | v2::ZoneKind::Stack | v2::ZoneKind::OutsideTheGame => {
                    return Err(LoweringError::Unsupported("v2:value:extreme-player-count"));
                }
                v2::ZoneKind::PlanarDeck
                | v2::ZoneKind::DraftPool
                | v2::ZoneKind::BoosterPack
                | v2::ZoneKind::Ante
                | v2::ZoneKind::Sideboard
                | v2::ZoneKind::Program
                | v2::ZoneKind::EnchantedZone
                | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
                | v2::ZoneKind::WhammyDeck => {
                    return Err(LoweringError::Unsupported("v2:stage4c:zone-kind"));
                }
            };
            cleaned.zones.clear();
            vz
        }
        _ => return Err(LoweringError::Unsupported("v2:value:extreme-player-count")),
    };
    let ef = lower_object_filter(&cleaned, ctx)?;
    let opp_expr = if is_max {
        EngineValueExpr::OpponentMaxCount {
            zone,
            filter: Box::new(ef),
        }
    } else {
        EngineValueExpr::OpponentMinCount {
            zone,
            filter: Box::new(ef),
        }
    };
    if opponents_only {
        return Ok(opp_expr);
    }
    let you_expr = if zone == ValueZone::Battlefield {
        EngineValueExpr::count_battlefield(ef.controlled())
    } else {
        EngineValueExpr::Count {
            zone,
            filter: Box::new(ef),
            controller_scope: None,
        }
    };
    let cmp = if is_max {
        Comparison::GreaterOrEqual
    } else {
        Comparison::LessOrEqual
    };
    Ok(EngineValueExpr::conditional(
        you_expr.clone(),
        cmp,
        opp_expr.clone(),
        you_expr,
        opp_expr,
    ))
}

fn lower_excess_over_your_count(
    player: v2::PlayerRef,
    filter: &v2::ObjectFilter,
    your_filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let bf_only = |f: &v2::ObjectFilter| {
        f.zones.is_empty() || (f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Battlefield)
    };
    if !bf_only(filter)
        || !bf_only(your_filter)
        || filter.controller.is_some()
        || !matches!(
            your_filter.controller,
            None | Some(ast::ControllerRelation::You)
        )
    {
        return Err(LoweringError::Unsupported(
            "v2:value:excess-over-your-count",
        ));
    }
    let rp = lower_world_resolving_player(player, ctx)?;
    let mut other_cleaned = filter.clone();
    other_cleaned.zones.clear();
    let other_ef = lower_object_filter(&other_cleaned, ctx)?;
    let mut your_cleaned = your_filter.clone();
    your_cleaned.zones.clear();
    your_cleaned.controller = None;
    let your_ef = lower_object_filter(&your_cleaned, ctx)?.controlled();

    let other_count = EngineValueExpr::count_player_battlefield(rp, other_ef);
    let your_count = EngineValueExpr::count_battlefield(your_ef);
    Ok(EngineValueExpr::conditional(
        other_count.clone(),
        Comparison::Greater,
        your_count.clone(),
        EngineValueExpr::Sub(Box::new(other_count), Box::new(your_count)),
        EngineValueExpr::literal(0),
    ))
}

fn is_plain_creature_filter_no_ctrl(f: &v2::ObjectFilter) -> bool {
    let is_creature = (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty())
        || (f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty());
    let zone_ok =
        f.zones.is_empty() || (f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Battlefield);
    is_creature
        && zone_ok
        && f.controller.is_none()
        && f.owner.is_none()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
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

fn is_plain_any_permanent_filter(f: &v2::ObjectFilter) -> bool {
    let zone_ok =
        f.zones.is_empty() || (f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Battlefield);
    let ctrl_ok = matches!(f.controller, None | Some(ast::ControllerRelation::You));
    let flags_ok = f.flags.is_empty() || f.flags == v2::FilterFlags::LKI_PAST_TENSE;
    zone_ok
        && ctrl_ok
        && flags_ok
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
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.predicates.is_empty()
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
}

/// Resolve the four canonical party creature types (`Cleric`, `Rogue`, `Warrior`, `Wizard`).
pub(crate) fn lookup_party_roles(
    ctx: &LowerCtx<'_>,
) -> LowerResult<[spellwake_contracts::creature_types::CreatureTypeId; 4]> {
    let cleric = ctx
        .lookup_creature_type("Cleric")
        .ok_or(LoweringError::Unsupported("v2:value:party-vocab-missing"))?;
    let rogue = ctx
        .lookup_creature_type("Rogue")
        .ok_or(LoweringError::Unsupported("v2:value:party-vocab-missing"))?;
    let warrior = ctx
        .lookup_creature_type("Warrior")
        .ok_or(LoweringError::Unsupported("v2:value:party-vocab-missing"))?;
    let wizard = ctx
        .lookup_creature_type("Wizard")
        .ok_or(LoweringError::Unsupported("v2:value:party-vocab-missing"))?;
    Ok([cleric, rogue, warrior, wizard])
}

fn lower_prior_action_count(
    kind: v2::PriorActionKind,
    ctx: &LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    match kind {
        v2::PriorActionKind::AbilityResolutionsThisTurn => Ok(EngineValueExpr::SourceState(
            spellwake_engine::program::SourceStateExpr::AbilityResolvedCountThisTurn,
        )),
        v2::PriorActionKind::ThatMany => {
            if ctx.in_mana_spent_branch {
                return Ok(EngineValueExpr::EventValue(if ctx.trigger_is_spell_cast {
                    EventValueKind::TriggeringSpellManaSpent
                } else {
                    EventValueKind::ManaSpentToCast
                }));
            }
            if ctx.had_counters_target {
                return Ok(EngineValueExpr::CounterCount {
                    subject: CounterSubjectRef::TargetObject,
                    kind: None,
                });
            }
            if let Some(slot) = ctx.vote_loop_object_binding {
                return Ok(EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                            ObjectQuery::Bound(slot),
                        )),
                        name: "vote_count".to_owned(),
                    },
                )));
            }
            // In "draw that many cards and lose that much life", both quantities
            // reference the damage, even if a prohibition changes the actual draw.
            // Explicit "drawn this way" still uses the completed draw count.
            if ctx.last_moved_binding.is_some()
                && ctx.last_moved_binding == ctx.bindings.damage_draw_binding
                && let Some(event) = ctx.trigger_damage_event
            {
                return Ok(EngineValueExpr::EventValue(event));
            }
            if ctx.last_moved_binding.is_none() {
                if ctx.trigger_life_paid_to_activate {
                    Ok(EngineValueExpr::StateTrackInt(Box::new(
                        spellwake_engine::toolbox::StateTrackKeySpec {
                            scope: spellwake_engine::toolbox::StateTrackScope::Global,
                            name: "last_activated_ability_life_paid".to_owned(),
                        },
                    )))
                } else if let Some(color) = ctx.trigger_spell_color_mana_symbols {
                    Ok(EngineValueExpr::ObjectStat {
                        subject: spellwake_engine::program::ValueObjectRef::TriggerSubject,
                        stat: spellwake_engine::program::ObjectStatKind::ManaSymbolsOfColor(color),
                    })
                } else if let Some(ev) = ctx.trigger_damage_event {
                    Ok(EngineValueExpr::EventValue(ev))
                } else if ctx.last_energy_paid {
                    Ok(EngineValueExpr::EventValue(EventValueKind::PaidEnergy))
                } else if matches!(
                    ctx.trigger_event_kind,
                    Some(
                        TriggerEventKind::Counter
                            | TriggerEventKind::SpellCast
                            | TriggerEventKind::StatusChange
                            | TriggerEventKind::ZoneChange
                            | TriggerEventKind::Dies
                            | TriggerEventKind::AttackOrBlock
                            | TriggerEventKind::Damage
                    )
                ) {
                    Ok(EngineValueExpr::EventValue(
                        EventValueKind::TriggerEventCount,
                    ))
                } else if matches!(ctx.trigger_event_kind, Some(TriggerEventKind::LifeChange)) {
                    Ok(EngineValueExpr::EventValue(
                        EventValueKind::TriggeringLifeChange,
                    ))
                } else if let Some(slot) = ctx.bindings.last_chosen_number {
                    Ok(EngineValueExpr::BoundInt(slot))
                } else {
                    Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
                }
            } else {
                Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
            }
        }
        v2::PriorActionKind::ExiledThisWay => {
            if ctx.last_exiled_cost && ctx.last_moved_binding.is_none() {
                Ok(EngineValueExpr::chosen_x())
            } else {
                Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
            }
        }
        v2::PriorActionKind::CreatedThisWay => {
            Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
        }
        v2::PriorActionKind::SacrificedThisWay
        | v2::PriorActionKind::DiscardedThisWay
        | v2::PriorActionKind::RevealedThisWay
        | v2::PriorActionKind::ReturnedThisWay
        | v2::PriorActionKind::MilledThisWay
        | v2::PriorActionKind::DrawnThisWay
        | v2::PriorActionKind::SearchedThisWay
        | v2::PriorActionKind::ShuffledThisWay
        | v2::PriorActionKind::PutIntoHandThisWay => {
            if ctx.in_trigger
                && ctx.last_moved_binding.is_none()
                && matches!(
                    ctx.trigger_event_kind,
                    Some(TriggerEventKind::ZoneChange | TriggerEventKind::Dies)
                )
            {
                return Ok(EngineValueExpr::EventValue(
                    EventValueKind::TriggerEventCount,
                ));
            }
            Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
        }
        v2::PriorActionKind::DestroyedThisWay => Ok(EngineValueExpr::EventValue(
            EventValueKind::DestroyedPermanents,
        )),
        v2::PriorActionKind::TappedThisWay => Ok(EngineValueExpr::EventValue(
            EventValueKind::PaidCreatureTaps,
        )),
        v2::PriorActionKind::DamagePreventedThisWay => Ok(EngineValueExpr::EventValue(
            EventValueKind::DamagePreventedThisWay,
        )),
        v2::PriorActionKind::DealtDamageThisWay => {
            if ctx.in_mana_spent_branch {
                Ok(EngineValueExpr::EventValue(if ctx.trigger_is_spell_cast {
                    EventValueKind::TriggeringSpellManaSpent
                } else {
                    EventValueKind::ManaSpentToCast
                }))
            } else if ctx.last_damage_was_self {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::DamageDealtThisResolution,
                ))
            } else if let Some(ev) = ctx.trigger_damage_event {
                Ok(EngineValueExpr::EventValue(ev))
            } else if ctx.last_prevented_damage {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::DamagePreventedThisWay,
                ))
            } else if ctx.last_energy_paid {
                Ok(EngineValueExpr::EventValue(EventValueKind::PaidEnergy))
            } else if ctx.last_moved_binding.is_some() || ctx.last_zone_put.is_some() {
                Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
            } else if ctx.last_counter_removed_cost {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::PaidNamedCounters,
                ))
            } else if ctx.last_tapped_cost {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::PaidCreatureTaps,
                ))
            } else if matches!(
                ctx.trigger_event_kind,
                Some(
                    TriggerEventKind::Counter
                        | TriggerEventKind::ZoneChange
                        | TriggerEventKind::Dies
                        | TriggerEventKind::LifeChange
                        | TriggerEventKind::AttackOrBlock
                        | TriggerEventKind::Damage
                )
            ) {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::TriggerEventCount,
                ))
            } else if matches!(ctx.trigger_event_kind, Some(TriggerEventKind::SpellCast)) {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::TriggerSpellManaSpent,
                ))
            } else if let Some(eng_flt) = ctx.excess_damage_filter {
                Ok(EngineValueExpr::QueryAggregate {
                    query: Box::new(ObjectQuery::filtered(
                        ObjectQuery::Bound(
                            spellwake_engine::toolbox::BindingId::EXCESS_DAMAGE_RECIPIENTS,
                        ),
                        eng_flt,
                    )),
                    op: spellwake_engine::program::QueryAggregateOp::Stat {
                        stat: ObjectStatKind::ExcessDamageDealtThisResolution,
                        op: StatAggregate::Sum,
                    },
                })
            } else if let Some(ref expr) = ctx.intervening_if_count_expr {
                Ok(expr.clone())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:value:prior-dealt-damage-amount",
                ))
            }
        }
        v2::PriorActionKind::EnergyPaidThisWay => {
            Ok(EngineValueExpr::EventValue(EventValueKind::PaidEnergy))
        }
        v2::PriorActionKind::CastThisWay => {
            Err(LoweringError::Unsupported("v2:value:prior-cast-count"))
        }
        v2::PriorActionKind::ExcessDamageThisWay => {
            if let Some(eng_flt) = ctx.excess_damage_filter {
                Ok(EngineValueExpr::QueryAggregate {
                    query: Box::new(ObjectQuery::filtered(
                        ObjectQuery::Bound(
                            spellwake_engine::toolbox::BindingId::EXCESS_DAMAGE_RECIPIENTS,
                        ),
                        eng_flt,
                    )),
                    op: spellwake_engine::program::QueryAggregateOp::Stat {
                        stat: ObjectStatKind::ExcessDamageDealtThisResolution,
                        op: StatAggregate::Sum,
                    },
                })
            } else if ctx.last_damage_was_self || ctx.trigger_damage_event.is_none() {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::ExcessDamageDealtThisResolution,
                ))
            } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::DamageReceivedThisTurn {
                        subject: ValueObjectRef::TriggerSubject,
                        excess_only: true,
                    },
                ))
            } else {
                Err(LoweringError::Unsupported("v2:value:prior-excess-damage"))
            }
        }
        v2::PriorActionKind::LookedAtScryingThisWay => {
            if ctx.in_trigger {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::TriggerEventCount,
                ))
            } else {
                Err(LoweringError::Unsupported("v2:value:prior-scry-count"))
            }
        }
        v2::PriorActionKind::CountersRemovedThisWay => {
            if ctx.last_moved_binding.is_some() || ctx.last_counter_removed_in_body {
                Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
            } else if ctx.last_counter_removed_cost
                || (!ctx.is_spell_body && !ctx.in_trigger && ctx.self_antecedent)
            {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::PaidNamedCounters,
                ))
            } else if matches!(ctx.trigger_event_kind, Some(TriggerEventKind::Counter)) {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::TriggerEventCount,
                ))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:value:prior-counters-removed",
                ))
            }
        }
        v2::PriorActionKind::LifePaidAsEntered => Ok(EngineValueExpr::ObjectStat {
            subject: ValueObjectRef::AbilitySource,
            stat: ObjectStatKind::EntryChosenNumber,
        }),
        v2::PriorActionKind::LifeGainedThisWay => {
            if ctx.in_trigger
                && matches!(ctx.trigger_event_kind, Some(TriggerEventKind::LifeChange))
                && ctx.last_moved_binding.is_none()
            {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::TriggeringLifeChange,
                ))
            } else {
                Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
            }
        }
        v2::PriorActionKind::LifeLostThisWay => {
            if ctx.in_loop_player
                && let Some(ref track_name) = ctx.per_player_life_paid_track
            {
                Ok(EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                ResolvingPlayer::LoopPlayer,
                            ),
                        )),
                        name: track_name.clone(),
                    },
                )))
            } else if ctx.in_trigger
                && matches!(ctx.trigger_event_kind, Some(TriggerEventKind::LifeChange))
                && ctx.last_moved_binding.is_none()
            {
                Ok(EngineValueExpr::EventValue(
                    EventValueKind::TriggeringLifeChange,
                ))
            } else {
                Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
            }
        }
        v2::PriorActionKind::DifferenceThisWay => {
            if let Some((high, low)) = ctx.prior_compare_diff.clone() {
                Ok(EngineValueExpr::Sub(Box::new(high), Box::new(low)))
            } else {
                Err(LoweringError::Unsupported("v2:value:difference-this-way"))
            }
        }
        v2::PriorActionKind::DieRollResult => {
            if ctx.use_unchosen_die_roll {
                Ok(EngineValueExpr::BoundCount {
                    binding: spellwake_engine::toolbox::BindingId::UNCHOSEN_DIE_ROLL,
                    filter: None,
                })
            } else if ctx.in_rolled_doubles_branch {
                Ok(EngineValueExpr::StateTrackInt(Box::new(
                    spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Global,
                        name: "last_roll_doubles_value".to_owned(),
                    },
                )))
            } else {
                Ok(EngineValueExpr::EventValue(EventValueKind::LastDieRoll))
            }
        }
        v2::PriorActionKind::ChosenThisWay => {
            if let Some(binding) = ctx.last_moved_binding {
                Ok(EngineValueExpr::BoundCount {
                    binding,
                    filter: None,
                })
            } else {
                Err(LoweringError::Unsupported("v2:value:prior-chosen-count"))
            }
        }
        v2::PriorActionKind::NotChosenThisWay => {
            if let Some(binding) = ctx.last_unchosen_binding {
                Ok(EngineValueExpr::BoundCount {
                    binding,
                    filter: None,
                })
            } else {
                Err(LoweringError::Unsupported("v2:value:prior-chosen-count"))
            }
        }
        // --- Stage 4B Pillar 5 ---
        v2::PriorActionKind::GoadedThisWay
        | v2::PriorActionKind::CounteredThisWay
        | v2::PriorActionKind::GainedControlThisWay
        | v2::PriorActionKind::PhasedOutThisWay
        | v2::PriorActionKind::PlayedOrCastThisWay => {
            Ok(EngineValueExpr::EventValue(EventValueKind::LastActionCount))
        }
        v2::PriorActionKind::ManaLostThisWay | v2::PriorActionKind::ManaPaidThisWayPrior => Err(
            LoweringError::Unsupported("v2:value:prior-action-unsupported-pillar5"),
        ),
        v2::PriorActionKind::BecameCreatureThisWay => {
            Err(LoweringError::Unsupported("v2:stage4c:prior-action"))
        }
    }
}

pub(crate) fn is_plain_land_filter(f: &v2::ObjectFilter) -> bool {
    let is_land = (f.all_types == ast::CardTypeMask::LAND && f.any_types.is_empty())
        || (f.any_types == ast::CardTypeMask::LAND && f.all_types.is_empty());
    let zone_ok =
        f.zones.is_empty() || (f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Battlefield);
    let ctrl_ok =
        f.controller.is_none() || f.controller == Some(ast::ControllerRelation::ThatPlayer);
    is_land
        && zone_ok
        && ctrl_ok
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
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
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
}

fn is_plain_creature_filter_ignoring_flags(f: &v2::ObjectFilter) -> bool {
    let is_creature = (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty())
        || (f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty());
    is_creature
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.predicates.is_empty()
        && !f.any_permanent
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
}

fn is_plain_creature_filter(f: &v2::ObjectFilter) -> bool {
    let zone_ok =
        f.zones.is_empty() || (f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Battlefield);
    let ctrl_ok =
        f.controller.is_none() || f.controller == Some(ast::ControllerRelation::ThatPlayer);
    is_plain_creature_filter_ignoring_flags(f) && f.flags.is_empty() && zone_ok && ctrl_ok
}

fn is_plain_attacking_creature_filter(f: &v2::ObjectFilter) -> bool {
    let is_creature = (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty())
        || (f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty());
    let zone_ok =
        f.zones.is_empty() || (f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Battlefield);
    is_creature
        && zone_ok
        && f.combat == Some(ast::CombatState::Attacking)
        && f.controller.is_none()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.owner.is_none()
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

fn is_plain_land_filter_for_ctrl(f: &v2::ObjectFilter, expected: ast::ControllerRelation) -> bool {
    if f.controller != Some(expected) {
        return false;
    }
    let mut probe = f.clone();
    probe.controller = None;
    is_plain_land_filter(&probe)
}

fn lower_count_players_with_condition(
    opponents_only: bool,
    condition: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    use spellwake_engine::program::AnchorPlayerComparison;
    let ward_anchor = ctx
        .ward_payer_as_you
        .then_some(ResolvingPlayer::UniqueRelatedPlayer);
    let anchor = ward_anchor.unwrap_or(ResolvingPlayer::Controller);
    match (opponents_only, condition) {
        (
            true,
            v2::ConditionExpr::ControlsMoreThan {
                player: v2::PlayerRef::ThatPlayer,
                other: v2::PlayerRef::You,
                filter,
            },
        ) if is_plain_land_filter(filter) => {
            Ok(EngineValueExpr::PlayerStat(if let Some(a) = ward_anchor {
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor: a,
                    opponents_only: true,
                    kind: AnchorPlayerComparison::MoreLands,
                }
            } else {
                PlayerStatExpr::OpponentsWithMoreLandsThanController
            }))
        }
        (
            false,
            v2::ConditionExpr::ControlsMoreThan {
                player: v2::PlayerRef::ThatPlayer,
                other: v2::PlayerRef::You,
                filter,
            },
        ) if is_plain_land_filter(filter) => {
            Ok(EngineValueExpr::PlayerStat(if let Some(a) = ward_anchor {
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor: a,
                    opponents_only: false,
                    kind: AnchorPlayerComparison::MoreLands,
                }
            } else {
                PlayerStatExpr::PlayersWithMoreLandsThanController
            }))
        }
        (
            opponents_only,
            v2::ConditionExpr::Compare {
                lhs,
                op: ast::CompareOp::Ge,
                rhs,
            },
        ) if matches!(
            lhs.as_ref(),
            v2::ValueExpr::Count(their_flt)
                if is_plain_land_filter_for_ctrl(their_flt, ast::ControllerRelation::ThatPlayer)
        ) && matches!(
            rhs.as_ref(),
            v2::ValueExpr::Add(a, b)
                if matches!(
                    (a.as_ref(), b.as_ref()),
                    (v2::ValueExpr::Count(your_flt), v2::ValueExpr::Const(2))
                        if is_plain_land_filter_for_ctrl(your_flt, ast::ControllerRelation::You)
                ) || matches!(
                    (a.as_ref(), b.as_ref()),
                    (v2::ValueExpr::Const(2), v2::ValueExpr::Count(your_flt))
                        if is_plain_land_filter_for_ctrl(your_flt, ast::ControllerRelation::You)
                )
        ) =>
        {
            Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor,
                    opponents_only,
                    kind: AnchorPlayerComparison::AtLeastTwoMoreLands,
                },
            ))
        }
        (
            opponents_only,
            v2::ConditionExpr::ControlsMoreThan {
                player: v2::PlayerRef::You,
                other: v2::PlayerRef::ThatPlayer,
                filter,
            },
        ) if is_plain_creature_filter(filter) => Ok(EngineValueExpr::PlayerStat(
            if !opponents_only || ward_anchor.is_some() {
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor,
                    opponents_only,
                    kind: AnchorPlayerComparison::FewerCreatures,
                }
            } else {
                PlayerStatExpr::OpponentsWithFewerCreaturesThanController
            },
        )),
        (
            opponents_only,
            v2::ConditionExpr::ControlsMoreThan {
                player: v2::PlayerRef::ThatPlayer,
                other: v2::PlayerRef::You,
                filter,
            },
        ) if is_plain_creature_filter(filter) => Ok(EngineValueExpr::PlayerStat(
            if !opponents_only || ward_anchor.is_some() {
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor,
                    opponents_only,
                    kind: AnchorPlayerComparison::MoreCreatures,
                }
            } else {
                PlayerStatExpr::OpponentsWithMoreCreaturesThanController
            },
        )),
        (
            opponents_only,
            v2::ConditionExpr::PlayerCheck {
                player: v2::PlayerRef::ThatPlayer,
                kind: v2::PlayerConditionKind::LifeAtMostHalfStarting,
            },
        ) => Ok(EngineValueExpr::PlayerStat(
            PlayerStatExpr::PlayersMatchingAnchorComparison {
                anchor,
                opponents_only,
                kind: AnchorPlayerComparison::AtMostHalfStartingLife,
            },
        )),
        (
            opponents_only,
            v2::ConditionExpr::PlayerCheck {
                player: v2::PlayerRef::ThatPlayer,
                kind: v2::PlayerConditionKind::LifeLessThanHalfStarting,
            },
        ) => Ok(EngineValueExpr::PlayerStat(
            if opponents_only && ward_anchor.is_none() {
                PlayerStatExpr::OpponentsBelowHalfStartingLife
            } else {
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor,
                    opponents_only,
                    kind: AnchorPlayerComparison::BelowHalfStartingLife,
                }
            },
        )),
        (
            opponents_only,
            v2::ConditionExpr::Compare {
                lhs,
                op: ast::CompareOp::Gt,
                rhs,
            },
        ) if matches!(
            (lhs.as_ref(), rhs.as_ref()),
            (
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::ThatPlayer,
                    stat: ast::PlayerStatKind::CardsInHand,
                },
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::You,
                    stat: ast::PlayerStatKind::CardsInHand,
                }
            )
        ) =>
        {
            Ok(EngineValueExpr::PlayerStat(
                if !opponents_only || ward_anchor.is_some() {
                    PlayerStatExpr::PlayersMatchingAnchorComparison {
                        anchor,
                        opponents_only,
                        kind: AnchorPlayerComparison::MoreCardsInHand,
                    }
                } else {
                    PlayerStatExpr::OpponentsWithMoreCardsInHandThanController
                },
            ))
        }
        (
            opponents_only,
            v2::ConditionExpr::Compare {
                lhs,
                op: ast::CompareOp::Lt,
                rhs,
            },
        ) if matches!(
            (lhs.as_ref(), rhs.as_ref()),
            (
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::You,
                    stat: ast::PlayerStatKind::CardsInHand,
                },
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::ThatPlayer,
                    stat: ast::PlayerStatKind::CardsInHand,
                }
            )
        ) =>
        {
            Ok(EngineValueExpr::PlayerStat(
                if !opponents_only || ward_anchor.is_some() {
                    PlayerStatExpr::PlayersMatchingAnchorComparison {
                        anchor,
                        opponents_only,
                        kind: AnchorPlayerComparison::MoreCardsInHand,
                    }
                } else {
                    PlayerStatExpr::OpponentsWithMoreCardsInHandThanController
                },
            ))
        }
        (
            true,
            v2::ConditionExpr::PlayerCheck {
                player: v2::PlayerRef::ThatPlayer,
                kind: v2::PlayerConditionKind::DealtDamageThisTurn { combat_only: false },
            },
        ) => Ok(EngineValueExpr::PlayerStat(
            PlayerStatExpr::OpponentsDealtDamageThisTurn(anchor),
        )),
        (
            true,
            v2::ConditionExpr::PlayerCheck {
                player: v2::PlayerRef::ThatPlayer,
                kind: v2::PlayerConditionKind::DealtDamageThisTurn { combat_only: true },
            },
        ) => Ok(EngineValueExpr::PlayerStat(if let Some(a) = ward_anchor {
            PlayerStatExpr::PlayersMatchingAnchorComparison {
                anchor: a,
                opponents_only: true,
                kind: AnchorPlayerComparison::DealtCombatDamageThisTurn,
            }
        } else {
            PlayerStatExpr::OpponentsDealtCombatDamageThisTurn
        })),
        (
            true,
            v2::ConditionExpr::Controls {
                player: v2::PlayerRef::You,
                filter,
                min_count: 1,
            },
        ) if is_plain_attacking_creature_filter(filter) => {
            Ok(EngineValueExpr::PlayerStat(if let Some(a) = ward_anchor {
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor: a,
                    opponents_only: true,
                    kind: AnchorPlayerComparison::AttackedByAnchorThisCombat,
                }
            } else {
                PlayerStatExpr::OpponentsAttackedThisCombat
            }))
        }
        (
            false,
            v2::ConditionExpr::Controls {
                player: v2::PlayerRef::You,
                filter,
                min_count: 1,
            },
        ) if is_plain_attacking_creature_filter(filter) => {
            Ok(EngineValueExpr::PlayerStat(if let Some(a) = ward_anchor {
                PlayerStatExpr::PlayersMatchingAnchorComparison {
                    anchor: a,
                    opponents_only: false,
                    kind: AnchorPlayerComparison::AttackedByAnchorThisCombat,
                }
            } else {
                PlayerStatExpr::PlayersBeingAttacked(
                    spellwake_engine::program::AffectedPlayers::EachPlayer,
                )
            }))
        }
        (
            opponents_only,
            v2::ConditionExpr::PlayerTurnEvent {
                player: v2::PlayerRef::ThatPlayer,
                event: v2::TurnEventKind::CardDrawn,
                filter: None,
                min_count,
            },
        ) => {
            let n = u8::try_from(*min_count)
                .map_err(|_| LoweringError::Unsupported("v2:value:count-players-with-condition"))?;
            if opponents_only && ward_anchor.is_none() {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentsDrewAtLeastThisTurn(n),
                ))
            } else {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::PlayersMatchingAnchorComparison {
                        anchor,
                        opponents_only,
                        kind: AnchorPlayerComparison::DrewAtLeastThisTurn(n),
                    },
                ))
            }
        }
        (
            opponents_only,
            v2::ConditionExpr::PermanentEnteredThisTurn {
                filter,
                controller: v2::PlayerRef::ThatPlayer,
                min_count,
            },
        ) if is_plain_land_filter(filter) => {
            let n = u8::try_from(*min_count)
                .map_err(|_| LoweringError::Unsupported("v2:value:count-players-with-condition"))?;
            if opponents_only && ward_anchor.is_none() {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentsLandsEnteredAtLeastThisTurn(n),
                ))
            } else {
                Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::PlayersMatchingAnchorComparison {
                        anchor,
                        opponents_only,
                        kind: AnchorPlayerComparison::LandsEnteredAtLeastThisTurn(n),
                    },
                ))
            }
        }
        (opponents_only, v2::ConditionExpr::Compare { lhs, op, rhs })
            if lower_value_const(rhs)
                .and_then(|v| u8::try_from(v).ok())
                .is_some()
                && matches!(
                    lhs.as_ref(),
                    v2::ValueExpr::PlayerStat {
                        player: v2::PlayerRef::ThatPlayer,
                        stat: ast::PlayerStatKind::CardsInHand
                            | ast::PlayerStatKind::CardsInGraveyard,
                    } | v2::ValueExpr::PlayerCounterCount {
                        player: v2::PlayerRef::ThatPlayer,
                        kind: v2::CounterKind::Poison,
                    }
                ) =>
        {
            let threshold =
                u8::try_from(lower_value_const(rhs).expect("checked")).expect("checked");
            let metric = match lhs.as_ref() {
                v2::ValueExpr::PlayerStat {
                    stat: ast::PlayerStatKind::CardsInHand,
                    ..
                } => spellwake_engine::program::PlayerCountMetric::HandSize,
                v2::ValueExpr::PlayerStat {
                    stat: ast::PlayerStatKind::CardsInGraveyard,
                    ..
                } => spellwake_engine::program::PlayerCountMetric::GraveyardSize,
                v2::ValueExpr::PlayerCounterCount {
                    kind: v2::CounterKind::Poison,
                    ..
                } => spellwake_engine::program::PlayerCountMetric::Counter(
                    spellwake_engine::effects::CounterKind::Poison,
                ),
                _ => unreachable!(),
            };
            let comparison = match op {
                ast::CompareOp::Eq => Comparison::Equal,
                ast::CompareOp::Lt => Comparison::Less,
                ast::CompareOp::Le => Comparison::LessOrEqual,
                ast::CompareOp::Gt => Comparison::Greater,
                ast::CompareOp::Ge => Comparison::GreaterOrEqual,
            };
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                anchor,
                spellwake_engine::program::TrackedPlayerStat::CountPlayersMatching {
                    opponents_only,
                    metric,
                    comparison,
                    threshold,
                },
            )))
        }
        (
            opponents_only,
            v2::ConditionExpr::PlayerHasCounters {
                player: v2::PlayerRef::ThatPlayer,
                kind,
                min_count,
            },
        ) => {
            let threshold = u8::try_from(*min_count)
                .map_err(|_| LoweringError::Unsupported("v2:value:count-players-with-condition"))?;
            let counter_kind = lower_counter_kind(kind)
                .map_err(|_| LoweringError::Unsupported("v2:value:count-players-with-condition"))?;
            Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                anchor,
                spellwake_engine::program::TrackedPlayerStat::CountPlayersMatching {
                    opponents_only,
                    metric: spellwake_engine::program::PlayerCountMetric::Counter(counter_kind),
                    comparison: Comparison::GreaterOrEqual,
                    threshold,
                },
            )))
        }
        (
            opponents_only,
            v2::ConditionExpr::PlayerCheck {
                player: v2::PlayerRef::ThatPlayer,
                kind: v2::PlayerConditionKind::DealtDamageThisTurn { combat_only },
            },
        ) => {
            let players = if opponents_only {
                ward_anchor.map_or(AffectedPlayers::EachOpponent, AffectedPlayers::OpponentsOf)
            } else {
                AffectedPlayers::EachPlayer
            };
            Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::DamageDealtToPlayer {
                    combat_only: *combat_only,
                    noncombat_only: false,
                    source_filter: None,
                    any_recipient: false,
                },
                players,
                TurnEventAggregate::CountAtLeast(1),
            ))))
        }
        (opponents_only, v2::ConditionExpr::SubjectMatches { subject, filter })
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
            ) && filter.predicates.len() == 1 =>
        {
            let metric = match &filter.predicates[0] {
                v2::FilterPredicate::TappedLandForManaThisTurn => {
                    Some(TurnEventMetric::TappedLandForMana)
                }
                v2::FilterPredicate::VotedSameChoiceAsYou => {
                    Some(TurnEventMetric::VotedRelativeToPlayer {
                        anchor,
                        same_choice: true,
                    })
                }
                v2::FilterPredicate::VotedDifferentChoiceFromYou => {
                    Some(TurnEventMetric::VotedRelativeToPlayer {
                        anchor,
                        same_choice: false,
                    })
                }
                _ => None,
            };
            if let Some(metric) = metric {
                let players = if opponents_only {
                    ward_anchor.map_or(AffectedPlayers::EachOpponent, AffectedPlayers::OpponentsOf)
                } else {
                    AffectedPlayers::EachPlayer
                };
                Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                    metric,
                    players,
                    TurnEventAggregate::CountAtLeast(1),
                ))))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:value:count-players-with-condition",
                ))
            }
        }
        (
            opponents_only,
            v2::ConditionExpr::Controls {
                player: v2::PlayerRef::ThatPlayer,
                filter,
                min_count: 1,
            },
        ) => {
            let ef = lower_object_filter(filter, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:count-players-with-condition"))?;
            let players = if opponents_only {
                ward_anchor.map_or(AffectedPlayers::EachOpponent, AffectedPlayers::OpponentsOf)
            } else {
                AffectedPlayers::EachPlayer
            };
            Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::ControlsMatching {
                    filter: Box::new(ef),
                },
                players,
                TurnEventAggregate::Sum,
            ))))
        }
        (opponents_only, v2::ConditionExpr::Not(inner))
            if matches!(
                inner.as_ref(),
                v2::ConditionExpr::Controls {
                    player: v2::PlayerRef::ThatPlayer,
                    min_count: 1,
                    ..
                }
            ) =>
        {
            let v2::ConditionExpr::Controls { filter, .. } = inner.as_ref() else {
                unreachable!()
            };
            let ef = lower_object_filter(filter, ctx)
                .map_err(|_| LoweringError::Unsupported("v2:value:count-players-with-condition"))?;
            let (players, total) = if opponents_only {
                if let Some(a) = ward_anchor {
                    (
                        AffectedPlayers::OpponentsOf(a),
                        EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                            a,
                            spellwake_engine::program::TrackedPlayerStat::CountPlayersMatching {
                                opponents_only: true,
                                metric: spellwake_engine::program::PlayerCountMetric::HandSize,
                                comparison: Comparison::GreaterOrEqual,
                                threshold: 0,
                            },
                        )),
                    )
                } else {
                    (
                        AffectedPlayers::EachOpponent,
                        EngineValueExpr::OpponentsCount,
                    )
                }
            } else {
                (
                    AffectedPlayers::EachPlayer,
                    EngineValueExpr::PlayerStat(PlayerStatExpr::TrackedStat(
                        anchor,
                        spellwake_engine::program::TrackedPlayerStat::CountPlayersMatching {
                            opponents_only: false,
                            metric: spellwake_engine::program::PlayerCountMetric::HandSize,
                            comparison: Comparison::GreaterOrEqual,
                            threshold: 0,
                        },
                    )),
                )
            };
            let matching = EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::ControlsMatching {
                    filter: Box::new(ef),
                },
                players,
                TurnEventAggregate::Sum,
            )));
            Ok(EngineValueExpr::Sub(Box::new(total), Box::new(matching)))
        }
        (_, v2::ConditionExpr::EventCheck(v2::EventCheckKind::PriorObjectEvent(_)))
            if ctx.bindings.last_player_action_count_key.is_some() =>
        {
            let key = ctx
                .bindings
                .last_player_action_count_key
                .clone()
                .expect("checked is_some above");
            Ok(EngineValueExpr::StateTrackInt(Box::new(key)))
        }
        _ => Err(LoweringError::Unsupported(
            "v2:value:count-players-with-condition",
        )),
    }
}

fn strip_of_chosen_player_for_count(f: &v2::ObjectFilter) -> v2::ObjectFilter {
    let mut cleaned = f.clone();
    fn strip_rec(flt: &mut v2::ObjectFilter) {
        flt.predicates.retain(|p| {
            !matches!(
                p,
                v2::FilterPredicate::OfChosenPlayer(_) | v2::FilterPredicate::OfPlayerChoice(_)
            )
        });
        for pred in &mut flt.predicates {
            if let v2::FilterPredicate::AnyOf(subs) = pred {
                for sub in subs {
                    strip_rec(sub);
                }
            }
        }
    }
    strip_rec(&mut cleaned);
    cleaned
}

fn is_distinct_mana_value_predicate(pred: &v2::FilterPredicate) -> bool {
    matches!(
        pred,
        v2::FilterPredicate::SharesPropertyWith {
            property: v2::SharedProperty::ManaValue,
            reference,
            negated: true,
        } if matches!(reference.as_ref(), v2::SubjectRef::Each(inner) if inner.is_empty())
    )
}

fn is_bare_any_spell_filter(f: &v2::ObjectFilter) -> bool {
    f.any_spell
        && !f.any_permanent
        && !f.any_card
        && !f.is_ability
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
        && f.predicates.is_empty()
}

fn normalize_trigger_spell_shares_ref(flt: &mut v2::ObjectFilter) {
    for pred in &mut flt.predicates {
        match pred {
            v2::FilterPredicate::SharesPropertyWith { reference, .. } if matches!(reference.as_ref(), v2::SubjectRef::Group(inner) if is_bare_any_spell_filter(inner)) =>
            {
                **reference = v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell);
            }
            v2::FilterPredicate::AnyOf(subs) => {
                for sub in subs {
                    normalize_trigger_spell_shares_ref(sub);
                }
            }
            _ => {}
        }
    }
}

fn lower_distinct_mana_values_count(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let mut cleaned = filter.clone();
    cleaned
        .predicates
        .retain(|p| !is_distinct_mana_value_predicate(p));

    let vz = if cleaned.zones.is_empty()
        && cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
    {
        cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
        ValueZone::LinkedExile
    } else if cleaned.zones.is_empty() {
        ValueZone::Battlefield
    } else if cleaned.zones.len() == 1 {
        let zone = cleaned.zones.remove(0);
        if zone.zone == v2::ZoneKind::Exile
            && cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
        {
            cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
            ValueZone::LinkedExile
        } else if zone.zone == v2::ZoneKind::Battlefield {
            let zone_ctrl = match zone.owner {
                v2::ZoneOwner::Default
                | v2::ZoneOwner::Any
                | v2::ZoneOwner::SinglePlayer
                | v2::ZoneOwner::All
                | v2::ZoneOwner::EachPlayer => None,
                v2::ZoneOwner::You => Some(ast::ControllerRelation::You),
                v2::ZoneOwner::Opponent
                | v2::ZoneOwner::Opponents
                | v2::ZoneOwner::SingleOpponent => Some(ast::ControllerRelation::Opponent),
                v2::ZoneOwner::TargetPlayer => Some(ast::ControllerRelation::TargetPlayer),
                v2::ZoneOwner::TargetOpponent => Some(ast::ControllerRelation::TargetOpponent),
                v2::ZoneOwner::DefendingPlayer => Some(ast::ControllerRelation::DefendingPlayer),
                v2::ZoneOwner::ThatPlayer => Some(ast::ControllerRelation::ThatPlayer),
                v2::ZoneOwner::EnchantedPlayer => Some(ast::ControllerRelation::EnchantedPlayer),
                v2::ZoneOwner::ItsOwner
                | v2::ZoneOwner::TheirOwners
                | v2::ZoneOwner::ItsController
                | v2::ZoneOwner::TheirControllers
                | v2::ZoneOwner::ThatCreatureOwner => {
                    return Err(LoweringError::Unsupported(
                        "v2:value:distinct-mv-zone-owner",
                    ));
                }
                v2::ZoneOwner::ThoseOpponents
                | v2::ZoneOwner::ThosePlayers
                | v2::ZoneOwner::TargetPlayers(_)
                | v2::ZoneOwner::TargetOpponents(_)
                | v2::ZoneOwner::UpToOneTargetOpponent
                | v2::ZoneOwner::ChallengeDeck(_)
                | v2::ZoneOwner::PlayerToRight
                | v2::ZoneOwner::PlayerToLeft
                | v2::ZoneOwner::SelfOwnersOpponent
                | v2::ZoneOwner::HandContainingSelf => {
                    return Err(LoweringError::Unsupported("v2:stage4c:zone-owner"));
                }
            };
            if let Some(req_ctrl) = zone_ctrl {
                if let Some(existing) = cleaned.controller {
                    let compatible = existing == req_ctrl
                        || (req_ctrl == ast::ControllerRelation::Opponent
                            && existing == ast::ControllerRelation::Opponents);
                    if !compatible {
                        return Err(LoweringError::Unsupported(
                            "v2:value:conflicting-count-controller",
                        ));
                    }
                } else {
                    cleaned.controller = Some(req_ctrl);
                }
            }
            ValueZone::Battlefield
        } else {
            lower_value_zone(zone, ctx)?
        }
    } else {
        return Err(LoweringError::Unsupported(
            "v2:value:distinct-mv-multi-zone",
        ));
    };

    let obj = lower_object_filter(&cleaned, ctx)?;
    Ok(EngineValueExpr::PlayerStat(
        PlayerStatExpr::DistinctManaValuesMatching {
            zone: vz,
            filter: Box::new(obj),
        },
    ))
}

fn try_merge_disjunctive_arms(
    a: &v2::ObjectFilter,
    b: &v2::ObjectFilter,
) -> Option<v2::ObjectFilter> {
    let norm_types = |f: &v2::ObjectFilter| -> Option<ast::CardTypeMask> {
        if f.all_types.is_empty() && !f.any_types.is_empty() {
            Some(f.any_types)
        } else if f.any_types.is_empty() && f.all_types.0.count_ones() == 1 {
            Some(f.all_types)
        } else {
            None
        }
    };
    if let (Some(ta), Some(tb)) = (norm_types(a), norm_types(b)) {
        let mut pa = a.clone();
        let mut pb = b.clone();
        pa.all_types = ast::CardTypeMask::EMPTY;
        pa.any_types = ast::CardTypeMask::EMPTY;
        pb.all_types = ast::CardTypeMask::EMPTY;
        pb.any_types = ast::CardTypeMask::EMPTY;
        if pa == pb {
            pa.any_types = ta.union(tb);
            return Some(pa);
        }
    }
    if !a.any_colors.is_empty()
        && !b.any_colors.is_empty()
        && a.color_arity.is_none()
        && b.color_arity.is_none()
        && a.forbidden_colors.is_empty()
        && b.forbidden_colors.is_empty()
    {
        let mut pa = a.clone();
        let mut pb = b.clone();
        pa.any_colors = ast::ColorMask::EMPTY;
        pb.any_colors = ast::ColorMask::EMPTY;
        if pa == pb {
            pa.any_colors = a.any_colors.union(b.any_colors);
            return Some(pa);
        }
    }
    if !a.subtypes.is_empty()
        && !b.subtypes.is_empty()
        && (a.subtypes.len() == 1 || a.subtypes_match_any)
        && (b.subtypes.len() == 1 || b.subtypes_match_any)
        && a.forbidden_subtypes.is_empty()
        && b.forbidden_subtypes.is_empty()
    {
        let mut pa = a.clone();
        let mut pb = b.clone();
        pa.subtypes.clear();
        pa.subtypes_match_any = false;
        pb.subtypes.clear();
        pb.subtypes_match_any = false;
        if pa == pb {
            let mut combined = a.subtypes.clone();
            for st in &b.subtypes {
                if !combined.contains(st) {
                    combined.push(st.clone());
                }
            }
            pa.subtypes = combined;
            pa.subtypes_match_any = true;
            return Some(pa);
        }
    }
    if !a.required_keywords.is_empty()
        && !b.required_keywords.is_empty()
        && (a.required_keywords.len() == 1 || a.keywords_match_any)
        && (b.required_keywords.len() == 1 || b.keywords_match_any)
        && a.forbidden_keywords.is_empty()
        && b.forbidden_keywords.is_empty()
    {
        let mut pa = a.clone();
        let mut pb = b.clone();
        pa.required_keywords.clear();
        pa.keywords_match_any = false;
        pb.required_keywords.clear();
        pb.keywords_match_any = false;
        if pa == pb {
            let mut combined = a.required_keywords.clone();
            for kw in &b.required_keywords {
                if !combined.contains(kw) {
                    combined.push(*kw);
                }
            }
            pa.required_keywords = combined;
            pa.keywords_match_any = true;
            return Some(pa);
        }
    }
    None
}

/// Losslessly collapse compatible arms inside `AnyOf` predicates (e.g. instant + sorcery ->
/// `any_types: INSTANT | SORCERY`) so 3+ arm disjunctions lower cleanly without double counting.
#[must_use]
pub(crate) fn simplify_any_of_predicates(filter: &v2::ObjectFilter) -> v2::ObjectFilter {
    let mut out = filter.clone();
    for pred in &mut out.predicates {
        if let v2::FilterPredicate::AnyOf(subs) = pred {
            let mut merged: Vec<v2::ObjectFilter> = Vec::with_capacity(subs.len());
            for sub in &*subs {
                let s = simplify_any_of_predicates(sub);
                let mut folded = false;
                for existing in &mut merged {
                    if let Some(combined) = try_merge_disjunctive_arms(existing, &s) {
                        *existing = combined;
                        folded = true;
                        break;
                    }
                }
                if !folded {
                    merged.push(s);
                }
            }
            *subs = merged;
        }
    }
    out
}

fn is_exclude_from_battlefield_died_pred(p: &v2::FilterPredicate) -> bool {
    let v2::FilterPredicate::Exclude(subj) = p else {
        return false;
    };
    let v2::SubjectRef::Group(ex) = subj.as_ref() else {
        return false;
    };
    if ex.zones.len() != 1
        || ex.zones[0].zone != v2::ZoneKind::Battlefield
        || ex.flags != v2::FilterFlags::DIED_THIS_TURN
    {
        return false;
    }
    let mut probe = ex.as_ref().clone();
    probe.zones.clear();
    probe.flags = v2::FilterFlags::EMPTY;
    probe.is_empty()
}

/// Lower a graveyard-arrival-this-turn count filter carrying `DIED_THIS_TURN | NOT_ON_BATTLEFIELD`
/// into `PlayerStatExpr::GraveyardArrivalsMatchingThisTurn` (or its difference when excluding
/// battlefield arrivals, e.g. "from anywhere other than the battlefield this turn").
pub(crate) fn try_lower_graveyard_arrivals_count(
    filter: &v2::ObjectFilter,
    zone: v2::ZoneRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EngineValueExpr>> {
    if zone.zone != v2::ZoneKind::Graveyard
        || !filter.flags.contains(v2::FilterFlags::DIED_THIS_TURN)
        || !filter.flags.contains(v2::FilterFlags::NOT_ON_BATTLEFIELD)
    {
        return Ok(None);
    }
    let controller = match zone.owner {
        v2::ZoneOwner::Default | v2::ZoneOwner::You => Some(ResolvingPlayer::Controller),
        v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => None,
        v2::ZoneOwner::ThatPlayer => Some(lower_world_resolving_player(
            v2::PlayerRef::ThatPlayer,
            ctx,
        )?),
        v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
            Some(ResolvingPlayer::TargetPlayer)
        }
        v2::ZoneOwner::DefendingPlayer => Some(ResolvingPlayer::DefendingPlayer),
        v2::ZoneOwner::EnchantedPlayer => Some(ResolvingPlayer::EnchantedPlayer),
        _ => return Ok(None),
    };
    let mut cleaned = simplify_any_of_predicates(filter);
    cleaned.zones.clear();
    cleaned.flags.0 &= !(v2::FilterFlags::DIED_THIS_TURN.0 | v2::FilterFlags::NOT_ON_BATTLEFIELD.0);
    let mut exclude_from_battlefield = false;
    cleaned.predicates.retain(|p| {
        if is_exclude_from_battlefield_died_pred(p) {
            exclude_from_battlefield = true;
            false
        } else {
            true
        }
    });
    let ef = lower_object_filter(&cleaned, ctx)?;
    if exclude_from_battlefield {
        let all_arrivals =
            EngineValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                filter: Box::new(ef),
                from_battlefield_only: false,
                controller,
            });
        let bf_arrivals =
            EngineValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                filter: Box::new(ef),
                from_battlefield_only: true,
                controller,
            });
        Ok(Some(EngineValueExpr::Sub(
            Box::new(all_arrivals),
            Box::new(bf_arrivals),
        )))
    } else {
        Ok(Some(EngineValueExpr::PlayerStat(
            PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                filter: Box::new(ef),
                from_battlefield_only: false,
                controller,
            },
        )))
    }
}

/// Lower a "creatures that died this turn" count filter carrying `DIED_THIS_TURN` (without
/// `NOT_ON_BATTLEFIELD`, and with no zone or `Battlefield` zone) into
/// `PlayerStatExpr::GraveyardArrivalsMatchingThisTurn { from_battlefield_only: true, .. }`,
/// since permanents that died this turn are no longer on the battlefield.
pub(crate) fn try_lower_died_this_turn_count(
    filter: &v2::ObjectFilter,
    explicit_zone: Option<v2::ZoneRef>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EngineValueExpr>> {
    if !filter.flags.contains(v2::FilterFlags::DIED_THIS_TURN)
        || filter.flags.contains(v2::FilterFlags::NOT_ON_BATTLEFIELD)
    {
        return Ok(None);
    }
    let zone_opt = explicit_zone.or_else(|| {
        if filter.zones.len() == 1 {
            Some(filter.zones[0])
        } else {
            None
        }
    });
    if !filter.zones.is_empty() && explicit_zone.is_none() && filter.zones.len() != 1 {
        return Ok(None);
    }
    let controller = match zone_opt {
        None => None,
        Some(z) if z.zone == v2::ZoneKind::Battlefield => match z.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => None,
            v2::ZoneOwner::You => Some(ResolvingPlayer::Controller),
            v2::ZoneOwner::ThatPlayer => Some(lower_world_resolving_player(
                v2::PlayerRef::ThatPlayer,
                ctx,
            )?),
            v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                Some(ResolvingPlayer::TargetPlayer)
            }
            v2::ZoneOwner::DefendingPlayer => Some(ResolvingPlayer::DefendingPlayer),
            v2::ZoneOwner::EnchantedPlayer => Some(ResolvingPlayer::EnchantedPlayer),
            _ => return Ok(None),
        },
        Some(_) => return Ok(None),
    };
    let mut cleaned = simplify_any_of_predicates(filter);
    cleaned.zones.clear();
    cleaned.flags.0 &= !v2::FilterFlags::DIED_THIS_TURN.0;
    let ef = lower_object_filter(&cleaned, ctx)?;
    Ok(Some(EngineValueExpr::PlayerStat(
        PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
            filter: Box::new(ef),
            from_battlefield_only: true,
            controller,
        },
    )))
}

fn try_lower_spells_cast_this_turn_count(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EngineValueExpr>> {
    let cast_pos = filter.predicates.iter().position(|p| {
        matches!(
            p,
            v2::FilterPredicate::CastByPlayerThisTurn(_)
                | v2::FilterPredicate::CastBeforeThisTurn(_)
        )
    });
    let Some(cast_pos) = cast_pos else {
        return Ok(None);
    };
    let (player, subtract_triggering) = match filter.predicates[cast_pos] {
        v2::FilterPredicate::CastByPlayerThisTurn(p) => (p, false),
        v2::FilterPredicate::CastBeforeThisTurn(p)
            if ctx.in_trigger && ctx.trigger_is_spell_cast =>
        {
            (p, true)
        }
        v2::FilterPredicate::CastBeforeThisTurn(_) => return Ok(None),
        _ => unreachable!(),
    };
    if !filter.any_spell && filter.any_types.is_empty() && filter.all_types.is_empty() {
        return Ok(None);
    }
    if matches!(
        player,
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::AnyPlayer
    ) {
        return Ok(None);
    }
    let mut cleaned = filter.clone();
    cleaned.predicates.remove(cast_pos);
    let from_zone = match cleaned.zones.as_slice() {
        [] => None,
        [only] => {
            let z = *only;
            cleaned.zones.clear();
            Some(lower_source_zone_filter(z)?)
        }
        _ => return Ok(None),
    };
    let is_other = cleaned.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
    if subtract_triggering {
        cleaned.flags = v2::FilterFlags(cleaned.flags.0 & !v2::FilterFlags::EXCLUDE_SELF.0);
    }
    let is_unrestricted_spell = cleaned.all_types.is_empty()
        && cleaned.any_types.is_empty()
        && cleaned.forbidden_types.is_empty()
        && cleaned.required_supertypes.is_empty()
        && cleaned.forbidden_supertypes.is_empty()
        && cleaned.subtypes.is_empty()
        && cleaned.forbidden_subtypes.is_empty()
        && cleaned.any_colors.is_empty()
        && cleaned.forbidden_colors.is_empty()
        && cleaned.color_arity.is_none()
        && cleaned.required_keywords.is_empty()
        && cleaned.forbidden_keywords.is_empty()
        && cleaned.stat_bounds.is_empty()
        && cleaned.predicates.is_empty()
        && from_zone.is_none();
    if is_unrestricted_spell && player == v2::PlayerRef::You {
        if is_other || subtract_triggering {
            return Ok(Some(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OtherSpellsCastThisTurn,
            )));
        }
        return Ok(Some(EngineValueExpr::PlayerStat(
            PlayerStatExpr::ControllerSpellsCastThisTurn,
        )));
    }
    cleaned.controller = None;
    let players = lower_world_affected_players(player, ctx)?;
    let obj_filter = lower_object_filter(&cleaned, ctx)?;
    if subtract_triggering && ctx.in_trigger && ctx.trigger_is_spell_cast {
        return Ok(Some(EngineValueExpr::PlayerStat(
            PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn {
                players,
                filter: Box::new(obj_filter),
                from_zone,
            },
        )));
    }
    let count_expr = EngineValueExpr::PlayerStat(PlayerStatExpr::SpellsCastMatchingThisTurn {
        players,
        filter: Box::new(obj_filter),
        from_zone,
    });
    if subtract_triggering {
        Ok(Some(EngineValueExpr::conditional(
            count_expr.clone(),
            Comparison::Greater,
            EngineValueExpr::literal(0),
            EngineValueExpr::Sub(Box::new(count_expr), Box::new(EngineValueExpr::literal(1))),
            EngineValueExpr::literal(0),
        )))
    } else {
        Ok(Some(count_expr))
    }
}

fn lower_count_expr(
    raw_filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let mut stripped_chooser =
        simplify_any_of_predicates(&strip_of_chosen_player_for_count(raw_filter));
    if !ctx.has_object_target
        && ctx.in_trigger
        && ctx.trigger_is_spell_cast
        && ctx.last_moved_binding.is_none()
    {
        normalize_trigger_spell_shares_ref(&mut stripped_chooser);
    }
    let filter = &stripped_chooser;
    if filter
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::CausedGuessOrPileThisTurn))
        && filter.predicates.len() == 1
        && filter.zones.is_empty()
        && filter.controller.is_none()
        && filter.owner.is_none()
    {
        return Ok(EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
            TurnEventMetric::SpellsOrAbilitiesCausedGuessOrPile,
            AffectedPlayers::One(ResolvingPlayer::Controller),
            TurnEventAggregate::Sum,
        ))));
    }
    let sticker_on_self_spec = match filter.predicates.as_slice() {
        [
            v2::FilterPredicate::WithSticker {
                kind: v2::StickerKind::Name,
                min_letters,
                max_letters,
                starts_with_chosen_letter: true,
                max_ticket_cost: None,
            },
        ] => Some((*min_letters, *max_letters, true)),
        [
            v2::FilterPredicate::TargetsSubject(subj),
            v2::FilterPredicate::WithSticker {
                kind: v2::StickerKind::Name,
                min_letters,
                max_letters,
                starts_with_chosen_letter,
                max_ticket_cost: None,
            },
        ] if matches!(
            subj.as_ref(),
            v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
        ) =>
        {
            Some((*min_letters, *max_letters, *starts_with_chosen_letter))
        }
        _ => None,
    };
    if let Some((min_letters, max_letters, starts_with_chosen_letter)) = sticker_on_self_spec
        && filter.zones.is_empty()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.all_types.is_empty()
        && filter.any_types.is_empty()
        && filter.subtypes.is_empty()
    {
        let starts_with_letter_binding = if starts_with_chosen_letter {
            let Some(letter_binding) = ctx.bindings.last_chosen_letter else {
                return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
            };
            Some(letter_binding)
        } else {
            None
        };
        return Ok(EngineValueExpr::QueryAggregate {
            query: Box::new(ObjectQuery::Source),
            op: spellwake_engine::program::QueryAggregateOp::StickerMetadata(
                spellwake_engine::program::StickerMetadataQuery::NameStickerCount {
                    min_letters,
                    max_letters,
                    starts_with_letter_binding,
                },
            ),
        });
    }
    if filter
        .predicates
        .iter()
        .any(is_distinct_mana_value_predicate)
    {
        return lower_distinct_mana_values_count(filter, ctx);
    }
    if let Some(drawn_expr) = try_lower_drawn_this_turn_count(filter, ctx)? {
        return Ok(drawn_expr);
    }
    if let Some(cast_expr) = try_lower_spells_cast_this_turn_count(filter, ctx)? {
        return Ok(cast_expr);
    }
    if filter.zones.len() == 1
        && let Some(arrivals) = try_lower_graveyard_arrivals_count(filter, filter.zones[0], ctx)?
    {
        return Ok(arrivals);
    }
    if let Some(died_count) = try_lower_died_this_turn_count(filter, None, ctx)? {
        return Ok(died_count);
    }
    if filter.zones.len() == 1
        && filter.zones[0].zone == v2::ZoneKind::Hand
        && filter.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
            )
        })
    {
        return Ok(EngineValueExpr::BoundInt(
            spellwake_engine::toolbox::BindingId::LAST_SEARCH_MOVED_FROM_HAND,
        ));
    }
    if let Some(hand_slot) = ctx.last_put_into_hand_binding
        && filter.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::PutIntoHandThisWay {
                    actor: None | Some(v2::PlayerRef::You)
                }
            )
        })
        && (filter.zones.is_empty()
            || (filter.zones.len() == 1
                && filter.zones[0].zone == v2::ZoneKind::Hand
                && matches!(
                    filter.zones[0].owner,
                    v2::ZoneOwner::Default | v2::ZoneOwner::You
                )))
    {
        let mut cleaned = filter.clone();
        cleaned.zones.clear();
        cleaned.predicates.retain(|p| {
            !matches!(
                p,
                v2::FilterPredicate::PutIntoHandThisWay {
                    actor: None | Some(v2::PlayerRef::You)
                }
            )
        });
        let ef = if cleaned.is_empty() {
            EngineObjectFilter::any()
        } else {
            lower_object_filter(&cleaned, ctx)?
        };
        return Ok(EngineValueExpr::Count {
            zone: ValueZone::Bound(hand_slot),
            filter: Box::new(ef),
            controller_scope: None,
        });
    }
    let (mut stripped_prior, prior_match) = split_prior_set_predicate(filter);
    if let Some(prior) = prior_match
        && stripped_prior.zones.is_empty()
    {
        if stripped_prior
            .flags
            .contains(v2::FilterFlags::DIFFERENT_NAMES)
        {
            stripped_prior.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
            let base_query = if prior.affected_is_not_chosen {
                let Some(slot) = ctx.last_unchosen_binding else {
                    return Err(LoweringError::Unsupported("v2:value:prior-chosen-count"));
                };
                ObjectQuery::Bound(slot)
            } else if let Some(slot) = ctx.last_moved_binding {
                ObjectQuery::Bound(slot)
            } else {
                ObjectQuery::Revealed
            };
            let is_plain_card = stripped_prior.all_types.is_empty()
                && stripped_prior.any_types.is_empty()
                && stripped_prior.forbidden_types.is_empty()
                && stripped_prior.subtypes.is_empty()
                && stripped_prior.predicates.is_empty()
                && stripped_prior.flags.is_empty()
                && stripped_prior.controller.is_none();
            let query = if stripped_prior.is_empty() || (stripped_prior.any_card && is_plain_card) {
                base_query
            } else {
                let ef = lower_object_filter(&stripped_prior, ctx)?;
                ObjectQuery::Filtered {
                    source: Box::new(base_query),
                    filter: Box::new(ef),
                }
            };
            return Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(query),
                op: spellwake_engine::program::QueryAggregateOp::DistinctNames,
            });
        }
        let ef = if stripped_prior.is_empty() {
            EngineObjectFilter::any()
        } else {
            lower_object_filter(&stripped_prior, ctx)?
        };
        if prior.affected_is_not_chosen {
            if let Some(slot) = ctx.last_unchosen_binding {
                return Ok(EngineValueExpr::Count {
                    zone: ValueZone::Bound(slot),
                    filter: Box::new(ef),
                    controller_scope: None,
                });
            }
            return Err(LoweringError::Unsupported("v2:value:prior-chosen-count"));
        }
        if let Some(slot) = ctx.last_moved_binding {
            return Ok(EngineValueExpr::Count {
                zone: ValueZone::Bound(slot),
                filter: Box::new(ef),
                controller_scope: None,
            });
        }
        if (prior.had_among || prior.affected_is_chosen) && ctx.has_object_target {
            let query = if ef == EngineObjectFilter::any() {
                ObjectQuery::Targets
            } else {
                ObjectQuery::Filtered {
                    source: Box::new(ObjectQuery::Targets),
                    filter: Box::new(ef),
                }
            };
            return Ok(EngineValueExpr::QueryCount(Box::new(query)));
        }
        if prior.had_among && ctx.in_trigger {
            return Ok(EngineValueExpr::Count {
                zone: ValueZone::TriggerSubjects,
                filter: Box::new(ef),
                controller_scope: None,
            });
        }
        if prior.had_affected {
            if ctx.last_exiled_cost
                && ctx.last_moved_binding.is_none()
                && ef == EngineObjectFilter::any()
                && filter.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::ExiledThisWay
                        )
                    )
                })
            {
                return Ok(EngineValueExpr::EventValue(EventValueKind::ChosenX));
            }
            let is_trigger_event_prior = ctx.in_trigger
                && ctx.last_moved_binding.is_none()
                && filter.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::DiscardedThisWay
                                | v2::PriorActionKind::MilledThisWay
                                | v2::PriorActionKind::DrawnThisWay
                                | v2::PriorActionKind::ExiledThisWay
                                | v2::PriorActionKind::ReturnedThisWay
                                | v2::PriorActionKind::RevealedThisWay
                                | v2::PriorActionKind::PutIntoHandThisWay
                        )
                    )
                });
            if is_trigger_event_prior {
                if ef == EngineObjectFilter::any() {
                    return Ok(EngineValueExpr::EventValue(
                        EventValueKind::TriggerEventCount,
                    ));
                }
                return Ok(EngineValueExpr::Count {
                    zone: ValueZone::TriggerSubjects,
                    filter: Box::new(ef),
                    controller_scope: None,
                });
            }
            return Ok(EngineValueExpr::LastActionMatchingCount(Box::new(ef)));
        }
        return Err(LoweringError::Unsupported(
            "v2:filter:pred:among-prior-cards",
        ));
    }

    // Check if the count specifically filters objects affected by another prior action kind.
    let has_prior_action = filter
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::AffectedByPriorAction(_)));
    if has_prior_action && filter.zones.is_empty() {
        let mut stripped = filter.clone();
        stripped
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::AffectedByPriorAction(_)));
        if ctx.in_trigger
            && ctx.trigger_is_spell_cast
            && ctx.last_moved_binding.is_none()
            && filter.any_spell
            && filter.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::CastThisWay)
                )
            })
        {
            return Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn {
                    players: spellwake_engine::program::AffectedPlayers::EachPlayer,
                    filter: Box::new(lower_object_filter(&stripped, ctx)?),
                    from_zone: None,
                },
            ));
        }
        if stripped.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
            stripped.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
            let base_query = ctx
                .last_moved_binding
                .map(ObjectQuery::Bound)
                .unwrap_or(ObjectQuery::Revealed);
            let is_plain_card = stripped.all_types.is_empty()
                && stripped.any_types.is_empty()
                && stripped.forbidden_types.is_empty()
                && stripped.subtypes.is_empty()
                && stripped.predicates.is_empty()
                && stripped.flags.is_empty()
                && stripped.controller.is_none();
            let query = if stripped.is_empty() || (stripped.any_card && is_plain_card) {
                base_query
            } else {
                let obj = lower_object_filter(&stripped, ctx)?;
                ObjectQuery::Filtered {
                    source: Box::new(base_query),
                    filter: Box::new(obj),
                }
            };
            return Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(query),
                op: spellwake_engine::program::QueryAggregateOp::DistinctNames,
            });
        }
        let obj = if stripped.is_empty() {
            EngineObjectFilter::any()
        } else {
            lower_object_filter(&stripped, ctx)?
        };
        if ctx.last_exiled_cost
            && ctx.last_moved_binding.is_none()
            && obj == EngineObjectFilter::any()
            && filter.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
                )
            })
        {
            return Ok(EngineValueExpr::EventValue(EventValueKind::ChosenX));
        }
        let is_trigger_event_prior = ctx.in_trigger
            && ctx.last_moved_binding.is_none()
            && filter.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AffectedByPriorAction(
                        v2::PriorActionKind::DiscardedThisWay
                            | v2::PriorActionKind::MilledThisWay
                            | v2::PriorActionKind::DrawnThisWay
                            | v2::PriorActionKind::ExiledThisWay
                            | v2::PriorActionKind::ReturnedThisWay
                            | v2::PriorActionKind::RevealedThisWay
                            | v2::PriorActionKind::PutIntoHandThisWay
                    )
                )
            });
        if is_trigger_event_prior {
            if obj == EngineObjectFilter::any() {
                return Ok(EngineValueExpr::EventValue(
                    EventValueKind::TriggerEventCount,
                ));
            }
            return Ok(EngineValueExpr::Count {
                zone: ValueZone::TriggerSubjects,
                filter: Box::new(obj),
                controller_scope: None,
            });
        }
        return Ok(EngineValueExpr::LastActionMatchingCount(Box::new(obj)));
    }

    if filter.zones.is_empty() {
        let single_ctrl_rp = match filter.controller {
            Some(ast::ControllerRelation::You) => Some(ResolvingPlayer::Controller),
            Some(
                ast::ControllerRelation::TargetPlayer | ast::ControllerRelation::TargetOpponent,
            ) => Some(ResolvingPlayer::TargetPlayer),
            Some(ast::ControllerRelation::DefendingPlayer) => {
                Some(ResolvingPlayer::DefendingPlayer)
            }
            Some(ast::ControllerRelation::ActivePlayer) => Some(ResolvingPlayer::ActivePlayer),
            Some(ast::ControllerRelation::ThatPlayer) => {
                lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx).ok()
            }
            _ => None,
        };
        if let Some(rp) = single_ctrl_rp {
            if filter.flags == v2::FilterFlags::DIFFERENT_POWERS
                && is_plain_creature_filter_ignoring_flags(filter)
            {
                return Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::ControlledDistinctCreaturePowers(rp),
                ));
            }
            if filter.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
                let mut cleaned = filter.clone();
                cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
                cleaned.controller = None;
                let obj = lower_object_filter(&cleaned, ctx)?;
                return Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::ControlledDistinctNames {
                        player: rp,
                        filter: Box::new(obj),
                    },
                ));
            }
        } else if filter.flags.contains(v2::FilterFlags::DIFFERENT_NAMES)
            && filter.controller.is_none()
            && let [v2::FilterPredicate::AnyOf(branches)] = filter.predicates.as_slice()
            && !branches.is_empty()
            && branches
                .iter()
                .all(|b| b.controller == Some(ast::ControllerRelation::You))
        {
            let mut cleaned = filter.clone();
            cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
            if let [v2::FilterPredicate::AnyOf(mut_branches)] = cleaned.predicates.as_mut_slice() {
                for b in mut_branches.iter_mut() {
                    b.controller = None;
                }
            }
            let obj = lower_object_filter(&cleaned, ctx)?;
            return Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::ControlledDistinctNames {
                    player: ResolvingPlayer::Controller,
                    filter: Box::new(obj),
                },
            ));
        }
        if matches!(
            filter.controller,
            Some(ast::ControllerRelation::TargetOpponent | ast::ControllerRelation::TargetPlayer)
        ) {
            let mut cleaned = filter.clone();
            cleaned.controller = None;
            let obj = lower_object_filter(&cleaned, ctx)?;
            return Ok(EngineValueExpr::Count {
                zone: ValueZone::Battlefield,
                filter: Box::new(obj),
                controller_scope: Some(ResolvingPlayer::TargetPlayer),
            });
        }
        if filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
            let mut cleaned = filter.clone();
            cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
            let obj = lower_object_filter(&cleaned, ctx)?;
            return Ok(EngineValueExpr::Count {
                zone: ValueZone::LinkedExile,
                filter: Box::new(obj),
                controller_scope: None,
            });
        }
        let obj = lower_object_filter(filter, ctx)?;
        return Ok(EngineValueExpr::Count {
            zone: ValueZone::Battlefield,
            filter: Box::new(obj),
            controller_scope: None,
        });
    }

    // Build one `Count` per listed zone and sum multi-zone counts cleanly via `Add`.
    let mut sum_expr: Option<EngineValueExpr> = None;
    for &zone in &filter.zones {
        let mut cleaned = filter.clone();
        cleaned.zones.clear();

        let (vz, controller_scope) = if zone.zone == v2::ZoneKind::Exile
            && cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
        {
            cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
            (ValueZone::LinkedExile, None)
        } else if zone.zone == v2::ZoneKind::Battlefield {
            let scope = match zone.owner {
                v2::ZoneOwner::Default
                | v2::ZoneOwner::Any
                | v2::ZoneOwner::SinglePlayer
                | v2::ZoneOwner::All
                | v2::ZoneOwner::EachPlayer => None,
                v2::ZoneOwner::You => Some(ResolvingPlayer::Controller),
                v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                    Some(ResolvingPlayer::TargetPlayer)
                }
                v2::ZoneOwner::DefendingPlayer => Some(ResolvingPlayer::DefendingPlayer),
                v2::ZoneOwner::ThatPlayer => Some(lower_world_resolving_player(
                    v2::PlayerRef::ThatPlayer,
                    ctx,
                )?),
                v2::ZoneOwner::Opponent
                | v2::ZoneOwner::Opponents
                | v2::ZoneOwner::SingleOpponent => {
                    if let Some(existing) = cleaned.controller
                        && !matches!(
                            existing,
                            ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents
                        )
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:value:conflicting-count-controller",
                        ));
                    }
                    cleaned.controller = Some(ast::ControllerRelation::Opponent);
                    None
                }
                v2::ZoneOwner::EnchantedPlayer => Some(ResolvingPlayer::EnchantedPlayer),
                v2::ZoneOwner::ItsOwner
                | v2::ZoneOwner::TheirOwners
                | v2::ZoneOwner::ThatCreatureOwner => {
                    Some(lower_world_resolving_player(v2::PlayerRef::ItsOwner, ctx)?)
                }
                v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers => Some(
                    lower_world_resolving_player(v2::PlayerRef::ItsController, ctx)?,
                ),
                v2::ZoneOwner::ChallengeDeck(_) => Some(ResolvingPlayer::ChallengeDeck),
                v2::ZoneOwner::ThoseOpponents
                | v2::ZoneOwner::ThosePlayers
                | v2::ZoneOwner::TargetPlayers(_)
                | v2::ZoneOwner::TargetOpponents(_)
                | v2::ZoneOwner::UpToOneTargetOpponent
                | v2::ZoneOwner::PlayerToRight
                | v2::ZoneOwner::PlayerToLeft
                | v2::ZoneOwner::SelfOwnersOpponent
                | v2::ZoneOwner::HandContainingSelf => {
                    return Err(LoweringError::Unsupported("v2:stage4c:zone-owner"));
                }
            };
            (ValueZone::Battlefield, scope)
        } else {
            (lower_value_zone(zone, ctx)?, None)
        };

        let obj = lower_object_filter(&cleaned, ctx)?;
        let term = EngineValueExpr::Count {
            zone: vz,
            filter: Box::new(obj),
            controller_scope,
        };
        sum_expr = Some(match sum_expr {
            None => term,
            Some(prev) => EngineValueExpr::Add(Box::new(prev), Box::new(term)),
        });
    }

    sum_expr.ok_or(LoweringError::Unsupported("v2:value:empty-count-zones"))
}

fn lower_counter_count_expr(
    subject: &v2::SubjectRef,
    kind: &v2::CounterKind,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let engine_kind = match kind {
        v2::CounterKind::Any => None,
        other => Some(lower_counter_kind(other)?),
    };
    let subj_ref = match subject {
        v2::SubjectRef::SelfObject => CounterSubjectRef::AbilitySource,
        v2::SubjectRef::GrantingSource => CounterSubjectRef::GrantingSource,
        v2::SubjectRef::TargetObject { .. } if ctx.has_object_target => {
            CounterSubjectRef::TargetObject
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent,
        ) => CounterSubjectRef::AttachedHost,
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => CounterSubjectRef::TargetObject,
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource) => CounterSubjectRef::AbilitySource,
        v2::SubjectRef::Anaphora(
            anaph @ (v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatObject),
        ) => {
            if ctx.has_object_target {
                CounterSubjectRef::TargetObject
            } else if ctx.attached_host_antecedent {
                CounterSubjectRef::AttachedHost
            } else if ctx.in_trigger
                && ctx.last_antecedent_is_source
                && matches!(anaph, v2::AnaphoraRef::It)
            {
                CounterSubjectRef::AbilitySource
            } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                CounterSubjectRef::TriggerSubject
            } else if ctx.in_trigger {
                if matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatLand
                        | v2::AnaphoraRef::ThatObject
                ) && (ctx.last_antecedent_is_source || ctx.self_antecedent)
                {
                    CounterSubjectRef::AbilitySource
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:value:unbound-trigger-counter-subject",
                    ));
                }
            } else {
                CounterSubjectRef::AbilitySource
            }
        }
        v2::SubjectRef::Player(player) => {
            return lower_player_counter_subject_expr(*player, engine_kind, ctx);
        }
        v2::SubjectRef::TargetPlayer { .. } => {
            return match engine_kind {
                Some(concrete) => Ok(EngineValueExpr::CounterCount {
                    subject: CounterSubjectRef::PlayerCounter(
                        ResolvingPlayer::TargetPlayer,
                        concrete,
                    ),
                    kind: Some(concrete),
                }),
                None => Ok(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::PlayerCounterTotal {
                        players: spellwake_engine::program::AffectedPlayers::One(
                            ResolvingPlayer::TargetPlayer,
                        ),
                        kind: None,
                    },
                )),
            };
        }
        v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) => {
            if flt
                .zones
                .iter()
                .any(|z| z.zone != v2::ZoneKind::Battlefield)
            {
                return Err(LoweringError::Unsupported("v2:value:counter-count-subject"));
            }
            let ef = lower_object_filter(flt, ctx)?;
            return Ok(EngineValueExpr::PlayerStat(
                PlayerStatExpr::FilteredCounterTotal {
                    filter: Box::new(ef),
                    kind: engine_kind,
                },
            ));
        }
        _ => {
            return Err(LoweringError::Unsupported("v2:value:counter-count-subject"));
        }
    };
    Ok(EngineValueExpr::CounterCount {
        subject: subj_ref,
        kind: engine_kind,
    })
}

fn lower_player_counter_count_expr(
    player: v2::PlayerRef,
    kind: &v2::CounterKind,
    ctx: &LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let engine_kind = if matches!(kind, v2::CounterKind::Any) {
        None
    } else {
        Some(lower_counter_kind(kind)?)
    };
    lower_player_counter_subject_expr(player, engine_kind, ctx)
}

fn lower_player_counter_subject_expr(
    player: v2::PlayerRef,
    engine_kind: Option<spellwake_engine::effects::CounterKind>,
    ctx: &LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    if engine_kind.is_none()
        || (!ctx.in_loop_player
            && matches!(
                player,
                v2::PlayerRef::EachOpponent
                    | v2::PlayerRef::EachPlayer
                    | v2::PlayerRef::EachOtherPlayer
            ))
    {
        let players = if ctx.in_loop_player && player == v2::PlayerRef::ThatPlayer {
            spellwake_engine::program::AffectedPlayers::One(ResolvingPlayer::LoopPlayer)
        } else {
            lower_world_affected_players(player, ctx)?
        };
        return Ok(EngineValueExpr::PlayerStat(
            PlayerStatExpr::PlayerCounterTotal {
                players,
                kind: engine_kind,
            },
        ));
    }
    let concrete = engine_kind.expect("handled None above");
    let subject = if player == v2::PlayerRef::You {
        match concrete {
            spellwake_engine::effects::CounterKind::Energy => CounterSubjectRef::ControllerEnergy,
            spellwake_engine::effects::CounterKind::Experience => {
                CounterSubjectRef::ControllerExperience
            }
            spellwake_engine::effects::CounterKind::Poison => CounterSubjectRef::ControllerPoison,
            other => CounterSubjectRef::PlayerCounter(ResolvingPlayer::Controller, other),
        }
    } else {
        let rp = lower_world_resolving_player(player, ctx)?;
        CounterSubjectRef::PlayerCounter(rp, concrete)
    };
    Ok(EngineValueExpr::CounterCount {
        subject,
        kind: Some(concrete),
    })
}

#[derive(Debug, Clone, Copy)]
struct PriorSetMatch {
    had_among: bool,
    had_affected: bool,
    affected_is_chosen: bool,
    affected_is_not_chosen: bool,
}

fn is_prior_set_action(kind: v2::PriorActionKind) -> bool {
    matches!(
        kind,
        v2::PriorActionKind::ExiledThisWay
            | v2::PriorActionKind::SacrificedThisWay
            | v2::PriorActionKind::DestroyedThisWay
            | v2::PriorActionKind::DiscardedThisWay
            | v2::PriorActionKind::RevealedThisWay
            | v2::PriorActionKind::MilledThisWay
            | v2::PriorActionKind::DrawnThisWay
            | v2::PriorActionKind::ReturnedThisWay
            | v2::PriorActionKind::CreatedThisWay
            | v2::PriorActionKind::ChosenThisWay
            | v2::PriorActionKind::NotChosenThisWay
            | v2::PriorActionKind::TappedThisWay
            | v2::PriorActionKind::SearchedThisWay
    )
}

fn split_prior_set_predicate(
    filter: &v2::ObjectFilter,
) -> (v2::ObjectFilter, Option<PriorSetMatch>) {
    let mut had_among = false;
    let mut had_affected = false;
    let mut affected_is_chosen = false;
    let mut affected_is_not_chosen = false;
    for pred in &filter.predicates {
        match pred {
            v2::FilterPredicate::AmongPriorCards => had_among = true,
            v2::FilterPredicate::AffectedByPriorAction(kind) if is_prior_set_action(*kind) => {
                had_affected = true;
                if *kind == v2::PriorActionKind::ChosenThisWay {
                    affected_is_chosen = true;
                }
                if *kind == v2::PriorActionKind::NotChosenThisWay {
                    affected_is_not_chosen = true;
                }
            }
            _ => {}
        }
    }
    if !had_among && !had_affected {
        return (filter.clone(), None);
    }
    let mut cleaned = filter.clone();
    cleaned.predicates.retain(|p| {
        !matches!(p, v2::FilterPredicate::AmongPriorCards)
            && !matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(kind) if is_prior_set_action(*kind)
            )
    });
    (
        cleaned,
        Some(PriorSetMatch {
            had_among,
            had_affected,
            affected_is_chosen,
            affected_is_not_chosen,
        }),
    )
}

fn try_lower_prior_set_aggregate(
    filter: &v2::ObjectFilter,
    stat_kind: ObjectStatKind,
    agg_op: StatAggregate,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EngineValueExpr>> {
    let (stripped, prior_match) = split_prior_set_predicate(filter);
    let Some(prior) = prior_match else {
        return Ok(None);
    };
    if !stripped.zones.is_empty() {
        return Ok(None);
    }
    let ef = if stripped.is_empty() {
        EngineObjectFilter::any()
    } else {
        lower_object_filter(&stripped, ctx)?
    };
    if prior.affected_is_not_chosen {
        if let Some(slot) = ctx.last_unchosen_binding {
            return Ok(Some(EngineValueExpr::zone_aggregate(
                ValueZone::Bound(slot),
                ef,
                stat_kind,
                agg_op,
            )));
        }
        return Err(LoweringError::Unsupported("v2:value:prior-chosen-count"));
    }
    if let Some(slot) = ctx.last_moved_binding {
        return Ok(Some(EngineValueExpr::zone_aggregate(
            ValueZone::Bound(slot),
            ef,
            stat_kind,
            agg_op,
        )));
    }
    if (prior.had_among || prior.affected_is_chosen) && ctx.has_object_target {
        let query = if ef == EngineObjectFilter::any() {
            ObjectQuery::Targets
        } else {
            ObjectQuery::Filtered {
                source: Box::new(ObjectQuery::Targets),
                filter: Box::new(ef),
            }
        };
        return Ok(Some(EngineValueExpr::QueryAggregate {
            query: Box::new(query),
            op: spellwake_engine::program::QueryAggregateOp::Stat {
                stat: stat_kind,
                op: agg_op,
            },
        }));
    }
    if prior.had_among && ctx.in_trigger {
        return Ok(Some(EngineValueExpr::zone_aggregate(
            ValueZone::TriggerSubjects,
            ef,
            stat_kind,
            agg_op,
        )));
    }
    if prior.had_affected
        || (prior.had_among
            && !ctx.in_trigger
            && !ctx.is_spell_body
            && ctx.last_zone_put.is_none()
            && ctx.link_exiles_to_source)
    {
        let zone = if !ctx.in_trigger
            && !ctx.is_spell_body
            && ctx.last_zone_put.is_none()
            && ctx.link_exiles_to_source
        {
            ValueZone::LinkedExile
        } else {
            ValueZone::LastMoved
        };
        return Ok(Some(EngineValueExpr::zone_aggregate(
            zone, ef, stat_kind, agg_op,
        )));
    }
    Err(LoweringError::Unsupported(
        "v2:filter:pred:among-prior-cards",
    ))
}

fn lower_aggregate_stat_expr(
    op: v2::AggregateOp,
    stat: ast::StatKind,
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let agg_op = match op {
        v2::AggregateOp::Sum => StatAggregate::Sum,
        v2::AggregateOp::Max => StatAggregate::Max,
        v2::AggregateOp::Min => StatAggregate::Min,
    };
    let stat_kind = lower_stat_kind(stat);
    let simplified = simplify_any_of_predicates(filter);
    let filter = &simplified;
    if let Some(agg) = try_lower_prior_set_aggregate(filter, stat_kind, agg_op, ctx)? {
        return Ok(agg);
    }
    if filter
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::TargetOfSpell))
    {
        let mut stripped = filter.clone();
        stripped
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::TargetOfSpell));
        let target_query = if stripped.any_permanent
            && stripped.all_types.is_empty()
            && stripped.any_types.is_empty()
            && stripped.forbidden_types.is_empty()
            && stripped.subtypes.is_empty()
            && stripped.predicates.is_empty()
            && stripped.controller.is_none()
        {
            ObjectQuery::Targets
        } else {
            let ef = lower_object_filter(&stripped, ctx)?;
            ObjectQuery::filtered(ObjectQuery::Targets, ef)
        };
        return Ok(EngineValueExpr::QueryAggregate {
            query: Box::new(target_query),
            op: spellwake_engine::program::QueryAggregateOp::Stat {
                stat: stat_kind,
                op: agg_op,
            },
        });
    }
    let obj_filter = lower_object_filter(filter, ctx)?;

    if filter.zones.is_empty()
        || (filter.zones.len() == 1
            && filter.zones[0].zone == v2::ZoneKind::Battlefield
            && matches!(
                filter.zones[0].owner,
                v2::ZoneOwner::Default
                    | v2::ZoneOwner::Any
                    | v2::ZoneOwner::All
                    | v2::ZoneOwner::EachPlayer
            ))
    {
        return Ok(EngineValueExpr::Aggregate {
            filter: Box::new(obj_filter),
            stat: stat_kind,
            op: agg_op,
        });
    }

    if filter.zones.len() == 1 {
        let qz = lower_world_query_zone(filter.zones[0], ctx)?;
        return Ok(EngineValueExpr::QueryAggregate {
            query: Box::new(ObjectQuery::zone(qz, obj_filter)),
            op: spellwake_engine::program::QueryAggregateOp::Stat {
                stat: stat_kind,
                op: agg_op,
            },
        });
    }

    let mut parts = Vec::with_capacity(filter.zones.len());
    for &z in &filter.zones {
        let qz = lower_world_query_zone(z, ctx)?;
        parts.push(ObjectQuery::zone(qz, obj_filter));
    }
    Ok(EngineValueExpr::QueryAggregate {
        query: Box::new(ObjectQuery::Union(parts)),
        op: spellwake_engine::program::QueryAggregateOp::Stat {
            stat: stat_kind,
            op: agg_op,
        },
    })
}

fn lower_single_object_color_count(
    subject: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let is_general_anaphora = matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatCard
                | v2::AnaphoraRef::ThatToken
                | v2::AnaphoraRef::ThatLand
                | v2::AnaphoraRef::ThatObject
        )
    );
    if let Some(binding) = ctx.in_loop_object
        && is_general_anaphora
    {
        return Ok(EngineValueExpr::BoundStat {
            binding,
            stat: ObjectStatKind::ColorCount,
            op: StatAggregate::Sum,
        });
    }
    if matches!(
        subject,
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SacrificedObject)
    ) {
        if let Some(binding) = ctx.last_moved_binding {
            return Ok(EngineValueExpr::BoundStat {
                binding,
                stat: ObjectStatKind::ColorCount,
                op: StatAggregate::Sum,
            });
        }
        return Ok(EngineValueExpr::ObjectStat {
            subject: ValueObjectRef::SacrificedPermanent,
            stat: ObjectStatKind::ColorCount,
        });
    }
    if let Some(binding) = ctx.last_moved_binding
        && (matches!(
            subject,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::ExiledObject
                    | v2::AnaphoraRef::TheExiledCard
                    | v2::AnaphoraRef::DiscardedObject
            )
        ) || (!ctx.in_trigger
            && !ctx.has_object_target
            && !ctx.attached_host_antecedent
            && !ctx.self_antecedent
            && is_general_anaphora))
    {
        return Ok(EngineValueExpr::BoundStat {
            binding,
            stat: ObjectStatKind::ColorCount,
            op: StatAggregate::Sum,
        });
    }
    // Fail closed for static group-scaled anaphora ("Each other multicolored creature you
    // control gets +1/+1 for each of its colors") so it never aliases `AbilitySource`.
    if is_general_anaphora
        && !ctx.has_object_target
        && !ctx.has_spell_target
        && !ctx.last_amassed_army
        && ctx.last_moved_binding.is_none()
        && !ctx.attached_host_antecedent
        && !ctx.in_trigger
        && !ctx.self_antecedent
    {
        return Err(LoweringError::Unsupported("v2:value:color-count-subject"));
    }
    let subj = lower_value_object_ref(subject, ctx)
        .map_err(|_| LoweringError::Unsupported("v2:value:color-count-subject"))?;
    Ok(EngineValueExpr::ObjectStat {
        subject: subj,
        stat: ObjectStatKind::ColorCount,
    })
}

fn try_lower_drawn_this_turn_count(
    filter: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Option<EngineValueExpr>> {
    if !matches!(
        filter.predicates.as_slice(),
        [v2::FilterPredicate::DrawnThisTurn]
    ) {
        return Ok(None);
    }
    let plain_cards = filter.zones.is_empty()
        && filter.all_types.is_empty()
        && filter.any_types.is_empty()
        && filter.forbidden_types.is_empty()
        && filter.required_supertypes.is_empty()
        && filter.forbidden_supertypes.is_empty()
        && filter.subtypes.is_empty()
        && filter.forbidden_subtypes.is_empty()
        && filter.any_colors.is_empty()
        && filter.forbidden_colors.is_empty()
        && filter.color_arity.is_none()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_none()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty()
        && filter.flags.is_empty()
        && !filter.any_permanent
        && !filter.any_spell
        && !filter.is_ability;
    if !plain_cards {
        return Ok(None);
    }
    if let (Some(c), Some(o)) = (filter.controller, filter.owner)
        && c != o
    {
        return Ok(None);
    }
    let stat = match filter.controller.or(filter.owner) {
        None => {
            if ctx.in_loop_player {
                PlayerStatExpr::PlayerCardsDrawnThisTurn(ResolvingPlayer::LoopPlayer)
            } else {
                PlayerStatExpr::CardsDrawnThisTurn
            }
        }
        Some(ast::ControllerRelation::You | ast::ControllerRelation::OwnerYou) => {
            PlayerStatExpr::CardsDrawnThisTurn
        }
        Some(
            ast::ControllerRelation::Opponent
            | ast::ControllerRelation::Opponents
            | ast::ControllerRelation::OwnerOpponent,
        ) => PlayerStatExpr::OpponentsCardsDrawnThisTurn,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer) => {
            let rp = lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)?;
            PlayerStatExpr::PlayerCardsDrawnThisTurn(rp)
        }
        Some(ast::ControllerRelation::TargetPlayer | ast::ControllerRelation::TargetOpponent) => {
            PlayerStatExpr::PlayerCardsDrawnThisTurn(ResolvingPlayer::TargetPlayer)
        }
        Some(ast::ControllerRelation::DefendingPlayer) => {
            PlayerStatExpr::PlayerCardsDrawnThisTurn(ResolvingPlayer::DefendingPlayer)
        }
        Some(ast::ControllerRelation::ActivePlayer) => {
            PlayerStatExpr::PlayerCardsDrawnThisTurn(ResolvingPlayer::ActivePlayer)
        }
        Some(_) => return Ok(None),
    };
    Ok(Some(EngineValueExpr::PlayerStat(stat)))
}

fn lower_player_stat_expr(
    player: v2::PlayerRef,
    stat: ast::PlayerStatKind,
    ctx: &LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    if stat == ast::PlayerStatKind::CardsInHand
        && player == v2::PlayerRef::OpponentWithMostCardsInHand
    {
        return Ok(EngineValueExpr::OpponentMaxCount {
            zone: ValueZone::Hand(ResolvingPlayer::Controller),
            filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
        });
    }
    if stat == ast::PlayerStatKind::LifeTotal {
        match player {
            v2::PlayerRef::OpponentWithMostLife => {
                return Ok(EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxLife));
            }
            v2::PlayerRef::LowestLifePlayer => {
                let you = EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLife);
                let opp = EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMinLife);
                return Ok(EngineValueExpr::conditional(
                    you.clone(),
                    Comparison::LessOrEqual,
                    opp.clone(),
                    you,
                    opp,
                ));
            }
            v2::PlayerRef::HighestLifePlayer => {
                let you = EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLife);
                let opp = EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentMaxLife);
                return Ok(EngineValueExpr::conditional(
                    you.clone(),
                    Comparison::GreaterOrEqual,
                    opp.clone(),
                    you,
                    opp,
                ));
            }
            _ => {}
        }
    }
    let rp = if ctx.attached_host_antecedent
        && !ctx.has_object_target
        && matches!(
            player,
            v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController
        ) {
        ResolvingPlayer::AttachedHostController
    } else {
        lower_world_resolving_player(player, ctx)?
    };
    let expr = match stat {
        ast::PlayerStatKind::LifeTotal => {
            if rp == ResolvingPlayer::Controller {
                PlayerStatExpr::ControllerLife
            } else {
                PlayerStatExpr::PlayerLife(rp)
            }
        }
        ast::PlayerStatKind::CardsInHand => PlayerStatExpr::PlayerHandSize(rp),
        ast::PlayerStatKind::CardsInLibrary => PlayerStatExpr::PlayerLibrarySize(rp),
        ast::PlayerStatKind::CardsInGraveyard => PlayerStatExpr::PlayerGraveyardSize(rp),
    };
    Ok(EngineValueExpr::PlayerStat(expr))
}

fn lower_event_count_this_turn(
    event: v2::TurnEventKind,
    player: Option<v2::PlayerRef>,
    exclude_first: bool,
    ctx: &LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let base = match (event, player) {
        (v2::TurnEventKind::SpellCast, None | Some(v2::PlayerRef::You)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerSpellsCastThisTurn)
        }
        (v2::TurnEventKind::SpellCast, Some(v2::PlayerRef::AnyOpponent)) => {
            EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::SpellsCast {
                    filter: None,
                    from_zone: None,
                },
                AffectedPlayers::EachOpponent,
                TurnEventAggregate::Max,
            )))
        }
        (v2::TurnEventKind::SpellCast, Some(v2::PlayerRef::AnyPlayer)) => {
            EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(
                TurnEventMetric::SpellsCast {
                    filter: None,
                    from_zone: None,
                },
                AffectedPlayers::EachPlayer,
                TurnEventAggregate::Max,
            )))
        }
        (v2::TurnEventKind::SpellCast, Some(p)) => {
            let players = lower_world_affected_players(p, ctx)?;
            EngineValueExpr::PlayerStat(PlayerStatExpr::SpellsCastMatchingThisTurn {
                players,
                filter: Box::new(EngineObjectFilter::any()),
                from_zone: None,
            })
        }
        (v2::TurnEventKind::CardDrawn, None | Some(v2::PlayerRef::You)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::CardsDrawnThisTurn)
        }
        (v2::TurnEventKind::CardDrawn, Some(v2::PlayerRef::EachOpponent)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentsCardsDrawnThisTurn)
        }
        (v2::TurnEventKind::CardDrawn, Some(v2::PlayerRef::EachPlayer)) => EngineValueExpr::Add(
            Box::new(EngineValueExpr::PlayerStat(
                PlayerStatExpr::CardsDrawnThisTurn,
            )),
            Box::new(EngineValueExpr::PlayerStat(
                PlayerStatExpr::OpponentsCardsDrawnThisTurn,
            )),
        ),
        (v2::TurnEventKind::CardDrawn, Some(p)) => {
            let rp = lower_world_resolving_player(p, ctx)?;
            EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerCardsDrawnThisTurn(rp))
        }
        (v2::TurnEventKind::CardDiscarded, None | Some(v2::PlayerRef::You)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerDiscardedThisTurn)
        }
        (v2::TurnEventKind::LifeGained, None | Some(v2::PlayerRef::You)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeGainedThisTurn)
        }
        (v2::TurnEventKind::LifeLost, Some(v2::PlayerRef::You)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerLifeLostThisTurn)
        }
        (v2::TurnEventKind::LifeLost, Some(v2::PlayerRef::EachOpponent)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::OpponentsLifeLostThisTurn)
        }
        (v2::TurnEventKind::LifeLost, None | Some(v2::PlayerRef::EachPlayer)) => {
            EngineValueExpr::Add(
                Box::new(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::ControllerLifeLostThisTurn,
                )),
                Box::new(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::OpponentsLifeLostThisTurn,
                )),
            )
        }
        (
            v2::TurnEventKind::CreatureDied,
            None | Some(v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer),
        ) => EngineValueExpr::PlayerStat(PlayerStatExpr::CreaturesDiedThisTurn),
        (v2::TurnEventKind::CreatureDied, Some(v2::PlayerRef::You)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::ControlledCreatureDiedThisTurn)
        }
        (v2::TurnEventKind::CreatureDied, Some(v2::PlayerRef::EachOpponent)) => {
            EngineValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                filter: Box::new(EngineObjectFilter::creature().opposing()),
                from_battlefield_only: true,
                controller: None,
            })
        }
        (
            v2::TurnEventKind::CreatureDied,
            Some(
                p @ (v2::PlayerRef::ThatPlayer
                | v2::PlayerRef::TargetPlayer
                | v2::PlayerRef::TargetOpponent
                | v2::PlayerRef::DefendingPlayer
                | v2::PlayerRef::EnchantedPlayer),
            ),
        ) => {
            let rp = lower_world_resolving_player(p, ctx)?;
            EngineValueExpr::PlayerStat(PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                filter: Box::new(EngineObjectFilter::creature()),
                from_battlefield_only: true,
                controller: Some(rp),
            })
        }
        (
            ev @ (v2::TurnEventKind::CardDiscarded
            | v2::TurnEventKind::LifeGained
            | v2::TurnEventKind::LifeLost),
            Some(p),
        ) => {
            let (players, aggregate) = match p {
                v2::PlayerRef::AnyOpponent => {
                    (AffectedPlayers::EachOpponent, TurnEventAggregate::Max)
                }
                v2::PlayerRef::AnyPlayer => (AffectedPlayers::EachPlayer, TurnEventAggregate::Max),
                other => (
                    lower_world_affected_players(other, ctx)?,
                    TurnEventAggregate::Sum,
                ),
            };
            let metric = match ev {
                v2::TurnEventKind::CardDiscarded => TurnEventMetric::CardsDiscarded,
                v2::TurnEventKind::LifeGained => TurnEventMetric::LifeGained,
                v2::TurnEventKind::LifeLost => TurnEventMetric::LifeLost,
                _ => unreachable!(),
            };
            EngineValueExpr::TurnEvent(Box::new(TurnEventQuery::new(metric, players, aggregate)))
        }
        _ => {
            return Err(LoweringError::Unsupported("v2:value:event-count-this-turn"));
        }
    };

    if exclude_first {
        let zero = EngineValueExpr::literal(RulesInteger::from(0));
        let one = EngineValueExpr::literal(RulesInteger::from(1));
        Ok(EngineValueExpr::conditional(
            base.clone(),
            Comparison::Greater,
            zero.clone(),
            EngineValueExpr::Sub(Box::new(base), Box::new(one)),
            zero,
        ))
    } else {
        Ok(base)
    }
}

/// Map a clean source filter (no extra predicates/zones/controllers) to a tracked engine [`ManaSourceTrait`].
pub(crate) fn extract_mana_source_trait_from_clean_filter(
    filter: &v2::ObjectFilter,
) -> Option<spellwake_engine::program::ManaSourceTrait> {
    use spellwake_engine::program::ManaSourceTrait;
    let types = filter.all_types.union(filter.any_types);
    if filter.subtypes.len() == 1 && filter.required_supertypes.is_empty() {
        let sub = &filter.subtypes[0];
        if sub.eq_ignore_ascii_case("treasure")
            && (types.is_empty() || types == ast::CardTypeMask::ARTIFACT)
        {
            return Some(ManaSourceTrait::Treasure);
        }
        if sub.eq_ignore_ascii_case("cave")
            && (types.is_empty() || types == ast::CardTypeMask::LAND)
        {
            return Some(ManaSourceTrait::Cave);
        }
        if sub.eq_ignore_ascii_case("desert")
            && (types.is_empty() || types == ast::CardTypeMask::LAND)
        {
            return Some(ManaSourceTrait::Desert);
        }
    }
    if filter.subtypes.is_empty() {
        if filter.required_supertypes == ast::SupertypeMask::SNOW && types.is_empty() {
            return Some(ManaSourceTrait::Snow);
        }
        if filter.required_supertypes == ast::SupertypeMask::BASIC
            && types == ast::CardTypeMask::LAND
        {
            return Some(ManaSourceTrait::BasicLand);
        }
        if filter.required_supertypes.is_empty() {
            if types == ast::CardTypeMask::CREATURE {
                return Some(ManaSourceTrait::Creature);
            }
            if types == ast::CardTypeMask::ARTIFACT {
                return Some(ManaSourceTrait::Artifact);
            }
        }
    }
    None
}

fn lower_mana_spent_from_filter(
    filter: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    if filter.is_empty() {
        return Ok(if ctx.trigger_is_spell_cast {
            EngineValueExpr::EventValue(EventValueKind::TriggeringSpellManaSpent)
        } else {
            EngineValueExpr::SourceState(SourceStateExpr::ManaSpentToCast)
        });
    }
    let clean_others = filter.forbidden_types.is_empty()
        && filter.forbidden_supertypes.is_empty()
        && filter.forbidden_subtypes.is_empty()
        && filter.any_colors.is_empty()
        && filter.forbidden_colors.is_empty()
        && filter.color_arity.is_none()
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.zones.is_empty()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_none()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty()
        && filter.flags.is_empty()
        && filter.predicates.is_empty()
        && !filter.any_card
        && !filter.any_spell
        && !filter.is_ability;
    if !clean_others {
        return Err(LoweringError::Unsupported(
            "v2:value:mana-spent-from-filter",
        ));
    }

    if let Some(source) = extract_mana_source_trait_from_clean_filter(filter) {
        return Ok(EngineValueExpr::EventValue(
            EventValueKind::ManaSpentFromTrait {
                source,
                triggering_spell: ctx.trigger_is_spell_cast,
            },
        ));
    }

    Err(LoweringError::Unsupported(
        "v2:value:mana-spent-from-filter",
    ))
}

fn lower_distinct_card_types_among(
    raw_filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    if raw_filter.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:value:distinct-card-types-among",
        ));
    }
    let simplified = simplify_any_of_predicates(raw_filter);
    let filter = &simplified;
    let plain_attrs = filter.all_types.is_empty()
        && filter.any_types.is_empty()
        && filter.forbidden_types.is_empty()
        && filter.required_supertypes.is_empty()
        && filter.forbidden_supertypes.is_empty()
        && filter.subtypes.is_empty()
        && filter.forbidden_subtypes.is_empty()
        && filter.any_colors.is_empty()
        && filter.forbidden_colors.is_empty()
        && filter.color_arity.is_none()
        && filter.owner.is_none()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_none()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty();

    if plain_attrs && filter.zones.is_empty() {
        if filter.any_spell
            && filter.controller == Some(ast::ControllerRelation::You)
            && filter.flags.is_empty()
            && matches!(
                filter.predicates.as_slice(),
                [v2::FilterPredicate::AffectedByPriorAction(
                    v2::PriorActionKind::CastThisWay
                )]
            )
        {
            return Ok(EngineValueExpr::EventValue(
                EventValueKind::DistinctCardTypesCastThisTurn,
            ));
        }
        if filter.any_permanent
            && filter.controller == Some(ast::ControllerRelation::You)
            && (filter.flags.is_empty() || filter.flags == v2::FilterFlags::LKI_PAST_TENSE)
            && matches!(
                filter.predicates.as_slice(),
                [v2::FilterPredicate::AffectedByPriorAction(
                    v2::PriorActionKind::SacrificedThisWay
                )]
            )
        {
            return Ok(EngineValueExpr::EventValue(
                EventValueKind::DistinctCardTypesSacrificedThisTurn,
            ));
        }
        if filter.controller.is_none()
            && (filter.flags.is_empty() || filter.flags == v2::FilterFlags::LKI_PAST_TENSE)
            && !filter.predicates.is_empty()
            && filter.predicates.iter().all(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AmongPriorCards
                        | v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::DiscardedThisWay
                                | v2::PriorActionKind::MilledThisWay
                                | v2::PriorActionKind::DrawnThisWay
                                | v2::PriorActionKind::ExiledThisWay
                                | v2::PriorActionKind::SacrificedThisWay
                                | v2::PriorActionKind::RevealedThisWay
                                | v2::PriorActionKind::DestroyedThisWay
                                | v2::PriorActionKind::ReturnedThisWay
                        )
                )
            })
        {
            return Ok(EngineValueExpr::EventValue(
                EventValueKind::DistinctCardTypesInLastMoved,
            ));
        }
    }

    let plain_gy = plain_attrs
        && filter.controller.is_none()
        && filter.flags.is_empty()
        && filter.predicates.is_empty();
    if plain_gy
        && filter.zones.len() == 1
        && filter.zones[0].zone == v2::ZoneKind::Graveyard
        && let Some(expr) = lower_graveyard_distinct_card_types(filter.zones[0].owner, ctx)
    {
        return Ok(expr);
    }

    if filter.zones.len() == 1
        && filter.zones[0].zone == v2::ZoneKind::Hand
        && filter.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
            )
        })
    {
        return Ok(EngineValueExpr::BoundInt(
            spellwake_engine::toolbox::BindingId::LAST_SEARCH_MOVED_FROM_HAND,
        ));
    }
    let (mut stripped_prior, prior_match) = split_prior_set_predicate(filter);
    if let Some(prior) = prior_match
        && stripped_prior.zones.is_empty()
    {
        if stripped_prior
            .flags
            .contains(v2::FilterFlags::DIFFERENT_NAMES)
        {
            stripped_prior.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
            let base_query = if prior.affected_is_not_chosen {
                let Some(slot) = ctx.last_unchosen_binding else {
                    return Err(LoweringError::Unsupported("v2:value:prior-chosen-count"));
                };
                ObjectQuery::Bound(slot)
            } else if let Some(slot) = ctx.last_moved_binding {
                ObjectQuery::Bound(slot)
            } else {
                ObjectQuery::Revealed
            };
            let is_plain_card = stripped_prior.all_types.is_empty()
                && stripped_prior.any_types.is_empty()
                && stripped_prior.forbidden_types.is_empty()
                && stripped_prior.subtypes.is_empty()
                && stripped_prior.predicates.is_empty()
                && stripped_prior.flags.is_empty()
                && stripped_prior.controller.is_none();
            let query = if stripped_prior.is_empty() || (stripped_prior.any_card && is_plain_card) {
                base_query
            } else {
                let ef = lower_object_filter(&stripped_prior, ctx)?;
                ObjectQuery::Filtered {
                    source: Box::new(base_query),
                    filter: Box::new(ef),
                }
            };
            return Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(query),
                op: spellwake_engine::program::QueryAggregateOp::DistinctNames,
            });
        }
        let ef = if stripped_prior.is_empty() {
            EngineObjectFilter::any()
        } else {
            lower_object_filter(&stripped_prior, ctx)?
        };
        let vz = if prior.affected_is_not_chosen {
            let Some(slot) = ctx.last_unchosen_binding else {
                return Err(LoweringError::Unsupported("v2:value:prior-chosen-count"));
            };
            ValueZone::Bound(slot)
        } else if let Some(slot) = ctx.last_moved_binding {
            ValueZone::Bound(slot)
        } else if prior.had_among && ctx.in_trigger {
            ValueZone::TriggerSubjects
        } else if prior.had_affected {
            ValueZone::LastMoved
        } else {
            return Err(LoweringError::Unsupported(
                "v2:filter:pred:among-prior-cards",
            ));
        };
        return Ok(EngineValueExpr::PlayerStat(
            PlayerStatExpr::DistinctCardTypesMatching {
                zone: vz,
                filter: Box::new(ef),
            },
        ));
    }

    let mut cleaned = filter.clone();
    if cleaned.zones.is_empty()
        && cleaned.predicates.len() == 1
        && let v2::FilterPredicate::AnyOf(arms) = &cleaned.predicates[0]
        && arms.iter().any(|arm| !arm.zones.is_empty())
    {
        use spellwake_engine::program::AffectedPlayers;
        use spellwake_engine::toolbox::{PlayerSelector, QueryZone};
        let mut arm_queries = Vec::with_capacity(arms.len());
        let mut all_ok = true;
        for arm in arms {
            let mut arm_clean = arm.clone();
            let arm_vz = if arm_clean.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
                && (arm_clean.zones.is_empty()
                    || (arm_clean.zones.len() == 1
                        && arm_clean.zones[0].zone == v2::ZoneKind::Exile))
            {
                arm_clean.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
                arm_clean.zones.clear();
                ValueZone::LinkedExile
            } else if arm_clean.zones.is_empty() {
                ValueZone::Battlefield
            } else if arm_clean.zones.len() == 1 {
                let z = arm_clean.zones.remove(0);
                if z.zone == v2::ZoneKind::Battlefield {
                    ValueZone::Battlefield
                } else {
                    match lower_value_zone(z, ctx) {
                        Ok(vz) => vz,
                        Err(_) => {
                            all_ok = false;
                            break;
                        }
                    }
                }
            } else {
                all_ok = false;
                break;
            };
            let arm_ef = match lower_object_filter(&arm_clean, ctx) {
                Ok(ef) => ef,
                Err(_) => {
                    all_ok = false;
                    break;
                }
            };
            let arm_q = match arm_vz {
                ValueZone::Battlefield => ObjectQuery::zone(QueryZone::Battlefield, arm_ef),
                ValueZone::Graveyard(rp) => ObjectQuery::zone(
                    QueryZone::Graveyard(Box::new(PlayerSelector::Resolving(rp))),
                    arm_ef,
                ),
                ValueZone::AllGraveyards => ObjectQuery::zone(
                    QueryZone::Graveyard(Box::new(PlayerSelector::Group(
                        AffectedPlayers::EachPlayer,
                    ))),
                    arm_ef,
                ),
                ValueZone::OpponentsGraveyards => ObjectQuery::zone(
                    QueryZone::Graveyard(Box::new(PlayerSelector::Group(
                        AffectedPlayers::EachOpponent,
                    ))),
                    arm_ef,
                ),
                ValueZone::Hand(rp) => ObjectQuery::zone(
                    QueryZone::Hand(Box::new(PlayerSelector::Resolving(rp))),
                    arm_ef,
                ),
                ValueZone::AllHands => ObjectQuery::zone(
                    QueryZone::Hand(Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer))),
                    arm_ef,
                ),
                ValueZone::OpponentsHands => ObjectQuery::zone(
                    QueryZone::Hand(Box::new(PlayerSelector::Group(
                        AffectedPlayers::EachOpponent,
                    ))),
                    arm_ef,
                ),
                ValueZone::Exile(None) => ObjectQuery::zone(QueryZone::Exile, arm_ef),
                ValueZone::Exile(Some(rp)) => ObjectQuery::zone(
                    QueryZone::ExileOwnedBy(Box::new(PlayerSelector::Resolving(rp))),
                    arm_ef,
                ),
                ValueZone::Library(rp) => ObjectQuery::zone(
                    QueryZone::Library(Box::new(PlayerSelector::Resolving(rp))),
                    arm_ef,
                ),
                ValueZone::LinkedExile => ObjectQuery::Filtered {
                    source: Box::new(ObjectQuery::LinkedExile { group: None }),
                    filter: Box::new(arm_ef),
                },
                ValueZone::Command(_) => ObjectQuery::zone(QueryZone::Command, arm_ef),
                ValueZone::Stack => ObjectQuery::zone(QueryZone::Stack, arm_ef),
                _ => {
                    all_ok = false;
                    break;
                }
            };
            arm_queries.push(arm_q);
        }
        if all_ok && !arm_queries.is_empty() {
            return Ok(EngineValueExpr::QueryAggregate {
                query: Box::new(ObjectQuery::Union(arm_queries)),
                op: spellwake_engine::program::QueryAggregateOp::DistinctCardTypes,
            });
        }
    }
    let vz = if cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
        && (cleaned.zones.is_empty()
            || (cleaned.zones.len() == 1 && cleaned.zones[0].zone == v2::ZoneKind::Exile))
    {
        cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
        cleaned.zones.clear();
        ValueZone::LinkedExile
    } else if cleaned.zones.is_empty() {
        ValueZone::Battlefield
    } else if cleaned.zones.len() == 1 {
        let zone = cleaned.zones.remove(0);
        if zone.zone == v2::ZoneKind::Battlefield {
            let zone_ctrl = match zone.owner {
                v2::ZoneOwner::Default
                | v2::ZoneOwner::Any
                | v2::ZoneOwner::SinglePlayer
                | v2::ZoneOwner::All
                | v2::ZoneOwner::EachPlayer => None,
                v2::ZoneOwner::You => Some(ast::ControllerRelation::You),
                v2::ZoneOwner::Opponent
                | v2::ZoneOwner::Opponents
                | v2::ZoneOwner::SingleOpponent => Some(ast::ControllerRelation::Opponent),
                v2::ZoneOwner::TargetPlayer => Some(ast::ControllerRelation::TargetPlayer),
                v2::ZoneOwner::TargetOpponent => Some(ast::ControllerRelation::TargetOpponent),
                v2::ZoneOwner::DefendingPlayer => Some(ast::ControllerRelation::DefendingPlayer),
                v2::ZoneOwner::ThatPlayer => Some(ast::ControllerRelation::ThatPlayer),
                v2::ZoneOwner::EnchantedPlayer => Some(ast::ControllerRelation::EnchantedPlayer),
                v2::ZoneOwner::ItsOwner
                | v2::ZoneOwner::TheirOwners
                | v2::ZoneOwner::ItsController
                | v2::ZoneOwner::TheirControllers
                | v2::ZoneOwner::ThatCreatureOwner => {
                    return Err(LoweringError::Unsupported(
                        "v2:value:distinct-card-types-among",
                    ));
                }
                v2::ZoneOwner::ThoseOpponents
                | v2::ZoneOwner::ThosePlayers
                | v2::ZoneOwner::TargetPlayers(_)
                | v2::ZoneOwner::TargetOpponents(_)
                | v2::ZoneOwner::UpToOneTargetOpponent
                | v2::ZoneOwner::ChallengeDeck(_)
                | v2::ZoneOwner::PlayerToRight
                | v2::ZoneOwner::PlayerToLeft
                | v2::ZoneOwner::SelfOwnersOpponent
                | v2::ZoneOwner::HandContainingSelf => {
                    return Err(LoweringError::Unsupported("v2:stage4c:zone-owner"));
                }
            };
            if let Some(req_ctrl) = zone_ctrl {
                if let Some(existing) = cleaned.controller {
                    let compatible = existing == req_ctrl
                        || (req_ctrl == ast::ControllerRelation::Opponent
                            && existing == ast::ControllerRelation::Opponents);
                    if !compatible {
                        return Err(LoweringError::Unsupported(
                            "v2:value:conflicting-count-controller",
                        ));
                    }
                } else {
                    cleaned.controller = Some(req_ctrl);
                }
            }
            ValueZone::Battlefield
        } else {
            lower_value_zone(zone, ctx)?
        }
    } else {
        return Err(LoweringError::Unsupported(
            "v2:value:distinct-card-types-among",
        ));
    };

    let obj = lower_object_filter(&cleaned, ctx)?;
    Ok(EngineValueExpr::PlayerStat(
        PlayerStatExpr::DistinctCardTypesMatching {
            zone: vz,
            filter: Box::new(obj),
        },
    ))
}

/// Lower a signed P/T delta (`+2`, `-1`, `+X`, `-X`) with an optional scaling expression
/// (`for each ...`) into an [`EngineValueExpr`].
pub(crate) fn lower_pt_delta(
    delta: v2::PtDelta,
    scale: Option<&v2::ValueExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    match delta {
        v2::PtDelta::Fixed(n) => {
            let Some(sc) = scale else {
                return Ok(EngineValueExpr::literal(RulesInteger::from(i64::from(n))));
            };
            if n == 0 {
                return Ok(EngineValueExpr::literal(RulesInteger::from(0)));
            }
            let lowered_scale = lower_value_expr(sc, ctx)?;
            if n == 1 {
                Ok(lowered_scale)
            } else {
                Ok(EngineValueExpr::Scale {
                    expr: Box::new(lowered_scale),
                    factor: RulesInteger::from(i64::from(n)),
                })
            }
        }
        v2::PtDelta::PlusX => {
            let x = lower_value_expr(&v2::ValueExpr::Var(v2::VarName::X), ctx)?;
            let Some(sc) = scale else {
                return Ok(x);
            };
            let factor = lower_value_const(sc)
                .ok_or(LoweringError::Unsupported("v2:pt-delta:non-const-scaled-x"))?;
            if factor == 1 {
                Ok(x)
            } else {
                Ok(EngineValueExpr::Scale {
                    expr: Box::new(x),
                    factor: RulesInteger::from(i64::from(factor)),
                })
            }
        }
        v2::PtDelta::MinusX => {
            let x = lower_value_expr(&v2::ValueExpr::Var(v2::VarName::X), ctx)?;
            let factor = if let Some(sc) = scale {
                let k = lower_value_const(sc)
                    .ok_or(LoweringError::Unsupported("v2:pt-delta:non-const-scaled-x"))?;
                i64::from(k)
                    .checked_neg()
                    .ok_or(LoweringError::Unsupported("v2:pt-delta:overflow"))?
            } else {
                -1
            };
            Ok(EngineValueExpr::Scale {
                expr: Box::new(x),
                factor: RulesInteger::from(factor),
            })
        }
        v2::PtDelta::PlusY | v2::PtDelta::MinusY | v2::PtDelta::HalfUnits(_) => {
            Err(LoweringError::Unsupported("v2:stage4c:pt-delta"))
        }
    }
}

pub(crate) fn lower_filter_to_value_object_query(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    use spellwake_engine::toolbox::{PlayerSelector, QuerySlice, QueryZone};
    let mut cleaned = filter.clone();
    let zone = if cleaned.zones.is_empty() {
        QueryZone::Battlefield
    } else if cleaned.zones.len() == 1 {
        let z = cleaned.zones.remove(0);
        match (z.zone, z.owner) {
            (v2::ZoneKind::Battlefield, _) => QueryZone::Battlefield,
            (v2::ZoneKind::Graveyard, v2::ZoneOwner::You | v2::ZoneOwner::Default) => {
                QueryZone::Graveyard(Box::new(PlayerSelector::Resolving(
                    ResolvingPlayer::Controller,
                )))
            }
            (v2::ZoneKind::Graveyard, v2::ZoneOwner::Any | v2::ZoneOwner::EachPlayer) => {
                QueryZone::Graveyard(Box::new(PlayerSelector::Group(
                    spellwake_engine::program::AffectedPlayers::EachPlayer,
                )))
            }
            (v2::ZoneKind::Graveyard, v2::ZoneOwner::DefendingPlayer) => QueryZone::Graveyard(
                Box::new(PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer)),
            ),
            (v2::ZoneKind::Graveyard, v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents) => {
                QueryZone::Graveyard(Box::new(PlayerSelector::Group(
                    spellwake_engine::program::AffectedPlayers::EachOpponent,
                )))
            }
            (v2::ZoneKind::Hand, v2::ZoneOwner::DefendingPlayer) => QueryZone::Hand(Box::new(
                PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer),
            )),
            (v2::ZoneKind::Library, v2::ZoneOwner::DefendingPlayer) => QueryZone::Library(
                Box::new(PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer)),
            ),
            (v2::ZoneKind::Exile, v2::ZoneOwner::DefendingPlayer) => QueryZone::ExileOwnedBy(
                Box::new(PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer)),
            ),
            (v2::ZoneKind::Hand, v2::ZoneOwner::You | v2::ZoneOwner::Default) => QueryZone::Hand(
                Box::new(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
            ),
            (v2::ZoneKind::Hand, v2::ZoneOwner::Any | v2::ZoneOwner::EachPlayer) => {
                QueryZone::Hand(Box::new(PlayerSelector::Group(
                    spellwake_engine::program::AffectedPlayers::EachPlayer,
                )))
            }
            (v2::ZoneKind::Exile, v2::ZoneOwner::Any | v2::ZoneOwner::Default) => QueryZone::Exile,
            (v2::ZoneKind::Exile, v2::ZoneOwner::You) => QueryZone::ExileOwnedBy(Box::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
            )),
            (v2::ZoneKind::Exile, v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents) => {
                QueryZone::ExileOwnedBy(Box::new(PlayerSelector::Group(
                    spellwake_engine::program::AffectedPlayers::EachOpponent,
                )))
            }
            (v2::ZoneKind::Hand, v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents) => {
                QueryZone::Hand(Box::new(PlayerSelector::Group(
                    spellwake_engine::program::AffectedPlayers::EachOpponent,
                )))
            }
            (v2::ZoneKind::Library, v2::ZoneOwner::You | v2::ZoneOwner::Default) => {
                QueryZone::Library(Box::new(PlayerSelector::Resolving(
                    ResolvingPlayer::Controller,
                )))
            }
            (v2::ZoneKind::Library, v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents) => {
                QueryZone::Library(Box::new(PlayerSelector::Group(
                    spellwake_engine::program::AffectedPlayers::EachOpponent,
                )))
            }
            (v2::ZoneKind::Stack, _) => QueryZone::Stack,
            _ => return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5")),
        }
    } else {
        return Err(LoweringError::Unsupported("v2:value:unsupported-pillar5"));
    };
    let ef = lower_object_filter(&cleaned, ctx)?;
    Ok(ObjectQuery::ZoneScan {
        zone,
        filter: Box::new(ef),
        slice: QuerySlice::All,
    })
}

fn lower_subject_to_value_object_query(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    match subject {
        v2::SubjectRef::SelfObject => Ok(ObjectQuery::Source),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::EnchantedPermanent,
        ) => Ok(ObjectQuery::AttachedHost),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThosePermanents,
        ) => {
            if let Some(b) = ctx.last_moved_binding {
                Ok(ObjectQuery::Bound(b))
            } else if ctx.has_object_target {
                Ok(ObjectQuery::Targets)
            } else {
                Ok(ObjectQuery::Source)
            }
        }
        v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
            lower_filter_to_value_object_query(f, ctx)
        }
        _ => Err(LoweringError::Unsupported("v2:value:unsupported-pillar5")),
    }
}
