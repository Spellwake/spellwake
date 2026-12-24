//! Composable filter lowerers from `v2::ir::ObjectFilter` and `v2::ir::SubjectRef` into
//! engine `ObjectFilter`, `PermanentSelector`, and `SpellFilter`.

use std::{collections::BTreeSet, num::NonZeroU32};

use spellwake_contracts::{RulesInteger, names::EnglishCardName};
use spellwake_engine::{
    characteristics::{
        Color, ColorFilter, CombatSelector, ControllerSelector, KeywordAbility, NameFilter,
        OwnerSelector, PermanentSelector, SelectorSubtype, SelectorZoneScope,
    },
    land::LandType,
    program::{
        BodyTarget, CardType, CardTypeMask as EngineCardTypeMask, ColorMask as EngineColorMask,
        CombatFilter, Comparison, ControllerFilter, DynamicStatAnchor, EventValueKind,
        ExactNameKey, KeywordTag, ManaValueFilter, NameSubstringKey, ObjectClause,
        ObjectColorFilter, ObjectFilter as EngineObjectFilter, ObjectFilterFlags, PlayerRelation,
        PowerFilter, ResolvingPlayer, SingleSubtype, SourceRelation, SpellCastZoneFilter,
        SpellFilter, SpellSpecialFilter, SpellTargetShape, SubtypeFilter, SubtypeList, Supertype,
        TargetChooser, TargetRelationConstraint, ToughnessFilter, ValueExpr as EngineValueExpr,
    },
    toolbox::BindingId,
};
use spellwake_oracle_compiler::{ast, v2::ir as v2};

use crate::v2_lowering::{
    atoms::{
        lower_card_type_set, lower_color_mask, lower_color_set, lower_compare_op,
        lower_counter_kind, lower_engine_type_mask, lower_keyword_kind_plain,
        lower_non_static_keyword_flag, lower_static_controller, lower_supertype_mask,
        lower_supertype_set,
    },
    ctx::LowerCtx,
    error::{LowerResult, LoweringError},
    value::{lower_value_const, lower_value_expr, scan_value_expr_player_target},
};

/// Scan a [`v2::ObjectFilter`] for an embedded `TargetOpponent` or `TargetPlayer` controller,
/// owner, zone owner, stat-bound expression, or disjunctive branch that requires registering a
/// player target on the enclosing [`crate::v2_lowering::ctx::BodyAcc`].
#[must_use]
pub(crate) fn scan_filter_player_target(flt: &v2::ObjectFilter) -> Option<BodyTarget> {
    let rel_target = |rel: ast::ControllerRelation| match rel {
        ast::ControllerRelation::TargetOpponent => Some(BodyTarget::SINGLE_OPPONENT),
        ast::ControllerRelation::TargetPlayer => Some(BodyTarget::SINGLE_PLAYER),
        _ => None,
    };
    if let Some(target) = flt.controller.and_then(rel_target) {
        return Some(target);
    }
    if let Some(target) = flt.owner.and_then(rel_target) {
        return Some(target);
    }
    for z in &flt.zones {
        match z.owner {
            v2::ZoneOwner::TargetOpponent => return Some(BodyTarget::SINGLE_OPPONENT),
            v2::ZoneOwner::TargetPlayer => return Some(BodyTarget::SINGLE_PLAYER),
            _ => {}
        }
    }
    for bound in &flt.stat_bounds {
        if let Some(target) = scan_value_expr_player_target(&bound.value) {
            return Some(target);
        }
    }
    for pred in &flt.predicates {
        match pred {
            v2::FilterPredicate::AnyOf(subs) => {
                if let Some(target) = subs.iter().find_map(scan_filter_player_target) {
                    return Some(target);
                }
            }
            v2::FilterPredicate::GreatestStat { scope, .. }
            | v2::FilterPredicate::LeastStat { scope, .. }
            | v2::FilterPredicate::FromSource(scope) => {
                if let Some(target) = scan_filter_player_target(scope) {
                    return Some(target);
                }
            }
            v2::FilterPredicate::ControlledByPlayerRef(player)
            | v2::FilterPredicate::DealtDamageToPlayer { player, .. } => match player {
                v2::PlayerRef::TargetOpponent => return Some(BodyTarget::SINGLE_OPPONENT),
                v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetPlayersTeam => {
                    return Some(BodyTarget::SINGLE_PLAYER);
                }
                _ => {}
            },
            _ => {}
        }
    }
    None
}

/// Resolve a single subtype token into a typed [`SingleSubtype`] using card-type hints first.
fn resolve_single_subtype(
    raw: &str,
    type_hint: ast::CardTypeMask,
    ctx: &LowerCtx<'_>,
) -> LowerResult<SingleSubtype> {
    if raw.eq_ignore_ascii_case("aura") {
        return Ok(SingleSubtype::Aura);
    }
    let bits = type_hint.0;
    if (bits & ast::CardTypeMask::LAND.0) != 0
        && let Some(lt) = LowerCtx::lookup_land_type(raw)
    {
        return Ok(SingleSubtype::Land(lt));
    }
    if (bits & ast::CardTypeMask::ARTIFACT.0) != 0
        && let Some(at) = LowerCtx::lookup_artifact_subtype(raw)
    {
        return Ok(SingleSubtype::Artifact(at));
    }
    if (bits & ast::CardTypeMask::ENCHANTMENT.0) != 0
        && let Some(et) = LowerCtx::lookup_enchantment_subtype(raw)
    {
        return Ok(SingleSubtype::Enchantment(et));
    }
    if (bits & ast::CardTypeMask::PLANESWALKER.0) != 0
        && let Some(pw) = LowerCtx::lookup_planeswalker_subtype(raw)
    {
        return Ok(SingleSubtype::Planeswalker(pw));
    }
    if (bits & (ast::CardTypeMask::INSTANT.0 | ast::CardTypeMask::SORCERY.0)) != 0
        && let Some(sp) = LowerCtx::lookup_spell_subtype(raw)
    {
        return Ok(SingleSubtype::Spell(sp));
    }
    if (bits & (ast::CardTypeMask::CREATURE.0 | ast::CardTypeMask::KINDRED.0)) != 0
        && let Some(ct) = ctx.lookup_creature_type(raw)
    {
        return Ok(SingleSubtype::Creature(ct));
    }

    // Deterministic category priority fallback when no explicit card-type hint matched.
    // Check canonical closed non-creature subtype tables (CR 205.3g-k) before the open
    // creature vocabulary so playtest/Un-set creature extras (e.g. `Locus` from Swarm of
    // Locus) never shadow canonical land/artifact/enchantment/planeswalker/spell subtypes
    // in unqualified phrases like "for each Locus you control".
    if let Some(lt) = LowerCtx::lookup_land_type(raw) {
        return Ok(SingleSubtype::Land(lt));
    }
    if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
        return Ok(SingleSubtype::Artifact(at));
    }
    if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
        return Ok(SingleSubtype::Enchantment(et));
    }
    if let Some(pw) = LowerCtx::lookup_planeswalker_subtype(raw) {
        return Ok(SingleSubtype::Planeswalker(pw));
    }
    if let Some(sp) = LowerCtx::lookup_spell_subtype(raw) {
        return Ok(SingleSubtype::Spell(sp));
    }
    if let Some(ct) = ctx.lookup_creature_type(raw) {
        return Ok(SingleSubtype::Creature(ct));
    }

    Err(LoweringError::Unsupported("v2:filter:unknown-subtype"))
}

fn single_subtype_to_selector(sub: SingleSubtype) -> LowerResult<SelectorSubtype> {
    match sub {
        SingleSubtype::Creature(ct) => Ok(SelectorSubtype::Creature(ct)),
        SingleSubtype::Land(lt) => Ok(SelectorSubtype::Land(lt)),
        SingleSubtype::Artifact(at) => Ok(SelectorSubtype::Artifact(at)),
        SingleSubtype::Enchantment(et) => Ok(SelectorSubtype::Enchantment(et)),
        SingleSubtype::Planeswalker(pw) => Ok(SelectorSubtype::Planeswalker(pw)),
        SingleSubtype::Aura => Ok(SelectorSubtype::Aura),
        SingleSubtype::Spell(sp) => Ok(SelectorSubtype::Spell(sp)),
    }
}

fn lower_owner_relation(rel: ast::ControllerRelation) -> LowerResult<ControllerFilter> {
    match rel {
        ast::ControllerRelation::You | ast::ControllerRelation::OwnerYou => {
            Ok(ControllerFilter::OwnerYou)
        }
        ast::ControllerRelation::Opponent
        | ast::ControllerRelation::Opponents
        | ast::ControllerRelation::OwnerOpponent => Ok(ControllerFilter::OwnerOpponent),
        ast::ControllerRelation::NotYou => Ok(ControllerFilter::NotYou),
        ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer => {
            Ok(ControllerFilter::RelatedPlayer)
        }
        ast::ControllerRelation::TargetPlayer => Ok(ControllerFilter::TargetPlayer),
        ast::ControllerRelation::TargetOpponent => Ok(ControllerFilter::TargetOpponent),
        ast::ControllerRelation::ActivePlayer => Ok(ControllerFilter::ActivePlayer),
        ast::ControllerRelation::DefendingPlayer => Ok(ControllerFilter::DefendingPlayer),
        ast::ControllerRelation::EnchantedPlayer => Ok(ControllerFilter::EnchantedPlayer),
        _ => Err(LoweringError::Unsupported("v2:filter:owner-relation")),
    }
}

fn lower_combat_filter(combat: ast::CombatState) -> LowerResult<CombatFilter> {
    match combat {
        ast::CombatState::Attacking => Ok(CombatFilter::Attacking),
        ast::CombatState::Blocking => Ok(CombatFilter::Blocking),
        ast::CombatState::AttackingOrBlocking => Ok(CombatFilter::AttackingOrBlocking),
        ast::CombatState::Blocked => Ok(CombatFilter::Blocked),
        ast::CombatState::Unblocked => Ok(CombatFilter::Unblocked),
        ast::CombatState::BlockingSelf => Ok(CombatFilter::BlockingSource),
        ast::CombatState::BlockedBySelf => Ok(CombatFilter::BlockedBySource),
        ast::CombatState::BlockingOrBlockedBySelf => Ok(CombatFilter::BlockingOrBlockedBySource),
        ast::CombatState::BlockingOrBlockedBy => Err(LoweringError::Unsupported(
            "v2:filter:combat:bare-blocking-or-blocked-by",
        )),
        ast::CombatState::NotAttacking => Ok(CombatFilter::NotAttacking),
    }
}

fn lower_combat_selector(combat: ast::CombatState) -> LowerResult<CombatSelector> {
    match combat {
        ast::CombatState::Attacking => Ok(CombatSelector::Attacking),
        ast::CombatState::Blocking => Ok(CombatSelector::Blocking),
        ast::CombatState::AttackingOrBlocking => Ok(CombatSelector::AttackingOrBlocking),
        ast::CombatState::Blocked => Ok(CombatSelector::Blocked),
        ast::CombatState::Unblocked => Ok(CombatSelector::Unblocked),
        ast::CombatState::BlockingSelf => Ok(CombatSelector::BlockingSource),
        ast::CombatState::BlockedBySelf => Ok(CombatSelector::BlockedBySource),
        ast::CombatState::BlockingOrBlockedBySelf => Ok(CombatSelector::BlockingOrBlockedBySource),
        ast::CombatState::BlockingOrBlockedBy => Err(LoweringError::Unsupported(
            "v2:selector:combat:bare-blocking-or-blocked-by",
        )),
        ast::CombatState::NotAttacking => Ok(CombatSelector::NotAttacking),
    }
}

/// Returns true when `pred` is the canonical v2 IR encoding of `with no abilities`:
/// `FilterPredicate::Exclude(SubjectRef::Each(ObjectFilter { is_ability: true, .. }))`.
#[must_use]
pub(crate) fn is_no_abilities_predicate(pred: &v2::FilterPredicate) -> bool {
    let v2::FilterPredicate::Exclude(subj) = pred else {
        return false;
    };
    let v2::SubjectRef::Each(ex) = subj.as_ref() else {
        return false;
    };
    ex.is_ability
        && !ex.any_permanent
        && !ex.any_card
        && !ex.any_spell
        && ex.all_types.is_empty()
        && ex.any_types.is_empty()
        && ex.forbidden_types.is_empty()
        && ex.required_supertypes.is_empty()
        && ex.forbidden_supertypes.is_empty()
        && ex.subtypes.is_empty()
        && ex.forbidden_subtypes.is_empty()
        && ex.any_colors.is_empty()
        && ex.forbidden_colors.is_empty()
        && ex.color_arity.is_none()
        && ex.controller.is_none()
        && ex.owner.is_none()
        && ex.zones.is_empty()
        && ex.combat.is_none()
        && ex.tapped.is_none()
        && ex.token.is_none()
        && ex.required_keywords.is_empty()
        && ex.forbidden_keywords.is_empty()
        && ex.stat_bounds.is_empty()
        && ex.flags.is_empty()
        && ex.predicates.is_empty()
}

/// Returns true when `pred` is the canonical v2 IR double-negation encoding of
/// `with abilities` / `with one or more abilities`.
#[must_use]
pub(crate) fn is_has_abilities_predicate(pred: &v2::FilterPredicate) -> bool {
    let v2::FilterPredicate::Exclude(subj) = pred else {
        return false;
    };
    let v2::SubjectRef::Each(ex) = subj.as_ref() else {
        return false;
    };
    let [inner] = ex.predicates.as_slice() else {
        return false;
    };
    is_no_abilities_predicate(inner)
        && !ex.is_ability
        && !ex.any_permanent
        && !ex.any_card
        && !ex.any_spell
        && ex.all_types.is_empty()
        && ex.any_types.is_empty()
        && ex.forbidden_types.is_empty()
        && ex.required_supertypes.is_empty()
        && ex.forbidden_supertypes.is_empty()
        && ex.subtypes.is_empty()
        && ex.forbidden_subtypes.is_empty()
        && ex.any_colors.is_empty()
        && ex.forbidden_colors.is_empty()
        && ex.color_arity.is_none()
        && ex.controller.is_none()
        && ex.owner.is_none()
        && ex.zones.is_empty()
        && ex.combat.is_none()
        && ex.tapped.is_none()
        && ex.token.is_none()
        && ex.required_keywords.is_empty()
        && ex.forbidden_keywords.is_empty()
        && ex.stat_bounds.is_empty()
        && ex.flags.is_empty()
}

/// Returns true when `flt` matches precisely "creatures with abilities" (no extra constraints).
#[must_use]
pub(crate) fn is_creatures_with_abilities_filter(flt: &v2::ObjectFilter) -> bool {
    let [pred] = flt.predicates.as_slice() else {
        return false;
    };
    let creature_or_empty = (flt.all_types.is_empty() && flt.any_types.is_empty())
        || (flt.all_types == ast::CardTypeMask::CREATURE && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::CREATURE && flt.all_types.is_empty());
    is_has_abilities_predicate(pred)
        && creature_or_empty
        && !flt.is_ability
        && !flt.any_card
        && !flt.any_spell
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
}

fn is_plain_anchor_count_filter(f: &v2::ObjectFilter) -> bool {
    f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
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
}

fn is_controlled_bf_anchor_count_with_trailing(f: &v2::ObjectFilter) -> bool {
    f.controller == Some(ast::ControllerRelation::You)
        && !f.zones.iter().any(|z| z.zone == v2::ZoneKind::Stack)
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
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
        && (f.flags.is_empty()
            || f.flags == v2::FilterFlags::EXILED_WITH_SELF
            || f.flags
                == v2::FilterFlags::EXILED_WITH_SELF.union(v2::FilterFlags::ENTERED_THIS_TURN))
        && (f.predicates.is_empty()
            || matches!(
                f.predicates.as_slice(),
                [v2::FilterPredicate::AmongPriorCards]
            ))
}

fn lower_controlled_bf_count_anchor(
    f: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> Option<DynamicStatAnchor> {
    if f.subtypes.len() == 1 {
        let land_or_empty = (f.all_types.is_empty() && f.any_types.is_empty())
            || (f.all_types == ast::CardTypeMask::LAND && f.any_types.is_empty())
            || (f.any_types == ast::CardTypeMask::LAND && f.all_types.is_empty());
        if land_or_empty && let Some(lt) = LowerCtx::lookup_land_type(&f.subtypes[0]) {
            return Some(DynamicStatAnchor::ControllerLandSubtypeCount(lt));
        }
        let creature_or_empty = (f.all_types.is_empty() && f.any_types.is_empty())
            || (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty())
            || (f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty());
        if creature_or_empty {
            return ctx
                .lookup_creature_type(&f.subtypes[0])
                .map(DynamicStatAnchor::ControllerSubtypeCount);
        }
    }
    if f.subtypes.len() == 2 && f.subtypes_match_any {
        let creature_or_empty = (f.all_types.is_empty() && f.any_types.is_empty())
            || (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty())
            || (f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty());
        if creature_or_empty
            && let (Some(_st1), Some(_st2)) = (
                ctx.lookup_creature_type(&f.subtypes[0]),
                ctx.lookup_creature_type(&f.subtypes[1]),
            )
        {
            return None;
        }
    }
    if f.subtypes.is_empty() {
        let all = lower_card_type_set(f.all_types);
        let any = lower_card_type_set(f.any_types);
        if all.len() == 1 && any.is_empty() {
            return all
                .into_iter()
                .next()
                .map(DynamicStatAnchor::ControllerControlledCount);
        }
        if any.len() == 1 && all.is_empty() {
            return any
                .into_iter()
                .next()
                .map(DynamicStatAnchor::ControllerControlledCount);
        }
    }
    None
}

fn is_controller_greatest_other_mv(expr: &v2::ValueExpr) -> bool {
    let v2::ValueExpr::AggregateStat {
        op: v2::AggregateOp::Max,
        stat: ast::StatKind::ManaValue,
        filter,
    } = expr
    else {
        return false;
    };
    let controlled_bf = (filter.controller == Some(ast::ControllerRelation::You)
        && filter.zones.is_empty())
        || (filter.controller.is_none()
            && matches!(
                filter.zones.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Battlefield,
                    owner: v2::ZoneOwner::You
                }]
            ));
    controlled_bf
        && filter.flags == v2::FilterFlags::EXCLUDE_SELF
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
        && filter.owner.is_none()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_none()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty()
        && filter.predicates.is_empty()
        && !filter.any_card
        && !filter.any_spell
        && !filter.is_ability
}

fn lower_dynamic_stat_anchor(
    expr: &v2::ValueExpr,
    ctx: &LowerCtx<'_>,
) -> Option<DynamicStatAnchor> {
    match expr {
        v2::ValueExpr::Var(v2::VarName::X)
            if !((ctx.has_chosen_number || ctx.has_entry_chosen_number)
                && ctx.bound_x_slot.is_none()) =>
        {
            Some(DynamicStatAnchor::ChosenX)
        }
        v2::ValueExpr::ColorsOfManaSpent => Some(DynamicStatAnchor::ColorsSpentToCast),
        v2::ValueExpr::EventCountThisTurn {
            event: v2::TurnEventKind::LifeGained,
            player: Some(v2::PlayerRef::You),
            exclude_first: false,
        } => Some(DynamicStatAnchor::ControllerLifeGainedThisTurn),
        v2::ValueExpr::EventCountThisTurn {
            event: v2::TurnEventKind::LifeLost,
            player: Some(v2::PlayerRef::You),
            exclude_first: false,
        } => Some(DynamicStatAnchor::ControllerLifeLostThisTurn),
        v2::ValueExpr::EventCountThisTurn {
            event: v2::TurnEventKind::LifeLost,
            player: Some(v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent),
            exclude_first: false,
        } => None,
        v2::ValueExpr::Devotion(_) => None,
        v2::ValueExpr::PlayerCounterCount {
            player: v2::PlayerRef::You,
            kind,
        } => lower_counter_kind(kind)
            .ok()
            .map(DynamicStatAnchor::ControllerPlayerCounters),
        v2::ValueExpr::ObjectStat { subject, stat } => match (subject.as_ref(), stat) {
            (
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource),
                ast::StatKind::Power,
            ) => Some(DynamicStatAnchor::SourcePower),
            (
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource),
                ast::StatKind::Toughness,
            ) => Some(DynamicStatAnchor::SourceToughness),
            (
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource),
                ast::StatKind::ManaValue,
            ) => Some(DynamicStatAnchor::SourceManaValue),
            (v2::SubjectRef::Anaphora(v2::AnaphoraRef::SacrificedObject), ast::StatKind::Power) => {
                Some(DynamicStatAnchor::LastSacrificedPower)
            }
            (
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::SacrificedObject),
                ast::StatKind::Toughness,
            ) => Some(DynamicStatAnchor::LastSacrificedToughness),
            (
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::SacrificedObject),
                ast::StatKind::ManaValue,
            ) => Some(DynamicStatAnchor::LastSacrificedManaValue),
            (
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::DiscardedObject
                    | v2::AnaphoraRef::ExiledObject
                    | v2::AnaphoraRef::TheExiledCard,
                ),
                ast::StatKind::ManaValue,
            ) => Some(DynamicStatAnchor::LastMovedManaValue),
            (v2::SubjectRef::Anaphora(v2::AnaphoraRef::ChosenObject), ast::StatKind::ManaValue)
                if ctx.last_moved_binding.is_some() =>
            {
                Some(DynamicStatAnchor::LastMovedManaValue)
            }
            (v2::SubjectRef::Anaphora(v2::AnaphoraRef::RevealedCard), ast::StatKind::ManaValue) => {
                if ctx.last_moved_binding.is_some() {
                    Some(DynamicStatAnchor::LastMovedManaValue)
                } else if ctx.is_spell_body {
                    Some(DynamicStatAnchor::RevealedCostCardManaValue)
                } else {
                    None
                }
            }
            (
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EquippedCreature
                    | v2::AnaphoraRef::EnchantedPermanent,
                ),
                ast::StatKind::Power,
            ) => None,
            (
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject,
                ),
                ast::StatKind::Power,
            ) if ctx.attached_host_antecedent
                && !ctx.has_object_target
                && ctx.last_moved_binding.is_none() =>
            {
                None
            }
            (
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EquippedCreature
                    | v2::AnaphoraRef::EnchantedPermanent,
                ),
                ast::StatKind::Toughness,
            ) => None,
            (
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject,
                ),
                ast::StatKind::Toughness,
            ) if ctx.attached_host_antecedent
                && !ctx.has_object_target
                && ctx.last_moved_binding.is_none() =>
            {
                None
            }
            (v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget), ast::StatKind::Power) => {
                Some(DynamicStatAnchor::TargetPower)
            }
            (v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget), ast::StatKind::Toughness) => {
                Some(DynamicStatAnchor::TargetToughness)
            }
            (v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget), ast::StatKind::ManaValue) => {
                Some(DynamicStatAnchor::TargetManaValue)
            }
            (
                v2::SubjectRef::TargetObject {
                    count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                    ..
                },
                stat_kind,
            ) if ctx.has_object_target => match stat_kind {
                ast::StatKind::Power => Some(DynamicStatAnchor::TargetPower),
                ast::StatKind::Toughness => Some(DynamicStatAnchor::TargetToughness),
                ast::StatKind::ManaValue => Some(DynamicStatAnchor::TargetManaValue),
                ast::StatKind::Loyalty => None,
            },
            (
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::ThatObject,
                ),
                stat_kind,
            ) => match (
                ctx.has_object_target || ctx.has_spell_target,
                ctx.in_trigger,
                stat_kind,
            ) {
                (true, _, ast::StatKind::Power) => Some(DynamicStatAnchor::TargetPower),
                (true, _, ast::StatKind::Toughness) => Some(DynamicStatAnchor::TargetToughness),
                (true, _, ast::StatKind::ManaValue) => Some(DynamicStatAnchor::TargetManaValue),
                (false, true, ast::StatKind::Power) => Some(DynamicStatAnchor::TriggerSubjectPower),
                (false, true, ast::StatKind::Toughness) => {
                    Some(DynamicStatAnchor::TriggerSubjectToughness)
                }
                (false, true, ast::StatKind::ManaValue) => {
                    Some(DynamicStatAnchor::TriggerSubjectManaValue)
                }
                (false, false, ast::StatKind::Power) => Some(DynamicStatAnchor::SourcePower),
                (false, false, ast::StatKind::Toughness) => {
                    Some(DynamicStatAnchor::SourceToughness)
                }
                (false, false, ast::StatKind::ManaValue) => {
                    Some(DynamicStatAnchor::SourceManaValue)
                }
                (_, _, ast::StatKind::Loyalty) => None,
            },
            _ => None,
        },
        v2::ValueExpr::CounterCount {
            subject,
            kind: v2::CounterKind::Any,
        } if !ctx.has_object_target
            && ctx.in_trigger
            && !ctx.self_antecedent
            && matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
            ) =>
        {
            Some(DynamicStatAnchor::TriggerSubjectTotalCounters)
        }
        v2::ValueExpr::CounterCount { subject, kind }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
            ) || (!ctx.has_object_target
                && (ctx.self_antecedent || !ctx.in_trigger)
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                )) =>
        {
            lower_counter_kind(kind)
                .ok()
                .map(DynamicStatAnchor::SourceCounters)
        }
        v2::ValueExpr::CounterCount { subject, kind }
            if *kind != v2::CounterKind::Any
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                ) =>
        {
            let _ = kind;
            None
        }
        v2::ValueExpr::CounterCount {
            subject,
            kind: v2::CounterKind::Any,
        } if matches!(
            subject.as_ref(),
            v2::SubjectRef::All(f) | v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f)
                if is_plain_anchor_count_filter(f)
                    && f.any_permanent
                    && f.all_types.is_empty()
                    && f.any_types.is_empty()
                    && f.subtypes.is_empty()
                    && ((f.controller == Some(ast::ControllerRelation::You)
                        && f.zones.is_empty())
                        || (f.controller.is_none()
                            && matches!(
                                f.zones.as_slice(),
                                [v2::ZoneRef {
                                    zone: v2::ZoneKind::Battlefield,
                                    owner: v2::ZoneOwner::You
                                }]
                            )))
        ) =>
        {
            Some(DynamicStatAnchor::ControllerTotalCounters)
        }
        v2::ValueExpr::PlayerStat {
            player: v2::PlayerRef::You,
            stat,
        } => match stat {
            ast::PlayerStatKind::LifeTotal => Some(DynamicStatAnchor::ControllerLife),
            ast::PlayerStatKind::CardsInHand => Some(DynamicStatAnchor::ControllerHandSize),
            ast::PlayerStatKind::CardsInGraveyard => {
                Some(DynamicStatAnchor::ControllerGraveyardCount)
            }
            ast::PlayerStatKind::CardsInLibrary => None,
        },
        v2::ValueExpr::PlayerStat {
            player:
                v2::PlayerRef::ItsController
                | v2::PlayerRef::ThatObjectController
                | v2::PlayerRef::ThatSpellController,
            stat: ast::PlayerStatKind::CardsInGraveyard,
        } => Some(DynamicStatAnchor::ObjectControllerGraveyardCount),
        v2::ValueExpr::PlayerStat {
            player:
                v2::PlayerRef::ItsController
                | v2::PlayerRef::ThatObjectController
                | v2::PlayerRef::ThatSpellController,
            stat: ast::PlayerStatKind::CardsInHand,
        } => None,
        v2::ValueExpr::Count(f) if is_plain_anchor_count_filter(f) => {
            if f.controller.is_none()
                && f.all_types.is_empty()
                && f.any_types.is_empty()
                && f.subtypes.is_empty()
                && let [zone] = f.zones.as_slice()
            {
                if matches!(zone.owner, v2::ZoneOwner::Default | v2::ZoneOwner::You) {
                    return match zone.zone {
                        v2::ZoneKind::Graveyard => {
                            Some(DynamicStatAnchor::ControllerGraveyardCount)
                        }
                        v2::ZoneKind::Hand => Some(DynamicStatAnchor::ControllerHandSize),
                        _ => None,
                    };
                }
                if matches!(
                    zone.owner,
                    v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers
                ) {
                    return match zone.zone {
                        v2::ZoneKind::Graveyard => {
                            Some(DynamicStatAnchor::ObjectControllerGraveyardCount)
                        }
                        v2::ZoneKind::Hand => None,
                        _ => None,
                    };
                }
            }
            if f.controller.is_none()
                && f.subtypes.is_empty()
                && let [zone] = f.zones.as_slice()
                && zone.zone == v2::ZoneKind::Graveyard
                && matches!(zone.owner, v2::ZoneOwner::Default | v2::ZoneOwner::You)
            {
                let all = lower_card_type_set(f.all_types);
                let any = lower_card_type_set(f.any_types);
                if all.len() == 1 && any.is_empty() {
                    return all
                        .into_iter()
                        .next()
                        .map(DynamicStatAnchor::ControllerGraveyardTypeCount);
                }
                if any.len() == 1 && all.is_empty() {
                    return any
                        .into_iter()
                        .next()
                        .map(DynamicStatAnchor::ControllerGraveyardTypeCount);
                }
            }
            let obj_controller_bf = f.zones.is_empty()
                && f.subtypes.is_empty()
                && (f.controller == Some(ast::ControllerRelation::ItsController)
                    || (f.controller == Some(ast::ControllerRelation::ThatPlayer)
                        && !ctx.in_loop_player
                        && !ctx.in_trigger
                        && !ctx.is_spell_body
                        && ctx.last_player_target.is_none()));
            if obj_controller_bf {
                let all = lower_card_type_set(f.all_types);
                let any = lower_card_type_set(f.any_types);
                if all.len() == 1 && any.is_empty() {
                    return all
                        .into_iter()
                        .next()
                        .map(DynamicStatAnchor::ObjectControllerControlledCount);
                }
                if any.len() == 1 && all.is_empty() {
                    return any
                        .into_iter()
                        .next()
                        .map(DynamicStatAnchor::ObjectControllerControlledCount);
                }
            }
            let controlled_bf = (f.controller == Some(ast::ControllerRelation::You)
                && (f.zones.is_empty()
                    || matches!(
                        f.zones.as_slice(),
                        [v2::ZoneRef {
                            zone: v2::ZoneKind::Battlefield,
                            owner: v2::ZoneOwner::Default | v2::ZoneOwner::You
                        }]
                    )))
                || (f.controller.is_none()
                    && matches!(
                        f.zones.as_slice(),
                        [v2::ZoneRef {
                            zone: v2::ZoneKind::Battlefield,
                            owner: v2::ZoneOwner::You
                        }]
                    ));
            if !controlled_bf && !is_controlled_bf_anchor_count_with_trailing(f) {
                return None;
            }
            lower_controlled_bf_count_anchor(f, ctx)
        }
        v2::ValueExpr::Count(f) if is_controlled_bf_anchor_count_with_trailing(f) => {
            lower_controlled_bf_count_anchor(f, ctx)
        }
        v2::ValueExpr::Count(f)
            if f.forbidden_types.is_empty()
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
                && ((f.all_types.is_empty()
                    && f.any_types.is_empty()
                    && matches!(
                        f.predicates.as_slice(),
                        [v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::ThatMany
                                | v2::PriorActionKind::ExiledThisWay
                                | v2::PriorActionKind::SacrificedThisWay
                                | v2::PriorActionKind::DestroyedThisWay
                                | v2::PriorActionKind::DiscardedThisWay
                                | v2::PriorActionKind::MilledThisWay
                                | v2::PriorActionKind::ReturnedThisWay
                                | v2::PriorActionKind::RevealedThisWay
                                | v2::PriorActionKind::SearchedThisWay
                                | v2::PriorActionKind::CreatedThisWay
                                | v2::PriorActionKind::ShuffledThisWay
                                | v2::PriorActionKind::PutIntoHandThisWay
                        )]
                    ))
                    || (f.all_types.is_empty()
                        && f.any_types.is_empty()
                        && ctx.last_moved_binding.is_some()
                        && matches!(
                            f.predicates.as_slice(),
                            [v2::FilterPredicate::AffectedByPriorAction(
                                v2::PriorActionKind::ChosenThisWay
                                    | v2::PriorActionKind::TappedThisWay
                                    | v2::PriorActionKind::GoadedThisWay
                                    | v2::PriorActionKind::CounteredThisWay
                                    | v2::PriorActionKind::GainedControlThisWay
                                    | v2::PriorActionKind::PhasedOutThisWay
                                    | v2::PriorActionKind::BecameCreatureThisWay
                            )]
                        ))
                    || ((f.all_types.0.count_ones() + f.any_types.0.count_ones() == 1)
                        && matches!(
                            f.predicates.as_slice(),
                            [v2::FilterPredicate::AffectedByPriorAction(
                                v2::PriorActionKind::SacrificedThisWay
                            )]
                        ))) =>
        {
            Some(DynamicStatAnchor::LastMovedCount)
        }
        v2::ValueExpr::PriorActionCount(
            v2::PriorActionKind::ThatMany
            | v2::PriorActionKind::ExiledThisWay
            | v2::PriorActionKind::SacrificedThisWay
            | v2::PriorActionKind::DestroyedThisWay
            | v2::PriorActionKind::DiscardedThisWay
            | v2::PriorActionKind::MilledThisWay
            | v2::PriorActionKind::ReturnedThisWay
            | v2::PriorActionKind::RevealedThisWay
            | v2::PriorActionKind::SearchedThisWay
            | v2::PriorActionKind::CreatedThisWay
            | v2::PriorActionKind::ShuffledThisWay
            | v2::PriorActionKind::PutIntoHandThisWay,
        ) => Some(DynamicStatAnchor::LastMovedCount),
        v2::ValueExpr::PriorActionCount(
            v2::PriorActionKind::ChosenThisWay
            | v2::PriorActionKind::TappedThisWay
            | v2::PriorActionKind::GoadedThisWay
            | v2::PriorActionKind::CounteredThisWay
            | v2::PriorActionKind::GainedControlThisWay
            | v2::PriorActionKind::PhasedOutThisWay
            | v2::PriorActionKind::BecameCreatureThisWay,
        ) if ctx.last_moved_binding.is_some() => Some(DynamicStatAnchor::LastMovedCount),
        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::DealtDamageThisWay)
            if ctx.in_trigger =>
        {
            Some(DynamicStatAnchor::TriggeringDamage)
        }
        v2::ValueExpr::PriorActionCount(
            v2::PriorActionKind::EnergyPaidThisWay
            | v2::PriorActionKind::CountersRemovedThisWay
            | v2::PriorActionKind::LifeGainedThisWay
            | v2::PriorActionKind::LifeLostThisWay
            | v2::PriorActionKind::DamagePreventedThisWay
            | v2::PriorActionKind::ExcessDamageThisWay,
        )
        | v2::ValueExpr::ManaPaidThisWay => Some(DynamicStatAnchor::LastActionCount),
        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::DieRollResult) => {
            if ctx.use_unchosen_die_roll {
                Some(DynamicStatAnchor::ChosenX)
            } else {
                Some(DynamicStatAnchor::LastActionCount)
            }
        }
        v2::ValueExpr::AggregateStat {
            op: v2::AggregateOp::Max,
            stat: ast::StatKind::Power,
            filter,
        } if is_plain_anchor_count_filter(filter)
            && filter.subtypes.is_empty()
            && ((filter.all_types == ast::CardTypeMask::CREATURE
                && filter.any_types.is_empty())
                || (filter.any_types == ast::CardTypeMask::CREATURE
                    && filter.all_types.is_empty()))
            && ((filter.controller == Some(ast::ControllerRelation::You)
                && filter.zones.is_empty())
                || (filter.controller.is_none()
                    && matches!(
                        filter.zones.as_slice(),
                        [v2::ZoneRef {
                            zone: v2::ZoneKind::Battlefield,
                            owner: v2::ZoneOwner::You
                        }]
                    ))) =>
        {
            Some(DynamicStatAnchor::ControllerGreatestCreaturePower)
        }
        v2::ValueExpr::AggregateStat {
            op: v2::AggregateOp::Max,
            stat: ast::StatKind::Power,
            filter,
        } if filter.forbidden_types.is_empty()
            && filter.required_supertypes.is_empty()
            && filter.forbidden_supertypes.is_empty()
            && filter.subtypes.is_empty()
            && filter.forbidden_subtypes.is_empty()
            && filter.any_colors.is_empty()
            && filter.forbidden_colors.is_empty()
            && filter.color_arity.is_none()
            && filter.owner.is_none()
            && filter.combat == Some(ast::CombatState::Attacking)
            && filter.tapped.is_none()
            && filter.token.is_none()
            && filter.required_keywords.is_empty()
            && filter.forbidden_keywords.is_empty()
            && filter.stat_bounds.is_empty()
            && filter.flags.is_empty()
            && filter.predicates.is_empty()
            && ((filter.all_types == ast::CardTypeMask::CREATURE
                && filter.any_types.is_empty())
                || (filter.any_types == ast::CardTypeMask::CREATURE
                    && filter.all_types.is_empty()))
            && ((filter.controller == Some(ast::ControllerRelation::You)
                && filter.zones.is_empty())
                || (filter.controller.is_none()
                    && matches!(
                        filter.zones.as_slice(),
                        [v2::ZoneRef {
                            zone: v2::ZoneKind::Battlefield,
                            owner: v2::ZoneOwner::You
                        }]
                    ))) =>
        {
            Some(DynamicStatAnchor::ControllerGreatestAttackingPower)
        }
        v2::ValueExpr::AggregateStat {
            op: v2::AggregateOp::Max,
            stat: ast::StatKind::ManaValue,
            filter,
        } if filter.all_types.is_empty()
            && filter.any_types.is_empty()
            && filter.forbidden_types.is_empty()
            && filter.required_supertypes.is_empty()
            && filter.forbidden_supertypes.is_empty()
            && filter.subtypes.len() == 1
            && filter.subtypes[0].eq_ignore_ascii_case("Equipment")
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
            && matches!(
                filter.predicates.as_slice(),
                [v2::FilterPredicate::AttachedTo(subj)]
                    if matches!(
                        subj.as_ref(),
                        v2::SubjectRef::SelfObject
                            | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
                    ) || (!ctx.has_object_target
                        && (ctx.self_antecedent || !ctx.in_trigger)
                        && matches!(
                            subj.as_ref(),
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::It
                                    | v2::AnaphoraRef::ThatCreature
                                    | v2::AnaphoraRef::ThatPermanent
                                    | v2::AnaphoraRef::ThatObject
                            )
                        ))
            ) =>
        {
            Some(DynamicStatAnchor::AttachedEquipmentGreatestManaValue)
        }
        v2::ValueExpr::Add(a, b)
            if (lower_value_const(a) == Some(1)
                && lower_dynamic_stat_anchor(b, ctx)
                    == Some(DynamicStatAnchor::LastSacrificedManaValue))
                || (lower_value_const(b) == Some(1)
                    && lower_dynamic_stat_anchor(a, ctx)
                        == Some(DynamicStatAnchor::LastSacrificedManaValue)) =>
        {
            Some(DynamicStatAnchor::LastSacrificedManaValuePlusOne)
        }
        v2::ValueExpr::Add(a, b)
            if (lower_value_const(a) == Some(1)
                && matches!(
                    b.as_ref(),
                    v2::ValueExpr::ObjectStat {
                        subject,
                        stat: ast::StatKind::ManaValue,
                    } if matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard
                        )
                    )
                ))
                || (lower_value_const(b) == Some(1)
                    && matches!(
                        a.as_ref(),
                        v2::ValueExpr::ObjectStat {
                            subject,
                            stat: ast::StatKind::ManaValue,
                        } if matches!(
                            subject.as_ref(),
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard
                            )
                        )
                    )) =>
        {
            None
        }
        v2::ValueExpr::Add(a, b)
            if (lower_value_const(a) == Some(1)
                && matches!(b.as_ref(), v2::ValueExpr::Var(v2::VarName::X)))
                || (lower_value_const(b) == Some(1)
                    && matches!(a.as_ref(), v2::ValueExpr::Var(v2::VarName::X))) =>
        {
            Some(DynamicStatAnchor::ChosenXPlusOne)
        }
        v2::ValueExpr::Add(a, b)
            if (lower_value_const(a) == Some(1) && is_controller_greatest_other_mv(b))
                || (lower_value_const(b) == Some(1) && is_controller_greatest_other_mv(a)) =>
        {
            Some(DynamicStatAnchor::ControllerGreatestOtherManaValuePlusOne)
        }
        v2::ValueExpr::Add(a, b)
            if (lower_dynamic_stat_anchor(a, ctx)
                == Some(DynamicStatAnchor::TriggerSubjectPower)
                && lower_dynamic_stat_anchor(b, ctx)
                    == Some(DynamicStatAnchor::TriggerSubjectToughness))
                || (lower_dynamic_stat_anchor(a, ctx)
                    == Some(DynamicStatAnchor::TriggerSubjectToughness)
                    && lower_dynamic_stat_anchor(b, ctx)
                        == Some(DynamicStatAnchor::TriggerSubjectPower)) =>
        {
            None
        }
        v2::ValueExpr::Add(a, b) if lower_value_const(b) == Some(0) => {
            lower_dynamic_stat_anchor(a, ctx)
        }
        v2::ValueExpr::Add(a, b) if lower_value_const(a) == Some(0) => {
            lower_dynamic_stat_anchor(b, ctx)
        }
        v2::ValueExpr::Sub(a, b) if lower_value_const(b) == Some(0) => {
            lower_dynamic_stat_anchor(a, ctx)
        }
        _ => None,
    }
}

fn apply_exclude_self(clause: &mut ObjectClause, in_trigger: bool) -> LowerResult<()> {
    clause.source_relation = match clause.source_relation {
        SourceRelation::Any => {
            if in_trigger {
                SourceRelation::OtherThanTriggerSource
            } else {
                SourceRelation::OtherThanAbilitySource
            }
        }
        SourceRelation::OtherThanAbilitySource
        | SourceRelation::OtherThanTriggerSource
        | SourceRelation::OtherThanAbilitySourceAndAttachedHost
        | SourceRelation::OtherThanAbilitySourceAndTriggerSubject => clause.source_relation,
        SourceRelation::OtherThanAttachedHost => {
            SourceRelation::OtherThanAbilitySourceAndAttachedHost
        }
        SourceRelation::OtherThanTriggerSubject => {
            SourceRelation::OtherThanAbilitySourceAndTriggerSubject
        }
        SourceRelation::SharingNameWithAbilitySource
        | SourceRelation::OtherThanAbilitySourceSharingName => {
            SourceRelation::OtherThanAbilitySourceSharingName
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:filter:conflicting-source-relation",
            ));
        }
    };
    Ok(())
}

fn apply_exclude_attached_host(clause: &mut ObjectClause) -> LowerResult<()> {
    clause.source_relation = match clause.source_relation {
        SourceRelation::Any | SourceRelation::OtherThanAttachedHost => {
            SourceRelation::OtherThanAttachedHost
        }
        SourceRelation::OtherThanAbilitySource
        | SourceRelation::OtherThanTriggerSource
        | SourceRelation::OtherThanAbilitySourceAndAttachedHost => {
            SourceRelation::OtherThanAbilitySourceAndAttachedHost
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:filter:conflicting-source-relation",
            ));
        }
    };
    Ok(())
}

fn apply_exclude_trigger_subject(clause: &mut ObjectClause) -> LowerResult<()> {
    clause.source_relation = match clause.source_relation {
        SourceRelation::Any | SourceRelation::OtherThanTriggerSubject => {
            SourceRelation::OtherThanTriggerSubject
        }
        SourceRelation::OtherThanAbilitySource
        | SourceRelation::OtherThanTriggerSource
        | SourceRelation::OtherThanAbilitySourceAndTriggerSubject => {
            SourceRelation::OtherThanAbilitySourceAndTriggerSubject
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:filter:conflicting-source-relation",
            ));
        }
    };
    Ok(())
}

fn resolve_subtype_or_batch(
    raw: &str,
    type_hint: ast::CardTypeMask,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Vec<SingleSubtype>> {
    if raw.eq_ignore_ascii_case("outlaw") {
        let mut out = Vec::with_capacity(5);
        for member in ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"] {
            let ct = ctx
                .lookup_creature_type(member)
                .ok_or(LoweringError::Unsupported("v2:filter:unknown-subtype"))?;
            out.push(SingleSubtype::Creature(ct));
        }
        return Ok(out);
    }
    Ok(vec![resolve_single_subtype(raw, type_hint, ctx)?])
}

fn apply_subtypes_to_clause(
    clause: &mut ObjectClause,
    filter: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Vec<SubtypeFilter>> {
    let type_hint = filter.all_types.union(filter.any_types);
    let mut req_subs: Vec<SingleSubtype> = Vec::with_capacity(filter.subtypes.len());
    let mut effective_match_any = filter.subtypes_match_any;
    for raw in &filter.subtypes {
        if raw.eq_ignore_ascii_case("ring-bearer")
            && (filter.subtypes.len() == 1 || !filter.subtypes_match_any)
        {
            clause.flags = clause.flags.union(ObjectFilterFlags::IS_RING_BEARER);
            continue;
        }
        if raw.eq_ignore_ascii_case("outlaw")
            && (filter.subtypes.len() == 1 || !filter.subtypes_match_any)
        {
            clause.extra_flags = clause
                .extra_flags
                .union(spellwake_engine::program::ExtraObjectFlags::IS_OUTLAW);
            continue;
        }
        if raw.eq_ignore_ascii_case("scheme") {
            clause.required_types = clause.required_types.union(EngineCardTypeMask::SCHEME);
            continue;
        }
        if raw.eq_ignore_ascii_case("plane") {
            clause.required_types = clause.required_types.union(EngineCardTypeMask::PLANE);
            continue;
        }
        if raw.eq_ignore_ascii_case("boss") {
            clause.required_types = clause.required_types.union(EngineCardTypeMask::BOSS);
            continue;
        }
        if raw.eq_ignore_ascii_case("event") {
            clause.required_types = clause.required_types.union(EngineCardTypeMask::EVENT);
            continue;
        }
        let expanded = resolve_subtype_or_batch(raw, type_hint, ctx)?;
        if expanded.len() > 1 {
            if filter.subtypes.len() == 1 || filter.subtypes_match_any {
                effective_match_any = true;
            } else {
                return Err(LoweringError::Unsupported("v2:filter:unknown-subtype"));
            }
        }
        for sub in expanded {
            if !req_subs.contains(&sub) {
                req_subs.push(sub);
            }
        }
    }

    let mut forb_subs: Vec<SingleSubtype> = Vec::new();
    for raw in &filter.forbidden_subtypes {
        for sub in resolve_subtype_or_batch(raw, type_hint, ctx)? {
            match sub {
                SingleSubtype::Aura => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::NON_AURA);
                }
                SingleSubtype::Enchantment(spellwake_engine::program::EnchantmentSubtype::Saga) => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::NON_SAGA);
                }
                other => {
                    if !forb_subs.contains(&other) {
                        forb_subs.push(other);
                    }
                }
            }
        }
    }

    if !req_subs.is_empty() && !forb_subs.is_empty() {
        if let ([SingleSubtype::Creature(req)], [SingleSubtype::Creature(forb)]) =
            (req_subs.as_slice(), forb_subs.as_slice())
        {
            return Ok(vec![SubtypeFilter::HasAndLacks(*req, *forb)]);
        }
        return Err(LoweringError::Unsupported(
            "v2:filter:both-required-and-forbidden-subtypes",
        ));
    }

    if !req_subs.is_empty() {
        const MAX_INLINE_SUBTYPES: usize = 6;
        if effective_match_any
            && req_subs.len() > MAX_INLINE_SUBTYPES
            && !req_subs.iter().all(|s| matches!(s, SingleSubtype::Land(_)))
        {
            let mut disjuncts = Vec::new();
            for chunk in req_subs.chunks(MAX_INLINE_SUBTYPES) {
                disjuncts.push(build_positive_subtype_filter(chunk, true)?);
            }
            if disjuncts.len() > 4 {
                return Err(LoweringError::Unsupported("v2:filter:too-many-subtypes"));
            }
            return Ok(disjuncts);
        }
        clause.subtypes = build_positive_subtype_filter(&req_subs, effective_match_any)?;
    } else if !forb_subs.is_empty() {
        clause.subtypes = build_negative_subtype_filter(&forb_subs)?;
    }

    Ok(Vec::new())
}

fn build_positive_subtype_filter(
    subs: &[SingleSubtype],
    match_any: bool,
) -> LowerResult<SubtypeFilter> {
    if subs.len() == 1 {
        return Ok(match subs[0] {
            SingleSubtype::Creature(ct) => SubtypeFilter::Has(ct),
            SingleSubtype::Land(lt) => SubtypeFilter::Land(lt),
            SingleSubtype::Artifact(at) => SubtypeFilter::Artifact(at),
            SingleSubtype::Enchantment(et) => SubtypeFilter::Enchantment(et),
            SingleSubtype::Planeswalker(pw) => SubtypeFilter::Planeswalker(pw),
            SingleSubtype::Spell(sp) => SubtypeFilter::Spell(sp),
            SingleSubtype::Aura => SubtypeFilter::Aura,
        });
    }
    if match_any && subs.iter().all(|s| matches!(s, SingleSubtype::Land(_))) {
        let mut mask = 0u32;
        for s in subs {
            if let SingleSubtype::Land(lt) = s {
                mask |= lt.bit();
            }
        }
        return Ok(SubtypeFilter::AnyLandMask(mask));
    }
    let list = SubtypeList::from_slice(subs)
        .ok_or(LoweringError::Unsupported("v2:filter:too-many-subtypes"))?;
    Ok(if match_any {
        SubtypeFilter::AnyOfList(list)
    } else {
        SubtypeFilter::AllOfList(list)
    })
}

fn build_negative_subtype_filter(subs: &[SingleSubtype]) -> LowerResult<SubtypeFilter> {
    if subs.len() == 1 {
        return match subs[0] {
            SingleSubtype::Creature(ct) => Ok(SubtypeFilter::Lacks(ct)),
            SingleSubtype::Land(lt) => Ok(SubtypeFilter::NotLand(lt)),
            other => {
                let list = SubtypeList::from_slice(&[other])
                    .ok_or(LoweringError::Unsupported("v2:filter:forbidden-subtype"))?;
                Ok(SubtypeFilter::NoneOfList(list))
            }
        };
    }
    if subs.iter().all(|s| matches!(s, SingleSubtype::Land(_))) {
        let mut mask = 0u32;
        for s in subs {
            if let SingleSubtype::Land(lt) = s {
                mask |= lt.bit();
            }
        }
        return Ok(SubtypeFilter::NotLandMask(mask));
    }
    let list = SubtypeList::from_slice(subs).ok_or(LoweringError::Unsupported(
        "v2:filter:too-many-forbidden-subtypes",
    ))?;
    Ok(SubtypeFilter::NoneOfList(list))
}

fn apply_colors_to_clause(clause: &mut ObjectClause, filter: &v2::ObjectFilter) -> LowerResult<()> {
    let both_colors = filter.flags.contains(v2::FilterFlags::BOTH_COLORS);
    let any_mask = lower_color_mask(filter.any_colors);
    let forbid_mask = lower_color_mask(filter.forbidden_colors);

    if both_colors && any_mask.len() >= 2 {
        match filter.color_arity {
            None | Some(ast::ColorArity::Colored | ast::ColorArity::Multicolored) => {
                clause.all_colors_required = clause.all_colors_required.union(any_mask);
                clause.color = if forbid_mask.is_empty() {
                    ObjectColorFilter::Any
                } else {
                    ObjectColorFilter::none_of(forbid_mask)
                };
                return Ok(());
            }
            Some(ast::ColorArity::Colorless) => {
                return Err(LoweringError::Unsupported("v2:filter:colorless-with-color"));
            }
            Some(ast::ColorArity::Monocolored) => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:monocolored-with-mask",
                ));
            }
        }
    }

    clause.color = match filter.color_arity {
        None => {
            if any_mask.is_empty() && forbid_mask.is_empty() {
                ObjectColorFilter::Any
            } else {
                ObjectColorFilter::Mask {
                    any_of: any_mask,
                    none_of: forbid_mask,
                }
            }
        }
        Some(ast::ColorArity::Colorless) => {
            if !any_mask.is_empty() {
                return Err(LoweringError::Unsupported("v2:filter:colorless-with-color"));
            }
            ObjectColorFilter::Colorless
        }
        Some(ast::ColorArity::Colored) => {
            if any_mask.is_empty() && forbid_mask.is_empty() {
                ObjectColorFilter::Colored
            } else if !any_mask.is_empty() {
                // Requiring any specific color already implies the object is colored.
                ObjectColorFilter::Mask {
                    any_of: any_mask,
                    none_of: forbid_mask,
                }
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:filter:colored-with-forbidden-color",
                ));
            }
        }
        Some(ast::ColorArity::Multicolored) => {
            if any_mask.is_empty() && forbid_mask.is_empty() {
                ObjectColorFilter::Multicolored
            } else if any_mask.len() == 1 && forbid_mask.is_empty() {
                clause.all_colors_required = clause.all_colors_required.union(any_mask);
                ObjectColorFilter::Multicolored
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:filter:multicolored-with-mask",
                ));
            }
        }
        Some(ast::ColorArity::Monocolored) => {
            if any_mask.is_empty() && forbid_mask.is_empty() {
                ObjectColorFilter::Monocolored
            } else if any_mask.len() == 1 && forbid_mask.is_empty() {
                clause.exact_colors = Some(any_mask);
                ObjectColorFilter::Any
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:filter:monocolored-with-mask",
                ));
            }
        }
    };
    Ok(())
}

fn apply_stat_bounds_to_clause(
    clause: &mut ObjectClause,
    bounds: &[v2::StatBound],
    predicates: &[v2::FilterPredicate],
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    let filter_refs_sacrificed = predicates.iter().any(|p| {
        matches!(
            p,
            v2::FilterPredicate::SharesPropertyWith { reference, .. }
                if matches!(
                    reference.as_ref(),
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::SacrificedObject)
                )
        )
    });
    for bound in bounds {
        if let v2::ValueExpr::Count(f) = bound.value.as_ref()
            && is_controlled_bf_anchor_count_with_trailing(f)
        {
            if f.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
                clause.flags = clause.flags.union(ObjectFilterFlags::EXILED_WITH_SELF);
            }
            if ctx.last_moved_binding.is_some()
                && matches!(
                    f.predicates.as_slice(),
                    [v2::FilterPredicate::AmongPriorCards]
                )
            {
                clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
            }
        }
        if clause.controller == ControllerFilter::RelatedPlayer
            && let v2::ValueExpr::PlayerStat {
                player: v2::PlayerRef::ThatPlayer,
                stat: pstat,
            } = bound.value.as_ref()
        {
            let anchor = match pstat {
                ast::PlayerStatKind::CardsInHand => None,
                ast::PlayerStatKind::CardsInGraveyard => {
                    Some(DynamicStatAnchor::ObjectControllerGraveyardCount)
                }
                _ => None,
            };
            if let Some(anchor) = anchor {
                let cmp = lower_compare_op(bound.op);
                match bound.stat {
                    ast::StatKind::Power => {
                        if clause.power != PowerFilter::Any {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:multiple-power-bounds",
                            ));
                        }
                        clause.power = PowerFilter::CompareAnchor { op: cmp, anchor };
                        continue;
                    }
                    ast::StatKind::Toughness => {
                        if clause.toughness != ToughnessFilter::Any {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:multiple-toughness-bounds",
                            ));
                        }
                        clause.toughness = ToughnessFilter::CompareAnchor { op: cmp, anchor };
                        continue;
                    }
                    ast::StatKind::ManaValue => {
                        if clause.mana_value != ManaValueFilter::Any {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:multiple-mana-value-bounds",
                            ));
                        }
                        clause.mana_value = ManaValueFilter::CompareAnchor { op: cmp, anchor };
                        continue;
                    }
                    ast::StatKind::Loyalty => {}
                }
            }
        }
        if filter_refs_sacrificed
            && bound.stat == ast::StatKind::ManaValue
            && let v2::ValueExpr::Add(a, b) = bound.value.as_ref()
        {
            let is_that_obj_mv = |expr: &v2::ValueExpr| {
                matches!(
                    expr,
                    v2::ValueExpr::ObjectStat {
                        subject,
                        stat: ast::StatKind::ManaValue,
                    } if matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::It
                        )
                    )
                )
            };
            if (lower_value_const(a) == Some(1) && is_that_obj_mv(b))
                || (lower_value_const(b) == Some(1) && is_that_obj_mv(a))
            {
                if clause.mana_value != ManaValueFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-mana-value-bounds",
                    ));
                }
                clause.mana_value = ManaValueFilter::CompareAnchor {
                    op: lower_compare_op(bound.op),
                    anchor: DynamicStatAnchor::LastSacrificedManaValuePlusOne,
                };
                continue;
            }
        }
        // Check self-relative power/toughness comparisons first ("toughness greater than its power").
        if let v2::ValueExpr::ObjectStat {
            subject,
            stat: rhs_stat,
        } = bound.value.as_ref()
            && matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCreature)
            )
        {
            match (bound.stat, bound.op, rhs_stat) {
                (ast::StatKind::Power, ast::CompareOp::Gt, ast::StatKind::Toughness)
                | (ast::StatKind::Toughness, ast::CompareOp::Lt, ast::StatKind::Power) => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::POWER_GREATER_THAN_TOUGHNESS);
                    continue;
                }
                (ast::StatKind::Toughness, ast::CompareOp::Gt, ast::StatKind::Power)
                | (ast::StatKind::Power, ast::CompareOp::Lt, ast::StatKind::Toughness) => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::TOUGHNESS_GREATER_THAN_POWER);
                    continue;
                }
                (ast::StatKind::Power, ast::CompareOp::Eq, ast::StatKind::Toughness)
                | (ast::StatKind::Toughness, ast::CompareOp::Eq, ast::StatKind::Power) => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::SAME_TOTAL_PT);
                    continue;
                }
                (ast::StatKind::Power, ast::CompareOp::Gt, ast::StatKind::Power)
                    if !ctx.has_object_target
                        && !ctx.has_spell_target
                        && !ctx.attached_host_antecedent
                        && ctx.last_moved_binding.is_none()
                        && ((!ctx.trigger_has_object_subject && !ctx.self_antecedent)
                            || (ctx.self_antecedent
                                && matches!(
                                    subject.as_ref(),
                                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCreature)
                                ))) =>
                {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::POWER_GREATER_THAN_BASE);
                    continue;
                }
                _ => {}
            }
        }

        match bound.stat {
            ast::StatKind::Power => {
                if clause.power != PowerFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-power-bounds",
                    ));
                }
                match lower_power_filter(bound.op, bound.value.as_ref(), bound.base, ctx) {
                    Ok(pf) => clause.power = pf,
                    Err(e) => {
                        if clause.dynamic_stat_bound.is_none()
                            && let Some(dsb) = lower_dynamic_stat_bound(
                                spellwake_engine::program::FilterStatKind::Power,
                                bound.op,
                                bound.value.as_ref(),
                                ctx,
                            )
                        {
                            clause.dynamic_stat_bound = Some(dsb);
                        } else {
                            return Err(e);
                        }
                    }
                }
            }
            ast::StatKind::Toughness => {
                if clause.toughness != ToughnessFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-toughness-bounds",
                    ));
                }
                match lower_toughness_filter(bound.op, bound.value.as_ref(), bound.base, ctx) {
                    Ok(tf) => clause.toughness = tf,
                    Err(e) => {
                        if clause.dynamic_stat_bound.is_none()
                            && let Some(dsb) = lower_dynamic_stat_bound(
                                spellwake_engine::program::FilterStatKind::Toughness,
                                bound.op,
                                bound.value.as_ref(),
                                ctx,
                            )
                        {
                            clause.dynamic_stat_bound = Some(dsb);
                        } else {
                            return Err(e);
                        }
                    }
                }
            }
            ast::StatKind::ManaValue => {
                if (ctx.has_chosen_number || ctx.has_entry_chosen_number)
                    && ctx.bound_x_slot.is_none()
                    && bound.op == ast::CompareOp::Eq
                    && matches!(bound.value.as_ref(), v2::ValueExpr::Var(v2::VarName::X))
                {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::MANA_VALUE_EQUALS_CHOSEN_NUMBER);
                } else {
                    if clause.mana_value != ManaValueFilter::Any {
                        return Err(LoweringError::Unsupported(
                            "v2:filter:multiple-mana-value-bounds",
                        ));
                    }
                    match lower_mana_value_filter(bound.op, bound.value.as_ref(), ctx) {
                        Ok(mf) => clause.mana_value = mf,
                        Err(e) => {
                            if clause.dynamic_stat_bound.is_none()
                                && let Some(dsb) = lower_dynamic_stat_bound(
                                    spellwake_engine::program::FilterStatKind::ManaValue,
                                    bound.op,
                                    bound.value.as_ref(),
                                    ctx,
                                )
                            {
                                clause.dynamic_stat_bound = Some(dsb);
                            } else {
                                return Err(e);
                            }
                        }
                    }
                }
            }
            ast::StatKind::Loyalty => {
                if clause.dynamic_stat_bound.is_none()
                    && let Some(dsb) = lower_dynamic_stat_bound(
                        spellwake_engine::program::FilterStatKind::Loyalty,
                        bound.op,
                        bound.value.as_ref(),
                        ctx,
                    )
                {
                    clause.dynamic_stat_bound = Some(dsb);
                } else {
                    return Err(LoweringError::Unsupported("v2:filter:loyalty-stat-bound"));
                }
            }
        }
    }
    Ok(())
}

fn lower_power_filter(
    op: ast::CompareOp,
    val: &v2::ValueExpr,
    base: bool,
    ctx: &LowerCtx<'_>,
) -> LowerResult<PowerFilter> {
    if let Some(n) = lower_value_const(val) {
        let mk_ge = if base {
            PowerFilter::BaseAtLeast
        } else {
            PowerFilter::AtLeast
        };
        let mk_le = if base {
            PowerFilter::BaseAtMost
        } else {
            PowerFilter::AtMost
        };
        let mk_eq = if base {
            PowerFilter::BaseEqual
        } else {
            PowerFilter::Equal
        };
        return match op {
            ast::CompareOp::Ge => i16::try_from(n)
                .map(mk_ge)
                .map_err(|_| LoweringError::Unsupported("v2:filter:power-range")),
            ast::CompareOp::Gt => n
                .checked_add(1)
                .and_then(|v| i16::try_from(v).ok())
                .map(mk_ge)
                .ok_or(LoweringError::Unsupported("v2:filter:power-range")),
            ast::CompareOp::Le => i16::try_from(n)
                .map(mk_le)
                .map_err(|_| LoweringError::Unsupported("v2:filter:power-range")),
            ast::CompareOp::Lt => n
                .checked_sub(1)
                .and_then(|v| i16::try_from(v).ok())
                .map(mk_le)
                .ok_or(LoweringError::Unsupported("v2:filter:power-range")),
            ast::CompareOp::Eq => i16::try_from(n)
                .map(mk_eq)
                .map_err(|_| LoweringError::Unsupported("v2:filter:power-range")),
        };
    }
    if matches!(val, v2::ValueExpr::ChosenNumber)
        && (ctx.has_chosen_number
            || ctx.has_entry_chosen_number
            || ctx.bindings.last_chosen_number.is_some())
    {
        return Err(LoweringError::Unsupported("v2:filter:dynamic-power-bound"));
    }
    if matches!(val, v2::ValueExpr::Var(v2::VarName::X))
        && !((ctx.has_chosen_number || ctx.has_entry_chosen_number) && ctx.bound_x_slot.is_none())
    {
        return Ok(match op {
            ast::CompareOp::Le => PowerFilter::AtMostX,
            ast::CompareOp::Eq => PowerFilter::EqualX,
            ast::CompareOp::Ge => PowerFilter::AtLeastX,
            ast::CompareOp::Lt | ast::CompareOp::Gt => PowerFilter::CompareAnchor {
                op: lower_compare_op(op),
                anchor: DynamicStatAnchor::ChosenX,
            },
        });
    }
    if let Some(anchor) = lower_dynamic_stat_anchor(val, ctx) {
        return Ok(PowerFilter::CompareAnchor {
            op: lower_compare_op(op),
            anchor,
        });
    }
    if let v2::ValueExpr::Sub(lhs, rhs) = val
        && matches!(
            rhs.as_ref(),
            v2::ValueExpr::ObjectStat {
                subject,
                stat: ast::StatKind::Toughness,
            } if matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
            )
        )
    {
        if let Some(n) = lower_value_const(lhs) {
            return match op {
                ast::CompareOp::Le => u16::try_from(n)
                    .map(PowerFilter::TotalPtAtMost)
                    .map_err(|_| LoweringError::Unsupported("v2:filter:negative-power-max")),
                ast::CompareOp::Lt => n
                    .checked_sub(1)
                    .and_then(|v| u16::try_from(v).ok())
                    .map(PowerFilter::TotalPtAtMost)
                    .ok_or(LoweringError::Unsupported("v2:filter:negative-power-max")),
                ast::CompareOp::Ge | ast::CompareOp::Gt | ast::CompareOp::Eq => {
                    Err(LoweringError::Unsupported("v2:filter:dynamic-power-bound"))
                }
            };
        }
        if let Some(_anchor) = lower_dynamic_stat_anchor(lhs, ctx) {
            return Err(LoweringError::Unsupported(
                "v2:filter:pred:unsupported-pillar5",
            ));
        }
    }
    Err(LoweringError::Unsupported("v2:filter:dynamic-power-bound"))
}

fn lower_toughness_filter(
    op: ast::CompareOp,
    val: &v2::ValueExpr,
    base: bool,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ToughnessFilter> {
    if let Some(n) = lower_value_const(val) {
        let mk_ge = if base {
            ToughnessFilter::BaseAtLeast
        } else {
            ToughnessFilter::AtLeast
        };
        let mk_eq = if base {
            ToughnessFilter::BaseEqual
        } else {
            ToughnessFilter::Equal
        };
        return match op {
            ast::CompareOp::Ge => i16::try_from(n)
                .map(mk_ge)
                .map_err(|_| LoweringError::Unsupported("v2:filter:toughness-range")),
            ast::CompareOp::Gt => n
                .checked_add(1)
                .and_then(|v| i16::try_from(v).ok())
                .map(mk_ge)
                .ok_or(LoweringError::Unsupported("v2:filter:toughness-range")),
            ast::CompareOp::Le if base => i16::try_from(n)
                .map(ToughnessFilter::BaseAtMost)
                .map_err(|_| LoweringError::Unsupported("v2:filter:toughness-range")),
            ast::CompareOp::Le => u16::try_from(n)
                .map(ToughnessFilter::AtMost)
                .map_err(|_| LoweringError::Unsupported("v2:filter:negative-toughness-max")),
            ast::CompareOp::Lt if base => n
                .checked_sub(1)
                .and_then(|v| i16::try_from(v).ok())
                .map(ToughnessFilter::BaseAtMost)
                .ok_or(LoweringError::Unsupported("v2:filter:toughness-range")),
            ast::CompareOp::Lt => n
                .checked_sub(1)
                .and_then(|v| u16::try_from(v).ok())
                .map(ToughnessFilter::AtMost)
                .ok_or(LoweringError::Unsupported(
                    "v2:filter:negative-toughness-max",
                )),
            ast::CompareOp::Eq => i16::try_from(n)
                .map(mk_eq)
                .map_err(|_| LoweringError::Unsupported("v2:filter:toughness-range")),
        };
    }
    if matches!(val, v2::ValueExpr::ChosenNumber)
        && (ctx.has_chosen_number
            || ctx.has_entry_chosen_number
            || ctx.bindings.last_chosen_number.is_some())
    {
        return Err(LoweringError::Unsupported(
            "v2:filter:dynamic-toughness-bound",
        ));
    }
    if matches!(val, v2::ValueExpr::Var(v2::VarName::X))
        && !((ctx.has_chosen_number || ctx.has_entry_chosen_number) && ctx.bound_x_slot.is_none())
    {
        return Ok(match op {
            ast::CompareOp::Le => ToughnessFilter::AtMostX,
            ast::CompareOp::Eq => ToughnessFilter::EqualX,
            ast::CompareOp::Ge => ToughnessFilter::AtLeastX,
            ast::CompareOp::Lt | ast::CompareOp::Gt => ToughnessFilter::CompareAnchor {
                op: lower_compare_op(op),
                anchor: DynamicStatAnchor::ChosenX,
            },
        });
    }
    if let Some(anchor) = lower_dynamic_stat_anchor(val, ctx) {
        return Ok(ToughnessFilter::CompareAnchor {
            op: lower_compare_op(op),
            anchor,
        });
    }
    Err(LoweringError::Unsupported(
        "v2:filter:dynamic-toughness-bound",
    ))
}

fn lower_mana_value_filter(
    op: ast::CompareOp,
    val: &v2::ValueExpr,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ManaValueFilter> {
    if let Some(n) = lower_value_const(val) {
        return match op {
            ast::CompareOp::Ge => u32::try_from(n)
                .map(ManaValueFilter::AtLeast)
                .map_err(|_| LoweringError::Unsupported("v2:filter:negative-mv")),
            ast::CompareOp::Gt => n
                .checked_add(1)
                .and_then(|v| u32::try_from(v).ok())
                .map(ManaValueFilter::AtLeast)
                .ok_or(LoweringError::Unsupported("v2:filter:negative-mv")),
            ast::CompareOp::Le => u32::try_from(n)
                .map(ManaValueFilter::AtMost)
                .map_err(|_| LoweringError::Unsupported("v2:filter:negative-mv")),
            ast::CompareOp::Lt => n
                .checked_sub(1)
                .and_then(|v| u32::try_from(v).ok())
                .map(ManaValueFilter::AtMost)
                .ok_or(LoweringError::Unsupported("v2:filter:negative-mv")),
            ast::CompareOp::Eq => u32::try_from(n)
                .map(ManaValueFilter::Equal)
                .map_err(|_| LoweringError::Unsupported("v2:filter:negative-mv")),
        };
    }
    if matches!(val, v2::ValueExpr::Var(v2::VarName::X)) {
        return Ok(match op {
            ast::CompareOp::Le => ManaValueFilter::AtMostX,
            ast::CompareOp::Eq => ManaValueFilter::EqualX,
            ast::CompareOp::Ge => ManaValueFilter::AtLeastX,
            ast::CompareOp::Lt | ast::CompareOp::Gt => ManaValueFilter::CompareAnchor {
                op: lower_compare_op(op),
                anchor: DynamicStatAnchor::ChosenX,
            },
        });
    }
    if let Some(anchor) = lower_dynamic_stat_anchor(val, ctx) {
        return Ok(ManaValueFilter::CompareAnchor {
            op: lower_compare_op(op),
            anchor,
        });
    }
    Err(LoweringError::Unsupported("v2:filter:dynamic-mv-bound"))
}

fn apply_flags_to_clause(
    clause: &mut ObjectClause,
    flags: v2::FilterFlags,
    in_trigger: bool,
) -> LowerResult<()> {
    let mut rem = flags.0;

    let mut take = |bit: v2::FilterFlags| -> bool {
        if (rem & bit.0) != 0 {
            rem &= !bit.0;
            true
        } else {
            false
        }
    };

    if take(v2::FilterFlags::EXCLUDE_SELF) {
        apply_exclude_self(clause, in_trigger)?;
    }
    if take(v2::FilterFlags::ATTACKED_THIS_TURN) {
        clause.flags = clause.flags.union(ObjectFilterFlags::ATTACKED_THIS_TURN);
    }
    if take(v2::FilterFlags::DEALT_DAMAGE_THIS_TURN) {
        clause.flags = clause
            .flags
            .union(ObjectFilterFlags::DEALT_DAMAGE_THIS_TURN);
    }
    if take(v2::FilterFlags::DIED_THIS_TURN) {
        if take(v2::FilterFlags::NOT_ON_BATTLEFIELD) {
            clause.flags = clause.flags.union(ObjectFilterFlags::PUT_INTO_GY_THIS_TURN);
        } else {
            clause.flags = clause.flags.union(ObjectFilterFlags::DIED_THIS_TURN);
        }
    }
    if take(v2::FilterFlags::ENTERED_THIS_TURN) {
        clause.flags = clause.flags.union(ObjectFilterFlags::ENTERED_THIS_TURN);
    }
    if take(v2::FilterFlags::MODIFIED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::MODIFIED);
    }
    if take(v2::FilterFlags::EQUIPPED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::EQUIPPED);
    }
    if take(v2::FilterFlags::ENCHANTED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::ENCHANTED);
    }
    if take(v2::FilterFlags::FACE_DOWN) {
        clause.flags = clause.flags.union(ObjectFilterFlags::FACE_DOWN);
    }
    if take(v2::FilterFlags::FACE_UP) {
        clause.flags = clause.flags.union(ObjectFilterFlags::FACE_UP);
    }
    if take(v2::FilterFlags::IS_COMMANDER) {
        clause.flags = clause.flags.union(ObjectFilterFlags::COMMANDER_ONLY);
    }
    if take(v2::FilterFlags::NOT_COMMANDER) {
        clause.flags = clause.flags.union(ObjectFilterFlags::NOT_COMMANDER);
    }
    if take(v2::FilterFlags::WITH_ANY_COUNTER) {
        clause.flags = clause.flags.union(ObjectFilterFlags::WITH_ANY_COUNTER);
    }
    if take(v2::FilterFlags::WITHOUT_COUNTERS) {
        clause.flags = clause.flags.union(ObjectFilterFlags::WITHOUT_COUNTERS);
    }
    if take(v2::FilterFlags::EXILED_WITH_SELF) {
        clause.flags = clause.flags.union(ObjectFilterFlags::EXILED_WITH_SELF);
    }
    if take(v2::FilterFlags::KICKED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::KICKED);
    }
    if take(v2::FilterFlags::GOADED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::GOADED);
    }
    if take(v2::FilterFlags::SUSPECTED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::SUSPECTED);
    }
    if take(v2::FilterFlags::SUSPENDED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::SUSPENDED);
    }
    if take(v2::FilterFlags::HAS_ADVENTURE) {
        clause.flags = clause.flags.union(ObjectFilterFlags::HAS_ADVENTURE);
    }
    if take(v2::FilterFlags::HAS_X_IN_MANA_COST) {
        clause.flags = clause.flags.union(ObjectFilterFlags::HAS_X_IN_COST);
    }
    if take(v2::FilterFlags::RENOWNED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::RENOWNED);
    }
    if take(v2::FilterFlags::TRANSFORMED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::TRANSFORMED);
    }
    if take(v2::FilterFlags::STICKERED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::STICKERED);
    }
    if take(v2::FilterFlags::AT_RANDOM) {
        clause.flags = clause.flags.union(ObjectFilterFlags::AT_RANDOM);
    }
    if take(v2::FilterFlags::SINGLE_TARGET) {
        clause.flags = clause.flags.union(ObjectFilterFlags::SINGLE_TARGET_SPELL);
    }
    if take(v2::FilterFlags::WARPED) {
        clause.flags = clause.flags.union(ObjectFilterFlags::WARPED);
    }
    // `LKI_PAST_TENSE` is a grammatical marker ("that you controlled"); engine LKI evaluation
    // uses last-known controller automatically.
    let _ = take(v2::FilterFlags::LKI_PAST_TENSE);
    // `BOTH_COLORS` was already handled in `apply_colors_to_clause`.
    let _ = take(v2::FilterFlags::BOTH_COLORS);
    // `EXILED_BY_ACTING_PLAYER` is consumed by `PlayPermission` owner scoping.
    let _ = take(v2::FilterFlags::EXILED_BY_ACTING_PLAYER);

    if rem != 0 {
        return Err(LoweringError::Unsupported(flag_error_code(rem)));
    }
    Ok(())
}

const fn flag_error_code(rem: u64) -> &'static str {
    if (rem & v2::FilterFlags::DIFFERENT_NAMES.0) != 0 {
        "v2:filter:flag:different-names"
    } else if (rem & v2::FilterFlags::WARPED.0) != 0 {
        "v2:filter:flag:warped"
    } else if (rem & v2::FilterFlags::DIFFERENT_POWERS.0) != 0 {
        "v2:filter:flag:different-powers"
    } else if (rem & v2::FilterFlags::AT_RANDOM.0) != 0 {
        "v2:filter:flag:at-random"
    } else if (rem & v2::FilterFlags::SINGLE_TARGET.0) != 0 {
        "v2:filter:flag:single-target"
    } else if (rem & v2::FilterFlags::NOT_ON_BATTLEFIELD.0) != 0 {
        "v2:filter:flag:not-on-battlefield"
    } else {
        "v2:filter:flag:unknown"
    }
}

fn is_plain_single_type_host(flt: &v2::ObjectFilter, want: ast::CardTypeMask) -> bool {
    let type_ok = (flt.all_types == want && flt.any_types.is_empty())
        || (flt.any_types == want && flt.all_types.is_empty());
    type_ok
        && flt.controller.is_none()
        && flt.zones.is_empty()
        && flt.subtypes.is_empty()
        && is_plain_anchor_count_filter(flt)
}

fn is_plain_controlled_creature_host(flt: &v2::ObjectFilter) -> bool {
    let type_ok = (flt.all_types == ast::CardTypeMask::CREATURE && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::CREATURE && flt.all_types.is_empty());
    type_ok
        && flt.controller == Some(ast::ControllerRelation::You)
        && (flt.zones.is_empty()
            || matches!(
                flt.zones.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Battlefield,
                    owner: v2::ZoneOwner::Default | v2::ZoneOwner::You
                }]
            ))
        && flt.subtypes.is_empty()
        && is_plain_anchor_count_filter(flt)
}

fn is_plain_aura_filter(flt: &v2::ObjectFilter) -> bool {
    let type_ok = (flt.all_types.is_empty() && flt.any_types.is_empty())
        || (flt.all_types == ast::CardTypeMask::ENCHANTMENT && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::ENCHANTMENT && flt.all_types.is_empty());
    type_ok
        && flt.subtypes.len() == 1
        && flt.subtypes[0].eq_ignore_ascii_case("aura")
        && flt.zones.is_empty()
        && !flt.any_spell
        && !flt.is_ability
        && is_plain_anchor_count_filter(flt)
}

fn is_plain_aura_attachment_filter(flt: &v2::ObjectFilter) -> bool {
    if is_plain_aura_filter(flt) {
        return true;
    }
    let type_ok = (flt.all_types.is_empty() && flt.any_types.is_empty())
        || (flt.all_types == ast::CardTypeMask::ENCHANTMENT && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::ENCHANTMENT && flt.all_types.is_empty());
    let attached_to_subject = matches!(
        flt.predicates.as_slice(),
        [v2::FilterPredicate::AttachedTo(inner)]
            if matches!(
                inner.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::Them
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
            )
    );
    type_ok
        && attached_to_subject
        && flt.subtypes.len() == 1
        && flt.subtypes[0].eq_ignore_ascii_case("aura")
        && flt.zones.is_empty()
        && !flt.any_spell
        && !flt.is_ability
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.owner.is_none()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
}

fn lower_colored_mana_symbol(sym: &v2::ManaSymbol) -> Option<EngineColorMask> {
    match sym {
        v2::ManaSymbol::White => Some(EngineColorMask::WHITE),
        v2::ManaSymbol::Blue => Some(EngineColorMask::BLUE),
        v2::ManaSymbol::Black => Some(EngineColorMask::BLACK),
        v2::ManaSymbol::Red => Some(EngineColorMask::RED),
        v2::ManaSymbol::Green => Some(EngineColorMask::GREEN),
        v2::ManaSymbol::Colorless
        | v2::ManaSymbol::Snow
        | v2::ManaSymbol::Generic(_)
        | v2::ManaSymbol::VariableX
        | v2::ManaSymbol::Tap
        | v2::ManaSymbol::Untap
        | v2::ManaSymbol::Energy
        | v2::ManaSymbol::Ticket
        | v2::ManaSymbol::Pawprint
        | v2::ManaSymbol::Chaos
        | v2::ManaSymbol::HalfGeneric
        | v2::ManaSymbol::HalfRed
        | v2::ManaSymbol::Infinity
        | v2::ManaSymbol::LandDrop
        | v2::ManaSymbol::MulticolorSource
        | v2::ManaSymbol::Acorn
        | v2::ManaSymbol::AnyPhyrexian
        | v2::ManaSymbol::Hybrid(_, _)
        | v2::ManaSymbol::Phyrexian(_) => None,
    }
}

fn is_trailing_attached_to_host_predicates(preds: &[v2::FilterPredicate]) -> bool {
    preds.is_empty()
        || matches!(
            preds,
            [v2::FilterPredicate::AttachedTo(inner)]
                if matches!(
                    inner.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::Them
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                )
        )
}

fn is_plain_equipment_filter(flt: &v2::ObjectFilter) -> bool {
    let type_ok = (flt.all_types.is_empty() && flt.any_types.is_empty())
        || (flt.all_types == ast::CardTypeMask::ARTIFACT && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::ARTIFACT && flt.all_types.is_empty());
    type_ok
        && flt.subtypes.len() == 1
        && flt.subtypes[0].eq_ignore_ascii_case("equipment")
        && flt.zones.is_empty()
        && !flt.any_spell
        && !flt.is_ability
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.owner.is_none()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && is_trailing_attached_to_host_predicates(&flt.predicates)
}

fn is_plain_legendary_equipment_filter(flt: &v2::ObjectFilter) -> bool {
    let artifact_or_empty = (flt.all_types.is_empty() && flt.any_types.is_empty())
        || (flt.all_types == ast::CardTypeMask::ARTIFACT && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::ARTIFACT && flt.all_types.is_empty());
    artifact_or_empty
        && flt.required_supertypes == ast::SupertypeMask::LEGENDARY
        && flt.subtypes.len() == 1
        && flt.subtypes[0].eq_ignore_ascii_case("Equipment")
        && flt.zones.is_empty()
        && !flt.any_spell
        && !flt.is_ability
        && flt.forbidden_types.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.owner.is_none()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && is_trailing_attached_to_host_predicates(&flt.predicates)
}

fn is_plain_controlled_permanent_filter(flt: &v2::ObjectFilter) -> bool {
    flt.any_permanent
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.controller == Some(ast::ControllerRelation::You)
        && flt.zones.is_empty()
        && flt.subtypes.is_empty()
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability
        && is_plain_anchor_count_filter(flt)
}

fn is_plain_commander_filter(flt: &v2::ObjectFilter) -> bool {
    flt.flags == v2::FilterFlags::IS_COMMANDER
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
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
        && flt.predicates.is_empty()
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability
}

fn is_target_anaphora_wrapper_filter(flt: &v2::ObjectFilter, ctx: &LowerCtx<'_>) -> bool {
    let [v2::FilterPredicate::TargetsSubject(subj)] = flt.predicates.as_slice() else {
        return false;
    };
    let target_match = is_target_combat_ref(subj, ctx)
        || is_plural_target_combat_ref(subj, ctx)
        || (ctx.delayed_tag_key.is_some()
            && matches!(
                subj.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::Them
                        | v2::AnaphoraRef::ThoseCreatures
                        | v2::AnaphoraRef::ThosePermanents
                )
            ));
    target_match
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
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

fn extract_controller_controls_land_type(cond: &v2::ConditionExpr) -> Option<LandType> {
    let v2::ConditionExpr::Controls {
        player: v2::PlayerRef::ThatPlayer | v2::PlayerRef::ItsController,
        filter,
        min_count: 1,
    } = cond
    else {
        return None;
    };
    let land_or_empty = (filter.all_types.is_empty() && filter.any_types.is_empty())
        || (filter.all_types == ast::CardTypeMask::LAND && filter.any_types.is_empty())
        || (filter.any_types == ast::CardTypeMask::LAND && filter.all_types.is_empty());
    if !land_or_empty
        || filter.controller.is_some()
        || !filter.zones.is_empty()
        || filter.any_permanent
        || filter.any_card
        || filter.any_spell
        || filter.is_ability
        || filter.subtypes.len() != 1
        || !is_plain_anchor_count_filter(filter)
    {
        return None;
    }
    LowerCtx::lookup_land_type(&filter.subtypes[0])
}

fn is_plain_any_permanent_host(flt: &v2::ObjectFilter) -> bool {
    flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.controller.is_none()
        && flt.zones.is_empty()
        && flt.subtypes.is_empty()
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability
        && is_plain_anchor_count_filter(flt)
}

fn is_attached_host_damage_source_filter(flt: &v2::ObjectFilter) -> bool {
    let creature_or_perm = (flt.all_types == ast::CardTypeMask::CREATURE
        && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::CREATURE && flt.all_types.is_empty())
        || (flt.all_types.is_empty() && flt.any_types.is_empty() && flt.any_permanent);
    creature_or_perm
        && (flt.flags == v2::FilterFlags::EQUIPPED || flt.flags == v2::FilterFlags::ENCHANTED)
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
        && flt.predicates.is_empty()
}

fn is_self_named_only_filter(flt: &v2::ObjectFilter) -> bool {
    matches!(flt.predicates.as_slice(), [v2::FilterPredicate::NamedSelf])
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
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

fn apply_greatest_or_least_stat(
    clause: &mut ObjectClause,
    stat: ast::StatKind,
    greatest: bool,
    scope: &v2::ObjectFilter,
    filter_zones: &[v2::ZoneRef],
    has_other_predicates: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let err_tag = if greatest {
        "v2:filter:pred:greatest-stat"
    } else {
        "v2:filter:pred:least-stat"
    };
    let flag = match (stat, greatest) {
        (ast::StatKind::Power, true) => ObjectFilterFlags::GREATEST_POWER,
        (ast::StatKind::Power, false) => ObjectFilterFlags::LEAST_POWER,
        (ast::StatKind::Toughness, true) => ObjectFilterFlags::GREATEST_TOUGHNESS,
        (ast::StatKind::Toughness, false) => ObjectFilterFlags::LEAST_TOUGHNESS,
        (ast::StatKind::ManaValue, true) => ObjectFilterFlags::GREATEST_MANA_VALUE,
        (ast::StatKind::ManaValue, false) => ObjectFilterFlags::LEAST_MANA_VALUE,
        (ast::StatKind::Loyalty, _) => return Err(LoweringError::Unsupported(err_tag)),
    };
    let battlefield_or_default = filter_zones.is_empty()
        || filter_zones
            .iter()
            .all(|z| z.zone == v2::ZoneKind::Battlefield);

    let scope_flag = if scope.is_empty() {
        let single_player_ctrl = matches!(
            clause.controller,
            ControllerFilter::You
                | ControllerFilter::TargetPlayer
                | ControllerFilter::TargetOpponent
                | ControllerFilter::RelatedPlayer
                | ControllerFilter::ActivePlayer
                | ControllerFilter::DefendingPlayer
                | ControllerFilter::EnchantedPlayer
        );
        let per_controller_context = (clause.controller == ControllerFilter::Any
            && ctx.in_loop_player)
            || (clause.controller == ControllerFilter::Opponent && ctx.in_trigger);
        let single_owner_zone = matches!(
            filter_zones,
            [v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard | v2::ZoneKind::Hand | v2::ZoneKind::Library,
                owner: v2::ZoneOwner::Default
                    | v2::ZoneOwner::You
                    | v2::ZoneOwner::TargetPlayer
                    | v2::ZoneOwner::TargetOpponent
                    | v2::ZoneOwner::ThatPlayer
                    | v2::ZoneOwner::DefendingPlayer,
            }]
        );
        let bf_per_ctrl = battlefield_or_default
            && (single_player_ctrl || per_controller_context)
            && clause.owner == ControllerFilter::Any;
        let bf_global = battlefield_or_default
            && !bf_per_ctrl
            && matches!(
                clause.controller,
                ControllerFilter::Any | ControllerFilter::Opponent
            )
            && clause.owner == ControllerFilter::Any;
        let zone_single_owner = single_owner_zone && clause.controller == ControllerFilter::Any;
        if !bf_per_ctrl && !bf_global && !zone_single_owner {
            return Err(LoweringError::Unsupported(err_tag));
        }
        let clause_is_plain = !has_other_predicates
            && clause.required_supertypes.is_empty()
            && clause.forbidden_supertypes.is_empty()
            && clause.subtypes == SubtypeFilter::Any
            && clause.source_relation == SourceRelation::Any
            && clause.color == ObjectColorFilter::Any
            && clause.combat == CombatFilter::Any
            && clause.power == PowerFilter::Any
            && clause.toughness == ToughnessFilter::Any
            && clause.mana_value == ManaValueFilter::Any
            && clause.keyword.is_none()
            && clause.forbidden_keyword.is_none()
            && clause.tapped.is_none()
            && clause.token.is_none()
            && clause.required_counter_kind.is_none()
            && clause.forbidden_counter_kind.is_none()
            && clause.name_or_draft.is_none()
            && clause.name_contains.is_none()
            && clause.flags == ObjectFilterFlags::EMPTY;
        if !clause_is_plain {
            return Err(LoweringError::Unsupported(err_tag));
        }
        if matches!(stat, ast::StatKind::Power | ast::StatKind::Toughness) {
            let creature_only = clause.forbidden_types.is_empty()
                && clause.required_types.is_empty()
                && clause.any_types == EngineCardTypeMask::CREATURE;
            if !creature_only {
                return Err(LoweringError::Unsupported(err_tag));
            }
        }
        if bf_per_ctrl {
            ObjectFilterFlags::GREATEST_STAT_PER_CONTROLLER
        } else if bf_global {
            ObjectFilterFlags::GREATEST_STAT_GLOBAL
        } else {
            ObjectFilterFlags::EMPTY
        }
    } else {
        let scope_has_prior_action = ctx.last_moved_binding.is_some()
            && scope.zones.is_empty()
            && !scope.predicates.is_empty()
            && scope.predicates.iter().all(|p| {
                matches!(p, v2::FilterPredicate::AmongPriorCards)
                    || matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(k)
                            if super::zone_op::is_bindable_prior_action(*k)
                                || matches!(*k, v2::PriorActionKind::DestroyedThisWay)
                    )
            });
        if scope_has_prior_action {
            let mut cleaned_scope = scope.clone();
            cleaned_scope.predicates.clear();
            let scope_ef = lower_object_filter(&cleaned_scope, ctx)?;
            let EngineObjectFilter::Clause(scope_clause) = scope_ef else {
                return Err(LoweringError::Unsupported(err_tag));
            };
            if scope_clause == *clause {
                clause.flags = clause.flags.union(flag);
                return Ok(());
            }
            return Err(LoweringError::Unsupported(err_tag));
        }
        let scope_plain_common = scope.required_supertypes.is_empty()
            && scope.forbidden_supertypes.is_empty()
            && scope.subtypes.is_empty()
            && scope.forbidden_subtypes.is_empty()
            && scope.any_colors.is_empty()
            && scope.forbidden_colors.is_empty()
            && scope.color_arity.is_none()
            && scope.owner.is_none()
            && scope.combat.is_none()
            && scope.tapped.is_none()
            && scope.token.is_none()
            && scope.required_keywords.is_empty()
            && scope.forbidden_keywords.is_empty()
            && scope.stat_bounds.is_empty()
            && (scope.flags.0 & !v2::FilterFlags::LKI_PAST_TENSE.0) == 0
            && scope.predicates.is_empty()
            && !scope.any_card
            && !scope.any_spell
            && !scope.is_ability;
        if !scope_plain_common || !battlefield_or_default || clause.owner != ControllerFilter::Any {
            return Err(LoweringError::Unsupported(err_tag));
        }

        let scope_zone_controller = match scope.zones.as_slice() {
            [] => None,
            [
                v2::ZoneRef {
                    zone: v2::ZoneKind::Battlefield,
                    owner,
                },
            ] => match owner {
                v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All => None,
                v2::ZoneOwner::You => Some(ast::ControllerRelation::You),
                v2::ZoneOwner::Opponent => Some(ast::ControllerRelation::Opponent),
                v2::ZoneOwner::Opponents => Some(ast::ControllerRelation::Opponents),
                v2::ZoneOwner::TargetOpponent => Some(ast::ControllerRelation::TargetOpponent),
                v2::ZoneOwner::TargetPlayer => Some(ast::ControllerRelation::TargetPlayer),
                v2::ZoneOwner::DefendingPlayer => Some(ast::ControllerRelation::DefendingPlayer),
                v2::ZoneOwner::ThatPlayer => Some(ast::ControllerRelation::ThatPlayer),
                _ => return Err(LoweringError::Unsupported(err_tag)),
            },
            _ => return Err(LoweringError::Unsupported(err_tag)),
        };
        let effective_scope_ctrl = match (scope.controller, scope_zone_controller) {
            (Some(c), None) | (None, Some(c)) => Some(c),
            (Some(a), Some(b)) if a == b => Some(a),
            (None, None) => None,
            _ => return Err(LoweringError::Unsupported(err_tag)),
        };

        let resolved_scope_flag = match effective_scope_ctrl {
            None => ObjectFilterFlags::GREATEST_STAT_GLOBAL,
            Some(ast::ControllerRelation::ThatPlayer) => {
                // Keep `clause.controller` intact: in per-player loops (`Flare of Malice`,
                // `Highcliff Felidar`), targeted sacrifices (`Will of the Abzan`, `Consecrate //
                // Consume`), and opponent dies triggers (`Kraven the Hunter`), the engine
                // compares against matching objects controlled by the candidate's own controller.
                ObjectFilterFlags::GREATEST_STAT_PER_CONTROLLER
            }
            Some(ast::ControllerRelation::Opponents) => {
                if !matches!(
                    clause.controller,
                    ControllerFilter::Any | ControllerFilter::Opponent
                ) {
                    return Err(LoweringError::Unsupported(err_tag));
                }
                if ctx.in_loop_player {
                    ObjectFilterFlags::GREATEST_STAT_PER_CONTROLLER
                } else {
                    clause.controller = ControllerFilter::Opponent;
                    ObjectFilterFlags::GREATEST_STAT_OPPONENTS
                }
            }
            Some(
                rel @ (ast::ControllerRelation::You
                | ast::ControllerRelation::Opponent
                | ast::ControllerRelation::NotYou
                | ast::ControllerRelation::TargetPlayer
                | ast::ControllerRelation::TargetOpponent
                | ast::ControllerRelation::ActivePlayer
                | ast::ControllerRelation::DefendingPlayer
                | ast::ControllerRelation::EnchantedPlayer),
            ) => {
                let expected_ctrl = lower_static_controller(rel)?;
                if clause.controller == ControllerFilter::Any {
                    clause.controller = expected_ctrl;
                } else if clause.controller != expected_ctrl {
                    return Err(LoweringError::Unsupported(err_tag));
                }
                if rel == ast::ControllerRelation::NotYou {
                    ObjectFilterFlags::GREATEST_STAT_GLOBAL
                } else {
                    ObjectFilterFlags::GREATEST_STAT_PER_CONTROLLER
                }
            }
            Some(_) => return Err(LoweringError::Unsupported(err_tag)),
        };

        let clause_is_bare_untyped = clause.any_types.is_empty()
            && clause.required_types.is_empty()
            && clause.forbidden_types.is_empty();

        match stat {
            ast::StatKind::Power | ast::StatKind::Toughness => {
                let scope_creature_only = !scope.any_permanent
                    && scope.forbidden_types.is_empty()
                    && ((scope.all_types == ast::CardTypeMask::CREATURE
                        && scope.any_types.is_empty())
                        || (scope.any_types == ast::CardTypeMask::CREATURE
                            && scope.all_types.is_empty()));
                if !scope_creature_only {
                    return Err(LoweringError::Unsupported(err_tag));
                }
                if clause_is_bare_untyped {
                    clause.any_types = EngineCardTypeMask::CREATURE;
                } else if clause.any_types != EngineCardTypeMask::CREATURE
                    && !clause.required_types.contains(CardType::Creature)
                {
                    return Err(LoweringError::Unsupported(err_tag));
                }
            }
            ast::StatKind::ManaValue => {
                let scope_all = lower_engine_type_mask(scope.all_types);
                let scope_any = lower_engine_type_mask(scope.any_types);
                let scope_forb = lower_engine_type_mask(scope.forbidden_types);
                let (expected_any, expected_req) = if !scope_any.is_empty() {
                    (scope_any, scope_all)
                } else if !scope_all.is_empty() {
                    if scope_all.bits().count_ones() == 1 {
                        (scope_all, EngineCardTypeMask::EMPTY)
                    } else {
                        let helper_any = if scope_all.contains(CardType::Creature) {
                            EngineCardTypeMask::CREATURE
                        } else if scope_all.contains(CardType::Planeswalker) {
                            EngineCardTypeMask::PLANESWALKER
                        } else if scope_all.contains(CardType::Battle) {
                            EngineCardTypeMask::BATTLE
                        } else {
                            EngineCardTypeMask::EMPTY
                        };
                        (helper_any, scope_all)
                    }
                } else if scope.any_permanent {
                    (EngineCardTypeMask::PERMANENT, EngineCardTypeMask::EMPTY)
                } else {
                    return Err(LoweringError::Unsupported(err_tag));
                };
                let nonland_greatest_mv_exact = greatest
                    && clause.any_types == expected_any
                    && clause.required_types == expected_req
                    && clause.forbidden_types == EngineCardTypeMask::LAND
                    && scope_forb.is_empty();
                if clause_is_bare_untyped {
                    clause.any_types = expected_any;
                    clause.required_types = expected_req;
                    clause.forbidden_types = scope_forb;
                } else if !nonland_greatest_mv_exact
                    && (clause.any_types != expected_any
                        || clause.required_types != expected_req
                        || clause.forbidden_types != scope_forb)
                {
                    return Err(LoweringError::Unsupported(err_tag));
                }
            }
            ast::StatKind::Loyalty => return Err(LoweringError::Unsupported(err_tag)),
        }

        resolved_scope_flag
    };

    clause.flags = clause.flags.union(flag).union(scope_flag);
    Ok(())
}

fn apply_predicates_to_clause(
    clause: &mut ObjectClause,
    pending_blocking_or_blocked_by: &mut bool,
    predicates: &[v2::FilterPredicate],
    filter_zones: &[v2::ZoneRef],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Vec<ObjectClause>> {
    let mut deferred_any_of: Vec<&[v2::ObjectFilter]> = Vec::new();
    let mut deferred_exclude_basic_land = false;
    let mut deferred_attached_to_creature_or_land = false;
    let mut deferred_attacked_or_blocked_this_turn = false;
    let mut deferred_or_colorless_over_snow = false;
    let mut deferred_or_colorless_over_colored_mana = false;
    let mut deferred_flag_disjunctions: Vec<(ObjectFilterFlags, ObjectFilterFlags)> = Vec::new();
    let mut deferred_color_disjunctions: Vec<(ObjectColorFilter, ObjectColorFilter)> = Vec::new();
    let mut deferred_demorgan_excludes: Vec<Vec<v2::ObjectFilter>> = Vec::new();

    for pred in predicates {
        match pred {
            v2::FilterPredicate::AnyOf(subs) => {
                deferred_any_of.push(subs.as_slice());
            }
            v2::FilterPredicate::IsAttachedHost => {
                clause.source_relation = SourceRelation::AttachedToSelf;
            }
            v2::FilterPredicate::AttachedTo(subj) => match subj.as_ref() {
                v2::SubjectRef::SelfObject
                | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource) => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::ATTACHED_TO_SOURCE);
                }
                v2::SubjectRef::Player(v2::PlayerRef::You) => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::ATTACHED_TO_CONTROLLER);
                }
                v2::SubjectRef::Player(v2::PlayerRef::EnchantedPlayer) => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::ATTACHED_TO_ENCHANTED_PLAYER);
                }
                v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                    if ctx.attached_host_antecedent =>
                {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::ATTACHED_TO_ENCHANTED_PLAYER);
                }
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
                    if ctx.attached_host_antecedent
                        && !ctx.has_object_target
                        && ctx.last_moved_binding.is_none() =>
                {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::ATTACHED_TO_ENCHANTED_PLAYER);
                }
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::ATTACHED_TO_TARGET);
                }
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EquippedCreature
                    | v2::AnaphoraRef::EnchantedPermanent,
                ) => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::ATTACHED_TO_HOST);
                }
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::SacrificedObject
                    | v2::AnaphoraRef::ExiledObject
                    | v2::AnaphoraRef::DestroyedObject
                    | v2::AnaphoraRef::DiscardedObject
                    | v2::AnaphoraRef::TheExiledCard,
                ) => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::ATTACHED_TO_LAST_MOVED);
                }
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::RevealedCard | v2::AnaphoraRef::ChosenObject,
                ) if ctx.last_moved_binding.is_some() => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::ATTACHED_TO_LAST_MOVED);
                }
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::ThoseCreatures,
                ) => {
                    let flag = if let Some(binding) = ctx.in_loop_object {
                        if binding == BindingId::LOOP_OBJECT {
                            ObjectFilterFlags::ATTACHED_TO_LOOP_OBJECT
                        } else {
                            return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
                        }
                    } else if ctx.last_moved_binding.is_some() {
                        ObjectFilterFlags::ATTACHED_TO_LAST_MOVED
                    } else if ctx.has_object_target {
                        ObjectFilterFlags::ATTACHED_TO_TARGET
                    } else if ctx.attached_host_antecedent {
                        ObjectFilterFlags::ATTACHED_TO_HOST
                    } else if ctx.self_antecedent {
                        ObjectFilterFlags::ATTACHED_TO_SOURCE
                    } else if ctx.in_trigger {
                        ObjectFilterFlags::ATTACHED_TO_TRIGGER
                    } else {
                        return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
                    };
                    clause.flags = clause.flags.union(flag);
                }
                v2::SubjectRef::Group(flt)
                | v2::SubjectRef::All(flt)
                | v2::SubjectRef::Each(flt) => {
                    let is_plain_creature_or_land_host = flt.all_types.is_empty()
                        && flt.any_types.0
                            == (ast::CardTypeMask::CREATURE.0 | ast::CardTypeMask::LAND.0)
                        && flt.controller.is_none()
                        && flt.zones.is_empty()
                        && flt.subtypes.is_empty()
                        && is_plain_anchor_count_filter(flt);
                    if is_plain_single_type_host(flt, ast::CardTypeMask::CREATURE) {
                        clause.flags = clause.flags.union(ObjectFilterFlags::ATTACHED_TO_CREATURE);
                    } else if is_plain_controlled_creature_host(flt) {
                        clause.flags = clause
                            .flags
                            .union(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_CREATURE);
                    } else if is_plain_single_type_host(flt, ast::CardTypeMask::LAND) {
                        clause.flags = clause.flags.union(ObjectFilterFlags::ATTACHED_TO_LAND);
                    } else if is_plain_creature_or_land_host {
                        deferred_attached_to_creature_or_land = true;
                    } else if clause.flags.contains(ObjectFilterFlags::ENCHANTED)
                        && is_plain_aura_attachment_filter(flt)
                        && flt.controller.is_none()
                    {
                        // Unconstrained "enchanted by an Aura" is already encoded by `ENCHANTED`.
                    } else if clause.flags.contains(ObjectFilterFlags::ENCHANTED)
                        && is_plain_aura_attachment_filter(flt)
                        && flt.controller == Some(ast::ControllerRelation::You)
                    {
                        clause.flags = clause
                            .flags
                            .union(ObjectFilterFlags::ENCHANTED_BY_CONTROLLER_AURA);
                    } else if clause.flags.contains(ObjectFilterFlags::EQUIPPED)
                        && is_plain_equipment_filter(flt)
                        && flt.controller.is_none()
                    {
                        // Unconstrained "equipped by an Equipment" is already encoded by `EQUIPPED`.
                    } else if clause.flags.contains(ObjectFilterFlags::EQUIPPED)
                        && is_plain_legendary_equipment_filter(flt)
                        && flt.controller.is_none()
                    {
                        clause.flags = clause
                            .flags
                            .union(ObjectFilterFlags::HAS_LEGENDARY_EQUIPMENT_ATTACHED);
                    } else if is_plain_controlled_permanent_filter(flt) {
                        clause.flags = clause
                            .flags
                            .union(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_PERMANENT);
                    } else if is_plain_any_permanent_host(flt) {
                        clause.flags = clause
                            .flags
                            .union(ObjectFilterFlags::ATTACHED_TO_ANY_PERMANENT);
                    } else if clause.attached_host.is_none()
                        && let Ok(EngineObjectFilter::Clause(host_clause)) =
                            lower_object_filter(flt, ctx)
                        && let Some(host_filter) =
                            spellwake_engine::program::AttachedHostFilter::from_clause(host_clause)
                    {
                        clause.attached_host = Some(host_filter);
                    } else {
                        return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
                    }
                }
                v2::SubjectRef::Compound(parts)
                | v2::SubjectRef::CompoundChoice { items: parts, .. }
                    if parts.len() == 2 =>
                {
                    let is_host_type = |s: &v2::SubjectRef, mask: ast::CardTypeMask| {
                        matches!(
                            s,
                            v2::SubjectRef::Group(flt)
                                | v2::SubjectRef::All(flt)
                                | v2::SubjectRef::Each(flt)
                                if is_plain_single_type_host(flt, mask)
                        )
                    };
                    if (is_host_type(&parts[0], ast::CardTypeMask::CREATURE)
                        && is_host_type(&parts[1], ast::CardTypeMask::LAND))
                        || (is_host_type(&parts[0], ast::CardTypeMask::LAND)
                            && is_host_type(&parts[1], ast::CardTypeMask::CREATURE))
                    {
                        deferred_attached_to_creature_or_land = true;
                    } else {
                        return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
                    }
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
                }
            },
            v2::FilterPredicate::HasAttached(att_flt) => {
                if clause.attached_host.is_none()
                    && let Ok(EngineObjectFilter::Clause(att_clause)) =
                        lower_object_filter(att_flt, ctx)
                    && let Some(att_filter) =
                        spellwake_engine::program::AttachedHostFilter::from_attachment_clause(
                            att_clause,
                        )
                {
                    clause.attached_host = Some(att_filter);
                } else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:has-attached"));
                }
            }
            v2::FilterPredicate::SharesPropertyWith {
                property,
                reference,
                negated,
            } => {
                apply_shares_property(clause, *property, reference, *negated, filter_zones, ctx)?;
            }
            v2::FilterPredicate::AffectedByPriorAction(kind) => match kind {
                v2::PriorActionKind::ExiledThisWay
                | v2::PriorActionKind::SacrificedThisWay
                | v2::PriorActionKind::DestroyedThisWay
                | v2::PriorActionKind::DiscardedThisWay
                | v2::PriorActionKind::RevealedThisWay
                | v2::PriorActionKind::ReturnedThisWay
                | v2::PriorActionKind::MilledThisWay
                | v2::PriorActionKind::SearchedThisWay
                | v2::PriorActionKind::CreatedThisWay
                | v2::PriorActionKind::ShuffledThisWay
                | v2::PriorActionKind::PutIntoHandThisWay => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                }
                v2::PriorActionKind::ChosenThisWay
                | v2::PriorActionKind::TappedThisWay
                | v2::PriorActionKind::ThatMany
                | v2::PriorActionKind::GoadedThisWay
                | v2::PriorActionKind::GainedControlThisWay
                | v2::PriorActionKind::PhasedOutThisWay
                | v2::PriorActionKind::CounteredThisWay
                | v2::PriorActionKind::BecameCreatureThisWay
                | v2::PriorActionKind::DealtDamageThisWay
                | v2::PriorActionKind::DamagePreventedThisWay
                    if ctx.last_moved_binding.is_some() =>
                {
                    clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                }
                v2::PriorActionKind::TappedThisWay if ctx.last_tapped_cost => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                }
                v2::PriorActionKind::TappedThisWay if ctx.in_trigger => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::CREWED_SOURCE_THIS_TURN);
                }
                v2::PriorActionKind::ChosenThisWay => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::ALREADY_CHOSEN);
                }
                v2::PriorActionKind::NotChosenThisWay => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::NOT_CHOSEN_THIS_WAY);
                }
                v2::PriorActionKind::DieRollResult => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::COIN_FLIP_TAILS_THIS_WAY);
                }
                v2::PriorActionKind::CastThisWay => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::WAS_CAST);
                }
                v2::PriorActionKind::PlayedOrCastThisWay if ctx.last_moved_binding.is_some() => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                }
                v2::PriorActionKind::DealtDamageThisWay if ctx.last_damage_was_self => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN);
                }
                v2::PriorActionKind::DealtDamageThisWay if ctx.has_object_target => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::DEALT_DAMAGE_BY_TARGET_THIS_TURN);
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:prior-action-kind",
                    ));
                }
            },
            v2::FilterPredicate::Exclude(_) if is_no_abilities_predicate(pred) => {
                clause.flags = clause.flags.union(ObjectFilterFlags::NO_ABILITIES);
            }
            v2::FilterPredicate::Exclude(subj) => {
                apply_excluded_subject_to_clause(
                    clause,
                    subj,
                    &mut deferred_exclude_basic_land,
                    &mut deferred_flag_disjunctions,
                    &mut deferred_color_disjunctions,
                    &mut deferred_demorgan_excludes,
                    ctx,
                )?;
            }
            v2::FilterPredicate::HasCounterKind(ck) => match ck {
                v2::CounterKind::Any => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::WITH_ANY_COUNTER);
                }
                v2::CounterKind::PlusOnePlusOne => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER);
                }
                v2::CounterKind::MinusOneMinusOne => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER);
                }
                other => {
                    let kind = lower_counter_kind(other)?;
                    if let Some(existing) = clause.required_counter_kind {
                        if existing != kind {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:multiple-counter-kinds",
                            ));
                        }
                    } else {
                        clause.required_counter_kind = Some(kind);
                    }
                }
            },
            v2::FilterPredicate::HasNamedAbility(kw) => {
                let atom = resolve_required_keyword_atom(*kw)?;
                *clause = apply_required_keyword_atom(*clause, atom).map_err(|err| match err {
                    LoweringError::Unsupported("v2:filter:keyword-conflict") => {
                        LoweringError::Unsupported("v2:filter:pred:multiple-keywords")
                    }
                    other => other,
                })?;
            }
            v2::FilterPredicate::NotOwnedByController => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::NOT_OWNED_BY_CONTROLLER);
            }
            v2::FilterPredicate::HasBasicLandType => {
                clause.flags = clause.flags.union(ObjectFilterFlags::HAS_BASIC_LAND_TYPE);
            }
            v2::FilterPredicate::OfChosenColor => {
                if let Some(slot) = ctx.color_loop_binding {
                    clause.bound_color_filter = Some(slot);
                } else {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR);
                }
            }
            v2::FilterPredicate::OfChosenCreatureType => {
                if ctx.chooses_entry_card_type || ctx.has_chosen_card_type_in_body {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::MATCHES_CHOSEN_CARD_TYPE);
                } else {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE);
                }
            }
            v2::FilterPredicate::OfChosenPlaneswalkerType => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE);
            }
            v2::FilterPredicate::OfChosenName => {
                clause.flags = clause.flags.union(ObjectFilterFlags::MATCHES_CHOSEN_NAME);
            }
            v2::FilterPredicate::NamedSelf => {
                clause.source_relation = match clause.source_relation {
                    SourceRelation::Any | SourceRelation::SharingNameWithAbilitySource => {
                        SourceRelation::SharingNameWithAbilitySource
                    }
                    SourceRelation::OtherThanAbilitySource
                    | SourceRelation::OtherThanTriggerSource
                    | SourceRelation::OtherThanAbilitySourceSharingName => {
                        SourceRelation::OtherThanAbilitySourceSharingName
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:filter:pred:conflicting-named-self",
                        ));
                    }
                };
            }
            v2::FilterPredicate::Named(name) => {
                let key = ExactNameKey::from_name(name)
                    .ok_or(LoweringError::Unsupported("v2:filter:pred:invalid-name"))?;
                if let Some(existing) = clause.exact_name() {
                    if existing != key {
                        if let Some(partner) = ctx.meld_partner_name.as_deref()
                            && let Some(partner_key) = ExactNameKey::from_name(partner)
                        {
                            clause.name_or_draft = Some(
                                spellwake_engine::program::ExactNameOrDraft::Exact(partner_key),
                            );
                        } else {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:multiple-names",
                            ));
                        }
                    }
                } else if clause.name_or_draft.is_some() {
                    return Err(LoweringError::Unsupported("v2:filter:pred:multiple-names"));
                } else {
                    clause.name_or_draft =
                        Some(spellwake_engine::program::ExactNameOrDraft::Exact(key));
                }
            }
            v2::FilterPredicate::NameContains(substr) => {
                let key = NameSubstringKey::from_substring(substr).ok_or(
                    LoweringError::Unsupported("v2:filter:pred:invalid-name-contains"),
                )?;
                if let Some(existing) = clause.name_contains {
                    if existing != key {
                        return Err(LoweringError::Unsupported(
                            "v2:filter:pred:multiple-name-contains",
                        ));
                    }
                } else {
                    clause.name_contains = Some(key);
                }
            }
            v2::FilterPredicate::DealtDamageBySelfThisTurn => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN);
            }
            v2::FilterPredicate::OwnedAndControlledByYou => {
                clause.controller = ControllerFilter::You;
                clause.owner = ControllerFilter::OwnerYou;
            }
            v2::FilterPredicate::NthSpellCastThisTurn(ordinal) => {
                if *ordinal == 0 || clause.turn_history.is_some() {
                    return Err(LoweringError::Unsupported("v2:filter:pred:nth-spell"));
                }
                let card_types = clause.required_types.union(clause.any_types);
                let subtype = match clause.subtypes {
                    SubtypeFilter::Any => None,
                    SubtypeFilter::Has(id) => Some(id),
                    _ => return Err(LoweringError::Unsupported("v2:filter:pred:nth-spell")),
                };
                clause.turn_history = Some(
                    spellwake_engine::program::ObjectTurnHistory::NthSpellCastThisTurn {
                        ordinal: *ordinal,
                        card_types,
                        subtype,
                    },
                );
            }
            v2::FilterPredicate::TargetsSubject(subj) => {
                apply_combat_targets_subject(clause, pending_blocking_or_blocked_by, subj, ctx)?;
            }
            v2::FilterPredicate::FromSource(host_flt) => {
                if clause.attached_host.is_none()
                    && let Ok(EngineObjectFilter::Clause(host_clause)) =
                        lower_object_filter(host_flt, ctx)
                    && let Some(host_filter) =
                        spellwake_engine::program::AttachedHostFilter::from_clause(host_clause)
                {
                    clause.attached_host = Some(host_filter);
                } else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:from-source"));
                }
            }
            v2::FilterPredicate::AttackedPlayerThisTurn(player) => {
                if clause.combat == CombatFilter::Attacking {
                    clause.combat = match player {
                        v2::PlayerRef::You => CombatFilter::AttackingController,
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            CombatFilter::AttackingOpponent
                        }
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                            CombatFilter::AttackingPlayer
                        }
                        v2::PlayerRef::ThatPlayer
                            if ctx.in_trigger && ctx.trigger_has_participant =>
                        {
                            CombatFilter::AttackingRelatedPlayer
                        }
                        v2::PlayerRef::HighestLifePlayer if clause.turn_history.is_none() => {
                            clause.turn_history = Some(
                                spellwake_engine::program::ObjectTurnHistory::AttackingMostLifePlayer,
                            );
                            CombatFilter::AttackingPlayer
                        }
                        v2::PlayerRef::OpponentWithMostLife if clause.turn_history.is_none() => {
                            clause.turn_history = Some(
                                spellwake_engine::program::ObjectTurnHistory::AttackingOpponentWithMostLife,
                            );
                            CombatFilter::AttackingOpponent
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:attacked-player-this-turn",
                            ));
                        }
                    };
                } else if clause.combat == CombatFilter::Any {
                    match player {
                        v2::PlayerRef::You => {
                            clause.flags = clause
                                .flags
                                .union(ObjectFilterFlags::ATTACKED_CONTROLLER_THIS_TURN);
                        }
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            clause.flags = clause
                                .flags
                                .union(ObjectFilterFlags::ATTACKED_OPPONENT_THIS_TURN);
                        }
                        v2::PlayerRef::ThatPlayer
                            if ctx.in_loop_player && clause.turn_history.is_none() =>
                        {
                            clause.turn_history = Some(
                                spellwake_engine::program::ObjectTurnHistory::AttackedLoopPlayer,
                            );
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:attacked-player-this-turn",
                            ));
                        }
                    }
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:attacked-player-this-turn",
                    ));
                }
            }
            v2::FilterPredicate::DealtDamageToPlayerThisTurn(player) => match player {
                v2::PlayerRef::You => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::DEALT_DAMAGE_TO_CONTROLLER_THIS_TURN);
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer
                    if clause.turn_history.is_none() =>
                {
                    clause.turn_history = Some(
                        spellwake_engine::program::ObjectTurnHistory::DealtDamageToPlayerThisTurn {
                            combat_only: false,
                        },
                    );
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:dealt-damage-to-player-this-turn",
                    ));
                }
            },
            v2::FilterPredicate::FromOutsideHand => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::CAST_FROM_OUTSIDE_HAND);
            }
            v2::FilterPredicate::NotCastFromHand => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:not-cast-from-hand",
                ));
            }
            v2::FilterPredicate::NotManaAbility => {
                clause.flags = clause.flags.union(ObjectFilterFlags::WITHOUT_MANA_ABILITY);
            }
            v2::FilterPredicate::HasManaAbility => {
                clause.flags = clause.flags.union(ObjectFilterFlags::HAS_MANA_ABILITY);
            }
            v2::FilterPredicate::HasNameSticker => {
                clause.required_sticker_kind =
                    Some(spellwake_engine::program::StickerKindFilter::Name);
            }
            v2::FilterPredicate::AmongPriorCards => {
                if ctx.last_moved_binding.is_some() {
                    clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                } else if clause.controller != ControllerFilter::Any || !filter_zones.is_empty() {
                    // Already scoped to controlled permanents or an explicit physical zone
                    // (e.g. "from among permanents they control").
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:among-prior-cards",
                    ));
                }
            }
            v2::FilterPredicate::OfChosenPlayer(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:of-chosen-player",
                ));
            }
            v2::FilterPredicate::ManaCostIn(costs) => {
                if costs.is_empty() || clause.mana_value != ManaValueFilter::Any {
                    return Err(LoweringError::Unsupported("v2:filter:pred:mana-cost-in"));
                }
                let mut generics: Vec<u8> = Vec::with_capacity(costs.len());
                for mc in costs {
                    if mc.symbols.is_empty() {
                        return Err(LoweringError::Unsupported("v2:filter:pred:mana-cost-in"));
                    }
                    let mut sum: u16 = 0;
                    for sym in &mc.symbols {
                        match sym {
                            v2::ManaSymbol::Generic(n) => {
                                sum = sum.saturating_add(*n);
                            }
                            _ => {
                                return Err(LoweringError::Unsupported(
                                    "v2:filter:pred:mana-cost-in",
                                ));
                            }
                        }
                    }
                    let Ok(val) = u8::try_from(sum) else {
                        return Err(LoweringError::Unsupported("v2:filter:pred:mana-cost-in"));
                    };
                    generics.push(val);
                }
                generics.sort_unstable();
                generics.dedup();
                let min = generics[0];
                let max = *generics.last().expect("non-empty costs");
                let contiguous = usize::from(max - min) + 1 == generics.len();
                if !contiguous {
                    return Err(LoweringError::Unsupported("v2:filter:pred:mana-cost-in"));
                }
                clause.mana_value = ManaValueFilter::ExactGenericOnly { min, max };
            }
            v2::FilterPredicate::InChosenPile => {
                return Err(LoweringError::Unsupported("v2:filter:pred:in-chosen-pile"));
            }
            v2::FilterPredicate::DrawnThisTurn => {
                clause.flags = clause.flags.union(ObjectFilterFlags::DRAWN_THIS_TURN);
            }
            v2::FilterPredicate::KickedWith(_) => {
                return Err(LoweringError::Unsupported("v2:filter:pred:kicked-with"));
            }
            v2::FilterPredicate::GreatestStat { stat, scope } => {
                apply_greatest_or_least_stat(
                    clause,
                    *stat,
                    true,
                    scope,
                    filter_zones,
                    predicates.len() > 1,
                    ctx,
                )?;
            }
            v2::FilterPredicate::LeastStat { stat, scope } => {
                apply_greatest_or_least_stat(
                    clause,
                    *stat,
                    false,
                    scope,
                    filter_zones,
                    predicates.len() > 1,
                    ctx,
                )?;
            }
            v2::FilterPredicate::Modal => {
                if clause.dynamic_stat_bound.is_some() {
                    return Err(LoweringError::Unsupported("v2:filter:pred:modal"));
                }
                clause.dynamic_stat_bound = Some(spellwake_engine::program::DynamicStatBound {
                    stat: spellwake_engine::program::FilterStatKind::IsModal,
                    op: Comparison::GreaterOrEqual,
                    value: spellwake_engine::program::DynamicBoundValue::Const(1),
                });
            }
            v2::FilterPredicate::SameController => {
                if ctx.has_object_target
                    && matches!(
                        clause.controller,
                        ControllerFilter::Any
                            | ControllerFilter::Opponent
                            | ControllerFilter::FirstTargetController
                    )
                {
                    clause.controller = ControllerFilter::FirstTargetController;
                } else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:same-controller"));
                }
            }
            v2::FilterPredicate::ControlledByDifferentPlayers => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:different-controllers",
                ));
            }
            v2::FilterPredicate::OfThatColor => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::MATCHES_CHOSEN_EFFECT_COLOR);
            }
            v2::FilterPredicate::LesserManaValue { or_equal } => {
                if clause.mana_value != ManaValueFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-mana-value-bounds",
                    ));
                }
                let anchor = if ctx.has_object_target {
                    DynamicStatAnchor::TargetManaValue
                } else if ctx.last_moved_binding.is_some() {
                    DynamicStatAnchor::LastMovedManaValue
                } else if ctx.in_trigger {
                    DynamicStatAnchor::TriggerSubjectManaValue
                } else {
                    DynamicStatAnchor::SourceManaValue
                };
                let op = if *or_equal {
                    Comparison::LessOrEqual
                } else {
                    Comparison::Less
                };
                clause.mana_value = ManaValueFilter::CompareAnchor { op, anchor };
            }
            // --- Stage 4B Pillar 5 ---
            v2::FilterPredicate::ManaValueParity { odd } => {
                let target = if *odd {
                    ManaValueFilter::Odd
                } else {
                    ManaValueFilter::Even
                };
                if clause.mana_value == ManaValueFilter::Any || clause.mana_value == target {
                    clause.mana_value = target;
                } else if !ctx.in_trigger {
                    let flag = if *odd {
                        ObjectFilterFlags::ODD_MANA_VALUE
                    } else {
                        ObjectFilterFlags::EVEN_MANA_VALUE
                    };
                    clause.flags = clause.flags.union(flag);
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-mana-value-bounds",
                    ));
                }
            }
            v2::FilterPredicate::Prepared => {
                clause.flags = clause.flags.union(ObjectFilterFlags::PREPARED);
            }
            v2::FilterPredicate::DealtDamageToPlayer {
                player,
                combat_only,
            } => {
                if *player == v2::PlayerRef::You {
                    clause.flags = clause.flags.union(if *combat_only {
                        ObjectFilterFlags::DEALT_COMBAT_DAMAGE_TO_CONTROLLER_THIS_TURN
                    } else {
                        ObjectFilterFlags::DEALT_DAMAGE_TO_CONTROLLER_THIS_TURN
                    });
                } else if matches!(player, v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer)
                    && clause.turn_history.is_none()
                {
                    clause.turn_history = Some(
                        spellwake_engine::program::ObjectTurnHistory::DealtDamageToPlayerThisTurn {
                            combat_only: *combat_only,
                        },
                    );
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:dealt-damage-to-player",
                    ));
                }
            }
            v2::FilterPredicate::WithActivatedAbility { non_mana_only } => {
                clause.flags = clause.flags.union(if *non_mana_only {
                    ObjectFilterFlags::HAS_ACTIVATED_NON_MANA_ABILITY
                } else {
                    ObjectFilterFlags::HAS_ACTIVATED_ABILITY
                });
            }
            v2::FilterPredicate::AttackingTarget(subj) => {
                if !matches!(clause.combat, CombatFilter::Any | CombatFilter::Attacking) {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:attacking-target",
                    ));
                }
                clause.combat = match subj.as_ref() {
                    v2::SubjectRef::Group(inner)
                        if clause.combat == CombatFilter::Attacking
                            && is_bare_blocking_combat_filter(inner) =>
                    {
                        CombatFilter::AttackingOrBlocking
                    }
                    v2::SubjectRef::Group(inner)
                    | v2::SubjectRef::All(inner)
                    | v2::SubjectRef::Each(inner)
                        if is_plain_single_type_host(inner, ast::CardTypeMask::BATTLE) =>
                    {
                        CombatFilter::AttackingBattle
                    }
                    v2::SubjectRef::Player(v2::PlayerRef::You) => CombatFilter::AttackingController,
                    v2::SubjectRef::Player(v2::PlayerRef::ItsOwner) => CombatFilter::AttackingOwner,
                    v2::SubjectRef::Player(
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
                    ) => CombatFilter::AttackingOpponent,
                    v2::SubjectRef::Player(
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
                    ) => CombatFilter::AttackingPlayer,
                    v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                    | v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
                        if ctx.in_loop_player =>
                    {
                        clause.flags = clause.flags.union(ObjectFilterFlags::ATTACKING_LOOP_PLAYER);
                        CombatFilter::Any
                    }
                    v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                        if ctx.in_trigger && ctx.trigger_has_participant =>
                    {
                        CombatFilter::AttackingRelatedPlayer
                    }
                    v2::SubjectRef::Compound(parts)
                    | v2::SubjectRef::CompoundChoice { items: parts, .. }
                        if parts.len() == 2 =>
                    {
                        let (a, b) = (&parts[0], &parts[1]);
                        if (matches!(a, v2::SubjectRef::Player(v2::PlayerRef::You))
                            && is_plain_planeswalker_controlled_by(b, true))
                            || (matches!(b, v2::SubjectRef::Player(v2::PlayerRef::You))
                                && is_plain_planeswalker_controlled_by(a, true))
                        {
                            CombatFilter::AttackingControllerOrPlaneswalker
                        } else if (matches!(a, v2::SubjectRef::Player(v2::PlayerRef::ItsOwner))
                            && is_plain_owner_attackable_permanent(b))
                            || (matches!(b, v2::SubjectRef::Player(v2::PlayerRef::ItsOwner))
                                && is_plain_owner_attackable_permanent(a))
                        {
                            clause.flags = clause
                                .flags
                                .union(ObjectFilterFlags::ATTACKING_OWNER_OR_OWNED_PERMANENT);
                            CombatFilter::Any
                        } else if (matches!(
                            a,
                            v2::SubjectRef::Player(
                                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
                            )
                        ) && is_plain_planeswalker_controlled_by_opponent_or_them(b))
                            || (matches!(
                                b,
                                v2::SubjectRef::Player(
                                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
                                )
                            ) && is_plain_planeswalker_controlled_by_opponent_or_them(a))
                        {
                            CombatFilter::AttackingOpponentOrPlaneswalker
                        } else if (matches!(
                            a,
                            v2::SubjectRef::Player(
                                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
                            )
                        ) && is_plain_opponent_attackable_permanent(b))
                            || (matches!(
                                b,
                                v2::SubjectRef::Player(
                                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
                                )
                            ) && is_plain_opponent_attackable_permanent(a))
                        {
                            CombatFilter::AttackingOpponentOrPermanent
                        } else {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:attacking-target",
                            ));
                        }
                    }
                    v2::SubjectRef::Compound(parts) if parts.len() == 3 => {
                        let has_opp = parts.iter().any(|p| {
                            matches!(
                                p,
                                v2::SubjectRef::Player(
                                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
                                )
                            )
                        });
                        let other_ok = parts
                            .iter()
                            .filter(|p| {
                                !matches!(
                                    p,
                                    v2::SubjectRef::Player(
                                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
                                    )
                                )
                            })
                            .all(is_plain_opponent_attackable_permanent);
                        if has_opp && other_ok {
                            CombatFilter::AttackingOpponentOrPermanent
                        } else {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:attacking-target",
                            ));
                        }
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:filter:pred:attacking-target",
                        ));
                    }
                };
            }
            v2::FilterPredicate::BlockingTarget(subj) => {
                if !matches!(clause.combat, CombatFilter::Any | CombatFilter::Blocking) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:blocking-target"));
                }
                clause.combat = if is_self_combat_ref(subj, ctx) {
                    CombatFilter::BlockingSource
                } else if is_attached_host_combat_ref(subj, ctx) {
                    CombatFilter::BlockingAttachedHost
                } else if is_target_combat_ref(subj, ctx) {
                    CombatFilter::BlockingTarget
                } else if is_trigger_combat_ref(subj, ctx) {
                    CombatFilter::BlockingTrigger
                } else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:blocking-target"));
                };
            }
            v2::FilterPredicate::BlockedByTarget(subj) => {
                if clause.combat == CombatFilter::BlockedBySource && is_self_combat_ref(subj, ctx) {
                    // Already encoded by `CombatState::BlockedBySelf` on the same filter.
                } else if clause.combat == CombatFilter::BlockedByAttachedHost
                    && is_attached_host_combat_ref(subj, ctx)
                {
                    // Already encoded by an earlier `BlockedByTarget` for the attached host.
                } else if !matches!(clause.combat, CombatFilter::Any | CombatFilter::Blocked) {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:blocked-by-target",
                    ));
                } else if ctx.is_spell_body
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                        )
                    )
                {
                    clause.combat = CombatFilter::Any;
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::BLOCKED_BY_TARGET_THIS_TURN);
                } else if is_self_combat_ref(subj, ctx) {
                    clause.combat = CombatFilter::BlockedBySource;
                } else if is_attached_host_combat_ref(subj, ctx) {
                    clause.combat = CombatFilter::BlockedByAttachedHost;
                } else if is_target_combat_ref(subj, ctx) {
                    clause.combat = CombatFilter::BlockedByTarget;
                } else if is_plural_target_combat_ref(subj, ctx)
                    || (ctx.has_object_target
                        && matches!(
                            subj.as_ref(),
                            v2::SubjectRef::TargetObject {
                                count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                                ..
                            }
                        ))
                {
                    clause.combat = CombatFilter::Any;
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::BLOCKED_BY_TARGET_THIS_TURN);
                } else if is_trigger_combat_ref(subj, ctx) {
                    clause.combat = CombatFilter::BlockedByTrigger;
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:blocked-by-target",
                    ));
                }
            }
            v2::FilterPredicate::SharesAnyCardTypeWith(reference) => {
                apply_shares_property(
                    clause,
                    v2::SharedProperty::CardType,
                    reference,
                    false,
                    filter_zones,
                    ctx,
                )?;
            }
            v2::FilterPredicate::MinCounters { kind, count } => {
                if *count == 0 {
                    return Err(LoweringError::Unsupported("v2:filter:pred:min-counters"));
                }
                if *count == 1 {
                    match kind {
                        None | Some(v2::CounterKind::Any) => {
                            clause.flags = clause.flags.union(ObjectFilterFlags::WITH_ANY_COUNTER);
                        }
                        Some(v2::CounterKind::PlusOnePlusOne) => {
                            clause.flags =
                                clause.flags.union(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER);
                        }
                        Some(v2::CounterKind::MinusOneMinusOne) => {
                            clause.flags = clause
                                .flags
                                .union(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER);
                        }
                        Some(other) => {
                            let ck = lower_counter_kind(other)?;
                            if let Some(existing) = clause.required_counter_kind {
                                if existing != ck {
                                    return Err(LoweringError::Unsupported(
                                        "v2:filter:pred:multiple-counter-kinds",
                                    ));
                                }
                            } else {
                                clause.required_counter_kind = Some(ck);
                            }
                        }
                    }
                } else {
                    let Some(k) = kind.as_ref() else {
                        return Err(LoweringError::Unsupported("v2:filter:pred:min-counters"));
                    };
                    let Ok(min_u8) = u8::try_from(*count) else {
                        return Err(LoweringError::Unsupported("v2:filter:pred:min-counters"));
                    };
                    let ck = lower_counter_kind(k)?;
                    if let Some(existing) = clause.required_counter_kind
                        && existing != ck
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:filter:pred:multiple-counter-kinds",
                        ));
                    }
                    clause.required_counter_kind = Some(ck);
                    clause.required_counter_min = clause.required_counter_min.max(min_u8);
                }
            }
            v2::FilterPredicate::ControlledByPlayerRef(player) => match player {
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {}
                v2::PlayerRef::ChosenPlayer => {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::CONTROLLED_BY_CHOSEN_PLAYER);
                }
                v2::PlayerRef::ActivePlayer
                | v2::PlayerRef::PlayerWhoseTurnItIs
                | v2::PlayerRef::AttackingPlayer => {
                    if clause.controller == ControllerFilter::Any
                        || clause.controller == ControllerFilter::ActivePlayer
                    {
                        clause.controller = ControllerFilter::ActivePlayer;
                    } else {
                        clause.flags = clause
                            .flags
                            .union(ObjectFilterFlags::CONTROLLED_BY_ACTIVE_PLAYER);
                    }
                }
                _ => {
                    let ctrl = match player {
                        v2::PlayerRef::You => ControllerFilter::You,
                        v2::PlayerRef::YourTeam => ControllerFilter::YourTeam,
                        v2::PlayerRef::TargetPlayersTeam => ControllerFilter::TargetPlayersTeam,
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            ControllerFilter::Opponent
                        }
                        v2::PlayerRef::TargetPlayer => ControllerFilter::TargetPlayer,
                        v2::PlayerRef::TargetOpponent => ControllerFilter::TargetOpponent,
                        v2::PlayerRef::AnyOtherPlayer | v2::PlayerRef::EachOtherPlayer => {
                            ControllerFilter::NotYou
                        }
                        v2::PlayerRef::DefendingPlayer => ControllerFilter::DefendingPlayer,
                        v2::PlayerRef::EnchantedPlayer => ControllerFilter::EnchantedPlayer,
                        v2::PlayerRef::ChallengeDeck(
                            v2::ChallengeDeckPlayer::Heroes | v2::ChallengeDeckPlayer::EachHero,
                        ) => ControllerFilter::ChallengeHeroes,
                        v2::PlayerRef::ChallengeDeck(_) => ControllerFilter::ChallengeDeck,
                        v2::PlayerRef::PlayerToYourLeft => ControllerFilter::PlayerToLeft,
                        v2::PlayerRef::PlayerToYourRight => ControllerFilter::PlayerToRight,
                        v2::PlayerRef::PlayerToTheirLeft if ctx.in_loop_player => {
                            ControllerFilter::PlayerToLeftOfLoopPlayer
                        }
                        v2::PlayerRef::PlayerToTheirRight if ctx.in_loop_player => {
                            ControllerFilter::PlayerToRightOfLoopPlayer
                        }
                        v2::PlayerRef::NextPlayerInChosenDirection => {
                            let Some(slot) = ctx.bindings.last_chosen_direction else {
                                return Err(LoweringError::Unsupported(
                                    "v2:filter:pred:controlled-by-player-ref",
                                ));
                            };
                            ControllerFilter::NextPlayerInDirection(slot)
                        }
                        v2::PlayerRef::ThatPlayer => {
                            if ctx.in_trigger && ctx.trigger_has_participant {
                                ControllerFilter::RelatedPlayer
                            } else if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer)
                            {
                                ControllerFilter::TargetPlayer
                            } else {
                                return Err(LoweringError::Unsupported(
                                    "v2:filter:pred:controlled-by-player-ref",
                                ));
                            }
                        }
                        v2::PlayerRef::ThatPlayersOpponents
                            if ctx.in_trigger
                                && (ctx.trigger_has_participant
                                    || ctx.trigger_has_object_subject) =>
                        {
                            ControllerFilter::OpponentOf(None)
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:controlled-by-player-ref",
                            ));
                        }
                    };
                    if clause.controller != ControllerFilter::Any && clause.controller != ctrl {
                        return Err(LoweringError::Unsupported(
                            "v2:filter:pred:controlled-by-player-ref",
                        ));
                    }
                    clause.controller = ctrl;
                }
            },
            v2::FilterPredicate::AttackedOrBlockedThisTurn => {
                deferred_attacked_or_blocked_this_turn = true;
            }
            v2::FilterPredicate::ExactColorCount(n) => {
                if !clause.all_colors_required.is_empty()
                    && clause.all_colors_required.len() == usize::from(*n)
                    && clause.color == ObjectColorFilter::Any
                    && clause.exact_colors.is_none()
                {
                    clause.exact_colors = Some(clause.all_colors_required);
                } else {
                    if *n == 5 {
                        clause.flags = clause.flags.union(ObjectFilterFlags::ALL_FIVE_COLORS);
                    } else {
                        let color_filter = match n {
                            0 => ObjectColorFilter::Colorless,
                            1 => ObjectColorFilter::Monocolored,
                            2..=4 => ObjectColorFilter::ColorCount {
                                count: *n,
                                negated: false,
                            },
                            _ => {
                                return Err(LoweringError::Unsupported(
                                    "v2:filter:pred:exact-color-count",
                                ));
                            }
                        };
                        if clause.color != ObjectColorFilter::Any && clause.color != color_filter {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:exact-color-count",
                            ));
                        }
                        clause.color = color_filter;
                    }
                }
            }
            v2::FilterPredicate::NotExactColorCount(n) => {
                let color_filter = if *n == 0 {
                    ObjectColorFilter::Colored
                } else if *n <= 5 {
                    ObjectColorFilter::ColorCount {
                        count: *n,
                        negated: true,
                    }
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:not-exact-color-count",
                    ));
                };
                if clause.color != ObjectColorFilter::Any && clause.color != color_filter {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:not-exact-color-count",
                    ));
                }
                clause.color = color_filter;
            }
            v2::FilterPredicate::PutIntoHandThisWay { actor } => {
                if actor.is_none() {
                    clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:put-into-hand-this-way",
                    ));
                }
            }
            v2::FilterPredicate::DealtDamageBy {
                source,
                combat_only: false,
                this_turn: true,
            } if is_self_named_only_filter(source) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN);
            }
            v2::FilterPredicate::DealtDamageBy {
                source,
                combat_only: false,
                this_turn: false,
            } if is_self_named_only_filter(source) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_GAME);
            }
            v2::FilterPredicate::DealtDamageBy {
                source,
                combat_only: false,
                this_turn: true,
            } if is_attached_host_damage_source_filter(source) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_ATTACHED_HOST_THIS_TURN);
            }
            v2::FilterPredicate::DealtDamageBy {
                source,
                combat_only: false,
                this_turn: true,
            } if ctx.has_object_target
                && matches!(
                    source.predicates.as_slice(),
                    [v2::FilterPredicate::TargetOfSpell]
                ) =>
            {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_TARGET_THIS_TURN);
            }
            v2::FilterPredicate::PreviouslyDealtDamageBy {
                source,
                combat_only: false,
            } if clause
                .flags
                .contains(ObjectFilterFlags::DEALT_DAMAGE_THIS_TURN)
                && is_attached_host_combat_ref(source, ctx) =>
            {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_ATTACHED_HOST_THIS_TURN);
            }
            v2::FilterPredicate::PreviouslyDealtDamageBy {
                source,
                combat_only: false,
            } if is_self_combat_ref(source, ctx) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_GAME);
            }
            v2::FilterPredicate::PreviouslyDealtDamageBy {
                source,
                combat_only: false,
            } if clause
                .flags
                .contains(ObjectFilterFlags::DEALT_DAMAGE_THIS_TURN)
                && is_target_combat_ref(source, ctx) =>
            {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_TARGET_THIS_TURN);
            }
            v2::FilterPredicate::ManaValueOfChosenQuality => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::MANA_VALUE_OF_CHOSEN_QUALITY);
            }
            v2::FilterPredicate::ManaValueOtherThanChosen => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::MANA_VALUE_OTHER_THAN_CHOSEN);
            }
            v2::FilterPredicate::MinCardTypes(n) => {
                clause.min_card_types = Some(clause.min_card_types.map_or(*n, |prev| prev.max(*n)));
            }
            v2::FilterPredicate::MinCreatureTypes(n) => {
                clause.min_creature_types =
                    Some(clause.min_creature_types.map_or(*n, |prev| prev.max(*n)));
            }
            v2::FilterPredicate::DoubleFaced => {
                clause.flags = clause.flags.union(ObjectFilterFlags::DOUBLE_FACED);
            }
            v2::FilterPredicate::Foretold => {
                clause.flags = clause.flags.union(ObjectFilterFlags::FORETOLD);
            }
            v2::FilterPredicate::Plotted => {
                clause.flags = clause.flags.union(ObjectFilterFlags::PLOTTED);
            }
            v2::FilterPredicate::WasTurnedFaceUpThisTurn => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::WAS_TURNED_FACE_UP_THIS_TURN);
            }
            v2::FilterPredicate::PutCountersOnThisTurn {
                by: None | Some(v2::PlayerRef::You),
                kind: None | Some(v2::CounterKind::Any),
            } => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::PUT_COUNTERS_ON_THIS_TURN);
            }
            v2::FilterPredicate::ConvokedSelf => {
                clause.flags = clause.flags.union(ObjectFilterFlags::CONVOKED_SELF);
            }
            v2::FilterPredicate::SaddledSelfThisTurn => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::SADDLED_SELF_THIS_TURN);
            }
            v2::FilterPredicate::FoughtThisTurn => {
                clause.flags = clause.flags.union(ObjectFilterFlags::FOUGHT_THIS_TURN);
            }
            v2::FilterPredicate::AttackingAlone => {
                clause.flags = clause.flags.union(ObjectFilterFlags::ATTACKING_ALONE);
            }
            v2::FilterPredicate::HasMostVotes => {
                clause.flags = clause.flags.union(ObjectFilterFlags::HAS_MOST_VOTES);
            }
            v2::FilterPredicate::ExiledBySourceYouControlled { .. } => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::EXILED_BY_SOURCE_YOU_CONTROLLED);
            }
            v2::FilterPredicate::UsedToCraft => {
                clause.flags = clause.flags.union(ObjectFilterFlags::USED_TO_CRAFT);
            }
            v2::FilterPredicate::SharesAllCardTypes => {
                clause.flags = clause.flags.union(ObjectFilterFlags::SHARES_ALL_CARD_TYPES);
            }
            v2::FilterPredicate::SharesColorWithManaSpent => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::SHARES_COLOR_WITH_MANA_SPENT);
            }
            v2::FilterPredicate::SharesColorWithMostRecentSpell => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::SHARES_COLOR_WITH_MOST_RECENT_SPELL);
            }
            v2::FilterPredicate::SharesColorWithManaProduced => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::SHARES_COLOR_WITH_MANA_PRODUCED);
            }
            v2::FilterPredicate::CouldProduceMana(v2::ManaSymbol::Colorless) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::CAN_PRODUCE_COLORLESS_MANA);
            }
            v2::FilterPredicate::CouldProduceMana(sym) => {
                let Some(mask) = lower_colored_mana_symbol(sym) else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                };
                if clause.can_produce_mana.is_some_and(|prev| prev != mask) {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                }
                clause.can_produce_mana = Some(mask);
            }
            v2::FilterPredicate::CastThisTurn => {
                clause.flags = clause.flags.union(ObjectFilterFlags::CAST_THIS_TURN);
            }
            v2::FilterPredicate::CastByPlayerThisTurn(player) => {
                let mapped = match player {
                    v2::PlayerRef::You => Some(ControllerFilter::You),
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        Some(ControllerFilter::Opponent)
                    }
                    v2::PlayerRef::TargetOpponent => Some(ControllerFilter::TargetOpponent),
                    v2::PlayerRef::TargetPlayer => Some(ControllerFilter::TargetPlayer),
                    v2::PlayerRef::ActivePlayer => Some(ControllerFilter::ActivePlayer),
                    v2::PlayerRef::DefendingPlayer => Some(ControllerFilter::DefendingPlayer),
                    v2::PlayerRef::EnchantedPlayer => Some(ControllerFilter::EnchantedPlayer),
                    v2::PlayerRef::ThatPlayer => Some(ControllerFilter::RelatedPlayer),
                    v2::PlayerRef::AnyPlayer
                    | v2::PlayerRef::EachPlayer
                    | v2::PlayerRef::ItsController => Some(ControllerFilter::Any),
                    _ => None,
                };
                let ok = match mapped {
                    Some(ControllerFilter::Any) => true,
                    Some(req) if clause.controller == ControllerFilter::Any => {
                        clause.controller = req;
                        true
                    }
                    Some(req) if clause.controller == req => true,
                    _ => false,
                };
                if !ok {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                }
                clause.flags = clause.flags.union(ObjectFilterFlags::CAST_THIS_TURN);
            }
            v2::FilterPredicate::NotControlledContinuously => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::NOT_CONTROLLED_CONTINUOUSLY);
            }
            v2::FilterPredicate::ControlledContinuouslySinceTurnStart(player) => {
                let mapped = match player {
                    v2::PlayerRef::You => Some(ControllerFilter::You),
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        Some(ControllerFilter::Opponent)
                    }
                    v2::PlayerRef::TargetOpponent => Some(ControllerFilter::TargetOpponent),
                    v2::PlayerRef::TargetPlayer => Some(ControllerFilter::TargetPlayer),
                    v2::PlayerRef::ActivePlayer => Some(ControllerFilter::ActivePlayer),
                    v2::PlayerRef::DefendingPlayer => Some(ControllerFilter::DefendingPlayer),
                    v2::PlayerRef::EnchantedPlayer => Some(ControllerFilter::EnchantedPlayer),
                    v2::PlayerRef::ThatPlayer => Some(ControllerFilter::RelatedPlayer),
                    v2::PlayerRef::ItsController
                    | v2::PlayerRef::AnyPlayer
                    | v2::PlayerRef::EachPlayer => Some(ControllerFilter::Any),
                    _ => None,
                };
                let ok = match mapped {
                    Some(ControllerFilter::Any) => true,
                    Some(req) if clause.controller == ControllerFilter::Any => {
                        clause.controller = req;
                        true
                    }
                    Some(req) if clause.controller == req => true,
                    _ => false,
                };
                if !ok {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                }
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::CONTROLLED_CONTINUOUSLY_SINCE_TURN_START);
            }
            v2::FilterPredicate::WithoutTapInActivationCost => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::WITHOUT_TAP_IN_ACTIVATION_COST);
            }
            v2::FilterPredicate::WithTapActivatedAbility => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::WITH_TAP_ACTIVATED_ABILITY);
            }
            v2::FilterPredicate::ActivatedThisTurn => {
                clause.flags = clause.flags.union(ObjectFilterFlags::ACTIVATED_THIS_TURN);
            }
            v2::FilterPredicate::AttackedThisCombat => {
                clause.flags = clause.flags.union(ObjectFilterFlags::ATTACKED_THIS_COMBAT);
            }
            v2::FilterPredicate::DealtCombatDamageThisTurn => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_COMBAT_DAMAGE_THIS_TURN);
            }
            v2::FilterPredicate::AttackedLastTurn(None) => {
                clause.flags = clause.flags.union(ObjectFilterFlags::ATTACKED_LAST_TURN);
            }
            v2::FilterPredicate::BlockedByOnlySelf => {
                clause.flags = clause.flags.union(ObjectFilterFlags::BLOCKED_BY_ONLY_SELF);
            }
            v2::FilterPredicate::ColorNotInCommanderIdentity(v2::PlayerRef::You) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::COLOR_NOT_IN_COMMANDER_IDENTITY);
            }
            v2::FilterPredicate::TargetOfSpell => {
                clause.flags = clause.flags.union(ObjectFilterFlags::TARGET_OF_SPELL);
            }
            v2::FilterPredicate::AlreadyChosen => {
                clause.flags = clause.flags.union(ObjectFilterFlags::ALREADY_CHOSEN);
            }
            v2::FilterPredicate::NotAlreadyChosen => {
                clause.flags = clause.flags.union(ObjectFilterFlags::NOT_ALREADY_CHOSEN);
            }
            v2::FilterPredicate::VotedSameChoiceAsYou => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::VOTED_SAME_CHOICE_AS_YOU);
            }
            v2::FilterPredicate::VotedDifferentChoiceFromYou => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::VOTED_DIFFERENT_CHOICE_FROM_YOU);
            }
            v2::FilterPredicate::TappedLandForManaThisTurn => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::TAPPED_LAND_FOR_MANA_THIS_TURN);
            }
            v2::FilterPredicate::SurveilledThisTurn(player) => {
                let ok = match player {
                    v2::PlayerRef::You
                        if matches!(
                            clause.owner,
                            ControllerFilter::Any | ControllerFilter::OwnerYou
                        ) =>
                    {
                        clause.owner = ControllerFilter::OwnerYou;
                        true
                    }
                    v2::PlayerRef::ThatPlayer
                        if clause.owner == ControllerFilter::RelatedPlayer
                            || (!filter_zones.is_empty()
                                && filter_zones.iter().all(|z| {
                                    matches!(
                                        z.owner,
                                        v2::ZoneOwner::ThatPlayer
                                            | v2::ZoneOwner::ItsOwner
                                            | v2::ZoneOwner::TheirOwners
                                    )
                                })) =>
                    {
                        true
                    }
                    _ => false,
                };
                if !ok {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                }
                clause.flags = clause.flags.union(ObjectFilterFlags::SURVEILLED_THIS_TURN);
            }
            v2::FilterPredicate::EnteredSinceLastTurnEnded(
                v2::PlayerRef::You | v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
            ) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::ENTERED_SINCE_LAST_TURN_ENDED);
            }
            v2::FilterPredicate::IsTheCopy => {
                clause.flags = clause.flags.union(ObjectFilterFlags::IS_THE_COPY);
            }
            v2::FilterPredicate::MilledThisTurn => {
                clause.flags = clause.flags.union(ObjectFilterFlags::MILLED_THIS_TURN);
            }
            v2::FilterPredicate::BandedWithSelf => {
                clause.flags = clause.flags.union(ObjectFilterFlags::BANDED_WITH_SELF);
            }
            v2::FilterPredicate::CrewedBy(subj)
                if is_self_combat_ref(subj, ctx)
                    || (!ctx.has_object_target
                        && ctx.last_moved_binding.is_none()
                        && matches!(
                            subj.as_ref(),
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::It
                                    | v2::AnaphoraRef::ThatPermanent
                                    | v2::AnaphoraRef::ThatObject
                            )
                        )) =>
            {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::CREWED_SOURCE_THIS_TURN);
            }
            v2::FilterPredicate::CanBeEnchantedBy(subj) if is_self_combat_ref(subj, ctx) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::CAN_BE_ENCHANTED_BY_SOURCE);
            }
            v2::FilterPredicate::CanEnchant(subj) if is_self_combat_ref(subj, ctx) => {
                clause.flags = clause.flags.union(ObjectFilterFlags::CAN_ENCHANT_SOURCE);
            }
            v2::FilterPredicate::ControlledByPlayerMatching(cond)
                if matches!(
                    cond.as_ref(),
                    v2::ConditionExpr::PlayerCheck {
                        player: v2::PlayerRef::ThatPlayer,
                        kind: v2::PlayerConditionKind::DealtDamageThisTurn { combat_only: true },
                    }
                ) || matches!(
                    cond.as_ref(),
                    v2::ConditionExpr::DealtDamageByAnyOf {
                        target,
                        source,
                        combat_only: true,
                    } if matches!(
                        target.as_ref(),
                        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                    ) && is_self_named_only_filter(source)
                ) =>
            {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::CONTROLLER_DEALT_COMBAT_DAMAGE_BY_SOURCE);
            }
            v2::FilterPredicate::ControlledByPlayerMatching(cond)
                if extract_controller_controls_land_type(cond).is_some() =>
            {
                let lt = extract_controller_controls_land_type(cond).expect("guarded above");
                if clause
                    .controller_controls_land_type
                    .is_some_and(|prev| prev != lt)
                {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                }
                clause.controller_controls_land_type = Some(lt);
            }
            v2::FilterPredicate::NotPutThereThisCombat => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::NOT_PUT_INTO_GY_THIS_COMBAT);
            }
            v2::FilterPredicate::AttackedLastTurn(Some(
                v2::PlayerRef::ItsController | v2::PlayerRef::ThatPlayer,
            )) => {
                clause.flags = clause.flags.union(ObjectFilterFlags::ATTACKED_LAST_TURN);
            }
            v2::FilterPredicate::LoyaltyAbility => {
                clause.flags = clause.flags.union(ObjectFilterFlags::HAS_LOYALTY_ABILITY);
            }
            v2::FilterPredicate::CouldBeTargetedBy(subj)
                if ctx.in_trigger
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatObject
                        )
                    ) =>
            {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::COULD_BE_TARGETED_BY_TRIGGERING_SPELL);
            }
            v2::FilterPredicate::DealtDamageBy {
                source,
                combat_only,
                this_turn: true,
            } if clause.turn_history.is_none()
                && source.zones.is_empty()
                && source.forbidden_types.is_empty()
                && source.required_supertypes.is_empty()
                && source.forbidden_supertypes.is_empty()
                && source.forbidden_subtypes.is_empty()
                && source.any_colors.is_empty()
                && source.forbidden_colors.is_empty()
                && source.color_arity.is_none()
                && source.owner.is_none()
                && source.combat.is_none()
                && source.tapped.is_none()
                && source.token.is_none()
                && source.required_keywords.is_empty()
                && source.forbidden_keywords.is_empty()
                && source.stat_bounds.is_empty()
                && (source.flags.is_empty() || source.flags == v2::FilterFlags::LKI_PAST_TENSE)
                && source.predicates.is_empty()
                && source.subtypes.len() <= 1
                && matches!(source.controller, None | Some(ast::ControllerRelation::You)) =>
            {
                let mut card_types = spellwake_engine::program::CardTypeMask::EMPTY;
                for ct in super::atoms::lower_card_type_set(source.any_types) {
                    card_types = card_types.with(ct);
                }
                for ct in super::atoms::lower_card_type_set(source.all_types) {
                    card_types = card_types.with(ct);
                }
                let subtype = if let Some(st) = source.subtypes.first() {
                    let Some(id) = ctx.lookup_creature_type(st) else {
                        return Err(LoweringError::Unsupported(
                            "v2:filter:pred:unsupported-pillar5",
                        ));
                    };
                    Some(id)
                } else {
                    None
                };
                clause.turn_history = Some(
                    spellwake_engine::program::ObjectTurnHistory::DealtDamageBy {
                        card_types,
                        subtype,
                        controlled_by_you: matches!(
                            source.controller,
                            Some(ast::ControllerRelation::You)
                        ),
                        combat_filter: combat_only.then_some(true),
                    },
                );
            }
            v2::FilterPredicate::CardsAboveInGraveyard {
                filter,
                min_count,
                directly,
            } if clause.graveyard_position.is_none()
                && filter.forbidden_types.is_empty()
                && filter.required_supertypes.is_empty()
                && filter.forbidden_supertypes.is_empty()
                && filter.subtypes.is_empty()
                && filter.forbidden_subtypes.is_empty()
                && filter.any_colors.is_empty()
                && filter.forbidden_colors.is_empty()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.zones.is_empty()
                && filter.flags.is_empty()
                && filter.predicates.is_empty()
                && filter.stat_bounds.is_empty() =>
            {
                let mut card_types = spellwake_engine::program::CardTypeMask::EMPTY;
                for ct in super::atoms::lower_card_type_set(filter.any_types) {
                    card_types = card_types.with(ct);
                }
                for ct in super::atoms::lower_card_type_set(filter.all_types) {
                    card_types = card_types.with(ct);
                }
                clause.graveyard_position =
                    Some(spellwake_engine::program::GraveyardPositionFilter {
                        card_types,
                        min_count: *min_count,
                        directly_above: *directly,
                    });
            }
            v2::FilterPredicate::CrewedBy(subj)
                if clause.turn_history.is_none() && is_self_combat_ref(subj, ctx) =>
            {
                clause.turn_history =
                    Some(spellwake_engine::program::ObjectTurnHistory::CrewedSourceThisTurn);
            }
            v2::FilterPredicate::TappedToPayForAbilitiesThisTurn(subj)
                if clause.turn_history.is_none() && is_self_combat_ref(subj, ctx) =>
            {
                clause.turn_history = Some(
                    spellwake_engine::program::ObjectTurnHistory::TappedForSourceAbilitiesThisTurn,
                );
            }
            v2::FilterPredicate::CanEnchant(subj) if clause.relation_predicate.is_none() => {
                let Some(reference) = lower_subject_to_relation_ref(subj, ctx) else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                };
                clause.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property: spellwake_engine::program::SharedObjectProperty::CanEnchant,
                        reference,
                        negated: false,
                        match_all: false,
                    });
            }
            v2::FilterPredicate::CanBeEnchantedBy(subj) if clause.relation_predicate.is_none() => {
                let Some(reference) = lower_subject_to_relation_ref(subj, ctx) else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                };
                clause.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property: spellwake_engine::program::SharedObjectProperty::CanBeEnchantedBy,
                        reference,
                        negated: false,
                        match_all: false,
                    });
            }
            v2::FilterPredicate::AttackingSameTargetAs {
                reference: subj,
                opponents_only: false,
            } if clause.relation_predicate.is_none() => {
                let Some(reference) = lower_subject_to_relation_ref(subj, ctx) else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                };
                clause.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property: spellwake_engine::program::SharedObjectProperty::AttackedTarget,
                        reference,
                        negated: false,
                        match_all: false,
                    });
            }
            v2::FilterPredicate::SharesChosenTypeWith(subj)
                if clause.relation_predicate.is_none() =>
            {
                let Some(reference) = lower_subject_to_relation_ref(subj, ctx) else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                };
                clause.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property: spellwake_engine::program::SharedObjectProperty::CardType,
                        reference,
                        negated: false,
                        match_all: false,
                    });
            }
            v2::FilterPredicate::ControlledByPlayerMatching(cond)
                if clause.dynamic_stat_bound.is_none()
                    && extract_controller_graveyard_threshold(cond).is_some() =>
            {
                let (op, count) =
                    extract_controller_graveyard_threshold(cond).expect("guarded above");
                clause.dynamic_stat_bound = Some(spellwake_engine::program::DynamicStatBound {
                    stat: spellwake_engine::program::FilterStatKind::ObjectControllerGraveyardSize,
                    op,
                    value: spellwake_engine::program::DynamicBoundValue::Const(count),
                });
            }
            v2::FilterPredicate::ControlledByPlayerMatching(cond)
                if clause.dynamic_stat_bound.is_none()
                    && extract_controller_land_threshold(cond).is_some() =>
            {
                let (op, count) = extract_controller_land_threshold(cond).expect("guarded above");
                clause.dynamic_stat_bound = Some(spellwake_engine::program::DynamicStatBound {
                    stat: spellwake_engine::program::FilterStatKind::ObjectControllerLandCount,
                    op,
                    value: spellwake_engine::program::DynamicBoundValue::Const(count),
                });
            }
            v2::FilterPredicate::ControlledByPlayerMatching(cond)
                if clause.dynamic_stat_bound.is_none() =>
            {
                let mut matched = false;
                if let v2::ConditionExpr::SubjectMatches {
                    subject,
                    filter: outer_flt,
                } = cond.as_ref()
                    && matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                    )
                    && let [
                        v2::FilterPredicate::DealtCombatDamageByCount {
                            filter: src_flt,
                            min_count,
                        },
                    ] = outer_flt.predicates.as_slice()
                    && src_flt.subtypes.len() == 1
                    && src_flt.forbidden_types.is_empty()
                    && src_flt.any_colors.is_empty()
                    && src_flt.forbidden_colors.is_empty()
                    && src_flt.stat_bounds.is_empty()
                    && src_flt.predicates.is_empty()
                    && let Some(ct) = ctx.lookup_creature_type(&src_flt.subtypes[0])
                {
                    clause.dynamic_stat_bound = Some(spellwake_engine::program::DynamicStatBound {
                        stat: spellwake_engine::program::FilterStatKind::ObjectControllerCombatDamageSourcesOfSubtype(ct),
                        op: Comparison::GreaterOrEqual,
                        value: spellwake_engine::program::DynamicBoundValue::Const(i16::from(
                            *min_count,
                        )),
                    });
                    matched = true;
                }
                if !matched {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                }
            }
            v2::FilterPredicate::PutOntoBattlefieldWithSelf
                if clause.relation_predicate.is_none() =>
            {
                clause.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property:
                            spellwake_engine::program::SharedObjectProperty::PutOntoBattlefieldWith,
                        reference: spellwake_engine::program::RelationReference::Source,
                        negated: false,
                        match_all: false,
                    });
            }
            v2::FilterPredicate::NotBlockedByOther {
                this_combat: true, ..
            } if clause.relation_predicate.is_none() => {
                let reference = if ctx.has_object_target {
                    spellwake_engine::program::RelationReference::Target
                } else {
                    spellwake_engine::program::RelationReference::Source
                };
                if matches!(
                    clause.combat,
                    CombatFilter::BlockedBySource | CombatFilter::BlockedByTarget
                ) {
                    clause.combat = CombatFilter::Attacking;
                }
                clause.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property:
                            spellwake_engine::program::SharedObjectProperty::SoleBlockerThisCombat,
                        reference,
                        negated: false,
                        match_all: false,
                    });
            }
            v2::FilterPredicate::DealtCombatDamageByCount { filter, min_count }
                if clause.dynamic_stat_bound.is_none()
                    && filter.subtypes.len() == 1
                    && filter.forbidden_types.is_empty()
                    && filter.any_colors.is_empty()
                    && filter.forbidden_colors.is_empty()
                    && filter.stat_bounds.is_empty()
                    && filter.predicates.is_empty() =>
            {
                let Some(ct) = ctx.lookup_creature_type(&filter.subtypes[0]) else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:unsupported-pillar5",
                    ));
                };
                clause.dynamic_stat_bound = Some(spellwake_engine::program::DynamicStatBound {
                    stat: spellwake_engine::program::FilterStatKind::ObjectControllerCombatDamageSourcesOfSubtype(ct),
                    op: Comparison::GreaterOrEqual,
                    value: spellwake_engine::program::DynamicBoundValue::Const(i16::from(
                        *min_count,
                    )),
                });
            }
            v2::FilterPredicate::DealtDamageBy { .. }
            | v2::FilterPredicate::PutCountersOnThisTurn { .. }
            | v2::FilterPredicate::CrewedBy(_)
            | v2::FilterPredicate::CanEnchant(_)
            | v2::FilterPredicate::CanBeEnchantedBy(_)
            | v2::FilterPredicate::CouldTarget(_)
            | v2::FilterPredicate::CouldBeTargetedBy(_)
            | v2::FilterPredicate::SharesChosenTypeWith(_)
            | v2::FilterPredicate::OfPlayerChoice(_)
            | v2::FilterPredicate::CardsAboveInGraveyard { .. }
            | v2::FilterPredicate::ControlledByPlayerMatching(_)
            | v2::FilterPredicate::PreviouslyDealtDamageBy { .. }
            | v2::FilterPredicate::PutOntoBattlefieldWithSelf
            | v2::FilterPredicate::AttackedLastTurn(Some(_))
            | v2::FilterPredicate::NotBlockedByOther { .. }
            | v2::FilterPredicate::ColorNotInCommanderIdentity(_)
            | v2::FilterPredicate::DealtCombatDamageByCount { .. }
            | v2::FilterPredicate::EnteredSinceLastTurnEnded(_)
            | v2::FilterPredicate::AttackingSameTargetAs { .. }
            | v2::FilterPredicate::SplicedOntoThatSpell
            | v2::FilterPredicate::ExactlyThoseColors => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:unsupported-pillar5",
                ));
            }
            v2::FilterPredicate::BlockedBySubjectThisTurn(subj) => {
                if is_self_combat_ref(subj, ctx) {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::BLOCKED_BY_SOURCE_THIS_COMBAT);
                } else if is_target_combat_ref(subj, ctx)
                    || is_plural_target_combat_ref(subj, ctx)
                    || (ctx.has_object_target
                        && matches!(
                            subj.as_ref(),
                            v2::SubjectRef::TargetObject {
                                count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                                ..
                            }
                        ))
                {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::BLOCKED_BY_TARGET_THIS_TURN);
                } else {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
            }
            v2::FilterPredicate::DealtDamageBySelfThisGame => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_GAME);
            }
            v2::FilterPredicate::DealtDamageToSubjectThisTurn(subj)
                if is_self_combat_ref(subj, ctx) =>
            {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_TO_SOURCE_THIS_TURN);
            }
            v2::FilterPredicate::PowerOfChosenQuality => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::POWER_OF_CHOSEN_PARITY);
            }
            v2::FilterPredicate::DidntAttackExceptSummoningSick => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DIDNT_ATTACK_EXCEPT_SUMMONING_SICK);
            }
            v2::FilterPredicate::ManaValueEqualToChosenNumber => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::MANA_VALUE_EQUALS_CHOSEN_NUMBER);
            }
            v2::FilterPredicate::HasNonbasicLandType => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::HAS_NONBASIC_LAND_TYPE);
            }
            v2::FilterPredicate::IsRingBearer => {
                clause.flags = clause.flags.union(ObjectFilterFlags::IS_RING_BEARER);
            }
            v2::FilterPredicate::BlockedOrWasBlockedThisTurn {
                by: None,
                only_by: None,
                negated_other_blocker: false,
            } => {
                deferred_flag_disjunctions.push((
                    ObjectFilterFlags::BLOCKED_THIS_TURN,
                    ObjectFilterFlags::WAS_BLOCKED_THIS_TURN,
                ));
            }
            v2::FilterPredicate::BlockedOrWasBlockedThisTurn {
                by: None,
                only_by: Some(subj),
                negated_other_blocker: false,
            } if is_self_combat_ref(subj, ctx) => {
                clause.flags = clause.flags.union(ObjectFilterFlags::BLOCKED_BY_ONLY_SELF);
            }
            v2::FilterPredicate::BlockedOrWasBlockedThisTurn {
                by: Some(by_flt),
                only_by: None,
                negated_other_blocker: false,
            } if is_target_anaphora_wrapper_filter(by_flt, ctx) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::BLOCKED_OR_BLOCKED_BY_TARGET_THIS_TURN);
            }
            v2::FilterPredicate::BlockedOrWasBlockedThisTurn {
                by: Some(by_flt),
                only_by: None,
                negated_other_blocker: false,
            } if clause.turn_history.is_none()
                && (by_flt.any_types.is_empty()
                    || by_flt.any_types == ast::CardTypeMask::CREATURE)
                && (by_flt.all_types.is_empty()
                    || by_flt.all_types == ast::CardTypeMask::CREATURE)
                && by_flt.forbidden_types.is_empty()
                && by_flt.forbidden_supertypes.is_empty()
                && by_flt.subtypes.len() <= 1
                && by_flt.forbidden_subtypes.is_empty()
                && by_flt.any_colors.is_empty()
                && by_flt.forbidden_colors.is_empty()
                && by_flt.controller.is_none()
                && by_flt.owner.is_none()
                && by_flt.zones.is_empty()
                && by_flt.combat.is_none()
                && by_flt.tapped.is_none()
                && by_flt.token.is_none()
                && by_flt.required_keywords.is_empty()
                && by_flt.forbidden_keywords.is_empty()
                && by_flt.stat_bounds.is_empty()
                && by_flt.flags.is_empty()
                && by_flt.predicates.is_empty() =>
            {
                let required_supertypes = lower_supertype_mask(by_flt.required_supertypes)?;
                let subtype = if let Some(st) = by_flt.subtypes.first() {
                    let Some(id) = ctx.lookup_creature_type(st) else {
                        return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                    };
                    Some(id)
                } else {
                    None
                };
                clause.turn_history = Some(
                    spellwake_engine::program::ObjectTurnHistory::BlockedOrBlockedByThisTurn {
                        required_supertypes,
                        subtype,
                    },
                );
            }
            v2::FilterPredicate::WithSticker {
                kind,
                min_letters: None,
                max_letters: None,
                starts_with_chosen_letter: false,
                max_ticket_cost: None,
            } => {
                clause.required_sticker_kind = Some(match kind {
                    v2::StickerKind::Any => spellwake_engine::program::StickerKindFilter::Any,
                    v2::StickerKind::Name => spellwake_engine::program::StickerKindFilter::Name,
                    v2::StickerKind::Art => spellwake_engine::program::StickerKindFilter::Art,
                    v2::StickerKind::Ability => {
                        spellwake_engine::program::StickerKindFilter::Ability
                    }
                    v2::StickerKind::PowerToughness => {
                        spellwake_engine::program::StickerKindFilter::PowerToughness
                    }
                });
            }
            v2::FilterPredicate::OrCouldProduceMana(v2::ManaSymbol::Colorless) => {
                let snow_mask = lower_supertype_mask(ast::SupertypeMask::SNOW)?;
                if clause.can_produce_mana.is_some() {
                    deferred_or_colorless_over_colored_mana = true;
                } else if clause.required_supertypes == snow_mask {
                    deferred_or_colorless_over_snow = true;
                } else {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
            }
            v2::FilterPredicate::OrCouldProduceMana(sym) => {
                let Some(mask) = lower_colored_mana_symbol(sym) else {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                };
                let Some(prev) = clause.can_produce_mana else {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                };
                clause.can_produce_mana = Some(prev.union(mask));
            }
            v2::FilterPredicate::CycledOrDiscardedThisTurn(player)
                if matches!(
                    player,
                    v2::PlayerRef::You
                        | v2::PlayerRef::AnyPlayer
                        | v2::PlayerRef::EachPlayer
                        | v2::PlayerRef::ThatPlayer
                ) =>
            {
                let ok = match player {
                    v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => true,
                    v2::PlayerRef::You
                        if clause.owner == ControllerFilter::OwnerYou
                            || (!filter_zones.is_empty()
                                && filter_zones.iter().all(|z| {
                                    matches!(z.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                                })) =>
                    {
                        true
                    }
                    v2::PlayerRef::You if clause.owner == ControllerFilter::Any => {
                        clause.owner = ControllerFilter::OwnerYou;
                        true
                    }
                    v2::PlayerRef::ThatPlayer
                        if clause.owner == ControllerFilter::RelatedPlayer
                            || (!filter_zones.is_empty()
                                && filter_zones.iter().all(|z| {
                                    matches!(
                                        z.owner,
                                        v2::ZoneOwner::ThatPlayer
                                            | v2::ZoneOwner::ItsOwner
                                            | v2::ZoneOwner::TheirOwners
                                    )
                                })) =>
                    {
                        true
                    }
                    _ => false,
                };
                if !ok {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::CYCLED_OR_DISCARDED_THIS_TURN);
            }
            v2::FilterPredicate::CouldProduceAnyManaOf(subj) => {
                if ctx.in_trigger
                    && ctx.trigger_has_object_subject
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatLand
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::It
                        )
                    )
                {
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::COULD_PRODUCE_ANY_MANA_OF_TRIGGER_SUBJECT);
                } else {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
            }
            v2::FilterPredicate::CounterPutNotRemovedWithSelf(ck) => {
                clause.counter_put_not_removed_by_source =
                    Some(super::atoms::lower_counter_kind(ck)?);
            }
            v2::FilterPredicate::OriginallyPrintedInExpansion(exp) => {
                let Some(orig) =
                    spellwake_engine::program::OriginalExpansion::from_expansion_name(exp)
                else {
                    return Err(LoweringError::Unsupported("v2:filter:unknown-expansion"));
                };
                if clause.originally_printed_in_expansion.is_some()
                    && clause.originally_printed_in_expansion != Some(orig)
                {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:conflicting-expansion",
                    ));
                }
                clause.originally_printed_in_expansion = Some(orig);
            }
            v2::FilterPredicate::NotPhasedOutWithSelf => {
                if clause.source_relation != SourceRelation::Any {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
                clause.source_relation = SourceRelation::NotPhasedOutWithSelf;
            }
            v2::FilterPredicate::ManaCostPayableBySpentX => {
                clause.mana_cost_payable_by_spent_x = true;
            }
            v2::FilterPredicate::OfNotedCharacteristic {
                kind,
                for_cards_named: Some(card_name),
            } => {
                let key = spellwake_engine::program::ExactNameKey::from_name(card_name)
                    .ok_or(LoweringError::Unsupported("v2:stage4c:filter:pred"))?;
                let filter = match kind {
                    v2::CharacteristicKind::CardName => {
                        spellwake_engine::program::DraftOrAgendaFilter::NotedCardName(key)
                    }
                    v2::CharacteristicKind::CreatureType => {
                        spellwake_engine::program::DraftOrAgendaFilter::NotedCreatureType(key)
                    }
                    _ => return Err(LoweringError::Unsupported("v2:stage4c:filter:pred")),
                };
                if !clause.set_draft_or_agenda(filter) {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
            }
            v2::FilterPredicate::DraftColorsForCardsNamed(card_name) => {
                let key = spellwake_engine::program::ExactNameKey::from_name(card_name)
                    .ok_or(LoweringError::Unsupported("v2:stage4c:filter:pred"))?;
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::DraftColors(key),
                ) {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
            }
            v2::FilterPredicate::ExiledWithCardsNamed(card_name) => {
                let key = spellwake_engine::program::ExactNameKey::from_name(card_name)
                    .ok_or(LoweringError::Unsupported("v2:stage4c:filter:pred"))?;
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::ExiledWithCardsNamed(key),
                ) {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
            }
            v2::FilterPredicate::InEachSector => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::InEachSector,
                ) {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
            }
            v2::FilterPredicate::InSectorOfChoice => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::InChosenSector(
                        ctx.bindings.last_chosen_sector,
                    ),
                ) {
                    return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                }
            }
            v2::FilterPredicate::WithSticker { .. }
            | v2::FilterPredicate::BlockedOrWasBlockedThisTurn { .. }
            | v2::FilterPredicate::OfNotedCharacteristic { .. }
            | v2::FilterPredicate::DraftedNotInDeck
            | v2::FilterPredicate::InSameSector
            | v2::FilterPredicate::InPileWithChosenLabel
            | v2::FilterPredicate::TappedToPayForAbilitiesThisTurn(_)
            | v2::FilterPredicate::CycledOrDiscardedThisTurn(_)
            | v2::FilterPredicate::CausedGuessOrPileThisTurn
            | v2::FilterPredicate::NotAttackedBySelfLastCombat
            | v2::FilterPredicate::CanBlockAdditionalCreatures
            | v2::FilterPredicate::WithVotesAtLeast(_)
            | v2::FilterPredicate::ChosenForOpponent
            | v2::FilterPredicate::PlayerStatComparison { .. }
            | v2::FilterPredicate::PlayerFilterCountComparison { .. }
            | v2::FilterPredicate::PlayerCoinOutcome { .. }
            | v2::FilterPredicate::PlayerChoseNumber { .. }
            | v2::FilterPredicate::PlayerChoseOption(_)
            | v2::FilterPredicate::PlayerRevealedExtremeItems { .. }
            | v2::FilterPredicate::PlayerExiledGreatestManaValue { .. }
            | v2::FilterPredicate::PlayerDiscardedSharedCardType
            | v2::FilterPredicate::PlayerWhoDid
            | v2::FilterPredicate::PlayerNotedForCardsNamed(_)
            | v2::FilterPredicate::PlayerDraftedCardsNamed(_)
            | v2::FilterPredicate::AttackingSameTargetAsOpponent
            | v2::FilterPredicate::CastBeforeThisTurn(_)
            | v2::FilterPredicate::CardOfEachColor { .. }
            | v2::FilterPredicate::RevealedBy(_)
            | v2::FilterPredicate::WithNotedCounters
            | v2::FilterPredicate::WithFirstChosenType
            | v2::FilterPredicate::DealtDamageToSubjectThisTurn(_)
            | v2::FilterPredicate::OfChosenKind
            | v2::FilterPredicate::IsOpponentOfThatPlayer
            | v2::FilterPredicate::HistoricalBlockerZoneOwner { .. } => {
                return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
            }
            v2::FilterPredicate::ExactColorsPlusOne => {
                clause.dynamic_stat_bound = Some(spellwake_engine::program::DynamicStatBound {
                    stat: spellwake_engine::program::FilterStatKind::ColorCount,
                    op: spellwake_engine::program::Comparison::Equal,
                    value: spellwake_engine::program::DynamicBoundValue::LastMovedStatOffset {
                        stat: spellwake_engine::program::FilterStatKind::ColorCount,
                        offset: 1,
                    },
                });
            }
            v2::FilterPredicate::ActivatedAbilityOnly => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:activated-ability-only",
                ));
            }
            v2::FilterPredicate::CouldNotAttack => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:could-not-attack",
                ));
            }
            v2::FilterPredicate::NotTargetedBy(src) => {
                if clause.targeted_by.is_some() {
                    return Err(LoweringError::Unsupported("v2:filter:pred:not-targeted-by"));
                }
                let ability_only = src.is_ability;
                let source_spec = match src.predicates.as_slice() {
                    [v2::FilterPredicate::FromSource(inner)] => inner.as_ref(),
                    [] => src.as_ref(),
                    _ => {
                        return Err(LoweringError::Unsupported("v2:filter:pred:not-targeted-by"));
                    }
                };
                if !source_spec.all_types.is_empty()
                    || !source_spec.forbidden_types.is_empty()
                    || !source_spec.required_supertypes.is_empty()
                    || !source_spec.forbidden_supertypes.is_empty()
                    || !source_spec.subtypes.is_empty()
                    || !source_spec.forbidden_subtypes.is_empty()
                    || !source_spec.any_colors.is_empty()
                    || !source_spec.forbidden_colors.is_empty()
                    || source_spec.color_arity.is_some()
                    || source_spec.controller.is_some()
                    || source_spec.owner.is_some()
                    || !source_spec.zones.is_empty()
                    || source_spec.combat.is_some()
                    || source_spec.tapped.is_some()
                    || source_spec.token.is_some()
                    || !source_spec.required_keywords.is_empty()
                    || !source_spec.forbidden_keywords.is_empty()
                    || !source_spec.stat_bounds.is_empty()
                {
                    return Err(LoweringError::Unsupported("v2:filter:pred:not-targeted-by"));
                }
                let source_relation = if source_spec.flags == v2::FilterFlags::EXCLUDE_SELF {
                    SourceRelation::OtherThanAbilitySource
                } else if source_spec.flags.is_empty() {
                    SourceRelation::Any
                } else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:not-targeted-by"));
                };
                let source_exact_name = match source_spec.predicates.as_slice() {
                    [] => None,
                    [v2::FilterPredicate::Named(name)] => Some(
                        spellwake_engine::program::ExactNameFingerprint::from_name(name)
                            .ok_or(LoweringError::Unsupported("v2:filter:pred:exact-name"))?,
                    ),
                    _ => {
                        return Err(LoweringError::Unsupported("v2:filter:pred:not-targeted-by"));
                    }
                };
                clause.targeted_by = Some(spellwake_engine::program::StackTargetedByFilter {
                    negated: true,
                    ability_only,
                    source_any_types: lower_engine_type_mask(source_spec.any_types),
                    source_relation,
                    source_exact_name,
                });
            }
            v2::FilterPredicate::IsSaddled => {
                clause.flags = clause.flags.union(ObjectFilterFlags::SADDLED);
            }
            v2::FilterPredicate::AssimilatedWithSelf => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:assimilated-with-self",
                ));
            }
            v2::FilterPredicate::NotOnBattlefieldOrStack => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:not-on-battlefield-or-stack",
                ));
            }
            v2::FilterPredicate::DealtDamageToPlayerThisCombat {
                player: v2::PlayerRef::AnyPlayer,
                combat_only,
            } => {
                clause.flags = clause.flags.union(if *combat_only {
                    ObjectFilterFlags::DEALT_COMBAT_DAMAGE_TO_PLAYER_THIS_COMBAT
                } else {
                    ObjectFilterFlags::DEALT_DAMAGE_TO_PLAYER_THIS_COMBAT
                });
            }
            v2::FilterPredicate::DealtDamageToPlayerThisCombat { .. } => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:dealt-damage-to-player-this-combat",
                ));
            }
            v2::FilterPredicate::HasOneOfChosenNames => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::SourceDoubleAgendaAnyName,
                ) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
            }
            v2::FilterPredicate::HasOtherChosenName => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::SourceDoubleAgendaOtherName,
                ) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
            }
            v2::FilterPredicate::OrAttractionVisit => {
                clause.extra_flags = clause
                    .extra_flags
                    .union(spellwake_engine::program::ExtraObjectFlags::OR_ATTRACTION_VISIT);
            }
            v2::FilterPredicate::CausedDieRoll { .. } => {
                clause.extra_flags = clause
                    .extra_flags
                    .union(spellwake_engine::program::ExtraObjectFlags::CAUSED_DIE_ROLL);
            }
            v2::FilterPredicate::IsCombined => {
                clause.extra_flags = clause
                    .extra_flags
                    .union(spellwake_engine::program::ExtraObjectFlags::IS_COMBINED);
            }
            v2::FilterPredicate::NotPutOntoBattlefieldWithThisAbilityThisTurn => {
                clause.extra_flags = clause.extra_flags.union(
                    spellwake_engine::program::ExtraObjectFlags::NOT_PUT_ONTO_BATTLEFIELD_WITH_SOURCE_THIS_TURN,
                );
            }
            v2::FilterPredicate::HasFlavorText(expected) => {
                let pf = spellwake_engine::program::PrintingFilter::HasFlavorText(*expected);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasHalfFraction => {
                let pf = spellwake_engine::program::PrintingFilter::HasHalfFraction;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasArtBy(spec) => {
                let pf = match spec {
                    v2::ArtistSpec::Named(name) => {
                        let Some(fp) =
                            spellwake_engine::program::AsciiTagFingerprint::from_tag(name)
                        else {
                            return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                        };
                        spellwake_engine::program::PrintingFilter::ArtistNamed(fp)
                    }
                    v2::ArtistSpec::Chosen | v2::ArtistSpec::OfYourChoice => {
                        spellwake_engine::program::PrintingFilter::ArtistChosen(
                            ctx.bindings.last_chosen_artist,
                        )
                    }
                };
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::ShareAnArtist => {
                let pf = spellwake_engine::program::PrintingFilter::SharesArtistInGroup;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::AnyOfFilters(subs) => {
                deferred_any_of.push(subs);
            }
            v2::FilterPredicate::HasChosenWordInText {
                name,
                type_line,
                rules_text,
            } => {
                let pf = spellwake_engine::program::PrintingFilter::HasChosenWordInText {
                    slot: ctx.bindings.last_chosen_text,
                    scope: spellwake_engine::program::WordMatchScope::from_parts(
                        *name,
                        *type_line,
                        *rules_text,
                        false,
                    ),
                };
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::ControlledByPlayerWhoLastChose(_)
            | v2::FilterPredicate::NotInZone(_)
            | v2::FilterPredicate::ExactCopyCount(_)
            | v2::FilterPredicate::OnTopOfLibrary => {
                return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
            }
            v2::FilterPredicate::SharesCompleteWordInNameWith(subject)
                if ctx.has_discard_cost_card
                    && matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Anaphora(v2::AnaphoraRef::DiscardedObject)
                    ) =>
            {
                if clause.name_rule.is_some() {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.name_rule = Some(
                    spellwake_engine::program::NameRuleFilter::SharesCompleteWordWithDiscardedCost,
                );
            }
            v2::FilterPredicate::WordsInNameCount { count, exact } => {
                let rule =
                    if let Some(n) = lower_value_const(count).and_then(|v| u8::try_from(v).ok()) {
                        spellwake_engine::program::NameRuleFilter::WordCount {
                            count: n,
                            exact: *exact,
                        }
                    } else if matches!(count.as_ref(), v2::ValueExpr::ChosenNumber)
                        && (ctx.has_chosen_number
                            || ctx.has_entry_chosen_number
                            || ctx.bindings.last_chosen_number.is_some())
                    {
                        spellwake_engine::program::NameRuleFilter::WordCountEqualsChosenNumber {
                            slot: ctx.bindings.last_chosen_number,
                            exact: *exact,
                        }
                    } else {
                        return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                    };
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::NameWordCountParity { odd } => {
                let rule = spellwake_engine::program::NameRuleFilter::WordCountParity { odd: *odd };
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::Alliterative => {
                let rule = spellwake_engine::program::NameRuleFilter::Alliterative;
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::NameStartsWithChosenLetter => {
                let rule = spellwake_engine::program::NameRuleFilter::StartsWithChosenLetter(
                    ctx.bindings.last_chosen_letter,
                );
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::NameContainsChosenLetter => {
                let rule = spellwake_engine::program::NameRuleFilter::ContainsChosenLetter(
                    ctx.bindings.last_chosen_letter,
                );
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::ChosenLetterInFirstWordOfName => {
                let rule = spellwake_engine::program::NameRuleFilter::ChosenLetterInFirstWord(
                    ctx.bindings.last_chosen_letter,
                );
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::CreatureSize(cat) => {
                let size = match cat {
                    v2::CreatureSizeCategory::Small => {
                        spellwake_engine::program::CreatureSizeFilter::Small
                    }
                    v2::CreatureSizeCategory::Medium => {
                        spellwake_engine::program::CreatureSizeFilter::Medium
                    }
                    v2::CreatureSizeCategory::Large => {
                        spellwake_engine::program::CreatureSizeFilter::Large
                    }
                };
                if clause.creature_size.is_some() && clause.creature_size != Some(size) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.creature_size = Some(size);
            }
            v2::FilterPredicate::HasWatermark(spec) => {
                let pf = match spec {
                    v2::WatermarkSpec::Any => {
                        spellwake_engine::program::PrintingFilter::HasAnyWatermark
                    }
                    v2::WatermarkSpec::Chosen => {
                        spellwake_engine::program::PrintingFilter::HasChosenWatermark
                    }
                    v2::WatermarkSpec::Named(name) => {
                        let Some(fp) =
                            spellwake_engine::program::AsciiTagFingerprint::from_tag(name)
                        else {
                            return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                        };
                        spellwake_engine::program::PrintingFilter::HasNamedWatermark(fp)
                    }
                };
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasBorder(border) => {
                let bf = match border {
                    v2::CardBorder::Black => spellwake_engine::program::CardBorderFilter::Black,
                    v2::CardBorder::White => spellwake_engine::program::CardBorderFilter::White,
                    v2::CardBorder::Silver => spellwake_engine::program::CardBorderFilter::Silver,
                    v2::CardBorder::SilverOrAcorn => {
                        spellwake_engine::program::CardBorderFilter::SilverOrAcorn
                    }
                };
                let pf = spellwake_engine::program::PrintingFilter::Border(bf);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasChosenBorder => {
                let pf = spellwake_engine::program::PrintingFilter::ChosenBorder;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasChosenRarity => {
                let pf = spellwake_engine::program::PrintingFilter::ChosenRarity;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::IsWordy => {
                let pf = spellwake_engine::program::PrintingFilter::IsWordy;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasInArt(tag) => {
                let Some(fp) = spellwake_engine::program::AsciiTagFingerprint::from_tag(tag) else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                };
                let pf = spellwake_engine::program::PrintingFilter::HasArtTag(fp);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::CollectorNumberEqualsChosenValue => {
                let pf =
                    spellwake_engine::program::PrintingFilter::CollectorNumberMatchesChosenValue;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::TargetsSinglePlayer => {
                clause.extra_flags = clause
                    .extra_flags
                    .union(spellwake_engine::program::ExtraObjectFlags::TARGETS_SINGLE_PLAYER);
            }
            v2::FilterPredicate::IsTargeted => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::HAS_AT_LEAST_ONE_TARGET);
            }
            v2::FilterPredicate::HasReminderText => {
                let pf = spellwake_engine::program::PrintingFilter::HasReminderText(true);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::WithoutReminderText => {
                let pf = spellwake_engine::program::PrintingFilter::HasReminderText(false);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasRarity(rarities) => {
                let mut mask = spellwake_engine::program::RarityMask::EMPTY;
                for r in rarities {
                    mask = mask.union(match r {
                        v2::CardRarity::Common => spellwake_engine::program::RarityMask::COMMON,
                        v2::CardRarity::Uncommon => spellwake_engine::program::RarityMask::UNCOMMON,
                        v2::CardRarity::Rare => spellwake_engine::program::RarityMask::RARE,
                        v2::CardRarity::MythicRare => {
                            spellwake_engine::program::RarityMask::MYTHIC_RARE
                        }
                    });
                }
                if mask.is_empty() {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                let pf = spellwake_engine::program::PrintingFilter::Rarity(mask);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::MostLinesInTextBox => {
                let pf = spellwake_engine::program::PrintingFilter::MostLinesInTextBox;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::LowestCollectorNumberAmong(_) => {
                let pf = spellwake_engine::program::PrintingFilter::LowestCollectorNumber;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::FacingInArt(dir) => {
                let d = match dir {
                    v2::ArtFacingDirection::Left => {
                        spellwake_engine::program::ArtFacingDirection::Left
                    }
                    v2::ArtFacingDirection::Right => {
                        spellwake_engine::program::ArtFacingDirection::Right
                    }
                };
                let pf = spellwake_engine::program::PrintingFilter::FacingInArt(d);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::OnOtherSideOfSource => {
                clause.extra_flags = clause
                    .extra_flags
                    .union(spellwake_engine::program::ExtraObjectFlags::ON_OTHER_SIDE_OF_SOURCE);
            }
            v2::FilterPredicate::NameBeginsWithLetterInChosenRange => {
                let rule = spellwake_engine::program::NameRuleFilter::StartsWithLetterInChosenRange(
                    ctx.bindings.last_chosen_letter,
                );
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::Premium => {
                let pf = spellwake_engine::program::PrintingFilter::Premium;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::NameBeginsWithSameLetterAsExiled => {
                let rule = spellwake_engine::program::NameRuleFilter::StartsWithSameLetterAsBound(
                    ctx.last_moved_binding,
                );
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::ChosenObjectInArt => {
                let pf = spellwake_engine::program::PrintingFilter::ChosenArtTag;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::DoesNotShareArtWithControlledPermanent => {
                let pf =
                    spellwake_engine::program::PrintingFilter::DoesNotShareArtWithControlledPermanent;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HotArt => {
                let Some(fp) = spellwake_engine::program::AsciiTagFingerprint::from_tag("hot")
                else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                };
                let pf = spellwake_engine::program::PrintingFilter::HasArtTag(fp);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasHat { negated } => {
                let pf = spellwake_engine::program::PrintingFilter::HasHat { negated: *negated };
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::HasLegsAtLeast(min_legs) => {
                let Ok(n) = u8::try_from(*min_legs) else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                };
                let pf = spellwake_engine::program::PrintingFilter::HasLegsAtLeast(n);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::NameBeginsWithEitherChosenLetter => {
                let rule = spellwake_engine::program::NameRuleFilter::StartsWithEitherChosenLetter(
                    ctx.bindings.last_chosen_letter,
                    None,
                );
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::CurrentlyLegalInFormat(fmt) => {
                let Some(fp) = spellwake_engine::program::AsciiTagFingerprint::from_tag(fmt) else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                };
                let pf = spellwake_engine::program::PrintingFilter::CurrentlyLegalInFormat(fp);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::InWinningDeckOfEvent(event) => {
                let Some(fp) = spellwake_engine::program::AsciiTagFingerprint::from_tag(event)
                else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                };
                let pf = spellwake_engine::program::PrintingFilter::InWinningDeckOfEvent(fp);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::InAnyGameVisibleFromSeat => {
                ctx.require_tabletop_honor_system()?;
                let tf = spellwake_engine::program::TabletopObjectFilter::InAnyGameVisibleFromSeat;
                if clause.tabletop.is_some() && clause.tabletop != Some(tf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.tabletop = Some(tf);
            }
            v2::FilterPredicate::IsHosted => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::IsHostedBySource,
                ) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
            }
            v2::FilterPredicate::AdjacentTo(subj)
                if matches!(subj.as_ref(), v2::SubjectRef::SelfObject) =>
            {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::AdjacentToSource,
                ) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
            }
            v2::FilterPredicate::HasChosenSetExpansionSymbol => {
                let pf = spellwake_engine::program::PrintingFilter::HasChosenSetExpansionSymbol(
                    ctx.bindings.last_chosen_text,
                );
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::ChosenCharacterInNameFlavorOrArt => {
                let pf =
                    spellwake_engine::program::PrintingFilter::ChosenCharacterInNameFlavorOrArt;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::IndicatedNumeralInCharacteristics => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::IndicatedNumeralInCharacteristics,
                ) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
            }
            v2::FilterPredicate::OfTypeShowingOnSource => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::OfTypeShowingOnSource,
                ) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
            }
            v2::FilterPredicate::WithChosenKeywordOrAbilityWord => {
                let pf = spellwake_engine::program::PrintingFilter::WithChosenKeywordOrAbilityWord;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::IsHaunted => {
                clause.flags = clause.flags.union(ObjectFilterFlags::IS_HAUNTED);
            }
            v2::FilterPredicate::StuckTogetherFormingSelf => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::STUCK_TOGETHER_FORMING_SOURCE);
            }
            v2::FilterPredicate::FirstAlphabeticallyAmong(_)
            | v2::FilterPredicate::AdjacentTo(_)
            | v2::FilterPredicate::IdenticalManaCostToAttached => {
                return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
            }
            v2::FilterPredicate::TouchedBy {
                source,
                negated: false,
                as_entered: false,
            } if matches!(source.as_ref(), v2::SubjectRef::SelfObject) => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::TouchedBySourceFlip,
                ) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave5"));
                }
            }
            v2::FilterPredicate::HasArtFeature(feat) => {
                if matches!(feat, v2::ArtFeature::HeadHigherThanBar) {
                    ctx.require_tabletop_honor_system()?;
                }
                let tag = match feat {
                    v2::ArtFeature::Tail => "tail",
                    v2::ArtFeature::HeadHigherThanBar => "head_higher_than_bar",
                    v2::ArtFeature::OpenMouthLooseLips => "open_mouth_loose_lips",
                    v2::ArtFeature::Wings => "wings",
                    v2::ArtFeature::Sword => "sword",
                    v2::ArtFeature::Shield => "shield",
                    v2::ArtFeature::MeanEyes => "mean_eyes",
                    v2::ArtFeature::Horns => "horns",
                    v2::ArtFeature::Claws => "claws",
                    v2::ArtFeature::Fangs => "fangs",
                    v2::ArtFeature::Footwear => "footwear",
                };
                let Some(fp) = spellwake_engine::program::AsciiTagFingerprint::from_tag(tag) else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                };
                let pf = spellwake_engine::program::PrintingFilter::HasArtTag(fp);
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::DoesNotShareColorWithControllerClothing => {
                ctx.require_tabletop_honor_system()?;
                let tf = spellwake_engine::program::TabletopObjectFilter::DoesNotShareColorWithControllerClothing;
                if clause.tabletop.is_some() && clause.tabletop != Some(tf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.tabletop = Some(tf);
            }
            v2::FilterPredicate::CastByPlayerWearing {
                clothing,
                min_items,
            } => {
                ctx.require_tabletop_honor_system()?;
                let tag = format!("{clothing:?}").to_ascii_lowercase();
                let (Some(fp), Ok(min)) = (
                    spellwake_engine::program::AsciiTagFingerprint::from_tag(&tag),
                    u8::try_from(*min_items),
                ) else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                };
                let tf = spellwake_engine::program::TabletopObjectFilter::CastByPlayerWearing {
                    clothing_tag: fp,
                    min_items: min,
                };
                if clause.tabletop.is_some() && clause.tabletop != Some(tf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.tabletop = Some(tf);
            }
            v2::FilterPredicate::TouchedByThrownCard => {
                ctx.require_tabletop_honor_system()?;
                let tf = spellwake_engine::program::TabletopObjectFilter::TouchedByThrownCard;
                if clause.tabletop.is_some() && clause.tabletop != Some(tf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.tabletop = Some(tf);
            }
            v2::FilterPredicate::CompletelyCoveredByDroppedCards => {
                ctx.require_tabletop_honor_system()?;
                let tf =
                    spellwake_engine::program::TabletopObjectFilter::CompletelyCoveredByDroppedCards;
                if clause.tabletop.is_some() && clause.tabletop != Some(tf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.tabletop = Some(tf);
            }
            v2::FilterPredicate::NameLetterCountCompare { op, reference }
                if matches!(reference.as_ref(), v2::SubjectRef::SelfObject) =>
            {
                let rule = spellwake_engine::program::NameRuleFilter::LetterCountCompareSource(
                    lower_compare_op(*op),
                );
                if clause.name_rule.is_some() && clause.name_rule != Some(rule) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.name_rule = Some(rule);
            }
            v2::FilterPredicate::RefersToInRulesText(inner) => {
                let (any_types, artifact_subtype) = collect_rules_text_ref(inner);
                if any_types.is_empty() && artifact_subtype.is_none() {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                let pf = spellwake_engine::program::PrintingFilter::RulesTextRefersTo {
                    any_types,
                    artifact_subtype,
                };
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::OrEmblemOrGameplayTracker => {
                clause.any_types = clause
                    .any_types
                    .union(spellwake_engine::program::CardTypeMask::EMBLEM)
                    .union(spellwake_engine::program::CardTypeMask::DUNGEON);
                clause.extra_flags = clause.extra_flags.union(
                    spellwake_engine::program::ExtraObjectFlags::OR_EMBLEM_OR_GAMEPLAY_TRACKER,
                );
            }
            v2::FilterPredicate::BannedOrRestrictedInConstructed => {
                let pf = spellwake_engine::program::PrintingFilter::BannedOrRestrictedConstructed;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::FlavorTextLinesCount(val) => {
                let pf = if let Some(n) = lower_value_const(val).and_then(|v| u8::try_from(v).ok())
                {
                    spellwake_engine::program::PrintingFilter::FlavorTextLinesExact(n)
                } else if matches!(val.as_ref(), v2::ValueExpr::ChosenNumber)
                    && (ctx.has_chosen_number
                        || ctx.has_entry_chosen_number
                        || ctx.bindings.last_chosen_number.is_some())
                {
                    spellwake_engine::program::PrintingFilter::FlavorTextLinesChosenNumber(
                        ctx.bindings.last_chosen_number,
                    )
                } else {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                };
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::WithChosenItemInArt => {
                let pf = spellwake_engine::program::PrintingFilter::ChosenArtTag;
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::TouchedByPhysicalDie => {
                ctx.require_tabletop_honor_system()?;
                let tf = spellwake_engine::program::TabletopObjectFilter::TouchedByPhysicalDie;
                if clause.tabletop.is_some() && clause.tabletop != Some(tf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.tabletop = Some(tf);
            }
            v2::FilterPredicate::TouchedBy {
                source,
                negated,
                as_entered,
            } if matches!(source.as_ref(), v2::SubjectRef::SelfObject) => {
                ctx.require_tabletop_honor_system()?;
                let tf = spellwake_engine::program::TabletopObjectFilter::TouchedBySource {
                    negated: *negated,
                    as_entered: *as_entered,
                };
                if clause.tabletop.is_some() && clause.tabletop != Some(tf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.tabletop = Some(tf);
            }
            v2::FilterPredicate::HasChosenWordInTextBox => {
                let pf = spellwake_engine::program::PrintingFilter::HasChosenWordInText {
                    slot: ctx.bindings.last_chosen_text,
                    scope: spellwake_engine::program::WordMatchScope::TEXT_BOX,
                };
                if clause.printing.is_some() && clause.printing != Some(pf) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
                clause.printing = Some(pf);
            }
            v2::FilterPredicate::MatchesDeckChoiceSlot(slot) if slot.is_ascii_alphabetic() => {
                if !clause.set_draft_or_agenda(
                    spellwake_engine::program::DraftOrAgendaFilter::MatchesDeckChoiceSlot(
                        (*slot as u8).to_ascii_uppercase(),
                    ),
                ) {
                    return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
                }
            }
            v2::FilterPredicate::TouchedBy { .. }
            | v2::FilterPredicate::NameLetterCountCompare { .. }
            | v2::FilterPredicate::SharesCompleteWordInNameWith(_)
            | v2::FilterPredicate::LongestNameAmong
            | v2::FilterPredicate::MatchesDeckChoiceSlot(_) => {
                return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
            }
        }
    }

    if *pending_blocking_or_blocked_by {
        return Err(LoweringError::Unsupported(
            "v2:filter:combat:bare-blocking-or-blocked-by",
        ));
    }

    // Apply `AnyOf` predicates after all conjunctive predicates so every outer predicate is
    // faithfully propagated into every disjunctive branch of `ObjectFilter`.
    let mut clauses_out: Vec<ObjectClause> = vec![*clause];
    for subs in deferred_any_of {
        if subs.is_empty() {
            return Err(LoweringError::Unsupported("v2:filter:pred:empty-any-of"));
        }
        let mut next_clauses: Vec<ObjectClause> = Vec::new();
        for sub in subs {
            let sub_f = lower_object_filter(sub, ctx)?;
            for &base in &clauses_out {
                for &sub_clause in sub_f.iter_clauses() {
                    if subs.len() == 1
                        && base.exact_name().is_some()
                        && sub_clause.exact_name().is_some()
                        && base.exact_name() != sub_clause.exact_name()
                    {
                        let mut base_without_name = base;
                        base_without_name.clear_exact_name();
                        next_clauses.push(base);
                        next_clauses.push(merge_clauses(base_without_name, sub_clause)?);
                    } else {
                        next_clauses.push(merge_clauses(base, sub_clause)?);
                    }
                }
            }
        }
        clauses_out = coalesce_disjunctive_clauses(next_clauses);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:any-of-arity"));
        }
    }

    if deferred_exclude_basic_land {
        // De Morgan expansion: `NOT (Basic AND Land)` <=> `(NOT Land) OR (Land AND NOT Basic)`.
        let nonland = ObjectClause {
            forbidden_types: EngineCardTypeMask::LAND,
            ..Default::default()
        };
        let nonbasic_land = ObjectClause {
            required_types: EngineCardTypeMask::LAND,
            forbidden_supertypes: lower_supertype_mask(ast::SupertypeMask::BASIC)?,
            ..Default::default()
        };
        if clauses_out.len() * 2 > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        let mut expanded = Vec::with_capacity(clauses_out.len() * 2);
        for base in clauses_out {
            expanded.push(merge_clauses(base, nonland)?);
            expanded.push(merge_clauses(base, nonbasic_land)?);
        }
        clauses_out = coalesce_disjunctive_clauses(expanded);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
    }

    if deferred_attached_to_creature_or_land {
        if clauses_out.len() * 2 > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
        }
        let mut expanded = Vec::with_capacity(clauses_out.len() * 2);
        for base in clauses_out {
            let mut on_creature = base;
            on_creature.flags = on_creature
                .flags
                .union(ObjectFilterFlags::ATTACHED_TO_CREATURE);
            let mut on_land = base;
            on_land.flags = on_land.flags.union(ObjectFilterFlags::ATTACHED_TO_LAND);
            expanded.push(on_creature);
            expanded.push(on_land);
        }
        clauses_out = coalesce_disjunctive_clauses(expanded);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
        }
    }

    if deferred_or_colorless_over_snow {
        if clauses_out.len() * 2 > 4 {
            return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
        }
        let mut expanded = Vec::with_capacity(clauses_out.len() * 2);
        for base in clauses_out {
            let snow_branch = base;
            let mut colorless_branch = base;
            colorless_branch.required_supertypes = Default::default();
            colorless_branch.flags = colorless_branch
                .flags
                .union(ObjectFilterFlags::CAN_PRODUCE_COLORLESS_MANA);
            expanded.push(snow_branch);
            expanded.push(colorless_branch);
        }
        clauses_out = coalesce_disjunctive_clauses(expanded);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
        }
    }

    if deferred_or_colorless_over_colored_mana {
        if clauses_out.len() * 2 > 4 {
            return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
        }
        let mut expanded = Vec::with_capacity(clauses_out.len() * 2);
        for base in clauses_out {
            let colored_branch = base;
            let mut colorless_branch = base;
            colorless_branch.can_produce_mana = None;
            colorless_branch.flags = colorless_branch
                .flags
                .union(ObjectFilterFlags::CAN_PRODUCE_COLORLESS_MANA);
            expanded.push(colored_branch);
            expanded.push(colorless_branch);
        }
        clauses_out = coalesce_disjunctive_clauses(expanded);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
        }
    }

    if deferred_attacked_or_blocked_this_turn {
        if clauses_out.len() * 2 > 4 {
            return Err(LoweringError::Unsupported(
                "v2:filter:pred:attacked-or-blocked-this-turn",
            ));
        }
        let mut expanded = Vec::with_capacity(clauses_out.len() * 2);
        for base in clauses_out {
            let mut attacked = base;
            attacked.flags = attacked.flags.union(ObjectFilterFlags::ATTACKED_THIS_TURN);
            let mut blocked = base;
            blocked.flags = blocked.flags.union(ObjectFilterFlags::BLOCKED_THIS_TURN);
            expanded.push(attacked);
            expanded.push(blocked);
        }
        clauses_out = coalesce_disjunctive_clauses(expanded);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported(
                "v2:filter:pred:attacked-or-blocked-this-turn",
            ));
        }
    }

    for (flag_a, flag_b) in deferred_flag_disjunctions {
        if clauses_out.len() * 2 > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        let mut expanded = Vec::with_capacity(clauses_out.len() * 2);
        for base in clauses_out {
            let mut branch_a = base;
            branch_a.flags = branch_a.flags.union(flag_a);
            let mut branch_b = base;
            branch_b.flags = branch_b.flags.union(flag_b);
            expanded.push(branch_a);
            expanded.push(branch_b);
        }
        clauses_out = coalesce_disjunctive_clauses(expanded);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
    }

    for (color_a, color_b) in deferred_color_disjunctions {
        if clauses_out.len() * 2 > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        let mut expanded = Vec::with_capacity(clauses_out.len() * 2);
        for base in clauses_out {
            if base.color != ObjectColorFilter::Any {
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
            let mut branch_a = base;
            branch_a.color = color_a;
            let mut branch_b = base;
            branch_b.color = color_b;
            expanded.push(branch_a);
            expanded.push(branch_b);
        }
        clauses_out = coalesce_disjunctive_clauses(expanded);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
    }

    for factors in deferred_demorgan_excludes {
        if clauses_out.len().saturating_mul(factors.len()) > 4 {
            return Err(LoweringError::Unsupported(
                "v2:filter:pred:multi-axis-exclude",
            ));
        }
        let mut expanded = Vec::with_capacity(clauses_out.len() * factors.len());
        for base in clauses_out {
            for factor in &factors {
                let mut branch = base;
                apply_excluded_group_filter(&mut branch, factor, ctx)?;
                expanded.push(branch);
            }
        }
        clauses_out = coalesce_disjunctive_clauses(expanded);
        if clauses_out.len() > 4 {
            return Err(LoweringError::Unsupported(
                "v2:filter:pred:multi-axis-exclude",
            ));
        }
    }

    Ok(clauses_out)
}

fn is_basic_land_only_filter(ex: &v2::ObjectFilter) -> bool {
    let is_land = (ex.all_types == ast::CardTypeMask::LAND && ex.any_types.is_empty())
        || (ex.any_types == ast::CardTypeMask::LAND && ex.all_types.is_empty());
    is_land
        && ex.required_supertypes == ast::SupertypeMask::BASIC
        && ex.forbidden_types.is_empty()
        && ex.forbidden_supertypes.is_empty()
        && ex.subtypes.is_empty()
        && ex.forbidden_subtypes.is_empty()
        && ex.any_colors.is_empty()
        && ex.forbidden_colors.is_empty()
        && ex.color_arity.is_none()
        && ex.controller.is_none()
        && ex.owner.is_none()
        && ex.zones.is_empty()
        && ex.combat.is_none()
        && ex.tapped.is_none()
        && ex.token.is_none()
        && ex.required_keywords.is_empty()
        && ex.forbidden_keywords.is_empty()
        && ex.stat_bounds.is_empty()
        && ex.flags.is_empty()
        && ex.predicates.is_empty()
}

fn is_self_combat_ref(subj: &v2::SubjectRef, ctx: &LowerCtx<'_>) -> bool {
    matches!(
        subj,
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
    ) || (!ctx.has_object_target
        && !ctx.attached_host_antecedent
        && (ctx.self_antecedent || !ctx.in_trigger)
        && matches!(
            subj,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
        ))
}

fn is_attached_host_combat_ref(subj: &v2::SubjectRef, ctx: &LowerCtx<'_>) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
                | v2::AnaphoraRef::EnchantedPermanent
                | v2::AnaphoraRef::EquippedCreature
        )
    ) || (!ctx.has_object_target
        && ctx.attached_host_antecedent
        && matches!(
            subj,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
        ))
}

fn is_plain_planeswalker_controlled_by(subj: &v2::SubjectRef, want_you: bool) -> bool {
    let (v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt)) = subj
    else {
        return false;
    };
    let pw_only = (flt.all_types == ast::CardTypeMask::PLANESWALKER && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::PLANESWALKER && flt.all_types.is_empty());
    let ctrl_ok = if want_you {
        flt.controller == Some(ast::ControllerRelation::You)
    } else {
        matches!(
            flt.controller,
            Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents)
        )
    };
    pw_only
        && ctrl_ok
        && flt.zones.is_empty()
        && flt.subtypes.is_empty()
        && is_plain_anchor_count_filter(flt)
}

fn is_plain_opponent_attackable_permanent(subj: &v2::SubjectRef) -> bool {
    let (v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt)) = subj
    else {
        return false;
    };
    let attackable_mask = ast::CardTypeMask::PLANESWALKER.0 | ast::CardTypeMask::BATTLE.0;
    let type_ok = flt.any_permanent
        || (!flt.any_types.is_empty()
            && flt.all_types.is_empty()
            && (flt.any_types.0 & !attackable_mask) == 0)
        || (!flt.all_types.is_empty()
            && flt.any_types.is_empty()
            && (flt.all_types.0 & !attackable_mask) == 0);
    let ctrl_ok = matches!(
        flt.controller,
        None | Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents)
    );
    type_ok
        && ctrl_ok
        && flt.zones.is_empty()
        && flt.subtypes.is_empty()
        && is_plain_anchor_count_filter(flt)
}

fn is_plain_planeswalker_controlled_by_opponent_or_them(subj: &v2::SubjectRef) -> bool {
    let (v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt)) = subj
    else {
        return false;
    };
    let pw_only = (flt.all_types == ast::CardTypeMask::PLANESWALKER && flt.any_types.is_empty())
        || (flt.any_types == ast::CardTypeMask::PLANESWALKER && flt.all_types.is_empty());
    let ctrl_ok = matches!(
        flt.controller,
        Some(
            ast::ControllerRelation::Opponent
                | ast::ControllerRelation::Opponents
                | ast::ControllerRelation::ThatPlayer
        )
    );
    pw_only
        && ctrl_ok
        && flt.zones.is_empty()
        && flt.subtypes.is_empty()
        && is_plain_anchor_count_filter(flt)
}

fn is_plain_owner_attackable_permanent(subj: &v2::SubjectRef) -> bool {
    let (v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt)) = subj
    else {
        return false;
    };
    let attackable_mask = ast::CardTypeMask::PLANESWALKER.0 | ast::CardTypeMask::BATTLE.0;
    let type_ok = flt.any_permanent
        || (!flt.any_types.is_empty()
            && flt.all_types.is_empty()
            && (flt.any_types.0 & !attackable_mask) == 0)
        || (!flt.all_types.is_empty()
            && flt.any_types.is_empty()
            && (flt.all_types.0 & !attackable_mask) == 0);
    let ctrl_ok = matches!(
        flt.controller,
        Some(ast::ControllerRelation::OwnerThatPlayer)
    );
    type_ok
        && ctrl_ok
        && flt.zones.is_empty()
        && flt.subtypes.is_empty()
        && is_plain_anchor_count_filter(flt)
}

fn is_target_combat_ref(subj: &v2::SubjectRef, ctx: &LowerCtx<'_>) -> bool {
    matches!(subj, v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget))
        || (ctx.has_object_target
            && matches!(
                subj,
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
            ))
}

fn is_plural_target_combat_ref(subj: &v2::SubjectRef, ctx: &LowerCtx<'_>) -> bool {
    (ctx.has_object_target || ctx.delayed_tag_key.is_some())
        && matches!(
            subj,
            v2::SubjectRef::OneOfThem(v2::ValueExpr::Const(1))
                | v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::Them
                        | v2::AnaphoraRef::ThoseCreatures
                        | v2::AnaphoraRef::ThosePermanents
                )
        )
}

fn is_trigger_combat_ref(subj: &v2::SubjectRef, ctx: &LowerCtx<'_>) -> bool {
    ctx.in_trigger
        && !ctx.has_object_target
        && !ctx.self_antecedent
        && !ctx.attached_host_antecedent
        && matches!(
            subj,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
        )
}

fn is_bare_blocking_combat_filter(f: &v2::ObjectFilter) -> bool {
    f.combat == Some(ast::CombatState::Blocking)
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

fn apply_combat_targets_subject(
    clause: &mut ObjectClause,
    pending_blocking_or_blocked_by: &mut bool,
    subj: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    if *pending_blocking_or_blocked_by {
        if is_self_combat_ref(subj, ctx) {
            clause.combat = CombatFilter::BlockingOrBlockedBySource;
            *pending_blocking_or_blocked_by = false;
            return Ok(());
        }
        if is_attached_host_combat_ref(subj, ctx) {
            clause.combat = CombatFilter::BlockingOrBlockedByAttachedHost;
            *pending_blocking_or_blocked_by = false;
            return Ok(());
        }
        if is_target_combat_ref(subj, ctx) {
            clause.combat = CombatFilter::BlockingOrBlockedByTarget;
            *pending_blocking_or_blocked_by = false;
            return Ok(());
        }
        if is_trigger_combat_ref(subj, ctx) {
            clause.combat = CombatFilter::BlockingOrBlockedByTrigger;
            *pending_blocking_or_blocked_by = false;
            return Ok(());
        }
        return Err(LoweringError::Unsupported("v2:filter:pred:targets-subject"));
    }
    match clause.combat {
        CombatFilter::Blocking => {
            if is_self_combat_ref(subj, ctx) {
                clause.combat = CombatFilter::BlockingSource;
                return Ok(());
            }
            if is_attached_host_combat_ref(subj, ctx) {
                clause.combat = CombatFilter::BlockingAttachedHost;
                return Ok(());
            }
            if is_target_combat_ref(subj, ctx) {
                clause.combat = CombatFilter::BlockingTarget;
                return Ok(());
            }
            if is_trigger_combat_ref(subj, ctx) {
                clause.combat = CombatFilter::BlockingTrigger;
                return Ok(());
            }
        }
        CombatFilter::Blocked => {
            if is_self_combat_ref(subj, ctx) {
                clause.combat = CombatFilter::BlockedBySource;
                return Ok(());
            }
            if is_attached_host_combat_ref(subj, ctx) {
                clause.combat = CombatFilter::BlockedByAttachedHost;
                return Ok(());
            }
            if is_target_combat_ref(subj, ctx) {
                clause.combat = CombatFilter::BlockedByTarget;
                return Ok(());
            }
            if is_trigger_combat_ref(subj, ctx) {
                clause.combat = CombatFilter::BlockedByTrigger;
                return Ok(());
            }
        }
        CombatFilter::Attacking => match subj {
            v2::SubjectRef::Player(v2::PlayerRef::You) => {
                clause.combat = CombatFilter::AttackingController;
                return Ok(());
            }
            v2::SubjectRef::Player(v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent) => {
                clause.combat = CombatFilter::AttackingOpponent;
                return Ok(());
            }
            v2::SubjectRef::Player(v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer) => {
                clause.combat = CombatFilter::AttackingPlayer;
                return Ok(());
            }
            v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                if ctx.in_trigger && ctx.trigger_has_participant =>
            {
                clause.combat = CombatFilter::AttackingRelatedPlayer;
                return Ok(());
            }
            v2::SubjectRef::Group(inner) if is_bare_blocking_combat_filter(inner) => {
                clause.combat = CombatFilter::AttackingOrBlocking;
                return Ok(());
            }
            v2::SubjectRef::Compound(parts)
            | v2::SubjectRef::CompoundChoice { items: parts, .. }
                if parts.len() == 2 =>
            {
                let (a, b) = (&parts[0], &parts[1]);
                if (matches!(a, v2::SubjectRef::Player(v2::PlayerRef::You))
                    && is_plain_planeswalker_controlled_by(b, true))
                    || (matches!(b, v2::SubjectRef::Player(v2::PlayerRef::You))
                        && is_plain_planeswalker_controlled_by(a, true))
                {
                    clause.combat = CombatFilter::AttackingControllerOrPlaneswalker;
                    return Ok(());
                }
                if (matches!(
                    a,
                    v2::SubjectRef::Player(
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
                    )
                ) && is_plain_planeswalker_controlled_by(b, false))
                    || (matches!(
                        b,
                        v2::SubjectRef::Player(
                            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
                        )
                    ) && is_plain_planeswalker_controlled_by(a, false))
                {
                    clause.combat = CombatFilter::AttackingOpponentOrPlaneswalker;
                    return Ok(());
                }
            }
            _ => {}
        },
        CombatFilter::Any
            if clause
                .flags
                .contains(ObjectFilterFlags::DEALT_DAMAGE_THIS_TURN)
                && is_self_combat_ref(subj, ctx) =>
        {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN);
            return Ok(());
        }
        CombatFilter::Any if matches!(subj, v2::SubjectRef::AnyTarget) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::HAS_AT_LEAST_ONE_TARGET);
            return Ok(());
        }
        CombatFilter::Any if is_self_combat_ref(subj, ctx) => {
            clause.flags = clause.flags.union(ObjectFilterFlags::TARGETS_SOURCE);
            return Ok(());
        }
        CombatFilter::Any
            if matches!(
                subj,
                v2::SubjectRef::Group(flt)
                    | v2::SubjectRef::All(flt)
                    | v2::SubjectRef::Each(flt)
                    if is_plain_commander_filter(flt)
            ) =>
        {
            clause.flags = clause.flags.union(ObjectFilterFlags::TARGETS_COMMANDER);
            return Ok(());
        }
        CombatFilter::Any
            if matches!(
                subj,
                v2::SubjectRef::Group(flt)
                    | v2::SubjectRef::All(flt)
                    | v2::SubjectRef::Each(flt)
                    if is_plain_controlled_permanent_filter(flt)
            ) =>
        {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::TARGETS_CONTROLLED_PERMANENT);
            return Ok(());
        }
        CombatFilter::Any
            if clause.target_requirement.is_none()
                && let Some(req) = try_lower_spell_target_requirement(subj) =>
        {
            clause.target_requirement = Some(req);
            return Ok(());
        }
        _ => {}
    }
    Err(LoweringError::Unsupported("v2:filter:pred:targets-subject"))
}

fn try_lower_spell_target_requirement(
    subj: &v2::SubjectRef,
) -> Option<spellwake_engine::program::SpellTargetRequirement> {
    use spellwake_engine::program::{CardTypeMask, ControllerFilter, SpellTargetRequirement};
    fn lower_player_cf(p: v2::PlayerRef) -> Option<ControllerFilter> {
        match p {
            v2::PlayerRef::You => Some(ControllerFilter::You),
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => Some(ControllerFilter::Any),
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                Some(ControllerFilter::Opponent)
            }
            _ => None,
        }
    }
    fn lower_controller_rel(rel: ast::ControllerRelation) -> Option<ControllerFilter> {
        match rel {
            ast::ControllerRelation::You => Some(ControllerFilter::You),
            ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents => {
                Some(ControllerFilter::Opponent)
            }
            _ => None,
        }
    }
    fn lower_obj_part(
        flt: &v2::ObjectFilter,
    ) -> Option<(bool, CardTypeMask, ControllerFilter, Option<i16>)> {
        if !flt.forbidden_types.is_empty()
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
            || !flt.flags.is_empty()
            || !flt.predicates.is_empty()
            || flt.any_card
            || flt.any_spell
            || flt.is_ability
        {
            return None;
        }
        let ctrl = match flt.controller {
            None => ControllerFilter::Any,
            Some(rel) => lower_controller_rel(rel)?,
        };
        let min_power = match flt.stat_bounds.as_slice() {
            [] => None,
            [bound]
                if bound.stat == ast::StatKind::Power
                    && bound.op == ast::CompareOp::Ge
                    && let v2::ValueExpr::Const(n) = *bound.value =>
            {
                Some(i16::try_from(n).ok()?)
            }
            _ => return None,
        };
        let types = if flt.any_permanent {
            CardTypeMask::EMPTY
        } else {
            let raw = if !flt.any_types.is_empty() && flt.all_types.is_empty() {
                flt.any_types
            } else if !flt.all_types.is_empty() && flt.any_types.is_empty() {
                flt.all_types
            } else {
                return None;
            };
            let mask = lower_card_type_set(raw)
                .into_iter()
                .fold(CardTypeMask::EMPTY, CardTypeMask::with);
            if mask.is_empty() {
                return None;
            }
            mask
        };
        Some((flt.any_permanent, types, ctrl, min_power))
    }

    let mut player: Option<ControllerFilter> = None;
    let mut obj: Option<(bool, CardTypeMask, ControllerFilter, Option<i16>)> = None;
    let parts: &[v2::SubjectRef] = match subj {
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. }
            if !parts.is_empty() =>
        {
            parts.as_slice()
        }
        single => std::slice::from_ref(single),
    };
    for part in parts {
        match part {
            v2::SubjectRef::Player(p) => {
                if player.is_some() {
                    return None;
                }
                player = Some(lower_player_cf(*p)?);
            }
            v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) => {
                let parsed = lower_obj_part(flt)?;
                if let Some((any_p, types, ctrl, mp)) = &mut obj {
                    if *ctrl != parsed.2 || *mp != parsed.3 {
                        return None;
                    }
                    *any_p |= parsed.0;
                    *types = types.union(parsed.1);
                } else {
                    obj = Some(parsed);
                }
            }
            _ => return None,
        }
    }
    let (any_permanent, object_types, object_controller, min_power) =
        obj.unwrap_or((false, CardTypeMask::EMPTY, ControllerFilter::Any, None));
    if player.is_none() && !any_permanent && object_types.is_empty() {
        return None;
    }
    Some(SpellTargetRequirement {
        player,
        any_permanent,
        object_types,
        object_controller,
        min_power,
    })
}

fn is_plain_shares_ref_filter(f: &v2::ObjectFilter) -> bool {
    f.forbidden_types.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.predicates.is_empty()
        && !f.is_ability
}

fn is_shares_ref_controlled_bf(f: &v2::ObjectFilter) -> bool {
    (f.controller == Some(ast::ControllerRelation::You)
        && (f.zones.is_empty()
            || matches!(
                f.zones.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Battlefield,
                    owner: v2::ZoneOwner::Default
                        | v2::ZoneOwner::Any
                        | v2::ZoneOwner::All
                        | v2::ZoneOwner::You
                }]
            )))
        || (f.controller.is_none()
            && matches!(
                f.zones.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Battlefield,
                    owner: v2::ZoneOwner::You
                }]
            ))
}

fn is_shares_ref_single_type(f: &v2::ObjectFilter, want: ast::CardTypeMask) -> bool {
    (f.all_types == want && f.any_types.is_empty())
        || (f.any_types == want && f.all_types.is_empty())
}

fn match_shares_property_group_flag(
    property: v2::SharedProperty,
    negated: bool,
    ref_flt: &v2::ObjectFilter,
    filter_zones: &[v2::ZoneRef],
) -> Option<ObjectFilterFlags> {
    if !is_plain_shares_ref_filter(ref_flt) {
        return None;
    }
    let no_types = ref_flt.all_types.is_empty() && ref_flt.any_types.is_empty();
    let plain_card_ref = no_types
        && ref_flt.required_supertypes.is_empty()
        && ref_flt.controller.is_none()
        && ref_flt.token.is_none()
        && !ref_flt.any_permanent
        && !ref_flt.any_spell;

    if property == v2::SharedProperty::Name && !negated {
        if plain_card_ref && ref_flt.flags.is_empty() {
            if matches!(
                ref_flt.zones.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Graveyard,
                    owner: v2::ZoneOwner::You | v2::ZoneOwner::Default
                }]
            ) {
                return Some(ObjectFilterFlags::SAME_NAME_AS_OWN_GRAVEYARD_CARD);
            }
            if matches!(
                ref_flt.zones.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Graveyard,
                    owner: v2::ZoneOwner::ThatPlayer
                        | v2::ZoneOwner::ItsOwner
                        | v2::ZoneOwner::TheirOwners
                        | v2::ZoneOwner::ItsController
                        | v2::ZoneOwner::TheirControllers
                }]
            ) {
                return Some(ObjectFilterFlags::SAME_NAME_AS_OBJECT_CONTROLLER_GRAVEYARD_CARD);
            }
        }
        if plain_card_ref
            && ref_flt.flags == v2::FilterFlags::EXILED_WITH_SELF
            && (ref_flt.zones.is_empty()
                || matches!(
                    ref_flt.zones.as_slice(),
                    [v2::ZoneRef {
                        zone: v2::ZoneKind::Exile,
                        ..
                    }]
                ))
        {
            return Some(ObjectFilterFlags::SAME_NAME_AS_LINKED_EXILE);
        }
        if plain_card_ref && ref_flt.flags == v2::FilterFlags::EXCLUDE_SELF {
            let same_hand = filter_zones.is_empty()
                && matches!(
                    ref_flt.zones.as_slice(),
                    [v2::ZoneRef {
                        zone: v2::ZoneKind::Hand,
                        owner: v2::ZoneOwner::ThatPlayer
                            | v2::ZoneOwner::You
                            | v2::ZoneOwner::Default
                            | v2::ZoneOwner::ItsOwner
                            | v2::ZoneOwner::TheirOwners
                            | v2::ZoneOwner::ItsController
                            | v2::ZoneOwner::TheirControllers
                    }]
                );
            let same_explicit_zone =
                !filter_zones.is_empty() && filter_zones == ref_flt.zones.as_slice();
            if same_hand || same_explicit_zone {
                return Some(ObjectFilterFlags::SAME_NAME_AS_OTHER_CARD_IN_SAME_ZONE);
            }
        }
        if no_types
            && ref_flt.token.is_none()
            && ref_flt.flags.is_empty()
            && !ref_flt.any_card
            && !ref_flt.any_spell
            && is_shares_ref_controlled_bf(ref_flt)
        {
            if ref_flt.required_supertypes.is_empty() {
                return Some(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_PERMANENT);
            }
            if ref_flt.required_supertypes == ast::SupertypeMask::LEGENDARY {
                return Some(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_LEGENDARY_PERMANENT);
            }
        }
        if no_types
            && ref_flt.required_supertypes.is_empty()
            && ref_flt.controller.is_none()
            && ref_flt.token == Some(false)
            && ref_flt.flags.is_empty()
            && !ref_flt.any_card
            && !ref_flt.any_spell
            && (ref_flt.zones.is_empty()
                || matches!(
                    ref_flt.zones.as_slice(),
                    [v2::ZoneRef {
                        zone: v2::ZoneKind::Battlefield,
                        owner: v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All
                    }]
                ))
        {
            return Some(ObjectFilterFlags::SAME_NAME_AS_ANY_NONTOKEN_PERMANENT);
        }
        if no_types
            && ref_flt.required_supertypes.is_empty()
            && ref_flt.controller.is_none()
            && ref_flt.token.is_none()
            && ref_flt.flags == v2::FilterFlags::EXCLUDE_SELF
            && !ref_flt.any_card
            && !ref_flt.any_spell
            && (ref_flt.zones.is_empty()
                || matches!(
                    ref_flt.zones.as_slice(),
                    [v2::ZoneRef {
                        zone: v2::ZoneKind::Battlefield,
                        owner: v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All
                    }]
                ))
        {
            return Some(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_BATTLEFIELD);
        }
    }

    if property == v2::SharedProperty::CreatureType
        && !negated
        && is_shares_ref_single_type(ref_flt, ast::CardTypeMask::CREATURE)
        && ref_flt.required_supertypes.is_empty()
        && ref_flt.token.is_none()
        && ref_flt.flags.is_empty()
        && !ref_flt.any_card
        && !ref_flt.any_spell
        && is_shares_ref_controlled_bf(ref_flt)
    {
        return Some(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_CONTROLLED_CREATURE);
    }

    if property == v2::SharedProperty::Color
        && !negated
        && is_shares_ref_single_type(ref_flt, ast::CardTypeMask::CREATURE)
        && ref_flt.required_supertypes == ast::SupertypeMask::LEGENDARY
        && ref_flt.token.is_none()
        && ref_flt.flags.is_empty()
        && !ref_flt.any_card
        && !ref_flt.any_spell
        && is_shares_ref_controlled_bf(ref_flt)
    {
        return Some(ObjectFilterFlags::SHARES_COLOR_WITH_CONTROLLED_LEGENDARY_CREATURE);
    }

    if property == v2::SharedProperty::LandType
        && negated
        && is_shares_ref_single_type(ref_flt, ast::CardTypeMask::LAND)
        && ref_flt.required_supertypes.is_empty()
        && ref_flt.token.is_none()
        && ref_flt.flags.is_empty()
        && !ref_flt.any_card
        && !ref_flt.any_spell
        && is_shares_ref_controlled_bf(ref_flt)
    {
        return Some(ObjectFilterFlags::NO_SHARED_LAND_TYPE_WITH_CONTROLLED_LAND);
    }

    None
}

fn apply_shares_property(
    clause: &mut ObjectClause,
    property: v2::SharedProperty,
    reference: &v2::SubjectRef,
    negated: bool,
    filter_zones: &[v2::ZoneRef],
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    let shared_stat = match property {
        v2::SharedProperty::ManaValue => Some(ast::StatKind::ManaValue),
        v2::SharedProperty::Power => Some(ast::StatKind::Power),
        v2::SharedProperty::Toughness => Some(ast::StatKind::Toughness),
        _ => None,
    };
    if let Some(stat) = shared_stat {
        let stat_expr = v2::ValueExpr::ObjectStat {
            subject: Box::new(reference.clone()),
            stat,
        };
        let op = if negated {
            Comparison::NotEqual
        } else {
            Comparison::Equal
        };
        let Some(anchor) = lower_dynamic_stat_anchor(&stat_expr, ctx) else {
            let is_bound_anaphora = matches!(
                reference,
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatSpell
                        | v2::AnaphoraRef::ThatLand
                        | v2::AnaphoraRef::ThatToken
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::SacrificedObject
                        | v2::AnaphoraRef::RevealedCard
                        | v2::AnaphoraRef::ChosenObject
                )
            );
            if is_bound_anaphora
                && clause.bound_relation.is_none()
                && let Some(binding) = ctx.in_loop_object.or(ctx.last_moved_binding)
            {
                let relation = match stat {
                    ast::StatKind::ManaValue => Some(
                        spellwake_engine::program::ObjectRelation::ManaValueCompare(op),
                    ),
                    ast::StatKind::Power => {
                        Some(spellwake_engine::program::ObjectRelation::PowerCompare(op))
                    }
                    ast::StatKind::Toughness => Some(
                        spellwake_engine::program::ObjectRelation::ToughnessCompare(op),
                    ),
                    ast::StatKind::Loyalty => None,
                };
                if let Some(relation) = relation {
                    clause.bound_relation =
                        Some(spellwake_engine::program::BoundObjectRelation { binding, relation });
                    return Ok(());
                }
            }
            if !(property == v2::SharedProperty::ManaValue
                && matches!(
                    reference,
                    v2::SubjectRef::Group(ref_flt)
                        | v2::SubjectRef::All(ref_flt)
                        | v2::SubjectRef::Each(ref_flt)
                        | v2::SubjectRef::Counted { filter: ref_flt, .. }
                        if ref_flt.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
                ))
            {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:shares-property-ref",
                ));
            }
            // Fall through to `ObjectRelationPredicate` (`AnotherInBound` / `AnotherInLastMoved`).
            return apply_relation_predicate(
                clause,
                property,
                if let Some(binding) = ctx.last_moved_binding {
                    spellwake_engine::program::RelationReference::AnotherInBound(binding)
                } else {
                    spellwake_engine::program::RelationReference::AnotherInLastMoved
                },
                negated,
                false,
                "v2:filter:pred:shares-property-ref",
            );
        };
        match stat {
            ast::StatKind::ManaValue => {
                if clause.mana_value != ManaValueFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-mana-value-bounds",
                    ));
                }
                clause.mana_value = ManaValueFilter::CompareAnchor { op, anchor };
            }
            ast::StatKind::Power => {
                if clause.power != PowerFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-power-bounds",
                    ));
                }
                clause.power = PowerFilter::CompareAnchor { op, anchor };
            }
            ast::StatKind::Toughness => {
                if clause.toughness != ToughnessFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-toughness-bounds",
                    ));
                }
                clause.toughness = ToughnessFilter::CompareAnchor { op, anchor };
            }
            ast::StatKind::Loyalty => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:shares-property-ref",
                ));
            }
        }
        return Ok(());
    }

    if property == v2::SharedProperty::CreatureType
        && !negated
        && (matches!(
            reference,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EquippedCreature
                    | v2::AnaphoraRef::EnchantedPermanent
            )
        ) || (ctx.attached_host_antecedent
            && !ctx.has_object_target
            && ctx.last_moved_binding.is_none()
            && matches!(
                reference,
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
            )))
    {
        clause.flags = clause
            .flags
            .union(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_HOST);
        return Ok(());
    }

    let is_source_ref = matches!(
        reference,
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
    ) || (!ctx.has_object_target
        && (!ctx.in_trigger || ctx.self_antecedent)
        && ctx.last_moved_binding.is_none()
        && ctx.in_loop_object.is_none()
        && matches!(
            reference,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::ThatObject
            )
        ));
    if is_source_ref {
        return match (property, negated) {
            (v2::SharedProperty::Color, false) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::SHARES_COLOR_WITH_SOURCE);
                Ok(())
            }
            (v2::SharedProperty::CreatureType, false) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_SOURCE);
                Ok(())
            }
            (v2::SharedProperty::CardType, false) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_SOURCE);
                Ok(())
            }
            (v2::SharedProperty::Name, false) => {
                clause.flags = clause.flags.union(ObjectFilterFlags::SAME_NAME_AS_SOURCE);
                Ok(())
            }
            (v2::SharedProperty::Name, true) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DIFFERENT_NAME_FROM_SOURCE);
                Ok(())
            }
            _ => apply_relation_predicate(
                clause,
                property,
                spellwake_engine::program::RelationReference::Source,
                negated,
                false,
                "v2:filter:pred:shares-property-source",
            ),
        };
    }

    if let v2::SubjectRef::Group(ref_flt) = reference {
        if ctx.in_trigger
            && ctx.trigger_is_spell_cast
            && !ctx.has_object_target
            && ctx.last_moved_binding.is_none()
            && ref_flt.any_spell
            && is_plain_shares_ref_filter(ref_flt)
            && ref_flt.all_types.is_empty()
            && ref_flt.any_types.is_empty()
            && ref_flt.required_supertypes.is_empty()
            && ref_flt.controller.is_none()
            && ref_flt.zones.is_empty()
            && ref_flt.token.is_none()
            && ref_flt.flags.is_empty()
            && !ref_flt.any_permanent
            && !ref_flt.any_card
        {
            return apply_shares_property_with_trigger(clause, property, negated);
        }
        if let Some(flag) =
            match_shares_property_group_flag(property, negated, ref_flt, filter_zones)
        {
            clause.flags = clause.flags.union(flag);
            return Ok(());
        }
        let plain_prior_action_ref = ref_flt.forbidden_types.is_empty()
            && ref_flt.forbidden_supertypes.is_empty()
            && ref_flt.subtypes.is_empty()
            && ref_flt.forbidden_subtypes.is_empty()
            && ref_flt.any_colors.is_empty()
            && ref_flt.forbidden_colors.is_empty()
            && ref_flt.color_arity.is_none()
            && ref_flt.owner.is_none()
            && ref_flt.combat.is_none()
            && ref_flt.tapped.is_none()
            && ref_flt.required_keywords.is_empty()
            && ref_flt.forbidden_keywords.is_empty()
            && ref_flt.stat_bounds.is_empty()
            && ref_flt.flags.is_empty()
            && !ref_flt.is_ability
            && (matches!(
                ref_flt.predicates.as_slice(),
                [v2::FilterPredicate::AffectedByPriorAction(
                    v2::PriorActionKind::ExiledThisWay
                        | v2::PriorActionKind::SacrificedThisWay
                        | v2::PriorActionKind::DestroyedThisWay
                        | v2::PriorActionKind::DiscardedThisWay
                        | v2::PriorActionKind::RevealedThisWay
                        | v2::PriorActionKind::ReturnedThisWay
                        | v2::PriorActionKind::MilledThisWay
                        | v2::PriorActionKind::SearchedThisWay
                        | v2::PriorActionKind::CreatedThisWay
                        | v2::PriorActionKind::ShuffledThisWay
                        | v2::PriorActionKind::PutIntoHandThisWay
                )]
            ) || (ctx.last_moved_binding.is_some()
                && matches!(
                    ref_flt.predicates.as_slice(),
                    [v2::FilterPredicate::AffectedByPriorAction(
                        v2::PriorActionKind::ChosenThisWay
                            | v2::PriorActionKind::TappedThisWay
                            | v2::PriorActionKind::GoadedThisWay
                            | v2::PriorActionKind::CounteredThisWay
                            | v2::PriorActionKind::GainedControlThisWay
                            | v2::PriorActionKind::PhasedOutThisWay
                            | v2::PriorActionKind::BecameCreatureThisWay
                    )]
                )));
        if plain_prior_action_ref {
            return apply_shares_property_with_last_moved(clause, property, negated);
        }
    } else if let v2::SubjectRef::Each(ref_flt) | v2::SubjectRef::All(ref_flt) = reference
        && ref_flt.forbidden_types.is_empty()
        && ref_flt.forbidden_supertypes.is_empty()
        && ref_flt.subtypes.is_empty()
        && ref_flt.forbidden_subtypes.is_empty()
        && ref_flt.any_colors.is_empty()
        && ref_flt.forbidden_colors.is_empty()
        && ref_flt.color_arity.is_none()
        && ref_flt.owner.is_none()
        && ref_flt.combat.is_none()
        && ref_flt.tapped.is_none()
        && ref_flt.required_keywords.is_empty()
        && ref_flt.forbidden_keywords.is_empty()
        && ref_flt.stat_bounds.is_empty()
        && ref_flt.flags.is_empty()
        && ref_flt.controller.is_none()
        && ref_flt.zones.is_empty()
        && !ref_flt.is_ability
        && matches!(
            ref_flt.predicates.as_slice(),
            [v2::FilterPredicate::AffectedByPriorAction(
                v2::PriorActionKind::TappedThisWay
            )]
        )
        && (ctx.last_tapped_cost || ctx.last_moved_binding.is_some())
    {
        return apply_relation_predicate(
            clause,
            property,
            spellwake_engine::program::RelationReference::LastMoved,
            negated,
            true,
            "v2:filter:pred:shares-property-ref",
        );
    } else if negated
        && let v2::SubjectRef::Each(ref_flt) | v2::SubjectRef::All(ref_flt) = reference
        && let Some(flag) =
            match_shares_property_group_flag(property, negated, ref_flt, filter_zones)
    {
        clause.flags = clause.flags.union(flag);
        return Ok(());
    }

    if property == v2::SharedProperty::Name
        && !negated
        && let v2::SubjectRef::Group(ref_flt)
        | v2::SubjectRef::Each(ref_flt)
        | v2::SubjectRef::All(ref_flt) = reference
        && is_plain_shares_ref_filter(ref_flt)
        && ref_flt.required_supertypes.is_empty()
        && ref_flt.token.is_none()
        && !ref_flt.any_card
        && !ref_flt.any_spell
        && ref_flt.flags == v2::FilterFlags::EXCLUDE_SELF
        && is_shares_ref_controlled_bf(ref_flt)
    {
        clause.flags = clause
            .flags
            .union(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_CONTROLLED);
        return Ok(());
    }

    if property == v2::SharedProperty::Name
        && negated
        && let v2::SubjectRef::Group(ref_flt)
        | v2::SubjectRef::Each(ref_flt)
        | v2::SubjectRef::All(ref_flt) = reference
        && ref_flt.forbidden_types.is_empty()
        && ref_flt.required_supertypes.is_empty()
        && ref_flt.forbidden_supertypes.is_empty()
        && ref_flt.forbidden_subtypes.is_empty()
        && ref_flt.any_colors.is_empty()
        && ref_flt.forbidden_colors.is_empty()
        && ref_flt.color_arity.is_none()
        && ref_flt.owner.is_none()
        && ref_flt.combat.is_none()
        && ref_flt.tapped.is_none()
        && ref_flt.required_keywords.is_empty()
        && ref_flt.forbidden_keywords.is_empty()
        && ref_flt.stat_bounds.is_empty()
        && !ref_flt.any_card
        && !ref_flt.any_spell
        && !ref_flt.is_ability
    {
        let is_plain_controlled = ref_flt.predicates.is_empty()
            && ref_flt.subtypes.len() <= 1
            && is_shares_ref_controlled_bf(ref_flt)
            && (ref_flt.flags.is_empty() || ref_flt.flags == v2::FilterFlags::EXCLUDE_SELF);
        let is_curse_on_enchanted = ref_flt.flags.is_empty()
            && ref_flt.controller.is_none()
            && ref_flt.zones.is_empty()
            && ref_flt.subtypes.len() == 1
            && ref_flt.subtypes[0].eq_ignore_ascii_case("Curse")
            && matches!(
                ref_flt.predicates.as_slice(),
                [v2::FilterPredicate::AttachedTo(subj)]
                    if matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Player(
                            v2::PlayerRef::EnchantedPlayer | v2::PlayerRef::ThatPlayer
                        )
                    )
            );
        if is_plain_controlled {
            let flag = if ref_flt.all_types.is_empty()
                && ref_flt.any_types.is_empty()
                && ref_flt.subtypes.is_empty()
                && ref_flt.token.is_none()
            {
                ObjectFilterFlags::UNIQUE_NAME_AMONG_CONTROLLED
            } else {
                ObjectFilterFlags::DIFFERENT_NAME_FROM_EACH_CONTROLLED
            };
            clause.flags = clause.flags.union(flag);
            return Ok(());
        }
        if is_curse_on_enchanted {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::DIFFERENT_NAME_FROM_EACH_CONTROLLED);
            return Ok(());
        }
    }

    if property == v2::SharedProperty::CreatureType && negated {
        let is_controlled_creature_ref = |f: &v2::ObjectFilter| -> (bool, bool) {
            let has_among_prior = matches!(
                f.predicates.as_slice(),
                [v2::FilterPredicate::AmongPriorCards]
            );
            let ok = is_shares_ref_single_type(f, ast::CardTypeMask::CREATURE)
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
                && !f.any_card
                && !f.any_spell
                && !f.is_ability
                && (f.predicates.is_empty() || has_among_prior)
                && is_shares_ref_controlled_bf(f);
            (ok, has_among_prior)
        };
        let is_own_gy_creature_ref = |f: &v2::ObjectFilter| -> bool {
            is_shares_ref_single_type(f, ast::CardTypeMask::CREATURE)
                && is_plain_shares_ref_filter(f)
                && f.required_supertypes.is_empty()
                && f.controller.is_none()
                && f.token.is_none()
                && f.flags.is_empty()
                && !f.any_spell
                && matches!(
                    f.zones.as_slice(),
                    [v2::ZoneRef {
                        zone: v2::ZoneKind::Graveyard,
                        owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
                    }]
                )
        };
        match reference {
            v2::SubjectRef::Compound(parts)
            | v2::SubjectRef::CompoundChoice { items: parts, .. }
                if parts.len() == 2 =>
            {
                fn extract_group_flt(s: &v2::SubjectRef) -> Option<&v2::ObjectFilter> {
                    match s {
                        v2::SubjectRef::Group(f)
                        | v2::SubjectRef::Each(f)
                        | v2::SubjectRef::All(f) => Some(f.as_ref()),
                        _ => None,
                    }
                }
                if let (Some(a), Some(b)) =
                    (extract_group_flt(&parts[0]), extract_group_flt(&parts[1]))
                {
                    let (a_bf, a_prior) = is_controlled_creature_ref(a);
                    let (b_bf, b_prior) = is_controlled_creature_ref(b);
                    if (a_bf && is_own_gy_creature_ref(b)) || (b_bf && is_own_gy_creature_ref(a)) {
                        if (a_prior || b_prior) && ctx.last_moved_binding.is_some() {
                            clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                        }
                        clause.flags = clause.flags.union(
                            ObjectFilterFlags::NO_SHARED_CREATURE_TYPE_WITH_CONTROLLED_OR_GY,
                        );
                        return Ok(());
                    }
                }
            }
            v2::SubjectRef::Group(ref_flt)
            | v2::SubjectRef::Each(ref_flt)
            | v2::SubjectRef::All(ref_flt) => {
                let (bf_ok, has_prior) = is_controlled_creature_ref(ref_flt);
                if bf_ok {
                    if has_prior && ctx.last_moved_binding.is_some() {
                        clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                    }
                    clause.flags = clause
                        .flags
                        .union(ObjectFilterFlags::NO_SHARED_CREATURE_TYPE_WITH_CONTROLLED_OR_GY);
                    return Ok(());
                }
            }
            _ => {}
        }
    }

    match reference {
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => {
            apply_shares_property_with_target(clause, property, negated)
        }
        v2::SubjectRef::TargetObject {
            count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
            ..
        } if ctx.has_object_target => apply_shares_property_with_target(clause, property, negated),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatObject,
        ) if ctx.in_loop_object.is_some() => apply_relation_predicate(
            clause,
            property,
            spellwake_engine::program::RelationReference::Bound(
                ctx.in_loop_object.expect("checked is_some"),
            ),
            negated,
            false,
            "v2:filter:pred:shares-property-ref",
        ),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::FirstCreature
            | v2::AnaphoraRef::SecondCreature
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThoseTokens,
        ) if ctx.has_object_target || ctx.has_spell_target => {
            apply_shares_property_with_target(clause, property, negated)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThoseTokens,
        ) if ctx.in_trigger && ctx.last_moved_binding.is_none() => {
            apply_shares_property_with_trigger(clause, property, negated)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard,
        ) if ctx.link_exiles_to_source && ctx.last_moved_binding.is_none() => {
            if property == v2::SharedProperty::Name && !negated {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::SAME_NAME_AS_LINKED_EXILE);
                Ok(())
            } else {
                apply_relation_predicate(
                    clause,
                    property,
                    spellwake_engine::program::RelationReference::ExiledWithSource,
                    negated,
                    false,
                    "v2:filter:pred:shares-property-linked-exile",
                )
            }
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::SacrificedObject
            | v2::AnaphoraRef::ExiledObject
            | v2::AnaphoraRef::TheExiledCard
            | v2::AnaphoraRef::DiscardedObject
            | v2::AnaphoraRef::RevealedCard,
        ) => apply_shares_property_with_last_moved(clause, property, negated),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::DestroyedObject)
            if ctx.last_moved_binding.is_some() =>
        {
            apply_shares_property_with_last_moved(clause, property, negated)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::ChosenObject
            | v2::AnaphoraRef::TheCopy
            | v2::AnaphoraRef::TheCopies
            | v2::AnaphoraRef::FirstCreature
            | v2::AnaphoraRef::SecondCreature
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThoseTokens,
        ) if ctx.last_moved_binding.is_some() => {
            apply_shares_property_with_last_moved(clause, property, negated)
        }
        v2::SubjectRef::TopCardOf(v2::ZoneRef {
            zone: v2::ZoneKind::Library,
            owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
        }) => apply_relation_predicate(
            clause,
            property,
            spellwake_engine::program::RelationReference::ControllerTopLibraryCard,
            negated,
            false,
            "v2:filter:pred:shares-property-ref",
        ),
        v2::SubjectRef::TopCardOf(v2::ZoneRef {
            zone: v2::ZoneKind::Library,
            owner: v2::ZoneOwner::Any,
        }) => apply_relation_predicate(
            clause,
            property,
            spellwake_engine::program::RelationReference::AnyTopLibraryCard,
            negated,
            false,
            "v2:filter:pred:shares-property-ref",
        ),
        v2::SubjectRef::Counted {
            filter: ref_flt,
            count,
        } if !count.up_to
            && !count.any_number
            && count.count == v2::ValueExpr::Const(1)
            && ref_flt.any_card
            && ref_flt.zones.len() == 1
            && ref_flt.zones[0].zone == v2::ZoneKind::Library
            && matches!(
                ref_flt.zones[0].owner,
                v2::ZoneOwner::You | v2::ZoneOwner::Default | v2::ZoneOwner::Any
            )
            && *ref_flt.as_ref()
                == v2::ObjectFilter {
                    any_card: true,
                    zones: ref_flt.zones.clone(),
                    ..Default::default()
                } =>
        {
            let rel_ref = match ref_flt.zones[0].owner {
                v2::ZoneOwner::Any => {
                    spellwake_engine::program::RelationReference::AnyTopLibraryCard
                }
                _ => spellwake_engine::program::RelationReference::ControllerTopLibraryCard,
            };
            apply_relation_predicate(
                clause,
                property,
                rel_ref,
                negated,
                false,
                "v2:filter:pred:shares-property-ref",
            )
        }
        other => {
            if let Some(binding) = resolve_bound_relation_reference(other, ctx)
                && clause.bound_relation.is_none()
            {
                let rel = match (property, negated) {
                    (v2::SharedProperty::Color, false) => {
                        Some(spellwake_engine::program::ObjectRelation::SharesColor)
                    }
                    (v2::SharedProperty::CardType, false) => {
                        Some(spellwake_engine::program::ObjectRelation::SharesCardType)
                    }
                    (v2::SharedProperty::CreatureType, false) => {
                        Some(spellwake_engine::program::ObjectRelation::SharesCreatureType)
                    }
                    (v2::SharedProperty::Name, false) => {
                        Some(spellwake_engine::program::ObjectRelation::SameName)
                    }
                    (v2::SharedProperty::Name, true) => {
                        Some(spellwake_engine::program::ObjectRelation::DifferentName)
                    }
                    (v2::SharedProperty::ManaValue, false) => {
                        Some(spellwake_engine::program::ObjectRelation::ManaValueCompare(
                            Comparison::Equal,
                        ))
                    }
                    (v2::SharedProperty::ManaValue, true) => {
                        Some(spellwake_engine::program::ObjectRelation::ManaValueCompare(
                            Comparison::NotEqual,
                        ))
                    }
                    (v2::SharedProperty::Power, false) => Some(
                        spellwake_engine::program::ObjectRelation::PowerCompare(Comparison::Equal),
                    ),
                    (v2::SharedProperty::Power, true) => {
                        Some(spellwake_engine::program::ObjectRelation::PowerCompare(
                            Comparison::NotEqual,
                        ))
                    }
                    (v2::SharedProperty::Toughness, false) => {
                        Some(spellwake_engine::program::ObjectRelation::ToughnessCompare(
                            Comparison::Equal,
                        ))
                    }
                    (v2::SharedProperty::Toughness, true) => {
                        Some(spellwake_engine::program::ObjectRelation::ToughnessCompare(
                            Comparison::NotEqual,
                        ))
                    }
                    _ => None,
                };
                if let Some(relation) = rel {
                    clause.bound_relation =
                        Some(spellwake_engine::program::BoundObjectRelation { binding, relation });
                    return Ok(());
                }
            }
            if let v2::SubjectRef::Group(ref_flt)
            | v2::SubjectRef::All(ref_flt)
            | v2::SubjectRef::Each(ref_flt)
            | v2::SubjectRef::Counted {
                filter: ref_flt, ..
            } = other
                && ref_flt.stat_bounds.is_empty()
            {
                if ref_flt.any_spell
                    && ref_flt.zones.is_empty()
                    && !ref_flt.predicates.is_empty()
                    && ref_flt
                        .predicates
                        .iter()
                        .all(|p| matches!(p, v2::FilterPredicate::CastThisTurn))
                {
                    return apply_relation_predicate(
                        clause,
                        property,
                        spellwake_engine::program::RelationReference::SpellCastThisTurn,
                        negated,
                        false,
                        "v2:filter:pred:shares-property-ref",
                    );
                }
                if ref_flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
                    && ref_flt.predicates.is_empty()
                {
                    return apply_relation_predicate(
                        clause,
                        property,
                        spellwake_engine::program::RelationReference::ExiledWithSource,
                        negated,
                        false,
                        "v2:filter:pred:shares-property-ref",
                    );
                }
                if !ref_flt.predicates.is_empty()
                    && ref_flt
                        .predicates
                        .iter()
                        .all(|p| matches!(p, v2::FilterPredicate::SplicedOntoThatSpell))
                {
                    return apply_relation_predicate(
                        clause,
                        property,
                        spellwake_engine::program::RelationReference::SplicedOntoTargetSpell,
                        negated,
                        false,
                        "v2:filter:pred:shares-property-ref",
                    );
                }
            }
            if let v2::SubjectRef::Group(ref_flt)
            | v2::SubjectRef::All(ref_flt)
            | v2::SubjectRef::Each(ref_flt)
            | v2::SubjectRef::Counted {
                filter: ref_flt, ..
            } = other
                && ref_flt.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
                && ref_flt.stat_bounds.is_empty()
            {
                let has_prior_action = ref_flt.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(_)
                            | v2::FilterPredicate::AmongPriorCards
                    )
                });
                let only_simple_preds = ref_flt.predicates.iter().all(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::Exclude(_)
                            | v2::FilterPredicate::AffectedByPriorAction(_)
                            | v2::FilterPredicate::AmongPriorCards
                    )
                });
                if only_simple_preds {
                    let rel_ref = if has_prior_action {
                        if let Some(binding) = ctx.last_moved_binding {
                            spellwake_engine::program::RelationReference::AnotherInBound(binding)
                        } else {
                            spellwake_engine::program::RelationReference::AnotherInLastMoved
                        }
                    } else if ref_flt.controller == Some(ast::ControllerRelation::You)
                        || clause.controller == ControllerFilter::You
                    {
                        spellwake_engine::program::RelationReference::AnotherSameControllerPermanent
                    } else {
                        spellwake_engine::program::RelationReference::AnotherBattlefieldPermanent
                    };
                    return apply_relation_predicate(
                        clause,
                        property,
                        rel_ref,
                        negated,
                        false,
                        "v2:filter:pred:shares-property-ref",
                    );
                }
            }
            if let v2::SubjectRef::Group(ref_flt)
            | v2::SubjectRef::All(ref_flt)
            | v2::SubjectRef::Each(ref_flt) = other
                && !ref_flt.any_spell
                && !ref_flt.any_card
                && !ref_flt.is_ability
                && !ref_flt.is_triggered_ability
                && !ref_flt.is_source
                && ref_flt.predicates.is_empty()
                && ref_flt.stat_bounds.is_empty()
                && ref_flt.subtypes.is_empty()
                && ref_flt.forbidden_subtypes.is_empty()
                && ref_flt.any_colors.is_empty()
                && ref_flt.forbidden_colors.is_empty()
                && ref_flt.color_arity.is_none()
                && ref_flt.forbidden_types.is_empty()
                && ref_flt.required_supertypes.is_empty()
                && ref_flt.forbidden_supertypes.is_empty()
                && ref_flt.zones.is_empty()
                && ref_flt.owner.is_none()
                && ref_flt.combat.is_none()
                && ref_flt.tapped.is_none()
                && ref_flt.token.is_none()
                && ref_flt.required_keywords.is_empty()
                && ref_flt.forbidden_keywords.is_empty()
                && (ref_flt.flags.0 & !v2::FilterFlags::EXCLUDE_SELF.0) == 0
            {
                let combined_types = ast::CardTypeMask(ref_flt.all_types.0 | ref_flt.any_types.0);
                let single_ct = if combined_types.is_empty() {
                    Some(None)
                } else if combined_types == ast::CardTypeMask::CREATURE {
                    Some(Some(CardType::Creature))
                } else if combined_types == ast::CardTypeMask::ARTIFACT {
                    Some(Some(CardType::Artifact))
                } else if combined_types == ast::CardTypeMask::ENCHANTMENT {
                    Some(Some(CardType::Enchantment))
                } else if combined_types == ast::CardTypeMask::LAND {
                    Some(Some(CardType::Land))
                } else if combined_types == ast::CardTypeMask::PLANESWALKER {
                    Some(Some(CardType::Planeswalker))
                } else if combined_types == ast::CardTypeMask::BATTLE {
                    Some(Some(CardType::Battle))
                } else {
                    None
                };
                let ctrl = match ref_flt.controller {
                    None => Some(ControllerFilter::Any),
                    Some(ast::ControllerRelation::You) => Some(ControllerFilter::You),
                    Some(ast::ControllerRelation::Opponent) => Some(ControllerFilter::Opponent),
                    _ => None,
                };
                if let (Some(card_type), Some(controller)) = (single_ct, ctrl) {
                    let exclude_self = ref_flt.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
                    return apply_relation_predicate(
                        clause,
                        property,
                        spellwake_engine::program::RelationReference::BattlefieldMatching {
                            card_type,
                            controller,
                            exclude_self,
                        },
                        negated,
                        false,
                        "v2:filter:pred:shares-property-ref",
                    );
                }
            }
            if let v2::SubjectRef::Group(ref_flt)
            | v2::SubjectRef::All(ref_flt)
            | v2::SubjectRef::Each(ref_flt) = other
                && !ref_flt.any_spell
                && !ref_flt.is_ability
                && !ref_flt.is_triggered_ability
                && !ref_flt.is_source
                && ref_flt.predicates.is_empty()
                && ref_flt.stat_bounds.is_empty()
                && ref_flt.subtypes.is_empty()
                && ref_flt.forbidden_subtypes.is_empty()
                && ref_flt.any_colors.is_empty()
                && ref_flt.forbidden_colors.is_empty()
                && ref_flt.color_arity.is_none()
                && ref_flt.forbidden_types.is_empty()
                && ref_flt.required_supertypes.is_empty()
                && ref_flt.forbidden_supertypes.is_empty()
                && ref_flt.controller.is_none()
                && ref_flt.owner.is_none()
                && ref_flt.combat.is_none()
                && ref_flt.tapped.is_none()
                && ref_flt.token.is_none()
                && ref_flt.required_keywords.is_empty()
                && ref_flt.forbidden_keywords.is_empty()
                && ref_flt.flags.is_empty()
                && let [zone_ref] = ref_flt.zones.as_slice()
                && zone_ref.zone == v2::ZoneKind::Graveyard
            {
                let combined_types = ast::CardTypeMask(ref_flt.all_types.0 | ref_flt.any_types.0);
                let single_ct = if combined_types.is_empty() {
                    Some(None)
                } else if combined_types == ast::CardTypeMask::CREATURE {
                    Some(Some(CardType::Creature))
                } else if combined_types == ast::CardTypeMask::INSTANT {
                    Some(Some(CardType::Instant))
                } else if combined_types == ast::CardTypeMask::SORCERY {
                    Some(Some(CardType::Sorcery))
                } else if combined_types == ast::CardTypeMask::ARTIFACT {
                    Some(Some(CardType::Artifact))
                } else if combined_types == ast::CardTypeMask::ENCHANTMENT {
                    Some(Some(CardType::Enchantment))
                } else if combined_types == ast::CardTypeMask::LAND {
                    Some(Some(CardType::Land))
                } else if combined_types == ast::CardTypeMask::PLANESWALKER {
                    Some(Some(CardType::Planeswalker))
                } else if combined_types == ast::CardTypeMask::BATTLE {
                    Some(Some(CardType::Battle))
                } else {
                    None
                };
                let owner = match zone_ref.owner {
                    v2::ZoneOwner::You | v2::ZoneOwner::Default => Some(ControllerFilter::You),
                    v2::ZoneOwner::Opponent => Some(ControllerFilter::Opponent),
                    v2::ZoneOwner::Any => Some(ControllerFilter::Any),
                    _ => None,
                };
                if let (Some(card_type), Some(owner)) = (single_ct, owner) {
                    return apply_relation_predicate(
                        clause,
                        property,
                        spellwake_engine::program::RelationReference::GraveyardMatching {
                            card_type,
                            owner,
                        },
                        negated,
                        false,
                        "v2:filter:pred:shares-property-ref",
                    );
                }
            }
            Err(LoweringError::Unsupported(
                "v2:filter:pred:shares-property-ref",
            ))
        }
    }
}

fn resolve_bound_relation_reference(
    reference: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> Option<spellwake_engine::toolbox::BindingId> {
    match reference {
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::ChosenObject
            | v2::AnaphoraRef::TheCopy
            | v2::AnaphoraRef::TheCopies
            | v2::AnaphoraRef::FirstCreature
            | v2::AnaphoraRef::SecondCreature
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThoseTokens,
        ) => ctx.in_loop_object.or(ctx.last_moved_binding),
        _ => None,
    }
}

fn apply_shares_property_with_trigger(
    clause: &mut ObjectClause,
    property: v2::SharedProperty,
    negated: bool,
) -> LowerResult<()> {
    match (property, negated) {
        (v2::SharedProperty::Color, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_COLOR_WITH_TRIGGER);
            Ok(())
        }
        (v2::SharedProperty::CreatureType, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TRIGGER);
            Ok(())
        }
        (v2::SharedProperty::CardType, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TRIGGER);
            Ok(())
        }
        (v2::SharedProperty::Name, false) => {
            clause.flags = clause.flags.union(ObjectFilterFlags::SAME_NAME_AS_TRIGGER);
            Ok(())
        }
        _ => apply_relation_predicate(
            clause,
            property,
            spellwake_engine::program::RelationReference::TriggerSubject,
            negated,
            false,
            "v2:filter:pred:shares-property-trigger",
        ),
    }
}

fn apply_shares_property_with_last_moved(
    clause: &mut ObjectClause,
    property: v2::SharedProperty,
    negated: bool,
) -> LowerResult<()> {
    match (property, negated) {
        (v2::SharedProperty::Color, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_COLOR_WITH_LAST_SACRIFICED);
            Ok(())
        }
        (v2::SharedProperty::CreatureType, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_LAST_MOVED);
            Ok(())
        }
        (v2::SharedProperty::CardType, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LAST_MOVED);
            Ok(())
        }
        (v2::SharedProperty::Name, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SAME_NAME_AS_LAST_MOVED);
            Ok(())
        }
        _ => apply_relation_predicate(
            clause,
            property,
            spellwake_engine::program::RelationReference::LastMoved,
            negated,
            false,
            "v2:filter:pred:shares-property-last-moved",
        ),
    }
}

fn apply_shares_property_with_target(
    clause: &mut ObjectClause,
    property: v2::SharedProperty,
    negated: bool,
) -> LowerResult<()> {
    match (property, negated) {
        (v2::SharedProperty::Color, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_COLOR_WITH_TARGET);
            Ok(())
        }
        (v2::SharedProperty::CreatureType, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TARGET);
            Ok(())
        }
        (v2::SharedProperty::CardType, false) => {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TARGET);
            Ok(())
        }
        (v2::SharedProperty::Name, false) => {
            clause.flags = clause.flags.union(ObjectFilterFlags::SAME_NAME_AS_TARGET);
            Ok(())
        }
        _ => apply_relation_predicate(
            clause,
            property,
            spellwake_engine::program::RelationReference::Target,
            negated,
            false,
            "v2:filter:pred:shares-property-target",
        ),
    }
}

fn card_type_mask_from_bits(bits: u32) -> EngineCardTypeMask {
    const ALL: [EngineCardTypeMask; 17] = [
        EngineCardTypeMask::BATTLE,
        EngineCardTypeMask::PLANESWALKER,
        EngineCardTypeMask::LAND,
        EngineCardTypeMask::ARTIFACT,
        EngineCardTypeMask::CREATURE,
        EngineCardTypeMask::ENCHANTMENT,
        EngineCardTypeMask::KINDRED,
        EngineCardTypeMask::INSTANT,
        EngineCardTypeMask::SORCERY,
        EngineCardTypeMask::STICKERS,
        EngineCardTypeMask::EMBLEM,
        EngineCardTypeMask::PLANE,
        EngineCardTypeMask::PHENOMENON,
        EngineCardTypeMask::SCHEME,
        EngineCardTypeMask::CONSPIRACY,
        EngineCardTypeMask::DUNGEON,
        EngineCardTypeMask::HELPER_CARD,
    ];
    let mut out = EngineCardTypeMask::EMPTY;
    for flag in ALL {
        if (bits & flag.bits()) != 0 {
            out = out.union(flag);
        }
    }
    out
}

fn extract_self_pt_exclusion_flags(
    ex: &v2::ObjectFilter,
) -> Option<(ObjectFilterFlags, ObjectFilterFlags)> {
    let [bound] = ex.stat_bounds.as_slice() else {
        return None;
    };
    let no_other_fields = ex.all_types.is_empty()
        && ex.any_types.is_empty()
        && ex.forbidden_types.is_empty()
        && ex.required_supertypes.is_empty()
        && ex.forbidden_supertypes.is_empty()
        && ex.subtypes.is_empty()
        && ex.forbidden_subtypes.is_empty()
        && ex.any_colors.is_empty()
        && ex.forbidden_colors.is_empty()
        && ex.color_arity.is_none()
        && ex.controller.is_none()
        && ex.owner.is_none()
        && ex.zones.is_empty()
        && ex.combat.is_none()
        && ex.tapped.is_none()
        && ex.token.is_none()
        && ex.required_keywords.is_empty()
        && ex.forbidden_keywords.is_empty()
        && ex.flags.is_empty()
        && ex.predicates.is_empty()
        && !ex.any_spell
        && !ex.is_ability;
    if !no_other_fields {
        return None;
    }
    let v2::ValueExpr::ObjectStat {
        subject,
        stat: rhs_stat,
    } = bound.value.as_ref()
    else {
        return None;
    };
    if !matches!(
        subject.as_ref(),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
    ) {
        return None;
    }
    match (bound.stat, bound.op, rhs_stat) {
        (ast::StatKind::Power, ast::CompareOp::Eq, ast::StatKind::Toughness)
        | (ast::StatKind::Toughness, ast::CompareOp::Eq, ast::StatKind::Power) => Some((
            ObjectFilterFlags::POWER_GREATER_THAN_TOUGHNESS,
            ObjectFilterFlags::TOUGHNESS_GREATER_THAN_POWER,
        )),
        (ast::StatKind::Power, ast::CompareOp::Gt, ast::StatKind::Toughness)
        | (ast::StatKind::Toughness, ast::CompareOp::Lt, ast::StatKind::Power) => Some((
            ObjectFilterFlags::SAME_TOTAL_PT,
            ObjectFilterFlags::TOUGHNESS_GREATER_THAN_POWER,
        )),
        (ast::StatKind::Toughness, ast::CompareOp::Gt, ast::StatKind::Power)
        | (ast::StatKind::Power, ast::CompareOp::Lt, ast::StatKind::Toughness) => Some((
            ObjectFilterFlags::SAME_TOTAL_PT,
            ObjectFilterFlags::POWER_GREATER_THAN_TOUGHNESS,
        )),
        _ => None,
    }
}

fn extract_arity_exclusion_colors(
    ex: &v2::ObjectFilter,
    clause: &ObjectClause,
) -> Option<(ObjectColorFilter, ObjectColorFilter)> {
    let arity = ex.color_arity?;
    if !matches!(
        arity,
        ast::ColorArity::Multicolored | ast::ColorArity::Monocolored
    ) {
        return None;
    }
    let guaranteed_type_bits = clause.required_types.bits()
        | if clause.any_types.bits().count_ones() == 1 {
            clause.any_types.bits()
        } else {
            0
        };
    let eff_all = lower_engine_type_mask(ex.all_types);
    let eff_any = lower_engine_type_mask(ex.any_types);
    let types_redundant = (eff_all.is_empty() && eff_any.is_empty())
        || (guaranteed_type_bits != 0
            && ((eff_any.is_empty() && (eff_all.bits() & !guaranteed_type_bits) == 0)
                || (eff_all.is_empty() && (eff_any.bits() & guaranteed_type_bits) != 0)));
    if !types_redundant
        || !ex.forbidden_types.is_empty()
        || !ex.required_supertypes.is_empty()
        || !ex.forbidden_supertypes.is_empty()
        || !ex.subtypes.is_empty()
        || !ex.forbidden_subtypes.is_empty()
        || !ex.any_colors.is_empty()
        || !ex.forbidden_colors.is_empty()
        || ex.controller.is_some()
        || ex.owner.is_some()
        || !ex.zones.is_empty()
        || ex.combat.is_some()
        || ex.tapped.is_some()
        || ex.token.is_some()
        || !ex.required_keywords.is_empty()
        || !ex.forbidden_keywords.is_empty()
        || !ex.stat_bounds.is_empty()
        || !ex.flags.is_empty()
        || !ex.predicates.is_empty()
        || ex.any_spell
        || ex.is_ability
    {
        return None;
    }
    match arity {
        ast::ColorArity::Multicolored => {
            Some((ObjectColorFilter::Colorless, ObjectColorFilter::Monocolored))
        }
        ast::ColorArity::Monocolored => Some((
            ObjectColorFilter::Colorless,
            ObjectColorFilter::Multicolored,
        )),
        _ => None,
    }
}

/// Decompose a conjunctive `Exclude(Group(ex))` filter into 2..=4 single-axis factor filters
/// so `NOT (A AND B ...)` can be lowered faithfully as `(NOT A) OR (NOT B) ...` by De Morgan.
fn try_split_conjunctive_exclude_factors(
    clause: &ObjectClause,
    ex: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> Option<Vec<v2::ObjectFilter>> {
    if !ex.forbidden_types.is_empty()
        || !ex.forbidden_supertypes.is_empty()
        || !ex.forbidden_subtypes.is_empty()
        || !ex.forbidden_colors.is_empty()
        || ex.owner.is_some()
        || !ex.zones.is_empty()
        || !ex.forbidden_keywords.is_empty()
        || ex.any_spell
        || ex.is_ability
        || ex.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
        || ex.flags.contains(v2::FilterFlags::BOTH_COLORS)
    {
        return None;
    }
    if ((ctx.source_is_aura && ex.flags.contains(v2::FilterFlags::ENCHANTED))
        || (ctx.source_is_equipment && ex.flags.contains(v2::FilterFlags::EQUIPPED)))
        && (!ex.all_types.is_empty() || !ex.any_types.is_empty())
    {
        return None;
    }

    let guaranteed_type_bits_u32 = clause.required_types.bits()
        | if clause.any_types.bits().count_ones() == 1 {
            clause.any_types.bits()
        } else {
            0
        };
    let Ok(guaranteed_type_bits) = u16::try_from(guaranteed_type_bits_u32) else {
        return None;
    };
    let mut eff_all = ex.all_types.0;
    let mut eff_any = ex.any_types.0;
    if guaranteed_type_bits != 0 {
        if eff_all != 0 && eff_any == 0 {
            eff_all &= !guaranteed_type_bits;
        } else if eff_any != 0 && eff_all == 0 && (eff_any & guaranteed_type_bits) != 0 {
            eff_any = 0;
        }
    }

    let eff_controller = match (ex.controller, clause.controller) {
        (Some(ast::ControllerRelation::You), ControllerFilter::You) => None,
        (
            Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents),
            ControllerFilter::Opponent,
        ) => None,
        (Some(ast::ControllerRelation::NotYou), ControllerFilter::NotYou) => None,
        (Some(ast::ControllerRelation::EnchantedPlayer), ControllerFilter::EnchantedPlayer) => None,
        (other, _) => other,
    };
    let eff_token = if ex.token.is_some() && ex.token == clause.token {
        None
    } else {
        ex.token
    };
    let eff_tapped = if ex.tapped.is_some() && ex.tapped == clause.tapped {
        None
    } else {
        ex.tapped
    };

    let mut factors: Vec<v2::ObjectFilter> = Vec::new();
    if eff_all != 0 {
        for bit in 0..16u16 {
            let mask = 1u16 << bit;
            if (eff_all & mask) != 0 {
                factors.push(v2::ObjectFilter {
                    all_types: ast::CardTypeMask(mask),
                    ..Default::default()
                });
            }
        }
    }
    if eff_any != 0 {
        factors.push(v2::ObjectFilter {
            any_types: ast::CardTypeMask(eff_any),
            ..Default::default()
        });
    }
    if !ex.required_supertypes.is_empty() {
        for bit in 0..8u8 {
            let mask = 1u8 << bit;
            if (ex.required_supertypes.0 & mask) != 0 {
                factors.push(v2::ObjectFilter {
                    required_supertypes: ast::SupertypeMask(mask),
                    ..Default::default()
                });
            }
        }
    }
    if !ex.subtypes.is_empty() {
        if ex.subtypes.len() == 1 || ex.subtypes_match_any {
            factors.push(v2::ObjectFilter {
                subtypes: ex.subtypes.clone(),
                subtypes_match_any: ex.subtypes_match_any,
                ..Default::default()
            });
        } else {
            for sub in &ex.subtypes {
                factors.push(v2::ObjectFilter {
                    subtypes: vec![sub.clone()],
                    ..Default::default()
                });
            }
        }
    }
    if !ex.any_colors.is_empty() {
        factors.push(v2::ObjectFilter {
            any_colors: ex.any_colors,
            ..Default::default()
        });
    }
    if let Some(arity) = ex.color_arity {
        factors.push(v2::ObjectFilter {
            color_arity: Some(arity),
            ..Default::default()
        });
    }
    if let Some(ctrl) = eff_controller {
        factors.push(v2::ObjectFilter {
            controller: Some(ctrl),
            ..Default::default()
        });
    }
    if let Some(combat) = ex.combat {
        factors.push(v2::ObjectFilter {
            combat: Some(combat),
            ..Default::default()
        });
    }
    if let Some(tok) = eff_token {
        factors.push(v2::ObjectFilter {
            token: Some(tok),
            ..Default::default()
        });
    }
    if let Some(tap) = eff_tapped {
        factors.push(v2::ObjectFilter {
            tapped: Some(tap),
            ..Default::default()
        });
    }
    if !ex.required_keywords.is_empty() {
        if ex.required_keywords.len() == 1 {
            factors.push(v2::ObjectFilter {
                required_keywords: ex.required_keywords.clone(),
                ..Default::default()
            });
        } else if !ex.keywords_match_any {
            for &kw in &ex.required_keywords {
                factors.push(v2::ObjectFilter {
                    required_keywords: vec![kw],
                    ..Default::default()
                });
            }
        } else {
            return None;
        }
    }
    if !ex.flags.is_empty() {
        let mut rem = ex.flags.0 & !v2::FilterFlags::LKI_PAST_TENSE.0;
        let single_flags = [
            v2::FilterFlags::ENCHANTED,
            v2::FilterFlags::EQUIPPED,
            v2::FilterFlags::ATTACKED_THIS_TURN,
            v2::FilterFlags::IS_COMMANDER,
            v2::FilterFlags::NOT_COMMANDER,
            v2::FilterFlags::WITH_ANY_COUNTER,
            v2::FilterFlags::WITHOUT_COUNTERS,
            v2::FilterFlags::FACE_DOWN,
            v2::FilterFlags::FACE_UP,
        ];
        for flag in single_flags {
            if (rem & flag.0) != 0 {
                rem &= !flag.0;
                factors.push(v2::ObjectFilter {
                    flags: flag,
                    ..Default::default()
                });
            }
        }
        if rem != 0 {
            return None;
        }
    }
    for bound in &ex.stat_bounds {
        factors.push(v2::ObjectFilter {
            stat_bounds: vec![bound.clone()],
            ..Default::default()
        });
    }
    for pred in &ex.predicates {
        factors.push(v2::ObjectFilter {
            predicates: vec![pred.clone()],
            ..Default::default()
        });
    }

    if (2..=4).contains(&factors.len()) {
        Some(factors)
    } else {
        None
    }
}

fn apply_excluded_subject_to_clause(
    clause: &mut ObjectClause,
    subj: &v2::SubjectRef,
    deferred_exclude_basic_land: &mut bool,
    deferred_flag_disjunctions: &mut Vec<(ObjectFilterFlags, ObjectFilterFlags)>,
    deferred_color_disjunctions: &mut Vec<(ObjectColorFilter, ObjectColorFilter)>,
    deferred_demorgan_excludes: &mut Vec<Vec<v2::ObjectFilter>>,
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    match subj {
        v2::SubjectRef::SelfObject
        | v2::SubjectRef::GrantingSource
        | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource) => {
            apply_exclude_self(clause, ctx.in_trigger)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent
            | v2::AnaphoraRef::EquippedCreature,
        ) => apply_exclude_attached_host(clause),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => {
            let flag = if ctx.has_object_target || ctx.has_spell_target {
                ObjectFilterFlags::OTHER_THAN_TARGET
            } else {
                ObjectFilterFlags::OTHER_THAN_CHOSEN
            };
            clause.flags = clause.flags.union(flag);
            Ok(())
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ChosenObject) => {
            let flag = if ctx.last_moved_binding.is_some() {
                ObjectFilterFlags::NOT_IN_LAST_MOVED
            } else {
                ObjectFilterFlags::OTHER_THAN_CHOSEN
            };
            clause.flags = clause.flags.union(flag);
            Ok(())
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::SacrificedObject
            | v2::AnaphoraRef::ExiledObject
            | v2::AnaphoraRef::DestroyedObject
            | v2::AnaphoraRef::DiscardedObject
            | v2::AnaphoraRef::TheExiledCard
            | v2::AnaphoraRef::RevealedCard
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThoseTokens,
        ) if ctx.last_moved_binding.is_some() => {
            clause.flags = clause.flags.union(ObjectFilterFlags::NOT_IN_LAST_MOVED);
            Ok(())
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::ThatObject,
        ) => {
            if ctx.last_moved_binding.is_some() {
                clause.flags = clause.flags.union(ObjectFilterFlags::NOT_IN_LAST_MOVED);
                Ok(())
            } else if ctx.has_object_target || ctx.has_spell_target {
                clause.flags = clause.flags.union(ObjectFilterFlags::OTHER_THAN_TARGET);
                Ok(())
            } else if ctx.self_antecedent {
                apply_exclude_self(clause, ctx.in_trigger)
            } else if ctx.attached_host_antecedent {
                apply_exclude_attached_host(clause)
            } else if ctx.in_trigger {
                apply_exclude_trigger_subject(clause)
            } else {
                Err(LoweringError::Unsupported("v2:filter:pred:exclude"))
            }
        }
        v2::SubjectRef::Group(ex_flt)
        | v2::SubjectRef::All(ex_flt)
        | v2::SubjectRef::Each(ex_flt) => {
            if is_basic_land_only_filter(ex_flt) {
                *deferred_exclude_basic_land = true;
                return Ok(());
            }
            if matches!(
                ex_flt.predicates.as_slice(),
                [v2::FilterPredicate::AmongPriorCards]
            ) {
                let mut stripped = ex_flt.as_ref().clone();
                stripped.predicates.clear();
                if is_basic_land_only_filter(&stripped) {
                    if ctx.last_moved_binding.is_some() {
                        clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                    }
                    *deferred_exclude_basic_land = true;
                    return Ok(());
                }
            }
            if let Some(pair) = extract_self_pt_exclusion_flags(ex_flt) {
                deferred_flag_disjunctions.push(pair);
                return Ok(());
            }
            if let Some(pair) = extract_arity_exclusion_colors(ex_flt, clause) {
                deferred_color_disjunctions.push(pair);
                return Ok(());
            }
            match apply_excluded_group_filter(clause, ex_flt, ctx) {
                Ok(()) => Ok(()),
                Err(err) => {
                    if let Some(factors) =
                        try_split_conjunctive_exclude_factors(clause, ex_flt, ctx)
                    {
                        deferred_demorgan_excludes.push(factors);
                        Ok(())
                    } else {
                        Err(err)
                    }
                }
            }
        }
        v2::SubjectRef::TargetObject {
            count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
            ..
        } if ctx.has_object_target => {
            clause.flags = clause.flags.union(ObjectFilterFlags::EXCLUDE_TARGET);
            Ok(())
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. }
            if !parts.is_empty() =>
        {
            for part in parts {
                apply_excluded_subject_to_clause(
                    clause,
                    part,
                    deferred_exclude_basic_land,
                    deferred_flag_disjunctions,
                    deferred_color_disjunctions,
                    deferred_demorgan_excludes,
                    ctx,
                )?;
            }
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:filter:pred:exclude")),
    }
}

fn apply_excluded_group_filter(
    clause: &mut ObjectClause,
    ex: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    // Only fold simple single-axis exclusions (single forbidden card type, subtype, color,
    // counter kind, keyword, token, tapped, or self exclusion) so we never approximate
    // complex negated conjunctions. When the outer `clause` already guarantees a factor
    // of `ex` (e.g. `clause` requires Creature and `ex` is "black creatures"), stripping
    // that guaranteed factor is exact by Boolean algebra: `P & !(A & B) == P & !B` when `P => A`.
    let v2::ObjectFilter {
        all_types: _,
        any_types: _,
        forbidden_types,
        required_supertypes: _,
        forbidden_supertypes,
        subtypes: _,
        subtypes_match_any: _,
        forbidden_subtypes,
        any_colors: _,
        forbidden_colors,
        color_arity: _,
        controller: _,
        owner,
        zones,
        combat: _,
        tapped: _,
        token: _,
        required_keywords: _,
        keywords_match_any: _,
        forbidden_keywords,
        stat_bounds,
        flags: _,
        predicates: _,
        any_permanent: _,
        any_card: _,
        any_card_or_token: _,
        any_spell,
        is_ability,
        is_source: _,
        is_triggered_ability: _,
    } = ex;
    let no_extra = forbidden_subtypes.is_empty()
        && owner.is_none()
        && zones.is_empty()
        && !*any_spell
        && !*is_ability;
    if !no_extra {
        return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
    }
    let guaranteed_type_bits = clause.required_types.bits()
        | if clause.any_types.bits().count_ones() == 1 {
            clause.any_types.bits()
        } else {
            0
        };
    // Guard against Aura/Equipment anaphora parsed as `ObjectFilter { any_types: CREATURE, flags: ENCHANTED | EQUIPPED }`.
    let block_type_strip = ex.flags.contains(v2::FilterFlags::ENCHANTED)
        || ex.flags.contains(v2::FilterFlags::EQUIPPED);
    let mut eff_all_types = lower_engine_type_mask(ex.all_types);
    let mut eff_any_types = lower_engine_type_mask(ex.any_types);
    if !block_type_strip && guaranteed_type_bits != 0 {
        if !eff_all_types.is_empty() && eff_any_types.is_empty() {
            eff_all_types = card_type_mask_from_bits(eff_all_types.bits() & !guaranteed_type_bits);
        } else if !eff_any_types.is_empty()
            && eff_all_types.is_empty()
            && (eff_any_types.bits() & guaranteed_type_bits) != 0
        {
            eff_any_types = EngineCardTypeMask::EMPTY;
        }
    }
    let eff_controller = match (ex.controller, clause.controller) {
        (Some(ast::ControllerRelation::You), ControllerFilter::You) => None,
        (
            Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents),
            ControllerFilter::Opponent,
        ) => None,
        (Some(ast::ControllerRelation::NotYou), ControllerFilter::NotYou) => None,
        (Some(ast::ControllerRelation::EnchantedPlayer), ControllerFilter::EnchantedPlayer) => None,
        (other, _) => other,
    };
    let eff_token = if ex.token.is_some() && ex.token == clause.token {
        None
    } else {
        ex.token
    };
    let eff_tapped = if ex.tapped.is_some() && ex.tapped == clause.tapped {
        None
    } else {
        ex.tapped
    };

    let has_types = !eff_all_types.is_empty() || !eff_any_types.is_empty();
    let has_supertypes = !ex.required_supertypes.is_empty();
    let has_subs = !ex.subtypes.is_empty();
    let has_colors = !ex.any_colors.is_empty();
    let has_color_arity = ex.color_arity.is_some();
    let has_controller = eff_controller.is_some();
    let has_combat = ex.combat.is_some();
    let has_preds = !ex.predicates.is_empty();
    let has_kws = !ex.required_keywords.is_empty();
    let has_token = eff_token.is_some();
    let has_tapped = eff_tapped.is_some();
    let has_flags = !ex.flags.is_empty();
    let has_stat_bounds = !stat_bounds.is_empty();
    let has_forb_types = !forbidden_types.is_empty();
    let has_forb_supertypes = !forbidden_supertypes.is_empty();
    let has_forb_colors = !forbidden_colors.is_empty();
    let has_forb_kws = !forbidden_keywords.is_empty();
    let active_axes = u8::from(has_types)
        + u8::from(has_supertypes)
        + u8::from(has_subs)
        + u8::from(has_colors)
        + u8::from(has_color_arity)
        + u8::from(has_controller)
        + u8::from(has_combat)
        + u8::from(has_preds)
        + u8::from(has_kws)
        + u8::from(has_token)
        + u8::from(has_tapped)
        + u8::from(has_flags)
        + u8::from(has_stat_bounds)
        + u8::from(has_forb_types)
        + u8::from(has_forb_supertypes)
        + u8::from(has_forb_colors)
        + u8::from(has_forb_kws);
    if active_axes == 0 {
        return Err(LoweringError::Unsupported("v2:filter:pred:empty-exclude"));
    }
    if active_axes == 2
        && has_colors
        && has_flags
        && ex.any_colors.0.count_ones() == 5
        && ex.flags == v2::FilterFlags::BOTH_COLORS
    {
        let inverted = ObjectColorFilter::ColorCount {
            count: 5,
            negated: true,
        };
        if clause.color != ObjectColorFilter::Any && clause.color != inverted {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        clause.color = inverted;
        return Ok(());
    }
    if active_axes != 1 {
        return Err(LoweringError::Unsupported(
            "v2:filter:pred:multi-axis-exclude",
        ));
    }
    if has_forb_types {
        if forbidden_types.0.count_ones() != 1 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        let mask = lower_engine_type_mask(*forbidden_types);
        clause.required_types = clause.required_types.union(mask);
        return Ok(());
    }
    if has_forb_supertypes {
        if *forbidden_supertypes == ast::SupertypeMask::HISTORIC {
            clause.flags = clause.flags.union(ObjectFilterFlags::HISTORIC);
            return Ok(());
        }
        if forbidden_supertypes.0.count_ones() != 1 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        clause.required_supertypes = clause
            .required_supertypes
            .union(lower_supertype_mask(*forbidden_supertypes)?);
        return Ok(());
    }
    if has_forb_colors {
        if forbidden_colors.0.count_ones() != 1 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        let req = lower_color_mask(*forbidden_colors);
        clause.color = match clause.color {
            ObjectColorFilter::Any | ObjectColorFilter::Colored => ObjectColorFilter::any_of(req),
            ObjectColorFilter::Mask { any_of, none_of } if any_of.is_empty() => {
                ObjectColorFilter::Mask {
                    any_of: req,
                    none_of,
                }
            }
            _ => return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude")),
        };
        return Ok(());
    }
    if has_forb_kws {
        let [kw] = forbidden_keywords.as_slice() else {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        };
        let atom = resolve_required_keyword_atom(*kw)?;
        *clause = apply_required_keyword_atom(*clause, atom)?;
        return Ok(());
    }
    if has_stat_bounds {
        let [bound] = stat_bounds.as_slice() else {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        };
        let inverted_op = match bound.op {
            ast::CompareOp::Lt => Some(ast::CompareOp::Ge),
            ast::CompareOp::Le => Some(ast::CompareOp::Gt),
            ast::CompareOp::Gt => Some(ast::CompareOp::Le),
            ast::CompareOp::Ge => Some(ast::CompareOp::Lt),
            ast::CompareOp::Eq => None,
        };
        match bound.stat {
            ast::StatKind::Power => {
                if clause.power != PowerFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-power-bounds",
                    ));
                }
                if let Some(op) = inverted_op {
                    clause.power = lower_power_filter(op, bound.value.as_ref(), bound.base, ctx)?;
                    return Ok(());
                }
                if let Some(anchor) = lower_dynamic_stat_anchor(bound.value.as_ref(), ctx) {
                    clause.power = PowerFilter::CompareAnchor {
                        op: Comparison::NotEqual,
                        anchor,
                    };
                    return Ok(());
                }
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
            ast::StatKind::Toughness => {
                if clause.toughness != ToughnessFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-toughness-bounds",
                    ));
                }
                if let Some(op) = inverted_op {
                    clause.toughness =
                        lower_toughness_filter(op, bound.value.as_ref(), bound.base, ctx)?;
                    return Ok(());
                }
                if let Some(anchor) = lower_dynamic_stat_anchor(bound.value.as_ref(), ctx) {
                    clause.toughness = ToughnessFilter::CompareAnchor {
                        op: Comparison::NotEqual,
                        anchor,
                    };
                    return Ok(());
                }
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
            ast::StatKind::ManaValue => {
                if clause.mana_value != ManaValueFilter::Any {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:multiple-mana-value-bounds",
                    ));
                }
                if let Some(op) = inverted_op {
                    clause.mana_value = lower_mana_value_filter(op, bound.value.as_ref(), ctx)?;
                    return Ok(());
                }
                if lower_value_const(bound.value.as_ref()) == Some(0) {
                    clause.mana_value = ManaValueFilter::AtLeast(1);
                    return Ok(());
                }
                if let Some(anchor) = lower_dynamic_stat_anchor(bound.value.as_ref(), ctx) {
                    clause.mana_value = ManaValueFilter::CompareAnchor {
                        op: Comparison::NotEqual,
                        anchor,
                    };
                    return Ok(());
                }
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
            ast::StatKind::Loyalty => {
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
        }
    }
    if let Some(arity) = ex.color_arity {
        let inverted = match arity {
            ast::ColorArity::Colorless => ObjectColorFilter::Colored,
            ast::ColorArity::Colored => ObjectColorFilter::Colorless,
            ast::ColorArity::Multicolored | ast::ColorArity::Monocolored => {
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
        };
        if clause.color != ObjectColorFilter::Any && clause.color != inverted {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        clause.color = inverted;
        return Ok(());
    }
    if let Some(ctrl) = eff_controller {
        let inverted = match ctrl {
            ast::ControllerRelation::You => ControllerFilter::NotYou,
            ast::ControllerRelation::NotYou => ControllerFilter::You,
            _ => {
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
        };
        if clause.controller != ControllerFilter::Any && clause.controller != inverted {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        clause.controller = inverted;
        return Ok(());
    }
    if let Some(combat) = ex.combat {
        let inverted = match combat {
            ast::CombatState::Attacking => CombatFilter::NotAttacking,
            ast::CombatState::AttackingOrBlocking => CombatFilter::NotAttackingOrBlocking,
            ast::CombatState::Blocking if clause.combat == CombatFilter::NotAttacking => {
                CombatFilter::NotAttackingOrBlocking
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
        };
        if clause.combat != CombatFilter::Any
            && clause.combat != inverted
            && !(clause.combat == CombatFilter::NotAttacking
                && inverted == CombatFilter::NotAttackingOrBlocking)
        {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        clause.combat = inverted;
        return Ok(());
    }
    if has_supertypes {
        if ex.required_supertypes == ast::SupertypeMask::HISTORIC {
            clause.flags = clause.flags.union(ObjectFilterFlags::NON_HISTORIC);
            return Ok(());
        }
        if ex.required_supertypes.0.count_ones() != 1 {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }
        clause.forbidden_supertypes = clause
            .forbidden_supertypes
            .union(lower_supertype_mask(ex.required_supertypes)?);
        return Ok(());
    }
    if has_preds {
        match ex.predicates.as_slice() {
            [v2::FilterPredicate::HasCounterKind(ck)] => match ck {
                v2::CounterKind::Any => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::WITHOUT_COUNTERS);
                    return Ok(());
                }
                other => {
                    let kind = lower_counter_kind(other)?;
                    if let Some(existing) = clause.forbidden_counter_kind {
                        if existing != kind {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:multiple-forbidden-counters",
                            ));
                        }
                    } else {
                        clause.forbidden_counter_kind = Some(kind);
                    }
                    return Ok(());
                }
            },
            [v2::FilterPredicate::OfChosenCreatureType] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::NOT_MATCHES_SOURCE_ENTRY_TYPE);
                return Ok(());
            }
            [v2::FilterPredicate::OfChosenName] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::NOT_MATCHES_CHOSEN_NAME);
                return Ok(());
            }
            [v2::FilterPredicate::Named(name)] if name.is_empty() => {
                clause.flags = clause.flags.union(ObjectFilterFlags::HAS_NO_NAME);
                return Ok(());
            }
            [
                v2::FilterPredicate::SharesPropertyWith {
                    property,
                    reference,
                    negated,
                },
            ] => {
                if let v2::SubjectRef::Group(ref_flt) = reference.as_ref()
                    && ref_flt.predicates.as_slice() == [v2::FilterPredicate::ConvokedSelf]
                    && let Some(prop) = match property {
                        v2::SharedProperty::Color => {
                            Some(spellwake_engine::program::SharedObjectProperty::Color)
                        }
                        v2::SharedProperty::CardType => {
                            Some(spellwake_engine::program::SharedObjectProperty::CardType)
                        }
                        v2::SharedProperty::PermanentType => {
                            Some(spellwake_engine::program::SharedObjectProperty::PermanentType)
                        }
                        v2::SharedProperty::CreatureType => {
                            Some(spellwake_engine::program::SharedObjectProperty::CreatureType)
                        }
                        v2::SharedProperty::LandType => {
                            Some(spellwake_engine::program::SharedObjectProperty::LandType)
                        }
                        v2::SharedProperty::Name => {
                            Some(spellwake_engine::program::SharedObjectProperty::Name)
                        }
                        v2::SharedProperty::ManaValue => {
                            Some(spellwake_engine::program::SharedObjectProperty::ManaValue)
                        }
                        _ => None,
                    }
                    && clause.relation_predicate.is_none()
                {
                    clause.relation_predicate =
                        Some(spellwake_engine::program::ObjectRelationPredicate {
                            property: prop,
                            reference: spellwake_engine::program::RelationReference::ConvokedSource,
                            negated: !*negated,
                            match_all: false,
                        });
                    return Ok(());
                }
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            }
            [v2::FilterPredicate::CouldNotAttack] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::COULD_ATTACK_THIS_TURN);
                return Ok(());
            }
            [v2::FilterPredicate::HasManaAbility] => {
                clause.flags = clause.flags.union(ObjectFilterFlags::WITHOUT_MANA_ABILITY);
                return Ok(());
            }
            [v2::FilterPredicate::NotManaAbility] => {
                clause.flags = clause.flags.union(ObjectFilterFlags::HAS_MANA_ABILITY);
                return Ok(());
            }
            [v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::CastThisWay)] => {
                clause.flags = clause.flags.union(ObjectFilterFlags::WAS_NOT_CAST);
                return Ok(());
            }
            [
                v2::FilterPredicate::AffectedByPriorAction(
                    v2::PriorActionKind::ExiledThisWay
                    | v2::PriorActionKind::SacrificedThisWay
                    | v2::PriorActionKind::DestroyedThisWay
                    | v2::PriorActionKind::DiscardedThisWay
                    | v2::PriorActionKind::RevealedThisWay
                    | v2::PriorActionKind::ReturnedThisWay
                    | v2::PriorActionKind::MilledThisWay
                    | v2::PriorActionKind::SearchedThisWay
                    | v2::PriorActionKind::CreatedThisWay
                    | v2::PriorActionKind::ShuffledThisWay
                    | v2::PriorActionKind::PutIntoHandThisWay,
                ),
            ] => {
                clause.flags = clause.flags.union(ObjectFilterFlags::NOT_IN_LAST_MOVED);
                return Ok(());
            }
            [
                v2::FilterPredicate::AffectedByPriorAction(
                    v2::PriorActionKind::ChosenThisWay
                    | v2::PriorActionKind::TappedThisWay
                    | v2::PriorActionKind::ThatMany
                    | v2::PriorActionKind::GoadedThisWay
                    | v2::PriorActionKind::GainedControlThisWay
                    | v2::PriorActionKind::PhasedOutThisWay
                    | v2::PriorActionKind::CounteredThisWay
                    | v2::PriorActionKind::BecameCreatureThisWay,
                ),
            ] if ctx.last_moved_binding.is_some() => {
                clause.flags = clause.flags.union(ObjectFilterFlags::NOT_IN_LAST_MOVED);
                return Ok(());
            }
            [v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::TappedThisWay)]
                if ctx.last_tapped_cost =>
            {
                if ctx.attached_host_antecedent {
                    apply_exclude_attached_host(clause)?;
                } else {
                    clause.flags = clause.flags.union(ObjectFilterFlags::NOT_IN_LAST_MOVED);
                }
                return Ok(());
            }
            [v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ChosenThisWay)] => {
                clause.flags = clause.flags.union(ObjectFilterFlags::NOT_CHOSEN_THIS_WAY);
                return Ok(());
            }
            [v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::NotChosenThisWay)] => {
                clause.flags = clause.flags.union(ObjectFilterFlags::IN_LAST_MOVED);
                return Ok(());
            }
            [v2::FilterPredicate::AlreadyChosen] => {
                clause.flags = clause.flags.union(ObjectFilterFlags::NOT_ALREADY_CHOSEN);
                return Ok(());
            }
            [v2::FilterPredicate::NotAlreadyChosen] => {
                clause.flags = clause.flags.union(ObjectFilterFlags::ALREADY_CHOSEN);
                return Ok(());
            }
            [v2::FilterPredicate::ManaValueOfChosenQuality] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::MANA_VALUE_OTHER_THAN_CHOSEN);
                return Ok(());
            }
            [v2::FilterPredicate::ManaValueOtherThanChosen] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::MANA_VALUE_OF_CHOSEN_QUALITY);
                return Ok(());
            }
            [v2::FilterPredicate::NotControlledContinuously] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::CONTROLLED_CONTINUOUSLY_SINCE_TURN_START);
                return Ok(());
            }
            [
                v2::FilterPredicate::ControlledContinuouslySinceTurnStart(
                    v2::PlayerRef::You | v2::PlayerRef::ItsController,
                ),
            ] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::NOT_CONTROLLED_CONTINUOUSLY);
                return Ok(());
            }
            [v2::FilterPredicate::HasNamedAbility(kw)] => {
                let atom = resolve_forbidden_keyword_atom(*kw)?;
                apply_forbidden_keyword_atom(
                    clause,
                    atom,
                    "v2:filter:pred:multiple-forbidden-keywords",
                )?;
                return Ok(());
            }
            [v2::FilterPredicate::NamedSelf] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DIFFERENT_NAME_FROM_SOURCE);
                return Ok(());
            }
            [v2::FilterPredicate::Named(name)] if name.eq_ignore_ascii_case(ctx.face_name) => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::DIFFERENT_NAME_FROM_SOURCE);
                return Ok(());
            }
            [
                v2::FilterPredicate::WithActivatedAbility {
                    non_mana_only: false,
                },
            ] => {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::NO_ACTIVATED_ABILITIES);
                return Ok(());
            }
            [v2::FilterPredicate::ManaValueParity { odd }] => {
                let flag = if *odd {
                    ObjectFilterFlags::EVEN_MANA_VALUE
                } else {
                    ObjectFilterFlags::ODD_MANA_VALUE
                };
                clause.flags = clause.flags.union(flag);
                return Ok(());
            }
            [v2::FilterPredicate::AnyOf(branches)] if !branches.is_empty() => {
                for branch in branches {
                    apply_excluded_group_filter(clause, branch, ctx)?;
                }
                return Ok(());
            }
            _ => return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude")),
        }
    }
    if has_kws {
        if ex.required_keywords.len() == 1 || ex.keywords_match_any {
            for kw in &ex.required_keywords {
                let atom = resolve_forbidden_keyword_atom(*kw)?;
                apply_forbidden_keyword_atom(
                    clause,
                    atom,
                    "v2:filter:pred:multiple-forbidden-keywords",
                )?;
            }
            return Ok(());
        }
        return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
    }
    if let Some(tok) = eff_token {
        let want = !tok;
        if clause.token.is_some_and(|prev| prev != want) {
            return Err(LoweringError::Unsupported("v2:filter:pred:token-conflict"));
        }
        clause.token = Some(want);
        return Ok(());
    }
    if let Some(tap) = eff_tapped {
        let want = !tap;
        if clause.tapped.is_some_and(|prev| prev != want) {
            return Err(LoweringError::Unsupported("v2:filter:pred:tapped-conflict"));
        }
        clause.tapped = Some(want);
        return Ok(());
    }
    if has_flags {
        if ex.flags == v2::FilterFlags::EXCLUDE_SELF {
            apply_exclude_self(clause, ctx.in_trigger)?;
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::ENCHANTED {
            clause.flags = clause.flags.union(ObjectFilterFlags::NOT_ENCHANTED);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::EQUIPPED {
            clause.flags = clause.flags.union(ObjectFilterFlags::NOT_EQUIPPED);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::ATTACKED_THIS_TURN {
            clause.flags = clause
                .flags
                .union(ObjectFilterFlags::DID_NOT_ATTACK_THIS_TURN);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::IS_COMMANDER {
            clause.flags = clause.flags.union(ObjectFilterFlags::NOT_COMMANDER);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::NOT_COMMANDER {
            clause.flags = clause.flags.union(ObjectFilterFlags::COMMANDER_ONLY);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::WITH_ANY_COUNTER {
            clause.flags = clause.flags.union(ObjectFilterFlags::WITHOUT_COUNTERS);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::WITHOUT_COUNTERS {
            clause.flags = clause.flags.union(ObjectFilterFlags::WITH_ANY_COUNTER);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::FACE_DOWN {
            clause.flags = clause.flags.union(ObjectFilterFlags::FACE_UP);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::FACE_UP {
            clause.flags = clause.flags.union(ObjectFilterFlags::FACE_DOWN);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::ENTERED_THIS_TURN {
            clause.flags = clause.flags.union(ObjectFilterFlags::NOT_ENTERED_THIS_TURN);
            return Ok(());
        }
        return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
    }
    if has_types {
        if eff_all_types.bits().count_ones() + eff_any_types.bits().count_ones() > 1
            && !eff_all_types.is_empty()
        {
            return Err(LoweringError::Unsupported(
                "v2:filter:pred:conjunctive-type-exclude",
            ));
        }
        let mask = eff_all_types.union(eff_any_types);
        clause.forbidden_types = clause.forbidden_types.union(mask);
        return Ok(());
    }
    if has_subs {
        if ex.subtypes.len() > 1 && !ex.subtypes_match_any {
            return Err(LoweringError::Unsupported(
                "v2:filter:pred:conjunctive-subtype-exclude",
            ));
        }
        let mut rem = Vec::new();
        for raw in &ex.subtypes {
            let sub = resolve_single_subtype(raw, ast::CardTypeMask::EMPTY, ctx)?;
            match sub {
                SingleSubtype::Aura => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::NON_AURA);
                }
                SingleSubtype::Enchantment(spellwake_engine::program::EnchantmentSubtype::Saga) => {
                    clause.flags = clause.flags.union(ObjectFilterFlags::NON_SAGA);
                }
                other => rem.push(other),
            }
        }
        if !rem.is_empty() {
            if let SubtypeFilter::NotLandMask(mask) = clause.subtypes
                && rem.iter().all(|s| matches!(s, SingleSubtype::Land(_)))
            {
                let mut new_mask = mask;
                for s in rem {
                    if let SingleSubtype::Land(lt) = s {
                        new_mask |= lt.bit();
                    }
                }
                clause.subtypes = SubtypeFilter::NotLandMask(new_mask);
                return Ok(());
            }
            let mut combined: Vec<SingleSubtype> = match clause.subtypes {
                SubtypeFilter::Any => Vec::new(),
                SubtypeFilter::Lacks(ct) => vec![SingleSubtype::Creature(ct)],
                SubtypeFilter::NotLand(lt) => vec![SingleSubtype::Land(lt)],
                SubtypeFilter::NoneOfList(list) => list.as_slice().to_vec(),
                SubtypeFilter::NoneOf(arr) => {
                    arr.into_iter().map(SingleSubtype::Creature).collect()
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:exclude-subtype-conflict",
                    ));
                }
            };
            for s in rem {
                if !combined.contains(&s) {
                    combined.push(s);
                }
            }
            clause.subtypes = build_negative_subtype_filter(&combined)?;
        }
        return Ok(());
    }
    if has_colors {
        let forb = lower_color_mask(ex.any_colors);
        clause.color = match clause.color {
            ObjectColorFilter::Any => ObjectColorFilter::none_of(forb),
            ObjectColorFilter::Mask { any_of, none_of } => ObjectColorFilter::Mask {
                any_of,
                none_of: none_of.union(forb),
            },
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:exclude-color-conflict",
                ));
            }
        };
        return Ok(());
    }
    Err(LoweringError::Unsupported("v2:filter:pred:empty-exclude"))
}

fn merge_clauses(mut base: ObjectClause, extra: ObjectClause) -> LowerResult<ObjectClause> {
    base.any_types = base.any_types.union(extra.any_types);
    base.required_types = base.required_types.union(extra.required_types);
    base.forbidden_types = base.forbidden_types.union(extra.forbidden_types);
    base.required_supertypes = base.required_supertypes.union(extra.required_supertypes);
    base.forbidden_supertypes = base.forbidden_supertypes.union(extra.forbidden_supertypes);
    base.flags = base.flags.union(extra.flags);

    if extra.subtypes != SubtypeFilter::Any {
        if base.subtypes == SubtypeFilter::Any || base.subtypes == extra.subtypes {
            base.subtypes = extra.subtypes;
        } else if let (Some(mut a), Some(b)) = (
            extract_conjunctive_subtypes(base.subtypes),
            extract_conjunctive_subtypes(extra.subtypes),
        ) {
            for s in b {
                if !a.contains(&s) {
                    a.push(s);
                }
            }
            base.subtypes = SubtypeList::from_slice(&a)
                .map(SubtypeFilter::AllOfList)
                .ok_or(LoweringError::Unsupported("v2:filter:merge-subtypes"))?;
        } else {
            return Err(LoweringError::Unsupported("v2:filter:merge-subtypes"));
        }
    }
    if extra.controller != ControllerFilter::Any {
        if base.controller != ControllerFilter::Any && base.controller != extra.controller {
            return Err(LoweringError::Unsupported("v2:filter:merge-controller"));
        }
        base.controller = extra.controller;
    }
    if extra.owner != ControllerFilter::Any {
        if base.owner != ControllerFilter::Any && base.owner != extra.owner {
            return Err(LoweringError::Unsupported("v2:filter:merge-owner"));
        }
        base.owner = extra.owner;
    }
    if extra.source_relation != SourceRelation::Any {
        base.source_relation = match (base.source_relation, extra.source_relation) {
            (SourceRelation::Any, r) => r,
            (a, b) if a == b => a,
            (
                SourceRelation::OtherThanAbilitySource | SourceRelation::OtherThanTriggerSource,
                SourceRelation::SharingNameWithAbilitySource,
            )
            | (
                SourceRelation::SharingNameWithAbilitySource,
                SourceRelation::OtherThanAbilitySource | SourceRelation::OtherThanTriggerSource,
            ) => SourceRelation::OtherThanAbilitySourceSharingName,
            _ => return Err(LoweringError::Unsupported("v2:filter:merge-source-rel")),
        };
    }
    if extra.color != ObjectColorFilter::Any {
        base.color = match (base.color, extra.color) {
            (ObjectColorFilter::Any, c) => c,
            (a, b) if a == b => a,
            (
                ObjectColorFilter::Mask {
                    any_of: a1,
                    none_of: n1,
                },
                ObjectColorFilter::Mask {
                    any_of: a2,
                    none_of: n2,
                },
            ) if a1.is_empty() || a2.is_empty() || a1 == a2 => ObjectColorFilter::Mask {
                any_of: a1.union(a2),
                none_of: n1.union(n2),
            },
            (ObjectColorFilter::Colored, ObjectColorFilter::Mask { any_of, none_of })
            | (ObjectColorFilter::Mask { any_of, none_of }, ObjectColorFilter::Colored)
                if !any_of.is_empty() =>
            {
                ObjectColorFilter::Mask { any_of, none_of }
            }
            _ => return Err(LoweringError::Unsupported("v2:filter:merge-color")),
        };
    }
    if extra.combat != CombatFilter::Any {
        if base.combat != CombatFilter::Any && base.combat != extra.combat {
            return Err(LoweringError::Unsupported("v2:filter:merge-combat"));
        }
        base.combat = extra.combat;
    }
    if extra.power != PowerFilter::Any {
        if base.power != PowerFilter::Any && base.power != extra.power {
            return Err(LoweringError::Unsupported("v2:filter:merge-power"));
        }
        base.power = extra.power;
    }
    if extra.toughness != ToughnessFilter::Any {
        if base.toughness != ToughnessFilter::Any && base.toughness != extra.toughness {
            return Err(LoweringError::Unsupported("v2:filter:merge-toughness"));
        }
        base.toughness = extra.toughness;
    }
    if extra.mana_value != ManaValueFilter::Any {
        if base.mana_value != ManaValueFilter::Any && base.mana_value != extra.mana_value {
            return Err(LoweringError::Unsupported("v2:filter:merge-mv"));
        }
        base.mana_value = extra.mana_value;
    }
    if let Some(kw) = extra.keyword {
        if base.keyword.is_some_and(|prev| prev != kw) {
            return Err(LoweringError::Unsupported("v2:filter:merge-keyword"));
        }
        base.keyword = Some(kw);
    }
    for kw in extra.forbidden_keywords().into_iter().flatten() {
        apply_forbidden_keyword_atom(
            &mut base,
            ForbiddenKeywordAtom::Static(kw),
            "v2:filter:merge-forbidden-keyword",
        )?;
    }
    if let Some(t) = extra.tapped {
        if base.tapped.is_some_and(|prev| prev != t) {
            return Err(LoweringError::Unsupported("v2:filter:merge-tapped"));
        }
        base.tapped = Some(t);
    }
    if let Some(tok) = extra.token {
        if base.token.is_some_and(|prev| prev != tok) {
            return Err(LoweringError::Unsupported("v2:filter:merge-token"));
        }
        base.token = Some(tok);
    }
    if let Some(ck) = extra.required_counter_kind {
        if base.required_counter_kind.is_some_and(|prev| prev != ck) {
            return Err(LoweringError::Unsupported("v2:filter:merge-counter"));
        }
        base.required_counter_kind = Some(ck);
    }
    base.required_counter_min = base.required_counter_min.max(extra.required_counter_min);
    if let Some(ck) = extra.forbidden_counter_kind {
        if base.forbidden_counter_kind.is_some_and(|prev| prev != ck) {
            return Err(LoweringError::Unsupported(
                "v2:filter:merge-forbidden-counter",
            ));
        }
        base.forbidden_counter_kind = Some(ck);
    }
    if let Some(slot) = extra.name_or_draft {
        if base.name_or_draft.is_some_and(|prev| prev != slot) {
            return Err(LoweringError::Unsupported("v2:filter:merge-name"));
        }
        base.name_or_draft = Some(slot);
    }
    if let Some(substr) = extra.name_contains {
        if base.name_contains.is_some_and(|prev| prev != substr) {
            return Err(LoweringError::Unsupported("v2:filter:merge-name-contains"));
        }
        base.name_contains = Some(substr);
    }
    if let Some(tag) = extra.required_keyword_tag {
        if base.required_keyword_tag.is_some_and(|prev| prev != tag) {
            return Err(LoweringError::Unsupported("v2:filter:merge-keyword"));
        }
        base.required_keyword_tag = Some(tag);
    }
    if let Some(tag) = extra.forbidden_keyword_tag {
        if base.forbidden_keyword_tag.is_some_and(|prev| prev != tag) {
            return Err(LoweringError::Unsupported(
                "v2:filter:merge-forbidden-keyword",
            ));
        }
        base.forbidden_keyword_tag = Some(tag);
    }
    if let Some(min_ct) = extra.min_card_types {
        base.min_card_types = Some(base.min_card_types.map_or(min_ct, |prev| prev.max(min_ct)));
    }
    if let Some(min_st) = extra.min_creature_types {
        base.min_creature_types = Some(
            base.min_creature_types
                .map_or(min_st, |prev| prev.max(min_st)),
        );
    }
    if let Some(mana_mask) = extra.can_produce_mana {
        if base.can_produce_mana.is_some_and(|prev| prev != mana_mask) {
            return Err(LoweringError::Unsupported(
                "v2:filter:merge-can-produce-mana",
            ));
        }
        base.can_produce_mana = Some(mana_mask);
    }
    if let Some(exact) = extra.exact_colors {
        if base.exact_colors.is_some_and(|prev| prev != exact) {
            return Err(LoweringError::Unsupported("v2:filter:merge-color"));
        }
        base.exact_colors = Some(exact);
    }
    base.all_colors_required = base.all_colors_required.union(extra.all_colors_required);
    if let Some(binding) = extra.bound_color_filter {
        if base.bound_color_filter.is_some_and(|prev| prev != binding) {
            return Err(LoweringError::Unsupported("v2:filter:merge-color"));
        }
        base.bound_color_filter = Some(binding);
    }
    if let Some(lt) = extra.controller_controls_land_type {
        if base
            .controller_controls_land_type
            .is_some_and(|prev| prev != lt)
        {
            return Err(LoweringError::Unsupported("v2:filter:merge-land-type"));
        }
        base.controller_controls_land_type = Some(lt);
    }
    if let Some(th) = extra.turn_history {
        if base.turn_history.is_some_and(|prev| prev != th) {
            return Err(LoweringError::Unsupported("v2:filter:merge-turn-history"));
        }
        base.turn_history = Some(th);
    }
    if let Some(gp) = extra.graveyard_position {
        if base.graveyard_position.is_some_and(|prev| prev != gp) {
            return Err(LoweringError::Unsupported(
                "v2:filter:merge-graveyard-position",
            ));
        }
        base.graveyard_position = Some(gp);
    }
    if let Some(sk) = extra.required_sticker_kind {
        if base.required_sticker_kind.is_some_and(|prev| prev != sk) {
            return Err(LoweringError::Unsupported("v2:filter:merge-sticker-kind"));
        }
        base.required_sticker_kind = Some(sk);
    }
    if let Some(dsb) = extra.dynamic_stat_bound {
        if base.dynamic_stat_bound.is_some_and(|prev| prev != dsb) {
            return Err(LoweringError::Unsupported("v2:filter:merge-dynamic-bound"));
        }
        base.dynamic_stat_bound = Some(dsb);
    }
    if let Some(rp) = extra.relation_predicate {
        if base.relation_predicate.is_some_and(|prev| prev != rp) {
            return Err(LoweringError::Unsupported("v2:filter:merge-relation"));
        }
        base.relation_predicate = Some(rp);
    }
    if let Some(tr) = extra.target_requirement {
        if base.target_requirement.is_some_and(|prev| prev != tr) {
            return Err(LoweringError::Unsupported("v2:filter:merge-target-req"));
        }
        base.target_requirement = Some(tr);
    }
    if let Some(tb) = extra.targeted_by {
        if base.targeted_by.is_some_and(|prev| prev != tb) {
            return Err(LoweringError::Unsupported("v2:filter:merge-targeted-by"));
        }
        base.targeted_by = Some(tb);
    }
    if let Some(ah) = extra.attached_host {
        if base.attached_host.is_some_and(|prev| prev != ah) {
            return Err(LoweringError::Unsupported("v2:filter:merge-attached-host"));
        }
        base.attached_host = Some(ah);
    }
    if let Some(nr) = extra.name_rule {
        if base.name_rule.is_some_and(|prev| prev != nr) {
            return Err(LoweringError::Unsupported("v2:filter:merge-name-rule"));
        }
        base.name_rule = Some(nr);
    }
    if let Some(cs) = extra.creature_size {
        if base.creature_size.is_some_and(|prev| prev != cs) {
            return Err(LoweringError::Unsupported("v2:filter:merge-creature-size"));
        }
        base.creature_size = Some(cs);
    }
    if let Some(pf) = extra.printing {
        if base.printing.is_some_and(|prev| prev != pf) {
            return Err(LoweringError::Unsupported("v2:filter:merge-printing"));
        }
        base.printing = Some(pf);
    }
    if let Some(tf) = extra.tabletop {
        if base.tabletop.is_some_and(|prev| prev != tf) {
            return Err(LoweringError::Unsupported("v2:filter:merge-tabletop"));
        }
        base.tabletop = Some(tf);
    }
    base.extra_flags = base.extra_flags.union(extra.extra_flags);
    Ok(base)
}

fn collect_rules_text_ref(
    inner: &v2::ObjectFilter,
) -> (
    spellwake_engine::program::CardTypeMask,
    Option<spellwake_engine::program::ArtifactSubtype>,
) {
    let mut any_types =
        lower_card_type_set(ast::CardTypeMask(inner.any_types.0 | inner.all_types.0))
            .into_iter()
            .fold(
                spellwake_engine::program::CardTypeMask::EMPTY,
                spellwake_engine::program::CardTypeMask::with,
            );
    let mut artifact_subtype = inner
        .subtypes
        .iter()
        .find_map(|s| LowerCtx::lookup_artifact_subtype(s));
    for pred in &inner.predicates {
        if let v2::FilterPredicate::AnyOf(branches) | v2::FilterPredicate::AnyOfFilters(branches) =
            pred
        {
            for branch in branches {
                let (b_types, b_sub) = collect_rules_text_ref(branch);
                any_types = any_types.union(b_types);
                if artifact_subtype.is_none() {
                    artifact_subtype = b_sub;
                }
            }
        }
    }
    (any_types, artifact_subtype)
}

fn extract_conjunctive_subtypes(sf: SubtypeFilter) -> Option<Vec<SingleSubtype>> {
    match sf {
        SubtypeFilter::Has(ct) => Some(vec![SingleSubtype::Creature(ct)]),
        SubtypeFilter::Land(lt) => Some(vec![SingleSubtype::Land(lt)]),
        SubtypeFilter::Artifact(at) => Some(vec![SingleSubtype::Artifact(at)]),
        SubtypeFilter::Enchantment(et) => Some(vec![SingleSubtype::Enchantment(et)]),
        SubtypeFilter::Planeswalker(pw) => Some(vec![SingleSubtype::Planeswalker(pw)]),
        SubtypeFilter::Spell(sp) => Some(vec![SingleSubtype::Spell(sp)]),
        SubtypeFilter::Aura => Some(vec![SingleSubtype::Aura]),
        SubtypeFilter::AllOfList(list) => Some(list.as_slice().to_vec()),
        _ => None,
    }
}

fn extract_positive_subtypes(sf: SubtypeFilter) -> Option<Vec<SingleSubtype>> {
    let mut out = Vec::new();
    match sf {
        SubtypeFilter::Has(ct) => out.push(SingleSubtype::Creature(ct)),
        SubtypeFilter::AnyOf(cts) => {
            for ct in cts {
                let s = SingleSubtype::Creature(ct);
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        SubtypeFilter::AnyOfList(list) => {
            for &s in list.as_slice() {
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        SubtypeFilter::Land(lt) => out.push(SingleSubtype::Land(lt)),
        SubtypeFilter::AnyLandMask(mask) => {
            for lt in LandType::ALL {
                if (mask & lt.bit()) != 0 {
                    out.push(SingleSubtype::Land(lt));
                }
            }
            if out.is_empty() {
                return None;
            }
        }
        SubtypeFilter::Artifact(at) => out.push(SingleSubtype::Artifact(at)),
        SubtypeFilter::Enchantment(et) => out.push(SingleSubtype::Enchantment(et)),
        SubtypeFilter::Planeswalker(pw) => out.push(SingleSubtype::Planeswalker(pw)),
        SubtypeFilter::Spell(sp) => out.push(SingleSubtype::Spell(sp)),
        SubtypeFilter::Aura => out.push(SingleSubtype::Aura),
        SubtypeFilter::Any
        | SubtypeFilter::Lacks(_)
        | SubtypeFilter::NoneOf(_)
        | SubtypeFilter::AllOfList(_)
        | SubtypeFilter::NoneOfList(_)
        | SubtypeFilter::ExceptChosenSlot(_)
        | SubtypeFilter::MatchesChosenSlot(_)
        | SubtypeFilter::OutsideNamedSlots
        | SubtypeFilter::NotLand(_)
        | SubtypeFilter::NotLandMask(_)
        | SubtypeFilter::HasAndLacks(_, _) => return None,
    }
    Some(out)
}

fn try_coalesce_positive_subtypes(a: SubtypeFilter, b: SubtypeFilter) -> Option<SubtypeFilter> {
    let mut combined = extract_positive_subtypes(a)?;
    for s in extract_positive_subtypes(b)? {
        if !combined.contains(&s) {
            combined.push(s);
        }
    }
    build_positive_subtype_filter(&combined, true).ok()
}

fn try_coalesce_two_clauses(a: ObjectClause, b: ObjectClause) -> Option<ObjectClause> {
    if a == b {
        return Some(a);
    }
    // Exact equivalence: `(P & any_types(A)) | (P & any_types(B)) <=> P & any_types(A | B)`
    // only when both `any_types` masks are non-empty (empty means unconstrained, not false).
    if !a.any_types.is_empty() && !b.any_types.is_empty() {
        let mut lhs = a;
        let mut rhs = b;
        lhs.any_types = EngineCardTypeMask::EMPTY;
        rhs.any_types = EngineCardTypeMask::EMPTY;
        if lhs == rhs {
            let mut merged = a;
            merged.any_types = a.any_types.union(b.any_types);
            return Some(merged);
        }
    }
    // Exact equivalence: `(P & any_subtypes(A)) | (P & any_subtypes(B)) <=> P & any_subtypes(A | B)`
    // when both clauses carry positive disjunctive subtype filters that fit inline.
    if a.subtypes != SubtypeFilter::Any && b.subtypes != SubtypeFilter::Any {
        let mut lhs = a;
        let mut rhs = b;
        lhs.subtypes = SubtypeFilter::Any;
        rhs.subtypes = SubtypeFilter::Any;
        if lhs == rhs
            && let Some(merged_subtypes) = try_coalesce_positive_subtypes(a.subtypes, b.subtypes)
        {
            let mut merged = a;
            merged.subtypes = merged_subtypes;
            return Some(merged);
        }
    }
    None
}

/// Losslessly coalesce disjunctive [`ObjectClause`] branches that are identical on every axis
/// except `any_types` (when both are non-empty) or positive disjunctive `subtypes`.
#[must_use]
pub(crate) fn coalesce_disjunctive_clauses(clauses: Vec<ObjectClause>) -> Vec<ObjectClause> {
    let mut out: Vec<ObjectClause> = Vec::with_capacity(clauses.len());
    for clause in clauses {
        let mut merged = false;
        for existing in &mut out {
            if let Some(combined) = try_coalesce_two_clauses(*existing, clause) {
                *existing = combined;
                merged = true;
                break;
            }
        }
        if !merged {
            out.push(clause);
        }
    }
    loop {
        let mut merged_any = false;
        let mut i = 0;
        while i < out.len() {
            let mut j = i + 1;
            while j < out.len() {
                if let Some(combined) = try_coalesce_two_clauses(out[i], out[j]) {
                    out[i] = combined;
                    out.remove(j);
                    merged_any = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !merged_any {
            break;
        }
    }
    out
}

#[must_use]
pub(crate) const fn lower_keyword_tag(kind: v2::KeywordKind) -> Option<KeywordTag> {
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
        v2::KeywordKind::Ingest => Some(KeywordTag::Ingest),
        v2::KeywordKind::Augment => Some(KeywordTag::Augment),
        v2::KeywordKind::BestInShow => Some(KeywordTag::BestInShow),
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
        v2::KeywordKind::Disturb => Some(KeywordTag::Disturb),
        v2::KeywordKind::Fading => Some(KeywordTag::Fading),
        v2::KeywordKind::LevelUp => Some(KeywordTag::LevelUp),
        v2::KeywordKind::Eternalize => Some(KeywordTag::Eternalize),
        v2::KeywordKind::Embalm => Some(KeywordTag::Embalm),
        v2::KeywordKind::Soulbond => Some(KeywordTag::Soulbond),
        v2::KeywordKind::Dethrone => Some(KeywordTag::Dethrone),
        v2::KeywordKind::Sunburst => Some(KeywordTag::Sunburst),
        v2::KeywordKind::Bloodthirst => Some(KeywordTag::Bloodthirst),
        v2::KeywordKind::Rampage => Some(KeywordTag::Rampage),
        v2::KeywordKind::Storied => Some(KeywordTag::Storied),
        v2::KeywordKind::Teamwork => Some(KeywordTag::Teamwork),
        v2::KeywordKind::Flying
        | v2::KeywordKind::FirstStrike
        | v2::KeywordKind::DoubleStrike
        | v2::KeywordKind::LastStrike
        | v2::KeywordKind::TripleStrike
        | v2::KeywordKind::Deathtouch
        | v2::KeywordKind::Haste
        | v2::KeywordKind::Hexproof
        | v2::KeywordKind::Indestructible
        | v2::KeywordKind::Lifelink
        | v2::KeywordKind::Menace
        | v2::KeywordKind::Reach
        | v2::KeywordKind::Trample
        | v2::KeywordKind::Vigilance
        | v2::KeywordKind::Defender
        | v2::KeywordKind::Flash
        | v2::KeywordKind::Shroud
        | v2::KeywordKind::Multikicker
        | v2::KeywordKind::Spree
        | v2::KeywordKind::Protection
        | v2::KeywordKind::Enchant
        | v2::KeywordKind::Afflict
        | v2::KeywordKind::Wither
        | v2::KeywordKind::Infect
        | v2::KeywordKind::Fear
        | v2::KeywordKind::Intimidate
        | v2::KeywordKind::Skulk
        | v2::KeywordKind::Shadow
        | v2::KeywordKind::Horsemanship
        | v2::KeywordKind::Changeling
        | v2::KeywordKind::Devoid
        | v2::KeywordKind::SplitSecond
        | v2::KeywordKind::Retrace
        | v2::KeywordKind::Entwine
        | v2::KeywordKind::Overload
        | v2::KeywordKind::Miracle
        | v2::KeywordKind::Evoke
        | v2::KeywordKind::Station
        | v2::KeywordKind::Partner
        | v2::KeywordKind::Companion
        | v2::KeywordKind::Fuse
        | v2::KeywordKind::Plainswalk
        | v2::KeywordKind::Islandwalk
        | v2::KeywordKind::Knightlifelink
        | v2::KeywordKind::Host
        | v2::KeywordKind::Swampwalk
        | v2::KeywordKind::Mountainwalk
        | v2::KeywordKind::Forestwalk
        | v2::KeywordKind::Landwalk
        | v2::KeywordKind::Megamorph
        | v2::KeywordKind::Renown
        | v2::KeywordKind::Awaken
        | v2::KeywordKind::Surge
        | v2::KeywordKind::Escalate
        | v2::KeywordKind::Fabricate
        | v2::KeywordKind::Aftermath
        | v2::KeywordKind::Ascend
        | v2::KeywordKind::Assist
        | v2::KeywordKind::JumpStart
        | v2::KeywordKind::Spectacle
        | v2::KeywordKind::Afterlife
        | v2::KeywordKind::Boast
        | v2::KeywordKind::Decayed
        | v2::KeywordKind::Daybound
        | v2::KeywordKind::Nightbound
        | v2::KeywordKind::Training
        | v2::KeywordKind::Reconfigure
        | v2::KeywordKind::Squad
        | v2::KeywordKind::Prototype
        | v2::KeywordKind::ForMirrodin
        | v2::KeywordKind::Backup
        | v2::KeywordKind::Bargain
        | v2::KeywordKind::Offspring
        | v2::KeywordKind::Impending
        | v2::KeywordKind::StartYourEngines
        | v2::KeywordKind::Mobilize
        | v2::KeywordKind::Phasing
        | v2::KeywordKind::Bushido
        | v2::KeywordKind::Graft
        | v2::KeywordKind::Ripple
        | v2::KeywordKind::Recover
        | v2::KeywordKind::Frenzy
        | v2::KeywordKind::Absorb
        | v2::KeywordKind::AuraSwap
        | v2::KeywordKind::Fortify
        | v2::KeywordKind::Gravestorm
        | v2::KeywordKind::Transfigure
        | v2::KeywordKind::Champion
        | v2::KeywordKind::Hideaway
        | v2::KeywordKind::Reinforce
        | v2::KeywordKind::Devour
        | v2::KeywordKind::UmbraArmor
        | v2::KeywordKind::BattleCry
        | v2::KeywordKind::Scavenge
        | v2::KeywordKind::Cipher
        | v2::KeywordKind::HiddenAgenda
        | v2::KeywordKind::Meld
        | v2::KeywordKind::Ravenous
        | v2::KeywordKind::Splice
        | v2::KeywordKind::NinjutsuCommander
        | v2::KeywordKind::Typecycling
        | v2::KeywordKind::BasicLandcycling
        | v2::KeywordKind::ChooseABackground
        | v2::KeywordKind::DoctorsCompanion
        | v2::KeywordKind::FriendsForever
        | v2::KeywordKind::JobSelect
        | v2::KeywordKind::MoreThanMeetsTheEye
        | v2::KeywordKind::LivingMetal
        | v2::KeywordKind::Soulshift
        | v2::KeywordKind::Firebending
        | v2::KeywordKind::Replicate
        | v2::KeywordKind::Sneak
        | v2::KeywordKind::Mayhem
        | v2::KeywordKind::Amplify
        | v2::KeywordKind::Gift
        | v2::KeywordKind::Provoke
        | v2::KeywordKind::Increment
        | v2::KeywordKind::Paradigm
        | v2::KeywordKind::Offering
        | v2::KeywordKind::Tiered
        | v2::KeywordKind::WebSlinging
        | v2::KeywordKind::Epic
        | v2::KeywordKind::StickerKicker
        | v2::KeywordKind::SpaceSculptor
        | v2::KeywordKind::BandsWithOther
        | v2::KeywordKind::DoubleAgenda
        | v2::KeywordKind::BeamMeUp
        | v2::KeywordKind::JustASecond
        | v2::KeywordKind::Squirrellink
        | v2::KeywordKind::Undeathtouch
        | v2::KeywordKind::Daunt
        | v2::KeywordKind::LandCasualty
        | v2::KeywordKind::Aggressive
        | v2::KeywordKind::Forbidden
        | v2::KeywordKind::Coststorm
        | v2::KeywordKind::Bank
        | v2::KeywordKind::Deworded
        | v2::KeywordKind::BedtimeStory
        | v2::KeywordKind::Tasty
        | v2::KeywordKind::Hope
        | v2::KeywordKind::Tantrum
        | v2::KeywordKind::Megalegendary
        | v2::KeywordKind::Upgrade
        | v2::KeywordKind::GrazingType
        | v2::KeywordKind::Shackle
        | v2::KeywordKind::Scrycast
        | v2::KeywordKind::Flashforward
        | v2::KeywordKind::Multicleave
        | v2::KeywordKind::Motivate
        | v2::KeywordKind::Reflect
        | v2::KeywordKind::LibraryNinjutsu
        | v2::KeywordKind::Teach
        | v2::KeywordKind::Spellmorph
        | v2::KeywordKind::ReverseMiracle
        | v2::KeywordKind::EquipmentSwap
        | v2::KeywordKind::Negamorph
        | v2::KeywordKind::AssistKicker
        | v2::KeywordKind::Proliferatelink
        | v2::KeywordKind::Annihinfect
        | v2::KeywordKind::Nimble
        | v2::KeywordKind::Thoughtweft
        | v2::KeywordKind::Positioning
        | v2::KeywordKind::Interplanar
        | v2::KeywordKind::Spark
        | v2::KeywordKind::AlphaStrike
        | v2::KeywordKind::Blurry
        | v2::KeywordKind::Denimwalk
        | v2::KeywordKind::Rangeling
        | v2::KeywordKind::SuperHaste
        | v2::KeywordKind::ArtMenace
        | v2::KeywordKind::ArtRampage
        | v2::KeywordKind::FirstestStrike
        | v2::KeywordKind::Planet
        | v2::KeywordKind::BuddyList
        | v2::KeywordKind::Spaceship
        | v2::KeywordKind::FourFaced
        | v2::KeywordKind::Legacy
        | v2::KeywordKind::LandwalkOfChoice
        | v2::KeywordKind::ProtectionFromColorOfChoice
        | v2::KeywordKind::Specialize => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RequiredKeywordAtom {
    Static(KeywordAbility),
    Flag(ObjectFilterFlags),
    Tag(KeywordTag),
}

fn lower_filter_keyword_plain(kw: v2::KeywordKind) -> LowerResult<KeywordAbility> {
    match kw {
        v2::KeywordKind::Protection => Ok(KeywordAbility::AnyProtection),
        v2::KeywordKind::Landwalk => Ok(KeywordAbility::AnyLandwalk),
        other => lower_keyword_kind_plain(other),
    }
}

fn resolve_required_keyword_atom(kw: v2::KeywordKind) -> LowerResult<RequiredKeywordAtom> {
    if kw == v2::KeywordKind::Enchant {
        return Err(LoweringError::Unsupported("v2:filter:keyword:enchant"));
    }
    if let Some(flag) = lower_non_static_keyword_flag(kw) {
        return Ok(RequiredKeywordAtom::Flag(flag));
    }
    match lower_filter_keyword_plain(kw) {
        Ok(ability) => Ok(RequiredKeywordAtom::Static(ability)),
        Err(err) => lower_keyword_tag(kw)
            .map(RequiredKeywordAtom::Tag)
            .ok_or(err),
    }
}

fn apply_required_keyword_atom(
    mut clause: ObjectClause,
    atom: RequiredKeywordAtom,
) -> LowerResult<ObjectClause> {
    match atom {
        RequiredKeywordAtom::Flag(flag) => {
            clause.flags = clause.flags.union(flag);
            Ok(clause)
        }
        RequiredKeywordAtom::Static(kw) => {
            if clause.keyword.is_some_and(|prev| prev != kw) {
                return Err(LoweringError::Unsupported("v2:filter:keyword-conflict"));
            }
            Ok(clause.with_keyword(kw))
        }
        RequiredKeywordAtom::Tag(tag) => {
            if clause.required_keyword_tag.is_some_and(|prev| prev != tag) {
                return Err(LoweringError::Unsupported("v2:filter:keyword-conflict"));
            }
            clause.required_keyword_tag = Some(tag);
            Ok(clause)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ForbiddenKeywordAtom {
    Static(KeywordAbility),
    Tag(KeywordTag),
}

fn resolve_forbidden_keyword_atom(kw: v2::KeywordKind) -> LowerResult<ForbiddenKeywordAtom> {
    match lower_filter_keyword_plain(kw) {
        Ok(ability) => Ok(ForbiddenKeywordAtom::Static(ability)),
        Err(err) => lower_keyword_tag(kw)
            .map(ForbiddenKeywordAtom::Tag)
            .ok_or(err),
    }
}

fn apply_forbidden_keyword_atom(
    clause: &mut ObjectClause,
    atom: ForbiddenKeywordAtom,
    conflict_code: &'static str,
) -> LowerResult<()> {
    match atom {
        ForbiddenKeywordAtom::Static(ability) => {
            if clause.add_forbidden_keyword(ability) {
                Ok(())
            } else {
                Err(LoweringError::Unsupported(conflict_code))
            }
        }
        ForbiddenKeywordAtom::Tag(tag) => {
            if clause.forbidden_keyword_tag.is_some_and(|prev| prev != tag) {
                return Err(LoweringError::Unsupported(conflict_code));
            }
            clause.forbidden_keyword_tag = Some(tag);
            Ok(())
        }
    }
}

/// Lower a [`v2::ObjectFilter`] into an engine [`EngineObjectFilter`].
pub(crate) fn lower_object_filter(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineObjectFilter> {
    let stack_ability_ok = filter.any_spell
        || filter.zones.iter().any(|z| z.zone == v2::ZoneKind::Stack)
        || ctx.has_spell_target;
    if filter.is_ability && !stack_ability_ok {
        return Err(LoweringError::Unsupported("v2:filter:is-ability"));
    }

    let mut clause = ObjectClause::any();

    // Card types: preserve exact AND (`all_types`) vs OR (`any_types`) semantics while
    // also populating `any_types` on single-type or creature-guaranteeing clauses so
    // engine helpers like `guarantees_creature()` and `guarantees_damageable()` stay accurate.
    let all_mask = lower_engine_type_mask(filter.all_types);
    let any_mask = lower_engine_type_mask(filter.any_types);
    if !any_mask.is_empty() {
        clause.any_types = any_mask;
        clause.required_types = all_mask;
    } else if !all_mask.is_empty() {
        if all_mask.bits().count_ones() == 1 {
            clause.any_types = all_mask;
        } else {
            clause.required_types = all_mask;
            if all_mask.contains(CardType::Creature) {
                clause.any_types = EngineCardTypeMask::CREATURE;
            } else if all_mask.contains(CardType::Planeswalker) {
                clause.any_types = EngineCardTypeMask::PLANESWALKER;
            } else if all_mask.contains(CardType::Battle) {
                clause.any_types = EngineCardTypeMask::BATTLE;
            }
        }
    } else if filter.any_permanent {
        clause.any_types = EngineCardTypeMask::PERMANENT;
    }

    clause.forbidden_types = lower_engine_type_mask(filter.forbidden_types);

    // Supertypes (with explicit `HISTORIC` handling).
    if (filter.required_supertypes.0 & ast::SupertypeMask::HISTORIC.0) != 0 {
        clause.flags = clause.flags.union(ObjectFilterFlags::HISTORIC);
    }
    clause.required_supertypes = lower_supertype_mask(filter.required_supertypes)?;
    if (filter.forbidden_supertypes.0 & ast::SupertypeMask::HISTORIC.0) != 0 {
        clause.flags = clause.flags.union(ObjectFilterFlags::NON_HISTORIC);
    }
    clause.forbidden_supertypes = lower_supertype_mask(filter.forbidden_supertypes)?;

    // Subtypes, colors, controller, owner, combat, tapped, token.
    let subtype_disjuncts = apply_subtypes_to_clause(&mut clause, filter, ctx)?;
    apply_colors_to_clause(&mut clause, filter)?;

    if let Some(rel) = filter.controller {
        clause.controller = if rel == ast::ControllerRelation::ThatPlayer
            && !ctx.in_loop_player
            && ctx.last_player_target
                == Some(spellwake_engine::program::ResolvingPlayer::TargetPlayer)
        {
            ControllerFilter::TargetPlayer
        } else if ctx.in_loop_player && rel == ast::ControllerRelation::PlayerToLeft {
            ControllerFilter::PlayerToLeftOfLoopPlayer
        } else if ctx.in_loop_player && rel == ast::ControllerRelation::PlayerToRight {
            ControllerFilter::PlayerToRightOfLoopPlayer
        } else {
            lower_static_controller(rel)?
        };
    }
    if let Some(rel) = filter.owner {
        clause.owner = lower_owner_relation(rel)?;
    }
    let mut pending_blocking_or_blocked_by = false;
    if let Some(combat) = filter.combat {
        if combat == ast::CombatState::BlockingOrBlockedBy {
            pending_blocking_or_blocked_by = true;
        } else {
            if combat == ast::CombatState::BlockedBySelf && ctx.is_spell_body {
                clause.flags = clause
                    .flags
                    .union(ObjectFilterFlags::BLOCKED_BY_TARGET_THIS_TURN);
            } else {
                clause.combat = lower_combat_filter(combat)?;
            }
        }
    }
    clause.tapped = filter.tapped;
    clause.token = filter.token;

    // Keywords (handling non-static printed flags, keyword tags, and disjunctive keywords via `AnyOf`).
    let mut static_req: Vec<KeywordAbility> = Vec::new();
    let mut tag_req: Vec<KeywordTag> = Vec::new();
    let mut any_req: Vec<RequiredKeywordAtom> = Vec::new();
    let is_aura_filter = filter
        .subtypes
        .iter()
        .any(|s| s.eq_ignore_ascii_case("aura"));
    for &kw in &filter.required_keywords {
        let atom = if kw == v2::KeywordKind::Enchant && is_aura_filter {
            RequiredKeywordAtom::Flag(ObjectFilterFlags::HAS_ENCHANT_CREATURE)
        } else {
            resolve_required_keyword_atom(kw)?
        };
        if filter.keywords_match_any {
            if !any_req.contains(&atom) {
                any_req.push(atom);
            }
        } else {
            match atom {
                RequiredKeywordAtom::Flag(flag) => {
                    clause.flags = clause.flags.union(flag);
                }
                RequiredKeywordAtom::Static(ab) => {
                    if !static_req.contains(&ab) {
                        static_req.push(ab);
                    }
                }
                RequiredKeywordAtom::Tag(tag) => {
                    if !tag_req.contains(&tag) {
                        tag_req.push(tag);
                    }
                }
            }
        }
    }
    let keyword_disjuncts: Vec<RequiredKeywordAtom> = if filter.keywords_match_any {
        if any_req.is_empty() {
            Vec::new()
        } else if any_req.len() == 1 {
            clause = apply_required_keyword_atom(clause, any_req[0])?;
            Vec::new()
        } else if any_req.len() <= 4 {
            any_req
        } else {
            return Err(LoweringError::Unsupported(
                "v2:filter:multiple-required-keywords",
            ));
        }
    } else {
        match static_req.as_slice() {
            [] => {}
            [only] => clause.keyword = Some(*only),
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:multiple-required-keywords",
                ));
            }
        }
        match tag_req.as_slice() {
            [] => {}
            [only] => clause.required_keyword_tag = Some(*only),
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:multiple-required-keywords",
                ));
            }
        }
        Vec::new()
    };

    for &kw in &filter.forbidden_keywords {
        let atom = resolve_forbidden_keyword_atom(kw)?;
        apply_forbidden_keyword_atom(&mut clause, atom, "v2:filter:multiple-forbidden-keywords")?;
    }

    // Stat bounds, flags, and relational predicates.
    apply_stat_bounds_to_clause(&mut clause, &filter.stat_bounds, &filter.predicates, ctx)?;
    let mut effective_flags = filter.flags;
    if ctx.is_spell_body
        && ctx.has_object_target
        && effective_flags.contains(v2::FilterFlags::EXCLUDE_SELF)
        && (filter.zones.is_empty()
            || filter
                .zones
                .iter()
                .all(|z| z.zone == v2::ZoneKind::Battlefield))
    {
        effective_flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
        clause.flags = clause.flags.union(ObjectFilterFlags::OTHER_THAN_TARGET);
    } else if effective_flags.contains(v2::FilterFlags::EXCLUDE_SELF)
        && effective_flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
        && ctx.last_moved_binding.is_some()
    {
        // CR 607.2a: In linked-exile riders ("exile that card. If you do, return each other card
        // exiled with this artifact..."), "other" excludes the card just exiled rather than the
        // artifact itself.
        effective_flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
        clause.flags = clause.flags.union(ObjectFilterFlags::NOT_IN_LAST_MOVED);
    } else if effective_flags.contains(v2::FilterFlags::EXCLUDE_SELF)
        && let Some(ev_subtypes) = &ctx.intervening_if_non_self_subject_subtypes
        && !filter.subtypes.is_empty()
        && filter
            .subtypes
            .iter()
            .any(|st| ev_subtypes.iter().any(|es| es.eq_ignore_ascii_case(st)))
    {
        // CR 603.4: Inside a trigger on a non-self subject with matching subtype (e.g.
        // "Whenever a Mountain you control enters, if you control at least five other Mountains"),
        // "other <subtype>" excludes the triggering object rather than the trigger source.
        effective_flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
        apply_exclude_trigger_subject(&mut clause)?;
    } else if effective_flags.contains(v2::FilterFlags::EXCLUDE_SELF)
        && ctx.in_trigger
        && ctx.trigger_has_object_subject
        && !ctx.self_antecedent
        && filter.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::SharesPropertyWith { reference, .. }
                    if matches!(reference.as_ref(), v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
            )
        })
    {
        // Inside a trigger on a non-self subject (e.g. Shared Animosity: "Whenever a creature
        // you control attacks, it gets +1/+0 for each other attacking creature that shares a
        // creature type with it"), "other" excludes the triggering object rather than the source.
        effective_flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
        apply_exclude_trigger_subject(&mut clause)?;
    }
    apply_flags_to_clause(&mut clause, effective_flags, ctx.in_trigger)?;
    let pred_clauses = apply_predicates_to_clause(
        &mut clause,
        &mut pending_blocking_or_blocked_by,
        &filter.predicates,
        &filter.zones,
        ctx,
    )?;

    let after_subtypes = if subtype_disjuncts.is_empty() {
        pred_clauses
    } else if pred_clauses.len().saturating_mul(subtype_disjuncts.len()) > 4 {
        return Err(LoweringError::Unsupported("v2:filter:too-many-subtypes"));
    } else {
        let mut expanded = Vec::with_capacity(pred_clauses.len() * subtype_disjuncts.len());
        for base in pred_clauses {
            if base.subtypes != SubtypeFilter::Any {
                return Err(LoweringError::Unsupported("v2:filter:too-many-subtypes"));
            }
            for &sf in &subtype_disjuncts {
                let mut c = base;
                c.subtypes = sf;
                expanded.push(c);
            }
        }
        coalesce_disjunctive_clauses(expanded)
    };

    let final_clauses = if keyword_disjuncts.is_empty() {
        after_subtypes
    } else if after_subtypes.len().saturating_mul(keyword_disjuncts.len()) > 4 {
        return Err(LoweringError::Unsupported("v2:filter:double-disjunction"));
    } else {
        let mut expanded = Vec::with_capacity(after_subtypes.len() * keyword_disjuncts.len());
        for base in after_subtypes {
            for &atom in &keyword_disjuncts {
                expanded.push(apply_required_keyword_atom(base, atom)?);
            }
        }
        coalesce_disjunctive_clauses(expanded)
    };

    EngineObjectFilter::any_of(&final_clauses)
        .ok_or(LoweringError::Unsupported("v2:filter:pred:any-of-arity"))
}

/// Extract a single `FilterPredicate::OfChosenPlayer(player)` qualifier from `filter`,
/// returning the cleaned filter alongside the choosing player if present.
///
/// Leaves `filter` untouched and returns `None` if multiple distinct `OfChosenPlayer`
/// predicates exist so downstream lowering fails closed.
// Exported for zone-operation and mutation prompt-selection callers.
#[allow(dead_code)]
#[must_use]
pub(crate) fn split_of_chosen_player(
    filter: &v2::ObjectFilter,
) -> (v2::ObjectFilter, Option<v2::PlayerRef>) {
    let mut chosen: Option<v2::PlayerRef> = None;
    for pred in &filter.predicates {
        if let v2::FilterPredicate::OfChosenPlayer(player)
        | v2::FilterPredicate::OfPlayerChoice(player) = pred
        {
            if let Some(prev) = chosen
                && prev != *player
            {
                return (filter.clone(), None);
            }
            chosen = Some(*player);
        }
    }
    let Some(player) = chosen else {
        return (filter.clone(), None);
    };
    let mut cleaned = filter.clone();
    cleaned.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::OfChosenPlayer(_) | v2::FilterPredicate::OfPlayerChoice(_)
        )
    });
    (cleaned, Some(player))
}

/// Strip `FilterPredicate::AmongPriorCards` from `filter`, returning `(cleaned, true)` when present.
#[must_use]
pub(crate) fn split_among_prior_cards(filter: &v2::ObjectFilter) -> (v2::ObjectFilter, bool) {
    let present = filter
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards));
    if !present {
        return (filter.clone(), false);
    }
    let mut cleaned = filter.clone();
    cleaned
        .predicates
        .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
    (cleaned, true)
}

/// Strip `FilterFlags::AT_RANDOM` from `filter`, returning `(cleaned, true)` when present.
// Exported for zone-operation random-selection callers.
#[allow(dead_code)]
#[must_use]
pub(crate) fn split_at_random(filter: &v2::ObjectFilter) -> (v2::ObjectFilter, bool) {
    if !filter.flags.contains(v2::FilterFlags::AT_RANDOM) {
        return (filter.clone(), false);
    }
    let mut cleaned = filter.clone();
    cleaned.flags.0 &= !v2::FilterFlags::AT_RANDOM.0;
    (cleaned, true)
}

/// Bind `ObjectClause::bound_color_filter` on every clause of `filter` to an active `ColorLoop`
/// slot.
#[allow(dead_code)]
#[must_use]
pub(crate) fn bind_color_loop_filter(
    filter: EngineObjectFilter,
    color_binding: BindingId,
) -> EngineObjectFilter {
    let mut clauses: Vec<ObjectClause> = filter
        .iter_clauses()
        .copied()
        .map(|mut c| {
            c.bound_color_filter = Some(color_binding);
            c
        })
        .collect();
    if clauses.len() == 1 {
        EngineObjectFilter::Clause(clauses.remove(0))
    } else {
        EngineObjectFilter::any_of(&clauses).unwrap_or(filter)
    }
}

/// Lower a [`v2::ObjectFilter`] inside an active `ColorLoop` binding, stripping `OfThatColor`
/// before lowering and setting `ObjectClause::bound_color_filter = Some(color_binding)`.
#[allow(dead_code)]
pub(crate) fn lower_object_filter_with_bound_color(
    filter: &v2::ObjectFilter,
    color_binding: BindingId,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineObjectFilter> {
    let has_that_color = filter
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::OfThatColor));
    if !has_that_color {
        return lower_object_filter(filter, ctx);
    }
    let mut cleaned = filter.clone();
    cleaned
        .predicates
        .retain(|p| !matches!(p, v2::FilterPredicate::OfThatColor));
    let lowered = lower_object_filter(&cleaned, ctx)?;
    Ok(bind_color_loop_filter(lowered, color_binding))
}

/// Map a non-controller target chooser [`v2::PlayerRef`] (from `OfPlayerChoice` / `OfChosenPlayer`)
/// into an engine [`TargetChooser`] for `TargetSlotSpec.chooser`.
#[allow(dead_code)]
#[must_use]
pub(crate) const fn lower_target_chooser(player: v2::PlayerRef) -> Option<TargetChooser> {
    match player {
        v2::PlayerRef::AnyOpponent
        | v2::PlayerRef::EachOpponent
        | v2::PlayerRef::TargetOpponent => Some(TargetChooser::Opponent),
        v2::PlayerRef::ThatPlayer
        | v2::PlayerRef::ActivePlayer
        | v2::PlayerRef::AttackingPlayer
        | v2::PlayerRef::DefendingPlayer
        | v2::PlayerRef::EnchantedPlayer
        | v2::PlayerRef::TargetPlayer
        | v2::PlayerRef::ItsController
        | v2::PlayerRef::ItsOwner => Some(TargetChooser::RelatedPlayer),
        _ => None,
    }
}

fn is_empty_relational_subject(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f)
            if f.is_empty()
    )
}

fn match_total_power_bound(bound: &v2::StatBound) -> Option<(ast::CompareOp, &v2::ValueExpr)> {
    if bound.stat != ast::StatKind::Power {
        return None;
    }
    let v2::ValueExpr::Add(a, b) = bound.value.as_ref() else {
        return None;
    };
    let is_power_sum = |e: &v2::ValueExpr| {
        matches!(
            e,
            v2::ValueExpr::AggregateStat {
                op: v2::AggregateOp::Sum,
                stat: ast::StatKind::Power,
                filter,
            } if filter.is_empty()
        )
    };
    if is_power_sum(b) {
        Some((bound.op, a.as_ref()))
    } else if is_power_sum(a) {
        Some((bound.op, b.as_ref()))
    } else {
        None
    }
}

fn push_total_power_constraint(
    op: ast::CompareOp,
    val_expr: EngineValueExpr,
    constraints: &mut Vec<TargetRelationConstraint>,
) -> bool {
    let constraint = match op {
        ast::CompareOp::Le => TargetRelationConstraint::MaxTotalPower(Box::new(val_expr)),
        ast::CompareOp::Lt => {
            TargetRelationConstraint::MaxTotalPower(Box::new(EngineValueExpr::Sub(
                Box::new(val_expr),
                Box::new(EngineValueExpr::literal(RulesInteger::from(1i64))),
            )))
        }
        ast::CompareOp::Ge => TargetRelationConstraint::MinTotalPower(Box::new(val_expr)),
        ast::CompareOp::Gt => {
            TargetRelationConstraint::MinTotalPower(Box::new(EngineValueExpr::Add(
                Box::new(val_expr),
                Box::new(EngineValueExpr::literal(RulesInteger::from(1i64))),
            )))
        }
        ast::CompareOp::Eq => return false,
    };
    if !constraints.contains(&constraint) {
        constraints.push(constraint);
    }
    true
}

fn extract_multi_target_flag_and_pred_constraints(
    cleaned: &mut v2::ObjectFilter,
    constraints: &mut Vec<TargetRelationConstraint>,
) {
    let mut push_unique = |c: TargetRelationConstraint| {
        if !constraints.contains(&c) {
            constraints.push(c);
        }
    };
    if cleaned.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
        cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
        push_unique(TargetRelationConstraint::DifferentNames);
    }
    cleaned.predicates.retain(|pred| match pred {
        v2::FilterPredicate::SameController => {
            push_unique(TargetRelationConstraint::SameController);
            false
        }
        v2::FilterPredicate::ControlledByDifferentPlayers => {
            push_unique(TargetRelationConstraint::DifferentControllers);
            false
        }
        v2::FilterPredicate::SharesAllCardTypes => {
            push_unique(TargetRelationConstraint::SharedCardType);
            false
        }
        v2::FilterPredicate::SharesPropertyWith {
            property,
            reference,
            negated,
        } if is_empty_relational_subject(reference) => match (*property, *negated) {
            (v2::SharedProperty::Name, true) => {
                push_unique(TargetRelationConstraint::DifferentNames);
                false
            }
            (v2::SharedProperty::ManaValue, true) => {
                push_unique(TargetRelationConstraint::DifferentManaValues);
                false
            }
            (v2::SharedProperty::CardType | v2::SharedProperty::PermanentType, true) => {
                push_unique(TargetRelationConstraint::DifferentCardTypes);
                false
            }
            (v2::SharedProperty::CardType | v2::SharedProperty::PermanentType, false) => {
                push_unique(TargetRelationConstraint::SharedCardType);
                false
            }
            (v2::SharedProperty::CreatureType, true) => {
                push_unique(TargetRelationConstraint::NoSharedCreatureType);
                false
            }
            _ => true,
        },
        _ => true,
    });
}

/// Extract cross-target relation predicates (`SameController`, `ControlledByDifferentPlayers`,
/// `DifferentNames`, `DifferentManaValues`, `DifferentCardTypes`, `SharedCardType`, and
/// constant/`X` `MaxTotalPower`/`MinTotalPower`) from a multi-target [`v2::ObjectFilter`] into
/// [`TargetRelationConstraint`] entries for `MultiTargetSpec.constraints`.
#[allow(dead_code)]
#[must_use]
pub(crate) fn extract_multi_target_constraints(
    filter: &v2::ObjectFilter,
) -> (v2::ObjectFilter, Vec<TargetRelationConstraint>) {
    let mut cleaned = filter.clone();
    let mut constraints = Vec::new();
    extract_multi_target_flag_and_pred_constraints(&mut cleaned, &mut constraints);
    cleaned.stat_bounds.retain(|bound| {
        let Some((op, val)) = match_total_power_bound(bound) else {
            return true;
        };
        let simple = if let Some(n) = lower_value_const(val) {
            Some(EngineValueExpr::literal(RulesInteger::from(i64::from(n))))
        } else if matches!(val, v2::ValueExpr::Var(v2::VarName::X)) {
            Some(EngineValueExpr::EventValue(EventValueKind::ChosenX))
        } else {
            None
        };
        match simple {
            Some(expr) => !push_total_power_constraint(op, expr, &mut constraints),
            None => true,
        }
    });
    (cleaned, constraints)
}

/// Context-aware variant of [`extract_multi_target_constraints`] that also lowers arbitrary
/// dynamic [`v2::ValueExpr`] bounds on `MaxTotalPower` / `MinTotalPower` (e.g. `Moorland Rescuer`).
#[allow(dead_code)]
pub(crate) fn extract_multi_target_constraints_with_ctx(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(v2::ObjectFilter, Vec<TargetRelationConstraint>)> {
    let mut cleaned = filter.clone();
    let mut constraints = Vec::new();
    extract_multi_target_flag_and_pred_constraints(&mut cleaned, &mut constraints);
    let mut remaining_bounds = Vec::with_capacity(cleaned.stat_bounds.len());
    for bound in std::mem::take(&mut cleaned.stat_bounds) {
        if let Some((op, val)) = match_total_power_bound(&bound)
            && op != ast::CompareOp::Eq
        {
            let expr = lower_value_expr(val, ctx)?;
            if push_total_power_constraint(op, expr, &mut constraints) {
                continue;
            }
        }
        remaining_bounds.push(bound);
    }
    cleaned.stat_bounds = remaining_bounds;
    Ok((cleaned, constraints))
}

/// Lower a [`v2::SubjectRef`] into a battlefield-only static [`PermanentSelector`].
pub(crate) fn lower_permanent_selector(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    lower_permanent_selector_with_zone(subject, false, ctx)
}

/// Lower a [`v2::SubjectRef`] into a static [`PermanentSelector`], permitting
/// non-battlefield physical zone scopes (`Hand`, `Graveyard`, `Library`, `Exile`).
///
/// Only callers whose static effect is evaluated and enforced for non-battlefield
/// objects by the engine should call this helper.
pub(crate) fn lower_zoned_permanent_selector(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    lower_permanent_selector_with_zone(subject, true, ctx)
}

fn lower_permanent_selector_with_zone(
    subject: &v2::SubjectRef,
    allow_non_battlefield: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    match subject {
        v2::SubjectRef::SelfObject
        | v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::ThatSource,
        ) => Ok(PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..PermanentSelector::default()
        }),
        v2::SubjectRef::BothPairedCreatures
        | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThoseCreatures) => Ok(PermanentSelector {
            controller: ControllerSelector::SourcePair,
            ..PermanentSelector::default()
        }),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EquippedCreature | v2::AnaphoraRef::EnchantedCreature,
        ) => Ok(PermanentSelector {
            attached_to_source: true,
            required_types: BTreeSet::from([CardType::Creature]),
            ..PermanentSelector::default()
        }),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedPermanent) => Ok(PermanentSelector {
            attached_to_source: true,
            ..PermanentSelector::default()
        }),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => Ok(PermanentSelector {
            controller: ControllerSelector::EntryChosenPermanent,
            ..PermanentSelector::default()
        }),
        v2::SubjectRef::Each(filter)
        | v2::SubjectRef::All(filter)
        | v2::SubjectRef::Group(filter) => {
            lower_filter_to_permanent_selector(filter, allow_non_battlefield, ctx)
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. }
            if !parts.is_empty() =>
        {
            let mut branches = Vec::with_capacity(parts.len());
            for part in parts {
                branches.push(lower_permanent_selector_with_zone(
                    part,
                    allow_non_battlefield,
                    ctx,
                )?);
            }
            let first_scope = branches[0].zone_scope;
            let combined_scope = if branches.iter().all(|b| b.zone_scope == first_scope) {
                first_scope
            } else if allow_non_battlefield {
                let mut mask = 0u8;
                for b in &branches {
                    mask |= selector_zone_scope_bits(b.zone_scope);
                }
                SelectorZoneScope::MultiZone {
                    zones: mask,
                    owner: ControllerSelector::Any,
                }
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:selector:non-battlefield-zone",
                ));
            };
            if branches.len() == 1 {
                Ok(branches.remove(0))
            } else {
                Ok(PermanentSelector {
                    zone_scope: combined_scope,
                    any_of: branches,
                    ..PermanentSelector::default()
                })
            }
        }
        _ => Err(LoweringError::Unsupported(
            "v2:selector:unsupported-subject",
        )),
    }
}

fn apply_excluded_subject_to_selector(
    sel: &mut PermanentSelector,
    subj: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    match subj {
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource) => {
            sel.exclude_source = true;
            Ok(())
        }
        v2::SubjectRef::Group(ex) | v2::SubjectRef::All(ex) | v2::SubjectRef::Each(ex) => {
            if is_basic_land_only_filter(ex) && sel.any_of.is_empty() {
                sel.any_of = vec![
                    PermanentSelector {
                        zone_scope: sel.zone_scope,
                        forbidden_types: BTreeSet::from([CardType::Land]),
                        ..PermanentSelector::default()
                    },
                    PermanentSelector {
                        zone_scope: sel.zone_scope,
                        required_types: BTreeSet::from([CardType::Land]),
                        forbidden_supertypes: BTreeSet::from([Supertype::Basic]),
                        ..PermanentSelector::default()
                    },
                ];
                return Ok(());
            }
            apply_excluded_group_to_selector(sel, ex, ctx)
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. }
            if !parts.is_empty() =>
        {
            for part in parts {
                apply_excluded_subject_to_selector(sel, part, ctx)?;
            }
            Ok(())
        }
        _ => Err(LoweringError::Unsupported(
            "v2:selector:unsupported-predicate",
        )),
    }
}

fn apply_excluded_group_to_selector(
    sel: &mut PermanentSelector,
    ex: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    let eff_controller = match (ex.controller, sel.controller) {
        (Some(ast::ControllerRelation::You), ControllerSelector::SourceController) => None,
        (
            Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents),
            ControllerSelector::Opponents,
        ) => None,
        (Some(ast::ControllerRelation::NotYou), ControllerSelector::NotSourceController) => None,
        (Some(ast::ControllerRelation::EnchantedPlayer), ControllerSelector::EnchantedPlayer) => {
            None
        }
        (other, _) => other,
    };
    let v2::ObjectFilter {
        all_types: _,
        any_types: _,
        forbidden_types,
        required_supertypes: _,
        forbidden_supertypes,
        subtypes: _,
        subtypes_match_any: _,
        forbidden_subtypes,
        any_colors,
        forbidden_colors,
        color_arity,
        controller: _,
        owner,
        zones,
        combat,
        tapped: _,
        token: _,
        required_keywords: _,
        keywords_match_any: _,
        forbidden_keywords,
        stat_bounds,
        flags: _,
        predicates: _,
        any_permanent: _,
        any_card: _,
        any_card_or_token: _,
        any_spell,
        is_ability,
        is_source: _,
        is_triggered_ability: _,
    } = ex;
    let no_extra = forbidden_types.is_empty()
        && forbidden_supertypes.is_empty()
        && forbidden_subtypes.is_empty()
        && forbidden_colors.is_empty()
        && eff_controller.is_none()
        && owner.is_none()
        && zones.is_empty()
        && forbidden_keywords.is_empty()
        && stat_bounds.is_empty()
        && !ex.flags.contains(v2::FilterFlags::BOTH_COLORS)
        && !*any_spell
        && !*is_ability;
    if !no_extra {
        return Err(LoweringError::Unsupported(
            "v2:selector:unsupported-predicate",
        ));
    }
    let mut guaranteed_types = sel.required_types.clone();
    if sel.any_types.len() == 1 {
        guaranteed_types.extend(sel.any_types.iter().copied());
    }
    let block_type_strip = ex.flags.contains(v2::FilterFlags::ENCHANTED)
        || ex.flags.contains(v2::FilterFlags::EQUIPPED);
    let mut eff_all_types = lower_card_type_set(ex.all_types);
    let mut eff_any_types = lower_card_type_set(ex.any_types);
    if !block_type_strip && !guaranteed_types.is_empty() {
        if !eff_all_types.is_empty() && eff_any_types.is_empty() {
            eff_all_types.retain(|ct| !guaranteed_types.contains(ct));
        } else if !eff_any_types.is_empty()
            && eff_all_types.is_empty()
            && eff_any_types.iter().any(|ct| guaranteed_types.contains(ct))
        {
            eff_any_types.clear();
        }
    }
    let eff_token = if ex.token.is_some() && ex.token == sel.token {
        None
    } else {
        ex.token
    };
    let eff_tapped = match ex.tapped {
        Some(true) if sel.requires_tapped => None,
        Some(false) if sel.requires_untapped => None,
        other => other,
    };
    let has_types = !eff_all_types.is_empty() || !eff_any_types.is_empty();
    let has_supertypes = !ex.required_supertypes.is_empty();
    let has_subs = !ex.subtypes.is_empty();
    let has_colors = !any_colors.is_empty();
    let has_color_arity = color_arity.is_some();
    let has_combat = combat.is_some();
    let has_preds = !ex.predicates.is_empty();
    let has_kws = !ex.required_keywords.is_empty();
    let has_token = eff_token.is_some();
    let has_tapped = eff_tapped.is_some();
    let has_flags = !ex.flags.is_empty();
    let active_axes = u8::from(has_types)
        + u8::from(has_supertypes)
        + u8::from(has_subs)
        + u8::from(has_colors)
        + u8::from(has_color_arity)
        + u8::from(has_combat)
        + u8::from(has_preds)
        + u8::from(has_kws)
        + u8::from(has_token)
        + u8::from(has_tapped)
        + u8::from(has_flags);
    if active_axes != 1 {
        return Err(LoweringError::Unsupported(
            "v2:selector:unsupported-predicate",
        ));
    }
    if has_colors {
        let forb_set = lower_color_set(*any_colors);
        let forb_mask = color_set_bitmask(&forb_set);
        let merged_mask = match sel.color {
            ColorFilter::Any => forb_mask,
            ColorFilter::Lacks(c) => c.bit() | forb_mask,
            ColorFilter::LacksAll(m) => m | forb_mask,
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
        };
        sel.color = if merged_mask.count_ones() == 1 {
            let mut merged_set = forb_set;
            if let ColorFilter::Lacks(c) = sel.color {
                merged_set.insert(c);
            }
            merged_set
                .into_iter()
                .next()
                .map_or(ColorFilter::Any, ColorFilter::Lacks)
        } else {
            ColorFilter::LacksAll(merged_mask)
        };
        return Ok(());
    }
    if let Some(arity) = *color_arity {
        let inverted = match arity {
            ast::ColorArity::Colorless => ColorFilter::Colored,
            ast::ColorArity::Colored => ColorFilter::Colorless,
            ast::ColorArity::Monocolored | ast::ColorArity::Multicolored => {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
        };
        if sel.color != ColorFilter::Any && sel.color != inverted {
            return Err(LoweringError::Unsupported(
                "v2:selector:unsupported-predicate",
            ));
        }
        sel.color = inverted;
        return Ok(());
    }
    if let Some(c) = *combat {
        let inverted = match c {
            ast::CombatState::Attacking => CombatSelector::NotAttacking,
            ast::CombatState::AttackingOrBlocking => CombatSelector::OutsideCombat,
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
        };
        if sel.combat_role.is_some_and(|prev| prev != inverted) {
            return Err(LoweringError::Unsupported(
                "v2:selector:unsupported-predicate",
            ));
        }
        sel.combat_role = Some(inverted);
        return Ok(());
    }
    if has_types {
        if eff_all_types.len() + eff_any_types.len() > 1 && !eff_all_types.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:selector:unsupported-predicate",
            ));
        }
        sel.forbidden_types.extend(eff_all_types);
        sel.forbidden_types.extend(eff_any_types);
        return Ok(());
    }
    if has_supertypes {
        if ex.required_supertypes == ast::SupertypeMask::HISTORIC {
            if sel.historic == Some(true) {
                return Err(LoweringError::Unsupported(
                    "v2:selector:contradictory-historic",
                ));
            }
            sel.historic = Some(false);
            return Ok(());
        }
        if ex.required_supertypes.0.count_ones() != 1 {
            return Err(LoweringError::Unsupported(
                "v2:selector:unsupported-predicate",
            ));
        }
        let _ = lower_supertype_mask(ex.required_supertypes)?;
        sel.forbidden_supertypes
            .extend(lower_supertype_set(ex.required_supertypes));
        return Ok(());
    }
    if has_subs {
        if ex.subtypes.len() > 1 && !ex.subtypes_match_any {
            return Err(LoweringError::Unsupported(
                "v2:selector:conjunctive-subtype-exclude",
            ));
        }
        for raw in &ex.subtypes {
            for sub in resolve_subtype_or_batch(raw, ast::CardTypeMask::EMPTY, ctx)? {
                let sel_sub = single_subtype_to_selector(sub)?;
                if sel_sub == SelectorSubtype::Aura {
                    sel.exclude_auras = true;
                } else {
                    sel.forbidden_subtypes.insert(sel_sub);
                }
            }
        }
        return Ok(());
    }
    if has_kws {
        if let [kw] = ex.required_keywords.as_slice() {
            sel.forbidden_keywords
                .insert(lower_filter_keyword_plain(*kw)?);
            return Ok(());
        }
        if ex.keywords_match_any && !ex.required_keywords.is_empty() {
            for &kw in &ex.required_keywords {
                sel.forbidden_keywords
                    .insert(lower_filter_keyword_plain(kw)?);
            }
            return Ok(());
        }
        return Err(LoweringError::Unsupported(
            "v2:selector:unsupported-predicate",
        ));
    }
    if let Some(tok) = eff_token {
        let want = !tok;
        if sel.token.is_some_and(|prev| prev != want) {
            return Err(LoweringError::Unsupported(
                "v2:selector:unsupported-predicate",
            ));
        }
        sel.token = Some(want);
        return Ok(());
    }
    if let Some(tap) = eff_tapped {
        if tap {
            if sel.requires_tapped {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            sel.requires_untapped = true;
        } else {
            if sel.requires_untapped {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            sel.requires_tapped = true;
        }
        return Ok(());
    }
    if has_flags {
        if ex.flags == v2::FilterFlags::EXCLUDE_SELF {
            sel.exclude_source = true;
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::ATTACKED_THIS_TURN {
            if sel.attacked_this_turn == Some(true) {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            sel.attacked_this_turn = Some(false);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::IS_COMMANDER {
            if sel.commander == Some(true) {
                return Err(LoweringError::Unsupported(
                    "v2:selector:contradictory-commander",
                ));
            }
            sel.commander = Some(false);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::NOT_COMMANDER {
            if sel.commander == Some(false) {
                return Err(LoweringError::Unsupported(
                    "v2:selector:contradictory-commander",
                ));
            }
            sel.commander = Some(true);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::FACE_DOWN {
            if sel.face_down == Some(true) {
                return Err(LoweringError::Unsupported("v2:selector:contradictory-face"));
            }
            sel.face_down = Some(false);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::FACE_UP {
            if sel.face_down == Some(false) {
                return Err(LoweringError::Unsupported("v2:selector:contradictory-face"));
            }
            sel.face_down = Some(true);
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::WITH_ANY_COUNTER {
            if sel.any_counter {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            sel.without_counters = true;
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::WITHOUT_COUNTERS {
            if sel.without_counters {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            sel.any_counter = true;
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::ENCHANTED {
            if sel.requires_enchanted {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            sel.forbids_enchanted = true;
            return Ok(());
        }
        if ex.flags == v2::FilterFlags::EQUIPPED {
            if sel.equipped_by_at_least > 0 {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            sel.forbids_equipped = true;
            return Ok(());
        }
        return Err(LoweringError::Unsupported(
            "v2:selector:unsupported-predicate",
        ));
    }
    if has_preds {
        match ex.predicates.as_slice() {
            [v2::FilterPredicate::HasCounterKind(v2::CounterKind::Any)] => {
                if sel.any_counter {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.without_counters = true;
                return Ok(());
            }
            [v2::FilterPredicate::HasCounterKind(kind)] => {
                let engine_kind = lower_counter_kind(kind)?;
                if sel.forbidden_counter_kind.is_some()
                    && sel.forbidden_counter_kind != Some(engine_kind)
                {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.forbidden_counter_kind = Some(engine_kind);
                return Ok(());
            }
            [v2::FilterPredicate::HasNamedAbility(kw)] => {
                sel.forbidden_keywords
                    .insert(lower_filter_keyword_plain(*kw)?);
                return Ok(());
            }
            [v2::FilterPredicate::NamedSelf] => {
                if sel.name != NameFilter::Any && sel.name != NameFilter::DifferentFromSource {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.name = NameFilter::DifferentFromSource;
                return Ok(());
            }
            [v2::FilterPredicate::Named(name)] if name.is_empty() => {
                sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::HAS_NO_NAME);
                return Ok(());
            }
            [v2::FilterPredicate::CouldNotAttack] => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::COULD_ATTACK_THIS_TURN);
                return Ok(());
            }
            [v2::FilterPredicate::HasManaAbility] => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::WITHOUT_MANA_ABILITY);
                return Ok(());
            }
            [v2::FilterPredicate::NotManaAbility] => {
                sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::HAS_MANA_ABILITY);
                return Ok(());
            }
            [v2::FilterPredicate::ManaValueOfChosenQuality] => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::MANA_VALUE_OTHER_THAN_CHOSEN);
                return Ok(());
            }
            [v2::FilterPredicate::Named(name)] if name.eq_ignore_ascii_case(ctx.face_name) => {
                if sel.name == NameFilter::Any || sel.name == NameFilter::DifferentFromSource {
                    sel.name = NameFilter::DifferentFromSource;
                    return Ok(());
                }
                if sel.forbidden_name.is_none()
                    || sel.forbidden_name.as_deref() == Some(name.as_str())
                {
                    sel.forbidden_name = Some(name.clone());
                    return Ok(());
                }
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            [v2::FilterPredicate::Named(name)] => {
                if sel.forbidden_name.is_some()
                    && sel.forbidden_name.as_deref() != Some(name.as_str())
                {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.forbidden_name = Some(name.clone());
                return Ok(());
            }
            [v2::FilterPredicate::AnyOf(branches)] if !branches.is_empty() => {
                for branch in branches {
                    apply_excluded_group_to_selector(sel, branch, ctx)?;
                }
                return Ok(());
            }
            _ => {}
        }
    }
    Err(LoweringError::Unsupported(
        "v2:selector:unsupported-predicate",
    ))
}

fn lower_selector_power_anchor(
    expr: &v2::ValueExpr,
    ctx: &LowerCtx<'_>,
) -> Option<DynamicStatAnchor> {
    if let v2::ValueExpr::ObjectStat { subject, .. } = expr
        && !matches!(
            subject.as_ref(),
            v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
        )
    {
        return None;
    }
    let anchor = lower_dynamic_stat_anchor(expr, ctx)?;
    match anchor {
        DynamicStatAnchor::SourcePower
        | DynamicStatAnchor::SourceToughness
        | DynamicStatAnchor::ControllerHandSize
        | DynamicStatAnchor::ControllerGraveyardCount
        | DynamicStatAnchor::ControllerControlledCount(_)
        | DynamicStatAnchor::ControllerLandSubtypeCount(_)
        | DynamicStatAnchor::ControllerSubtypeCount(_)
        | DynamicStatAnchor::ObjectControllerGraveyardCount
        | DynamicStatAnchor::ObjectControllerControlledCount(_) => Some(anchor),
        _ => None,
    }
}

const ALL_NON_BATTLEFIELD_ZONES: u8 = SelectorZoneScope::ZONE_HAND
    | SelectorZoneScope::ZONE_GRAVEYARD
    | SelectorZoneScope::ZONE_LIBRARY
    | SelectorZoneScope::ZONE_EXILE
    | SelectorZoneScope::ZONE_STACK
    | SelectorZoneScope::ZONE_COMMAND;

const fn selector_zone_scope_bits(scope: SelectorZoneScope) -> u8 {
    match scope {
        SelectorZoneScope::Battlefield => SelectorZoneScope::ZONE_BATTLEFIELD,
        SelectorZoneScope::Hand(_) => SelectorZoneScope::ZONE_HAND,
        SelectorZoneScope::Graveyard(_) => SelectorZoneScope::ZONE_GRAVEYARD,
        SelectorZoneScope::Library(_) => SelectorZoneScope::ZONE_LIBRARY,
        SelectorZoneScope::Exile(_) => SelectorZoneScope::ZONE_EXILE,
        SelectorZoneScope::Stack(_) => SelectorZoneScope::ZONE_STACK,
        SelectorZoneScope::NonBattlefield(_) => ALL_NON_BATTLEFIELD_ZONES,
        SelectorZoneScope::MultiZone { zones, .. } => zones,
    }
}

fn lower_selector_zone_owner(owner: v2::ZoneOwner) -> LowerResult<ControllerSelector> {
    match owner {
        v2::ZoneOwner::You => Ok(ControllerSelector::SourceController),
        v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => Ok(ControllerSelector::Opponents),
        v2::ZoneOwner::EnchantedPlayer => Ok(ControllerSelector::EnchantedPlayer),
        v2::ZoneOwner::Default
        | v2::ZoneOwner::Any
        | v2::ZoneOwner::All
        | v2::ZoneOwner::EachPlayer
        | v2::ZoneOwner::TheirOwners
        | v2::ZoneOwner::ItsOwner => Ok(ControllerSelector::Any),
        _ => Err(LoweringError::Unsupported(
            "v2:selector:non-battlefield-zone",
        )),
    }
}

fn lower_selector_zone_bit(zone: v2::ZoneKind) -> LowerResult<u8> {
    match zone {
        v2::ZoneKind::Battlefield => Ok(SelectorZoneScope::ZONE_BATTLEFIELD),
        v2::ZoneKind::Hand => Ok(SelectorZoneScope::ZONE_HAND),
        v2::ZoneKind::Graveyard => Ok(SelectorZoneScope::ZONE_GRAVEYARD),
        v2::ZoneKind::Library => Ok(SelectorZoneScope::ZONE_LIBRARY),
        v2::ZoneKind::Exile => Ok(SelectorZoneScope::ZONE_EXILE),
        v2::ZoneKind::Stack => Ok(SelectorZoneScope::ZONE_STACK),
        v2::ZoneKind::CommandZone => Ok(SelectorZoneScope::ZONE_COMMAND),
        _ => Err(LoweringError::Unsupported(
            "v2:selector:non-battlefield-zone",
        )),
    }
}

fn lower_non_battlefield_zone_scope(zones: &[v2::ZoneRef]) -> LowerResult<SelectorZoneScope> {
    if zones.is_empty() || zones.iter().all(|z| z.zone == v2::ZoneKind::Battlefield) {
        return Ok(SelectorZoneScope::Battlefield);
    }
    if let [zr] = zones {
        let owner_ctrl = lower_selector_zone_owner(zr.owner)?;
        return match zr.zone {
            v2::ZoneKind::Hand => Ok(SelectorZoneScope::Hand(owner_ctrl)),
            v2::ZoneKind::Graveyard => Ok(SelectorZoneScope::Graveyard(owner_ctrl)),
            v2::ZoneKind::Library => Ok(SelectorZoneScope::Library(owner_ctrl)),
            v2::ZoneKind::Exile => Ok(SelectorZoneScope::Exile(owner_ctrl)),
            v2::ZoneKind::Stack => Ok(SelectorZoneScope::Stack(owner_ctrl)),
            v2::ZoneKind::CommandZone => Ok(SelectorZoneScope::MultiZone {
                zones: SelectorZoneScope::ZONE_COMMAND,
                owner: owner_ctrl,
            }),
            _ => Err(LoweringError::Unsupported(
                "v2:selector:non-battlefield-zone",
            )),
        };
    }
    let mut mask = 0u8;
    let mut common_owner: Option<ControllerSelector> = None;
    for zr in zones {
        mask |= lower_selector_zone_bit(zr.zone)?;
        let owner_ctrl = lower_selector_zone_owner(zr.owner)?;
        match common_owner {
            None => common_owner = Some(owner_ctrl),
            Some(prev) if prev == owner_ctrl => {}
            Some(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:selector:non-battlefield-zone",
                ));
            }
        }
    }
    Ok(SelectorZoneScope::MultiZone {
        zones: mask,
        owner: common_owner.unwrap_or(ControllerSelector::Any),
    })
}

pub(crate) fn lower_filter_to_permanent_selector(
    filter: &v2::ObjectFilter,
    allow_non_battlefield: bool,
    ctx: &LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    if filter.is_ability {
        return Err(LoweringError::Unsupported("v2:selector:non-permanent"));
    }
    let mut consumed_not_on_battlefield = false;
    let mut consumed_not_on_battlefield_or_stack = false;
    let zone_scope = if filter.any_spell {
        if !allow_non_battlefield {
            return Err(LoweringError::Unsupported("v2:selector:non-permanent"));
        }
        if !filter.zones.is_empty() && !filter.zones.iter().all(|z| z.zone == v2::ZoneKind::Stack) {
            return Err(LoweringError::Unsupported(
                "v2:selector:non-battlefield-zone",
            ));
        }
        let spell_ctrl = match filter.controller {
            Some(ast::ControllerRelation::You) => ControllerSelector::SourceController,
            Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents) => {
                ControllerSelector::Opponents
            }
            Some(ast::ControllerRelation::EnchantedPlayer) => ControllerSelector::EnchantedPlayer,
            Some(ast::ControllerRelation::ChosenPlayer) => ControllerSelector::ChosenPlayer,
            Some(ast::ControllerRelation::ThatPlayer)
                if ctx.source_has_player_choice
                    && !ctx.is_spell_body
                    && !ctx.in_trigger
                    && !ctx.in_loop_player =>
            {
                ControllerSelector::ChosenPlayer
            }
            Some(ast::ControllerRelation::OwnerYou) => ControllerSelector::OwnerIsSourceController,
            Some(ast::ControllerRelation::OwnerOpponent) => ControllerSelector::OwnerIsOpponent,
            None => ControllerSelector::Any,
            Some(_) => return Err(LoweringError::Unsupported("v2:selector:controller")),
        };
        SelectorZoneScope::Stack(spell_ctrl)
    } else if filter.flags.contains(v2::FilterFlags::NOT_ON_BATTLEFIELD) {
        if !allow_non_battlefield {
            return Err(LoweringError::Unsupported(
                "v2:selector:non-battlefield-zone",
            ));
        }
        if !filter.zones.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:selector:non-battlefield-zone",
            ));
        }
        consumed_not_on_battlefield = true;
        match filter.owner {
            Some(ast::ControllerRelation::You | ast::ControllerRelation::OwnerYou) => {
                SelectorZoneScope::NonBattlefield(OwnerSelector::SourceController)
            }
            Some(
                ast::ControllerRelation::Opponent
                | ast::ControllerRelation::Opponents
                | ast::ControllerRelation::OwnerOpponent,
            ) => SelectorZoneScope::NonBattlefield(OwnerSelector::Opponents),
            None => SelectorZoneScope::MultiZone {
                zones: ALL_NON_BATTLEFIELD_ZONES,
                owner: ControllerSelector::Any,
            },
            Some(_) => return Err(LoweringError::Unsupported("v2:selector:owner")),
        }
    } else if filter
        .predicates
        .contains(&v2::FilterPredicate::NotOnBattlefieldOrStack)
    {
        if !allow_non_battlefield {
            return Err(LoweringError::Unsupported(
                "v2:selector:non-battlefield-zone",
            ));
        }
        if !filter.zones.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:selector:non-battlefield-zone",
            ));
        }
        consumed_not_on_battlefield_or_stack = true;
        let owner = match filter.owner {
            Some(ast::ControllerRelation::You | ast::ControllerRelation::OwnerYou) => {
                ControllerSelector::SourceController
            }
            Some(
                ast::ControllerRelation::Opponent
                | ast::ControllerRelation::Opponents
                | ast::ControllerRelation::OwnerOpponent,
            ) => ControllerSelector::Opponents,
            None => ControllerSelector::Any,
            Some(_) => return Err(LoweringError::Unsupported("v2:selector:owner")),
        };
        SelectorZoneScope::MultiZone {
            zones: SelectorZoneScope::ZONE_HAND
                | SelectorZoneScope::ZONE_GRAVEYARD
                | SelectorZoneScope::ZONE_LIBRARY
                | SelectorZoneScope::ZONE_EXILE
                | SelectorZoneScope::ZONE_COMMAND,
            owner,
        }
    } else if allow_non_battlefield {
        lower_non_battlefield_zone_scope(&filter.zones)?
    } else {
        if filter
            .zones
            .iter()
            .any(|z| z.zone != v2::ZoneKind::Battlefield)
        {
            return Err(LoweringError::Unsupported(
                "v2:selector:non-battlefield-zone",
            ));
        }
        SelectorZoneScope::Battlefield
    };

    let mut any_types = lower_card_type_set(filter.any_types);
    let required_types = lower_card_type_set(filter.all_types);
    if filter.any_permanent
        && required_types.is_empty()
        && any_types.is_empty()
        && zone_scope != SelectorZoneScope::Battlefield
    {
        any_types.extend([
            CardType::Artifact,
            CardType::Battle,
            CardType::Creature,
            CardType::Enchantment,
            CardType::Land,
            CardType::Planeswalker,
        ]);
    }

    let mut sel = PermanentSelector {
        zone_scope,
        // Card types.
        required_types,
        any_types,
        forbidden_types: lower_card_type_set(filter.forbidden_types),
        ..Default::default()
    };

    // Supertypes (including `HISTORIC`).
    if (filter.required_supertypes.0 & ast::SupertypeMask::HISTORIC.0) != 0 {
        sel.historic = Some(true);
    }
    if (filter.forbidden_supertypes.0 & ast::SupertypeMask::HISTORIC.0) != 0 {
        if sel.historic == Some(true) {
            return Err(LoweringError::Unsupported(
                "v2:selector:contradictory-historic",
            ));
        }
        sel.historic = Some(false);
    }
    // Validate supertype bits so unknown bits fail closed cleanly.
    let _ = lower_supertype_mask(filter.required_supertypes)?;
    let _ = lower_supertype_mask(filter.forbidden_supertypes)?;
    sel.required_supertypes = lower_supertype_set(filter.required_supertypes);
    sel.forbidden_supertypes = lower_supertype_set(filter.forbidden_supertypes);

    // Subtypes (full conjunctive, disjunctive, and forbidden support, plus CR 700.12 Outlaw batching).
    let type_hint = filter.all_types.union(filter.any_types);
    let mut effective_match_any = filter.subtypes_match_any;
    for raw in &filter.subtypes {
        if raw.eq_ignore_ascii_case("ring-bearer")
            && (filter.subtypes.len() == 1 || !filter.subtypes_match_any)
        {
            sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::IS_RING_BEARER);
            continue;
        }
        let expanded = resolve_subtype_or_batch(raw, type_hint, ctx)?;
        if expanded.len() > 1 {
            if filter.subtypes.len() == 1 || filter.subtypes_match_any {
                effective_match_any = true;
            } else {
                return Err(LoweringError::Unsupported("v2:filter:unknown-subtype"));
            }
        }
        for sub in expanded {
            let sel_sub = single_subtype_to_selector(sub)?;
            if effective_match_any {
                sel.any_subtypes.insert(sel_sub);
            } else {
                sel.required_subtypes.insert(sel_sub);
            }
        }
    }
    for raw in &filter.forbidden_subtypes {
        for sub in resolve_subtype_or_batch(raw, type_hint, ctx)? {
            let sel_sub = single_subtype_to_selector(sub)?;
            if sel_sub == SelectorSubtype::Aura {
                sel.exclude_auras = true;
            } else {
                sel.forbidden_subtypes.insert(sel_sub);
            }
        }
    }

    // Colors.
    if filter.flags.contains(v2::FilterFlags::BOTH_COLORS) && filter.any_colors.0.count_ones() >= 2
    {
        return Err(LoweringError::Unsupported("v2:selector:both-colors"));
    }
    sel.color = lower_selector_color(
        filter.any_colors,
        filter.forbidden_colors,
        filter.color_arity,
    )?;

    // Controller and owner.
    if let Some(rel) = filter.controller {
        sel.controller = match rel {
            ast::ControllerRelation::You => ControllerSelector::SourceController,
            ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents => {
                ControllerSelector::Opponents
            }
            ast::ControllerRelation::NotYou => ControllerSelector::NotSourceController,
            ast::ControllerRelation::EnchantedPlayer => ControllerSelector::EnchantedPlayer,
            ast::ControllerRelation::ChosenPlayer => ControllerSelector::ChosenPlayer,
            ast::ControllerRelation::ThatPlayer
                if ctx.source_has_player_choice
                    && !ctx.is_spell_body
                    && !ctx.in_trigger
                    && !ctx.in_loop_player =>
            {
                ControllerSelector::ChosenPlayer
            }
            ast::ControllerRelation::OwnerYou => ControllerSelector::OwnerIsSourceController,
            ast::ControllerRelation::OwnerOpponent => ControllerSelector::OwnerIsOpponent,
            _ => return Err(LoweringError::Unsupported("v2:selector:controller")),
        };
    }
    if let Some(rel) = filter.owner {
        sel.owner = Some(match rel {
            ast::ControllerRelation::You | ast::ControllerRelation::OwnerYou => {
                OwnerSelector::SourceController
            }
            ast::ControllerRelation::Opponent
            | ast::ControllerRelation::Opponents
            | ast::ControllerRelation::OwnerOpponent => OwnerSelector::Opponents,
            _ => return Err(LoweringError::Unsupported("v2:selector:owner")),
        });
    }

    // Combat, tap, and token state.
    let mut pending_blocking_or_blocked_by = false;
    if let Some(combat) = filter.combat {
        if combat == ast::CombatState::BlockingOrBlockedBy {
            pending_blocking_or_blocked_by = true;
        } else {
            sel.combat_role = Some(lower_combat_selector(combat)?);
        }
    }
    match filter.tapped {
        Some(true) => sel.requires_tapped = true,
        Some(false) => sel.requires_untapped = true,
        None => {}
    }
    sel.token = filter.token;

    // Keywords.
    if filter.keywords_match_any {
        for &kw in &filter.required_keywords {
            sel.any_required_keywords
                .insert(lower_filter_keyword_plain(kw)?);
        }
    } else {
        let is_aura_selector = filter
            .subtypes
            .iter()
            .any(|s| s.eq_ignore_ascii_case("aura"));
        for &kw in &filter.required_keywords {
            if kw == v2::KeywordKind::Toxic {
                sel.requires_toxic = true;
            } else if kw == v2::KeywordKind::Flying {
                sel.requires_flying = true;
            } else if kw == v2::KeywordKind::Enchant && is_aura_selector {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::HAS_ENCHANT_CREATURE);
            } else {
                let ab = lower_filter_keyword_plain(kw)?;
                if sel.required_keyword.is_none() || sel.required_keyword == Some(ab) {
                    sel.required_keyword = Some(ab);
                } else if sel.extra_required_keyword.is_none()
                    || sel.extra_required_keyword == Some(ab)
                {
                    sel.extra_required_keyword = Some(ab);
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:too-many-required-keywords",
                    ));
                }
            }
        }
    }
    for &kw in &filter.forbidden_keywords {
        sel.forbidden_keywords
            .insert(lower_filter_keyword_plain(kw)?);
    }

    // Stat bounds (static numeric bounds + toughness > power).
    for bound in &filter.stat_bounds {
        if let v2::ValueExpr::ObjectStat {
            subject,
            stat: rhs_stat,
        } = bound.value.as_ref()
            && matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
            )
            && ((bound.stat == ast::StatKind::Toughness
                && bound.op == ast::CompareOp::Gt
                && *rhs_stat == ast::StatKind::Power)
                || (bound.stat == ast::StatKind::Power
                    && bound.op == ast::CompareOp::Lt
                    && *rhs_stat == ast::StatKind::Toughness))
        {
            sel.toughness_greater_than_power = true;
            continue;
        }
        if let v2::ValueExpr::ObjectStat {
            subject,
            stat: ast::StatKind::Power,
        } = bound.value.as_ref()
            && matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
            )
            && bound.stat == ast::StatKind::Power
            && bound.op == ast::CompareOp::Gt
            && !ctx.has_object_target
            && !ctx.has_spell_target
            && !ctx.attached_host_antecedent
            && ctx.last_moved_binding.is_none()
            && !ctx.trigger_has_object_subject
            && !ctx.self_antecedent
        {
            sel.extra_flags = sel
                .extra_flags
                .union(ObjectFilterFlags::POWER_GREATER_THAN_BASE);
            continue;
        }
        let Some(n) = lower_value_const(bound.value.as_ref()) else {
            if bound.stat == ast::StatKind::Power
                && sel.power_anchor.is_none()
                && let Some(anchor) = lower_selector_power_anchor(bound.value.as_ref(), ctx)
            {
                sel.power_anchor = Some((lower_compare_op(bound.op), anchor));
                continue;
            }
            return Err(LoweringError::Unsupported("v2:selector:dynamic-stat-bound"));
        };
        let n64 = i64::from(n);
        match (bound.stat, bound.op) {
            (ast::StatKind::Power, ast::CompareOp::Ge) => sel.min_power = Some(n64),
            (ast::StatKind::Power, ast::CompareOp::Gt) => {
                sel.min_power = Some(n64.saturating_add(1));
            }
            (ast::StatKind::Power, ast::CompareOp::Le) => sel.max_power = Some(n64),
            (ast::StatKind::Power, ast::CompareOp::Lt) => {
                sel.max_power = Some(n64.saturating_sub(1));
            }
            (ast::StatKind::Power, ast::CompareOp::Eq) => {
                sel.min_power = Some(n64);
                sel.max_power = Some(n64);
            }
            (ast::StatKind::Toughness, ast::CompareOp::Ge) => sel.min_toughness = Some(n64),
            (ast::StatKind::Toughness, ast::CompareOp::Gt) => {
                sel.min_toughness = Some(n64.saturating_add(1));
            }
            (ast::StatKind::Toughness, ast::CompareOp::Le) => sel.max_toughness = Some(n64),
            (ast::StatKind::Toughness, ast::CompareOp::Lt) => {
                sel.max_toughness = Some(n64.saturating_sub(1));
            }
            (ast::StatKind::Toughness, ast::CompareOp::Eq) => {
                sel.min_toughness = Some(n64);
                sel.max_toughness = Some(n64);
            }
            (ast::StatKind::ManaValue, ast::CompareOp::Ge) => {
                sel.min_mana_value = Some(
                    u32::try_from(n)
                        .map_err(|_| LoweringError::Unsupported("v2:selector:negative-mv"))?,
                );
            }
            (ast::StatKind::ManaValue, ast::CompareOp::Gt) => {
                let v = n
                    .checked_add(1)
                    .and_then(|x| u32::try_from(x).ok())
                    .ok_or(LoweringError::Unsupported("v2:selector:negative-mv"))?;
                sel.min_mana_value = Some(v);
            }
            (ast::StatKind::ManaValue, ast::CompareOp::Le) => {
                sel.max_mana_value = Some(
                    u32::try_from(n)
                        .map_err(|_| LoweringError::Unsupported("v2:selector:negative-mv"))?,
                );
            }
            (ast::StatKind::ManaValue, ast::CompareOp::Lt) => {
                let v = n
                    .checked_sub(1)
                    .and_then(|x| u32::try_from(x).ok())
                    .ok_or(LoweringError::Unsupported("v2:selector:negative-mv"))?;
                sel.max_mana_value = Some(v);
            }
            (ast::StatKind::ManaValue, ast::CompareOp::Eq) => {
                let v = u32::try_from(n)
                    .map_err(|_| LoweringError::Unsupported("v2:selector:negative-mv"))?;
                sel.min_mana_value = Some(v);
                sel.max_mana_value = Some(v);
            }
            (ast::StatKind::Loyalty, _) => {
                return Err(LoweringError::Unsupported("v2:selector:loyalty-bound"));
            }
        }
    }

    // Flags.
    let mut rem = filter.flags.0;
    let mut take = |bit: v2::FilterFlags| -> bool {
        if (rem & bit.0) != 0 {
            rem &= !bit.0;
            true
        } else {
            false
        }
    };
    if take(v2::FilterFlags::EXCLUDE_SELF) {
        sel.exclude_source = true;
    }
    if take(v2::FilterFlags::ATTACKED_THIS_TURN) {
        sel.attacked_this_turn = Some(true);
    }
    if take(v2::FilterFlags::DEALT_DAMAGE_THIS_TURN) {
        sel.dealt_damage_this_turn = true;
    }
    if take(v2::FilterFlags::ENTERED_THIS_TURN) {
        sel.entered_this_turn = true;
    }
    if take(v2::FilterFlags::MODIFIED) {
        sel.requires_modified = true;
    }
    if take(v2::FilterFlags::EQUIPPED) {
        sel.equipped_by_at_least = sel.equipped_by_at_least.max(1);
    }
    if take(v2::FilterFlags::ENCHANTED) {
        if ctx.source_is_multi_host_aura
            && filter.controller.is_none()
            && filter.owner.is_none()
            && filter.predicates.is_empty()
        {
            sel.attached_to_source = true;
        } else {
            sel.requires_enchanted = true;
        }
    }
    if take(v2::FilterFlags::FACE_DOWN) {
        sel.face_down = Some(true);
    }
    if take(v2::FilterFlags::FACE_UP) {
        if sel.face_down == Some(true) {
            return Err(LoweringError::Unsupported("v2:selector:contradictory-face"));
        }
        sel.face_down = Some(false);
    }
    if take(v2::FilterFlags::IS_COMMANDER) {
        sel.commander = Some(true);
    }
    if take(v2::FilterFlags::NOT_COMMANDER) {
        if sel.commander == Some(true) {
            return Err(LoweringError::Unsupported(
                "v2:selector:contradictory-commander",
            ));
        }
        sel.commander = Some(false);
    }
    if take(v2::FilterFlags::WITH_ANY_COUNTER) {
        sel.any_counter = true;
    }
    if take(v2::FilterFlags::WITHOUT_COUNTERS) {
        sel.without_counters = true;
    }
    if take(v2::FilterFlags::KICKED) {
        sel.kicked = true;
    }
    if take(v2::FilterFlags::SUSPECTED) {
        sel.suspected = true;
    }
    if take(v2::FilterFlags::RENOWNED) {
        sel.renowned = true;
    }
    if take(v2::FilterFlags::HAS_ADVENTURE) {
        sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::HAS_ADVENTURE);
    }
    if take(v2::FilterFlags::TRANSFORMED) {
        sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::TRANSFORMED);
    }
    if take(v2::FilterFlags::HAS_X_IN_MANA_COST) {
        sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::HAS_X_IN_COST);
    }
    if take(v2::FilterFlags::EXILED_WITH_SELF) {
        sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::EXILED_WITH_SELF);
    }
    if take(v2::FilterFlags::GOADED) {
        sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::GOADED);
    }
    if consumed_not_on_battlefield {
        let _ = take(v2::FilterFlags::NOT_ON_BATTLEFIELD);
    }
    let _ = take(v2::FilterFlags::BOTH_COLORS);
    let _ = take(v2::FilterFlags::LKI_PAST_TENSE);
    let _ = take(v2::FilterFlags::EXILED_BY_ACTING_PLAYER);
    if rem != 0 {
        return Err(LoweringError::Unsupported("v2:selector:unsupported-flag"));
    }

    // Predicates.
    for pred in &filter.predicates {
        match pred {
            v2::FilterPredicate::NotOnBattlefieldOrStack
                if consumed_not_on_battlefield_or_stack => {}
            v2::FilterPredicate::AttachedTo(subj)
                if matches!(
                    subj.as_ref(),
                    v2::SubjectRef::SelfObject
                        | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
                ) || (ctx.self_antecedent
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                        )
                    )) =>
            {
                sel.attached_to_source_permanent = true;
            }
            v2::FilterPredicate::AttachedTo(subj)
                if matches!(
                    subj.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::EquippedCreature
                            | v2::AnaphoraRef::EnchantedCreature
                            | v2::AnaphoraRef::EnchantedPermanent
                    )
                ) || (ctx.attached_host_antecedent
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                        )
                    )) =>
            {
                sel.attached_to_source_host = true;
            }
            v2::FilterPredicate::Exclude(_) if is_no_abilities_predicate(pred) => {
                sel.no_abilities = true;
            }
            v2::FilterPredicate::AttachedTo(subj)
                if filter.flags.contains(v2::FilterFlags::ENCHANTED)
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Group(aura_flt)
                            | v2::SubjectRef::All(aura_flt)
                            | v2::SubjectRef::Each(aura_flt)
                            if is_plain_aura_attachment_filter(aura_flt)
                                && matches!(
                                    aura_flt.controller,
                                    None | Some(ast::ControllerRelation::You)
                                )
                    ) =>
            {
                let (v2::SubjectRef::Group(aura_flt)
                | v2::SubjectRef::All(aura_flt)
                | v2::SubjectRef::Each(aura_flt)) = subj.as_ref()
                else {
                    unreachable!("guarded above");
                };
                if aura_flt.controller == Some(ast::ControllerRelation::You) {
                    sel.enchanted_by_controller_aura = true;
                }
            }
            v2::FilterPredicate::Exclude(subj) => {
                apply_excluded_subject_to_selector(&mut sel, subj, ctx)?;
            }
            v2::FilterPredicate::HasCounterKind(ck) => match ck {
                v2::CounterKind::Any => sel.any_counter = true,
                v2::CounterKind::PlusOnePlusOne => sel.plus_one_counter = true,
                v2::CounterKind::MinusOneMinusOne => sel.minus_one_counter = true,
                other => {
                    let kind = lower_counter_kind(other)?;
                    if sel.required_counter_kind.is_some_and(|prev| prev != kind) {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:multiple-counter-kinds",
                        ));
                    }
                    sel.required_counter_kind = Some(kind);
                }
            },
            v2::FilterPredicate::HasNamedAbility(kw) => {
                if *kw == v2::KeywordKind::Toxic {
                    sel.requires_toxic = true;
                } else if *kw == v2::KeywordKind::Flying {
                    sel.requires_flying = true;
                } else {
                    let ab = lower_filter_keyword_plain(*kw)?;
                    if sel.required_keyword.is_none() || sel.required_keyword == Some(ab) {
                        sel.required_keyword = Some(ab);
                    } else if sel.extra_required_keyword.is_none()
                        || sel.extra_required_keyword == Some(ab)
                    {
                        sel.extra_required_keyword = Some(ab);
                    } else {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:too-many-required-keywords",
                        ));
                    }
                }
            }
            v2::FilterPredicate::OfChosenColor => {
                sel.matches_source_entry_color = true;
            }
            v2::FilterPredicate::OfChosenCreatureType
            | v2::FilterPredicate::OfChosenPlaneswalkerType => {
                sel.matches_source_entry_type = true;
            }
            v2::FilterPredicate::OfChosenName => {
                if sel.name != NameFilter::Any && sel.name != NameFilter::MatchesSourceChosenName {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.name = NameFilter::MatchesSourceChosenName;
            }
            v2::FilterPredicate::Alliterative => {
                if sel.name != NameFilter::Any && sel.name != NameFilter::Alliterative {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.name = NameFilter::Alliterative;
            }
            v2::FilterPredicate::WordsInNameCount { count, exact } => {
                let Some(n) = lower_value_const(count).and_then(|v| u8::try_from(v).ok()) else {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                };
                let rule = NameFilter::WordCount {
                    count: n,
                    exact: *exact,
                };
                if sel.name != NameFilter::Any && sel.name != rule {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.name = rule;
            }
            v2::FilterPredicate::LongestNameAmong => {
                sel.longest_name_among_matching = true;
            }
            v2::FilterPredicate::HasBasicLandType
                if sel.land_subtype.is_none() && sel.any_land_subtypes.is_empty() =>
            {
                sel.any_land_subtypes.extend([
                    LandType::Plains,
                    LandType::Island,
                    LandType::Swamp,
                    LandType::Mountain,
                    LandType::Forest,
                ]);
            }
            v2::FilterPredicate::NamedSelf => {
                sel.name = NameFilter::SharesWithSource;
            }
            v2::FilterPredicate::Named(name) => {
                let card_name = EnglishCardName::new(name.clone())
                    .map_err(|_| LoweringError::Unsupported("v2:selector:invalid-name"))?;
                sel.name = NameFilter::Named(card_name);
            }
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::Name,
                reference,
                negated,
            } if matches!(
                reference.as_ref(),
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource)
            ) || (ctx.self_antecedent
                && matches!(
                    reference.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                )) =>
            {
                sel.name = if *negated {
                    NameFilter::DifferentFromSource
                } else {
                    NameFilter::SharesWithSource
                };
            }
            v2::FilterPredicate::OwnedAndControlledByYou => {
                sel.controller = ControllerSelector::SourceController;
                sel.owner = Some(OwnerSelector::SourceController);
            }
            v2::FilterPredicate::NotOwnedByController
                if sel.controller == ControllerSelector::SourceController
                    && (sel.owner.is_none() || sel.owner == Some(OwnerSelector::Opponents)) =>
            {
                sel.owner = Some(OwnerSelector::Opponents);
            }
            v2::FilterPredicate::AnyOf(branches) => {
                if !try_apply_single_axis_any_of_to_selector(&mut sel, branches, ctx)? {
                    if branches.is_empty() || !sel.any_of.is_empty() {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                    let mut lowered_branches = Vec::with_capacity(branches.len());
                    let mut mixed_zone_mask = 0u8;
                    let mut saw_mixed_zones = false;
                    for branch in branches {
                        let mut b_sel =
                            lower_filter_to_permanent_selector(branch, allow_non_battlefield, ctx)?;
                        if branch.zones.is_empty() {
                            b_sel.zone_scope = sel.zone_scope;
                        } else if b_sel.zone_scope != sel.zone_scope {
                            if allow_non_battlefield {
                                saw_mixed_zones = true;
                            } else {
                                return Err(LoweringError::Unsupported(
                                    "v2:selector:non-battlefield-zone",
                                ));
                            }
                        }
                        mixed_zone_mask |= selector_zone_scope_bits(b_sel.zone_scope);
                        lowered_branches.push(b_sel);
                    }
                    if saw_mixed_zones {
                        sel.zone_scope = SelectorZoneScope::MultiZone {
                            zones: mixed_zone_mask,
                            owner: ControllerSelector::Any,
                        };
                    }
                    sel.any_of = lowered_branches;
                }
            }
            v2::FilterPredicate::AttackedOrBlockedThisTurn
                if sel.any_of.is_empty() && sel.zone_scope == SelectorZoneScope::Battlefield =>
            {
                sel.any_of = vec![
                    PermanentSelector {
                        attacked_this_turn: Some(true),
                        ..PermanentSelector::default()
                    },
                    PermanentSelector {
                        blocked_this_turn: Some(true),
                        ..PermanentSelector::default()
                    },
                ];
            }
            v2::FilterPredicate::AttackedPlayerThisTurn(v2::PlayerRef::You)
                if sel.combat_role == Some(CombatSelector::Attacking) =>
            {
                sel.combat_role = Some(CombatSelector::AttackingController);
            }
            v2::FilterPredicate::AttackedPlayerThisTurn(v2::PlayerRef::EnchantedPlayer)
                if sel.combat_role == Some(CombatSelector::Attacking) =>
            {
                sel.combat_role = Some(CombatSelector::AttackingEnchantedPlayer);
            }
            v2::FilterPredicate::AttackedPlayerThisTurn(v2::PlayerRef::ChosenPlayer)
                if sel.combat_role == Some(CombatSelector::Attacking) =>
            {
                sel.combat_role = Some(CombatSelector::AttackingChosenPlayer);
            }
            v2::FilterPredicate::TargetsSubject(subj)
                if sel.combat_role == Some(CombatSelector::Attacking)
                    && matches!(subj.as_ref(), v2::SubjectRef::Player(v2::PlayerRef::You)) =>
            {
                sel.combat_role = Some(CombatSelector::AttackingController);
            }
            v2::FilterPredicate::TargetsSubject(subj)
                if sel.combat_role == Some(CombatSelector::Attacking)
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Player(v2::PlayerRef::EnchantedPlayer)
                    ) =>
            {
                sel.combat_role = Some(CombatSelector::AttackingEnchantedPlayer);
            }
            v2::FilterPredicate::TargetsSubject(subj)
                if sel.combat_role == Some(CombatSelector::Attacking)
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Player(v2::PlayerRef::ChosenPlayer)
                    ) =>
            {
                sel.combat_role = Some(CombatSelector::AttackingChosenPlayer);
            }
            v2::FilterPredicate::TargetsSubject(subj)
                if sel.combat_role == Some(CombatSelector::Attacking)
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Group(inner) if is_bare_blocking_combat_filter(inner)
                    ) =>
            {
                sel.combat_role = Some(CombatSelector::AttackingOrBlocking);
            }
            v2::FilterPredicate::TargetsSubject(subj)
                if pending_blocking_or_blocked_by && is_self_combat_ref(subj, ctx) =>
            {
                sel.combat_role = Some(CombatSelector::BlockingOrBlockedBySource);
                pending_blocking_or_blocked_by = false;
            }
            v2::FilterPredicate::TargetsSubject(subj)
                if sel.combat_role == Some(CombatSelector::Blocking)
                    && is_self_combat_ref(subj, ctx) =>
            {
                sel.combat_role = Some(CombatSelector::BlockingSource);
            }
            v2::FilterPredicate::TargetsSubject(subj)
                if sel.combat_role == Some(CombatSelector::Blocked)
                    && is_self_combat_ref(subj, ctx) =>
            {
                sel.combat_role = Some(CombatSelector::BlockedBySource);
            }
            v2::FilterPredicate::MinCounters { kind, count } => match (kind, *count) {
                (Some(v2::CounterKind::PlusOnePlusOne), c) if c >= 1 => {
                    sel.minimum_plus_one_counters = sel.minimum_plus_one_counters.max(c);
                }
                (None | Some(v2::CounterKind::Any), 1) => sel.any_counter = true,
                (Some(v2::CounterKind::MinusOneMinusOne), 1) => sel.minus_one_counter = true,
                (Some(other), 1) => {
                    let ck = lower_counter_kind(other)?;
                    if sel.required_counter_kind.is_some_and(|prev| prev != ck) {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:multiple-counter-kinds",
                        ));
                    }
                    sel.required_counter_kind = Some(ck);
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
            },
            v2::FilterPredicate::ControlledByPlayerRef(player) => match player {
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {}
                v2::PlayerRef::ActivePlayer
                | v2::PlayerRef::PlayerWhoseTurnItIs
                | v2::PlayerRef::AttackingPlayer => {
                    sel.extra_flags = sel
                        .extra_flags
                        .union(ObjectFilterFlags::CONTROLLED_BY_ACTIVE_PLAYER);
                }
                v2::PlayerRef::ChosenPlayer => {
                    sel.extra_flags = sel
                        .extra_flags
                        .union(ObjectFilterFlags::CONTROLLED_BY_CHOSEN_PLAYER);
                }
                _ => {
                    let ctrl = match player {
                        v2::PlayerRef::You => ControllerSelector::SourceController,
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            ControllerSelector::Opponents
                        }
                        v2::PlayerRef::AnyOtherPlayer | v2::PlayerRef::EachOtherPlayer => {
                            ControllerSelector::NotSourceController
                        }
                        v2::PlayerRef::EnchantedPlayer => ControllerSelector::EnchantedPlayer,
                        v2::PlayerRef::ChallengeDeck(
                            v2::ChallengeDeckPlayer::Heroes | v2::ChallengeDeckPlayer::EachHero,
                        ) => ControllerSelector::ChallengeHeroes,
                        v2::PlayerRef::ChallengeDeck(_) => ControllerSelector::ChallengeDeck,
                        _ => {
                            return Err(LoweringError::Unsupported("v2:selector:controller"));
                        }
                    };
                    if sel.controller != ControllerSelector::Any && sel.controller != ctrl {
                        return Err(LoweringError::Unsupported("v2:selector:controller"));
                    }
                    sel.controller = ctrl;
                }
            },
            v2::FilterPredicate::ExactColorCount(n) => {
                if *n == 5 {
                    sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::ALL_FIVE_COLORS);
                } else {
                    let target = match n {
                        0 => ColorFilter::Colorless,
                        1 => ColorFilter::Monocolored,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:selector:unsupported-predicate",
                            ));
                        }
                    };
                    if sel.color != ColorFilter::Any && sel.color != target {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                    sel.color = target;
                }
            }
            v2::FilterPredicate::NotExactColorCount(0) => {
                if sel.color != ColorFilter::Any && sel.color != ColorFilter::Colored {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.color = ColorFilter::Colored;
            }
            v2::FilterPredicate::AttackedPlayerThisTurn(player) if sel.combat_role.is_none() => {
                match player {
                    v2::PlayerRef::You => {
                        sel.extra_flags = sel
                            .extra_flags
                            .union(ObjectFilterFlags::ATTACKED_CONTROLLER_THIS_TURN);
                    }
                    v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                        sel.extra_flags = sel
                            .extra_flags
                            .union(ObjectFilterFlags::ATTACKED_OPPONENT_THIS_TURN);
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                }
            }
            v2::FilterPredicate::AttackingTarget(subj)
                if matches!(sel.combat_role, None | Some(CombatSelector::Attacking)) =>
            {
                match subj.as_ref() {
                    v2::SubjectRef::Player(v2::PlayerRef::You) => {
                        sel.combat_role = Some(CombatSelector::AttackingController);
                    }
                    v2::SubjectRef::Player(v2::PlayerRef::EnchantedPlayer) => {
                        sel.combat_role = Some(CombatSelector::AttackingEnchantedPlayer);
                    }
                    v2::SubjectRef::Player(v2::PlayerRef::ChosenPlayer) => {
                        sel.combat_role = Some(CombatSelector::AttackingChosenPlayer);
                    }
                    v2::SubjectRef::Player(
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
                    ) => {
                        sel.combat_role = Some(CombatSelector::AttackingOpponents);
                    }
                    v2::SubjectRef::Compound(parts)
                        if parts.len() == 2
                            && ((matches!(
                                &parts[0],
                                v2::SubjectRef::Player(v2::PlayerRef::ItsOwner)
                            ) && is_plain_owner_attackable_permanent(&parts[1]))
                                || (matches!(
                                    &parts[1],
                                    v2::SubjectRef::Player(v2::PlayerRef::ItsOwner)
                                ) && is_plain_owner_attackable_permanent(&parts[0]))) =>
                    {
                        sel.combat_role = None;
                        sel.extra_flags = sel
                            .extra_flags
                            .union(ObjectFilterFlags::ATTACKING_OWNER_OR_OWNED_PERMANENT);
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                }
            }
            v2::FilterPredicate::BlockingTarget(subj)
                if matches!(sel.combat_role, None | Some(CombatSelector::Blocking))
                    && is_self_combat_ref(subj, ctx) =>
            {
                sel.combat_role = Some(CombatSelector::BlockingSource);
            }
            v2::FilterPredicate::BlockedByTarget(subj)
                if matches!(
                    sel.combat_role,
                    None | Some(CombatSelector::Blocked | CombatSelector::BlockedBySource)
                ) && is_self_combat_ref(subj, ctx) =>
            {
                sel.combat_role = Some(CombatSelector::BlockedBySource);
            }
            v2::FilterPredicate::BlockedBySubjectThisTurn(subj)
                if is_self_combat_ref(subj, ctx) =>
            {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::BLOCKED_BY_SOURCE_THIS_COMBAT);
            }
            v2::FilterPredicate::DealtDamageBySelfThisTurn => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN);
            }
            v2::FilterPredicate::DealtDamageBy {
                source,
                combat_only: false,
                this_turn: true,
            } if is_self_named_only_filter(source) => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN);
            }
            v2::FilterPredicate::PutCountersOnThisTurn {
                by,
                kind: Some(kind),
            } if matches!(by, None | Some(v2::PlayerRef::You)) && *kind != v2::CounterKind::Any => {
                let ck = lower_counter_kind(kind)?;
                let mut extra = match sel.extra_filter.as_deref() {
                    None => ObjectClause::any(),
                    Some(EngineObjectFilter::Clause(c)) => *c,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                };
                if extra.turn_history.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                extra.turn_history = Some(
                    spellwake_engine::program::ObjectTurnHistory::CountersPutThisTurn {
                        kind: Some(ck),
                        exact_once: false,
                        by_controller: matches!(by, Some(v2::PlayerRef::You)),
                    },
                );
                sel.extra_filter = Some(Box::new(EngineObjectFilter::Clause(extra)));
            }
            v2::FilterPredicate::ManaValueOfChosenQuality => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::MANA_VALUE_OF_CHOSEN_QUALITY);
            }
            v2::FilterPredicate::ManaValueOtherThanChosen => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::MANA_VALUE_OTHER_THAN_CHOSEN);
            }
            v2::FilterPredicate::PutCountersOnThisTurn {
                by: None | Some(v2::PlayerRef::You),
                kind: None | Some(v2::CounterKind::Any),
            } => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::PUT_COUNTERS_ON_THIS_TURN);
            }
            v2::FilterPredicate::AttackedLastTurn(
                None | Some(v2::PlayerRef::ItsController | v2::PlayerRef::ThatPlayer),
            ) => {
                let mut extra = match sel.extra_filter.as_deref() {
                    None => ObjectClause::any(),
                    Some(EngineObjectFilter::Clause(c)) => *c,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                };
                if extra.turn_history.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                extra.turn_history = Some(
                    spellwake_engine::program::ObjectTurnHistory::AttackedDuringControllersLastTurn,
                );
                sel.extra_filter = Some(Box::new(EngineObjectFilter::Clause(extra)));
            }
            v2::FilterPredicate::SharesPropertyWith {
                property:
                    prop @ (v2::SharedProperty::Color
                    | v2::SharedProperty::CreatureType
                    | v2::SharedProperty::CardType),
                reference,
                negated,
            } if matches!(
                reference.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EquippedCreature
                        | v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EnchantedPermanent
                )
            ) =>
            {
                let mut extra = match sel.extra_filter.as_deref() {
                    None => ObjectClause::any(),
                    Some(EngineObjectFilter::Clause(c)) => *c,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                };
                if extra.relation_predicate.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                let shared_prop = match prop {
                    v2::SharedProperty::Color => {
                        spellwake_engine::program::SharedObjectProperty::Color
                    }
                    v2::SharedProperty::CreatureType => {
                        spellwake_engine::program::SharedObjectProperty::CreatureType
                    }
                    v2::SharedProperty::CardType => {
                        spellwake_engine::program::SharedObjectProperty::CardType
                    }
                    _ => unreachable!(),
                };
                extra.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property: shared_prop,
                        reference: spellwake_engine::program::RelationReference::AttachedHost,
                        negated: *negated,
                        match_all: false,
                    });
                sel.extra_filter = Some(Box::new(EngineObjectFilter::Clause(extra)));
            }
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::Color,
                reference,
                negated: false,
            } if matches!(
                reference.as_ref(),
                v2::SubjectRef::TopCardOf(v2::ZoneRef {
                    zone: v2::ZoneKind::Library,
                    owner: v2::ZoneOwner::ItsController
                        | v2::ZoneOwner::TheirControllers
                        | v2::ZoneOwner::Default,
                })
            ) || (sel.controller == ControllerSelector::SourceController
                && matches!(
                    reference.as_ref(),
                    v2::SubjectRef::TopCardOf(v2::ZoneRef {
                        zone: v2::ZoneKind::Library,
                        owner: v2::ZoneOwner::You,
                    }) | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard)
                )) =>
            {
                let mut extra = match sel.extra_filter.as_deref() {
                    None => ObjectClause::any(),
                    Some(EngineObjectFilter::Clause(c)) => *c,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                };
                if extra.relation_predicate.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                extra.relation_predicate =
                    Some(spellwake_engine::program::ObjectRelationPredicate {
                        property: spellwake_engine::program::SharedObjectProperty::Color,
                        reference:
                            spellwake_engine::program::RelationReference::ControllerTopLibraryCard,
                        negated: false,
                        match_all: false,
                    });
                sel.extra_filter = Some(Box::new(EngineObjectFilter::Clause(extra)));
            }
            v2::FilterPredicate::GreatestStat {
                stat: ast::StatKind::ManaValue,
                scope,
            } if scope.is_empty() => {
                let mut extra = match sel.extra_filter.as_deref() {
                    None => ObjectClause::any(),
                    Some(EngineObjectFilter::Clause(c)) => *c,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:selector:unsupported-predicate",
                        ));
                    }
                };
                for &ct in &sel.required_types {
                    extra.required_types = extra.required_types.with(ct);
                }
                for &ct in &sel.any_types {
                    extra.any_types = extra.any_types.with(ct);
                }
                for &ct in &sel.forbidden_types {
                    extra.forbidden_types = extra.forbidden_types.with(ct);
                }
                extra.flags = extra
                    .flags
                    .union(ObjectFilterFlags::GREATEST_MANA_VALUE)
                    .union(if sel.controller == ControllerSelector::SourceController {
                        ObjectFilterFlags::EMPTY
                    } else {
                        ObjectFilterFlags::GREATEST_STAT_GLOBAL
                    });
                sel.extra_filter = Some(Box::new(EngineObjectFilter::Clause(extra)));
            }
            v2::FilterPredicate::ManaValueParity { odd: false } => {
                sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::EVEN_MANA_VALUE);
            }
            v2::FilterPredicate::ManaValueParity { odd: true } => {
                sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::ODD_MANA_VALUE);
            }
            v2::FilterPredicate::WithActivatedAbility { non_mana_only } => {
                sel.extra_flags = sel.extra_flags.union(if *non_mana_only {
                    ObjectFilterFlags::HAS_ACTIVATED_NON_MANA_ABILITY
                } else {
                    ObjectFilterFlags::HAS_ACTIVATED_ABILITY
                });
            }
            v2::FilterPredicate::HasManaAbility => {
                sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::HAS_MANA_ABILITY);
            }
            v2::FilterPredicate::NotManaAbility => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::WITHOUT_MANA_ABILITY);
            }
            v2::FilterPredicate::DrawnThisTurn => {
                sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::DRAWN_THIS_TURN);
            }
            v2::FilterPredicate::FromOutsideHand => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::CAST_FROM_OUTSIDE_HAND);
            }
            v2::FilterPredicate::NotCastFromHand => {
                sel.not_cast_from_hand = true;
            }
            v2::FilterPredicate::DealtDamageToPlayer {
                player: v2::PlayerRef::You,
                combat_only,
            } => {
                sel.extra_flags = sel.extra_flags.union(if *combat_only {
                    ObjectFilterFlags::DEALT_COMBAT_DAMAGE_TO_CONTROLLER_THIS_TURN
                } else {
                    ObjectFilterFlags::DEALT_DAMAGE_TO_CONTROLLER_THIS_TURN
                });
            }
            v2::FilterPredicate::NotPutThereThisCombat => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::NOT_PUT_INTO_GY_THIS_COMBAT);
            }
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::Name,
                reference,
                negated: false,
            } if matches!(
                reference.as_ref(),
                v2::SubjectRef::Group(ref_flt)
                    | v2::SubjectRef::All(ref_flt)
                    | v2::SubjectRef::Each(ref_flt)
                    if match_shares_property_group_flag(
                        v2::SharedProperty::Name,
                        false,
                        ref_flt,
                        &filter.zones,
                    ) == Some(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_BATTLEFIELD)
            ) =>
            {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_BATTLEFIELD);
            }
            v2::FilterPredicate::WithTapActivatedAbility => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::WITH_TAP_ACTIVATED_ABILITY);
            }
            v2::FilterPredicate::WithoutTapInActivationCost => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::WITHOUT_TAP_IN_ACTIVATION_COST);
            }
            v2::FilterPredicate::HasBasicLandType => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::HAS_BASIC_LAND_TYPE);
            }
            v2::FilterPredicate::HasNonbasicLandType => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::HAS_NONBASIC_LAND_TYPE);
            }
            v2::FilterPredicate::CouldProduceMana(v2::ManaSymbol::Colorless) => {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::CAN_PRODUCE_COLORLESS_MANA);
            }
            v2::FilterPredicate::IsRingBearer => {
                sel.extra_flags = sel.extra_flags.union(ObjectFilterFlags::IS_RING_BEARER);
            }
            v2::FilterPredicate::AttachedTo(subj)
                if matches!(
                    subj.as_ref(),
                    v2::SubjectRef::Group(host)
                        | v2::SubjectRef::All(host)
                        | v2::SubjectRef::Each(host)
                        if is_plain_controlled_creature_host(host)
                ) =>
            {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_CREATURE);
            }
            v2::FilterPredicate::AttachedTo(subj)
                if matches!(
                    subj.as_ref(),
                    v2::SubjectRef::Group(host)
                        | v2::SubjectRef::All(host)
                        | v2::SubjectRef::Each(host)
                        if is_plain_controlled_permanent_filter(host)
                ) =>
            {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_PERMANENT);
            }
            v2::FilterPredicate::AttachedTo(subj)
                if matches!(
                    subj.as_ref(),
                    v2::SubjectRef::Group(host)
                        | v2::SubjectRef::All(host)
                        | v2::SubjectRef::Each(host)
                        if is_plain_any_permanent_host(host)
                ) =>
            {
                sel.extra_flags = sel
                    .extra_flags
                    .union(ObjectFilterFlags::ATTACHED_TO_ANY_PERMANENT);
            }
            v2::FilterPredicate::OfNotedCharacteristic {
                kind: v2::CharacteristicKind::CreatureType,
                for_cards_named: Some(card_name),
            } => {
                let df = sel.draft_filter.get_or_insert_with(Default::default);
                if df.noted_creature_type_for.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                df.noted_creature_type_for = Some(card_name.clone());
            }
            v2::FilterPredicate::OfNotedCharacteristic {
                kind: v2::CharacteristicKind::CardName,
                for_cards_named: Some(card_name),
            } => {
                let df = sel.draft_filter.get_or_insert_with(Default::default);
                if df.noted_name_for.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                df.noted_name_for = Some(card_name.clone());
            }
            v2::FilterPredicate::DraftColorsForCardsNamed(card_name) => {
                let df = sel.draft_filter.get_or_insert_with(Default::default);
                if df.colors_for.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                df.colors_for = Some(card_name.clone());
            }
            v2::FilterPredicate::LowestCollectorNumberAmong(_) => {
                sel.lowest_collector_number_among_matching = true;
            }
            v2::FilterPredicate::HasHat { negated } => {
                let pf = spellwake_engine::program::PrintingFilter::HasHat { negated: *negated };
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::Premium => {
                let pf = spellwake_engine::program::PrintingFilter::Premium;
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::IsCombined => {
                sel.is_combined = true;
            }
            v2::FilterPredicate::HasFlavorText(expected) => {
                let pf = spellwake_engine::program::PrintingFilter::HasFlavorText(*expected);
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::IsWordy => {
                let pf = spellwake_engine::program::PrintingFilter::IsWordy;
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::InWinningDeckOfEvent(event) => {
                let Some(fp) = spellwake_engine::program::AsciiTagFingerprint::from_tag(event)
                else {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                };
                let pf = spellwake_engine::program::PrintingFilter::InWinningDeckOfEvent(fp);
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::RefersToInRulesText(inner) => {
                let (any_types, artifact_subtype) = collect_rules_text_ref(inner);
                if any_types.is_empty() && artifact_subtype.is_none() {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                let pf = spellwake_engine::program::PrintingFilter::RulesTextRefersTo {
                    any_types,
                    artifact_subtype,
                };
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::CastByPlayerWearing {
                clothing,
                min_items,
            } => {
                ctx.require_tabletop_honor_system()?;
                let tag = format!("{clothing:?}").to_ascii_lowercase();
                let (Some(fp), Ok(min)) = (
                    spellwake_engine::program::AsciiTagFingerprint::from_tag(&tag),
                    u8::try_from(*min_items),
                ) else {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                };
                let tf = spellwake_engine::program::TabletopObjectFilter::CastByPlayerWearing {
                    clothing_tag: fp,
                    min_items: min,
                };
                if sel.tabletop.is_some() && sel.tabletop != Some(tf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.tabletop = Some(tf);
            }
            v2::FilterPredicate::HasWatermark(spec) => {
                let pf = match spec {
                    v2::WatermarkSpec::Any => {
                        spellwake_engine::program::PrintingFilter::HasAnyWatermark
                    }
                    v2::WatermarkSpec::Chosen => {
                        spellwake_engine::program::PrintingFilter::HasChosenWatermark
                    }
                    v2::WatermarkSpec::Named(name) => {
                        let Some(fp) =
                            spellwake_engine::program::AsciiTagFingerprint::from_tag(name)
                        else {
                            return Err(LoweringError::Unsupported(
                                "v2:selector:unsupported-predicate",
                            ));
                        };
                        spellwake_engine::program::PrintingFilter::HasNamedWatermark(fp)
                    }
                };
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::HasArtBy(spec) => {
                let pf = match spec {
                    v2::ArtistSpec::Named(name) => {
                        let Some(fp) =
                            spellwake_engine::program::AsciiTagFingerprint::from_tag(name)
                        else {
                            return Err(LoweringError::Unsupported(
                                "v2:selector:unsupported-predicate",
                            ));
                        };
                        spellwake_engine::program::PrintingFilter::ArtistNamed(fp)
                    }
                    v2::ArtistSpec::Chosen | v2::ArtistSpec::OfYourChoice => {
                        spellwake_engine::program::PrintingFilter::ArtistChosen(None)
                    }
                };
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::HasChosenWordInText {
                name,
                type_line,
                rules_text,
            } => {
                let pf = spellwake_engine::program::PrintingFilter::HasChosenWordInText {
                    slot: None,
                    scope: spellwake_engine::program::WordMatchScope::from_parts(
                        *name,
                        *type_line,
                        *rules_text,
                        false,
                    ),
                };
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::HasChosenWordInTextBox => {
                let pf = spellwake_engine::program::PrintingFilter::HasChosenWordInText {
                    slot: None,
                    scope: spellwake_engine::program::WordMatchScope::TEXT_BOX,
                };
                if sel.printing.is_some() && sel.printing != Some(pf) {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:unsupported-predicate",
                    ));
                }
                sel.printing = Some(pf);
            }
            v2::FilterPredicate::IsHosted => {
                sel.is_hosted_by_source = true;
            }
            v2::FilterPredicate::AdjacentTo(subj)
                if matches!(subj.as_ref(), v2::SubjectRef::SelfObject) =>
            {
                sel.adjacent_to_source = true;
            }
            v2::FilterPredicate::OnTopOfLibrary => {
                sel.on_top_of_library = true;
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
        }
    }

    if pending_blocking_or_blocked_by {
        return Err(LoweringError::Unsupported(
            "v2:selector:combat:bare-blocking-or-blocked-by",
        ));
    }

    Ok(sel)
}

fn try_apply_single_axis_any_of_to_selector(
    sel: &mut PermanentSelector,
    branches: &[v2::ObjectFilter],
    ctx: &LowerCtx<'_>,
) -> LowerResult<bool> {
    if branches.len() < 2 {
        return Ok(false);
    }
    let has_only_core_fields = |b: &v2::ObjectFilter| {
        b.forbidden_types.is_empty()
            && b.required_supertypes.is_empty()
            && b.forbidden_supertypes.is_empty()
            && b.forbidden_subtypes.is_empty()
            && b.forbidden_colors.is_empty()
            && b.color_arity.is_none()
            && b.controller.is_none()
            && b.owner.is_none()
            && b.zones.is_empty()
            && b.combat.is_none()
            && b.tapped.is_none()
            && b.token.is_none()
            && b.forbidden_keywords.is_empty()
            && b.stat_bounds.is_empty()
            && b.flags.is_empty()
            && b.predicates.is_empty()
            && !b.any_permanent
            && !b.any_card
            && !b.any_spell
            && !b.is_ability
    };
    if !branches.iter().all(has_only_core_fields) {
        return Ok(false);
    }

    // 1. Disjunctive pure card types -> `sel.any_types`.
    if sel.any_types.is_empty()
        && branches.iter().all(|b| {
            (!b.any_types.is_empty() || !b.all_types.is_empty())
                && (b.all_types.is_empty()
                    || (b.any_types.is_empty() && b.all_types.0.count_ones() == 1))
                && b.subtypes.is_empty()
                && b.any_colors.is_empty()
                && b.required_keywords.is_empty()
        })
    {
        for b in branches {
            sel.any_types
                .extend(lower_card_type_set(b.all_types.union(b.any_types)));
        }
        return Ok(true);
    }

    // 2. Disjunctive pure subtypes -> `sel.any_subtypes`.
    if sel.any_subtypes.is_empty()
        && branches.iter().all(|b| {
            b.all_types.is_empty()
                && b.any_types.is_empty()
                && !b.subtypes.is_empty()
                && (b.subtypes.len() == 1 || b.subtypes_match_any)
                && b.any_colors.is_empty()
                && b.required_keywords.is_empty()
        })
    {
        let mut collected = BTreeSet::new();
        for b in branches {
            for raw in &b.subtypes {
                for sub in resolve_subtype_or_batch(raw, ast::CardTypeMask::EMPTY, ctx)? {
                    collected.insert(single_subtype_to_selector(sub)?);
                }
            }
        }
        if !collected.is_empty() {
            sel.any_subtypes.extend(collected);
            return Ok(true);
        }
    }

    // 3. Disjunctive pure keywords -> `sel.any_required_keywords`.
    if sel.any_required_keywords.is_empty()
        && branches.iter().all(|b| {
            b.all_types.is_empty()
                && b.any_types.is_empty()
                && b.subtypes.is_empty()
                && b.any_colors.is_empty()
                && !b.required_keywords.is_empty()
                && (b.required_keywords.len() == 1 || b.keywords_match_any)
        })
    {
        let mut collected = BTreeSet::new();
        for b in branches {
            for &kw in &b.required_keywords {
                collected.insert(lower_filter_keyword_plain(kw)?);
            }
        }
        if !collected.is_empty() {
            sel.any_required_keywords.extend(collected);
            return Ok(true);
        }
    }

    // 4. Disjunctive pure colors -> `sel.color`.
    if sel.color == ColorFilter::Any
        && branches.iter().all(|b| {
            b.all_types.is_empty()
                && b.any_types.is_empty()
                && b.subtypes.is_empty()
                && !b.any_colors.is_empty()
                && b.required_keywords.is_empty()
        })
    {
        let mut mask = ast::ColorMask::EMPTY;
        for b in branches {
            mask = mask.union(b.any_colors);
        }
        sel.color = lower_selector_color(mask, ast::ColorMask::EMPTY, None)?;
        return Ok(true);
    }

    Ok(false)
}

fn color_set_bitmask(colors: &BTreeSet<Color>) -> u8 {
    colors.iter().fold(0u8, |acc, c| acc | c.bit())
}

fn lower_selector_color(
    any_colors: ast::ColorMask,
    forbidden_colors: ast::ColorMask,
    arity: Option<ast::ColorArity>,
) -> LowerResult<ColorFilter> {
    let any_set = lower_color_set(any_colors);
    let forb_set = lower_color_set(forbidden_colors);

    if let Some(a) = arity {
        return match a {
            ast::ColorArity::Colorless if any_set.is_empty() => Ok(ColorFilter::Colorless),
            ast::ColorArity::Colored if any_set.is_empty() && forb_set.is_empty() => {
                Ok(ColorFilter::Colored)
            }
            ast::ColorArity::Monocolored if any_set.is_empty() && forb_set.is_empty() => {
                Ok(ColorFilter::Monocolored)
            }
            ast::ColorArity::Multicolored if any_set.is_empty() && forb_set.is_empty() => {
                Ok(ColorFilter::Multicolored)
            }
            _ => Err(LoweringError::Unsupported(
                "v2:selector:color-arity-and-mask",
            )),
        };
    }

    match (any_set.len(), forb_set.len()) {
        (0, 0) => Ok(ColorFilter::Any),
        (1, 0) => Ok(any_set
            .into_iter()
            .next()
            .map_or(ColorFilter::Any, ColorFilter::Has)),
        (_, 0) => Ok(ColorFilter::AnyOf(color_set_bitmask(&any_set))),
        (0, 1) => Ok(forb_set
            .into_iter()
            .next()
            .map_or(ColorFilter::Any, ColorFilter::Lacks)),
        (0, _) => Ok(ColorFilter::LacksAll(color_set_bitmask(&forb_set))),
        (_, _) => Err(LoweringError::Unsupported(
            "v2:selector:both-any-and-forbidden-colors",
        )),
    }
}

/// Lower a [`v2::ObjectFilter`] into a [`SpellFilter`], extracting cast-zone, target-shape,
/// turn-ordinal, and special spell predicates cleanly before delegating object predicates.
pub(crate) fn lower_spell_filter(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<SpellFilter> {
    let mut cleaned = filter.clone();
    // Stack callers inspect `filter.is_ability` on the input filter to set `include_abilities`
    // on `StackTargetSelector` / `BodyTarget`; strip it here so `lower_object_filter` succeeds.
    cleaned.is_ability = false;
    let mut cast_zone = SpellCastZoneFilter::Any;
    let mut target_shape = SpellTargetShape::Any;
    let mut ordinal_this_turn: Option<NonZeroU32> = None;
    let mut special = SpellSpecialFilter::None;

    // Inspect cast-origin zone constraint (preserving explicit ZoneOwner on owner-scoped zones).
    if cleaned.zones.len() > 1 {
        let mut mask = 0u8;
        let mut shared_owner: Option<v2::ZoneOwner> = None;
        let mut owner_mixed = false;
        for zone in cleaned.zones.drain(..) {
            match zone.owner {
                v2::ZoneOwner::Default => {}
                v2::ZoneOwner::Any => {
                    if shared_owner.is_some() {
                        owner_mixed = true;
                    }
                    shared_owner = Some(v2::ZoneOwner::Any);
                }
                specific => match shared_owner {
                    None => shared_owner = Some(specific),
                    Some(prev) if prev == specific => {}
                    Some(_) => owner_mixed = true,
                },
            }
            mask |= match zone.zone {
                v2::ZoneKind::Hand => SpellCastZoneFilter::ZONE_HAND,
                v2::ZoneKind::Graveyard => SpellCastZoneFilter::ZONE_GRAVEYARD,
                v2::ZoneKind::Exile => SpellCastZoneFilter::ZONE_EXILE,
                v2::ZoneKind::Library => SpellCastZoneFilter::ZONE_LIBRARY,
                v2::ZoneKind::CommandZone => SpellCastZoneFilter::ZONE_COMMAND,
                v2::ZoneKind::Stack => continue,
                v2::ZoneKind::Battlefield | v2::ZoneKind::OutsideTheGame => {
                    return Err(LoweringError::Unsupported("v2:spell-filter:multi-zone"));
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
                    return Err(LoweringError::Unsupported("v2:stage4c:spell-filter:zone"));
                }
            };
        }
        if !owner_mixed && cleaned.owner.is_none() {
            match shared_owner {
                Some(v2::ZoneOwner::You) => {
                    cleaned.owner = Some(spellwake_oracle_compiler::ast::ControllerRelation::You);
                }
                Some(v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents) => {
                    cleaned.owner =
                        Some(spellwake_oracle_compiler::ast::ControllerRelation::Opponent);
                }
                _ => {}
            }
        }
        if mask != 0 {
            cast_zone = SpellCastZoneFilter::ZoneMask(mask);
        }
    } else if let Some(zone) = cleaned.zones.pop() {
        if cleaned.owner.is_none()
            && !matches!(zone.zone, v2::ZoneKind::Stack | v2::ZoneKind::Library)
        {
            match zone.owner {
                v2::ZoneOwner::You => {
                    cleaned.owner = Some(spellwake_oracle_compiler::ast::ControllerRelation::You);
                }
                v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => {
                    cleaned.owner =
                        Some(spellwake_oracle_compiler::ast::ControllerRelation::Opponent);
                }
                _ => {}
            }
        }
        cast_zone = match zone.zone {
            v2::ZoneKind::Stack => SpellCastZoneFilter::Any,
            v2::ZoneKind::Library => match zone.owner {
                v2::ZoneOwner::Default | v2::ZoneOwner::You => SpellCastZoneFilter::OwnLibrary,
                _ => return Err(LoweringError::Unsupported("v2:spell-filter:library-owner")),
            },
            v2::ZoneKind::Graveyard => SpellCastZoneFilter::Graveyard,
            v2::ZoneKind::Exile => {
                if cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
                    cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
                    SpellCastZoneFilter::LinkedExile
                } else {
                    SpellCastZoneFilter::Exile
                }
            }
            v2::ZoneKind::Hand => SpellCastZoneFilter::Hand,
            v2::ZoneKind::CommandZone => {
                SpellCastZoneFilter::ZoneMask(SpellCastZoneFilter::ZONE_COMMAND)
            }
            v2::ZoneKind::Battlefield | v2::ZoneKind::OutsideTheGame => {
                return Err(LoweringError::Unsupported("v2:spell-filter:zone"));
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
                return Err(LoweringError::Unsupported("v2:stage4c:spell-filter:zone"));
            }
        };
    }

    // Extract `SINGLE_TARGET` flag into `SpellTargetShape`.
    if cleaned.flags.contains(v2::FilterFlags::SINGLE_TARGET) {
        cleaned.flags.0 &= !v2::FilterFlags::SINGLE_TARGET.0;
        target_shape = SpellTargetShape::SingleTarget;
    }

    // Extract `ManaValue > experience counters you have` into `SpellSpecialFilter::AboveExperience`.
    let mut remaining_bounds = Vec::with_capacity(cleaned.stat_bounds.len());
    for bound in std::mem::take(&mut cleaned.stat_bounds) {
        if special == SpellSpecialFilter::None
            && bound.stat == ast::StatKind::ManaValue
            && bound.op == ast::CompareOp::Gt
            && matches!(
                bound.value.as_ref(),
                v2::ValueExpr::PlayerCounterCount {
                    player: v2::PlayerRef::You,
                    kind: v2::CounterKind::Experience,
                }
            )
        {
            special = SpellSpecialFilter::AboveExperience;
        } else {
            remaining_bounds.push(bound);
        }
    }
    cleaned.stat_bounds = remaining_bounds;

    // Extract spell-specific predicates (`FromOutsideHand`, `NthSpellCastThisTurn`, `TargetsSubject`,
    // `OfChosenCreatureType`) while preserving remaining predicates for `lower_object_filter`.
    let mut remaining_preds = Vec::with_capacity(cleaned.predicates.len());
    for pred in std::mem::take(&mut cleaned.predicates) {
        match pred {
            v2::FilterPredicate::FromOutsideHand | v2::FilterPredicate::NotCastFromHand => {
                if cast_zone != SpellCastZoneFilter::Any
                    && cast_zone != SpellCastZoneFilter::NotOwnersHand
                {
                    return Err(LoweringError::Unsupported(
                        "v2:spell-filter:conflicting-cast-zone",
                    ));
                }
                cast_zone = SpellCastZoneFilter::NotOwnersHand;
            }
            v2::FilterPredicate::NthSpellCastThisTurn(n) => {
                let ord = NonZeroU32::new(u32::from(n))
                    .ok_or(LoweringError::Unsupported("v2:spell-filter:zero-ordinal"))?;
                if ordinal_this_turn.is_some_and(|prev| prev != ord) {
                    return Err(LoweringError::Unsupported(
                        "v2:spell-filter:multiple-ordinals",
                    ));
                }
                ordinal_this_turn = Some(ord);
            }
            v2::FilterPredicate::TargetsSubject(subj) => {
                if matches!(subj.as_ref(), v2::SubjectRef::AnyTarget)
                    || matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Group(flt)
                            | v2::SubjectRef::All(flt)
                            | v2::SubjectRef::Each(flt)
                            if is_plain_commander_filter(flt)
                    )
                {
                    remaining_preds.push(v2::FilterPredicate::TargetsSubject(subj));
                    continue;
                }
                let single_only = target_shape == SpellTargetShape::SingleTarget;
                let lower_spell_target_obj = |s: &v2::SubjectRef,
                                              ctx: &mut LowerCtx<'_>|
                 -> LowerResult<
                    spellwake_engine::program::SpellTargetObjectFilter,
                > {
                    let obj_f = match s {
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
                        ) => {
                            EngineObjectFilter::Clause(ObjectClause::creature().attached_to_self())
                        }
                        other if is_self_combat_ref(other, ctx) => {
                            EngineObjectFilter::self_object()
                        }
                        other if is_attached_host_combat_ref(other, ctx) => {
                            EngineObjectFilter::Clause(ObjectClause::any().attached_to_self())
                        }
                        v2::SubjectRef::Group(obj_flt)
                        | v2::SubjectRef::Each(obj_flt)
                        | v2::SubjectRef::All(obj_flt) => lower_object_filter(obj_flt, ctx)?,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:spell-filter:targets-subject",
                            ));
                        }
                    };
                    spellwake_engine::program::SpellTargetObjectFilter::try_from_object_filter(
                        obj_f,
                    )
                    .ok_or(LoweringError::Unsupported(
                        "v2:spell-filter:targets-subject",
                    ))
                };
                let lower_spell_target_player = |p: v2::PlayerRef| -> Option<PlayerRelation> {
                    match p {
                        v2::PlayerRef::You => Some(PlayerRelation::Controller),
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            Some(PlayerRelation::Opponent)
                        }
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                            Some(PlayerRelation::AnyParticipant)
                        }
                        _ => None,
                    }
                };
                let shape = match subj.as_ref() {
                    s if is_self_combat_ref(s, ctx) => {
                        if single_only {
                            SpellTargetShape::TargetingOnlySource
                        } else {
                            let compact = lower_spell_target_obj(s, ctx)?;
                            SpellTargetShape::TargetingObject(compact)
                        }
                    }
                    v2::SubjectRef::Player(v2::PlayerRef::EnchantedPlayer) if !single_only => {
                        SpellTargetShape::TargetingEnchantedPlayer
                    }
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
                    ) => {
                        let compact = lower_spell_target_obj(subj.as_ref(), ctx)?;
                        if single_only {
                            SpellTargetShape::TargetingOnlyObject(compact)
                        } else {
                            SpellTargetShape::TargetingObject(compact)
                        }
                    }
                    s if is_attached_host_combat_ref(s, ctx) => {
                        let compact = lower_spell_target_obj(s, ctx)?;
                        if single_only {
                            SpellTargetShape::TargetingOnlyObject(compact)
                        } else {
                            SpellTargetShape::TargetingObject(compact)
                        }
                    }
                    v2::SubjectRef::Player(
                        p @ (v2::PlayerRef::You
                        | v2::PlayerRef::AnyOpponent
                        | v2::PlayerRef::EachOpponent
                        | v2::PlayerRef::TargetOpponent),
                    ) => {
                        let rel = match p {
                            v2::PlayerRef::You => PlayerRelation::Controller,
                            v2::PlayerRef::AnyOpponent
                            | v2::PlayerRef::EachOpponent
                            | v2::PlayerRef::TargetOpponent => PlayerRelation::Opponent,
                            _ => unreachable!(),
                        };
                        SpellTargetShape::TargetingPlayerRelation {
                            player: rel,
                            single_target_only: single_only,
                        }
                    }
                    v2::SubjectRef::Player(
                        v2::PlayerRef::AnyPlayer
                        | v2::PlayerRef::EachPlayer
                        | v2::PlayerRef::TargetPlayer
                        | v2::PlayerRef::ThatPlayer,
                    ) => {
                        if single_only {
                            SpellTargetShape::TargetingOnlyPlayer
                        } else {
                            SpellTargetShape::TargetingPlayer
                        }
                    }
                    v2::SubjectRef::Group(_) | v2::SubjectRef::Each(_) | v2::SubjectRef::All(_) => {
                        let compact = lower_spell_target_obj(subj.as_ref(), ctx)?;
                        if single_only {
                            SpellTargetShape::TargetingOnlyObject(compact)
                        } else {
                            SpellTargetShape::TargetingObject(compact)
                        }
                    }
                    v2::SubjectRef::Compound(parts)
                    | v2::SubjectRef::CompoundChoice { items: parts, .. }
                        if parts.len() == 2 =>
                    {
                        let (player_rel, obj_part) = match (&parts[0], &parts[1]) {
                            (v2::SubjectRef::Player(p), obj) => {
                                (lower_spell_target_player(*p), obj)
                            }
                            (obj, v2::SubjectRef::Player(p)) => {
                                (lower_spell_target_player(*p), obj)
                            }
                            _ => (None, &parts[0]),
                        };
                        let Some(player) = player_rel else {
                            return Err(LoweringError::Unsupported(
                                "v2:spell-filter:targets-subject",
                            ));
                        };
                        let object = lower_spell_target_obj(obj_part, ctx)?;
                        SpellTargetShape::TargetingPlayerOrObject {
                            player,
                            object,
                            single_target_only: single_only,
                        }
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:spell-filter:targets-subject",
                        ));
                    }
                };
                if target_shape != SpellTargetShape::Any
                    && target_shape != shape
                    && !(target_shape == SpellTargetShape::SingleTarget
                        && matches!(
                            shape,
                            SpellTargetShape::TargetingOnlySource
                                | SpellTargetShape::TargetingOnlyPlayer
                                | SpellTargetShape::TargetingOnlyObject(_)
                                | SpellTargetShape::TargetingPlayerRelation {
                                    single_target_only: true,
                                    ..
                                }
                                | SpellTargetShape::TargetingPlayerOrObject {
                                    single_target_only: true,
                                    ..
                                }
                        ))
                {
                    return Err(LoweringError::Unsupported(
                        "v2:spell-filter:conflicting-target-shape",
                    ));
                }
                target_shape = shape;
            }
            v2::FilterPredicate::TargetsSinglePlayer => {
                if target_shape != SpellTargetShape::Any
                    && target_shape != SpellTargetShape::SingleTarget
                    && target_shape != SpellTargetShape::TargetingOnlyPlayer
                {
                    return Err(LoweringError::Unsupported(
                        "v2:spell-filter:conflicting-target-shape",
                    ));
                }
                target_shape = SpellTargetShape::TargetingOnlyPlayer;
            }
            v2::FilterPredicate::OfChosenCreatureType => {
                // Only promote to `SpellSpecialFilter::ChosenEntryCreatureType` when no other
                // object predicates exist, since `SpellFilter::matches_characteristics` short-circuits
                // on `ChosenEntryCreatureType`. Otherwise retain the predicate so `ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE`
                // composes with every other predicate cleanly.
                let pure_creature_spell = special == SpellSpecialFilter::None
                    && cleaned.all_types == ast::CardTypeMask::CREATURE
                    && cleaned.any_types.is_empty()
                    && cleaned.forbidden_types.is_empty()
                    && cleaned.required_supertypes.is_empty()
                    && cleaned.forbidden_supertypes.is_empty()
                    && cleaned.subtypes.is_empty()
                    && cleaned.forbidden_subtypes.is_empty()
                    && cleaned.any_colors.is_empty()
                    && cleaned.forbidden_colors.is_empty()
                    && cleaned.color_arity.is_none()
                    && cleaned.controller.is_none()
                    && cleaned.owner.is_none()
                    && cleaned.combat.is_none()
                    && cleaned.tapped.is_none()
                    && cleaned.token.is_none()
                    && cleaned.required_keywords.is_empty()
                    && cleaned.forbidden_keywords.is_empty()
                    && cleaned.stat_bounds.is_empty()
                    && cleaned.flags.is_empty()
                    && remaining_preds.is_empty();
                if pure_creature_spell {
                    special = SpellSpecialFilter::ChosenEntryCreatureType;
                } else {
                    remaining_preds.push(v2::FilterPredicate::OfChosenCreatureType);
                }
            }
            v2::FilterPredicate::WithActivatedAbility { .. }
            | v2::FilterPredicate::AttackedOrBlockedThisTurn => {
                return Err(LoweringError::Unsupported(
                    "v2:spell-filter:unsupported-predicate",
                ));
            }
            other => remaining_preds.push(other),
        }
    }
    cleaned.predicates = remaining_preds;

    let object = lower_object_filter(&cleaned, ctx)?;

    Ok(SpellFilter {
        object,
        cast_zone,
        target_shape,
        ordinal_this_turn,
        special,
        card_only: filter.any_card && !filter.any_spell,
        triggered_only: filter.is_triggered_ability,
    })
}

fn lower_shared_property(
    property: v2::SharedProperty,
) -> Option<spellwake_engine::program::SharedObjectProperty> {
    use spellwake_engine::program::SharedObjectProperty as P;
    match property {
        v2::SharedProperty::Color => Some(P::Color),
        v2::SharedProperty::CardType => Some(P::CardType),
        v2::SharedProperty::PermanentType => Some(P::PermanentType),
        v2::SharedProperty::CreatureType => Some(P::CreatureType),
        v2::SharedProperty::LandType => Some(P::LandType),
        v2::SharedProperty::Name => Some(P::Name),
        v2::SharedProperty::ManaValue => Some(P::ManaValue),
        v2::SharedProperty::Artist => Some(P::Artist),
        _ => None,
    }
}

fn lower_subject_to_relation_ref(
    subj: &v2::SubjectRef,
    ctx: &LowerCtx<'_>,
) -> Option<spellwake_engine::program::RelationReference> {
    use spellwake_engine::program::RelationReference;
    match subj {
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSource) => {
            Some(RelationReference::Source)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EquippedCreature
            | v2::AnaphoraRef::EnchantedPermanent,
        ) => Some(RelationReference::AttachedHost),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatToken,
        ) => {
            if ctx.has_object_target || ctx.has_spell_target {
                Some(RelationReference::Target)
            } else if ctx.last_moved_binding.is_some() {
                Some(RelationReference::LastMoved)
            } else if ctx.attached_host_antecedent {
                Some(RelationReference::AttachedHost)
            } else if ctx.in_trigger {
                Some(RelationReference::TriggerSubject)
            } else if ctx.self_antecedent {
                Some(RelationReference::Source)
            } else {
                None
            }
        }
        v2::SubjectRef::TargetObject { .. } if ctx.has_object_target => {
            Some(RelationReference::Target)
        }
        v2::SubjectRef::TopCardOf(v2::ZoneRef {
            zone: v2::ZoneKind::Library,
            owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
        }) => Some(RelationReference::ControllerTopLibraryCard),
        v2::SubjectRef::TopCardOf(v2::ZoneRef {
            zone: v2::ZoneKind::Library,
            owner: v2::ZoneOwner::Any,
        }) => Some(RelationReference::AnyTopLibraryCard),
        _ => None,
    }
}

pub(crate) fn extract_controller_land_threshold(
    cond: &v2::ConditionExpr,
) -> Option<(spellwake_engine::program::Comparison, i16)> {
    use spellwake_engine::program::Comparison;
    match cond {
        v2::ConditionExpr::Controls {
            player:
                v2::PlayerRef::ThatPlayer | v2::PlayerRef::ItsController | v2::PlayerRef::EachPlayer,
            filter,
            min_count,
        } if super::value::is_plain_land_filter(filter) => {
            Some((Comparison::GreaterOrEqual, i16::try_from(*min_count).ok()?))
        }
        v2::ConditionExpr::Not(inner) => match inner.as_ref() {
            v2::ConditionExpr::Controls {
                player:
                    v2::PlayerRef::ThatPlayer | v2::PlayerRef::ItsController | v2::PlayerRef::EachPlayer,
                filter,
                min_count,
            } if super::value::is_plain_land_filter(filter) && *min_count >= 1 => Some((
                Comparison::LessOrEqual,
                i16::try_from(min_count.saturating_sub(1)).ok()?,
            )),
            _ => None,
        },
        _ => None,
    }
}

fn extract_controller_graveyard_threshold(
    cond: &v2::ConditionExpr,
) -> Option<(spellwake_engine::program::Comparison, i16)> {
    let v2::ConditionExpr::Compare { lhs, op, rhs } = cond else {
        return None;
    };
    let is_gy_count = |expr: &v2::ValueExpr| match expr {
        v2::ValueExpr::PlayerStat {
            stat: ast::PlayerStatKind::CardsInGraveyard,
            ..
        } => true,
        v2::ValueExpr::Count(flt) => {
            flt.predicates.is_empty()
                && flt.stat_bounds.is_empty()
                && flt.any_types.is_empty()
                && flt.all_types.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.subtypes.is_empty()
                && matches!(
                    flt.zones.as_slice(),
                    [v2::ZoneRef {
                        zone: v2::ZoneKind::Graveyard,
                        owner: v2::ZoneOwner::ItsController
                            | v2::ZoneOwner::TheirControllers
                            | v2::ZoneOwner::ThatPlayer
                            | v2::ZoneOwner::Default,
                    }]
                )
        }
        _ => false,
    };
    if is_gy_count(lhs)
        && let v2::ValueExpr::Const(n) = rhs.as_ref()
    {
        let n = i16::try_from(*n).ok()?;
        return Some((super::atoms::lower_compare_op(*op), n));
    }
    None
}

fn apply_relation_predicate(
    clause: &mut ObjectClause,
    property: v2::SharedProperty,
    reference: spellwake_engine::program::RelationReference,
    negated: bool,
    match_all: bool,
    err_tag: &'static str,
) -> LowerResult<()> {
    if clause.relation_predicate.is_some() {
        return Err(LoweringError::Unsupported(err_tag));
    }
    let Some(prop) = lower_shared_property(property) else {
        return Err(LoweringError::Unsupported(err_tag));
    };
    clause.relation_predicate = Some(spellwake_engine::program::ObjectRelationPredicate {
        property: prop,
        reference,
        negated,
        match_all,
    });
    Ok(())
}

fn lower_dynamic_stat_bound(
    stat: spellwake_engine::program::FilterStatKind,
    op: ast::CompareOp,
    val: &v2::ValueExpr,
    ctx: &LowerCtx<'_>,
) -> Option<spellwake_engine::program::DynamicStatBound> {
    use spellwake_engine::program::{DynamicBoundValue, DynamicStatBound, FilterStatKind};
    let cmp = lower_compare_op(op);
    let value = match val {
        v2::ValueExpr::Devotion(mask) => DynamicBoundValue::Devotion(lower_color_mask(*mask)),
        v2::ValueExpr::DomainCount(v2::PlayerRef::You) => DynamicBoundValue::ControllerDomain,
        v2::ValueExpr::CoinsHeadsCount => DynamicBoundValue::CoinFlipsWon,
        v2::ValueExpr::CoinsTailsCount => DynamicBoundValue::CoinFlipsLost,
        v2::ValueExpr::HighestNotedNumberForCardsNamed(_) => {
            DynamicBoundValue::SourceDraftNotedMaxNumber
        }
        v2::ValueExpr::ChosenNumber
            if ctx.has_chosen_number
                || ctx.has_entry_chosen_number
                || ctx.bindings.last_chosen_number.is_some() =>
        {
            DynamicBoundValue::EntryChosenNumber(ctx.bindings.last_chosen_number)
        }
        v2::ValueExpr::Var(v2::VarName::X)
            if (ctx.has_chosen_number || ctx.has_entry_chosen_number)
                && ctx.bound_x_slot.is_none() =>
        {
            DynamicBoundValue::EntryChosenNumber(ctx.bindings.last_chosen_number)
        }
        v2::ValueExpr::Const(n) if stat == FilterStatKind::Loyalty => {
            DynamicBoundValue::Const(i16::try_from(*n).ok()?)
        }
        v2::ValueExpr::PlayerStat {
            player: v2::PlayerRef::ThatPlayer,
            stat: ast::PlayerStatKind::CardsInHand,
        } => DynamicBoundValue::ObjectControllerHandSize,
        v2::ValueExpr::CounterCount { subject, kind }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
            ) =>
        {
            let ck = lower_counter_kind(kind).ok()?;
            DynamicBoundValue::CandidateCounters(ck)
        }
        v2::ValueExpr::EventCountThisTurn {
            event: v2::TurnEventKind::LifeLost,
            player: Some(v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent),
            exclude_first: false,
        } => DynamicBoundValue::OpponentsLifeLostThisTurn,
        v2::ValueExpr::ObjectStat {
            subject,
            stat: rhs_stat,
        } => {
            let rhs_kind = match rhs_stat {
                ast::StatKind::Power => FilterStatKind::Power,
                ast::StatKind::Toughness => FilterStatKind::Toughness,
                ast::StatKind::ManaValue => FilterStatKind::ManaValue,
                ast::StatKind::Loyalty => return None,
            };
            let is_host = matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EquippedCreature
                        | v2::AnaphoraRef::EnchantedPermanent
                )
            ) || (ctx.attached_host_antecedent
                && !ctx.has_object_target
                && ctx.last_moved_binding.is_none()
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                ));
            if is_host {
                DynamicBoundValue::AttachedHostStat(rhs_kind)
            } else {
                return None;
            }
        }
        v2::ValueExpr::Count(flt)
            if flt.controller == Some(ast::ControllerRelation::You)
                && flt.zones.is_empty()
                && flt.predicates.is_empty()
                && flt.stat_bounds.is_empty()
                && flt.flags.is_empty()
                && !flt.subtypes.is_empty()
                && flt.subtypes.len() <= 2
                && (flt.subtypes.len() == 1 || flt.subtypes_match_any) =>
        {
            let first =
                match resolve_single_subtype(&flt.subtypes[0], ast::CardTypeMask::CREATURE, ctx)
                    .ok()?
                {
                    SingleSubtype::Creature(ct) => ct,
                    _ => return None,
                };
            let second = if let Some(s2) = flt.subtypes.get(1) {
                match resolve_single_subtype(s2, ast::CardTypeMask::CREATURE, ctx).ok()? {
                    SingleSubtype::Creature(ct) => Some(ct),
                    _ => return None,
                }
            } else {
                None
            };
            DynamicBoundValue::ControllerSubtypeUnionCount(first, second)
        }
        v2::ValueExpr::Count(flt)
            if flt.zones.len() == 1
                && flt.zones[0].zone == v2::ZoneKind::Graveyard
                && matches!(
                    flt.zones[0].owner,
                    v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers
                )
                && flt.predicates.is_empty()
                && flt.stat_bounds.is_empty()
                && flt.flags.is_empty()
                && flt.controller.is_none()
                && flt.owner.is_none()
                && flt.subtypes.is_empty()
                && flt.forbidden_subtypes.is_empty()
                && flt.any_colors.is_empty()
                && flt.forbidden_colors.is_empty()
                && flt.color_arity.is_none()
                && flt.required_supertypes.is_empty()
                && flt.forbidden_supertypes.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.required_keywords.is_empty()
                && flt.forbidden_keywords.is_empty()
                && flt.tapped.is_none()
                && flt.token.is_none()
                && flt.combat.is_none() =>
        {
            let mask = if !flt.all_types.is_empty() && flt.any_types.is_empty() {
                flt.all_types
            } else if !flt.any_types.is_empty() && flt.all_types.is_empty() {
                flt.any_types
            } else {
                return None;
            };
            if mask.0.count_ones() != 1 {
                return None;
            }
            let engine_mask = lower_engine_type_mask(mask);
            let card_type = [
                CardType::Artifact,
                CardType::Battle,
                CardType::Creature,
                CardType::Enchantment,
                CardType::Instant,
                CardType::Kindred,
                CardType::Land,
                CardType::Planeswalker,
                CardType::Sorcery,
            ]
            .into_iter()
            .find(|&ct| engine_mask.matches_all(&BTreeSet::from([ct])))?;
            DynamicBoundValue::ObjectControllerGraveyardTypeCount(card_type)
        }
        v2::ValueExpr::Add(lhs, rhs) => {
            if stat == FilterStatKind::ManaValue
                && op == ast::CompareOp::Ge
                && let (Some(n), v2::ValueExpr::Devotion(mask)) =
                    (lower_value_const(lhs), rhs.as_ref())
                && let Ok(n_u8) = u8::try_from(n)
            {
                return Some(DynamicStatBound {
                    stat: FilterStatKind::Const(n_u8),
                    op: spellwake_engine::program::Comparison::LessOrEqual,
                    value: DynamicBoundValue::CandidateColorManaSymbols(lower_color_mask(*mask)),
                });
            }
            let pair = if let Some(k) = lower_value_const(lhs) {
                Some((k, rhs.as_ref()))
            } else {
                lower_value_const(rhs).map(|k| (k, lhs.as_ref()))
            };
            if let Some((
                k,
                v2::ValueExpr::ObjectStat {
                    subject,
                    stat: rhs_stat,
                },
            )) = pair
                && let Ok(offset) = i8::try_from(k)
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ExiledObject
                            | v2::AnaphoraRef::TheExiledCard
                            | v2::AnaphoraRef::SacrificedObject
                            | v2::AnaphoraRef::DiscardedObject
                    )
                )
            {
                let rhs_kind = match rhs_stat {
                    ast::StatKind::Power => FilterStatKind::Power,
                    ast::StatKind::Toughness => FilterStatKind::Toughness,
                    ast::StatKind::ManaValue => FilterStatKind::ManaValue,
                    ast::StatKind::Loyalty => return None,
                };
                DynamicBoundValue::LastMovedStatOffset {
                    stat: rhs_kind,
                    offset,
                }
            } else {
                return None;
            }
        }
        v2::ValueExpr::Sub(lhs, rhs)
            if stat == FilterStatKind::Power
                && matches!(
                    rhs.as_ref(),
                    v2::ValueExpr::ObjectStat {
                        subject,
                        stat: ast::StatKind::Toughness,
                    } if matches!(
                        subject.as_ref(),
                        v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                    )
                ) =>
        {
            if let v2::ValueExpr::Add(a, b) = lhs.as_ref()
                && let (
                    v2::ValueExpr::ObjectStat {
                        subject: s1,
                        stat: ast::StatKind::Power,
                    },
                    v2::ValueExpr::ObjectStat {
                        subject: s2,
                        stat: ast::StatKind::Toughness,
                    },
                ) = (a.as_ref(), b.as_ref())
                && s1 == s2
                && ctx.in_trigger
                && matches!(
                    s1.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::It
                    )
                )
            {
                return Some(DynamicStatBound {
                    stat: FilterStatKind::TotalPowerAndToughness,
                    op: cmp,
                    value: DynamicBoundValue::TriggerSubjectStat(
                        FilterStatKind::TotalPowerAndToughness,
                    ),
                });
            }
            return None;
        }
        _ => return None,
    };
    Some(DynamicStatBound {
        stat,
        op: cmp,
        value,
    })
}
