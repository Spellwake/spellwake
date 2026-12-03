//! Strictly-typed lowering from `v2::ir::StaticAbility` to native `spellwake_engine`
//! static abilities (`StaticContinuousAbility`, `CastReduction`, `AttackRequirement`,
//! `SelfFlashPermission`, `GraveyardSelfCast`, `EntryTap`, `TemporaryRuleKind`, etc.).
//!
//! Every unhandled `v2::ir::StaticAbility` variant or modifier fails closed with
//! `Err(LoweringError::Unsupported("v2:..."))`. `StaticFlagKind::CostReductionRule`
//! explicitly returns `Err(LoweringError::Unsupported("v2:static-cost-reduction-rule"))`.

use std::collections::BTreeSet;
use std::num::NonZeroU8;

use crate::v2_lowering::filter::lower_filter_to_permanent_selector;

use spellwake_contracts::{
    RulesInteger,
    names::{EnglishCardName, ObjectNames},
};
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, ActivationRestriction, ExtraActivationCost},
    attachment::AttachAbility,
    characteristics::{
        AbilityChange, AbilityRemoval, ActivatedCostScope, BlockingKeywordIgnore,
        BlockingRestriction, CastKeywordCostKind, CastPermissionAltCost, CastPermissionRule,
        CastPermissionZone, CharacteristicBucket, Color, ColorOperation, CombatDeclarationTax,
        CombatSelector, ControllerSelector, DefiningPart, DefiningParts, GrantedSpellKeyword,
        HexproofQuality, InstructionSubtypeOperand, KeywordAbility, KeywordFamily, NameFilter,
        NameOperation, NumericExpression, NumericPair, PermanentSelector, PowerToughness,
        ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec, SelectorZoneScope,
        SpellCostModifier, SpellDiscount, StaticAbilityId, StaticColorOperand,
        StaticContinuousAbility, StaticDamageKind, StaticDamageOp, StaticDamageRecipient,
        StaticDamageRule, StaticDrawRule, StaticLandSubtypeOperand, StaticModifierRule,
        StaticNameOperand, StaticPart, StaticParts, StaticRestriction, StaticSubtypeOperand,
        StaticTypeChange, StaticUntapRule, StaticZone, SubtypeOperation, TriggerMultiplierEvent,
        TriggerMultiplierRule, TypeChangeSpec, TypeOperation, ZoneCastPermissionSpec,
    },
    effects::CounterKind as EngineCounterKind,
    land::{BasicLandType, EntryTap},
    mana::ManaCost,
    program::{
        AdditionalCastCost, AffectedPlayers, AttackCostSymbol, AttackRequirement,
        AttackTriggerMode, BodyTarget, CardType, CardTypeMask as EngineCardTypeMask, CastReduction,
        CastTimingRestriction, ColorMask as EngineColorMask, Comparison, ConditionalCastCost,
        ControllerFilter, DynamicStatAnchor, ExecutableBody, GraveyardSelfCast, Instruction,
        LibrarySearch, NextSpellCastKeyword, ObjectClause, ObjectFilter, ObjectFilterFlags,
        PlayerRelation, PlayerStatExpr, Program, ProgramKind, ResolutionCondition, ResolvingPlayer,
        SearchCardMatcher, SelfFlashPermission, SourceStateExpr, SpellCastZoneFilter, SpellFilter,
        Supertype, TemporaryRuleKind, TriggerGrouping, TriggerSpec, TriggeredAbility,
        ValueExpr as EngineValueExpr, ValueZone,
    },
    toolbox::{
        ApplyContinuousSpec, AttachOp, ContinuousPayload, MutateObjectSpec, ObjectMutation,
        ObjectQuery, TapStateOp,
    },
};
use spellwake_oracle_compiler::{
    ast::{
        CardTypeMask as AstCardTypeMask, ColorArity, ColorMask as AstColorMask, CombatState,
        ControllerRelation, StatKind, SupertypeMask as AstSupertypeMask,
    },
    v2::ir as v2,
};

use crate::v2_lowering::{
    atoms::{
        lower_affected_players, lower_card_type_set, lower_color_mask, lower_color_set,
        lower_counter_kind, lower_keyword_abilities, lower_keyword_ability, lower_resolving_player,
        lower_source_zone_filter, lower_step, lower_subject_to_query, lower_supertype_mask,
        lower_supertype_set,
    },
    card::lower_granted_face_with_restrictions,
    condition::{lower_resolution_condition, lower_static_source_condition},
    cost::{
        combine_restrictions, is_battlefield_only_source_cost, lower_activation_cost_parts,
        lower_activation_restrictions, lower_additional_cast_costs, lower_alternative_cast_costs,
        lower_conditional_alternative_cast_costs, lower_extra_cost_atom, lower_v2_fixed_mana_cost,
        lower_v2_mana_cost, merge_mana_cost,
    },
    ctx::{BodyAcc, LowerCtx},
    error::{LowerResult, LoweringError},
    filter::{
        is_creatures_with_abilities_filter, lower_object_filter, lower_permanent_selector,
        lower_spell_filter, lower_zoned_permanent_selector,
    },
    keywords::{
        GrantedKeywordParts, apply_face_keyword,
        is_chosen_creature_type_creatures_protection_filter, lower_granted_keywords,
    },
    replacement::{
        build_others_enter_with_counters_rule, build_self_entry_counter_ability,
        lower_conditional_replacement_into_program, lower_damage_recipient,
        lower_damage_source_filter, set_entry_tap,
    },
    value::{lower_pt_delta, lower_value_const, lower_value_expr},
};

fn extract_single_any_of(
    flt: &v2::ObjectFilter,
) -> Option<(v2::ObjectFilter, Vec<v2::ObjectFilter>)> {
    let mut found_idx: Option<usize> = None;
    for (i, pred) in flt.predicates.iter().enumerate() {
        if matches!(pred, v2::FilterPredicate::AnyOf(_)) {
            if found_idx.is_some() {
                return None;
            }
            found_idx = Some(i);
        }
    }
    let idx = found_idx?;
    let v2::FilterPredicate::AnyOf(branches) = &flt.predicates[idx] else {
        return None;
    };
    if branches.len() < 2 {
        return None;
    }
    let mut base = flt.clone();
    base.predicates.remove(idx);
    Some((base, branches.clone()))
}

fn merge_v2_filter_for_selector(
    base: &v2::ObjectFilter,
    extra: &v2::ObjectFilter,
) -> Option<v2::ObjectFilter> {
    if extra.is_ability || extra.any_spell || !extra.zones.is_empty() {
        return None;
    }
    if base.controller.is_some()
        && extra.controller.is_some()
        && base.controller != extra.controller
    {
        return None;
    }
    if base.owner.is_some() && extra.owner.is_some() && base.owner != extra.owner {
        return None;
    }
    if base.combat.is_some() && extra.combat.is_some() && base.combat != extra.combat {
        return None;
    }
    if base.tapped.is_some() && extra.tapped.is_some() && base.tapped != extra.tapped {
        return None;
    }
    if base.token.is_some() && extra.token.is_some() && base.token != extra.token {
        return None;
    }
    if base.color_arity.is_some()
        && extra.color_arity.is_some()
        && base.color_arity != extra.color_arity
    {
        return None;
    }
    if !base.any_types.is_empty() && !extra.any_types.is_empty() {
        return None;
    }
    if !base.any_colors.is_empty() && !extra.any_colors.is_empty() {
        return None;
    }
    if !base.subtypes.is_empty()
        && !extra.subtypes.is_empty()
        && base.subtypes_match_any != extra.subtypes_match_any
    {
        return None;
    }
    if !base.required_keywords.is_empty()
        && !extra.required_keywords.is_empty()
        && base.keywords_match_any != extra.keywords_match_any
    {
        return None;
    }

    let mut out = base.clone();
    out.all_types = out.all_types.union(extra.all_types);
    if out.any_types.is_empty() {
        out.any_types = extra.any_types;
    }
    out.forbidden_types = out.forbidden_types.union(extra.forbidden_types);
    out.required_supertypes = out.required_supertypes.union(extra.required_supertypes);
    out.forbidden_supertypes = out.forbidden_supertypes.union(extra.forbidden_supertypes);
    if out.subtypes.is_empty() {
        out.subtypes_match_any = extra.subtypes_match_any;
    }
    out.subtypes.extend(extra.subtypes.iter().cloned());
    out.forbidden_subtypes
        .extend(extra.forbidden_subtypes.iter().cloned());
    if out.any_colors.is_empty() {
        out.any_colors = extra.any_colors;
    }
    out.forbidden_colors = out.forbidden_colors.union(extra.forbidden_colors);
    if out.color_arity.is_none() {
        out.color_arity = extra.color_arity;
    }
    if out.controller.is_none() {
        out.controller = extra.controller;
    }
    if out.owner.is_none() {
        out.owner = extra.owner;
    }
    if out.combat.is_none() {
        out.combat = extra.combat;
    }
    if out.tapped.is_none() {
        out.tapped = extra.tapped;
    }
    if out.token.is_none() {
        out.token = extra.token;
    }
    if out.required_keywords.is_empty() {
        out.keywords_match_any = extra.keywords_match_any;
    }
    out.required_keywords
        .extend(extra.required_keywords.iter().copied());
    out.forbidden_keywords
        .extend(extra.forbidden_keywords.iter().copied());
    out.stat_bounds.extend(extra.stat_bounds.iter().cloned());
    out.flags = out.flags.union(extra.flags);
    out.predicates.extend(extra.predicates.iter().cloned());
    out.any_permanent |= extra.any_permanent;
    out.any_card |= extra.any_card;
    Some(out)
}

fn is_invertible_selector_branch(b: &v2::ObjectFilter) -> bool {
    let no_extra = b.forbidden_types.is_empty()
        && b.forbidden_supertypes.is_empty()
        && b.forbidden_subtypes.is_empty()
        && b.any_colors.is_empty()
        && b.forbidden_colors.is_empty()
        && b.color_arity.is_none()
        && b.controller.is_none()
        && b.owner.is_none()
        && b.zones.is_empty()
        && b.combat.is_none()
        && b.forbidden_keywords.is_empty()
        && b.stat_bounds.is_empty()
        && !b.any_permanent
        && !b.any_card
        && !b.any_spell
        && !b.is_ability;
    if !no_extra {
        return false;
    }
    let has_types = !b.all_types.is_empty() || !b.any_types.is_empty();
    let has_supertypes = !b.required_supertypes.is_empty();
    let has_subs = !b.subtypes.is_empty();
    let has_kws = !b.required_keywords.is_empty();
    let has_token = b.token.is_some();
    let has_tapped = b.tapped.is_some();
    let has_flags = !b.flags.is_empty();
    let has_preds = !b.predicates.is_empty();
    let axes = u8::from(has_types)
        + u8::from(has_supertypes)
        + u8::from(has_subs)
        + u8::from(has_kws)
        + u8::from(has_token)
        + u8::from(has_tapped)
        + u8::from(has_flags)
        + u8::from(has_preds);
    if axes != 1 {
        return false;
    }
    if has_types {
        return (b.all_types.0 | b.any_types.0).count_ones() == 1;
    }
    if has_supertypes {
        return b.required_supertypes.0.count_ones() == 1;
    }
    if has_subs {
        return b.subtypes.len() == 1;
    }
    if has_kws {
        return b.required_keywords.len() == 1;
    }
    if has_flags {
        return b.flags == v2::FilterFlags::ATTACKED_THIS_TURN
            || b.flags == v2::FilterFlags::IS_COMMANDER
            || b.flags == v2::FilterFlags::NOT_COMMANDER
            || b.flags == v2::FilterFlags::FACE_DOWN
            || b.flags == v2::FilterFlags::FACE_UP
            || b.flags == v2::FilterFlags::WITH_ANY_COUNTER
            || b.flags == v2::FilterFlags::WITHOUT_COUNTERS
            || b.flags == v2::FilterFlags::ENCHANTED
            || b.flags == v2::FilterFlags::EQUIPPED;
    }
    if has_preds {
        return matches!(
            b.predicates.as_slice(),
            [v2::FilterPredicate::HasCounterKind(_)]
                | [v2::FilterPredicate::HasNamedAbility(_)]
                | [v2::FilterPredicate::NamedSelf]
        );
    }
    true
}

fn invertible_branch_for_exclude(
    target: &v2::ObjectFilter,
    other: &v2::ObjectFilter,
) -> Option<v2::ObjectFilter> {
    let mut copy = target.clone();
    if copy.controller.is_some() && copy.controller == other.controller {
        copy.controller = None;
    }
    is_invertible_selector_branch(&copy).then_some(copy)
}

fn try_split_trailing_token_any_of_filter(flt: &v2::ObjectFilter) -> Option<Vec<v2::ObjectFilter>> {
    // Handle relative clauses parsed as `<head> that are <subtype(s)> and/or tokens`,
    // which `v2::filter` encodes as `base` (carrying the subtype(s)) plus a 1-element
    // trailing `FilterPredicate::AnyOf([ObjectFilter { token: Some(true), .. }])`.
    // Split into strictly mutually exclusive selectors so a token with that subtype
    // is never double-counted:
    //   1. `<head>` with `<subtype(s)>`
    //   2. `<head>` tokens without `<subtype(s)>`
    let mut found_idx: Option<usize> = None;
    for (i, pred) in flt.predicates.iter().enumerate() {
        if matches!(pred, v2::FilterPredicate::AnyOf(_)) {
            if found_idx.is_some() {
                return None;
            }
            found_idx = Some(i);
        }
    }
    let idx = found_idx?;
    let v2::FilterPredicate::AnyOf(branches) = &flt.predicates[idx] else {
        return None;
    };
    let [other] = branches.as_slice() else {
        return None;
    };
    if *other
        != (v2::ObjectFilter {
            token: Some(true),
            ..Default::default()
        })
    {
        return None;
    }
    let mut f1 = flt.clone();
    f1.predicates.remove(idx);
    if f1.any_spell
        || f1.is_ability
        || f1.token.is_some()
        || !f1.forbidden_subtypes.is_empty()
        || f1.subtypes.is_empty()
        || (f1.subtypes.len() > 1 && !f1.subtypes_match_any)
        || f1.flags.contains(v2::FilterFlags::DIFFERENT_NAMES)
        || f1.flags.contains(v2::FilterFlags::DIFFERENT_POWERS)
    {
        return None;
    }
    let mut f2 = f1.clone();
    let excluded_subtypes = std::mem::take(&mut f2.subtypes);
    f2.subtypes_match_any = false;
    f2.forbidden_subtypes = excluded_subtypes;
    f2.token = Some(true);
    Some(vec![f1, f2])
}

fn try_split_disjoint_any_of_filter(flt: &v2::ObjectFilter) -> Option<Vec<v2::ObjectFilter>> {
    if let Some(parts) = try_split_trailing_token_any_of_filter(flt) {
        return Some(parts);
    }
    let (base, branches) = extract_single_any_of(flt)?;
    if branches.len() != 2 {
        return None;
    }
    let (first_idx, second_idx, neg_first) =
        if let Some(neg) = invertible_branch_for_exclude(&branches[0], &branches[1]) {
            (0usize, 1usize, neg)
        } else {
            let neg = invertible_branch_for_exclude(&branches[1], &branches[0])?;
            (1usize, 0usize, neg)
        };
    let f1 = merge_v2_filter_for_selector(&base, &branches[first_idx])?;
    let mut f2 = merge_v2_filter_for_selector(&base, &branches[second_idx])?;
    f2.predicates.push(v2::FilterPredicate::Exclude(Box::new(
        v2::SubjectRef::Group(Box::new(neg_first)),
    )));
    Some(vec![f1, f2])
}

fn is_idempotent_static_keyword(kw: &v2::KeywordSpec) -> bool {
    matches!(
        kw.kind,
        v2::KeywordKind::Flying
            | v2::KeywordKind::FirstStrike
            | v2::KeywordKind::DoubleStrike
            | v2::KeywordKind::Deathtouch
            | v2::KeywordKind::Haste
            | v2::KeywordKind::Hexproof
            | v2::KeywordKind::Indestructible
            | v2::KeywordKind::Lifelink
            | v2::KeywordKind::Menace
            | v2::KeywordKind::Reach
            | v2::KeywordKind::Shroud
            | v2::KeywordKind::Trample
            | v2::KeywordKind::Vigilance
            | v2::KeywordKind::Defender
            | v2::KeywordKind::Flash
            | v2::KeywordKind::Fear
            | v2::KeywordKind::Intimidate
            | v2::KeywordKind::Shadow
            | v2::KeywordKind::Horsemanship
            | v2::KeywordKind::Skulk
            | v2::KeywordKind::Plainswalk
            | v2::KeywordKind::Islandwalk
            | v2::KeywordKind::Swampwalk
            | v2::KeywordKind::Mountainwalk
            | v2::KeywordKind::Forestwalk
            | v2::KeywordKind::Landwalk
            | v2::KeywordKind::Wither
            | v2::KeywordKind::Infect
            | v2::KeywordKind::Protection
            | v2::KeywordKind::Changeling
            | v2::KeywordKind::Devoid
            | v2::KeywordKind::Retrace
            | v2::KeywordKind::Warp
            | v2::KeywordKind::Flashback
            | v2::KeywordKind::Dash
            | v2::KeywordKind::Blitz
            | v2::KeywordKind::Evoke
            | v2::KeywordKind::JumpStart
    )
}

fn is_idempotent_rule_restriction(rule: &v2::RuleRestrictionKind) -> bool {
    match rule {
        v2::RuleRestrictionKind::CantAttack
        | v2::RuleRestrictionKind::CantBlock
        | v2::RuleRestrictionKind::CantBlockSubject(_)
        | v2::RuleRestrictionKind::CantBlockOrBeBlockedBy(_)
        | v2::RuleRestrictionKind::CantAttackOrBlock
        | v2::RuleRestrictionKind::CantBeBlocked
        | v2::RuleRestrictionKind::CantBeCountered
        | v2::RuleRestrictionKind::CantBeCopied
        | v2::RuleRestrictionKind::CantBeCast
        | v2::RuleRestrictionKind::CantBeTargetedBy(_)
        | v2::RuleRestrictionKind::CantBeBlockedBy(_)
        | v2::RuleRestrictionKind::CantBeBlockedExceptBy(_)
        | v2::RuleRestrictionKind::CantBeBlockedByMoreThan(_)
        | v2::RuleRestrictionKind::CantBeBlockedExceptByCount(_)
        | v2::RuleRestrictionKind::CantAttackTarget(_)
        | v2::RuleRestrictionKind::CantAttackUnlessDefendingControls(_)
        | v2::RuleRestrictionKind::CantAttackUnless(_)
        | v2::RuleRestrictionKind::CantBlockUnless(_)
        | v2::RuleRestrictionKind::CantAttackOrBlockUnless(_)
        | v2::RuleRestrictionKind::CanBlockOnly(_)
        | v2::RuleRestrictionKind::DamageCantBePrevented
        | v2::RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { .. }
        | v2::RuleRestrictionKind::MustBeBlocked
        | v2::RuleRestrictionKind::CantAttackAlone
        | v2::RuleRestrictionKind::CantBlockAlone
        | v2::RuleRestrictionKind::CantAttackOrBlockAlone
        | v2::RuleRestrictionKind::CantBecomeUntapped
        | v2::RuleRestrictionKind::CantBeEnchantedBy(_)
        | v2::RuleRestrictionKind::CantPhaseOut
        | v2::RuleRestrictionKind::CantEnterBattlefield { .. }
        | v2::RuleRestrictionKind::CantHaveCountersPutOn
        | v2::RuleRestrictionKind::CanBeTargetedWithoutHexproof
        | v2::RuleRestrictionKind::CantCauseSacrificeOrExile { .. }
        | v2::RuleRestrictionKind::CantPhaseIn
        | v2::RuleRestrictionKind::CantBeSacrificed
        | v2::RuleRestrictionKind::CantTransform
        | v2::RuleRestrictionKind::CantBeTurnedFaceUp { .. }
        | v2::RuleRestrictionKind::CantBeEquipped
        | v2::RuleRestrictionKind::CantBeEnchanted
        | v2::RuleRestrictionKind::CantHaveSpecificCounters(_)
        | v2::RuleRestrictionKind::CantHaveMoreThanCounters { .. }
        | v2::RuleRestrictionKind::CantBeCounteredBy(_)
        | v2::RuleRestrictionKind::CantBeDestroyedByMultipleSources
        | v2::RuleRestrictionKind::CantCrewVehicles
        | v2::RuleRestrictionKind::CantCauseDiscardOrSacrifice(_)
        | v2::RuleRestrictionKind::CantCauseSearchLibrary(_)
        | v2::RuleRestrictionKind::ActivatedAbilitiesWithTapCantBeActivated
        | v2::RuleRestrictionKind::CategoryAbilitiesCantBeActivated(_)
        | v2::RuleRestrictionKind::CantGainControlOfByOthers
        | v2::RuleRestrictionKind::CantBecomeSuspected
        | v2::RuleRestrictionKind::CantAttackPlayerAlreadyAttackedThisTurn
        | v2::RuleRestrictionKind::CantAttackDuringExtraTurns
        | v2::RuleRestrictionKind::MustBeBlockedByFilter(_)
        | v2::RuleRestrictionKind::MustBeBlockedByAtLeast(_)
        | v2::RuleRestrictionKind::CountersCantBeRemoved(_)
        | v2::RuleRestrictionKind::CombatDamageCantBePrevented
        | v2::RuleRestrictionKind::DamageNotRemovedDuringCleanup
        | v2::RuleRestrictionKind::DamageDoesntCauseLifeLoss
        | v2::RuleRestrictionKind::CanBeTargetedIgnoringHexproof { .. }
        | v2::RuleRestrictionKind::CantBeRegenerated { this_turn: false }
        | v2::RuleRestrictionKind::AllAbleMustBlockSelf(_)
        | v2::RuleRestrictionKind::CombatDamageByFilterCantBePrevented(_)
        | v2::RuleRestrictionKind::MustBeBlockedByExactly(_)
        | v2::RuleRestrictionKind::CantBeAttackedExceptBy(_)
        | v2::RuleRestrictionKind::RevealedAndCantBePlayed
        | v2::RuleRestrictionKind::CantCastSharingColorWithMostRecentSpell => true,
        v2::RuleRestrictionKind::AreGoaded
        | v2::RuleRestrictionKind::CantBeBlockedExceptByFlyingAndChosenPile
        | v2::RuleRestrictionKind::BlockedOnlyBySameSector
        | v2::RuleRestrictionKind::DamageToFilterCantBePreventedOrRedirected { .. }
        | v2::RuleRestrictionKind::CantBeRegenerated { .. }
        | v2::RuleRestrictionKind::CantPlayOrCastExpansion(_)
        | v2::RuleRestrictionKind::CantDraftRestOfRound
        | v2::RuleRestrictionKind::CantLookAtPacksMustDraftRandom => false,
    }
}

fn try_split_any_of_filter_idempotent(flt: &v2::ObjectFilter) -> Option<Vec<v2::ObjectFilter>> {
    if let Some(parts) = try_split_trailing_token_any_of_filter(flt) {
        return Some(parts);
    }
    let (base, branches) = extract_single_any_of(flt)?;
    let mut out = Vec::with_capacity(branches.len());
    for b in &branches {
        out.push(merge_v2_filter_for_selector(&base, b)?);
    }
    Some(out)
}

fn rebuild_group_subject(orig: &v2::SubjectRef, flt: v2::ObjectFilter) -> v2::SubjectRef {
    match orig {
        v2::SubjectRef::All(_) => v2::SubjectRef::All(Box::new(flt)),
        v2::SubjectRef::Each(_) => v2::SubjectRef::Each(Box::new(flt)),
        _ => v2::SubjectRef::Group(Box::new(flt)),
    }
}

fn normalize_compound_static_subjects(parts: &[v2::SubjectRef]) -> Option<Vec<v2::SubjectRef>> {
    if parts.is_empty() {
        return None;
    }
    let mut seen_unscoped_group = false;
    let mut ambiguous = false;
    for part in parts {
        if let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) = part {
            if f.controller.is_none() && f.owner.is_none() {
                seen_unscoped_group = true;
            } else if seen_unscoped_group {
                ambiguous = true;
            }
        }
    }
    if !ambiguous {
        // Also propagate shared trailing zones (e.g. "Artifact cards and red creature cards in your hand").
        let all_groups = parts.iter().all(|p| {
            matches!(
                p,
                v2::SubjectRef::Group(_) | v2::SubjectRef::All(_) | v2::SubjectRef::Each(_)
            )
        });
        if all_groups
            && let Some(
                v2::SubjectRef::Group(last_f)
                | v2::SubjectRef::All(last_f)
                | v2::SubjectRef::Each(last_f),
            ) = parts.last()
            && !last_f.zones.is_empty()
            && parts[..parts.len() - 1].iter().all(|p| match p {
                v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
                    f.zones.is_empty()
                }
                _ => false,
            })
        {
            let mut out = parts.to_vec();
            for p in &mut out[..parts.len() - 1] {
                if let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) =
                    p
                {
                    f.zones = last_f.zones.clone();
                }
            }
            return Some(out);
        }
        return Some(parts.to_vec());
    }
    // Propagate a shared trailing controller/owner modifier across conjunct groups
    // (e.g. "Creatures and nonbasic lands your opponents control enter tapped").
    let all_groups = parts.iter().all(|p| {
        matches!(
            p,
            v2::SubjectRef::Group(_) | v2::SubjectRef::All(_) | v2::SubjectRef::Each(_)
        )
    });
    if !all_groups {
        return None;
    }
    let (trailing_ctrl, trailing_owner) = match parts.last()? {
        v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
            (f.controller, f.owner)
        }
        _ => return None,
    };
    if trailing_ctrl.is_none() && trailing_owner.is_none() {
        return None;
    }
    let earlier_all_unscoped = parts[..parts.len() - 1].iter().all(|p| match p {
        v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
            f.controller.is_none() && f.owner.is_none()
        }
        _ => false,
    });
    if !earlier_all_unscoped {
        return None;
    }
    let mut out = Vec::with_capacity(parts.len());
    for (idx, part) in parts.iter().enumerate() {
        if idx + 1 == parts.len() {
            out.push(part.clone());
        } else {
            let updated = match part {
                v2::SubjectRef::Group(f) => {
                    let mut nf = f.as_ref().clone();
                    nf.controller = trailing_ctrl;
                    nf.owner = trailing_owner;
                    v2::SubjectRef::Group(Box::new(nf))
                }
                v2::SubjectRef::All(f) => {
                    let mut nf = f.as_ref().clone();
                    nf.controller = trailing_ctrl;
                    nf.owner = trailing_owner;
                    v2::SubjectRef::All(Box::new(nf))
                }
                v2::SubjectRef::Each(f) => {
                    let mut nf = f.as_ref().clone();
                    nf.controller = trailing_ctrl;
                    nf.owner = trailing_owner;
                    v2::SubjectRef::Each(Box::new(nf))
                }
                _ => part.clone(),
            };
            out.push(updated);
        }
    }
    Some(out)
}

/// Lower a `v2::StaticAbility` directly onto a permanent or spell [`Program`].
///
/// # Errors
/// Returns [`LoweringError::Unsupported`] whenever the static ability has no faithful
/// native engine representation.
pub(crate) fn lower_static_into_program(
    ability: &v2::StaticAbility,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    // Fan out `SubjectRef::Compound(parts)` onto one static ability per conjunct whenever no
    // earlier unscoped group could be missing a shared trailing controller/owner modifier.
    match ability {
        v2::StaticAbility::ContinuousModifyPT {
            subject: v2::SubjectRef::Compound(parts),
            power,
            toughness,
            grant_keywords,
            scale,
            condition,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::ContinuousModifyPT {
                        subject: part.clone(),
                        power: *power,
                        toughness: *toughness,
                        grant_keywords: grant_keywords.clone(),
                        scale: scale.clone(),
                        condition: condition.clone(),
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::GrantKeywords {
            subject: v2::SubjectRef::Compound(parts),
            keywords,
            condition,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::GrantKeywords {
                        subject: part.clone(),
                        keywords: keywords.clone(),
                        condition: condition.clone(),
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::GrantAbility {
            subject: v2::SubjectRef::Compound(parts),
            ability: face,
            condition,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::GrantAbility {
                        subject: part.clone(),
                        ability: face.clone(),
                        condition: condition.clone(),
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::RuleRestriction {
            subject: Some(v2::SubjectRef::Compound(parts)),
            rule,
            condition,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::RuleRestriction {
                        subject: Some(part.clone()),
                        rule: rule.clone(),
                        condition: condition.clone(),
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::SubjectRule {
            subject: v2::SubjectRef::Compound(parts),
            rule,
            condition,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::SubjectRule {
                        subject: part.clone(),
                        rule: rule.clone(),
                        condition: condition.clone(),
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::RemoveAllAbilities {
            subject: v2::SubjectRef::Compound(parts),
            except_mana,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::RemoveAllAbilities {
                        subject: part.clone(),
                        except_mana: *except_mana,
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::SetBasePT {
            subject: v2::SubjectRef::Compound(parts),
            power,
            toughness,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::SetBasePT {
                        subject: part.clone(),
                        power: *power,
                        toughness: *toughness,
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::EntersWithCountersStatic {
            subject: v2::SubjectRef::Compound(parts),
            kind,
            count,
            additional,
            condition,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::EntersWithCountersStatic {
                        subject: part.clone(),
                        kind: kind.clone(),
                        count: count.clone(),
                        additional: *additional,
                        condition: condition.clone(),
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::SetSubtypes {
            subject: v2::SubjectRef::Compound(parts),
            subtypes,
            keep_existing,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::SetSubtypes {
                        subject: part.clone(),
                        subtypes: subtypes.clone(),
                        keep_existing: *keep_existing,
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::SetCardTypes {
            subject: v2::SubjectRef::Compound(parts),
            card_types,
            keep_existing,
        } if let Some(expanded) = normalize_compound_static_subjects(parts) => {
            for part in &expanded {
                lower_static_into_program(
                    &v2::StaticAbility::SetCardTypes {
                        subject: part.clone(),
                        card_types: *card_types,
                        keep_existing: *keep_existing,
                    },
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
        v2::StaticAbility::ContinuousModifyPT {
            subject:
                subj @ (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)),
            power,
            toughness,
            grant_keywords,
            scale,
            condition,
        } => {
            if let Some(parts) = try_split_disjoint_any_of_filter(f) {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::ContinuousModifyPT {
                            subject: rebuild_group_subject(subj, part),
                            power: *power,
                            toughness: *toughness,
                            grant_keywords: grant_keywords.clone(),
                            scale: scale.clone(),
                            condition: condition.clone(),
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
        }
        v2::StaticAbility::GrantKeywords {
            subject:
                subj @ (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)),
            keywords,
            condition,
        } if !f.any_spell && keywords.iter().all(is_idempotent_static_keyword) => {
            if let Some(parts) = try_split_any_of_filter_idempotent(f) {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::GrantKeywords {
                            subject: rebuild_group_subject(subj, part),
                            keywords: keywords.clone(),
                            condition: condition.clone(),
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
        }
        v2::StaticAbility::RemoveAllAbilities {
            subject:
                subj @ (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)),
            except_mana,
        } => {
            if let Some(parts) = try_split_any_of_filter_idempotent(f) {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::RemoveAllAbilities {
                            subject: rebuild_group_subject(subj, part),
                            except_mana: *except_mana,
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
        }
        v2::StaticAbility::SetBasePT {
            subject:
                subj @ (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)),
            power,
            toughness,
        } => {
            if let Some(parts) = try_split_any_of_filter_idempotent(f) {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::SetBasePT {
                            subject: rebuild_group_subject(subj, part),
                            power: *power,
                            toughness: *toughness,
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
        }
        v2::StaticAbility::RuleRestriction {
            subject:
                Some(
                    subj @ (v2::SubjectRef::All(f)
                    | v2::SubjectRef::Each(f)
                    | v2::SubjectRef::Group(f)),
                ),
            rule,
            condition,
        } if !f.any_spell && is_idempotent_rule_restriction(rule) => {
            if let Some(parts) = try_split_any_of_filter_idempotent(f) {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::RuleRestriction {
                            subject: Some(rebuild_group_subject(subj, part)),
                            rule: rule.clone(),
                            condition: condition.clone(),
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
        }
        v2::StaticAbility::SetCardTypes {
            subject:
                subj @ (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)),
            card_types,
            keep_existing,
        } => {
            if let Some(parts) = try_split_any_of_filter_idempotent(f) {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::SetCardTypes {
                            subject: rebuild_group_subject(subj, part),
                            card_types: *card_types,
                            keep_existing: *keep_existing,
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
        }
        v2::StaticAbility::SetSubtypes {
            subject:
                subj @ (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)),
            subtypes,
            keep_existing,
        } => {
            if let Some(parts) = try_split_any_of_filter_idempotent(f) {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::SetSubtypes {
                            subject: rebuild_group_subject(subj, part),
                            subtypes: subtypes.clone(),
                            keep_existing: *keep_existing,
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
        }
        v2::StaticAbility::SubjectRule {
            subject:
                subj @ (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)),
            rule,
            condition,
        } if matches!(
            rule,
            v2::SubjectStaticRule::CanAttackWithDefender
                | v2::SubjectStaticRule::DoesntUntap
                | v2::SubjectStaticRule::MustAttack
                | v2::SubjectStaticRule::EntersTapped
                | v2::SubjectStaticRule::EntersUntapped
                | v2::SubjectStaticRule::AssignDamageAsUnblocked
                | v2::SubjectStaticRule::AllMustBlock
                | v2::SubjectStaticRule::RemoveTypes(_)
                | v2::SubjectStaticRule::SetSupertypes { .. }
                | v2::SubjectStaticRule::LoseAllLandTypes
                | v2::SubjectStaticRule::LoseAllCreatureTypes
                | v2::SubjectStaticRule::SetColors { .. }
                | v2::SubjectStaticRule::LoseKeywords(_)
                | v2::SubjectStaticRule::CantHaveOrGainKeywords(_)
        ) =>
        {
            if let Some(parts) = try_split_any_of_filter_idempotent(f) {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::SubjectRule {
                            subject: rebuild_group_subject(subj, part),
                            rule: rule.clone(),
                            condition: condition.clone(),
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
        }
        _ => {}
    }

    match ability {
        v2::StaticAbility::ContinuousModifyPT {
            subject,
            power,
            toughness,
            grant_keywords,
            scale,
            condition,
        } => {
            let prev_pt_host_ant = ctx.attached_host_antecedent;
            if condition.as_ref().is_some_and(condition_uses_attached_host) {
                ctx.attached_host_antecedent = true;
            }
            let selector_res = lower_subject_to_permanent_selector(subject, ctx);
            ctx.attached_host_antecedent = prev_pt_host_ant;
            let selector = selector_res?;
            let per_attached_equipment = match scale.as_deref() {
                Some(v2::ValueExpr::Count(flt)) => {
                    flt.all_types.is_empty()
                        && flt.any_types.is_empty()
                        && flt.forbidden_types.is_empty()
                        && flt.required_supertypes.is_empty()
                        && flt.forbidden_supertypes.is_empty()
                        && flt.subtypes.len() == 1
                        && flt.subtypes[0].eq_ignore_ascii_case("Equipment")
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
                        && matches!(
                            flt.predicates.as_slice(),
                            [v2::FilterPredicate::AttachedTo(host)]
                                if matches!(
                                    host.as_ref(),
                                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                                )
                        )
                }
                _ => false,
            };
            let is_own_color = matches!(
                scale.as_deref(),
                Some(v2::ValueExpr::ColorCount(color_subj))
                    if is_own_color_count_subject(color_subj, subject)
            );
            if per_attached_equipment || is_own_color {
                let delta_coeff = |d: v2::PtDelta| -> LowerResult<i64> {
                    match d {
                        v2::PtDelta::Fixed(k) => Ok(i64::from(k)),
                        v2::PtDelta::PlusX => Ok(1),
                        v2::PtDelta::MinusX => Ok(-1),
                        v2::PtDelta::PlusY | v2::PtDelta::MinusY => {
                            Err(LoweringError::Unsupported("v2:stage4c:static-pt-delta-y"))
                        }
                    }
                };
                let p_coeff = delta_coeff(*power)?;
                let t_coeff = delta_coeff(*toughness)?;
                let mut parts = Vec::new();
                if p_coeff != 0 || t_coeff != 0 || grant_keywords.is_empty() {
                    parts.push(StaticPart::ModifyPTPerOwnColor {
                        power: RulesInteger::from(p_coeff),
                        toughness: RulesInteger::from(t_coeff),
                        per_attached_equipment,
                    });
                }
                if !grant_keywords.is_empty() {
                    append_battlefield_keyword_grants(grant_keywords, &mut parts, ctx)?;
                }
                let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector,
                        parts: StaticParts(parts),
                    },
                    cond,
                );
            }
            if let Some(recipient_metric) =
                try_lower_per_recipient_pt_scale(scale.as_deref(), subject, ctx)?
            {
                let delta_coeff = |d: v2::PtDelta| -> LowerResult<i64> {
                    match d {
                        v2::PtDelta::Fixed(k) => Ok(i64::from(k)),
                        v2::PtDelta::PlusX => Ok(1),
                        v2::PtDelta::MinusX => Ok(-1),
                        v2::PtDelta::PlusY | v2::PtDelta::MinusY => {
                            Err(LoweringError::Unsupported("v2:stage4c:static-pt-delta-y"))
                        }
                    }
                };
                let p_coeff = delta_coeff(*power)?;
                let t_coeff = delta_coeff(*toughness)?;
                let scale_metric = |coeff: i64| -> NumericExpression {
                    if coeff == 0 {
                        NumericExpression::Literal(0.into())
                    } else if coeff == 1 {
                        NumericExpression::PerRecipient(recipient_metric.clone())
                    } else {
                        NumericExpression::Scale {
                            expr: Box::new(NumericExpression::PerRecipient(
                                recipient_metric.clone(),
                            )),
                            multiplier: RulesInteger::from(coeff),
                            offset: 0.into(),
                        }
                    }
                };
                let mut parts = Vec::new();
                if p_coeff != 0 || t_coeff != 0 || grant_keywords.is_empty() {
                    parts.push(StaticPart::ModifyPT(NumericPair {
                        power: scale_metric(p_coeff),
                        toughness: scale_metric(t_coeff),
                    }));
                }
                if !grant_keywords.is_empty() {
                    append_battlefield_keyword_grants(grant_keywords, &mut parts, ctx)?;
                }
                let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector,
                        parts: StaticParts(parts),
                    },
                    cond,
                );
            }
            let prev_self_ant = ctx.self_antecedent;
            let prev_host_ant = ctx.attached_host_antecedent;
            if matches!(subject, v2::SubjectRef::SelfObject) {
                ctx.self_antecedent = true;
            } else if matches!(
                subject,
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EquippedCreature
                        | v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EnchantedPermanent
                )
            ) {
                ctx.attached_host_antecedent = true;
            }
            let has_chosen_player = program_has_entry_chosen_player(program);
            let pair_res =
                lower_static_pt_pair(*power, *toughness, scale.as_deref(), has_chosen_player, ctx);
            let desugared_common_color: Option<v2::ConditionExpr> =
                if let Some(v2::ConditionExpr::SharesTypeWith {
                    subject: cs,
                    other: co,
                    kind: v2::SharedProperty::Color,
                }) = condition.as_ref()
                    && matches!(cs.as_ref(), v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them))
                    && matches!(co.as_ref(), v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them))
                    && let v2::SubjectRef::Group(subj_flt)
                    | v2::SubjectRef::All(subj_flt)
                    | v2::SubjectRef::Each(subj_flt) = subject
                    && subj_flt.any_colors.is_empty()
                    && subj_flt.forbidden_colors.is_empty()
                {
                    let colors = [
                        spellwake_oracle_compiler::ast::ColorMask::WHITE,
                        spellwake_oracle_compiler::ast::ColorMask::BLUE,
                        spellwake_oracle_compiler::ast::ColorMask::BLACK,
                        spellwake_oracle_compiler::ast::ColorMask::RED,
                        spellwake_oracle_compiler::ast::ColorMask::GREEN,
                    ];
                    let mut acc: Option<v2::ConditionExpr> = None;
                    for cm in colors {
                        let mut f = (**subj_flt).clone();
                        f.forbidden_colors = f.forbidden_colors.union(cm);
                        let term = v2::ConditionExpr::Compare {
                            lhs: Box::new(v2::ValueExpr::Count(Box::new(f))),
                            op: spellwake_oracle_compiler::ast::CompareOp::Eq,
                            rhs: Box::new(v2::ValueExpr::Const(0)),
                        };
                        acc = Some(match acc {
                            None => term,
                            Some(prev) => v2::ConditionExpr::Or(Box::new(prev), Box::new(term)),
                        });
                    }
                    acc
                } else {
                    None
                };
            let cond_res = if pair_res.is_ok() {
                let target_cond = desugared_common_color.as_ref().or(condition.as_ref());
                match lower_opt_static_cond(target_cond, ctx) {
                    Ok(c) => Ok(c),
                    Err(LoweringError::Unsupported("v2:static-cond:not-world-evaluable"))
                        if has_chosen_player =>
                    {
                        if let Some(c) = target_cond {
                            let mut rc = lower_resolution_condition(c, ctx)?;
                            bind_chosen_player_in_world_expr(&mut rc.left);
                            bind_chosen_player_in_world_expr(&mut rc.right);
                            if rc.is_world_evaluable() {
                                Ok(Some(
                                    spellwake_engine::toolbox::ConditionExpr::from_resolution(rc),
                                ))
                            } else {
                                Err(LoweringError::Unsupported(
                                    "v2:static-cond:not-world-evaluable",
                                ))
                            }
                        } else {
                            Ok(None)
                        }
                    }
                    Err(err) => Err(err),
                }
            } else {
                Ok(None)
            };
            ctx.self_antecedent = prev_self_ant;
            ctx.attached_host_antecedent = prev_host_ant;
            let pair = pair_res?;
            let cond = cond_res?;
            let mut parts = Vec::new();
            let zero_delta = matches!(
                (&pair.power, &pair.toughness),
                (NumericExpression::Literal(p), NumericExpression::Literal(t))
                    if *p == RulesInteger::from(0) && *t == RulesInteger::from(0)
            );
            if !zero_delta || grant_keywords.is_empty() {
                parts.push(StaticPart::ModifyPT(pair));
            }
            if !grant_keywords.is_empty() {
                append_battlefield_keyword_grants(grant_keywords, &mut parts, ctx)?;
            }
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector,
                    parts: StaticParts(parts),
                },
                cond,
            )
        }
        v2::StaticAbility::GrantKeywords {
            subject,
            keywords,
            condition,
        } => {
            let prev_host_ant = ctx.attached_host_antecedent;
            if subject_is_attached_host(subject)
                || condition
                    .as_ref()
                    .is_some_and(condition_mentions_attached_host)
            {
                ctx.attached_host_antecedent = true;
            }
            let res = lower_grant_keywords_into_program(
                subject,
                keywords,
                condition.as_ref(),
                program,
                ctx,
            );
            ctx.attached_host_antecedent = prev_host_ant;
            res
        }
        v2::StaticAbility::GrantAbility {
            subject,
            ability: face,
            condition,
        } => lower_grant_ability_into_program(subject, face, condition.as_ref(), program, ctx),
        v2::StaticAbility::CostModifier {
            subject,
            self_spell,
            delta,
            less,
            scale,
            min_mana,
            condition,
        } => lower_cost_modifier_into_program(
            subject,
            *self_spell,
            delta,
            *less,
            scale.as_ref(),
            *min_mana,
            condition.as_ref(),
            program,
            ctx,
        ),
        v2::StaticAbility::RuleRestriction {
            subject,
            rule,
            condition,
        } => {
            let prev_host_ant = ctx.attached_host_antecedent;
            if subject.as_ref().is_some_and(subject_is_attached_host)
                || condition
                    .as_ref()
                    .is_some_and(condition_mentions_attached_host)
            {
                ctx.attached_host_antecedent = true;
            }
            let res = lower_rule_restriction_into_program(
                subject.as_ref(),
                rule,
                condition.as_ref(),
                program,
                ctx,
            );
            ctx.attached_host_antecedent = prev_host_ant;
            res
        }
        v2::StaticAbility::PlayerRestriction {
            player,
            restriction,
            condition,
        } => lower_player_restriction_into_program(
            *player,
            *restriction,
            condition.as_ref(),
            program,
            ctx,
        ),
        v2::StaticAbility::SkipStep { player, step } => {
            let rel = lower_static_player_relation(*player)?;
            let engine_step = lower_step(*step)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::SkipStep {
                        player: rel,
                        step: engine_step,
                    },
                },
                None,
            )
        }
        v2::StaticAbility::SetSubtypes {
            subject,
            subtypes,
            keep_existing,
        } => lower_set_subtypes_into_program(subject, subtypes, *keep_existing, program, ctx),
        v2::StaticAbility::SetCardTypes {
            subject,
            card_types,
            keep_existing,
        } => lower_set_card_types_into_program(subject, *card_types, *keep_existing, program, ctx),
        v2::StaticAbility::Conditional { condition, inner } => {
            // "If you cast this spell this way, X can't be 0." (Light Up the Night flashback)
            if matches!(
                condition,
                v2::ConditionExpr::EventCheck(v2::EventCheckKind::PriorObjectEvent(
                    v2::PriorActionKind::CastThisWay
                ))
            ) && matches!(
                inner.as_ref(),
                v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::XCantBeZero)
            ) {
                let restriction = CastTimingRestriction::WhenAlternativeCast(Box::new(
                    CastTimingRestriction::XNonZero,
                ));
                program.cast_timing = Some(match program.cast_timing.take() {
                    None => restriction,
                    Some(CastTimingRestriction::All(mut items)) => {
                        items.push(restriction);
                        CastTimingRestriction::All(items)
                    }
                    Some(prev) => CastTimingRestriction::All(vec![prev, restriction]),
                });
                return Ok(());
            }
            // "Prevent all damage that would be dealt to a creature by another creature if they
            // share a color." (Well-Laid Plans)
            if let v2::ConditionExpr::SharesTypeWith {
                subject: cond_subj,
                other: cond_other,
                kind: v2::SharedProperty::Color,
            } = condition
                && matches!(
                    cond_subj.as_ref(),
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
                )
                && matches!(
                    cond_other.as_ref(),
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
                )
                && let v2::StaticAbility::PreventDamageStatic {
                    combat_only: false,
                    noncombat_only: false,
                    source:
                        Some(
                            v2::SubjectRef::All(f)
                            | v2::SubjectRef::Each(f)
                            | v2::SubjectRef::Group(f),
                        ),
                    target,
                } = inner.as_ref()
            {
                let mut cleaned = f.as_ref().clone();
                cleaned.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
                let (src_flt, src_ctrl) = lower_damage_source_filter(Some(&cleaned), ctx)?;
                let recipient = match target {
                    None => StaticDamageRecipient::Any,
                    Some(t) => lower_damage_recipient(t, ctx)?,
                };
                return push_static_ability(
                    program,
                    StaticContinuousAbility::DamageRule {
                        id: ctx.alloc_static_id(),
                        rule: StaticDamageRule::ModifyDamage {
                            source: src_flt,
                            source_controller: src_ctrl,
                            recipient,
                            kind: StaticDamageKind::OtherPermanentSharingColor,
                            op: StaticDamageOp::PreventAll,
                        },
                    },
                    None,
                );
            }
            // "If ~ hasn't been exerted this turn, you may exert it as it attacks." (Combat Celebrant)
            if matches!(
                condition,
                v2::ConditionExpr::Not(inner_c)
                    if matches!(
                        inner_c.as_ref(),
                        v2::ConditionExpr::Flag(v2::ConditionFlag::FirstTimeEachTurn)
                    )
            ) && matches!(
                inner.as_ref(),
                v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::MayExertOnAttack)
            ) {
                let not_exerted_cond = spellwake_engine::toolbox::ConditionExpr::from_resolution(
                    ResolutionCondition {
                        left: EngineValueExpr::SourceState(SourceStateExpr::ExertedThisTurn),
                        comparison: Comparison::Equal,
                        right: EngineValueExpr::literal(0),
                    },
                );
                program.triggered.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::attacks(
                        ObjectFilter::self_object(),
                        AttackTriggerMode::Individual {
                            capture_defender: false,
                        },
                    )
                    .only_if_rechecked(not_exerted_cond),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![
                            Instruction::OptionalSequence {
                                chooser: ResolvingPlayer::Controller,
                                instructions: 1,
                            },
                            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                                ObjectQuery::Source,
                                ObjectMutation::TapState(TapStateOp::Exert),
                            ))),
                        ],
                    ),
                });
                return Ok(());
            }
            if let v2::ConditionExpr::SubjectMatches { subject, filter } = condition
                && matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                && (filter.flags.0 & v2::FilterFlags::IS_COMMANDER.0) != 0
                && matches!(
                    inner.as_ref(),
                    v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::ChooseColorBeforeGame)
                        | v2::StaticAbility::Compound(_)
                )
            {
                let is_choose_before_game = match inner.as_ref() {
                    v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::ChooseColorBeforeGame) => {
                        true
                    }
                    v2::StaticAbility::Compound(parts) => matches!(
                        parts.as_slice(),
                        [
                            v2::StaticAbility::GlobalFlag(
                                v2::StaticFlagKind::ChooseColorBeforeGame
                            ),
                            v2::StaticAbility::SubjectRule {
                                subject: v2::SubjectRef::SelfObject,
                                rule: v2::SubjectStaticRule::IsChosenColor,
                                condition: None,
                            }
                        ]
                    ),
                    _ => false,
                };
                if is_choose_before_game {
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CharacteristicDefining {
                            id: ctx.alloc_static_id(),
                            parts: DefiningParts(vec![DefiningPart::CommanderChosenColor(None)]),
                        },
                        None,
                    );
                }
            }
            if let v2::StaticAbility::AlternativeCost(costs) = inner.as_ref() {
                return lower_conditional_alternative_cast_costs(condition, costs, program, ctx);
            }
            if let v2::StaticAbility::Compound(parts) = inner.as_ref()
                && !parts.is_empty()
                && !parts.iter().any(|p| {
                    matches!(
                        p,
                        v2::StaticAbility::GlobalFlag(
                            v2::StaticFlagKind::RetainAttachment(_)
                                | v2::StaticFlagKind::CostReductionRule
                        )
                    ) || static_contains_keyword_cost_formula(p)
                })
            {
                for part in parts {
                    lower_static_into_program(
                        &v2::StaticAbility::Conditional {
                            condition: condition.clone(),
                            inner: Box::new(part.clone()),
                        },
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
            if let v2::StaticAbility::EntersWithCountersStatic {
                subject: v2::SubjectRef::SelfObject,
                kind,
                count,
                additional,
                condition: None,
            } = inner.as_ref()
            {
                return lower_static_into_program(
                    &v2::StaticAbility::EntersWithCountersStatic {
                        subject: v2::SubjectRef::SelfObject,
                        kind: kind.clone(),
                        count: count.clone(),
                        additional: *additional,
                        condition: Some(condition.clone()),
                    },
                    program,
                    ctx,
                );
            }
            if let v2::StaticAbility::ZoneCastPermission {
                player,
                filter,
                subject,
                zone,
                mode,
                condition: inner_cond,
            } = inner.as_ref()
            {
                let merged_cond = match inner_cond {
                    Some(ic) => {
                        v2::ConditionExpr::And(Box::new(condition.clone()), Box::new(ic.clone()))
                    }
                    None => condition.clone(),
                };
                return lower_zone_cast_permission_into_program(
                    *player,
                    filter.as_ref(),
                    subject.as_ref(),
                    zone.as_ref(),
                    mode,
                    Some(&merged_cond),
                    program,
                    ctx,
                );
            }
            if let v2::StaticAbility::ZoneCastPermissionExt {
                player,
                filter,
                zones,
                mode,
                spend_as_any_color,
                mana_source_filter,
                on_cast_rider,
                condition: inner_cond,
            } = inner.as_ref()
            {
                let merged_cond = match inner_cond {
                    Some(ic) => {
                        v2::ConditionExpr::And(Box::new(condition.clone()), Box::new(ic.clone()))
                    }
                    None => condition.clone(),
                };
                return lower_zone_cast_permission_ext_into_program(
                    *player,
                    filter.as_ref(),
                    zones,
                    mode,
                    *spend_as_any_color,
                    mana_source_filter.as_ref(),
                    on_cast_rider.as_deref(),
                    Some(&merged_cond),
                    program,
                    ctx,
                );
            }
            let prev_host_ant = ctx.attached_host_antecedent;
            if static_ability_uses_attached_host(inner) {
                ctx.attached_host_antecedent = true;
            }
            let cond_res = lower_static_source_condition(condition, ctx);
            ctx.attached_host_antecedent = prev_host_ant;
            let cond = cond_res?;
            if let v2::StaticAbility::AttackTax {
                target,
                cost,
                per_creature,
            } = inner.as_ref()
            {
                let defender_scope = match target {
                    v2::SubjectRef::Player(v2::PlayerRef::You) => {
                        Some(spellwake_engine::characteristics::CombatTaxDefenderScope::TaxControllerOnly)
                    }
                    v2::SubjectRef::Compound(parts) if is_you_and_your_planeswalkers(parts) => {
                        Some(spellwake_engine::characteristics::CombatTaxDefenderScope::TaxControllerOrPlaneswalkers)
                    }
                    _ => None,
                };
                let effective_mc = if *per_creature {
                    match cost {
                        v2::Cost::Mana(mc) => Some(mc),
                        _ => None,
                    }
                } else {
                    extract_per_attacker_scaled_mana(cost, target)
                };
                if let Some(defender_scope) = defender_scope
                    && let Some(mc) = effective_mc
                    && let Ok(n) = lower_pure_generic_mana_u8(mc, "v2:static-attack-tax-cost")
                {
                    let selector = PermanentSelector {
                        controller: ControllerSelector::Any,
                        required_types: BTreeSet::from([CardType::Creature]),
                        ..PermanentSelector::default()
                    };
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector,
                            parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                                CombatDeclarationTax {
                                    applies_to_attack: true,
                                    applies_to_block: false,
                                    opposing_filter: None,
                                    taxes_blockers_of_self: false,
                                    defender_scope,
                                    generic_mana: Some(
                                        spellwake_engine::program::ValueExpr::Literal(
                                            RulesInteger::from(i64::from(n)),
                                        ),
                                    ),
                                    life: None,
                                    extra_cost: None,
                                    tax_controller: None,
                                    tax_source: None,
                                },
                            ))]),
                        },
                        Some(cond),
                    );
                }
            }
            let mut existing_ids = BTreeSet::new();
            if let Some(ref c) = program.continuous {
                existing_ids.insert(c.id());
            }
            for a in &program.additional_battlefield_abilities {
                existing_ids.insert(a.id());
            }
            let prev_zone_card_types = ctx.bindings.prior_zone_card_types;
            if let v2::ConditionExpr::ZoneMetric {
                zone,
                kind: v2::ZoneMetricKind::DistinctCardTypes,
                ..
            } = condition
            {
                ctx.bindings.prior_zone_card_types = Some(*zone);
            }
            let prev_inner_host_ant = ctx.attached_host_antecedent;
            if condition_uses_attached_host(condition) {
                ctx.attached_host_antecedent = true;
            }
            let inner_res = lower_static_into_program(inner, program, ctx);
            ctx.attached_host_antecedent = prev_inner_host_ant;
            ctx.bindings.prior_zone_card_types = prev_zone_card_types;
            inner_res?;
            let mut added_ids = Vec::new();
            if let Some(ref c) = program.continuous
                && !existing_ids.contains(&c.id())
            {
                added_ids.push(c.id());
            }
            for a in &program.additional_battlefield_abilities {
                if !existing_ids.contains(&a.id()) {
                    added_ids.push(a.id());
                }
            }
            if added_ids.is_empty() {
                if matches!(
                    inner.as_ref(),
                    v2::StaticAbility::FilterRule {
                        kind: v2::FilterStaticKind::SpendManaAsAnyColor
                            | v2::FilterStaticKind::SpendManaAsAnyType,
                        ..
                    }
                ) {
                    return Ok(());
                }
                return Err(LoweringError::Unsupported(
                    "v2:static-conditional-non-continuous",
                ));
            }
            for id in added_ids {
                if let Some(prev) = program.static_conditions.remove(&id) {
                    program.static_conditions.insert(
                        id,
                        spellwake_engine::toolbox::ConditionExpr::and(prev, cond.clone()),
                    );
                } else {
                    program.static_conditions.insert(id, cond.clone());
                }
            }
            Ok(())
        }
        v2::StaticAbility::RemoveAllAbilities {
            subject,
            except_mana,
        } => {
            let selector = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            let removal = if *except_mana {
                AbilityRemoval::NonMana
            } else {
                AbilityRemoval::All
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector,
                    parts: StaticParts(vec![StaticPart::Abilities(AbilityChange::remove(removal))]),
                },
                None,
            )
        }
        v2::StaticAbility::SetBasePT {
            subject,
            power,
            toughness,
        } => {
            let selector = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector,
                    parts: StaticParts(vec![StaticPart::SetPT(NumericPair {
                        power: NumericExpression::Literal(RulesInteger::from(i64::from(*power))),
                        toughness: NumericExpression::Literal(RulesInteger::from(i64::from(
                            *toughness,
                        ))),
                    })]),
                },
                None,
            )
        }
        v2::StaticAbility::AdditionalCost {
            costs,
            optional,
            spell_filter,
        } => {
            if let Some(sf) = spell_filter {
                if *optional
                    && let [v2::Cost::PayLife(life_expr)] = costs.as_slice()
                    && let Some(life_i) = lower_value_const(life_expr)
                    && let Ok(life) = u8::try_from(life_i)
                    && life > 0
                    && let Some(color) = single_color_mask_to_mana_type(sf.any_colors)
                {
                    let ef = lower_object_filter(sf, ctx)?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CostModifier {
                            id: ctx.alloc_static_id(),
                            modifier: SpellCostModifier::OptionalPayLifeColorDiscount {
                                filter: Box::new(ef),
                                life,
                                color,
                            },
                        },
                        None,
                    );
                }
                if !*optional
                    && let [v2::Cost::PayLife(life_expr)] = costs.as_slice()
                    && let Some(life_i) = lower_value_const(life_expr)
                    && let Ok(life) = u8::try_from(life_i)
                    && life > 0
                {
                    let ef = lower_object_filter(sf, ctx)?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CostModifier {
                            id: ctx.alloc_static_id(),
                            modifier: SpellCostModifier::AdditionalExtraCost {
                                filter: Box::new(ef),
                                cost: Box::new(
                                    spellwake_engine::activated::ExtraActivationCost::PayLife(
                                        spellwake_engine::activated::ExtraLifeCost::Fixed(
                                            u16::from(life),
                                        ),
                                    ),
                                ),
                                is_activation: false,
                                mana_abilities_only: false,
                                self_only: false,
                                scale:
                                    spellwake_engine::characteristics::AdditionalCostScale::Fixed,
                            },
                        },
                        None,
                    );
                }
                return Err(LoweringError::Unsupported(
                    "v2:static-optional-additional-cost",
                ));
            }
            if *optional {
                lower_optional_additional_cast_costs(costs, program, ctx)
            } else {
                lower_additional_cast_costs(costs, program, ctx)
            }
        }
        v2::StaticAbility::AlternativeCost(costs) => {
            lower_alternative_cast_costs(costs, program, ctx)
        }
        v2::StaticAbility::DynamicBasePT { power, toughness } => {
            if power.is_none() && toughness.is_none() {
                return Err(LoweringError::Unsupported("v2:static-empty-dynamic-pt"));
            }
            let has_chosen_player = program_has_entry_chosen_player(program);
            let has_chosen_number = program_has_entry_chosen_number(program);
            let p_expr = match power {
                Some(expr) => Some(Box::new(lower_world_numeric_expr_with_number(
                    expr,
                    has_chosen_player,
                    has_chosen_number,
                    ctx,
                )?)),
                None => None,
            };
            let t_expr = match toughness {
                Some(expr) => Some(Box::new(lower_world_numeric_expr_with_number(
                    expr,
                    has_chosen_player,
                    has_chosen_number,
                    ctx,
                )?)),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CharacteristicDefining {
                    id: ctx.alloc_static_id(),
                    parts: DefiningParts(vec![DefiningPart::PowerToughness {
                        power: p_expr,
                        toughness: t_expr,
                    }]),
                },
                None,
            )
        }
        v2::StaticAbility::EntersWithCountersStatic {
            subject,
            kind,
            count,
            additional: _,
            condition,
        } => {
            let ek = lower_counter_kind(kind)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:static-enters-counters-nonpermanent",
                ));
            }
            if matches!(subject, v2::SubjectRef::SelfObject) {
                if !matches!(program.kind, ProgramKind::Permanent(_)) {
                    return Err(LoweringError::Unsupported(
                        "v2:static-self-entry-counters-nonpermanent",
                    ));
                }
                if let Some(cond) = condition {
                    let rc = lower_resolution_condition(cond, ctx)?;
                    let amt = lower_value_expr(count, ctx)?;
                    program.entry_counter_abilities.push(
                        spellwake_engine::program::EntryCounterAbility::ConditionalCounter {
                            condition: Box::new(rc),
                            kind: ek,
                            amount: amt,
                        },
                    );
                } else {
                    let ab = build_self_entry_counter_ability(ek, count, ctx)?;
                    program.entry_counter_abilities.push(ab);
                }
                return Ok(());
            }
            let selector = lower_subject_to_permanent_selector(subject, ctx)?;
            let rule = build_others_enter_with_counters_rule(selector, ek, count, false, ctx)?;
            let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule,
                },
                cond,
            )
        }
        v2::StaticAbility::ControlEnchanted { controller } => {
            if *controller != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:static-control-enchanted-controller",
                ));
            }
            let selector = PermanentSelector {
                attached_to_source: true,
                ..PermanentSelector::default()
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector,
                    parts: StaticParts(vec![StaticPart::ControlSourceController]),
                },
                None,
            )
        }
        v2::StaticAbility::ActivationCostModifier {
            scope,
            activator,
            delta,
            less,
            scale,
            min_mana,
            condition,
        } => lower_activation_cost_modifier_into_program(
            scope,
            *activator,
            delta,
            *less,
            scale.as_ref(),
            *min_mana,
            condition.as_ref(),
            program,
            ctx,
        ),
        v2::StaticAbility::CantUntapMoreThan {
            player,
            max,
            filter,
            condition,
        } => {
            let rel = lower_static_player_relation(*player)?;
            let obj_filter = match filter {
                None => ObjectFilter::any(),
                Some(f) => {
                    if !f.zones.is_empty() {
                        return Err(LoweringError::Unsupported("v2:static-cant-untap-more-than"));
                    }
                    lower_object_filter(f, ctx)?
                }
            };
            let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::UntapRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticUntapRule::UntapCap {
                        player: rel,
                        max: *max,
                        filter: Box::new(obj_filter),
                    },
                },
                cond,
            )
        }
        v2::StaticAbility::PreventDamageStatic {
            combat_only,
            noncombat_only,
            source,
            target,
        } => {
            let (src_flt, src_ctrl) = match source {
                None => (None, PlayerRelation::AnyParticipant),
                Some(
                    v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
                ) => lower_damage_source_filter(Some(f), ctx)?,
                Some(v2::SubjectRef::SelfObject) => (
                    Some(ObjectFilter::self_object()),
                    PlayerRelation::AnyParticipant,
                ),
                Some(v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature,
                )) => (
                    Some(ObjectFilter::creature().attached_to_self()),
                    PlayerRelation::AnyParticipant,
                ),
                Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedPermanent)) => (
                    Some(ObjectFilter::any().attached_to_self()),
                    PlayerRelation::AnyParticipant,
                ),
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-prevent-damage-source",
                    ));
                }
            };
            let recipient = match target {
                None => StaticDamageRecipient::Any,
                Some(t) => lower_damage_recipient(t, ctx)?,
            };
            let kind = if *combat_only {
                StaticDamageKind::CombatOnly
            } else if *noncombat_only {
                StaticDamageKind::NoncombatOnly
            } else {
                StaticDamageKind::Any
            };
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::ModifyDamage {
                        source: src_flt,
                        source_controller: src_ctrl,
                        recipient,
                        kind,
                        op: StaticDamageOp::PreventAll,
                    },
                },
                None,
            )
        }
        v2::StaticAbility::AdditionalLandPlayStatic { player, extra } => {
            let nz = NonZeroU8::new(*extra).ok_or(LoweringError::Unsupported(
                "v2:static-zero-additional-land-plays",
            ))?;
            let permission = match player {
                v2::PlayerRef::You => CastPermissionRule::AdditionalLandPlays(nz),
                v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => {
                    CastPermissionRule::AllPlayersAdditionalLandPlays(nz)
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-additional-land-play-player",
                    ));
                }
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission,
                },
                None,
            )
        }
        v2::StaticAbility::CantCastSpellsMatching {
            player,
            filter,
            condition,
        } => {
            let rel = lower_static_player_relation(*player)?;
            let sf = lower_spell_filter(filter, ctx)?;
            let (cond, player_condition) =
                lower_opt_player_scoped_static_cond(condition.as_ref(), ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::ProhibitCasting {
                        player: rel,
                        filter: Box::new(sf),
                        player_condition,
                    },
                },
                cond,
            )
        }
        v2::StaticAbility::MaxAttackersPerCombat { max, target } => {
            if *max == 0 {
                return Err(LoweringError::Unsupported("v2:static-max-attackers"));
            }
            match target {
                None => {
                    if *max == 1 {
                        program.combat_limits.one_attacker = true;
                    } else {
                        program.combat_limits.max_attackers = Some(
                            program
                                .combat_limits
                                .max_attackers
                                .map_or(*max, |prev| prev.min(*max)),
                        );
                    }
                    Ok(())
                }
                Some(v2::SubjectRef::Player(v2::PlayerRef::You)) => push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: PermanentSelector {
                            controller: ControllerSelector::SourceItself,
                            ..PermanentSelector::default()
                        },
                        parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                            grant_max_attackers_at_controller: Some(*max),
                            ..Default::default()
                        })]),
                    },
                    None,
                ),
                Some(v2::SubjectRef::SelfObject) => push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: PermanentSelector {
                            controller: ControllerSelector::SourceItself,
                            ..PermanentSelector::default()
                        },
                        parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                            grant_max_attackers_at_self: Some(*max),
                            ..Default::default()
                        })]),
                    },
                    None,
                ),
                _ => Err(LoweringError::Unsupported("v2:static-max-attackers")),
            }
        }
        v2::StaticAbility::RevealOpeningHand { effect } => {
            let mut acc = super::ctx::BodyAcc::new();
            crate::v2_lowering::effect::lower_effects_into(effect, &mut acc, ctx)?;
            if acc.target_set
                || acc.instructions.is_empty()
                || !acc.instructions.iter().all(|ins| {
                    matches!(
                        ins,
                        spellwake_engine::program::Instruction::ScheduleDelayedStepTrigger { .. }
                            | spellwake_engine::program::Instruction::ScheduleDelayedEventTrigger { .. }
                    )
                })
            {
                return Err(LoweringError::Unsupported("v2:static-reveal-opening-hand"));
            }
            program.opening_hand_action =
                spellwake_engine::program::OpeningHandAction::RevealAndExecute(acc.instructions);
            Ok(())
        }
        v2::StaticAbility::LegendRuleDoesntApply(opt_filter) => {
            let rule = match opt_filter {
                None => StaticModifierRule::IgnoreLegendRule,
                Some(f) => {
                    let sel = lower_filter_to_permanent_selector(f, false, ctx)?;
                    StaticModifierRule::IgnoreLegendForSelector(Box::new(sel))
                }
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule,
                },
                None,
            )
        }
        v2::StaticAbility::ConditionalReplacement {
            condition,
            replacement,
        } => lower_conditional_replacement_into_program(condition, replacement, program, ctx),
        v2::StaticAbility::AttackTax {
            target,
            cost,
            per_creature,
        } => {
            if !*per_creature
                && let Ok(sel) = lower_subject_to_permanent_selector(target, ctx)
                && !matches!(
                    target,
                    v2::SubjectRef::Player(v2::PlayerRef::You) | v2::SubjectRef::Compound(_)
                )
                && !matches!(
                    target,
                    v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
                        if is_your_planeswalkers_filter(f)
                )
            {
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let tax_opt = try_lower_combat_declaration_tax_cost(cost, None, false, ctx)?;
                ctx.self_antecedent = prev_self;
                if let Some((generic_mana, life)) = tax_opt {
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector: sel,
                            parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                                CombatDeclarationTax {
                                    applies_to_attack: true,
                                    applies_to_block: false,
                                    opposing_filter: None,
                                    taxes_blockers_of_self: false,
                                    defender_scope: spellwake_engine::characteristics::CombatTaxDefenderScope::Any,
                                    generic_mana,
                                    life,
                                    extra_cost: None,
                                    tax_controller: None,
                                    tax_source: None,
                                },
                            ))]),
                        },
                        None,
                    );
                }
                let extra_cost = match cost {
                    v2::Cost::Sacrifice { count, filter } => {
                        let v2::ValueExpr::Const(n) = count else {
                            return Err(LoweringError::Unsupported(
                                "v2:static-attack-tax-not-per-creature",
                            ));
                        };
                        let n = u8::try_from(*n).ok().and_then(NonZeroU8::new).ok_or(
                            LoweringError::Unsupported("v2:static-attack-tax-not-per-creature"),
                        )?;
                        let ef = lower_object_filter(filter, ctx)?;
                        Some(
                            spellwake_engine::activated::ExtraActivationCost::SacrificePermanent {
                                filter: ef,
                                count: Some(n),
                                distinct_names: false,
                                count_expr: None,
                            },
                        )
                    }
                    v2::Cost::ReturnToHand { subject } => {
                        let (filter, n) = match subject {
                            v2::SubjectRef::Group(f) => (f.as_ref(), NonZeroU8::MIN),
                            v2::SubjectRef::Counted { filter, count, .. } => {
                                let v2::ValueExpr::Const(n) = &count.count else {
                                    return Err(LoweringError::Unsupported(
                                        "v2:static-attack-tax-not-per-creature",
                                    ));
                                };
                                let n = u8::try_from(*n).ok().and_then(NonZeroU8::new).ok_or(
                                    LoweringError::Unsupported(
                                        "v2:static-attack-tax-not-per-creature",
                                    ),
                                )?;
                                (filter.as_ref(), n)
                            }
                            _ => {
                                return Err(LoweringError::Unsupported(
                                    "v2:static-attack-tax-not-per-creature",
                                ));
                            }
                        };
                        let ef = lower_object_filter(filter, ctx)?;
                        Some(
                            spellwake_engine::activated::ExtraActivationCost::BouncePermanent {
                                filter: ef,
                                count: Some(n),
                                exclude_source: false,
                            },
                        )
                    }
                    _ => None,
                };
                if let Some(extra) = extra_cost {
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector: sel,
                            parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                                CombatDeclarationTax {
                                    applies_to_attack: true,
                                    applies_to_block: false,
                                    opposing_filter: None,
                                    taxes_blockers_of_self: false,
                                    defender_scope: spellwake_engine::characteristics::CombatTaxDefenderScope::Any,
                                    generic_mana: None,
                                    life: None,
                                    extra_cost: Some(Box::new(extra)),
                                    tax_controller: None,
                                    tax_source: None,
                                },
                            ))]),
                        },
                        None,
                    );
                }
            }
            let effective_mana = if *per_creature {
                match cost {
                    v2::Cost::Mana(mc) => Some(mc),
                    _ => None,
                }
            } else if let Some(mc) = extract_per_attacker_scaled_mana(cost, target) {
                Some(mc)
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:static-attack-tax-not-per-creature",
                ));
            };
            let protect_player = match target {
                v2::SubjectRef::Player(v2::PlayerRef::You) => true,
                v2::SubjectRef::Compound(parts) if is_you_and_your_planeswalkers(parts) => true,
                v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
                    if is_your_planeswalkers_filter(f) =>
                {
                    false
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:static-attack-tax-target"));
                }
            };
            let Some(mc) = effective_mana else {
                return Err(LoweringError::Unsupported("v2:static-attack-tax-cost"));
            };
            let symbol = if matches!(
                mc.symbols.as_slice(),
                [v2::ManaSymbol::Phyrexian(inner)]
                    if matches!(inner.as_ref(), v2::ManaSymbol::White)
            ) {
                AttackCostSymbol::WhitePhyrexian
            } else {
                let n = lower_pure_generic_mana_u8(mc, "v2:static-attack-tax-cost")?;
                if n == 1 {
                    AttackCostSymbol::OneGeneric
                } else {
                    AttackCostSymbol::Generic(n)
                }
            };
            push_attack_requirement(
                program,
                AttackRequirement::PayPerAttacker {
                    protect_player,
                    symbol,
                },
            );
            Ok(())
        }
        v2::StaticAbility::BindVariable { var, expr, inner } => {
            lower_bind_variable_into_program(*var, expr, inner, program, ctx)
        }
        v2::StaticAbility::NextSpellModifier { filter, effect } => {
            lower_permanent_next_spell_modifier(filter, effect, program, ctx)
        }
        v2::StaticAbility::VisibilityRule { player, kind } => {
            lower_visibility_rule_into_program(*player, *kind, program, ctx)
        }
        v2::StaticAbility::ZoneCastPermission {
            player,
            filter,
            subject,
            zone,
            mode,
            condition,
        } => lower_zone_cast_permission_into_program(
            *player,
            filter.as_ref(),
            subject.as_ref(),
            zone.as_ref(),
            mode,
            condition.as_ref(),
            program,
            ctx,
        ),
        v2::StaticAbility::TriggerModifier {
            kind,
            filter,
            permanent_filter,
            extra_count,
        } => lower_trigger_modifier_into_program(
            *kind,
            filter,
            permanent_filter.as_ref(),
            *extra_count,
            program,
            ctx,
        ),
        v2::StaticAbility::HandSize { player, rule } => {
            lower_hand_size_into_program(*player, rule, program, ctx)
        }
        v2::StaticAbility::SubjectRule {
            subject,
            rule,
            condition,
        } => lower_subject_rule_into_program(subject, rule, condition.as_ref(), program, ctx),
        v2::StaticAbility::GlobalFlag(flag) => lower_global_flag_into_program(*flag, program, ctx),
        v2::StaticAbility::LevelStructure(_) => {
            Err(LoweringError::Unsupported("v2:static-level-structure"))
        }
        v2::StaticAbility::SameIsTrueFor { .. } => {
            Err(LoweringError::Unsupported("v2:static-same-is-true-for"))
        }
        v2::StaticAbility::KeywordCostFormula { .. } => {
            Err(LoweringError::Unsupported("v2:static-keyword-cost-formula"))
        }
        v2::StaticAbility::FilterRule { filter, kind } => {
            lower_filter_rule_into_program(filter, *kind, program, ctx)
        }
        v2::StaticAbility::Compound(parts) => {
            if parts.is_empty() {
                return Err(LoweringError::Unsupported("v2:static-empty-compound"));
            }
            // Flatten "[GrantKeywords(..., kw), KeywordCostFormula { keyword: kw, extra_cost: None }, ...]"
            // when `kw` is a spell/graveyard/hand granted keyword whose None parameter already means
            // "cost is equal to its mana cost" (Replicate, Blitz, Emerge, Mayhem, Scavenge, Encore,
            // Flashback, Harmonize, Dash, Madness, Miracle).
            let mut flat_parts: Vec<&v2::StaticAbility> = Vec::with_capacity(parts.len() + 1);
            for p in parts {
                if let v2::StaticAbility::Compound(inner) = p {
                    flat_parts.extend(inner.iter());
                } else {
                    flat_parts.push(p);
                }
            }
            if flat_parts.len() >= 2
                && let v2::StaticAbility::GrantKeywords { keywords, .. } = flat_parts[0]
                && let v2::StaticAbility::KeywordCostFormula {
                    keyword,
                    extra_cost: None,
                } = flat_parts[1]
                && matches!(
                    keyword,
                    v2::KeywordKind::Replicate
                        | v2::KeywordKind::Blitz
                        | v2::KeywordKind::Emerge
                        | v2::KeywordKind::Mayhem
                        | v2::KeywordKind::Scavenge
                        | v2::KeywordKind::Encore
                        | v2::KeywordKind::Flashback
                        | v2::KeywordKind::Harmonize
                        | v2::KeywordKind::Dash
                        | v2::KeywordKind::Madness
                        | v2::KeywordKind::Miracle
                )
                && keywords
                    .iter()
                    .any(|kw| kw.kind == *keyword && kw.param.is_none())
            {
                lower_static_into_program(flat_parts[0], program, ctx)?;
                for rest in &flat_parts[2..] {
                    lower_static_into_program(rest, program, ctx)?;
                }
                return Ok(());
            }
            // Top-of-library static Plot grant with plot cost equal to mana cost
            // (e.g. "The top card of your library has plot. The plot cost is equal to its mana cost.").
            if flat_parts.len() >= 2
                && let v2::StaticAbility::GrantKeywords {
                    subject: v2::SubjectRef::TopCardOf(zr),
                    keywords,
                    condition,
                } = flat_parts[0]
                && zr.zone == v2::ZoneKind::Library
                && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                && keywords.len() == 1
                && keywords[0].kind == v2::KeywordKind::Plot
                && keywords[0].param.is_none()
                && matches!(
                    flat_parts[1],
                    v2::StaticAbility::KeywordCostFormula {
                        keyword: v2::KeywordKind::Plot,
                        extra_cost: None,
                    }
                )
            {
                let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::ZoneCastExt(Box::new(
                            ZoneCastPermissionSpec {
                                zones: vec![CastPermissionZone::LibraryTop],
                                filter: Box::new(ObjectFilter::any()),
                                grant_plot_equal_to_mana_cost: true,
                                ..ZoneCastPermissionSpec::default()
                            },
                        )),
                    },
                    cond,
                )?;
                for rest in &flat_parts[2..] {
                    lower_static_into_program(rest, program, ctx)?;
                }
                return Ok(());
            }
            // Combined per-permanent-type graveyard land play + permanent spell cast permission
            // (e.g. Muldrotha: "During each of your turns, you may play a land and cast a permanent
            // spell of each permanent type from your graveyard.").
            if let [
                v2::StaticAbility::ZoneCastPermission {
                    player: v2::PlayerRef::You,
                    filter: None,
                    subject: None,
                    zone: Some(land_zr),
                    mode:
                        v2::CastPermissionMode::PlayFromZone {
                            top_only: false,
                            lands: true,
                            spells: false,
                        },
                    condition: land_cond,
                },
                v2::StaticAbility::ZoneCastPermission {
                    player: v2::PlayerRef::You,
                    filter: Some(spell_flt),
                    subject: None,
                    zone: Some(spell_zr),
                    mode:
                        v2::CastPermissionMode::CastFromZone
                        | v2::CastPermissionMode::PlayFromZone {
                            top_only: false,
                            spells: true,
                            ..
                        },
                    condition: spell_cond,
                },
            ] = flat_parts.as_slice()
                && land_zr.zone == v2::ZoneKind::Graveyard
                && matches!(land_zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                && spell_zr.zone == v2::ZoneKind::Graveyard
                && matches!(spell_zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                && land_cond == spell_cond
                && let Some(mut stripped_flt) = strip_per_permanent_type_predicate(spell_flt)
            {
                stripped_flt.any_spell = false;
                stripped_flt.zones.clear();
                let (own_turn_only, rem_cond) = match land_cond {
                    Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)) => (true, None),
                    other => (false, other.as_ref()),
                };
                let cond = lower_opt_static_cond(rem_cond, ctx)?;
                let ef = lower_object_filter(&stripped_flt, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::ZoneCastExt(Box::new(
                            ZoneCastPermissionSpec {
                                zones: vec![CastPermissionZone::Graveyard],
                                filter: Box::new(ef),
                                lands_allowed: true,
                                own_turn_only,
                                per_permanent_type_each_turn: true,
                                ..ZoneCastPermissionSpec::default()
                            },
                        )),
                    },
                    cond,
                );
            }
            if let Some(combined_rule) = try_combine_win_lose_compound(parts, ctx)? {
                return push_static_ability(program, combined_rule.0, combined_rule.1);
            }
            if let Some((reduction, extras)) =
                try_lower_optional_cost_reduction_compound(parts, ctx)?
            {
                program.cast_reductions.push(reduction);
                for extra in extras {
                    lower_static_into_program(extra, program, ctx)?;
                }
                return Ok(());
            }
            if let [
                v2::StaticAbility::ZoneCastPermission {
                    player: v2::PlayerRef::You,
                    filter,
                    subject,
                    zone,
                    mode,
                    condition,
                },
                v2::StaticAbility::FilterRule {
                    filter: spend_flt,
                    kind:
                        v2::FilterStaticKind::SpendManaAsAnyColor
                        | v2::FilterStaticKind::SpendManaAsAnyType,
                },
            ] = parts.as_slice()
                && (zone
                    .as_ref()
                    .is_some_and(|zr| zr.zone == v2::ZoneKind::Exile)
                    || (zone.is_none()
                        && matches!(
                            subject,
                            Some(v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::TheExiledCard | v2::AnaphoraRef::ExiledObject
                            ))
                        )))
                && matches!(spend_flt.controller, None | Some(ControllerRelation::You))
                && {
                    let mut cleaned = spend_flt.clone();
                    cleaned.controller = None;
                    cleaned
                        == v2::ObjectFilter {
                            any_spell: true,
                            ..Default::default()
                        }
                }
            {
                let effective_zone = zone.unwrap_or(v2::ZoneRef {
                    zone: v2::ZoneKind::Exile,
                    owner: v2::ZoneOwner::Default,
                });
                match mode {
                    v2::CastPermissionMode::PlayFromZone {
                        top_only,
                        lands,
                        spells,
                    } => {
                        return lower_play_from_zone_permission(
                            v2::PlayerRef::You,
                            filter.as_ref(),
                            subject.as_ref(),
                            Some(&effective_zone),
                            *top_only,
                            *lands,
                            *spells,
                            false,
                            true,
                            condition.as_ref(),
                            program,
                            ctx,
                        );
                    }
                    v2::CastPermissionMode::CastFromZone => {
                        return lower_play_from_zone_permission(
                            v2::PlayerRef::You,
                            filter.as_ref(),
                            subject.as_ref(),
                            Some(&effective_zone),
                            false,
                            false,
                            true,
                            false,
                            true,
                            condition.as_ref(),
                            program,
                            ctx,
                        );
                    }
                    _ => {}
                }
            }
            // Morophon, the Boundless: `{W}{U}{B}{R}{G}` less for spells of the chosen creature type
            // paired with `This effect reduces only the amount of colored mana you pay.`
            if let [
                v2::StaticAbility::CostModifier {
                    subject,
                    self_spell: false,
                    delta,
                    less: true,
                    scale: None,
                    min_mana: None,
                    condition,
                },
                v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::CostReductionRule),
            ] = parts.as_slice()
                && is_wubrg_mana_cost(delta)
                && is_chosen_creature_type_you_spell_filter(subject)
            {
                let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CostModifier {
                        id: ctx.alloc_static_id(),
                        modifier: SpellCostModifier::ChosenTypeOneLessOfEachColor,
                    },
                    cond,
                );
            }
            let flat = flatten_compound_static_parts(parts);
            let parts = flat.as_slice();
            let before_compound_ids = collect_all_static_ids(program);
            let mut last_added_ids: Vec<StaticAbilityId> = Vec::new();
            let mut idx = 0usize;
            while idx < parts.len() {
                if let v2::StaticAbility::SameIsTrueFor { keywords } = &parts[idx]
                    && idx > 0
                {
                    lower_same_is_true_for_from_preceding(&parts[idx - 1], keywords, program, ctx)?;
                    last_added_ids.clear();
                    idx += 1;
                    continue;
                }
                if let Some(consumed) =
                    try_lower_keyword_cost_formula_slice(&parts[idx..], program, ctx)?
                {
                    last_added_ids.clear();
                    idx += consumed;
                    continue;
                }
                let part = &parts[idx];
                if matches!(
                    part,
                    v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::CostReductionRule)
                ) && ((!last_added_ids.is_empty()
                    && mark_discount_mana_colored_only(program, &last_added_ids))
                    || program
                        .continuous
                        .iter()
                        .chain(&program.additional_battlefield_abilities)
                        .any(|ab| {
                            matches!(
                                ab,
                                StaticContinuousAbility::CostModifier {
                                    modifier: SpellCostModifier::OptionalPayLifeColorDiscount { .. },
                                    ..
                                }
                            )
                        }))
                {
                    last_added_ids.clear();
                    idx += 1;
                    continue;
                }
                let before_all = collect_all_static_ids(program);
                lower_static_into_program(part, program, ctx)?;
                last_added_ids = collect_all_static_ids(program)
                    .into_iter()
                    .filter(|id| !before_all.contains(id))
                    .collect();
                idx += 1;
            }
            merge_compound_same_selector_battlefield_statics(program, &before_compound_ids);
            Ok(())
        }
        v2::StaticAbility::BaseStatSingle {
            subject,
            stat,
            value,
        } => {
            let expr = NumericExpression::Literal(RulesInteger::from(i64::from(*value)));
            let part = match stat {
                StatKind::Power => StaticPart::SetPower(expr),
                StatKind::Toughness => StaticPart::SetToughness(expr),
                StatKind::ManaValue | StatKind::Loyalty => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-base-stat-single-kind",
                    ));
                }
            };
            let selector = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector,
                    parts: StaticParts(vec![part]),
                },
                None,
            )
        }
        v2::StaticAbility::SetNameStatic { subject, name } => {
            let english = EnglishCardName::new(name.clone())
                .map_err(|_| LoweringError::Unsupported("v2:static-set-name-invalid"))?;
            let selector = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector,
                    parts: StaticParts(vec![StaticPart::Names(NameOperation::Set(
                        StaticNameOperand::Literal(ObjectNames::single(english)),
                    ))]),
                },
                None,
            )
        }
        v2::StaticAbility::SubjectNoLongerSnow(subject) => {
            let selector = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector,
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Remove(BTreeSet::from([Supertype::Snow])),
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Keep,
                    })]),
                },
                None,
            )
        }
        v2::StaticAbility::ActivateLoyaltyTwiceEachTurn(subj) => {
            let self_only = match subj {
                None => false,
                Some(v2::SubjectRef::SelfObject) => true,
                Some(
                    v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
                ) if is_plain_typed_permanent_filter(
                    f,
                    AstCardTypeMask::PLANESWALKER,
                    Some(ControllerRelation::You),
                    None,
                ) =>
                {
                    false
                }
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-activate-loyalty-twice-subject",
                    ));
                }
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::TwiceLoyaltyPerTurn { self_only },
                },
                None,
            )
        }
        v2::StaticAbility::EntersAsCopyOfStatic { filter, source } => {
            let rule = if matches!(source, v2::SubjectRef::SelfObject)
                && is_plain_typed_permanent_filter(
                    filter,
                    AstCardTypeMask::CREATURE,
                    Some(ControllerRelation::You),
                    None,
                ) {
                StaticModifierRule::EnterControlledCreaturesAsSourceCopy
            } else if matches!(
                source,
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EnchantedPermanent
                )
            ) && is_plain_typed_permanent_filter(
                filter,
                AstCardTypeMask::CREATURE,
                Some(ControllerRelation::You),
                Some(false),
            ) {
                StaticModifierRule::EnterControlledCreaturesAsEnchantedCopy
            } else {
                return Err(LoweringError::Unsupported("v2:static-enters-as-copy-of"));
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule,
                },
                None,
            )
        }
        v2::StaticAbility::PlayerCantSacrificeSubject {
            player,
            subject,
            condition,
        } => {
            if !matches!(player, v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer) {
                return Err(LoweringError::Unsupported(
                    "v2:static-player-cant-sacrifice-subject",
                ));
            }
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::CannotBeSacrificed(Box::new(sel)),
                },
                cond,
            )
        }
        v2::StaticAbility::PlayerCantPlayLandsMatching {
            player,
            filter,
            condition,
        } => {
            if !is_plain_typed_permanent_filter(filter, AstCardTypeMask::LAND, None, None) {
                return Err(LoweringError::Unsupported(
                    "v2:static-player-cant-play-lands-matching",
                ));
            }
            let rel = lower_static_player_relation(*player)?;
            let (cond, player_condition) =
                lower_opt_player_scoped_static_cond(condition.as_ref(), ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::CantPlayLands {
                        player: rel,
                        player_condition,
                    },
                },
                cond,
            )
        }
        v2::StaticAbility::CompanionRestriction(cond) => {
            lower_companion_restriction(cond, false, program, ctx)
        }
        v2::StaticAbility::CountersRemainOnZoneChange {
            subject: v2::SubjectRef::SelfObject,
            exclude_zones,
        } => {
            let exclude_hand_and_library = if exclude_zones.is_empty() {
                false
            } else if exclude_zones.len() == 2
                && exclude_zones.contains(&v2::ZoneKind::Hand)
                && exclude_zones.contains(&v2::ZoneKind::Library)
            {
                true
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:static-counters-remain-on-zone-change",
                ));
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CountersRemainOnZoneChange {
                    id: ctx.alloc_static_id(),
                    exclude_hand_and_library,
                },
                None,
            )
        }
        v2::StaticAbility::CountersRemainOnZoneChange { .. } => Err(LoweringError::Unsupported(
            "v2:static-counters-remain-on-zone-change",
        )),
        v2::StaticAbility::MaxBlockersPerCombat(max) => {
            if *max == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:static-max-blockers-per-combat",
                ));
            }
            if *max == 1 {
                program.combat_limits.one_blocker = true;
            } else {
                program.combat_limits.max_blockers = Some(
                    program
                        .combat_limits
                        .max_blockers
                        .map_or(*max, |prev| prev.min(*max)),
                );
            }
            Ok(())
        }
        v2::StaticAbility::IsCopyOf { .. } => {
            Err(LoweringError::Unsupported("v2:static-is-copy-of"))
        }
        v2::StaticAbility::HasAbilitiesOf {
            subject,
            source,
            scope,
            exclude_loyalty,
        } => lower_has_abilities_of_into_program(
            subject,
            source,
            *scope,
            *exclude_loyalty,
            program,
            ctx,
        ),
        v2::StaticAbility::DontDieForZeroLoyalty(_) => Err(LoweringError::Unsupported(
            "v2:static-dont-die-for-zero-loyalty",
        )),
        v2::StaticAbility::BlockAsThoughKeyword { .. } => Err(LoweringError::Unsupported(
            "v2:static-block-as-though-keyword",
        )),
        v2::StaticAbility::KeywordCostModifier {
            keyword,
            delta,
            less,
            zone,
            any_players_turn,
        } => {
            let kw_and_ctrl = match (keyword, zone, *any_players_turn) {
                (v2::KeywordKind::Buyback, None, false) => {
                    Some((CastKeywordCostKind::Buyback, PlayerRelation::AnyParticipant))
                }
                (v2::KeywordKind::Morph, None, false) => {
                    Some((CastKeywordCostKind::Morph, PlayerRelation::AnyParticipant))
                }
                (
                    v2::KeywordKind::Plot,
                    Some(v2::ZoneRef {
                        zone: v2::ZoneKind::Hand,
                        owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
                    }),
                    false,
                ) => Some((CastKeywordCostKind::Plot, PlayerRelation::Controller)),
                (
                    v2::KeywordKind::Foretell,
                    Some(v2::ZoneRef {
                        zone: v2::ZoneKind::Hand,
                        owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
                    }),
                    _,
                ) => Some((CastKeywordCostKind::Foretell, PlayerRelation::Controller)),
                _ => None,
            };
            if let Some((kw_kind, controller)) = kw_and_ctrl
                && let Ok(delta_u8) =
                    lower_pure_generic_mana_u8(delta, "v2:static-keyword-cost-modifier")
                && delta_u8 > 0
            {
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CostModifier {
                        id: ctx.alloc_static_id(),
                        modifier: SpellCostModifier::KeywordCastCost {
                            keyword: kw_kind,
                            controller,
                            delta: delta_u8,
                            less: *less,
                            any_players_turn: *any_players_turn,
                        },
                    },
                    None,
                );
            }
            Err(LoweringError::Unsupported(
                "v2:static-keyword-cost-modifier",
            ))
        }
        v2::StaticAbility::AsBecomesAttached(effects) => {
            use spellwake_engine::land::EntryTap;
            let mut choices = Vec::new();
            for eff in effects {
                let v2::Effect::PromptChoice {
                    chooser: v2::PlayerRef::You,
                    kind: v2::ChoiceKind::ChooseCharacteristic(ch),
                } = eff
                else {
                    return Err(LoweringError::Unsupported("v2:static-as-becomes-attached"));
                };
                let choice = match ch {
                    v2::CharacteristicKind::Color => EntryTap::ChooseColor,
                    v2::CharacteristicKind::CreatureType => EntryTap::ChooseCreatureType,
                    v2::CharacteristicKind::CardType => EntryTap::ChooseCardType,
                    v2::CharacteristicKind::CardName | v2::CharacteristicKind::CreatureCardName => {
                        EntryTap::ChooseCardName
                    }
                    v2::CharacteristicKind::NonlandCardName => EntryTap::ChooseNonlandCardName,
                    v2::CharacteristicKind::BasicLandType => EntryTap::ChooseBasicLandType,
                    _ => {
                        return Err(LoweringError::Unsupported("v2:static-as-becomes-attached"));
                    }
                };
                choices.push(choice);
            }
            if choices.is_empty() {
                return Err(LoweringError::Unsupported("v2:static-as-becomes-attached"));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::AsBecomesAttachedChoice {
                    id: ctx.alloc_static_id(),
                    choices,
                },
                None,
            )
        }
        v2::StaticAbility::CastFromZoneUsingKeyword {
            filter: None,
            zones,
            keyword: v2::KeywordKind::Warp | v2::KeywordKind::Blitz,
        } if zones.len() == 1
            && zones[0].0.zone == v2::ZoneKind::Graveyard
            && matches!(
                program.conditional_cost,
                Some(
                    spellwake_engine::program::ConditionalCastCost::EndStep {
                        kind: spellwake_engine::program::EndStepCast::Warp
                            | spellwake_engine::program::EndStepCast::Blitz,
                        ..
                    } | spellwake_engine::program::ConditionalCastCost::EndStepExtra {
                        kind: spellwake_engine::program::EndStepCast::Warp
                            | spellwake_engine::program::EndStepCast::Blitz,
                        ..
                    }
                )
            ) =>
        {
            if program.graveyard_self_cast.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-cast-from-zone-using-keyword",
                ));
            }
            program.graveyard_self_cast =
                Some(spellwake_engine::program::GraveyardSelfCast::Unconditional);
            Ok(())
        }
        v2::StaticAbility::CastFromZoneUsingKeyword {
            filter: None,
            zones,
            keyword: v2::KeywordKind::Bestow,
        } if zones.len() == 1
            && zones[0].0.zone == v2::ZoneKind::Graveyard
            && matches!(
                program.conditional_cost,
                Some(spellwake_engine::program::ConditionalCastCost::Bestow { .. })
            ) =>
        {
            if program.graveyard_self_cast.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-cast-from-zone-using-keyword",
                ));
            }
            program.graveyard_self_cast =
                Some(spellwake_engine::program::GraveyardSelfCast::BestowOnly);
            Ok(())
        }
        v2::StaticAbility::CastFromZoneUsingKeyword {
            filter: None,
            zones,
            keyword: v2::KeywordKind::Mutate,
        } if zones.len() == 1
            && zones[0].0.zone == v2::ZoneKind::Graveyard
            && matches!(
                program.conditional_cost,
                Some(
                    spellwake_engine::program::ConditionalCastCost::Mutate(_)
                        | spellwake_engine::program::ConditionalCastCost::MutateHybrid(_)
                )
            ) =>
        {
            if program.graveyard_self_cast.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-cast-from-zone-using-keyword",
                ));
            }
            program.graveyard_self_cast =
                Some(spellwake_engine::program::GraveyardSelfCast::MutateOnly);
            Ok(())
        }
        v2::StaticAbility::CastFromZoneUsingKeyword {
            filter,
            zones,
            keyword: v2::KeywordKind::Plot,
        } if zones.len() == 1
            && zones[0].0.zone == v2::ZoneKind::Library
            && matches!(
                zones[0].0.owner,
                v2::ZoneOwner::You | v2::ZoneOwner::Default
            )
            && zones[0].1 =>
        {
            let ef = match filter {
                Some(f) => lower_object_filter(f, ctx)?,
                None => ObjectFilter::any(),
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission: CastPermissionRule::ZoneCastExt(Box::new(ZoneCastPermissionSpec {
                        zones: vec![CastPermissionZone::LibraryTop],
                        filter: Box::new(ef),
                        plot_from_zone: true,
                        ..ZoneCastPermissionSpec::default()
                    })),
                },
                None,
            )
        }
        v2::StaticAbility::CastFromZoneUsingKeyword { .. } => Err(LoweringError::Unsupported(
            "v2:static-cast-from-zone-using-keyword",
        )),
        v2::StaticAbility::HasAllNonlegendaryCreatureNames(_) => Err(LoweringError::Unsupported(
            "v2:static-has-all-nonlegendary-creature-names",
        )),
        v2::StaticAbility::CanAttackPlayersAsThoughNoDefender { .. } => Err(
            LoweringError::Unsupported("v2:static-can-attack-players-as-though-no-defender"),
        ),
        v2::StaticAbility::EachPlayerMustRedirectTarget {
            player,
            source_filter,
            filter,
        } => {
            if source_filter.as_ref().is_some_and(|sf| {
                !sf.any_types.is_empty()
                    || !sf.all_types.is_empty()
                    || !sf.forbidden_types.is_empty()
                    || !sf.subtypes.is_empty()
                    || !sf.any_colors.is_empty()
            }) {
                return Err(LoweringError::Unsupported(
                    "v2:static-each-player-must-redirect-target",
                ));
            }
            let chooser = lower_static_player_relation(*player)?;
            let ef = lower_object_filter(filter, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::MustTargetFilter {
                    id: ctx.alloc_static_id(),
                    chooser,
                    filter: Box::new(ef),
                },
                None,
            )
        }
        v2::StaticAbility::EquipWithRestriction { cost, restriction } => {
            let Some(lowered_res) =
                lower_activation_restrictions(std::slice::from_ref(restriction), ctx)?
            else {
                return Err(LoweringError::Unsupported(
                    "v2:static-equip-with-restriction",
                ));
            };
            let (mana_cost, source_cost, hybrids, extra_costs) =
                lower_activation_cost_parts(cost, false, ctx)?;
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
                .insert(id, lowered_res);
            let equip_filter = {
                let mut c = ObjectClause::any();
                c.any_types = EngineCardTypeMask::CREATURE;
                c.controller = ControllerFilter::You;
                ObjectFilter::from_clause(c)
            };
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost,
                body: ExecutableBody::new(
                    BodyTarget::filtered_permanent(equip_filter),
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::attach_ability(AttachAbility::Equip),
                    ))],
                ),
            });
            Ok(())
        }
        v2::StaticAbility::MayRevealFirstCardDrawn { rider } => {
            lower_may_reveal_first_card_drawn(rider, program, ctx, None)
        }
        v2::StaticAbility::ContinuesUntilEndOfTurnIfLeaves => Err(LoweringError::Unsupported(
            "v2:static-continues-until-eot-if-leaves",
        )),
        v2::StaticAbility::KeywordWithRestriction {
            keyword,
            restriction,
        } => {
            if !matches!(
                keyword.kind,
                v2::KeywordKind::Equip
                    | v2::KeywordKind::Crew
                    | v2::KeywordKind::Saddle
                    | v2::KeywordKind::Fortify
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:static-keyword-with-restriction",
                ));
            }
            let Some(lowered_res) =
                lower_activation_restrictions(std::slice::from_ref(restriction), ctx)?
            else {
                return Err(LoweringError::Unsupported(
                    "v2:static-keyword-with-restriction",
                ));
            };
            let prev_len = program.activated.len();
            apply_face_keyword(keyword, program, ctx)?;
            if program.activated.len() != prev_len + 1 {
                return Err(LoweringError::Unsupported(
                    "v2:static-keyword-with-restriction",
                ));
            }
            let added_id = program.activated[prev_len].id;
            let existing = program.activation_tables.restrictions.remove(&added_id);
            program
                .activation_tables
                .restrictions
                .insert(added_id, combine_restrictions(existing, lowered_res));
            Ok(())
        }
        v2::StaticAbility::SpendColorAsColor {
            from,
            to,
            self_activations_only,
        } => {
            let from_set = lower_color_set(*from);
            if from_set.is_empty() {
                return Err(LoweringError::Unsupported("v2:static-spend-color-as-color"));
            }
            let to_set = to.map(lower_color_set).unwrap_or_default();
            push_static_ability(
                program,
                StaticContinuousAbility::ManaSpendConversion {
                    id: ctx.alloc_static_id(),
                    from: from_set,
                    to: to_set,
                    self_activations_only: *self_activations_only,
                },
                None,
            )
        }
        v2::StaticAbility::LookAdditionalCards { action, extra } => {
            if *extra == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:static-look-additional-cards",
                ));
            }
            let event = match action {
                v2::ScaledPlayerAction::Surveil => {
                    spellwake_engine::characteristics::ReplaceableEvent::Surveil {
                        player: AffectedPlayers::One(ResolvingPlayer::Controller),
                    }
                }
                v2::ScaledPlayerAction::Scry => {
                    spellwake_engine::characteristics::ReplaceableEvent::Scry {
                        player: AffectedPlayers::One(ResolvingPlayer::Controller),
                    }
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-look-additional-cards",
                    ));
                }
            };
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id: ctx.alloc_static_id(),
                    event,
                    condition: None,
                    action:
                        spellwake_engine::characteristics::StaticReplacementAction::ModifyAmount {
                            add: Box::new(EngineValueExpr::Literal(RulesInteger::from(i64::from(
                                *extra,
                            )))),
                            multiply: 1,
                        },
                },
                None,
            )
        }
        v2::StaticAbility::MayEnterTappedWithRider { .. } => Err(LoweringError::Unsupported(
            "v2:static-may-enter-tapped-with-rider",
        )),
        v2::StaticAbility::AsFilterEntersMutate { .. } => Err(LoweringError::Unsupported(
            "v2:static-as-filter-enters-mutate",
        )),
        v2::StaticAbility::AdditionalNonManaCost {
            subject,
            is_activation,
            mana_abilities_only,
            self_only,
            cost,
            scale,
        } => {
            let extra = match cost {
                v2::Cost::PayLife(v2::ValueExpr::Const(n)) if *n > 0 => {
                    let n = u16::try_from(*n).map_err(|_| {
                        LoweringError::Unsupported("v2:static-additional-non-mana-cost")
                    })?;
                    spellwake_engine::activated::ExtraActivationCost::PayLife(
                        spellwake_engine::activated::ExtraLifeCost::Fixed(n),
                    )
                }
                v2::Cost::Sacrifice { count, filter } => {
                    let v2::ValueExpr::Const(n) = count else {
                        return Err(LoweringError::Unsupported(
                            "v2:static-additional-non-mana-cost",
                        ));
                    };
                    let n = u8::try_from(*n).ok().and_then(NonZeroU8::new).ok_or(
                        LoweringError::Unsupported("v2:static-additional-non-mana-cost"),
                    )?;
                    let ef = lower_object_filter(filter, ctx)?;
                    spellwake_engine::activated::ExtraActivationCost::SacrificePermanent {
                        filter: ef,
                        count: Some(n),
                        distinct_names: false,
                        count_expr: None,
                    }
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-additional-non-mana-cost",
                    ));
                }
            };
            let lowered_scale = match scale {
                None => spellwake_engine::characteristics::AdditionalCostScale::Fixed,
                Some(v2::ValueExpr::TargetCount) => {
                    spellwake_engine::characteristics::AdditionalCostScale::PerTarget
                }
                Some(v2::ValueExpr::ChromaInManaCost { color, .. }) => {
                    let colors = lower_color_set(*color);
                    let mt = match colors.iter().next() {
                        Some(Color::White) if colors.len() == 1 => {
                            spellwake_engine::mana::ManaType::White
                        }
                        Some(Color::Blue) if colors.len() == 1 => {
                            spellwake_engine::mana::ManaType::Blue
                        }
                        Some(Color::Black) if colors.len() == 1 => {
                            spellwake_engine::mana::ManaType::Black
                        }
                        Some(Color::Red) if colors.len() == 1 => {
                            spellwake_engine::mana::ManaType::Red
                        }
                        Some(Color::Green) if colors.len() == 1 => {
                            spellwake_engine::mana::ManaType::Green
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-additional-non-mana-cost",
                            ));
                        }
                    };
                    spellwake_engine::characteristics::AdditionalCostScale::PerManaSymbol(mt)
                }
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-additional-non-mana-cost",
                    ));
                }
            };
            let filter = if *is_activation && subject.is_ability {
                let mut ability_source = subject.clone();
                ability_source.is_ability = false;
                lower_object_filter(&ability_source, ctx)?
            } else {
                lower_object_filter(subject, ctx)?
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CostModifier {
                    id: ctx.alloc_static_id(),
                    modifier: SpellCostModifier::AdditionalExtraCost {
                        filter: Box::new(filter),
                        cost: Box::new(extra),
                        is_activation: *is_activation,
                        mana_abilities_only: *mana_abilities_only,
                        self_only: *self_only,
                        scale: lowered_scale,
                    },
                },
                None,
            )
        }
        v2::StaticAbility::CostModifierMaxCap { inner, max } => {
            let max_u8 = lower_pure_generic_mana_u8(max, "v2:static-cost-modifier-max-cap")?;
            if max_u8 == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:static-cost-modifier-max-cap",
                ));
            }
            let before_len = program.cast_reductions.len();
            lower_static_into_program(inner, program, ctx)?;
            if program.cast_reductions.len() == before_len + 1
                && let Some(CastReduction::Dynamic(expr)) = program.cast_reductions.last_mut()
            {
                let cap = RulesInteger::from(i64::from(max_u8));
                let orig = std::mem::replace(expr, Box::new(EngineValueExpr::Literal(cap.clone())));
                **expr = EngineValueExpr::Conditional {
                    left: orig.clone(),
                    comparison: Comparison::Greater,
                    right: Box::new(EngineValueExpr::Literal(cap.clone())),
                    then_value: Box::new(EngineValueExpr::Literal(cap)),
                    else_value: orig,
                };
                return Ok(());
            }
            Err(LoweringError::Unsupported(
                "v2:static-cost-modifier-max-cap",
            ))
        }
        v2::StaticAbility::PtModifierMaxCap { .. } => {
            Err(LoweringError::Unsupported("v2:static-pt-modifier-max-cap"))
        }
        v2::StaticAbility::CumulativeUpkeepAction { body } => {
            lower_cumulative_upkeep_action(body, program, ctx)
        }
        v2::StaticAbility::ProtectionFromDynamic { subject, predicate } => {
            use spellwake_engine::characteristics::{
                DynamicProtectionQuality, ProtectionFromQuality,
            };
            let dq = match predicate {
                v2::FilterPredicate::ManaValueOtherThanChosen => {
                    DynamicProtectionQuality::ManaValueNotChosenNumber
                }
                v2::FilterPredicate::ManaValueOfChosenQuality => {
                    DynamicProtectionQuality::ManaValueChosenParity
                }
                v2::FilterPredicate::ColorNotInCommanderIdentity(v2::PlayerRef::You) => {
                    DynamicProtectionQuality::ColorsNotInCommanderIdentity
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-protection-from-dynamic",
                    ));
                }
            };
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Abilities(AbilityChange::grant_keywords(
                        [KeywordAbility::ProtectionFrom(
                            ProtectionFromQuality::Dynamic(dq),
                        )],
                    ))]),
                },
                None,
            )
        }
        v2::StaticAbility::ActivateGrantedAbilitiesOnceEachTurn => {
            let mut upgraded = false;
            for ab in program
                .continuous
                .iter_mut()
                .chain(program.additional_battlefield_abilities.iter_mut())
            {
                if let StaticContinuousAbility::Battlefield { parts, .. } = ab {
                    for part in &mut parts.0 {
                        if let StaticPart::InheritZoneAbilities { scope, .. } = part
                            && *scope
                                == spellwake_engine::characteristics::InheritAbilityScope::Activated
                        {
                            *scope = spellwake_engine::characteristics::InheritAbilityScope::ActivatedOnceEachTurn;
                            upgraded = true;
                        }
                    }
                }
            }
            if upgraded {
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:static-activate-granted-once-each-turn",
                ))
            }
        }
        v2::StaticAbility::SpendAnyColorForGrantedAbilities => push_static_ability(
            program,
            StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::SpendManaAsAnyColor {
                    player: PlayerRelation::Controller,
                    filter: None,
                    ability_source: Some(Box::new(ObjectFilter::self_object())),
                    any_type: false,
                },
            },
            None,
        ),
        v2::StaticAbility::PayAlternativeKeywordCost {
            subject,
            keyword,
            category,
            first_each_turn,
            alt_cost,
        } => lower_pay_alternative_keyword_cost(
            subject.as_ref(),
            *keyword,
            *category,
            *first_each_turn,
            alt_cost,
            program,
            ctx,
            None,
        ),
        v2::StaticAbility::CastFromHandWithCostReduction { .. } => Err(LoweringError::Unsupported(
            "v2:static-cast-from-hand-with-cost-reduction",
        )),
        v2::StaticAbility::AfterDieRollModifyResult {
            cost,
            delta,
            once_each_turn,
        } => {
            let lowered_cost = match cost {
                v2::Cost::PayLife(val) => {
                    let amt =
                        super::value::lower_value_const(val).and_then(|v| u8::try_from(v).ok());
                    let Some(amt) = amt.filter(|&a| a > 0) else {
                        return Err(LoweringError::Unsupported(
                            "v2:static-after-die-roll-modify-result",
                        ));
                    };
                    spellwake_engine::characteristics::DieRollModifyCost::PayLife(amt)
                }
                v2::Cost::RemoveCounters {
                    kind,
                    count,
                    subject,
                } if subject.is_none()
                    || matches!(subject.as_ref(), Some(v2::SubjectRef::SelfObject)) =>
                {
                    let Some(cnt) =
                        super::value::lower_value_const(count).and_then(|v| u8::try_from(v).ok())
                    else {
                        return Err(LoweringError::Unsupported(
                            "v2:static-after-die-roll-modify-result",
                        ));
                    };
                    let Ok(ck) = super::atoms::lower_counter_kind(kind) else {
                        return Err(LoweringError::Unsupported(
                            "v2:static-after-die-roll-modify-result",
                        ));
                    };
                    if cnt == 0 {
                        return Err(LoweringError::Unsupported(
                            "v2:static-after-die-roll-modify-result",
                        ));
                    }
                    spellwake_engine::characteristics::DieRollModifyCost::RemoveCounterFromSource {
                        kind: ck,
                        count: cnt,
                    }
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-after-die-roll-modify-result",
                    ));
                }
            };
            let id = ctx.alloc_static_id();
            push_static_ability(
                program,
                StaticContinuousAbility::EventReplacement {
                    id,
                    event: spellwake_engine::characteristics::ReplaceableEvent::RollDice {
                        player: AffectedPlayers::One(ResolvingPlayer::Controller),
                    },
                    condition: None,
                    action: spellwake_engine::characteristics::StaticReplacementAction::ModifyDieRollResult {
                        cost: lowered_cost,
                        delta: u8::try_from(*delta).map_err(|_| LoweringError::Unsupported("v2:static-after-die-roll-modify-result"))?,
                        once_each_turn: *once_each_turn,
                    },
                },
                None,
            )
        }
        v2::StaticAbility::CastWhileSearchingLibrary => Err(LoweringError::Unsupported(
            "v2:static-cast-while-searching-library",
        )),
        v2::StaticAbility::MulliganExileHandDraw => Err(LoweringError::Unsupported(
            "v2:static-mulligan-exile-hand-draw",
        )),
        v2::StaticAbility::LandwalkOfBasicTypesAmong { .. } => Err(LoweringError::Unsupported(
            "v2:static-landwalk-of-basic-types-among",
        )),
        v2::StaticAbility::IgnoreEffectWithCost {
            player,
            cost,
            duration: v2::Duration::UntilEndOfTurn,
            inner: Some(inner),
        } => {
            let payer = match player {
                v2::PlayerRef::AnyPlayer
                | v2::PlayerRef::EachPlayer
                | v2::PlayerRef::ThatPlayer
                | v2::PlayerRef::ItsController => PlayerRelation::AnyParticipant,
                v2::PlayerRef::You => PlayerRelation::Controller,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    PlayerRelation::Opponent
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-ignore-effect-with-cost",
                    ));
                }
            };
            let extra = match cost {
                v2::Cost::Mana(mc) => {
                    let (mana_cost, x_count, hybrids, snow_count) = lower_v2_mana_cost(mc)?;
                    if x_count > 0 || !hybrids.is_empty() || snow_count > 0 {
                        return Err(LoweringError::Unsupported(
                            "v2:static-ignore-effect-with-cost",
                        ));
                    }
                    spellwake_engine::activated::ExtraActivationCost::PayMana(mana_cost)
                }
                v2::Cost::Sacrifice { count, filter } => {
                    let v2::ValueExpr::Const(n) = count else {
                        return Err(LoweringError::Unsupported(
                            "v2:static-ignore-effect-with-cost",
                        ));
                    };
                    let n = u8::try_from(*n).ok().and_then(NonZeroU8::new).ok_or(
                        LoweringError::Unsupported("v2:static-ignore-effect-with-cost"),
                    )?;
                    let mut cleaned = filter.clone();
                    cleaned
                        .predicates
                        .retain(|p| !matches!(p, v2::FilterPredicate::OfPlayerChoice(_)));
                    let ef = lower_object_filter(&cleaned, ctx)?;
                    spellwake_engine::activated::ExtraActivationCost::SacrificePermanent {
                        filter: ef,
                        count: Some(n),
                        distinct_names: false,
                        count_expr: None,
                    }
                }
                v2::Cost::Exile {
                    count,
                    filter,
                    from,
                } => {
                    let v2::ValueExpr::Const(n) = count else {
                        return Err(LoweringError::Unsupported(
                            "v2:static-ignore-effect-with-cost",
                        ));
                    };
                    let n = u8::try_from(*n).ok().and_then(NonZeroU8::new).ok_or(
                        LoweringError::Unsupported("v2:static-ignore-effect-with-cost"),
                    )?;
                    let from_gy = from.iter().any(|z| z.zone == v2::ZoneKind::Graveyard)
                        || filter
                            .zones
                            .iter()
                            .any(|z| z.zone == v2::ZoneKind::Graveyard);
                    let zone = if from_gy {
                        spellwake_engine::activated::CostExileZone::Graveyard
                    } else {
                        return Err(LoweringError::Unsupported(
                            "v2:static-ignore-effect-with-cost",
                        ));
                    };
                    let mut cleaned = filter.clone();
                    cleaned.zones.clear();
                    let ef = lower_object_filter(&cleaned, ctx)?;
                    spellwake_engine::activated::ExtraActivationCost::ExileObjects {
                        zone,
                        filter: ef,
                        count: Some(n),
                        exclude_source: false,
                        count_expr: None,
                    }
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-ignore-effect-with-cost",
                    ));
                }
            };
            let mut sub_prog = Program::artifact(None, Vec::new());
            lower_static_into_program(inner, &mut sub_prog, ctx)?;
            if !sub_prog.static_conditions.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:static-ignore-effect-with-cost",
                ));
            }
            let mut lowered_inner = Vec::new();
            if let Some(c) = sub_prog.continuous {
                lowered_inner.push(c);
            }
            lowered_inner.extend(sub_prog.additional_battlefield_abilities);
            if lowered_inner.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:static-ignore-effect-with-cost",
                ));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::IgnorableStatic {
                    id: ctx.alloc_static_id(),
                    payer,
                    cost: Box::new(extra),
                    inner: lowered_inner,
                },
                None,
            )
        }
        v2::StaticAbility::IgnoreEffectWithCost { .. } => Err(LoweringError::Unsupported(
            "v2:static-ignore-effect-with-cost",
        )),
        v2::StaticAbility::ZoneCastPermissionExt {
            player,
            filter,
            zones,
            mode,
            spend_as_any_color,
            mana_source_filter,
            on_cast_rider,
            condition,
        } => lower_zone_cast_permission_ext_into_program(
            *player,
            filter.as_ref(),
            zones,
            mode,
            *spend_as_any_color,
            mana_source_filter.as_ref(),
            on_cast_rider.as_deref(),
            condition.as_ref(),
            program,
            ctx,
        ),
        v2::StaticAbility::EntersWithCopyOfEachCounterKindOnSelf { .. } => Err(
            LoweringError::Unsupported("v2:static-enters-with-copy-of-each-counter-kind"),
        ),
        v2::StaticAbility::LookAtFaceDownAnyTime { player, filter } => {
            let players = lower_static_player_relation(*player)?;
            let filter_ok = filter.zones.is_empty()
                && !filter.any_spell
                && !filter.is_ability
                && filter.stat_bounds.is_empty()
                && filter.predicates.is_empty();
            if !filter_ok {
                return Err(LoweringError::Unsupported(
                    "v2:static-look-at-face-down-any-time",
                ));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission: CastPermissionRule::LookAtFaceDown { players },
                },
                None,
            )
        }
        v2::StaticAbility::LookAtSubjectAnyTime { .. } => Err(LoweringError::Unsupported(
            "v2:static-look-at-subject-any-time",
        )),
        v2::StaticAbility::AssignAttackerDamage { .. } => Err(LoweringError::Unsupported(
            "v2:static-assign-attacker-damage",
        )),
        v2::StaticAbility::UnlockCostReduction(_) => Err(LoweringError::Unsupported(
            "v2:static-unlock-cost-reduction",
        )),
        v2::StaticAbility::ActivateFromHandAnyTime { .. } => Err(LoweringError::Unsupported(
            "v2:static-activate-from-hand-any-time",
        )),
        v2::StaticAbility::DiscardAnyTimeAsInstant { .. } => Err(LoweringError::Unsupported(
            "v2:static-discard-any-time-as-instant",
        )),
        v2::StaticAbility::PayLifeInsteadOfManaSymbol { .. } => Err(LoweringError::Unsupported(
            "v2:static-pay-life-instead-of-mana-symbol",
        )),
        v2::StaticAbility::DrawDuringStep { .. } => {
            Err(LoweringError::Unsupported("v2:static-draw-during-step"))
        }
        v2::StaticAbility::PlayerCantSacrificeForCosts {
            player: v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer,
            filter,
            except_mana,
            condition: None,
        } => {
            let ef = lower_object_filter(filter, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::CostSacrificeRestriction {
                    id: ctx.alloc_static_id(),
                    filter: Box::new(ef),
                    except_mana: *except_mana,
                },
                None,
            )
        }
        v2::StaticAbility::PlayerCantSacrificeForCosts { .. } => Err(LoweringError::Unsupported(
            "v2:static-player-cant-sacrifice-for-costs",
        )),
        v2::StaticAbility::PlayerCantChooseUntappedTarget {
            player: v2::PlayerRef::You,
            filter,
            condition: None,
        } => {
            let mut untapped_filter = (**filter).clone();
            untapped_filter.tapped = Some(false);
            let ef = lower_object_filter(&untapped_filter, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::CastTargetRestriction {
                    id: ctx.alloc_static_id(),
                    forbidden_filter: Box::new(ef),
                },
                None,
            )
        }
        v2::StaticAbility::PlayerCantChooseUntappedTarget { .. } => Err(
            LoweringError::Unsupported("v2:static-player-cant-choose-untapped-target"),
        ),
        v2::StaticAbility::PlayerMustAttackWithAtLeastOne {
            player: v2::PlayerRef::EachOpponent,
            filter,
            target,
            condition: None,
        } => {
            let filter_ok = match filter {
                None => true,
                Some(f) => {
                    f.any_types == spellwake_oracle_compiler::ast::CardTypeMask::CREATURE
                        && f.all_types.is_empty()
                        && f.forbidden_types.is_empty()
                        && f.subtypes.is_empty()
                        && f.predicates.is_empty()
                        && f.flags.is_empty()
                }
            };
            let must_attack_controller = match target.as_deref() {
                None => Some(false),
                Some(v2::SubjectRef::Player(v2::PlayerRef::You)) => Some(true),
                Some(v2::SubjectRef::Compound(parts))
                    if parts.len() == 2
                        && matches!(parts[0], v2::SubjectRef::Player(v2::PlayerRef::You))
                        && matches!(
                            &parts[1],
                            v2::SubjectRef::Group(f)
                                if f.any_types
                                    == spellwake_oracle_compiler::ast::CardTypeMask::PLANESWALKER
                                    && f.predicates.is_empty()
                                    && f.flags.is_empty()
                        ) =>
                {
                    Some(true)
                }
                _ => None,
            };
            if filter_ok && let Some(must_attack_controller) = must_attack_controller {
                push_attack_requirement(
                    program,
                    AttackRequirement::EachOpponentMustAttackWithAtLeastOne {
                        must_attack_controller,
                    },
                );
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:static-player-must-attack-with-at-least-one",
                ))
            }
        }
        v2::StaticAbility::PlayerMustAttackWithAtLeastOne { .. } => Err(
            LoweringError::Unsupported("v2:static-player-must-attack-with-at-least-one"),
        ),
        v2::StaticAbility::DraftPhaseRule { timing, body: _ } => {
            let meta = program.draft_metadata.get_or_insert_default();
            let tag = match timing {
                v2::DraftTiming::RevealAsDraft => {
                    meta.reveal_on_draft = true;
                    "reveal_as_draft".to_string()
                }
                v2::DraftTiming::AsYouDraft(_) => "as_you_draft".to_string(),
                v2::DraftTiming::DuringDraft => "during_draft".to_string(),
                v2::DraftTiming::AfterDraftingCount(n) => format!("after_drafting_{n}"),
                v2::DraftTiming::BeforeShuffleToStart => "before_shuffle_to_start".to_string(),
                v2::DraftTiming::ImmediatelyAfterDraft => "immediately_after_draft".to_string(),
                v2::DraftTiming::InsteadOfDrafting => "instead_of_drafting".to_string(),
                v2::DraftTiming::AsYouCreateDeck => "as_you_create_deck".to_string(),
                v2::DraftTiming::PassLastCardToDrafter(name) => {
                    format!("pass_last_card_to:{name}")
                }
            };
            meta.rule_tags.push(tag);
            Ok(())
        }
        v2::StaticAbility::DeckMaxCopiesNamed { max, name } => {
            if *max == 0 || name.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:static-deck-max-copies-named",
                ));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::DeckMaxCopies {
                    id: ctx.alloc_static_id(),
                    max: *max,
                    name: name.clone(),
                },
                None,
            )
        }
        v2::StaticAbility::EffectsCountAsNamed {
            spell_name,
            count_as,
        } => {
            if spell_name.is_empty() || count_as.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:static-effects-count-as-named",
                ));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::GraveyardCountAsNamed {
                    id: ctx.alloc_static_id(),
                    spell_name: spell_name.clone(),
                    count_as: count_as.clone(),
                },
                None,
            )
        }
        v2::StaticAbility::LoyaltyAbilitiesCostAdditionalDelta(_) => Err(
            LoweringError::Unsupported("v2:stage4c:static-loyalty-abilities-cost-additional-delta"),
        ),
        v2::StaticAbility::FirstCardForetellCost(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:static-first-card-foretell-cost",
        )),
        v2::StaticAbility::FirstSpellWithManaSourceGainsKeyword { .. } => {
            Err(LoweringError::Unsupported(
                "v2:stage4c:static-first-spell-with-mana-source-gains-keyword",
            ))
        }
        v2::StaticAbility::AsYouCascade(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:static-as-you-cascade",
        )),
        v2::StaticAbility::SpendOnlyColoredManaOnX => Err(LoweringError::Unsupported(
            "v2:stage4c:static-spend-only-colored-mana-on-x",
        )),
        v2::StaticAbility::MaxOneManaPerColorSpentThisWay => Err(LoweringError::Unsupported(
            "v2:stage4c:static-max-one-mana-per-color-spent-this-way",
        )),
        v2::StaticAbility::HasFullTextOf { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:static-has-full-text-of",
        )),
        v2::StaticAbility::HasStatsAndTypesOf { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:static-has-stats-and-types-of",
        )),
        v2::StaticAbility::HasAbilitiesOfStickers { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:static-has-abilities-of-stickers",
        )),
        v2::StaticAbility::LandsOfFirstChosenTypeAreSecond => Err(LoweringError::Unsupported(
            "v2:stage4c:static-lands-of-first-chosen-type-are-second",
        )),
        v2::StaticAbility::AssignCombatDamageFlexible {
            subject,
            target_filter,
            divided_among_defending_and_creatures,
            single_defending_creature,
        } => {
            let selector = lower_subject_to_permanent_selector(subject, ctx)?;
            let tf = lower_object_filter(target_filter, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::FlexibleCombatDamage {
                    id: ctx.alloc_static_id(),
                    selector,
                    target_filter: Box::new(tf),
                    divided_among_defending_and_creatures: *divided_among_defending_and_creatures,
                    single_defending_creature: *single_defending_creature,
                },
                None,
            )
        }
        v2::StaticAbility::AttackingDoesntTapCreatures { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:static-attacking-doesnt-tap-creatures",
        )),
        v2::StaticAbility::TapLandForManaColorOverride { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:static-tap-land-for-mana-color-override",
        )),
        v2::StaticAbility::DeckAlsoAllowsLands { inner } => match inner.as_ref() {
            v2::StaticAbility::CompanionRestriction(cond) => {
                lower_companion_restriction(cond, true, program, ctx)
            }
            _ => Err(LoweringError::Unsupported(
                "v2:stage4c:static-deck-also-allows-lands",
            )),
        },
        v2::StaticAbility::CopyKeywordExceptions(exceptions) => {
            let Some(casualty) = program.casualty.as_mut() else {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:static-copy-keyword-exceptions",
                ));
            };
            if exceptions.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:static-copy-keyword-exceptions",
                ));
            }
            for ex in exceptions {
                match ex {
                    v2::CopyException::NotLegendary => {
                        casualty.copy_nonlegendary = true;
                    }
                    v2::CopyException::StartingLoyalty(v2::ValueExpr::Var(v2::VarName::X))
                        if casualty.threshold
                            == spellwake_engine::program::CasualtyThreshold::VariableX =>
                    {
                        casualty.copy_starting_loyalty_from_x = true;
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:stage4c:static-copy-keyword-exceptions",
                        ));
                    }
                }
            }
            Ok(())
        }
    }
}

fn collect_all_static_ids(program: &Program) -> Vec<StaticAbilityId> {
    let mut ids = Vec::new();
    if let Some(ref c) = program.continuous {
        ids.push(c.id());
    }
    for a in &program.additional_battlefield_abilities {
        ids.push(a.id());
    }
    ids
}

fn mark_discount_mana_colored_only(program: &mut Program, ids: &[StaticAbilityId]) -> bool {
    if ids.is_empty() {
        return false;
    }
    let is_colored_discount = |ability: &StaticContinuousAbility| {
        matches!(
            ability,
            StaticContinuousAbility::CostModifier {
                modifier: SpellCostModifier::DiscountMana {
                    mana,
                    colored_only: false,
                    ..
                },
                ..
            } if !mana.required.is_empty()
        )
    };
    let mut matched = 0usize;
    if let Some(ref c) = program.continuous
        && ids.contains(&c.id())
    {
        if !is_colored_discount(c) {
            return false;
        }
        matched += 1;
    }
    for a in &program.additional_battlefield_abilities {
        if ids.contains(&a.id()) {
            if !is_colored_discount(a) {
                return false;
            }
            matched += 1;
        }
    }
    if matched != ids.len() {
        return false;
    }
    let patch = |ability: &mut StaticContinuousAbility| {
        if ids.contains(&ability.id())
            && let StaticContinuousAbility::CostModifier {
                modifier: SpellCostModifier::DiscountMana { colored_only, .. },
                ..
            } = ability
        {
            *colored_only = true;
        }
    };
    if let Some(ref mut c) = program.continuous {
        patch(c);
    }
    for a in &mut program.additional_battlefield_abilities {
        patch(a);
    }
    true
}

/// Lower a duration-scoped `v2::StaticAbility` into `Instruction::ApplyContinuous` on `acc`.
///
/// # Errors
/// Returns [`LoweringError::Unsupported`] whenever the static ability has no faithful
/// temporary continuous representation.
pub(crate) fn lower_temporary_static(
    ability: &v2::StaticAbility,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match ability {
        v2::StaticAbility::Compound(parts) => {
            if parts.is_empty() {
                return Err(LoweringError::Unsupported("v2:temp-static-empty-compound"));
            }
            if let Some((combined_rule, None)) = try_combine_win_lose_compound(parts, ctx)? {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(combined_rule),
                        duration,
                    ),
                )));
                return Ok(());
            }
            for part in parts {
                lower_temporary_static(part, duration.clone(), acc, ctx)?;
            }
            Ok(())
        }
        v2::StaticAbility::RuleRestriction {
            subject,
            rule:
                v2::RuleRestrictionKind::CanBeTargetedIgnoringHexproof {
                    by,
                    hexproof,
                    shroud,
                },
            condition: None,
        } if *by != v2::PlayerRef::You
            && matches!(subject, None | Some(v2::SubjectRef::SelfObject)) =>
        {
            let player = lower_resolving_player(*by, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::IgnoreShroudForPlayer {
                        target: Box::new(spellwake_engine::program::EffectSubject::AbilitySource),
                        player,
                        hexproof: *hexproof,
                        shroud: *shroud,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::RuleRestriction {
            subject: Some(v2::SubjectRef::Compound(parts)),
            rule:
                v2::RuleRestrictionKind::CanBeTargetedIgnoringHexproof {
                    by: v2::PlayerRef::You,
                    hexproof: true,
                    shroud: false,
                },
            condition: None,
        } => {
            let mut include_opponents_player = false;
            let mut perm_parts = Vec::new();
            for part in parts {
                if matches!(
                    part,
                    v2::SubjectRef::Player(
                        v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent,
                    )
                ) {
                    include_opponents_player = true;
                } else {
                    perm_parts.push(part);
                }
            }
            if !include_opponents_player || perm_parts.is_empty() {
                return Err(LoweringError::Unsupported("v2:subject:player-as-object"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(
                        StaticContinuousAbility::IgnoreOpponentsPlayerHexproof {
                            id: ctx.alloc_static_id(),
                        },
                    ),
                    duration.clone(),
                ),
            )));
            for part in perm_parts {
                let sel = lower_subject_to_permanent_selector(part, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::IgnoreOpponentsHexproof {
                                selector: Box::new(sel),
                                include_shroud: false,
                            },
                        }),
                        duration.clone(),
                    ),
                )));
            }
            Ok(())
        }
        v2::StaticAbility::RuleRestriction {
            subject: Some(v2::SubjectRef::SelfObject),
            rule:
                v2::RuleRestrictionKind::DamageToFilterCantBePreventedOrRedirected {
                    target_filter, ..
                },
            condition: None,
        } => {
            let ef = lower_object_filter(target_filter, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::DamageRule {
                        id: ctx.alloc_static_id(),
                        rule: StaticDamageRule::DamageToFilterCantBePreventedOrRedirected(
                            Box::new(ef),
                        ),
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::NextSpellModifier { filter, effect } => {
            lower_temp_next_spell_modifier(filter, effect, duration, acc, ctx)
        }
        v2::StaticAbility::ContinuousModifyPT {
            subject,
            power,
            toughness,
            grant_keywords,
            scale,
            condition: None,
        } => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let p_expr = lower_pt_delta(*power, scale.as_deref(), ctx)?;
            let t_expr = lower_pt_delta(*toughness, scale.as_deref(), ctx)?;
            let granted = lower_granted_keywords(grant_keywords, ctx)?;
            let has_non_static_grant = !granted.extra_triggers.is_empty()
                || !granted.extra_activated.is_empty()
                || !granted.extra_activated_restricted.is_empty()
                || granted.ability_change.granted_exalted > 0
                || granted.ability_change.granted_toxic.is_some()
                || !granted.ability_change.granted_combat_keywords.is_empty();
            let spec = match (&p_expr, &t_expr) {
                (EngineValueExpr::Literal(p), EngineValueExpr::Literal(t)) => {
                    let mut parts = Vec::new();
                    if *p != RulesInteger::from(0)
                        || *t != RulesInteger::from(0)
                        || grant_keywords.is_empty()
                    {
                        parts.push(ResolvedPartSpec::ModifyPT(PowerToughness {
                            power: p.clone(),
                            toughness: t.clone(),
                        }));
                    }
                    append_granted_keywords_resolved(&mut parts, granted);
                    ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(parts), duration)
                }
                _ if !has_non_static_grant => ApplyContinuousSpec::dynamic_boost(
                    query,
                    p_expr,
                    t_expr,
                    granted.ability_change.granted_keywords,
                    BTreeSet::new(),
                    duration,
                ),
                _ => {
                    let mut parts = vec![ResolvedPartSpec::ModifyPTExpr {
                        power: Box::new(p_expr),
                        toughness: Box::new(t_expr),
                    }];
                    append_granted_keywords_resolved(&mut parts, granted);
                    ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(parts), duration)
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            Ok(())
        }
        v2::StaticAbility::GrantKeywords {
            subject,
            keywords,
            condition: None,
        } => {
            if keywords.is_empty() {
                return Err(LoweringError::Unsupported("v2:temp-static-empty-keywords"));
            }
            if let v2::SubjectRef::Player(player) = subject {
                let mut kws = BTreeSet::new();
                for kw in keywords {
                    kws.extend(crate::v2_lowering::atoms::lower_keyword_abilities(kw, ctx)?);
                }
                let players = lower_affected_players(*player, acc, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::PlayerGrantKeyword {
                            players,
                            keywords: kws,
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            // Spell-scoped temporary keyword grants ("Until end of turn, creature spells you cast have cascade/storm/affinity/...").
            if let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) =
                subject
                && f.any_spell
            {
                let any_player = match f.controller {
                    None => true,
                    Some(ControllerRelation::You) => false,
                    Some(_) => {
                        return Err(LoweringError::Unsupported(
                            "v2:static-grant-spell-keyword-controller",
                        ));
                    }
                };
                let matching = lower_spell_filter(f, ctx)?;
                for kw in keywords {
                    let ab = if kw.kind == v2::KeywordKind::Cascade && kw.param.is_none() {
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::GrantSpellCascade {
                                any_player,
                                matching,
                                count: NonZeroU8::MIN,
                            },
                        }
                    } else if let Some(grant) = try_lower_granted_spell_keyword(kw, ctx)? {
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::GrantSpellAbility {
                                any_player,
                                matching,
                                grant: Box::new(grant),
                            },
                        }
                    } else {
                        for engine_kw in lower_keyword_abilities(kw, ctx)? {
                            acc.push(Instruction::ApplyContinuous(Box::new(
                                ApplyContinuousSpec::temporary_rule(
                                    TemporaryRuleKind::temporary_static(
                                        StaticContinuousAbility::CastPermission {
                                            id: ctx.alloc_static_id(),
                                            permission: CastPermissionRule::GrantSpellKeyword {
                                                any_player,
                                                matching,
                                                keyword: engine_kw,
                                            },
                                        },
                                    ),
                                    duration.clone(),
                                ),
                            )));
                        }
                        continue;
                    };
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::temporary_static(ab),
                            duration.clone(),
                        ),
                    )));
                }
                return Ok(());
            }
            // Non-battlefield zone temporary keyword grants ("Until end of turn, instant and sorcery cards in your graveyard have flashback/...").
            if let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) =
                subject
                && !f.zones.is_empty()
            {
                let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
                if sel.zone_scope != SelectorZoneScope::Battlefield {
                    let (any_player, matching) =
                        lower_non_battlefield_spell_grant_target(subject, sel.zone_scope, ctx)?;
                    for kw in keywords {
                        if let Some(grant) = try_lower_granted_spell_keyword(kw, ctx)? {
                            acc.push(Instruction::ApplyContinuous(Box::new(
                                ApplyContinuousSpec::temporary_rule(
                                    TemporaryRuleKind::temporary_static(
                                        StaticContinuousAbility::CastPermission {
                                            id: ctx.alloc_static_id(),
                                            permission: CastPermissionRule::GrantSpellAbility {
                                                any_player,
                                                matching,
                                                grant: Box::new(grant),
                                            },
                                        },
                                    ),
                                    duration.clone(),
                                ),
                            )));
                        } else {
                            return Err(LoweringError::Unsupported(
                                "v2:selector:non-battlefield-zone",
                            ));
                        }
                    }
                    return Ok(());
                }
            }
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let granted = lower_granted_keywords(keywords, ctx)?;
            let mut parts = Vec::new();
            append_granted_keywords_resolved(&mut parts, granted);
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(parts), duration),
            )));
            Ok(())
        }
        v2::StaticAbility::GrantAbility {
            subject,
            ability: face,
            condition: None,
        } => lower_temp_grant_ability(subject, face, duration, acc, ctx),
        v2::StaticAbility::SetSubtypes {
            subject,
            subtypes,
            keep_existing,
        } => lower_temp_set_subtypes(subject, subtypes, *keep_existing, duration, acc, ctx),
        v2::StaticAbility::SetCardTypes {
            subject,
            card_types,
            keep_existing,
        } => {
            let types = lower_card_type_set(*card_types);
            if types.is_empty() {
                return Err(LoweringError::Unsupported("v2:temp-static-set-card-types"));
            }
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let type_op = if *keep_existing {
                TypeOperation::Add(types)
            } else {
                TypeOperation::Set(types)
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: type_op,
                        subtypes: SubtypeOperation::Keep,
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::Conditional { condition, inner } => {
            let Ok(sc) = lower_static_source_condition(condition, ctx) else {
                return Err(LoweringError::Unsupported("v2:temp-static-conditional"));
            };
            let mut sub_acc = BodyAcc::new();
            lower_temporary_static(inner, duration, &mut sub_acc, ctx)?;
            if sub_acc.target_set || sub_acc.instructions.is_empty() {
                return Err(LoweringError::Unsupported("v2:temp-static-conditional"));
            }
            let all_plain_temp_static = sub_acc.instructions.iter().all(|instr| {
                matches!(
                    instr,
                    Instruction::ApplyContinuous(spec)
                        if matches!(
                            &spec.payload,
                            ContinuousPayload::TemporaryRule(rule)
                                if matches!(
                                    rule.as_ref(),
                                    TemporaryRuleKind::TemporaryStatic {
                                        condition: None,
                                        one_shot: false,
                                        ..
                                    }
                                )
                        )
                )
            });
            if !all_plain_temp_static {
                return Err(LoweringError::Unsupported("v2:temp-static-conditional"));
            }
            for mut instr in sub_acc.instructions {
                if let Instruction::ApplyContinuous(ref mut spec) = instr
                    && let ContinuousPayload::TemporaryRule(ref mut rule) = spec.payload
                    && let TemporaryRuleKind::TemporaryStatic {
                        condition: slot, ..
                    } = rule.as_mut()
                {
                    *slot = Some(Box::new(sc.clone()));
                }
                acc.push(instr);
            }
            Ok(())
        }
        v2::StaticAbility::SubjectRule {
            subject,
            rule,
            condition: None,
        } => lower_temp_subject_rule(subject, rule, duration, acc, ctx),
        v2::StaticAbility::PreventDamageStatic {
            combat_only,
            noncombat_only,
            source,
            target,
        } => {
            if *noncombat_only {
                let (src_flt, src_ctrl) = match source {
                    None => (None, PlayerRelation::AnyParticipant),
                    Some(
                        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
                    ) => lower_damage_source_filter(Some(f), ctx)?,
                    Some(_) => {
                        return Err(LoweringError::Unsupported(
                            "v2:temp-prevent-noncombat-damage",
                        ));
                    }
                };
                let recipient = match target {
                    None => StaticDamageRecipient::Any,
                    Some(t) => lower_damage_recipient(t, ctx)?,
                };
                if matches!(
                    recipient,
                    StaticDamageRecipient::SelfObject | StaticDamageRecipient::AttachedHost
                ) {
                    return Err(LoweringError::Unsupported(
                        "v2:temp-prevent-noncombat-damage",
                    ));
                }
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::DamageRule {
                            id: ctx.alloc_static_id(),
                            rule: StaticDamageRule::ModifyDamage {
                                source: src_flt,
                                source_controller: src_ctrl,
                                recipient,
                                kind: StaticDamageKind::NoncombatOnly,
                                op: StaticDamageOp::PreventAll,
                            },
                        }),
                        duration,
                    ),
                )));
                return Ok(());
            }
            let src_flt = match source {
                None => None,
                Some(
                    v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
                ) => Some(lower_object_filter(f, ctx)?),
                Some(v2::SubjectRef::SelfObject) => Some(ObjectFilter::self_object()),
                Some(_) => {
                    return Err(LoweringError::Unsupported("v2:temp-prevent-damage-source"));
                }
            };
            let recipient = match target {
                None => StaticDamageRecipient::Any,
                Some(t) => lower_damage_recipient(t, ctx)?,
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::PreventDamageShield {
                        amount: None,
                        source: src_flt,
                        source_chosen_color: false,
                        source_chosen_type: false,
                        source_chosen_object: false,
                        source_is_target: false,
                        half_round_down: false,
                        recipient,
                        combat_only: *combat_only,
                        one_shot: false,
                        divided: false,
                        followup: None,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::RuleRestriction {
            subject,
            rule,
            condition: None,
        } => lower_temp_rule_restriction(subject.as_ref(), rule, duration, acc, ctx),
        v2::StaticAbility::PlayerRestriction {
            player,
            restriction,
            condition: None,
        } => lower_temp_player_restriction(*player, *restriction, duration, acc, ctx),
        v2::StaticAbility::CantCastSpellsMatching {
            player,
            filter,
            condition: None,
        } => {
            let players = lower_affected_players(*player, acc, ctx)?;
            let ef = lower_object_filter(filter, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::CantCastSpells {
                        players,
                        zone: None,
                        filter: Some(ef),
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::CostModifier {
            subject,
            self_spell: false,
            delta,
            less,
            scale,
            min_mana: None,
            condition,
        } => {
            let static_cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
            if let Ok(n) = lower_pure_generic_mana_u8(delta, "v2:temp-static-cost-modifier-mana") {
                if n == 0 {
                    return Err(LoweringError::Unsupported(
                        "v2:temp-static-cost-modifier-mana",
                    ));
                }
                if let Some(sc) = static_cond {
                    let (any_player, opponents_only) = match subject.controller {
                        None => (true, false),
                        Some(ControllerRelation::You) => (false, false),
                        Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                            (false, true)
                        }
                        Some(_) => {
                            return Err(LoweringError::Unsupported(
                                "v2:temp-static-cost-modifier-controller",
                            ));
                        }
                    };
                    let matching = lower_spell_filter(subject, ctx)?;
                    let modifier = if *less {
                        if opponents_only {
                            return Err(LoweringError::Unsupported(
                                "v2:temp-static-cost-modifier-controller",
                            ));
                        }
                        let amount = match scale {
                            None => {
                                let nz = NonZeroU8::new(n).ok_or(LoweringError::Unsupported(
                                    "v2:temp-static-cost-modifier-mana",
                                ))?;
                                SpellDiscount::Fixed(nz)
                            }
                            Some(scale_expr) => {
                                let mut ve = lower_cost_scale_value_expr(scale_expr, ctx)?;
                                if !ve.is_world_evaluable() {
                                    return Err(LoweringError::Unsupported(
                                        "v2:temp-static-unsupported",
                                    ));
                                }
                                if n > 1 {
                                    ve = EngineValueExpr::Scale {
                                        expr: Box::new(ve),
                                        factor: RulesInteger::from(i64::from(n)),
                                    };
                                }
                                SpellDiscount::Dynamic(Box::new(ve))
                            }
                        };
                        SpellCostModifier::Discount {
                            any_player,
                            matching,
                            amount,
                        }
                    } else {
                        if scale.is_some() {
                            return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
                        }
                        let nz = NonZeroU8::new(n).ok_or(LoweringError::Unsupported(
                            "v2:temp-static-cost-modifier-mana",
                        ))?;
                        let controller = if any_player {
                            ControllerSelector::Any
                        } else if opponents_only {
                            ControllerSelector::Opponents
                        } else {
                            ControllerSelector::SourceController
                        };
                        SpellCostModifier::Increase {
                            controller,
                            matching,
                            amount: SpellDiscount::Fixed(nz),
                        }
                    };
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::conditional_temporary_static(
                                sc,
                                StaticContinuousAbility::CostModifier {
                                    id: ctx.alloc_static_id(),
                                    modifier,
                                },
                            ),
                            duration,
                        ),
                    )));
                    return Ok(());
                }
                let players = match subject.controller {
                    None => AffectedPlayers::EachPlayer,
                    Some(ControllerRelation::You) => {
                        AffectedPlayers::One(ResolvingPlayer::Controller)
                    }
                    Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                        AffectedPlayers::EachOpponent
                    }
                    Some(ControllerRelation::TargetPlayer) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::TargetPlayer, acc, ctx)?,
                    ),
                    Some(ControllerRelation::TargetOpponent) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::TargetOpponent, acc, ctx)?,
                    ),
                    Some(ControllerRelation::ThatPlayer) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::ThatPlayer, acc, ctx)?,
                    ),
                    Some(ControllerRelation::ActivePlayer) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::ActivePlayer, acc, ctx)?,
                    ),
                    Some(ControllerRelation::DefendingPlayer) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::DefendingPlayer, acc, ctx)?,
                    ),
                    Some(ControllerRelation::EnchantedPlayer) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::EnchantedPlayer, acc, ctx)?,
                    ),
                    Some(ControllerRelation::ItsController) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::ItsController, acc, ctx)?,
                    ),
                    Some(_) => {
                        return Err(LoweringError::Unsupported(
                            "v2:temp-static-cost-modifier-controller",
                        ));
                    }
                };
                let amount = match scale {
                    None => EngineValueExpr::Literal(RulesInteger::from(i64::from(n))),
                    Some(scale_expr) => {
                        let ve = lower_cost_scale_value_expr(scale_expr, ctx)?;
                        if n > 1 {
                            EngineValueExpr::Scale {
                                expr: Box::new(ve),
                                factor: RulesInteger::from(i64::from(n)),
                            }
                        } else {
                            ve
                        }
                    }
                };
                let mut stripped = subject.clone();
                stripped.controller = None;
                let ef = lower_object_filter(&stripped, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::SpellCostModifier {
                            players,
                            filter: ef,
                            amount: Box::new(amount),
                            increase: !*less,
                            next_only: false,
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            // Variable `{X}` temporary spell cost modifier (Rowan, Will, Commander Liara Portyr).
            if matches!(delta.symbols.as_slice(), [v2::ManaSymbol::VariableX])
                && scale.is_none()
                && static_cond.is_none()
                && let Ok(x_amount) = lower_value_expr(&v2::ValueExpr::Var(v2::VarName::X), ctx)
            {
                let players = match subject.controller {
                    None => AffectedPlayers::EachPlayer,
                    Some(ControllerRelation::You) => {
                        AffectedPlayers::One(ResolvingPlayer::Controller)
                    }
                    Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                        AffectedPlayers::EachOpponent
                    }
                    Some(ControllerRelation::TargetPlayer) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::TargetPlayer, acc, ctx)?,
                    ),
                    Some(ControllerRelation::TargetOpponent) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::TargetOpponent, acc, ctx)?,
                    ),
                    Some(ControllerRelation::ThatPlayer) => AffectedPlayers::One(
                        lower_resolving_player(v2::PlayerRef::ThatPlayer, acc, ctx)?,
                    ),
                    Some(_) => {
                        return Err(LoweringError::Unsupported(
                            "v2:temp-static-cost-modifier-controller",
                        ));
                    }
                };
                let mut stripped = subject.clone();
                stripped.controller = None;
                let ef = lower_object_filter(&stripped, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::SpellCostModifier {
                            players,
                            filter: ef,
                            amount: Box::new(x_amount),
                            increase: !*less,
                            next_only: false,
                        },
                        duration,
                    ),
                )));
                return Ok(());
            }
            if scale.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:temp-static-cost-modifier-mana",
                ));
            }
            let mana = lower_v2_fixed_mana_cost(delta)
                .map_err(|_| LoweringError::Unsupported("v2:temp-static-cost-modifier-mana"))?;
            if mana.total() == RulesInteger::from(0) {
                return Err(LoweringError::Unsupported(
                    "v2:temp-static-cost-modifier-mana",
                ));
            }
            let (any_player, opponents_only) = match subject.controller {
                None => (true, false),
                Some(ControllerRelation::You) => (false, false),
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => (false, true),
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:temp-static-cost-modifier-controller",
                    ));
                }
            };
            if *less && opponents_only {
                return Err(LoweringError::Unsupported(
                    "v2:temp-static-cost-modifier-controller",
                ));
            }
            let matching = lower_spell_filter(subject, ctx)?;
            let modifier = if *less {
                SpellCostModifier::DiscountMana {
                    any_player,
                    matching,
                    mana,
                    colored_only: false,
                    scale: None,
                }
            } else {
                SpellCostModifier::IncreaseMana {
                    any_player,
                    opponents_only,
                    matching,
                    mana,
                }
            };
            let ability = StaticContinuousAbility::CostModifier {
                id: ctx.alloc_static_id(),
                modifier,
            };
            let rule = match static_cond {
                Some(sc) => TemporaryRuleKind::conditional_temporary_static(sc, ability),
                None => TemporaryRuleKind::temporary_static(ability),
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(rule, duration),
            )));
            Ok(())
        }
        v2::StaticAbility::AdditionalLandPlayStatic { player, extra } => {
            if *extra == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:temp-static-zero-additional-land-plays",
                ));
            }
            let rp = lower_resolving_player(*player, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::AdditionalLandPlay {
                        player: rp,
                        count: *extra,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::ZoneCastPermission {
            player,
            filter,
            subject: None,
            zone,
            mode,
            condition: None,
        } => lower_temp_zone_cast_permission(
            *player,
            filter.as_ref(),
            zone.as_ref(),
            mode,
            duration,
            acc,
            ctx,
        ),
        v2::StaticAbility::AttackingDoesntTapCreatures { condition } => {
            let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
            let sel = PermanentSelector {
                controller: ControllerSelector::SourceController,
                required_types: BTreeSet::from([CardType::Creature]),
                ..PermanentSelector::default()
            };
            let ability = StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector: sel,
                parts: StaticParts(vec![StaticPart::Abilities(AbilityChange::grant_keywords(
                    [KeywordAbility::Vigilance],
                ))]),
            };
            let rule = match cond {
                Some(sc) => TemporaryRuleKind::conditional_temporary_static(sc, ability),
                None => TemporaryRuleKind::temporary_static(ability),
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(rule, duration),
            )));
            Ok(())
        }
        v2::StaticAbility::TapLandForManaColorOverride { filter, .. } => {
            let mut land_f = filter.clone();
            land_f.tapped = None;
            let sel = crate::v2_lowering::filter::lower_filter_to_permanent_selector(
                &land_f, false, ctx,
            )?;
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
                                target_object: false,
                                effect: spellwake_engine::characteristics::ManaReplacementEffect::OverrideChosenColor {
                                    colored_only: true,
                                },
                            },
                        ),
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::LookAtSubjectAnyTime {
            player: v2::PlayerRef::You,
            subject: v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f),
        } if f.flags.contains(v2::FilterFlags::FACE_DOWN) => {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::LookAtFaceDown {
                            players: PlayerRelation::Controller,
                        },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::RemoveAllAbilities {
            subject,
            except_mana,
        } => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let removal = if *except_mana {
                AbilityRemoval::NonMana
            } else {
                AbilityRemoval::All
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange::remove(
                        removal,
                    ))]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::SetBasePT {
            subject,
            power,
            toughness,
        } => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::SetPT(PowerToughness {
                        power: RulesInteger::from(i64::from(*power)),
                        toughness: RulesInteger::from(i64::from(*toughness)),
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::LevelStructure(v2::LevelMarker::ClassLevel(lvl)) if *lvl >= 2 => {
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::advance_class_level(*lvl),
            )));
            Ok(())
        }
        v2::StaticAbility::BindVariable {
            var: v2::VarName::X,
            expr,
            inner,
        } => {
            let rewritten = subst_var_x_in_static(inner, expr)
                .ok_or(LoweringError::Unsupported("v2:temp-static-unsupported"))?;
            lower_temporary_static(&rewritten, duration, acc, ctx)
        }
        v2::StaticAbility::SkipStep { player, step } => {
            let rel = lower_static_player_relation(*player)?;
            let engine_step = lower_step(*step)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::SkipStep {
                            player: rel,
                            step: engine_step,
                        },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::LegendRuleDoesntApply(opt_filter) => {
            let rule = match opt_filter {
                None => StaticModifierRule::IgnoreLegendRule,
                Some(f) => {
                    let sel = lower_filter_to_permanent_selector(f, false, ctx)?;
                    if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
                    }
                    StaticModifierRule::IgnoreLegendForSelector(Box::new(sel))
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::HandSize { player, rule } => {
            let static_ab = match rule {
                v2::HandSizeRule::Delta(delta) => {
                    if *delta == 0 {
                        return Err(LoweringError::Unsupported("v2:static-hand-size-zero-delta"));
                    }
                    let delta_i8 = i8::try_from(*delta).map_err(|_| {
                        LoweringError::Unsupported("v2:static-hand-size-delta-overflow")
                    })?;
                    let rel = lower_static_player_relation(*player)?;
                    StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::ModifyMaxHandSize {
                            player: rel,
                            delta: delta_i8,
                        },
                    }
                }
                v2::HandSizeRule::Set(val) => {
                    if *player == v2::PlayerRef::You
                        && let Some(n) = lower_value_const(val).and_then(|v| u8::try_from(v).ok())
                    {
                        StaticContinuousAbility::DrawRule {
                            id: ctx.alloc_static_id(),
                            rule: StaticDrawRule::MaxHandSize(n),
                        }
                    } else {
                        let affected = lower_static_hand_size_player(*player)?;
                        let expr = lower_value_expr(val, ctx)?;
                        StaticContinuousAbility::DrawRule {
                            id: ctx.alloc_static_id(),
                            rule: StaticDrawRule::MaxHandSizeExpr {
                                player: affected,
                                value: Box::new(expr),
                            },
                        }
                    }
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(static_ab),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::EntersWithCountersStatic {
            subject,
            kind,
            count,
            additional: _,
            condition: None,
        } if !matches!(subject, v2::SubjectRef::SelfObject) => {
            let ek = lower_counter_kind(kind)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:static-enters-counters-nonpermanent",
                ));
            }
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            let rule = build_others_enter_with_counters_rule(sel, ek, count, true, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::TriggerModifier {
            kind: v2::TriggerModifierKind::EntersDontTrigger,
            filter,
            permanent_filter,
            extra_count: _,
        } => {
            let entering = lower_filter_to_permanent_selector(filter, false, ctx)?;
            if !selector_allowed_in_temp_static(&entering, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            let source = match permanent_filter {
                Some(pf) => {
                    let sel = lower_filter_to_permanent_selector(pf, false, ctx)?;
                    if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
                    }
                    Some(Box::new(sel))
                }
                None => None,
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::SuppressEntersTriggers {
                            entering: Box::new(entering),
                            source,
                        },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::FilterRule { filter, kind } => match kind {
            v2::FilterStaticKind::DoubleDamage => {
                let (src_flt, src_ctrl) = lower_damage_source_filter(Some(filter), ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::DamageRule {
                            id: ctx.alloc_static_id(),
                            rule: StaticDamageRule::ModifyDamage {
                                source: src_flt,
                                source_controller: src_ctrl,
                                recipient: StaticDamageRecipient::Any,
                                kind: StaticDamageKind::Any,
                                op: StaticDamageOp::Multiply(2),
                            },
                        }),
                        duration,
                    ),
                )));
                Ok(())
            }
            v2::FilterStaticKind::AlsoAttacksIfAble => {
                let query = lower_subject_to_query(
                    &v2::SubjectRef::All(Box::new(filter.clone())),
                    acc,
                    ctx,
                )?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::resolved_parts(
                        query,
                        ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                            BlockingRestriction::MustAttackEachCombatIfAble,
                        )]),
                        duration,
                    ),
                )));
                Ok(())
            }
            v2::FilterStaticKind::ActivateAbilitiesAsHaste => {
                let sel = lower_subject_to_permanent_selector(
                    &v2::SubjectRef::All(Box::new(filter.clone())),
                    ctx,
                )?;
                if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                    return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
                }
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::ActivateAbilitiesAsThoughHaste(Box::new(sel)),
                        }),
                        duration,
                    ),
                )));
                Ok(())
            }
            v2::FilterStaticKind::SpendManaAsAnyColor
            | v2::FilterStaticKind::SpendManaAsAnyType
            | v2::FilterStaticKind::SpendManaAsAnyColorForAbilities
            | v2::FilterStaticKind::SpendManaAsAnyTypeForAbilities => {
                try_lower_temporary_static_via_continuous(ability, duration, acc, ctx)
            }
            v2::FilterStaticKind::AttachmentRestriction => {
                Err(LoweringError::Unsupported("v2:temp-static-unsupported"))
            }
        },
        v2::StaticAbility::VisibilityRule { player, kind } => {
            let permission = build_visibility_permission(*player, *kind)?;
            if ctx.is_spell_body
                && matches!(permission, CastPermissionRule::LookAtSourceExiledCards)
            {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::BaseStatSingle {
            subject,
            stat,
            value,
        } => {
            let expr = Box::new(EngineValueExpr::Literal(RulesInteger::from(i64::from(
                *value,
            ))));
            let part = match stat {
                StatKind::Power => ResolvedPartSpec::SetPower(expr),
                StatKind::Toughness => ResolvedPartSpec::SetToughness(expr),
                StatKind::ManaValue | StatKind::Loyalty => {
                    return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
                }
            };
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(vec![part]), duration),
            )));
            Ok(())
        }
        v2::StaticAbility::SetNameStatic { subject, name } => {
            let english = EnglishCardName::new(name.clone())
                .map_err(|_| LoweringError::Unsupported("v2:static-set-name-invalid"))?;
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Names(NameOperation::Set(
                        ObjectNames::single(english),
                    ))]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::SubjectNoLongerSnow(subject) => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Remove(BTreeSet::from([Supertype::Snow])),
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Keep,
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::ActivateLoyaltyTwiceEachTurn(subj) => {
            let all_controlled_planeswalkers = match subj {
                None => true,
                Some(
                    v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
                ) => is_plain_typed_permanent_filter(
                    f,
                    AstCardTypeMask::PLANESWALKER,
                    Some(ControllerRelation::You),
                    None,
                ),
                Some(_) => false,
            };
            if !all_controlled_planeswalkers {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::TwiceLoyaltyPerTurn { self_only: false },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::ZoneCastPermissionExt {
            player,
            filter,
            zones,
            mode,
            spend_as_any_color,
            mana_source_filter: None,
            on_cast_rider,
            condition: None,
        } if on_cast_rider
            .as_deref()
            .is_none_or(<[v2::Effect]>::is_empty) =>
        {
            match lower_temp_zone_cast_permission_ext(
                *player,
                filter.as_ref(),
                zones,
                mode,
                *spend_as_any_color,
                duration.clone(),
                acc,
                ctx,
            ) {
                Ok(()) => Ok(()),
                Err(LoweringError::Unsupported("v2:temp-static-unsupported")) => {
                    try_lower_temporary_static_via_continuous(ability, duration, acc, ctx)
                }
                Err(err) => Err(err),
            }
        }
        v2::StaticAbility::HasAbilitiesOf {
            subject,
            source,
            scope,
            exclude_loyalty,
        } => {
            use spellwake_engine::characteristics::InheritAbilityScope;
            let inherit_scope = if *exclude_loyalty {
                match scope {
                    v2::AbilityCopyScope::ActivatedOnly => {
                        InheritAbilityScope::ActivatedExceptLoyalty
                    }
                    _ => return Err(LoweringError::Unsupported("v2:temp-static-unsupported")),
                }
            } else {
                match scope {
                    v2::AbilityCopyScope::ActivatedOnly => InheritAbilityScope::Activated,
                    v2::AbilityCopyScope::LoyaltyOnly => InheritAbilityScope::LoyaltyOnly,
                    v2::AbilityCopyScope::ActivatedAndTriggered | v2::AbilityCopyScope::All => {
                        InheritAbilityScope::ActivatedAndTriggered
                    }
                    _ => return Err(LoweringError::Unsupported("v2:temp-static-unsupported")),
                }
            };
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let donor = lower_subject_to_query(source, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::InheritAbilitiesFrom {
                        donor: Box::new(donor),
                        scope: inherit_scope,
                    }]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::CantUntapMoreThan {
            player,
            max,
            filter,
            condition: None,
        } => {
            let rel = lower_static_player_relation(*player)?;
            let obj_filter = match filter {
                None => ObjectFilter::any(),
                Some(f) => {
                    if !f.zones.is_empty() {
                        return Err(LoweringError::Unsupported("v2:static-cant-untap-more-than"));
                    }
                    lower_object_filter(f, ctx)?
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::UntapRule {
                        id: ctx.alloc_static_id(),
                        rule: StaticUntapRule::UntapCap {
                            player: rel,
                            max: *max,
                            filter: Box::new(obj_filter),
                        },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::DontLoseForZeroLife) => {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::ControllerCantLoseForZeroLife,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::CostReductionRule) => {
            Err(LoweringError::Unsupported("v2:static-cost-reduction-rule"))
        }
        other => try_lower_temporary_static_via_continuous(other, duration, acc, ctx),
    }
}

fn temporary_static_allowed_in_context(
    ability: &StaticContinuousAbility,
    is_spell_body: bool,
) -> bool {
    let has_source = !is_spell_body;
    match ability {
        StaticContinuousAbility::DamageRule { rule, .. } => match rule {
            StaticDamageRule::PreventNoncombat
            | StaticDamageRule::PreventHalfIncoming
            | StaticDamageRule::DoubleToOpponents
            | StaticDamageRule::ReplaceSubtypeCombatWithMill(_)
            | StaticDamageRule::LethalUsesPower
            | StaticDamageRule::DamageNotRemovedDuringCleanup
            | StaticDamageRule::LethalRequiresSingleSource
            | StaticDamageRule::DamagedCreaturesCannotBeRegenerated
            | StaticDamageRule::DamageToFilterCantBePreventedOrRedirected(_)
            | StaticDamageRule::DamageCannotBePrevented
            | StaticDamageRule::MinimumLifeTotal { .. } => true,
            StaticDamageRule::ModifyDamage { recipient, .. }
            | StaticDamageRule::ConditionalModifyDamage { recipient, .. } => {
                has_source
                    || !matches!(
                        recipient,
                        StaticDamageRecipient::SelfObject | StaticDamageRecipient::AttachedHost
                    )
            }
            StaticDamageRule::RedirectDamage { from, to, .. } => {
                has_source
                    || (!matches!(
                        from,
                        StaticDamageRecipient::SelfObject | StaticDamageRecipient::AttachedHost
                    ) && !matches!(
                        to,
                        spellwake_engine::characteristics::DamageRedirectTarget::AbilitySource
                            | spellwake_engine::characteristics::DamageRedirectTarget::AttachedHost
                    ))
            }
            _ => false,
        },
        StaticContinuousAbility::DrawRule { rule, .. } => {
            !matches!(rule, StaticDrawRule::EmptyDrawPutCounters { .. })
        }
        StaticContinuousAbility::UntapRule { rule, .. } => match rule {
            StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(selector) => {
                selector_allowed_in_temp_static(selector, is_spell_body)
            }
            StaticUntapRule::UntapCap { .. } | StaticUntapRule::PermanentsCannotPhaseIn => true,
            _ => false,
        },
        StaticContinuousAbility::Restriction { rule, .. } => !matches!(
            rule,
            StaticRestriction::EnchantedPlayerCastLimit
                | StaticRestriction::FlashSacrificeAtCleanup
        ),
        StaticContinuousAbility::Modifier { rule, .. } => matches!(
            rule,
            StaticModifierRule::DoubleCreatedTokens
                | StaticModifierRule::DoublePlacedCounters
                | StaticModifierRule::OthersEnterWithCounters { .. }
                | StaticModifierRule::OthersEnterWithCountersExpr { .. }
                | StaticModifierRule::ModifyCounters { .. }
                | StaticModifierRule::ModifyTokens { .. }
                | StaticModifierRule::ModifyTokenSubtype { .. }
                | StaticModifierRule::ModifyTokensFiltered { .. }
                | StaticModifierRule::StealCreatedTokens { .. }
                | StaticModifierRule::CrewAndSaddlePowerBonus { .. }
                | StaticModifierRule::ModifyMaxHandSize { .. }
                | StaticModifierRule::ConvertUnspentMana { .. }
                | StaticModifierRule::BonusTokenOnCreate { .. }
                | StaticModifierRule::HalveOpponentCounters
                | StaticModifierRule::ModifyLifeGain { .. }
                | StaticModifierRule::ConditionalModifyLifeGain { .. }
                | StaticModifierRule::IgnoreLegendRule
                | StaticModifierRule::IgnoreLegendForSelector(_)
                | StaticModifierRule::AttachmentRestriction(_)
                | StaticModifierRule::RetainMana { .. }
                | StaticModifierRule::TwiceLoyaltyPerTurn { .. }
                | StaticModifierRule::AdditionalCreatureDeathTrigger
                | StaticModifierRule::SpendManaAsAnyColor { .. }
                | StaticModifierRule::OtherPermanentsEntryTap { .. }
        ),
        StaticContinuousAbility::CostModifier { modifier, .. } => matches!(
            modifier,
            SpellCostModifier::Discount {
                amount: SpellDiscount::Fixed(_)
                    | SpellDiscount::PerExperienceCounter(_)
                    | SpellDiscount::ControlledCreaturesWithPlusOneCounters
                    | SpellDiscount::Dynamic(_),
                ..
            } | SpellCostModifier::IncreaseExceptType { .. }
                | SpellCostModifier::Increase { .. }
                | SpellCostModifier::IncreaseMana { .. }
                | SpellCostModifier::DiscountMana { .. }
                | SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { .. }
                | SpellCostModifier::FreeSubtypeCreatureSpells(_)
                | SpellCostModifier::FreeColorlessHandSpellOnce
                | SpellCostModifier::PayLifeForEnchantmentOwnTurnOnce
                | SpellCostModifier::NonartifactSpellsHaveImprovise
                | SpellCostModifier::FirstSpellRule { .. }
                | SpellCostModifier::AlternativeForMatching { .. }
        ),
        StaticContinuousAbility::CastPermission { permission, .. } => !matches!(
            permission,
            CastPermissionRule::PlayLibraryTop(
                spellwake_engine::characteristics::LibraryTopPermission::CreatureOfSourceEntryType
            )
        ),
        StaticContinuousAbility::Battlefield { selector, .. } => {
            selector_allowed_in_temp_static(selector, is_spell_body)
        }
        StaticContinuousAbility::EventReplacement { .. }
        | StaticContinuousAbility::ManaReplacement { .. }
        | StaticContinuousAbility::ZoneEntryProhibition { .. }
        | StaticContinuousAbility::PlayerKeywordGrant { .. }
        | StaticContinuousAbility::IgnoreOpponentsPlayerHexproof { .. }
        | StaticContinuousAbility::ManaSpendConversion { .. }
        | StaticContinuousAbility::IgnorableStatic { .. }
        | StaticContinuousAbility::AsBecomesAttachedChoice { .. }
        | StaticContinuousAbility::AdditionalVotes { .. }
        | StaticContinuousAbility::MustTargetFilter { .. }
        | StaticContinuousAbility::OpponentEffectProhibition { .. }
        | StaticContinuousAbility::CountersRemainOnZoneChange { .. }
        | StaticContinuousAbility::CostSacrificeRestriction { .. }
        | StaticContinuousAbility::CastTargetRestriction { .. } => true,
        StaticContinuousAbility::ControlChangeProhibition { selector, .. }
        | StaticContinuousAbility::CombatTargetRule { selector, .. }
        | StaticContinuousAbility::FlexibleCombatDamage { selector, .. } => {
            selector_allowed_in_temp_static(selector, is_spell_body)
        }
        StaticContinuousAbility::CharacteristicDefining { .. }
        | StaticContinuousAbility::CommandZoneActive { .. }
        | StaticContinuousAbility::Companion { .. }
        | StaticContinuousAbility::DeckMaxCopies { .. }
        | StaticContinuousAbility::AlternativePowerCost { .. }
        | StaticContinuousAbility::PayLifeAsManaAbility { .. }
        | StaticContinuousAbility::GraveyardCountAsNamed { .. } => false,
    }
}

fn try_lower_temporary_static_via_continuous(
    st: &v2::StaticAbility,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let mut scratch = Program::artifact(None, Vec::new());
    if lower_static_into_program(st, &mut scratch, ctx).is_err() {
        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
    }
    let mut conds = std::mem::take(&mut scratch.static_conditions);
    let emitted: Vec<_> = scratch
        .continuous
        .take()
        .into_iter()
        .chain(std::mem::take(
            &mut scratch.additional_battlefield_abilities,
        ))
        .collect();
    if emitted.is_empty() || scratch != Program::artifact(None, Vec::new()) {
        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
    }
    for ab in &emitted {
        if !temporary_static_allowed_in_context(ab, ctx.is_spell_body)
            || ab.validate(ctx.vocab).is_err()
        {
            return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
        }
        if let Some(cond) = conds.get(&ab.id())
            && ((ctx.is_spell_body && cond.uses_source())
                || matches!(ab, StaticContinuousAbility::Battlefield { .. }))
        {
            return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
        }
    }
    for ab in emitted {
        let condition = conds.remove(&ab.id()).map(Box::new);
        let rule = TemporaryRuleKind::TemporaryStatic {
            ability: Box::new(ab),
            condition,
            one_shot: false,
            players: None,
        };
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::temporary_rule(rule, duration.clone()),
        )));
    }
    if !conds.is_empty() {
        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
    }
    Ok(())
}

/// Insert a [`StaticContinuousAbility`] into `program.continuous` or
/// `program.additional_battlefield_abilities`, registering any optional
/// [`spellwake_engine::toolbox::ConditionExpr`] under its `StaticAbilityId`.
pub(super) fn push_static_ability(
    program: &mut Program,
    ability: StaticContinuousAbility,
    condition: Option<spellwake_engine::toolbox::ConditionExpr>,
) -> LowerResult<()> {
    if !matches!(program.kind, ProgramKind::Permanent(_)) {
        // Non-permanents may only carry statics that do not require a permanent body
        // (such as CharacteristicDefining or specific cast-time rules).
        let allowed_on_spell = matches!(
            &ability,
            StaticContinuousAbility::CharacteristicDefining { .. }
                | StaticContinuousAbility::CommandZoneActive { .. }
                | StaticContinuousAbility::Companion { .. }
                | StaticContinuousAbility::CostModifier {
                    modifier: SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { .. }
                        | SpellCostModifier::HighManaValueProtected { .. }
                        | SpellCostModifier::AdditionalExtraCost {
                            self_only: true,
                            is_activation: false,
                            ..
                        },
                    ..
                }
                | StaticContinuousAbility::CastPermission {
                    permission: CastPermissionRule::GraveyardCreatureCast
                        | CastPermissionRule::GraveyardSelfConditional { .. }
                        | CastPermissionRule::ExileSelfConditional { .. }
                        | CastPermissionRule::ColorlessHandSpellsHaveCascade { .. }
                        | CastPermissionRule::GrantSpellCascade { .. }
                        | CastPermissionRule::ControllerSpellsCannotBeCountered(_)
                        | CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(_)
                        | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(_),
                    ..
                }
        );
        if !allowed_on_spell {
            return Err(LoweringError::Unsupported("v2:static-requires-permanent"));
        }
    }

    let id = ability.id();
    if program.continuous.is_none() {
        program.continuous = Some(ability);
    } else if ability.allowed_as_additional() {
        program.additional_battlefield_abilities.push(ability);
    } else if program
        .continuous
        .as_ref()
        .is_some_and(StaticContinuousAbility::allowed_as_additional)
    {
        if let Some(prev) = program.continuous.take() {
            program.additional_battlefield_abilities.push(prev);
        }
        program.continuous = Some(ability);
    } else {
        return Err(LoweringError::Unsupported(
            "v2:static-multiple-primary-abilities",
        ));
    }

    if let Some(cond) = condition {
        program.static_conditions.insert(id, cond);
    }
    Ok(())
}

/// Convert a `v2::SubjectRef` in static-ability subject position into a battlefield-only
/// [`PermanentSelector`].
pub(super) fn lower_subject_to_permanent_selector(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    lower_subject_to_permanent_selector_with_zone(subject, false, ctx)
}

/// Convert a `v2::SubjectRef` in static-ability subject position into a [`PermanentSelector`],
/// allowing non-battlefield zone scopes for effects that the engine evaluates and enforces
/// outside the battlefield.
fn lower_subject_to_zoned_permanent_selector(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    lower_subject_to_permanent_selector_with_zone(subject, true, ctx)
}

fn is_controller_aura_filter(subj: &v2::SubjectRef) -> bool {
    let (v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)) = subj else {
        return false;
    };
    let types_ok = (f.all_types.is_empty() || f.all_types == AstCardTypeMask::ENCHANTMENT)
        && (f.any_types.is_empty() || f.any_types == AstCardTypeMask::ENCHANTMENT);
    let aura_subtype = f.subtypes.len() == 1 && f.subtypes[0].eq_ignore_ascii_case("Aura");
    types_ok
        && aura_subtype
        && f.controller == Some(ControllerRelation::You)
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
        && !f.any_spell
        && !f.is_ability
}

fn apply_ext_selector_predicates(
    sel: &mut PermanentSelector,
    chosen_name: bool,
    enchanted_by_controller_aura: bool,
    attacking_chosen_player: bool,
    controller_chose_entry_option: Option<u8>,
) -> LowerResult<()> {
    if chosen_name {
        if sel.name != NameFilter::Any && sel.name != NameFilter::MatchesSourceChosenName {
            return Err(LoweringError::Unsupported(
                "v2:selector:unsupported-predicate",
            ));
        }
        sel.name = NameFilter::MatchesSourceChosenName;
    }
    if enchanted_by_controller_aura {
        if sel.forbids_enchanted {
            return Err(LoweringError::Unsupported(
                "v2:selector:unsupported-predicate",
            ));
        }
        sel.enchanted_by_controller_aura = true;
    }
    if attacking_chosen_player {
        sel.combat_role = Some(CombatSelector::AttackingChosenPlayer);
    }
    if let Some(opt_idx) = controller_chose_entry_option {
        sel.controller_chose_entry_option = Some(opt_idx);
    }
    Ok(())
}

fn lower_filter_subject_to_permanent_selector_ext(
    subject: &v2::SubjectRef,
    allow_non_battlefield: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    let (v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) | v2::SubjectRef::Group(flt)) =
        subject
    else {
        return if allow_non_battlefield {
            lower_zoned_permanent_selector(subject, ctx)
        } else {
            lower_permanent_selector(subject, ctx)
        };
    };

    let mut cleaned = (**flt).clone();
    let mut chosen_name = false;
    let mut enchanted_by_controller_aura = false;
    let mut attacking_chosen_player = false;
    let mut controller_chose_entry_option: Option<u8> = None;
    let mut remaining_preds = Vec::with_capacity(cleaned.predicates.len());
    let has_enchanted_flag = cleaned.flags.contains(v2::FilterFlags::ENCHANTED);
    let is_attacking = cleaned.combat == Some(CombatState::Attacking);

    for pred in cleaned.predicates.drain(..) {
        match pred {
            v2::FilterPredicate::OfChosenName => {
                chosen_name = true;
            }
            v2::FilterPredicate::AttachedTo(ref inner)
                if has_enchanted_flag && is_controller_aura_filter(inner) =>
            {
                enchanted_by_controller_aura = true;
            }
            v2::FilterPredicate::TargetsSubject(ref subj)
                if is_attacking
                    && matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Player(v2::PlayerRef::ChosenPlayer)
                    ) =>
            {
                attacking_chosen_player = true;
            }
            v2::FilterPredicate::AttackedPlayerThisTurn(v2::PlayerRef::ChosenPlayer)
                if is_attacking =>
            {
                attacking_chosen_player = true;
            }
            v2::FilterPredicate::ControlledByPlayerMatching(ref cond)
                if let v2::ConditionExpr::SubjectMatches {
                    subject: s,
                    filter: f,
                } = cond.as_ref()
                    && matches!(
                        s.as_ref(),
                        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                    )
                    && let [v2::FilterPredicate::PlayerChoseOption(label)] =
                        f.predicates.as_slice()
                    && let Some(pos) = ctx
                        .entry_choice_labels
                        .iter()
                        .position(|l| l.eq_ignore_ascii_case(label))
                    && let Ok(idx) = u8::try_from(pos) =>
            {
                controller_chose_entry_option = Some(idx);
            }
            other => remaining_preds.push(other),
        }
    }
    cleaned.predicates = remaining_preds;

    let cleaned_subj = rebuild_group_subject(subject, cleaned.clone());
    let direct = if allow_non_battlefield {
        lower_zoned_permanent_selector(&cleaned_subj, ctx)
    } else {
        lower_permanent_selector(&cleaned_subj, ctx)
    };
    match direct {
        Ok(mut sel) => {
            apply_ext_selector_predicates(
                &mut sel,
                chosen_name,
                enchanted_by_controller_aura,
                attacking_chosen_player,
                controller_chose_entry_option,
            )?;
            Ok(sel)
        }
        Err(LoweringError::Unsupported("v2:selector:unsupported-predicate")) => {
            let Some((outer, branches)) = extract_single_any_of(&cleaned) else {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            };
            let outer_subj = rebuild_group_subject(subject, outer);
            let mut sel = lower_filter_subject_to_permanent_selector_ext(
                &outer_subj,
                allow_non_battlefield,
                ctx,
            )?;
            if !sel.any_of.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:selector:unsupported-predicate",
                ));
            }
            let mut branch_sels = Vec::with_capacity(branches.len());
            for branch in branches {
                let branch_subj = rebuild_group_subject(subject, branch);
                branch_sels.push(lower_filter_subject_to_permanent_selector_ext(
                    &branch_subj,
                    allow_non_battlefield,
                    ctx,
                )?);
            }
            apply_ext_selector_predicates(
                &mut sel,
                chosen_name,
                enchanted_by_controller_aura,
                attacking_chosen_player,
                controller_chose_entry_option,
            )?;
            sel.any_of = branch_sels;
            Ok(sel)
        }
        Err(err) => Err(err),
    }
}

fn lower_subject_to_permanent_selector_with_zone(
    subject: &v2::SubjectRef,
    allow_non_battlefield: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    match subject {
        v2::SubjectRef::SelfObject => Ok(PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..PermanentSelector::default()
        }),
        v2::SubjectRef::Anaphora(anaphora) => match anaphora {
            v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EquippedCreature => {
                Ok(PermanentSelector {
                    attached_to_source: true,
                    required_types: BTreeSet::from([spellwake_engine::program::CardType::Creature]),
                    ..PermanentSelector::default()
                })
            }
            v2::AnaphoraRef::EnchantedPermanent => Ok(PermanentSelector {
                attached_to_source: true,
                ..PermanentSelector::default()
            }),
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCreature
                if ctx.attached_host_antecedent =>
            {
                Ok(PermanentSelector {
                    attached_to_source: true,
                    ..PermanentSelector::default()
                })
            }
            _ => lower_permanent_selector(subject, ctx),
        },
        v2::SubjectRef::BothPairedCreatures => Ok(PermanentSelector {
            controller: ControllerSelector::SourcePair,
            ..PermanentSelector::default()
        }),
        v2::SubjectRef::All(_) | v2::SubjectRef::Each(_) | v2::SubjectRef::Group(_) => {
            lower_filter_subject_to_permanent_selector_ext(subject, allow_non_battlefield, ctx)
        }
        _ => Err(LoweringError::Unsupported("v2:static-subject-selector")),
    }
}

fn strip_per_permanent_type_predicate(filter: &v2::ObjectFilter) -> Option<v2::ObjectFilter> {
    let idx = filter.predicates.iter().position(|pred| {
        matches!(
            pred,
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::PermanentType,
                reference,
                negated: true,
            } if matches!(reference.as_ref(), v2::SubjectRef::Each(_))
        )
    })?;
    let mut cleaned = filter.clone();
    cleaned.predicates.remove(idx);
    Some(cleaned)
}

fn static_contains_keyword_cost_formula(st: &v2::StaticAbility) -> bool {
    match st {
        v2::StaticAbility::KeywordCostFormula { .. } => true,
        v2::StaticAbility::Compound(parts) => {
            parts.iter().any(static_contains_keyword_cost_formula)
        }
        _ => false,
    }
}

fn extract_escape_exile_count(costs: &[v2::Cost]) -> Option<u8> {
    let [
        v2::Cost::Exile {
            count: v2::ValueExpr::Const(n),
            filter,
            from,
        },
    ] = costs
    else {
        return None;
    };
    if *n <= 0 || filter.flags != v2::FilterFlags::EXCLUDE_SELF {
        return None;
    }
    if filter.any_spell
        || filter.is_ability
        || !filter.all_types.is_empty()
        || !filter.any_types.is_empty()
        || !filter.forbidden_types.is_empty()
        || !filter.required_supertypes.is_empty()
        || !filter.forbidden_supertypes.is_empty()
        || !filter.subtypes.is_empty()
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
        || !filter.predicates.is_empty()
        || from.len() > 1
        || filter.zones.len() > 1
    {
        return None;
    }
    let zr = from.first().or_else(|| filter.zones.first())?;
    if zr.zone != v2::ZoneKind::Graveyard
        || !matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
    {
        return None;
    }
    u8::try_from(*n).ok()
}

fn strip_forbidden_foretell_from_subject(subject: &v2::SubjectRef) -> v2::SubjectRef {
    match subject {
        v2::SubjectRef::All(f) => {
            let mut cloned = (**f).clone();
            cloned
                .forbidden_keywords
                .retain(|kw| *kw != v2::KeywordKind::Foretell);
            v2::SubjectRef::All(Box::new(cloned))
        }
        v2::SubjectRef::Each(f) => {
            let mut cloned = (**f).clone();
            cloned
                .forbidden_keywords
                .retain(|kw| *kw != v2::KeywordKind::Foretell);
            v2::SubjectRef::Each(Box::new(cloned))
        }
        v2::SubjectRef::Group(f) => {
            let mut cloned = (**f).clone();
            cloned
                .forbidden_keywords
                .retain(|kw| *kw != v2::KeywordKind::Foretell);
            v2::SubjectRef::Group(Box::new(cloned))
        }
        v2::SubjectRef::Compound(parts) => v2::SubjectRef::Compound(
            parts
                .iter()
                .map(strip_forbidden_foretell_from_subject)
                .collect(),
        ),
        other => other.clone(),
    }
}

fn lower_zoned_subject_selectors(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Vec<PermanentSelector>> {
    if let v2::SubjectRef::Compound(parts) = subject
        && let Some(expanded) = normalize_compound_static_subjects(parts)
    {
        let mut selectors = Vec::with_capacity(expanded.len());
        for part in &expanded {
            selectors.push(lower_subject_to_zoned_permanent_selector(part, ctx)?);
        }
        return Ok(selectors);
    }
    Ok(vec![lower_subject_to_zoned_permanent_selector(
        subject, ctx,
    )?])
}

fn is_foretell_formula_cost_modifier(st: &v2::StaticAbility) -> Option<&v2::ManaCost> {
    if let v2::StaticAbility::CostModifier {
        subject,
        self_spell: false,
        delta,
        less: true,
        scale: None,
        min_mana: None,
        condition: None,
    } = st
        && subject.any_spell
        && subject.required_keywords.as_slice() == [v2::KeywordKind::Foretell]
    {
        Some(delta)
    } else {
        None
    }
}

pub(super) fn try_lower_keyword_cost_formula_slice(
    slice: &[v2::StaticAbility],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let [
        v2::StaticAbility::GrantKeywords {
            subject,
            keywords,
            condition,
        },
        rest @ ..,
    ] = slice
    else {
        return Ok(None);
    };
    let [kw] = keywords.as_slice() else {
        return Ok(None);
    };
    if kw.kind == v2::KeywordKind::Sneak
        && let Some(v2::KeywordParam::Cost(costs)) = &kw.param
        && let [v2::Cost::Mana(mc)] = costs.as_slice()
        && let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) = subject
        && matches!(
            f.zones.as_slice(),
            [v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            }]
        )
    {
        let mut cleaned = (**f).clone();
        cleaned.zones.clear();
        cleaned.any_card = false;
        let ef = lower_object_filter(&cleaned, ctx)?;
        let mana = super::cost::lower_v2_fixed_mana_cost(mc)?;
        let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
        push_static_ability(
            program,
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::ZoneCastExt(Box::new(ZoneCastPermissionSpec {
                    zones: vec![spellwake_engine::characteristics::CastPermissionZone::Graveyard],
                    filter: Box::new(ef),
                    alt_cost: spellwake_engine::characteristics::CastPermissionAltCost::Sneak(mana),
                    ..ZoneCastPermissionSpec::default()
                })),
            },
            cond,
        )?;
        let consumed = if matches!(
            rest.first(),
            Some(v2::StaticAbility::ZoneCastPermission {
                player: v2::PlayerRef::You,
                zone: Some(v2::ZoneRef {
                    zone: v2::ZoneKind::Graveyard,
                    owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
                }),
                ..
            })
        ) {
            2
        } else {
            1
        };
        return Ok(Some(consumed));
    }
    if kw.param.is_some() {
        return Ok(None);
    }

    match kw.kind {
        v2::KeywordKind::Escape => {
            let [
                v2::StaticAbility::KeywordCostFormula {
                    keyword: v2::KeywordKind::Escape,
                    extra_cost: Some(costs),
                },
                ..,
            ] = rest
            else {
                return Ok(None);
            };
            let Some(exile) = extract_escape_exile_count(costs) else {
                return Ok(None);
            };
            let selectors = lower_zoned_subject_selectors(subject, ctx)?;
            if !selectors
                .iter()
                .all(|s| matches!(s.zone_scope, SelectorZoneScope::Graveyard(_)))
            {
                return Err(LoweringError::Unsupported(
                    "v2:selector:non-battlefield-zone",
                ));
            }
            let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
            for selector in selectors {
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector,
                        parts: StaticParts(vec![StaticPart::Abilities(
                            AbilityChange::grant_keywords([
                                KeywordAbility::EscapeEqualToManaCost { exile },
                            ]),
                        )]),
                    },
                    cond.clone(),
                )?;
            }
            Ok(Some(2))
        }
        v2::KeywordKind::Foretell => {
            let (generic_discount, consumed) = match rest {
                [v2::StaticAbility::Compound(inner), ..]
                    if inner.len() == 2
                        && matches!(
                            inner[0],
                            v2::StaticAbility::KeywordCostFormula {
                                extra_cost: _,
                                keyword: v2::KeywordKind::Foretell,
                            }
                        )
                        && is_foretell_formula_cost_modifier(&inner[1]).is_some() =>
                {
                    let Some(delta) = is_foretell_formula_cost_modifier(&inner[1]) else {
                        return Ok(None);
                    };
                    let discount =
                        lower_pure_generic_mana_u8(delta, "v2:static-foretell-discount")?;
                    (discount, 2usize)
                }
                [
                    v2::StaticAbility::KeywordCostFormula {
                        keyword: v2::KeywordKind::Foretell,
                        extra_cost: None,
                    },
                    second,
                    ..,
                ] if is_foretell_formula_cost_modifier(second).is_some() => {
                    let Some(delta) = is_foretell_formula_cost_modifier(second) else {
                        return Ok(None);
                    };
                    let discount =
                        lower_pure_generic_mana_u8(delta, "v2:static-foretell-discount")?;
                    (discount, 3usize)
                }
                [
                    v2::StaticAbility::KeywordCostFormula {
                        keyword: v2::KeywordKind::Foretell,
                        extra_cost: None,
                    },
                    ..,
                ] => (0u8, 2usize),
                _ => return Ok(None),
            };
            // The engine's `plot.rs` and `casting.rs` always prefer printed `ExileAction::Foretell`
            // over `ForetellReduced`, so stripping `without foretell` here preserves exact rules
            // semantics for cards like Dream Devourer.
            let adjusted = strip_forbidden_foretell_from_subject(subject);
            let selectors = lower_zoned_subject_selectors(&adjusted, ctx)?;
            if !selectors
                .iter()
                .all(|s| matches!(s.zone_scope, SelectorZoneScope::Hand(_)))
            {
                return Err(LoweringError::Unsupported(
                    "v2:selector:non-battlefield-zone",
                ));
            }
            let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
            for selector in selectors {
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector,
                        parts: StaticParts(vec![StaticPart::Abilities(
                            AbilityChange::grant_keywords([KeywordAbility::ForetellReduced {
                                generic_discount,
                            }]),
                        )]),
                    },
                    cond.clone(),
                )?;
            }
            Ok(Some(consumed))
        }
        v2::KeywordKind::Flashback => {
            let [
                v2::StaticAbility::KeywordCostFormula {
                    keyword: v2::KeywordKind::Flashback,
                    extra_cost: None,
                },
                ..,
            ] = rest
            else {
                return Ok(None);
            };
            let selectors = lower_zoned_subject_selectors(subject, ctx)?;
            if !selectors
                .iter()
                .all(|s| matches!(s.zone_scope, SelectorZoneScope::Graveyard(_)))
            {
                return Err(LoweringError::Unsupported(
                    "v2:selector:non-battlefield-zone",
                ));
            }
            let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
            for selector in selectors {
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector,
                        parts: StaticParts(vec![StaticPart::Abilities(
                            AbilityChange::grant_keywords([
                                KeywordAbility::FlashbackEqualToManaCost,
                            ]),
                        )]),
                    },
                    cond.clone(),
                )?;
            }
            Ok(Some(2))
        }
        _ => Ok(None),
    }
}

fn lower_opt_static_cond(
    cond: Option<&v2::ConditionExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<spellwake_engine::toolbox::ConditionExpr>> {
    match cond {
        None => Ok(None),
        Some(c) => Ok(Some(lower_static_source_condition(c, ctx)?)),
    }
}

fn program_has_entry_chosen_player(program: &Program) -> bool {
    matches!(
        &program.kind,
        ProgramKind::Permanent(perm)
            if matches!(
                perm.entry_tap,
                Some(EntryTap::ChooseOpponent | EntryTap::ChoosePlayer)
            ) || perm.as_enters_body.as_ref().is_some_and(|body| {
                body.body.instructions.iter().any(|ins| {
                    matches!(
                        ins,
                        spellwake_engine::program::Instruction::PromptChoice(spec)
                            if matches!(
                                spec.domain,
                                spellwake_engine::toolbox::PromptDomain::Players { .. }
                            )
                    )
                })
            })
    )
}

fn rewrite_chosen_player_controller_in_v2_expr(expr: &v2::ValueExpr) -> v2::ValueExpr {
    match expr {
        v2::ValueExpr::Count(f) => {
            let mut cloned = (**f).clone();
            if cloned.controller == Some(ControllerRelation::ChosenPlayer) {
                cloned.controller = Some(ControllerRelation::ThatPlayer);
            }
            v2::ValueExpr::Count(Box::new(cloned))
        }
        v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
            Box::new(rewrite_chosen_player_controller_in_v2_expr(a)),
            Box::new(rewrite_chosen_player_controller_in_v2_expr(b)),
        ),
        v2::ValueExpr::Sub(a, b) => v2::ValueExpr::Sub(
            Box::new(rewrite_chosen_player_controller_in_v2_expr(a)),
            Box::new(rewrite_chosen_player_controller_in_v2_expr(b)),
        ),
        v2::ValueExpr::Mul(a, b) => v2::ValueExpr::Mul(
            Box::new(rewrite_chosen_player_controller_in_v2_expr(a)),
            Box::new(rewrite_chosen_player_controller_in_v2_expr(b)),
        ),
        v2::ValueExpr::Div {
            expr: inner,
            denom,
            rounding,
        } => v2::ValueExpr::Div {
            expr: Box::new(rewrite_chosen_player_controller_in_v2_expr(inner)),
            denom: *denom,
            rounding: *rounding,
        },
        other => other.clone(),
    }
}

pub(super) fn bind_chosen_player_in_world_expr(expr: &mut EngineValueExpr) {
    match expr {
        EngineValueExpr::Count {
            zone: ValueZone::Battlefield,
            filter,
            controller_scope: scope @ None,
        } => match filter.as_mut() {
            ObjectFilter::Clause(c) if c.controller == ControllerFilter::RelatedPlayer => {
                c.controller = ControllerFilter::Any;
                *scope = Some(ResolvingPlayer::SourceChosenPlayer);
            }
            ObjectFilter::Either(a, b)
                if a.controller == ControllerFilter::RelatedPlayer
                    && b.controller == ControllerFilter::RelatedPlayer =>
            {
                a.controller = ControllerFilter::Any;
                b.controller = ControllerFilter::Any;
                *scope = Some(ResolvingPlayer::SourceChosenPlayer);
            }
            ObjectFilter::AnyOf { clauses, len } => {
                let active = &mut clauses[..usize::from(*len).min(4)];
                if !active.is_empty()
                    && active
                        .iter()
                        .all(|c| c.controller == ControllerFilter::RelatedPlayer)
                {
                    for c in active {
                        c.controller = ControllerFilter::Any;
                    }
                    *scope = Some(ResolvingPlayer::SourceChosenPlayer);
                }
            }
            _ => {}
        },
        EngineValueExpr::Scale { expr: inner, .. }
        | EngineValueExpr::UnaryMath { expr: inner, .. } => {
            bind_chosen_player_in_world_expr(inner);
        }
        EngineValueExpr::Add(a, b) | EngineValueExpr::Sub(a, b) => {
            bind_chosen_player_in_world_expr(a);
            bind_chosen_player_in_world_expr(b);
        }
        EngineValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            bind_chosen_player_in_world_expr(left);
            bind_chosen_player_in_world_expr(right);
            bind_chosen_player_in_world_expr(then_value);
            bind_chosen_player_in_world_expr(else_value);
        }
        _ => {}
    }
}

fn is_per_blocker_scale_expr(scale: &v2::ValueExpr) -> bool {
    if matches!(
        scale,
        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::ThatMany)
    ) {
        return true;
    }
    let v2::ValueExpr::Count(f) = scale else {
        return false;
    };
    let creature_only = (f.any_types == AstCardTypeMask::CREATURE && f.all_types.is_empty())
        || (f.all_types == AstCardTypeMask::CREATURE && f.any_types.is_empty());
    if !creature_only
        || !f.forbidden_types.is_empty()
        || !f.required_supertypes.is_empty()
        || !f.forbidden_supertypes.is_empty()
        || !f.subtypes.is_empty()
        || !f.forbidden_subtypes.is_empty()
        || !f.any_colors.is_empty()
        || !f.forbidden_colors.is_empty()
        || f.color_arity.is_some()
        || f.owner.is_some()
        || !f.zones.is_empty()
        || f.tapped.is_some()
        || f.token.is_some()
        || !f.required_keywords.is_empty()
        || !f.forbidden_keywords.is_empty()
        || !f.stat_bounds.is_empty()
        || !f.flags.is_empty()
        || f.any_permanent
        || f.any_card
        || f.any_spell
        || f.is_ability
    {
        return false;
    }
    f.combat == Some(CombatState::Blocking)
        || f.predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::BlockingTarget(_)))
}

fn try_lower_combat_declaration_extra_cost(
    cost: &v2::Cost,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<spellwake_engine::activated::ExtraActivationCost>> {
    match cost {
        v2::Cost::Sacrifice {
            count: v2::ValueExpr::Const(n),
            filter,
        } if *n > 0 => {
            let Some(n_u8) = u8::try_from(*n).ok().and_then(NonZeroU8::new) else {
                return Ok(None);
            };
            let (cleaned, maybe_chooser) = super::filter::split_of_chosen_player(filter);
            let effective = if matches!(
                maybe_chooser,
                Some(
                    v2::PlayerRef::You
                        | v2::PlayerRef::ItsController
                        | v2::PlayerRef::ThatPlayer
                        | v2::PlayerRef::ThatObjectController
                )
            ) {
                &cleaned
            } else {
                filter
            };
            let ef = lower_object_filter(effective, ctx)?;
            Ok(Some(
                spellwake_engine::activated::ExtraActivationCost::SacrificePermanent {
                    filter: ef,
                    count: Some(n_u8),
                    distinct_names: false,
                    count_expr: None,
                },
            ))
        }
        v2::Cost::ReturnToHand { subject } => {
            let (filter, n) = match subject {
                v2::SubjectRef::Group(f) => (f.as_ref(), NonZeroU8::MIN),
                v2::SubjectRef::Counted { filter, count, .. } => {
                    let v2::ValueExpr::Const(n) = &count.count else {
                        return Ok(None);
                    };
                    let Some(n_u8) = u8::try_from(*n).ok().and_then(NonZeroU8::new) else {
                        return Ok(None);
                    };
                    (filter.as_ref(), n_u8)
                }
                _ => return Ok(None),
            };
            let ef = lower_object_filter(filter, ctx)?;
            Ok(Some(
                spellwake_engine::activated::ExtraActivationCost::BouncePermanent {
                    filter: ef,
                    count: Some(n),
                    exclude_source: false,
                },
            ))
        }
        v2::Cost::TapUntapped {
            count: v2::ValueExpr::Const(n),
            filter,
        } if *n > 0 => {
            let Some(n_u8) = u8::try_from(*n).ok().and_then(NonZeroU8::new) else {
                return Ok(None);
            };
            let ef = lower_object_filter(filter, ctx)?;
            Ok(Some(
                spellwake_engine::activated::ExtraActivationCost::TapPermanent {
                    filter: ef,
                    count: Some(n_u8),
                    exclude_source: false,
                    min_total_power: None,
                },
            ))
        }
        _ => Ok(None),
    }
}

pub(super) fn try_lower_combat_declaration_tax_cost(
    cost: &v2::Cost,
    scale: Option<&v2::ValueExpr>,
    is_block_tax: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(Option<EngineValueExpr>, Option<EngineValueExpr>)>> {
    let multiply_const = |n: i64, s_opt: Option<EngineValueExpr>| -> EngineValueExpr {
        match s_opt {
            None => EngineValueExpr::Literal(RulesInteger::from(n)),
            Some(s) if n == 1 => s,
            Some(s) => EngineValueExpr::Scale {
                expr: Box::new(s),
                factor: RulesInteger::from(n),
            },
        }
    };
    let lower_scale =
        |s: &v2::ValueExpr, ctx: &mut LowerCtx<'_>| -> LowerResult<Option<EngineValueExpr>> {
            if is_block_tax && is_per_blocker_scale_expr(s) {
                return Ok(None);
            }
            let val = lower_value_expr(s, ctx)?;
            if !val.is_world_evaluable() {
                return Err(LoweringError::Unsupported("v2:combat-tax-nonworld-scale"));
            }
            Ok(Some(val))
        };
    match cost {
        v2::Cost::Mana(mc) => {
            let Ok(n) = lower_pure_generic_mana_u8(mc, "v2:combat-tax-mana") else {
                return Ok(None);
            };
            let s_opt = match scale {
                Some(s) => lower_scale(s, ctx)?,
                None => None,
            };
            Ok(Some((Some(multiply_const(i64::from(n), s_opt)), None)))
        }
        v2::Cost::ScaledMana { base, scale: inner } if scale.is_none() => {
            let Ok(n) = lower_pure_generic_mana_u8(base, "v2:combat-tax-mana") else {
                return Ok(None);
            };
            let s_opt = lower_scale(inner, ctx)?;
            Ok(Some((Some(multiply_const(i64::from(n), s_opt)), None)))
        }
        v2::Cost::PayLife(val) => {
            let s_opt = match scale {
                Some(s) => lower_scale(s, ctx)?,
                None => None,
            };
            let total = match (val, s_opt) {
                (v2::ValueExpr::Const(n), s_opt) => multiply_const(i64::from(*n), s_opt),
                (v, None) => {
                    let expr = lower_value_expr(v, ctx)?;
                    if !expr.is_world_evaluable() {
                        return Ok(None);
                    }
                    expr
                }
                (_, Some(_)) => return Ok(None),
            };
            Ok(Some((None, Some(total))))
        }
        _ => Ok(None),
    }
}

fn extract_per_attacker_scaled_mana<'a>(
    cost: &'a v2::Cost,
    target: &v2::SubjectRef,
) -> Option<&'a v2::ManaCost> {
    let v2::Cost::ScaledMana {
        base,
        scale: v2::ValueExpr::Count(f),
    } = cost
    else {
        return None;
    };
    let creature_only = (f.any_types == AstCardTypeMask::CREATURE && f.all_types.is_empty())
        || (f.all_types == AstCardTypeMask::CREATURE && f.any_types.is_empty());
    if !creature_only
        || f.controller != Some(ControllerRelation::ThatPlayer)
        || f.combat != Some(CombatState::Attacking)
        || !f.forbidden_types.is_empty()
        || !f.required_supertypes.is_empty()
        || !f.forbidden_supertypes.is_empty()
        || !f.subtypes.is_empty()
        || !f.forbidden_subtypes.is_empty()
        || !f.any_colors.is_empty()
        || !f.forbidden_colors.is_empty()
        || f.color_arity.is_some()
        || f.owner.is_some()
        || !f.zones.is_empty()
        || f.tapped.is_some()
        || f.token.is_some()
        || !f.required_keywords.is_empty()
        || !f.forbidden_keywords.is_empty()
        || !f.stat_bounds.is_empty()
        || !f.flags.is_empty()
        || f.any_permanent
        || f.any_card
        || f.any_spell
        || f.is_ability
    {
        return None;
    }
    let [
        v2::FilterPredicate::TargetsSubject(scale_target)
        | v2::FilterPredicate::AttackingTarget(scale_target),
    ] = f.predicates.as_slice()
    else {
        return None;
    };
    let targets_match = match (target, scale_target.as_ref()) {
        (
            v2::SubjectRef::Player(v2::PlayerRef::You),
            v2::SubjectRef::Player(v2::PlayerRef::You),
        ) => true,
        (v2::SubjectRef::Compound(a), v2::SubjectRef::Compound(b)) => {
            is_you_and_your_planeswalkers(a) && is_you_and_your_planeswalkers(b)
        }
        (
            v2::SubjectRef::All(a) | v2::SubjectRef::Each(a) | v2::SubjectRef::Group(a),
            v2::SubjectRef::All(b) | v2::SubjectRef::Each(b) | v2::SubjectRef::Group(b),
        ) => is_your_planeswalkers_filter(a) && is_your_planeswalkers_filter(b),
        _ => false,
    };
    targets_match.then_some(base)
}

fn program_has_entry_chosen_number(program: &Program) -> bool {
    matches!(
        &program.kind,
        ProgramKind::Permanent(perm)
            if matches!(
                perm.entry_tap,
                Some(EntryTap::ChooseOptions(opts))
                    if !opts.is_empty() && opts.iter().all(|s| s.parse::<u32>().is_ok())
            ) || perm.as_enters_body.as_deref().is_some_and(|spec| {
                spec.body.instructions.iter().any(|ins| {
                    matches!(
                        ins,
                        Instruction::ZoneOp(z)
                            if matches!(
                                z.destination,
                                spellwake_engine::toolbox::ZoneDest::Graveyard {
                                    semantics: spellwake_engine::toolbox::GraveyardSemantics::Sacrifice
                                }
                            )
                    )
                })
            })
    )
}

fn bind_attached_host_controller_in_world_expr(expr: &mut EngineValueExpr) {
    match expr {
        EngineValueExpr::Count {
            filter,
            controller_scope,
            ..
        } => {
            if *controller_scope == Some(ResolvingPlayer::UniqueRelatedPlayer) {
                *controller_scope = Some(ResolvingPlayer::AttachedHostController);
            }
            if controller_scope.is_none()
                && filter.has_related_player()
                && let ObjectFilter::Clause(mut clause) = **filter
                && clause.controller == ControllerFilter::RelatedPlayer
            {
                clause.controller = ControllerFilter::Any;
                **filter = ObjectFilter::Clause(clause);
                *controller_scope = Some(ResolvingPlayer::AttachedHostController);
            }
        }
        EngineValueExpr::Add(a, b) | EngineValueExpr::Sub(a, b) => {
            bind_attached_host_controller_in_world_expr(a);
            bind_attached_host_controller_in_world_expr(b);
        }
        EngineValueExpr::Scale { expr: inner, .. }
        | EngineValueExpr::UnaryMath { expr: inner, .. } => {
            bind_attached_host_controller_in_world_expr(inner);
        }
        EngineValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            bind_attached_host_controller_in_world_expr(left);
            bind_attached_host_controller_in_world_expr(right);
            bind_attached_host_controller_in_world_expr(then_value);
            bind_attached_host_controller_in_world_expr(else_value);
        }
        _ => {}
    }
}

fn bind_chosen_number_in_world_expr(expr: &mut EngineValueExpr) {
    match expr {
        EngineValueExpr::EventValue(
            spellwake_engine::program::EventValueKind::ChosenX
            | spellwake_engine::program::EventValueKind::LastActionCount,
        )
        | EngineValueExpr::LastActionMatchingCount(_) => {
            *expr = EngineValueExpr::ObjectStat {
                subject: spellwake_engine::program::ValueObjectRef::AbilitySource,
                stat: spellwake_engine::program::ObjectStatKind::EntryChosenNumber,
            };
        }
        EngineValueExpr::Add(a, b) | EngineValueExpr::Sub(a, b) => {
            bind_chosen_number_in_world_expr(a);
            bind_chosen_number_in_world_expr(b);
        }
        EngineValueExpr::Scale { expr: inner, .. }
        | EngineValueExpr::UnaryMath { expr: inner, .. } => {
            bind_chosen_number_in_world_expr(inner);
        }
        EngineValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            bind_chosen_number_in_world_expr(left);
            bind_chosen_number_in_world_expr(right);
            bind_chosen_number_in_world_expr(then_value);
            bind_chosen_number_in_world_expr(else_value);
        }
        _ => {}
    }
}

fn lower_world_numeric_expr(
    expr: &v2::ValueExpr,
    has_chosen_player: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<NumericExpression> {
    lower_world_numeric_expr_with_number(expr, has_chosen_player, false, ctx)
}

fn lower_world_numeric_expr_with_number(
    expr: &v2::ValueExpr,
    has_chosen_player: bool,
    has_chosen_number: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<NumericExpression> {
    if let Some(n) = lower_value_const(expr) {
        return Ok(NumericExpression::Literal(RulesInteger::from(i64::from(n))));
    }
    if ctx.has_as_enters_sacrifice
        && match expr {
            v2::ValueExpr::PriorActionCount(v2::PriorActionKind::SacrificedThisWay) => true,
            v2::ValueExpr::Count(flt) => flt.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AffectedByPriorAction(
                        v2::PriorActionKind::SacrificedThisWay
                    )
                )
            }),
            _ => false,
        }
    {
        return Ok(NumericExpression::Eval(Box::new(
            EngineValueExpr::StateTrackInt(Box::new(
                spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                        spellwake_engine::toolbox::ObjectQuery::Source,
                    )),
                    name: "v2:as_enters_sacrificed".to_owned(),
                },
            )),
        )));
    }
    let bind_chosen = has_chosen_player
        && ctx.last_player_target.is_none()
        && !ctx.in_trigger
        && !ctx.in_loop_player
        && !ctx.has_object_target;
    let prev_player = ctx.last_player_target;
    let prev_moved = ctx.last_moved_binding.take();
    let prev_zone_put = ctx.last_zone_put.take();
    let prev_obj_target = ctx.has_object_target;
    let prev_spell_target = ctx.has_spell_target;
    ctx.has_object_target = false;
    ctx.has_spell_target = false;
    if bind_chosen {
        ctx.last_player_target = Some(ResolvingPlayer::SourceChosenPlayer);
    }
    let lowered = if bind_chosen {
        let rewritten = rewrite_chosen_player_controller_in_v2_expr(expr);
        lower_value_expr(&rewritten, ctx)
    } else {
        lower_value_expr(expr, ctx)
    };
    ctx.last_player_target = prev_player;
    ctx.last_moved_binding = prev_moved;
    ctx.last_zone_put = prev_zone_put;
    ctx.has_object_target = prev_obj_target;
    ctx.has_spell_target = prev_spell_target;
    let mut ve = lowered?;
    if bind_chosen {
        bind_chosen_player_in_world_expr(&mut ve);
    }
    if has_chosen_number {
        bind_chosen_number_in_world_expr(&mut ve);
    }
    if ctx.attached_host_antecedent {
        bind_attached_host_controller_in_world_expr(&mut ve);
    }
    if !ve.is_world_evaluable() {
        return Err(LoweringError::Unsupported("v2:static-nonworld-value-expr"));
    }
    Ok(NumericExpression::Eval(Box::new(ve)))
}

fn lower_static_pt_pair(
    power: v2::PtDelta,
    toughness: v2::PtDelta,
    scale: Option<&v2::ValueExpr>,
    has_chosen_player: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<NumericPair> {
    match scale {
        None => {
            let p = match power {
                v2::PtDelta::Fixed(n) => {
                    NumericExpression::Literal(RulesInteger::from(i64::from(n)))
                }
                v2::PtDelta::PlusX | v2::PtDelta::MinusX => {
                    return Err(LoweringError::Unsupported("v2:static-unbound-x-pt"));
                }
                v2::PtDelta::PlusY | v2::PtDelta::MinusY => {
                    return Err(LoweringError::Unsupported("v2:stage4c:static-unbound-y-pt"));
                }
            };
            let t = match toughness {
                v2::PtDelta::Fixed(n) => {
                    NumericExpression::Literal(RulesInteger::from(i64::from(n)))
                }
                v2::PtDelta::PlusX | v2::PtDelta::MinusX => {
                    return Err(LoweringError::Unsupported("v2:static-unbound-x-pt"));
                }
                v2::PtDelta::PlusY | v2::PtDelta::MinusY => {
                    return Err(LoweringError::Unsupported("v2:stage4c:static-unbound-y-pt"));
                }
            };
            Ok(NumericPair {
                power: p,
                toughness: t,
            })
        }
        Some(scale_expr) => {
            let base = lower_world_numeric_expr(scale_expr, has_chosen_player, ctx)?;
            let scale_axis = |delta: v2::PtDelta| -> LowerResult<NumericExpression> {
                match delta {
                    v2::PtDelta::Fixed(0) => Ok(NumericExpression::Literal(RulesInteger::from(0))),
                    v2::PtDelta::Fixed(1) | v2::PtDelta::PlusX => Ok(base.clone()),
                    v2::PtDelta::MinusX => Ok(NumericExpression::Scale {
                        expr: Box::new(base.clone()),
                        multiplier: RulesInteger::from(-1),
                        offset: RulesInteger::from(0),
                    }),
                    v2::PtDelta::Fixed(k) => Ok(NumericExpression::Scale {
                        expr: Box::new(base.clone()),
                        multiplier: RulesInteger::from(i64::from(k)),
                        offset: RulesInteger::from(0),
                    }),
                    v2::PtDelta::PlusY | v2::PtDelta::MinusY => {
                        Err(LoweringError::Unsupported("v2:stage4c:static-scaled-y-pt"))
                    }
                }
            };
            Ok(NumericPair {
                power: scale_axis(power)?,
                toughness: scale_axis(toughness)?,
            })
        }
    }
}

fn lower_spell_affinity_discount(
    matching: SpellFilter,
    aff_flt: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticContinuousAbility> {
    if aff_flt.any_card
        || aff_flt.any_spell
        || aff_flt.is_ability
        || !aff_flt.zones.is_empty()
        || !matches!(aff_flt.controller, None | Some(ControllerRelation::You))
    {
        return Err(LoweringError::Unsupported(
            "v2:static-grant-spell-affinity-filter",
        ));
    }
    let mut stripped = aff_flt.clone();
    stripped.controller = None;
    let aff_ef = lower_object_filter(&stripped, ctx)?;
    let count_expr = EngineValueExpr::count_battlefield(aff_ef.controlled());
    if !count_expr.is_world_evaluable() {
        return Err(LoweringError::Unsupported(
            "v2:static-grant-spell-affinity-nonworld",
        ));
    }
    Ok(StaticContinuousAbility::CostModifier {
        id: ctx.alloc_static_id(),
        modifier: SpellCostModifier::Discount {
            any_player: false,
            matching,
            amount: SpellDiscount::Dynamic(Box::new(count_expr)),
        },
    })
}

fn lower_grant_keywords_into_program(
    subject: &v2::SubjectRef,
    keywords: &[v2::KeywordSpec],
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if keywords.is_empty() {
        return Err(LoweringError::Unsupported("v2:static-empty-keywords"));
    }

    // Player-scoped static keywords (e.g. "You have hexproof", "You have shroud",
    // "You have protection from <name/type/subtype/opponents>").
    if let v2::SubjectRef::Player(player) = subject {
        if *player != v2::PlayerRef::You {
            return Err(LoweringError::Unsupported(
                "v2:static-player-grant-keyword-non-you",
            ));
        }
        let cond = lower_opt_static_cond(condition, ctx)?;
        let mut granted_player_kws: Vec<KeywordAbility> = Vec::new();
        for kw in keywords {
            match kw.kind {
                v2::KeywordKind::Hexproof if kw.param.is_none() => {
                    push_static_ability(
                        program,
                        StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::ControllerHasHexproof,
                        },
                        cond.clone(),
                    )?;
                }
                v2::KeywordKind::Shroud if kw.param.is_none() => {
                    push_static_ability(
                        program,
                        StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::ControllerHasShroud,
                        },
                        cond.clone(),
                    )?;
                }
                v2::KeywordKind::Protection => {
                    let lowered = lower_keyword_abilities(kw, ctx).map_err(|_| {
                        LoweringError::Unsupported("v2:static-player-grant-keyword")
                    })?;
                    if lowered.is_empty() {
                        return Err(LoweringError::Unsupported("v2:static-player-grant-keyword"));
                    }
                    granted_player_kws.extend(lowered);
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:static-player-grant-keyword"));
                }
            }
        }
        if !granted_player_kws.is_empty() {
            push_static_ability(
                program,
                StaticContinuousAbility::PlayerKeywordGrant {
                    id: ctx.alloc_static_id(),
                    keywords: granted_player_kws,
                },
                cond,
            )?;
        }
        return Ok(());
    }

    // Compound subjects (e.g. "Artifact cards and red creature cards in your hand have warp {2}{R}"):
    // propagate any trailing zone specifier to earlier zoneless card filters and lower each branch.
    if let v2::SubjectRef::Compound(subs) = subject
        && !subs.is_empty()
    {
        let trailing_zones = subs.last().and_then(|last| match last {
            v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
                if !f.zones.is_empty() =>
            {
                Some(f.zones.clone())
            }
            _ => None,
        });
        for sub in subs {
            let mut sub_cloned = sub.clone();
            if let Some(ref tz) = trailing_zones
                && let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) =
                    &mut sub_cloned
                && f.zones.is_empty()
            {
                f.zones = tz.clone();
            }
            let part = v2::StaticAbility::GrantKeywords {
                subject: sub_cloned,
                keywords: keywords.to_vec(),
                condition: condition.cloned(),
            };
            lower_static_into_program(&part, program, ctx)?;
        }
        return Ok(());
    }

    // Self-scoped conditional cascade (e.g. "This spell has cascade as long as ...").
    if matches!(subject, v2::SubjectRef::SelfObject)
        && let [kw] = keywords
        && kw.kind == v2::KeywordKind::Cascade
        && kw.param.is_none()
    {
        let mut trig = TriggeredAbility::cascade(ctx.alloc_triggered_id());
        if let Some(cond) = condition {
            let rc = lower_resolution_condition(cond, ctx)?;
            if !rc.is_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:static-grant-self-cascade-nonworld",
                ));
            }
            trig.condition = trig.condition.only_if_rechecked(
                spellwake_engine::toolbox::ConditionExpr::from_resolution(rc),
            );
        }
        program.triggered.push(trig);
        return Ok(());
    }

    // Self-scoped conditional flash (e.g. "This spell has flash as long as ...").
    if matches!(subject, v2::SubjectRef::SelfObject)
        && let [kw] = keywords
        && kw.kind == v2::KeywordKind::Flash
        && kw.param.is_none()
        && let Some(cond) = condition
    {
        let rc = lower_resolution_condition(cond, ctx)?;
        if !rc.is_world_evaluable() {
            return Err(LoweringError::Unsupported("v2:static-self-flash-nonworld"));
        }
        if program
            .conditional_flash
            .replace(SelfFlashPermission::Condition(Box::new(rc)))
            .is_some()
        {
            return Err(LoweringError::Unsupported("v2:static-duplicate-self-flash"));
        }
        return Ok(());
    }

    // Spell-scoped static keywords (e.g. "Creature spells you cast have convoke/flash/cascade/affinity").
    if let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) = subject
        && f.any_spell
    {
        let any_player = match f.controller {
            None => true,
            Some(ControllerRelation::You) => false,
            Some(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:static-grant-spell-keyword-controller",
                ));
            }
        };
        let matching = lower_spell_filter(f, ctx)?;
        let cond = lower_opt_static_cond(condition, ctx)?;
        for kw in keywords {
            if kw.kind == v2::KeywordKind::Cascade && kw.param.is_none() {
                push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::GrantSpellCascade {
                            any_player,
                            matching,
                            count: NonZeroU8::MIN,
                        },
                    },
                    cond.clone(),
                )?;
            } else if kw.kind == v2::KeywordKind::Replicate
                && kw.param.is_none()
                && !any_player
                && let Some(ct) = extract_single_creature_subtype_filter(f, false, ctx)
            {
                push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::SubtypeSpellsHaveReplicate(ct),
                    },
                    cond.clone(),
                )?;
            } else if kw.kind == v2::KeywordKind::Affinity
                && !any_player
                && let Some(v2::KeywordParam::Filter(aff_flt)) = &kw.param
            {
                let ab = lower_spell_affinity_discount(matching, aff_flt, ctx)?;
                push_static_ability(program, ab, cond.clone())?;
            } else if let Ok(engine_kws) = lower_keyword_abilities(kw, ctx) {
                for engine_kw in engine_kws {
                    push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::GrantSpellKeyword {
                                any_player,
                                matching,
                                keyword: engine_kw,
                            },
                        },
                        cond.clone(),
                    )?;
                }
            } else if let Some(grant) = try_lower_granted_spell_keyword(kw, ctx)? {
                push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant: Box::new(grant),
                        },
                    },
                    cond.clone(),
                )?;
            } else {
                let _ = lower_keyword_abilities(kw, ctx)?;
            }
        }
        return Ok(());
    }

    // Graveyard creature-subtype encore grants (e.g. "Each Sliver creature card in your graveyard has encore").
    if let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) = subject
        && let [
            v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            },
        ] = f.zones.as_slice()
        && let [kw] = keywords
        && kw.kind == v2::KeywordKind::Encore
        && kw.param.is_none()
        && let Some(ct) = extract_single_creature_subtype_filter(f, true, ctx)
    {
        let cond = lower_opt_static_cond(condition, ctx)?;
        return push_static_ability(
            program,
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::GraveyardSubtypeEncore(ct),
            },
            cond,
        );
    }

    // Non-battlefield zone static keyword grants (e.g. "Each creature card in your graveyard has unearth/escape/flashback/...",
    // or "Each Vampire creature card you own that isn't on the battlefield has madness").
    if let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) = subject
        && (!f.zones.is_empty() || f.flags.contains(v2::FilterFlags::NOT_ON_BATTLEFIELD))
        && let Ok(sel) = lower_subject_to_zoned_permanent_selector(subject, ctx)
        && sel.zone_scope != SelectorZoneScope::Battlefield
        && let Ok((any_player, matching)) =
            lower_non_battlefield_spell_grant_target(subject, sel.zone_scope, ctx)
    {
        let mut grants = Vec::with_capacity(keywords.len());
        let mut all_ok = true;
        for kw in keywords {
            if let Ok(Some(grant)) = try_lower_granted_spell_keyword(kw, ctx) {
                grants.push(grant);
            } else {
                all_ok = false;
                break;
            }
        }
        if all_ok && !grants.is_empty() {
            let cond = lower_opt_static_cond(condition, ctx)?;
            for grant in grants {
                push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant: Box::new(grant),
                        },
                    },
                    cond.clone(),
                )?;
            }
            return Ok(());
        }
    }

    let mut selector = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
    if selector.zone_scope != SelectorZoneScope::Battlefield {
        let cond = lower_opt_static_cond(condition, ctx)?;
        return lower_non_battlefield_keyword_grants(selector, keywords, cond, program, ctx);
    }
    let mut condition = condition;
    if selector.extra_filter.is_none()
        && let Some(c) = condition
        && let Some((op, count)) = super::filter::extract_controller_land_threshold(c)
    {
        let mut extra = spellwake_engine::program::ObjectClause::any();
        extra.dynamic_stat_bound = Some(spellwake_engine::program::DynamicStatBound {
            stat: spellwake_engine::program::FilterStatKind::ObjectControllerLandCount,
            op,
            value: spellwake_engine::program::DynamicBoundValue::Const(count),
        });
        selector.extra_filter = Some(ObjectFilter::Clause(extra));
        condition = None;
    }

    let mut parts = Vec::new();
    let mut extra_damage_rules = Vec::new();
    let mut remaining_kws = Vec::with_capacity(keywords.len());
    for kw in keywords {
        match (kw.kind, &kw.param) {
            (v2::KeywordKind::Equip, Some(v2::KeywordParam::VariableXBound(expr))) => {
                let self_expr = rewrite_that_object_to_self_in_value(expr);
                let extra_generic = crate::v2_lowering::value::lower_value_expr(&self_expr, ctx)?;
                parts.push(StaticPart::GrantActivatedRestricted {
                    ability: Box::new(spellwake_engine::activated::ActivatedAbility {
                        id: spellwake_engine::activated::ActivatedAbilityId(0),
                        mana_cost: ManaCost::free(),
                        source_cost: spellwake_engine::activated::SourceCost::None,
                        body: ExecutableBody::new(
                            BodyTarget::filtered_permanent(ObjectFilter::from_clause({
                                let mut c = ObjectClause::any();
                                c.any_types = EngineCardTypeMask::CREATURE;
                                c.controller = ControllerFilter::You;
                                c
                            })),
                            vec![Instruction::MutateObject(Box::new(
                                MutateObjectSpec::attach_ability(AttachAbility::Equip),
                            ))],
                        ),
                    }),
                    restriction: Some(Box::new(
                        spellwake_engine::activated::ActivationRestriction::All(vec![
                            spellwake_engine::activated::ActivationRestriction::Sorcery,
                            spellwake_engine::activated::ActivationRestriction::ExtraGenericMana(
                                Box::new(extra_generic),
                            ),
                        ]),
                    )),
                    extra_costs: Vec::new(),
                    hybrid_symbols: Vec::new(),
                    cost_reduction: None,
                });
            }
            (v2::KeywordKind::Absorb, Some(v2::KeywordParam::Number(n))) if *n > 0 => {
                let n_u8 = u8::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:static-grant-absorb-overflow"))?;
                let recipient = lower_damage_recipient(subject, ctx)?;
                extra_damage_rules.push(StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::ModifyDamage {
                        source: None,
                        source_controller: PlayerRelation::AnyParticipant,
                        recipient,
                        kind: StaticDamageKind::Any,
                        op: StaticDamageOp::PreventUpTo(n_u8),
                    },
                });
            }
            (v2::KeywordKind::Riot, None) => {
                extra_damage_rules.push(StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::OtherPermanentsEntryTap {
                        selector: Box::new(selector.clone()),
                        entry_tap: EntryTap::Riot,
                    },
                });
            }
            (v2::KeywordKind::ReadAhead, None) => {
                extra_damage_rules.push(StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::OtherPermanentsEntryTap {
                        selector: Box::new(selector.clone()),
                        entry_tap: EntryTap::ReadAhead { final_chapter: 1 },
                    },
                });
            }
            (v2::KeywordKind::Unleash, None) => {
                extra_damage_rules.push(StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::OtherPermanentsEntryTap {
                        selector: Box::new(selector.clone()),
                        entry_tap: EntryTap::Unleash,
                    },
                });
                let mut unleash_sel = selector.clone();
                unleash_sel.plus_one_counter = true;
                extra_damage_rules.push(StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: unleash_sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::CannotBlock,
                    )]),
                });
            }
            (v2::KeywordKind::Landwalk, Some(v2::KeywordParam::Filter(flt)))
                if matches!(
                    flt.predicates.as_slice(),
                    [v2::FilterPredicate::OfChosenCreatureType]
                ) =>
            {
                parts.push(StaticPart::Abilities(AbilityChange {
                    grant_chosen_landwalk: Some(
                        spellwake_engine::characteristics::ChosenLandwalkSource::SourceEntryBasicLandType,
                    ),
                    ..AbilityChange::default()
                }));
            }
            _ => remaining_kws.push(kw.clone()),
        }
    }
    if !remaining_kws.is_empty() {
        append_battlefield_keyword_grants(&remaining_kws, &mut parts, ctx)?;
    }
    let cond = lower_opt_static_cond(condition, ctx)?;
    if !parts.is_empty() {
        push_static_ability(
            program,
            StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector,
                parts: StaticParts(parts),
            },
            cond.clone(),
        )?;
    }
    for rule in extra_damage_rules {
        push_static_ability(program, rule, cond.clone())?;
    }
    Ok(())
}

fn lower_non_battlefield_typecycling_matcher(
    flt: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<SearchCardMatcher> {
    let plain_subtype_only = flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.len() == 1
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
        && flt.predicates.is_empty()
        && !flt.any_permanent
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability;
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

fn lower_non_battlefield_keyword_grants(
    selector: PermanentSelector,
    keywords: &[v2::KeywordSpec],
    cond: Option<spellwake_engine::toolbox::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let zone_scope = selector.zone_scope;
    let mut granted_keywords: BTreeSet<KeywordAbility> = BTreeSet::new();
    let mut activated_parts: Vec<StaticPart> = Vec::new();

    for kw in keywords {
        match (kw.kind, &kw.param) {
            (v2::KeywordKind::Retrace, None)
                if matches!(zone_scope, SelectorZoneScope::Graveyard(_)) =>
            {
                granted_keywords.insert(KeywordAbility::Retrace);
            }
            (v2::KeywordKind::JumpStart, None)
                if matches!(zone_scope, SelectorZoneScope::Graveyard(_)) =>
            {
                granted_keywords.insert(KeywordAbility::JumpStart);
            }
            (v2::KeywordKind::Flash, None) => {
                granted_keywords.insert(KeywordAbility::Flash);
            }
            (v2::KeywordKind::Cycling, Some(v2::KeywordParam::Cost(costs)))
                if matches!(zone_scope, SelectorZoneScope::Hand(_)) =>
            {
                let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:non-battlefield-zone",
                    ));
                };
                let mana = lower_v2_fixed_mana_cost(mc)?;
                activated_parts.push(StaticPart::GrantActivated(Box::new(
                    ActivatedAbility::cycling(ActivatedAbilityId(0), mana),
                )));
            }
            (v2::KeywordKind::BasicLandcycling, Some(v2::KeywordParam::Cost(costs)))
                if matches!(zone_scope, SelectorZoneScope::Hand(_)) =>
            {
                let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:non-battlefield-zone",
                    ));
                };
                let mana = lower_v2_fixed_mana_cost(mc)?;
                activated_parts.push(StaticPart::GrantActivated(Box::new(
                    ActivatedAbility::typecycling(
                        ActivatedAbilityId(0),
                        mana,
                        LibrarySearch::to_hand(SearchCardMatcher::BasicLand),
                    ),
                )));
            }
            (v2::KeywordKind::Typecycling, Some(v2::KeywordParam::FilterAndCost(flt, costs)))
                if matches!(zone_scope, SelectorZoneScope::Hand(_)) =>
            {
                let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:non-battlefield-zone",
                    ));
                };
                let mana = lower_v2_fixed_mana_cost(mc)?;
                let matcher = lower_non_battlefield_typecycling_matcher(flt, ctx)?;
                activated_parts.push(StaticPart::GrantActivated(Box::new(
                    ActivatedAbility::typecycling(
                        ActivatedAbilityId(0),
                        mana,
                        LibrarySearch::to_hand(matcher),
                    ),
                )));
            }
            (v2::KeywordKind::Unearth, Some(v2::KeywordParam::Cost(costs)))
                if matches!(zone_scope, SelectorZoneScope::Graveyard(_)) =>
            {
                let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                    return Err(LoweringError::Unsupported(
                        "v2:selector:non-battlefield-zone",
                    ));
                };
                let mana = lower_v2_fixed_mana_cost(mc)?;
                activated_parts.push(StaticPart::GrantActivatedRestricted {
                    ability: Box::new(ActivatedAbility::unearth(ActivatedAbilityId(0), mana)),
                    restriction: Some(Box::new(ActivationRestriction::Sorcery)),
                    extra_costs: Vec::new(),
                    hybrid_symbols: Vec::new(),
                    cost_reduction: None,
                });
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:selector:non-battlefield-zone",
                ));
            }
        }
    }

    if !granted_keywords.is_empty() {
        push_static_ability(
            program,
            StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector: selector.clone(),
                parts: StaticParts(vec![StaticPart::Abilities(AbilityChange::grant_keywords(
                    granted_keywords,
                ))]),
            },
            cond.clone(),
        )?;
    }
    // Emit each granted activated ability under its own StaticAbilityId so
    // `ObjectCharacteristics::granted_activated` keys never collide.
    for part in activated_parts {
        push_static_ability(
            program,
            StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector: selector.clone(),
                parts: StaticParts(vec![part]),
            },
            cond.clone(),
        )?;
    }
    Ok(())
}

fn append_battlefield_keyword_grants(
    keywords: &[v2::KeywordSpec],
    parts: &mut Vec<StaticPart>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let mut remaining_kws = Vec::with_capacity(keywords.len());
    for kw in keywords {
        match (kw.kind, &kw.param) {
            (v2::KeywordKind::Protection, Some(v2::KeywordParam::ChosenColor)) => {
                parts.push(StaticPart::GrantProtectionChosenColor);
            }
            (v2::KeywordKind::Protection, Some(v2::KeywordParam::ChosenPlayer)) => {
                parts.push(StaticPart::GrantProtectionChosenPlayer);
            }
            (v2::KeywordKind::Protection, Some(v2::KeywordParam::Filter(flt)))
                if is_chosen_creature_type_creatures_protection_filter(flt) =>
            {
                parts.push(StaticPart::GrantSubtypeProtection {
                    types: StaticSubtypeOperand::SourceEntryCreatureType,
                    creatures_only: true,
                });
            }
            (v2::KeywordKind::Landwalk, Some(v2::KeywordParam::Filter(flt)))
                if matches!(
                    flt.predicates.as_slice(),
                    [v2::FilterPredicate::OfChosenCreatureType]
                ) =>
            {
                parts.push(StaticPart::Abilities(AbilityChange {
                    grant_chosen_landwalk: Some(
                        spellwake_engine::characteristics::ChosenLandwalkSource::SourceEntryBasicLandType,
                    ),
                    ..AbilityChange::default()
                }));
            }
            _ => remaining_kws.push(kw.clone()),
        }
    }
    if !remaining_kws.is_empty() {
        let granted = lower_granted_keywords(&remaining_kws, ctx)?;
        append_granted_keywords_static(parts, granted);
    }
    Ok(())
}

fn append_granted_keywords_static(parts: &mut Vec<StaticPart>, granted: GrantedKeywordParts) {
    if granted.has_ability_change() {
        parts.push(StaticPart::Abilities(granted.ability_change));
    }
    for trig in granted.extra_triggers {
        parts.push(StaticPart::GrantTrigger(Box::new(trig)));
    }
    for (act, restriction) in granted.extra_activated {
        if let Some(res) = restriction {
            parts.push(StaticPart::GrantActivatedRestricted {
                ability: Box::new(act),
                restriction: Some(Box::new(res)),
                extra_costs: Vec::new(),
                hybrid_symbols: Vec::new(),
                cost_reduction: None,
            });
        } else {
            parts.push(StaticPart::GrantActivated(Box::new(act)));
        }
    }
    for entry in granted.extra_activated_restricted {
        parts.push(StaticPart::GrantActivatedRestricted {
            ability: Box::new(entry.ability),
            restriction: entry.restriction.map(Box::new),
            extra_costs: entry.extra_costs,
            hybrid_symbols: entry.hybrid_symbols,
            cost_reduction: entry.cost_reduction.map(Box::new),
        });
    }
}

fn append_granted_keywords_resolved(
    parts: &mut Vec<ResolvedPartSpec>,
    granted: GrantedKeywordParts,
) {
    if granted.has_ability_change() {
        parts.push(ResolvedPartSpec::Abilities(granted.ability_change));
    }
    for trig in granted.extra_triggers {
        parts.push(ResolvedPartSpec::GrantTrigger(Box::new(trig)));
    }
    for (act, restriction) in granted.extra_activated {
        if let Some(res) = restriction {
            parts.push(ResolvedPartSpec::GrantActivatedRestricted {
                ability: Box::new(act),
                restriction: Some(Box::new(res)),
                extra_costs: Vec::new(),
                hybrid_symbols: Vec::new(),
                cost_reduction: None,
            });
        } else {
            parts.push(ResolvedPartSpec::GrantActivated(Box::new(act)));
        }
    }
    for entry in granted.extra_activated_restricted {
        parts.push(ResolvedPartSpec::GrantActivatedRestricted {
            ability: Box::new(entry.ability),
            restriction: entry.restriction.map(Box::new),
            extra_costs: entry.extra_costs,
            hybrid_symbols: entry.hybrid_symbols,
            cost_reduction: entry.cost_reduction.map(Box::new),
        });
    }
}

fn lower_temp_grant_ability(
    subject: &v2::SubjectRef,
    face: &v2::CompiledFaceV2,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let query = lower_subject_to_query(subject, acc, ctx)?;
    let (granted, activated_restricted) = lower_granted_face_with_restrictions(face, ctx)?;
    if !granted.static_conditions.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:granted:auxiliary-program-state",
        ));
    }
    let mut parts = Vec::new();
    let mut used_temp_buckets = BTreeSet::new();
    let mut ability_change = if granted.keywords.is_empty() {
        None
    } else {
        Some(AbilityChange::grant_keywords(granted.keywords))
    };
    for trig in granted.triggered {
        parts.push(ResolvedPartSpec::GrantTrigger(Box::new(trig)));
    }
    for zr in granted.zone_replacements {
        parts.push(ResolvedPartSpec::GrantZoneReplacement(Box::new(zr)));
    }
    for mut act in granted.activated {
        act.id = ActivatedAbilityId(0);
        parts.push(ResolvedPartSpec::GrantActivated(Box::new(act)));
    }
    for mut entry in activated_restricted {
        entry.ability.id = ActivatedAbilityId(0);
        parts.push(ResolvedPartSpec::GrantActivatedRestricted {
            ability: Box::new(entry.ability),
            restriction: entry.restriction.map(Box::new),
            extra_costs: entry.extra_costs,
            hybrid_symbols: entry.hybrid_symbols,
            cost_reduction: entry.cost_reduction.map(Box::new),
        });
    }
    for mana_ab in granted.mana {
        parts.push(ResolvedPartSpec::GrantMana(Box::new(mana_ab.output)));
    }
    for st in granted.statics {
        match st {
            StaticContinuousAbility::UntapRule {
                rule: StaticUntapRule::SourceSkipsUntap,
                ..
            } => {
                let change = ability_change.get_or_insert_with(AbilityChange::default);
                change.doesnt_untap = true;
            }
            StaticContinuousAbility::Battlefield {
                selector: inner_sel,
                parts: StaticParts(inner_parts),
                ..
            } if is_plain_source_self_selector(&inner_sel) => {
                for inner_part in inner_parts {
                    match inner_part {
                        StaticPart::BlockingRestriction(br)
                            if !is_source_relative_blocking_restriction(&br) =>
                        {
                            parts.push(ResolvedPartSpec::BlockingRestriction(br));
                        }
                        StaticPart::GrantTrigger(trig) => {
                            parts.push(ResolvedPartSpec::GrantTrigger(trig));
                        }
                        StaticPart::GrantActivated(mut act) => {
                            act.id = ActivatedAbilityId(0);
                            parts.push(ResolvedPartSpec::GrantActivated(act));
                        }
                        StaticPart::GrantActivatedRestricted {
                            mut ability,
                            restriction,
                            extra_costs,
                            hybrid_symbols,
                            cost_reduction,
                        } => {
                            ability.id = ActivatedAbilityId(0);
                            parts.push(ResolvedPartSpec::GrantActivatedRestricted {
                                ability,
                                restriction,
                                extra_costs,
                                hybrid_symbols,
                                cost_reduction,
                            });
                        }
                        StaticPart::GrantLoyalty {
                            mut ability,
                            loyalty,
                            variable_loyalty,
                        } => {
                            ability.id = ActivatedAbilityId(0);
                            parts.push(ResolvedPartSpec::GrantLoyalty {
                                ability,
                                loyalty,
                                variable_loyalty,
                            });
                        }
                        StaticPart::GrantAnyColorMana => {
                            parts.push(ResolvedPartSpec::GrantAnyColorMana);
                        }
                        StaticPart::GrantFixedColorMana(mt) => {
                            parts.push(ResolvedPartSpec::GrantFixedColorMana(mt));
                        }
                        StaticPart::GrantMana(out) => {
                            parts.push(ResolvedPartSpec::GrantMana(out));
                        }
                        StaticPart::Abilities(change) => {
                            if !try_merge_ability_change(&mut ability_change, change) {
                                return Err(LoweringError::Unsupported(
                                    "v2:temp-grant-nested-static",
                                ));
                            }
                        }
                        StaticPart::SetPT(NumericPair {
                            power: NumericExpression::Literal(p),
                            toughness: NumericExpression::Literal(t),
                        }) => {
                            if !used_temp_buckets.insert(4u8) {
                                return Err(LoweringError::Unsupported(
                                    "v2:temp-grant-nested-static",
                                ));
                            }
                            parts.push(ResolvedPartSpec::SetPT(PowerToughness {
                                power: p,
                                toughness: t,
                            }));
                        }
                        StaticPart::ModifyPT(NumericPair {
                            power: NumericExpression::Literal(p),
                            toughness: NumericExpression::Literal(t),
                        }) => {
                            if !used_temp_buckets.insert(5u8) {
                                return Err(LoweringError::Unsupported(
                                    "v2:temp-grant-nested-static",
                                ));
                            }
                            parts.push(ResolvedPartSpec::ModifyPT(PowerToughness {
                                power: p,
                                toughness: t,
                            }));
                        }
                        StaticPart::SwitchPT => {
                            if !used_temp_buckets.insert(6u8) {
                                return Err(LoweringError::Unsupported(
                                    "v2:temp-grant-nested-static",
                                ));
                            }
                            parts.push(ResolvedPartSpec::SwitchPT);
                        }
                        _ => {
                            return Err(LoweringError::Unsupported("v2:temp-grant-nested-static"));
                        }
                    }
                }
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:temp-grant-nested-static"));
            }
        }
    }
    if let Some(change) = ability_change {
        parts.push(ResolvedPartSpec::Abilities(change));
    }
    if parts.is_empty() {
        return Err(LoweringError::Unsupported("v2:temp-grant-empty-ability"));
    }
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(parts), duration),
    )));
    Ok(())
}

fn lower_temp_set_subtypes(
    subject: &v2::SubjectRef,
    subtypes: &[String],
    keep_existing: bool,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if subtypes.is_empty() {
        return Err(LoweringError::Unsupported("v2:temp-set-subtypes-empty"));
    }
    let query = lower_subject_to_query(subject, acc, ctx)?;
    let mut creature_subs = BTreeSet::new();
    let mut land_subs = BTreeSet::new();
    let mut artifact_subs = BTreeSet::new();
    let mut enchantment_subs = BTreeSet::new();

    for raw in subtypes {
        if let Some(lt) = LowerCtx::lookup_land_type(raw) {
            land_subs.insert(lt);
        } else if let Some(ct) = ctx.lookup_creature_type(raw) {
            creature_subs.insert(ct);
        } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
            artifact_subs.insert(at);
        } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
            enchantment_subs.insert(et);
        } else {
            return Err(LoweringError::Unsupported("v2:temp-set-subtypes-unknown"));
        }
    }

    let base = TypeChangeSpec {
        land_subtypes: if land_subs.is_empty() {
            SubtypeOperation::Keep
        } else if keep_existing {
            SubtypeOperation::Add(land_subs)
        } else {
            SubtypeOperation::Set(land_subs)
        },
        supertypes: TypeOperation::Keep,
        types: TypeOperation::Keep,
        subtypes: if creature_subs.is_empty() {
            SubtypeOperation::Keep
        } else if keep_existing {
            SubtypeOperation::Add(InstructionSubtypeOperand::Literal(creature_subs))
        } else {
            SubtypeOperation::Set(InstructionSubtypeOperand::Literal(creature_subs))
        },
    };

    let part = if artifact_subs.is_empty() && enchantment_subs.is_empty() {
        ResolvedPartSpec::Type(base)
    } else {
        ResolvedPartSpec::TypeWithSubtypes {
            base,
            artifact_subtypes: if artifact_subs.is_empty() {
                SubtypeOperation::Keep
            } else if keep_existing {
                SubtypeOperation::Add(artifact_subs)
            } else {
                SubtypeOperation::Set(artifact_subs)
            },
            enchantment_subtypes: if enchantment_subs.is_empty() {
                SubtypeOperation::Keep
            } else if keep_existing {
                SubtypeOperation::Add(enchantment_subs)
            } else {
                SubtypeOperation::Set(enchantment_subs)
            },
        }
    };

    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(vec![part]), duration),
    )));
    Ok(())
}

fn selector_allowed_in_temp_static(selector: &PermanentSelector, is_spell_body: bool) -> bool {
    !is_spell_body || selector_allowed_in_spell_temp_static(selector)
}

fn selector_allowed_in_spell_temp_static(selector: &PermanentSelector) -> bool {
    !selector.attached_to_source
        && !selector.exclude_source
        && !matches!(
            selector.controller,
            ControllerSelector::SourceItself
                | ControllerSelector::SelfAtMaxSpeed
                | ControllerSelector::SourcePair
        )
        && !matches!(selector.name, NameFilter::MatchesSourceChosenName)
        && !matches!(
            selector.combat_role,
            Some(CombatSelector::AttackingChosenPlayer)
        )
        && selector
            .any_of
            .iter()
            .all(selector_allowed_in_spell_temp_static)
}

fn lower_blocking_keyword_ignore(kw: v2::KeywordKind) -> Option<BlockingKeywordIgnore> {
    match kw {
        v2::KeywordKind::Landwalk => Some(BlockingKeywordIgnore::Landwalk(None)),
        v2::KeywordKind::Plainswalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Plains)))
        }
        v2::KeywordKind::Islandwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Island)))
        }
        v2::KeywordKind::Swampwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Swamp)))
        }
        v2::KeywordKind::Mountainwalk => Some(BlockingKeywordIgnore::Landwalk(Some(
            BasicLandType::Mountain,
        ))),
        v2::KeywordKind::Forestwalk => {
            Some(BlockingKeywordIgnore::Landwalk(Some(BasicLandType::Forest)))
        }
        v2::KeywordKind::Shadow => Some(BlockingKeywordIgnore::Shadow),
        v2::KeywordKind::Flying => Some(BlockingKeywordIgnore::Flying),
        v2::KeywordKind::Horsemanship => Some(BlockingKeywordIgnore::Horsemanship),
        v2::KeywordKind::Fear => Some(BlockingKeywordIgnore::Fear),
        v2::KeywordKind::Intimidate => Some(BlockingKeywordIgnore::Intimidate),
        _ => None,
    }
}

fn prepare_ignore_keyword_for_blocking(
    subject: &v2::SubjectRef,
    kw: v2::KeywordKind,
    ignore: BlockingKeywordIgnore,
) -> (v2::SubjectRef, BlockingRestriction) {
    if let v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) =
        subject
        && (flt.required_keywords.contains(&kw)
            || flt
                .predicates
                .contains(&v2::FilterPredicate::HasNamedAbility(kw)))
    {
        let mut cleaned = (**flt).clone();
        if kw == v2::KeywordKind::Landwalk {
            cleaned
                .required_keywords
                .retain(|k| *k != v2::KeywordKind::Landwalk);
            cleaned
                .predicates
                .retain(|p| *p != v2::FilterPredicate::HasNamedAbility(v2::KeywordKind::Landwalk));
        }
        return (
            rebuild_group_subject(subject, cleaned),
            BlockingRestriction::BeBlockedIgnoringKeyword(ignore),
        );
    }
    (
        subject.clone(),
        BlockingRestriction::CanBlockIgnoringKeyword(ignore),
    )
}

fn lower_temp_subject_rule(
    subject: &v2::SubjectRef,
    rule: &v2::SubjectStaticRule,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match rule {
        v2::SubjectStaticRule::CopyActivatedAbilities(flt) => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let donor = if *flt == v2::ObjectFilter::default() {
                if !acc.target_set {
                    acc.register_target(
                        BodyTarget::filtered_permanent(ObjectFilter::creature()),
                        v2::TargetCount::Exact(1),
                    )?;
                    ctx.has_object_target = true;
                }
                ObjectQuery::EffectSubject(Box::new(
                    spellwake_engine::program::EffectSubject::TargetObject,
                ))
            } else if flt.zones.is_empty() && !acc.target_set {
                let ef = lower_object_filter(flt, ctx)?;
                acc.register_target(
                    BodyTarget::filtered_permanent(ef),
                    v2::TargetCount::Exact(1),
                )?;
                ctx.has_object_target = true;
                ObjectQuery::EffectSubject(Box::new(
                    spellwake_engine::program::EffectSubject::TargetObject,
                ))
            } else {
                let ef = lower_object_filter(flt, ctx)?;
                ObjectQuery::zone(spellwake_engine::toolbox::QueryZone::Battlefield, ef)
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::InheritAbilitiesFrom {
                        donor: Box::new(donor),
                        scope: spellwake_engine::characteristics::InheritAbilityScope::Activated,
                    }]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::CanAttackWithDefender => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::CanAttackAsThoughNoDefender,
                    )]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::DoesntUntap => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange {
                        doesnt_untap: true,
                        ..AbilityChange::default()
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::MustAttack => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::MustAttackEachCombatIfAble,
                    )]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::CanBlockAdditional(n) => {
            if *n == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:temp-can-block-additional-zero",
                ));
            }
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let parts = (0..*n)
                .map(|_| {
                    ResolvedPartSpec::BlockingRestriction(BlockingRestriction::AdditionalBlock)
                })
                .collect();
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(parts), duration),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::CanBlockAnyNumber => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::CanBlockAnyNumber,
                    )]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::AssignDamageByToughness => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::AssignDamageByToughness,
                    )]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::AssignDamageAsUnblocked => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::AssignDamageAsThoughUnblocked,
                    )]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::AllMustBlock => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::AllDefendingCreaturesMustBlock,
                    )]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::IgnoreKeywordForBlocking(kw) if *kw != v2::KeywordKind::Hexproof => {
            let Some(ignore) = lower_blocking_keyword_ignore(*kw) else {
                return Err(LoweringError::Unsupported(
                    "v2:static-ignore-keyword-for-blocking",
                ));
            };
            let (effective_subject, restriction) =
                prepare_ignore_keyword_for_blocking(subject, *kw, ignore);
            let query = lower_subject_to_query(&effective_subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(restriction)]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::RemoveTypes(mask) => {
            let removed = lower_card_type_set(*mask);
            if removed.is_empty()
                || removed.iter().any(|t| {
                    matches!(
                        t,
                        spellwake_engine::program::CardType::Instant
                            | spellwake_engine::program::CardType::Sorcery
                    )
                })
            {
                return Err(LoweringError::Unsupported("v2:temp-remove-types"));
            }
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Remove(removed),
                        subtypes: SubtypeOperation::Keep,
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::SetSupertypes {
            supertypes,
            keep_existing,
        } => {
            let op = lower_static_supertype_op(
                *supertypes,
                *keep_existing,
                "v2:temp-set-supertypes-empty",
            )?;
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: op,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Keep,
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::LoseAllLandTypes => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Set(BTreeSet::new()),
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Keep,
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::LoseAllCreatureTypes => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Set(InstructionSubtypeOperand::Literal(
                            BTreeSet::new(),
                        )),
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::SetColors {
            colors,
            keep_existing,
        } => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let color_set = lower_color_set(*colors);
            let op = if *keep_existing {
                ColorOperation::Add(color_set)
            } else {
                ColorOperation::Set(color_set)
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Color(op)]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::LoseKeywords(kws) => {
            let mut removed = BTreeSet::new();
            let mut removed_tags = BTreeSet::new();
            let mut remove_all_protection = false;
            let mut remove_all_ward = false;
            let mut remove_all_landwalk = false;
            let mut remove_families = BTreeSet::new();
            for kw in kws {
                if kw.param.is_none() && kw.kind == v2::KeywordKind::Protection {
                    remove_all_protection = true;
                    remove_families.insert(KeywordFamily::Protection);
                    continue;
                }
                if kw.param.is_none() && kw.kind == v2::KeywordKind::Ward {
                    remove_all_ward = true;
                    remove_families.insert(KeywordFamily::Ward);
                    removed_tags.insert(spellwake_engine::program::KeywordTag::Ward);
                    continue;
                }
                if kw.param.is_none() && kw.kind == v2::KeywordKind::Landwalk {
                    remove_all_landwalk = true;
                    remove_families.insert(KeywordFamily::Landwalk);
                    continue;
                }
                match lower_keyword_abilities(kw, ctx) {
                    Ok(abilities) => removed.extend(abilities),
                    Err(err) => {
                        if kw.param.is_none()
                            && let Some(tag) =
                                crate::v2_lowering::filter::lower_keyword_tag(kw.kind)
                        {
                            removed_tags.insert(tag);
                        } else {
                            return Err(err);
                        }
                    }
                }
            }
            if removed.is_empty()
                && removed_tags.is_empty()
                && remove_families.is_empty()
                && !remove_all_protection
                && !remove_all_ward
                && !remove_all_landwalk
            {
                return Err(LoweringError::Unsupported("v2:temp-lose-keywords-empty"));
            }
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange {
                        removed_keywords: removed,
                        removed_keyword_tags: removed_tags,
                        remove_all_protection,
                        remove_all_ward,
                        remove_all_landwalk,
                        remove_families,
                        ..AbilityChange::default()
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::CantHaveOrGainKeywords(kws) => {
            let mut suppressed = BTreeSet::new();
            for kw in kws {
                suppressed.extend(lower_keyword_abilities(kw, ctx)?);
            }
            if suppressed.is_empty() {
                return Err(LoweringError::Unsupported("v2:temp-lose-keywords-empty"));
            }
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange {
                        suppressed_keywords: suppressed,
                        ..AbilityChange::default()
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::AllCreatureTypes => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let all_types: BTreeSet<_> = ctx
                .vocab
                .members()
                .iter()
                .filter_map(|m| ctx.vocab.resolve_label(m))
                .collect();
            if all_types.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:temp-all-creature-types-empty",
                ));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Add(InstructionSubtypeOperand::Literal(
                            all_types,
                        )),
                    })]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::EntersTapped => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::OthersEnterTapped(Box::new(sel)),
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::EntersUntapped => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::EnterUntapped(Box::new(sel)),
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::UntapDuringEachOtherUntap => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::UntapRule {
                        id: ctx.alloc_static_id(),
                        rule: StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(Box::new(sel)),
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::LethalDamageByPower
            if matches!(
                subject,
                v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
                    if is_plain_all_creatures_filter(f)
            ) =>
        {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::DamageRule {
                        id: ctx.alloc_static_id(),
                        rule: StaticDamageRule::LethalUsesPower,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::SubjectStaticRule::IgnoreKeywordForBlocking(v2::KeywordKind::Hexproof) => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::IgnoreOpponentsHexproof {
                            selector: Box::new(sel),
                            include_shroud: false,
                        },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:temp-static-unsupported")),
    }
}

fn is_plain_source_self_selector(sel: &PermanentSelector) -> bool {
    *sel == PermanentSelector {
        controller: ControllerSelector::SourceItself,
        ..PermanentSelector::default()
    }
}

fn is_source_relative_blocking_restriction(br: &BlockingRestriction) -> bool {
    matches!(
        br,
        BlockingRestriction::BlockerPowerAtLeastSource
            | BlockingRestriction::BlockerPowerAtLeastPowerOf(_)
            | BlockingRestriction::CannotBlockSource
            | BlockingRestriction::CannotBlockObject(_)
            | BlockingRestriction::MustBlockSource
            | BlockingRestriction::MustBlockObject(_)
            | BlockingRestriction::CannotBeBlockedBySource
            | BlockingRestriction::CannotBeBlockedByObject(_)
            | BlockingRestriction::CannotAttackSourceController
            | BlockingRestriction::CannotAttackPlayer(_)
    )
}

fn is_literal_static_type_change(tc: &StaticTypeChange) -> bool {
    let sub_ok = matches!(
        &tc.subtypes,
        SubtypeOperation::Keep
            | SubtypeOperation::Remove(_)
            | SubtypeOperation::Add(
                StaticSubtypeOperand::Literal(_) | StaticSubtypeOperand::AllCreatureTypes
            )
            | SubtypeOperation::Set(
                StaticSubtypeOperand::Literal(_) | StaticSubtypeOperand::AllCreatureTypes
            )
    );
    let land_ok = matches!(
        &tc.land_subtypes,
        SubtypeOperation::Keep
            | SubtypeOperation::Remove(_)
            | SubtypeOperation::Add(StaticLandSubtypeOperand::Literal(_))
            | SubtypeOperation::Set(StaticLandSubtypeOperand::Literal(_))
    );
    sub_ok && land_ok
}

fn is_literal_static_color_op(op: &ColorOperation<StaticColorOperand>) -> bool {
    matches!(
        op,
        ColorOperation::Add(StaticColorOperand::Literal(_))
            | ColorOperation::Remove(StaticColorOperand::Literal(_))
            | ColorOperation::Set(StaticColorOperand::Literal(_))
    )
}

fn non_abilities_static_bucket_key(part: &StaticPart) -> Option<u8> {
    match part {
        StaticPart::ControlSourceController => Some(0),
        StaticPart::Text(_) | StaticPart::Names(_) => Some(1),
        StaticPart::Type(_) | StaticPart::TypeWithSubtypes { .. } => Some(2),
        StaticPart::Color(_) => Some(3),
        StaticPart::SetPT(_)
        | StaticPart::SetPower(_)
        | StaticPart::SetToughness(_)
        | StaticPart::SetPTToOwnManaValue => Some(4),
        StaticPart::ModifyPT(_) | StaticPart::ModifyPTPerOwnColor { .. } => Some(5),
        StaticPart::SwitchPT => Some(6),
        _ => None,
    }
}

fn try_merge_ability_change(dst: &mut Option<AbilityChange>, src: AbilityChange) -> bool {
    let Some(existing) = dst.as_mut() else {
        *dst = Some(src);
        return true;
    };
    if existing.removal.is_some()
        || src.removal.is_some()
        || (!existing.granted_keywords.is_empty() && !src.removed_keywords.is_empty())
        || existing.suppressed_activations.is_some()
        || src.suppressed_activations.is_some()
        || (existing.granted_toxic.is_some() && src.granted_toxic.is_some())
    {
        return false;
    }
    existing.granted_keywords.extend(src.granted_keywords);
    existing.removed_keywords.extend(src.removed_keywords);
    existing.suppressed_keywords.extend(src.suppressed_keywords);
    existing.doesnt_untap |= src.doesnt_untap;
    existing.granted_exalted = existing.granted_exalted.saturating_add(src.granted_exalted);
    existing.grants_unblockable |= src.grants_unblockable;
    existing.granted_triggers.extend(src.granted_triggers);
    if existing.granted_toxic.is_none() {
        existing.granted_toxic = src.granted_toxic;
    }
    existing
        .granted_combat_keywords
        .extend(src.granted_combat_keywords);
    true
}

fn permanent_selector_is_transferable(
    sel: &PermanentSelector,
    controller_matches_source: bool,
) -> bool {
    let source_object_independent = !sel.exclude_source
        && !sel.attached_to_source
        && !sel.attached_to_source_permanent
        && !sel.attached_to_source_host
        && !sel.source_has_imprinted_creature
        && !sel.matches_source_entry_type
        && !sel.matches_source_entry_color
        && !sel.paired_with_source
        && sel.station_at.is_none()
        && sel.source_condition.is_none()
        && sel.power_anchor.is_none()
        && !matches!(
            sel.name,
            NameFilter::SharesWithSource
                | NameFilter::DifferentFromSource
                | NameFilter::MatchesSourceChosenName
        )
        && !matches!(
            sel.combat_role,
            Some(
                CombatSelector::BlockingSource
                    | CombatSelector::BlockedBySource
                    | CombatSelector::BlockingOrBlockedBySource
                    | CombatSelector::AttackingEnchantedPlayer
                    | CombatSelector::AttackingChosenPlayer
            )
        )
        && sel
            .any_of
            .iter()
            .all(|branch| permanent_selector_is_transferable(branch, controller_matches_source));
    if !source_object_independent {
        return false;
    }
    if controller_matches_source {
        matches!(
            sel.controller,
            ControllerSelector::Any
                | ControllerSelector::SourceController
                | ControllerSelector::Opponents
                | ControllerSelector::OwnerIsSourceController
                | ControllerSelector::OwnerIsOpponent
        )
    } else {
        sel.controller == ControllerSelector::Any
            && sel.owner.is_none()
            && !sel.while_controlling_own_commander
            && !sel.enchanted_by_controller_aura
            && sel.controlled_creatures_and_typed_tokens.is_none()
            && sel.controller_type_threshold.is_none()
            && sel.devotion_below.is_none()
            && !matches!(sel.combat_role, Some(CombatSelector::AttackingController))
    }
}

fn numeric_expr_is_transferable(expr: &NumericExpression, controller_matches_source: bool) -> bool {
    match expr {
        NumericExpression::Literal(_) => true,
        NumericExpression::ZoneCount { zone, .. } => match zone {
            StaticZone::AllGraveyards | StaticZone::AnyBattlefield => true,
            StaticZone::ControlledBattlefield
            | StaticZone::OwnGraveyard
            | StaticZone::OwnHand
            | StaticZone::OwnExile => controller_matches_source,
            StaticZone::LinkedExile
            | StaticZone::AllExile
            | StaticZone::SourceObject
            | StaticZone::ChosenObject => false,
        },
        NumericExpression::Count { selector, .. } => {
            permanent_selector_is_transferable(selector, controller_matches_source)
        }
        NumericExpression::Add(a, b) => {
            numeric_expr_is_transferable(a, controller_matches_source)
                && numeric_expr_is_transferable(b, controller_matches_source)
        }
        NumericExpression::Scale { expr, .. } | NumericExpression::Cap { expr, .. } => {
            numeric_expr_is_transferable(expr, controller_matches_source)
        }
        NumericExpression::Counters { .. }
        | NumericExpression::ImprintedStat { .. }
        | NumericExpression::PlayerStat(_)
        | NumericExpression::AttachedAurasAndEquipment { .. }
        | NumericExpression::ConditionalBonus { .. }
        | NumericExpression::Eval(_)
        | NumericExpression::PerRecipient(_) => false,
    }
}

fn is_granted_self_ref(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::SelfObject
            | v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
    )
}

fn is_granted_self_static_body(st: &v2::StaticAbility) -> bool {
    match st {
        v2::StaticAbility::GrantKeywords { subject, .. }
        | v2::StaticAbility::ContinuousModifyPT { subject, .. }
        | v2::StaticAbility::SubjectRule { subject, .. }
        | v2::StaticAbility::RemoveAllAbilities { subject, .. }
        | v2::StaticAbility::SetBasePT { subject, .. }
        | v2::StaticAbility::SetCardTypes { subject, .. }
        | v2::StaticAbility::SetSubtypes { subject, .. } => is_granted_self_ref(subject),
        v2::StaticAbility::RuleRestriction {
            subject: Some(subject),
            ..
        } => is_granted_self_ref(subject),
        v2::StaticAbility::Conditional { inner, .. } => is_granted_self_static_body(inner),
        v2::StaticAbility::Compound(parts) => {
            !parts.is_empty() && parts.iter().all(is_granted_self_static_body)
        }
        _ => false,
    }
}

fn normalize_granted_self_static(st: v2::StaticAbility) -> v2::StaticAbility {
    let norm = |s: v2::SubjectRef| {
        if is_granted_self_ref(&s) {
            v2::SubjectRef::SelfObject
        } else {
            s
        }
    };
    match st {
        v2::StaticAbility::GrantKeywords {
            subject,
            keywords,
            condition,
        } => v2::StaticAbility::GrantKeywords {
            subject: norm(subject),
            keywords,
            condition,
        },
        v2::StaticAbility::ContinuousModifyPT {
            subject,
            power,
            toughness,
            grant_keywords,
            scale,
            condition,
        } => v2::StaticAbility::ContinuousModifyPT {
            subject: norm(subject),
            power,
            toughness,
            grant_keywords,
            scale,
            condition,
        },
        v2::StaticAbility::SubjectRule {
            subject,
            rule,
            condition,
        } => v2::StaticAbility::SubjectRule {
            subject: norm(subject),
            rule,
            condition,
        },
        v2::StaticAbility::RuleRestriction {
            subject: Some(subject),
            rule,
            condition,
        } => v2::StaticAbility::RuleRestriction {
            subject: Some(norm(subject)),
            rule,
            condition,
        },
        v2::StaticAbility::RemoveAllAbilities {
            subject,
            except_mana,
        } => v2::StaticAbility::RemoveAllAbilities {
            subject: norm(subject),
            except_mana,
        },
        v2::StaticAbility::SetBasePT {
            subject,
            power,
            toughness,
        } => v2::StaticAbility::SetBasePT {
            subject: norm(subject),
            power,
            toughness,
        },
        v2::StaticAbility::SetCardTypes {
            subject,
            card_types,
            keep_existing,
        } => v2::StaticAbility::SetCardTypes {
            subject: norm(subject),
            card_types,
            keep_existing,
        },
        v2::StaticAbility::SetSubtypes {
            subject,
            subtypes,
            keep_existing,
        } => v2::StaticAbility::SetSubtypes {
            subject: norm(subject),
            subtypes,
            keep_existing,
        },
        v2::StaticAbility::Compound(parts) => v2::StaticAbility::Compound(
            parts
                .into_iter()
                .map(normalize_granted_self_static)
                .collect(),
        ),
        other => other,
    }
}

fn peel_one_static_condition(
    st: &v2::StaticAbility,
) -> Option<(v2::ConditionExpr, v2::StaticAbility)> {
    match st {
        v2::StaticAbility::Conditional { condition, inner } => {
            Some((condition.clone(), inner.as_ref().clone()))
        }
        v2::StaticAbility::GrantKeywords {
            subject,
            keywords,
            condition: Some(cond),
        } => Some((
            cond.clone(),
            v2::StaticAbility::GrantKeywords {
                subject: subject.clone(),
                keywords: keywords.clone(),
                condition: None,
            },
        )),
        v2::StaticAbility::ContinuousModifyPT {
            subject,
            power,
            toughness,
            grant_keywords,
            scale,
            condition: Some(cond),
        } => Some((
            cond.clone(),
            v2::StaticAbility::ContinuousModifyPT {
                subject: subject.clone(),
                power: *power,
                toughness: *toughness,
                grant_keywords: grant_keywords.clone(),
                scale: scale.clone(),
                condition: None,
            },
        )),
        v2::StaticAbility::RuleRestriction {
            subject,
            rule,
            condition: Some(cond),
        } => Some((
            cond.clone(),
            v2::StaticAbility::RuleRestriction {
                subject: subject.clone(),
                rule: rule.clone(),
                condition: None,
            },
        )),
        v2::StaticAbility::SubjectRule {
            subject,
            rule,
            condition: Some(cond),
        } => Some((
            cond.clone(),
            v2::StaticAbility::SubjectRule {
                subject: subject.clone(),
                rule: rule.clone(),
                condition: None,
            },
        )),
        _ => None,
    }
}

fn refine_selector_with_recipient_condition(
    sel: &mut PermanentSelector,
    cond: &v2::ConditionExpr,
) -> bool {
    match cond {
        v2::ConditionExpr::And(a, b) => {
            refine_selector_with_recipient_condition(sel, a)
                && refine_selector_with_recipient_condition(sel, b)
        }
        v2::ConditionExpr::SubjectState { subject, state } if is_granted_self_ref(subject) => {
            match state {
                v2::ObjectStateKind::Untapped => {
                    if sel.requires_tapped {
                        return false;
                    }
                    sel.requires_untapped = true;
                    true
                }
                v2::ObjectStateKind::Tapped => {
                    if sel.requires_untapped {
                        return false;
                    }
                    sel.requires_tapped = true;
                    true
                }
                v2::ObjectStateKind::Attacking => {
                    if sel.combat_role.is_some()
                        && sel.combat_role != Some(CombatSelector::Attacking)
                    {
                        return false;
                    }
                    sel.combat_role = Some(CombatSelector::Attacking);
                    true
                }
                v2::ObjectStateKind::Blocking => {
                    if sel.combat_role.is_some()
                        && sel.combat_role != Some(CombatSelector::Blocking)
                    {
                        return false;
                    }
                    sel.combat_role = Some(CombatSelector::Blocking);
                    true
                }
                v2::ObjectStateKind::Blocked => {
                    if sel.combat_role.is_some() && sel.combat_role != Some(CombatSelector::Blocked)
                    {
                        return false;
                    }
                    sel.combat_role = Some(CombatSelector::Blocked);
                    true
                }
                v2::ObjectStateKind::Unblocked => {
                    if sel.combat_role.is_some()
                        && sel.combat_role != Some(CombatSelector::Unblocked)
                    {
                        return false;
                    }
                    sel.combat_role = Some(CombatSelector::Unblocked);
                    true
                }
                v2::ObjectStateKind::Enchanted => {
                    if sel.forbids_enchanted {
                        return false;
                    }
                    sel.requires_enchanted = true;
                    true
                }
                v2::ObjectStateKind::Equipped => {
                    if sel.forbids_equipped {
                        return false;
                    }
                    sel.equipped_by_at_least = sel.equipped_by_at_least.max(1);
                    true
                }
                v2::ObjectStateKind::Modified => {
                    sel.requires_modified = true;
                    true
                }
                v2::ObjectStateKind::FaceDown => {
                    if sel.face_down == Some(false) {
                        return false;
                    }
                    sel.face_down = Some(true);
                    true
                }
                v2::ObjectStateKind::Monstrous => {
                    sel.monstrous = true;
                    true
                }
                v2::ObjectStateKind::Saddled => {
                    sel.saddled = true;
                    true
                }
                _ => false,
            }
        }
        v2::ConditionExpr::Not(inner) => match inner.as_ref() {
            v2::ConditionExpr::SubjectState { subject, state } if is_granted_self_ref(subject) => {
                match state {
                    v2::ObjectStateKind::Tapped => {
                        if sel.requires_tapped {
                            return false;
                        }
                        sel.requires_untapped = true;
                        true
                    }
                    v2::ObjectStateKind::Untapped => {
                        if sel.requires_untapped {
                            return false;
                        }
                        sel.requires_tapped = true;
                        true
                    }
                    v2::ObjectStateKind::Attacking => {
                        if sel.combat_role.is_some()
                            && sel.combat_role != Some(CombatSelector::NotAttacking)
                        {
                            return false;
                        }
                        sel.combat_role = Some(CombatSelector::NotAttacking);
                        true
                    }
                    v2::ObjectStateKind::Enchanted => {
                        if sel.requires_enchanted {
                            return false;
                        }
                        sel.forbids_enchanted = true;
                        true
                    }
                    v2::ObjectStateKind::Equipped => {
                        if sel.equipped_by_at_least > 0 {
                            return false;
                        }
                        sel.forbids_equipped = true;
                        true
                    }
                    v2::ObjectStateKind::FaceDown => {
                        if sel.face_down == Some(true) {
                            return false;
                        }
                        sel.face_down = Some(false);
                        true
                    }
                    _ => false,
                }
            }
            v2::ConditionExpr::SubjectCheck { subject, kind } if is_granted_self_ref(subject) => {
                match kind {
                    v2::SubjectConditionKind::HasCounters(None | Some(v2::CounterKind::Any)) => {
                        if sel.any_counter {
                            return false;
                        }
                        sel.without_counters = true;
                        true
                    }
                    v2::SubjectConditionKind::HasCounters(Some(ck)) => {
                        let Ok(ek) = lower_counter_kind(ck) else {
                            return false;
                        };
                        if !ek.is_permanent()
                            || sel.required_counter_kind == Some(ek)
                            || (sel.forbidden_counter_kind.is_some()
                                && sel.forbidden_counter_kind != Some(ek))
                        {
                            return false;
                        }
                        sel.forbidden_counter_kind = Some(ek);
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        },
        v2::ConditionExpr::SubjectCheck { subject, kind } if is_granted_self_ref(subject) => {
            match kind {
                v2::SubjectConditionKind::EnteredThisTurn => {
                    sel.entered_this_turn = true;
                    true
                }
                v2::SubjectConditionKind::HasCounters(None | Some(v2::CounterKind::Any)) => {
                    if sel.without_counters {
                        return false;
                    }
                    sel.any_counter = true;
                    true
                }
                v2::SubjectConditionKind::HasCounters(Some(v2::CounterKind::PlusOnePlusOne)) => {
                    if sel.without_counters {
                        return false;
                    }
                    sel.minimum_plus_one_counters = sel.minimum_plus_one_counters.max(1);
                    true
                }
                v2::SubjectConditionKind::HasCounters(Some(v2::CounterKind::MinusOneMinusOne)) => {
                    if sel.without_counters {
                        return false;
                    }
                    sel.minus_one_counter = true;
                    true
                }
                v2::SubjectConditionKind::HasCounters(Some(ck)) => {
                    let Ok(ek) = lower_counter_kind(ck) else {
                        return false;
                    };
                    if !ek.is_permanent()
                        || sel.without_counters
                        || sel.forbidden_counter_kind == Some(ek)
                        || (sel.required_counter_kind.is_some()
                            && sel.required_counter_kind != Some(ek))
                    {
                        return false;
                    }
                    sel.required_counter_kind = Some(ek);
                    true
                }
                _ => false,
            }
        }
        _ => false,
    }
}

fn peel_recipient_conditional_static(
    st: &v2::StaticAbility,
    base_selector: &PermanentSelector,
) -> Option<(PermanentSelector, v2::StaticAbility)> {
    if !is_granted_self_static_body(st) {
        return None;
    }
    let mut refined = base_selector.clone();
    let mut current = st.clone();
    let mut peeled_any = false;
    while let Some((cond, next_inner)) = peel_one_static_condition(&current) {
        if !refine_selector_with_recipient_condition(&mut refined, &cond) {
            return None;
        }
        current = next_inner;
        peeled_any = true;
    }
    peeled_any.then(|| (refined, normalize_granted_self_static(current)))
}

fn lower_grant_ability_into_program(
    subject: &v2::SubjectRef,
    face: &v2::CompiledFaceV2,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    // "Colorless spells you cast from your hand with mana value N or greater have 'Cascade, ...'" (Zhulodok, Void Gorger)
    if let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) = subject
        && f.any_spell
        && f.color_arity == Some(spellwake_oracle_compiler::ast::ColorArity::Colorless)
        && f.controller == Some(ControllerRelation::You)
        && f.owner.is_none()
        && f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
        && !f.any_permanent
        && !f.any_card
        && !f.is_ability
        && matches!(
            f.zones.as_slice(),
            [v2::ZoneRef {
                zone: v2::ZoneKind::Hand,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            }]
        )
        && let [
            v2::StatBound {
                stat: spellwake_oracle_compiler::ast::StatKind::ManaValue,
                op: spellwake_oracle_compiler::ast::CompareOp::Ge,
                value,
            },
        ] = f.stat_bounds.as_slice()
        && let v2::ValueExpr::Const(min_mv) = value.as_ref()
        && *min_mv >= 0
        && let Ok(minimum_mana_value) = u16::try_from(*min_mv)
        && face.is_ok()
        && face.abilities.is_empty()
        && face.spell_effects.is_empty()
        && face.statics.is_empty()
        && face.replacements.is_empty()
        && !face.keywords.is_empty()
        && face
            .keywords
            .iter()
            .all(|kw| kw.kind == v2::KeywordKind::Cascade && kw.param.is_none())
        && let Ok(raw_count) = u8::try_from(face.keywords.len())
        && let Some(count) = NonZeroU8::new(raw_count)
    {
        let cond = lower_opt_static_cond(condition, ctx)?;
        return push_static_ability(
            program,
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::ColorlessHandSpellsHaveCascade {
                    minimum_mana_value,
                    count,
                },
            },
            cond,
        );
    }

    let selector = lower_subject_to_permanent_selector(subject, ctx)?;
    if face.is_ok()
        && face.spell_effects.is_empty()
        && face.replacements.is_empty()
        && !face.statics.is_empty()
    {
        let mut peeled = Vec::new();
        let mut remaining_statics = Vec::new();
        for st in &face.statics {
            if let Some(pair) = peel_recipient_conditional_static(st, &selector) {
                peeled.push(pair);
            } else {
                remaining_statics.push(st.clone());
            }
        }
        if !peeled.is_empty() {
            for (refined_sel, inner_st) in peeled {
                let sub_face = v2::CompiledFaceV2 {
                    name: face.name.clone(),
                    type_line: face.type_line.clone(),
                    keywords: Vec::new(),
                    abilities: Vec::new(),
                    spell_effects: Vec::new(),
                    statics: vec![inner_st],
                    replacements: Vec::new(),
                    cleave_unbracketed_effects: Vec::new(),
                    errors: Vec::new(),
                };
                lower_granted_face_into_selector(refined_sel, &sub_face, condition, program, ctx)?;
            }
            if !face.keywords.is_empty()
                || !face.abilities.is_empty()
                || !remaining_statics.is_empty()
            {
                let remaining_face = v2::CompiledFaceV2 {
                    name: face.name.clone(),
                    type_line: face.type_line.clone(),
                    keywords: face.keywords.clone(),
                    abilities: face.abilities.clone(),
                    spell_effects: Vec::new(),
                    statics: remaining_statics,
                    replacements: Vec::new(),
                    cleave_unbracketed_effects: Vec::new(),
                    errors: Vec::new(),
                };
                lower_granted_face_into_selector(
                    selector,
                    &remaining_face,
                    condition,
                    program,
                    ctx,
                )?;
            }
            return Ok(());
        }
    }
    lower_granted_face_into_selector(selector, face, condition, program, ctx)
}

fn is_transferable_self_static_part(part: &StaticPart, ctrl_matches: bool) -> bool {
    match part {
        StaticPart::BlockingRestriction(br) => !is_source_relative_blocking_restriction(br),
        StaticPart::GrantTrigger(_)
        | StaticPart::GrantActivated(_)
        | StaticPart::GrantActivatedRestricted { .. }
        | StaticPart::GrantLoyalty { .. }
        | StaticPart::GrantAnyColorMana
        | StaticPart::GrantFixedColorMana(_)
        | StaticPart::GrantMana(_)
        | StaticPart::GrantSubtypeProtection {
            types: StaticSubtypeOperand::Literal(_),
            ..
        }
        | StaticPart::GrantRestriction(_)
        | StaticPart::Names(NameOperation::Set(StaticNameOperand::Literal(_)))
        | StaticPart::Abilities(_)
        | StaticPart::SetPTToOwnManaValue
        | StaticPart::SwitchPT
        | StaticPart::ModifyPTPerOwnColor { .. } => true,
        StaticPart::SetPT(pair) | StaticPart::ModifyPT(pair) => {
            numeric_expr_is_transferable(&pair.power, ctrl_matches)
                && numeric_expr_is_transferable(&pair.toughness, ctrl_matches)
        }
        StaticPart::SetPower(expr) | StaticPart::SetToughness(expr) => {
            numeric_expr_is_transferable(expr, ctrl_matches)
        }
        StaticPart::Color(op) => is_literal_static_color_op(op),
        StaticPart::Type(tc) => is_literal_static_type_change(tc),
        StaticPart::TypeWithSubtypes { base, .. } => is_literal_static_type_change(base),
        _ => false,
    }
}

pub(crate) fn is_grantable_static_ability(ability: &StaticContinuousAbility) -> bool {
    match ability {
        StaticContinuousAbility::Battlefield { parts, .. } => {
            !parts.0.is_empty()
                && parts.0.iter().all(|part| {
                    part.bucket() >= CharacteristicBucket::Abilities
                        && !matches!(part, StaticPart::GrantStatic(_))
                })
        }
        StaticContinuousAbility::CostModifier { .. }
        | StaticContinuousAbility::CastPermission { .. }
        | StaticContinuousAbility::DrawRule { .. }
        | StaticContinuousAbility::DamageRule { .. }
        | StaticContinuousAbility::UntapRule { .. }
        | StaticContinuousAbility::Restriction { .. }
        | StaticContinuousAbility::Modifier { .. }
        | StaticContinuousAbility::EventReplacement { .. }
        | StaticContinuousAbility::ManaReplacement { .. }
        | StaticContinuousAbility::ZoneEntryProhibition { .. }
        | StaticContinuousAbility::PlayerKeywordGrant { .. }
        | StaticContinuousAbility::ControlChangeProhibition { .. }
        | StaticContinuousAbility::IgnoreOpponentsPlayerHexproof { .. }
        | StaticContinuousAbility::ManaSpendConversion { .. }
        | StaticContinuousAbility::IgnorableStatic { .. }
        | StaticContinuousAbility::AsBecomesAttachedChoice { .. }
        | StaticContinuousAbility::AdditionalVotes { .. }
        | StaticContinuousAbility::CombatTargetRule { .. }
        | StaticContinuousAbility::FlexibleCombatDamage { .. }
        | StaticContinuousAbility::MustTargetFilter { .. }
        | StaticContinuousAbility::OpponentEffectProhibition { .. }
        | StaticContinuousAbility::CountersRemainOnZoneChange { .. }
        | StaticContinuousAbility::CostSacrificeRestriction { .. }
        | StaticContinuousAbility::CastTargetRestriction { .. } => true,
        StaticContinuousAbility::CharacteristicDefining { .. }
        | StaticContinuousAbility::CommandZoneActive { .. }
        | StaticContinuousAbility::Companion { .. }
        | StaticContinuousAbility::DeckMaxCopies { .. }
        | StaticContinuousAbility::AlternativePowerCost { .. }
        | StaticContinuousAbility::PayLifeAsManaAbility { .. }
        | StaticContinuousAbility::GraveyardCountAsNamed { .. } => false,
    }
}

fn lower_granted_face_into_selector(
    selector: PermanentSelector,
    face: &v2::CompiledFaceV2,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let (granted, activated_restricted) = lower_granted_face_with_restrictions(face, ctx)?;
    if !granted.static_conditions.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:granted:auxiliary-program-state",
        ));
    }
    let mut parts = Vec::new();
    let mut used_buckets = BTreeSet::new();
    let mut extra_statics: Vec<StaticContinuousAbility> = Vec::new();
    let mut ability_change = if granted.keywords.is_empty() {
        None
    } else {
        Some(AbilityChange::grant_keywords(granted.keywords))
    };

    for trig in granted.triggered {
        parts.push(StaticPart::GrantTrigger(Box::new(trig)));
    }
    for mut act in granted.activated {
        // Engine validation requires `ability.id.0 == 0` for `StaticPart::GrantActivated`.
        act.id = ActivatedAbilityId(0);
        parts.push(StaticPart::GrantActivated(Box::new(act)));
    }
    for mut entry in activated_restricted {
        entry.ability.id = ActivatedAbilityId(0);
        parts.push(StaticPart::GrantActivatedRestricted {
            ability: Box::new(entry.ability),
            restriction: entry.restriction.map(Box::new),
            extra_costs: entry.extra_costs,
            hybrid_symbols: entry.hybrid_symbols,
            cost_reduction: entry.cost_reduction.map(Box::new),
        });
    }
    for mana_ab in granted.mana {
        parts.push(StaticPart::GrantMana(Box::new(mana_ab.output)));
    }
    for zr in granted.zone_replacements {
        parts.push(StaticPart::GrantZoneReplacement(Box::new(zr)));
    }
    for st in granted.statics {
        match st {
            StaticContinuousAbility::Restriction { rule, .. } => {
                parts.push(StaticPart::GrantRestriction(Box::new(rule)));
            }
            StaticContinuousAbility::UntapRule {
                rule: StaticUntapRule::SourceSkipsUntap,
                ..
            } => {
                let change = ability_change.get_or_insert_with(AbilityChange::default);
                change.doesnt_untap = true;
            }
            StaticContinuousAbility::UntapRule {
                rule: StaticUntapRule::UntapDuringOtherPlayersUntap,
                ..
            } => {
                extra_statics.push(StaticContinuousAbility::UntapRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(Box::new(
                        selector.clone(),
                    )),
                });
            }
            StaticContinuousAbility::Battlefield {
                id,
                selector: inner_sel,
                parts: StaticParts(inner_parts),
            } if is_plain_source_self_selector(&inner_sel) => {
                let ctrl_matches = selector.controller == ControllerSelector::SourceController;
                if !inner_parts
                    .iter()
                    .all(|p| is_transferable_self_static_part(p, ctrl_matches))
                {
                    let nested = StaticContinuousAbility::Battlefield {
                        id,
                        selector: inner_sel,
                        parts: StaticParts(inner_parts),
                    };
                    if is_grantable_static_ability(&nested) {
                        parts.push(StaticPart::GrantStatic(Box::new(nested)));
                        continue;
                    }
                    return Err(LoweringError::Unsupported("v2:static-grant-nested-static"));
                }
                for inner_part in inner_parts {
                    let transferred = match inner_part {
                        StaticPart::BlockingRestriction(br)
                            if !is_source_relative_blocking_restriction(&br) =>
                        {
                            StaticPart::BlockingRestriction(br)
                        }
                        StaticPart::GrantTrigger(trig) => StaticPart::GrantTrigger(trig),
                        StaticPart::GrantActivated(mut act) => {
                            act.id = ActivatedAbilityId(0);
                            StaticPart::GrantActivated(act)
                        }
                        StaticPart::GrantActivatedRestricted {
                            mut ability,
                            restriction,
                            extra_costs,
                            hybrid_symbols,
                            cost_reduction,
                        } => {
                            ability.id = ActivatedAbilityId(0);
                            StaticPart::GrantActivatedRestricted {
                                ability,
                                restriction,
                                extra_costs,
                                hybrid_symbols,
                                cost_reduction,
                            }
                        }
                        StaticPart::GrantLoyalty {
                            mut ability,
                            loyalty,
                            variable_loyalty,
                        } => {
                            ability.id = ActivatedAbilityId(0);
                            StaticPart::GrantLoyalty {
                                ability,
                                loyalty,
                                variable_loyalty,
                            }
                        }
                        StaticPart::GrantAnyColorMana => StaticPart::GrantAnyColorMana,
                        StaticPart::GrantFixedColorMana(mt) => StaticPart::GrantFixedColorMana(mt),
                        StaticPart::GrantMana(out) => StaticPart::GrantMana(out),
                        StaticPart::GrantSubtypeProtection {
                            types: StaticSubtypeOperand::Literal(subs),
                            creatures_only,
                        } => StaticPart::GrantSubtypeProtection {
                            types: StaticSubtypeOperand::Literal(subs),
                            creatures_only,
                        },
                        StaticPart::GrantRestriction(r) => StaticPart::GrantRestriction(r),
                        StaticPart::Names(NameOperation::Set(StaticNameOperand::Literal(
                            names,
                        ))) => {
                            StaticPart::Names(NameOperation::Set(StaticNameOperand::Literal(names)))
                        }
                        StaticPart::Abilities(change) => {
                            if !try_merge_ability_change(&mut ability_change, change.clone()) {
                                extra_statics.push(StaticContinuousAbility::Battlefield {
                                    id: ctx.alloc_static_id(),
                                    selector: selector.clone(),
                                    parts: StaticParts(vec![StaticPart::Abilities(change)]),
                                });
                            }
                            continue;
                        }
                        StaticPart::SetPTToOwnManaValue => StaticPart::SetPTToOwnManaValue,
                        StaticPart::SwitchPT => StaticPart::SwitchPT,
                        StaticPart::ModifyPTPerOwnColor {
                            power,
                            toughness,
                            per_attached_equipment,
                        } => StaticPart::ModifyPTPerOwnColor {
                            power,
                            toughness,
                            per_attached_equipment,
                        },
                        StaticPart::SetPT(pair)
                            if numeric_expr_is_transferable(&pair.power, ctrl_matches)
                                && numeric_expr_is_transferable(&pair.toughness, ctrl_matches) =>
                        {
                            StaticPart::SetPT(pair)
                        }
                        StaticPart::ModifyPT(pair)
                            if numeric_expr_is_transferable(&pair.power, ctrl_matches)
                                && numeric_expr_is_transferable(&pair.toughness, ctrl_matches) =>
                        {
                            StaticPart::ModifyPT(pair)
                        }
                        StaticPart::SetPower(expr)
                            if numeric_expr_is_transferable(&expr, ctrl_matches) =>
                        {
                            StaticPart::SetPower(expr)
                        }
                        StaticPart::SetToughness(expr)
                            if numeric_expr_is_transferable(&expr, ctrl_matches) =>
                        {
                            StaticPart::SetToughness(expr)
                        }
                        StaticPart::Color(op) if is_literal_static_color_op(&op) => {
                            StaticPart::Color(op)
                        }
                        StaticPart::Type(tc) if is_literal_static_type_change(&tc) => {
                            StaticPart::Type(tc)
                        }
                        StaticPart::TypeWithSubtypes {
                            base,
                            artifact_subtypes,
                            enchantment_subtypes,
                        } if is_literal_static_type_change(&base) => StaticPart::TypeWithSubtypes {
                            base,
                            artifact_subtypes,
                            enchantment_subtypes,
                        },
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-grant-nested-static",
                            ));
                        }
                    };
                    if let Some(bucket_key) = non_abilities_static_bucket_key(&transferred) {
                        if used_buckets.insert(bucket_key) {
                            parts.push(transferred);
                        } else {
                            extra_statics.push(StaticContinuousAbility::Battlefield {
                                id: ctx.alloc_static_id(),
                                selector: selector.clone(),
                                parts: StaticParts(vec![transferred]),
                            });
                        }
                    } else {
                        parts.push(transferred);
                    }
                }
            }
            _ if is_plain_source_self_selector(&selector) => {
                extra_statics.push(st);
            }
            StaticContinuousAbility::DamageRule {
                id,
                rule:
                    StaticDamageRule::ModifyDamage {
                        source,
                        source_controller: PlayerRelation::AnyParticipant,
                        recipient,
                        kind,
                        op,
                    },
            } if selector.attached_to_source
                && (recipient == StaticDamageRecipient::SelfObject
                    || source == Some(ObjectFilter::self_object())) =>
            {
                let host_filter = if selector
                    .required_types
                    .contains(&spellwake_engine::program::CardType::Creature)
                {
                    ObjectFilter::creature().attached_to_self()
                } else {
                    ObjectFilter::any().attached_to_self()
                };
                let mapped_source = match source {
                    Some(f) if f == ObjectFilter::self_object() => Some(host_filter),
                    other => other,
                };
                let mapped_recipient = match recipient {
                    StaticDamageRecipient::SelfObject => StaticDamageRecipient::AttachedHost,
                    other => other,
                };
                extra_statics.push(StaticContinuousAbility::DamageRule {
                    id,
                    rule: StaticDamageRule::ModifyDamage {
                        source: mapped_source,
                        source_controller: PlayerRelation::AnyParticipant,
                        recipient: mapped_recipient,
                        kind,
                        op,
                    },
                });
            }
            other if is_grantable_static_ability(&other) => {
                parts.push(StaticPart::GrantStatic(Box::new(other)));
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:static-grant-nested-static"));
            }
        }
    }

    if let Some(change) = ability_change {
        parts.push(StaticPart::Abilities(change));
    }

    if parts.is_empty() && extra_statics.is_empty() {
        return Err(LoweringError::Unsupported("v2:static-grant-empty-ability"));
    }

    let cond = lower_opt_static_cond(condition, ctx)?;
    if !parts.is_empty() {
        push_static_ability(
            program,
            StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector,
                parts: StaticParts(parts),
            },
            cond.clone(),
        )?;
    }
    for extra in extra_statics {
        push_static_ability(program, extra, cond.clone())?;
    }
    Ok(())
}

fn is_wubrg_mana_cost(delta: &v2::ManaCost) -> bool {
    if delta.symbols.len() != 5 {
        return false;
    }
    let (mut w, mut u, mut b, mut r, mut g) = (false, false, false, false, false);
    for sym in &delta.symbols {
        match sym {
            v2::ManaSymbol::White => w = true,
            v2::ManaSymbol::Blue => u = true,
            v2::ManaSymbol::Black => b = true,
            v2::ManaSymbol::Red => r = true,
            v2::ManaSymbol::Green => g = true,
            _ => return false,
        }
    }
    w && u && b && r && g
}

fn is_chosen_creature_type_you_spell_filter(subject: &v2::ObjectFilter) -> bool {
    let mut expected = v2::ObjectFilter {
        controller: Some(ControllerRelation::You),
        predicates: vec![v2::FilterPredicate::OfChosenCreatureType],
        ..Default::default()
    };
    if subject == &expected {
        return true;
    }
    expected.any_spell = true;
    subject == &expected
}

fn is_bare_named_self_filter(filter: &v2::ObjectFilter) -> bool {
    let expected = v2::ObjectFilter {
        predicates: vec![v2::FilterPredicate::NamedSelf],
        ..Default::default()
    };
    filter == &expected
}

fn lower_cast_keyword_cost_kind(kw: v2::KeywordKind) -> Option<CastKeywordCostKind> {
    match kw {
        v2::KeywordKind::Dash => Some(CastKeywordCostKind::Dash),
        v2::KeywordKind::Blitz => Some(CastKeywordCostKind::Blitz),
        v2::KeywordKind::Warp => Some(CastKeywordCostKind::Warp),
        v2::KeywordKind::Flashback => Some(CastKeywordCostKind::Flashback),
        v2::KeywordKind::Buyback => Some(CastKeywordCostKind::Buyback),
        v2::KeywordKind::Bestow => Some(CastKeywordCostKind::Bestow),
        v2::KeywordKind::Evoke => Some(CastKeywordCostKind::Evoke),
        v2::KeywordKind::Mutate => Some(CastKeywordCostKind::Mutate),
        v2::KeywordKind::Escape => Some(CastKeywordCostKind::Escape),
        v2::KeywordKind::Foretell => Some(CastKeywordCostKind::Foretell),
        v2::KeywordKind::Madness => Some(CastKeywordCostKind::Madness),
        v2::KeywordKind::Kicker => Some(CastKeywordCostKind::Kicker),
        v2::KeywordKind::Spectacle => Some(CastKeywordCostKind::Spectacle),
        v2::KeywordKind::Prowl => Some(CastKeywordCostKind::Prowl),
        v2::KeywordKind::Surge => Some(CastKeywordCostKind::Surge),
        _ => None,
    }
}

fn is_pure_keyword_cast_cost_filter(flt: &v2::ObjectFilter) -> Option<CastKeywordCostKind> {
    if !flt.any_spell
        || flt.required_keywords.len() != 1
        || flt.keywords_match_any
        || !flt.all_types.is_empty()
        || !flt.any_types.is_empty()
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
        || !flt.forbidden_keywords.is_empty()
        || !flt.stat_bounds.is_empty()
        || !flt.flags.is_empty()
        || !flt.predicates.is_empty()
        || flt.any_permanent
        || flt.any_card
        || flt.is_ability
    {
        return None;
    }
    lower_cast_keyword_cost_kind(flt.required_keywords[0])
}

fn lower_cost_scale_value_expr(
    scale_expr: &v2::ValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    if let v2::ValueExpr::Count(flt) = scale_expr
        && let Some(pos) = flt.predicates.iter().position(|p| {
            matches!(
                p,
                v2::FilterPredicate::SharesPropertyWith {
                    property: v2::SharedProperty::ManaValue,
                    reference,
                    negated: true,
                } if matches!(reference.as_ref(), v2::SubjectRef::Each(inner) if inner.is_empty())
            )
        })
    {
        let mut cleaned = flt.as_ref().clone();
        cleaned.predicates.remove(pos);
        let zone = match cleaned.zones.as_slice() {
            [] => ValueZone::Battlefield,
            [zr] => match (zr.zone, zr.owner) {
                (v2::ZoneKind::Graveyard, v2::ZoneOwner::You | v2::ZoneOwner::Default) => {
                    ValueZone::Graveyard(ResolvingPlayer::Controller)
                }
                (
                    v2::ZoneKind::Graveyard,
                    v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer,
                ) => ValueZone::AllGraveyards,
                (v2::ZoneKind::Exile, v2::ZoneOwner::You) => {
                    ValueZone::Exile(Some(ResolvingPlayer::Controller))
                }
                (
                    v2::ZoneKind::Exile,
                    v2::ZoneOwner::Default
                    | v2::ZoneOwner::Any
                    | v2::ZoneOwner::All
                    | v2::ZoneOwner::EachPlayer,
                ) => ValueZone::Exile(None),
                (v2::ZoneKind::Hand, v2::ZoneOwner::You | v2::ZoneOwner::Default) => {
                    ValueZone::Hand(ResolvingPlayer::Controller)
                }
                (v2::ZoneKind::Battlefield, _) => ValueZone::Battlefield,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-cost-distinct-mv-zone",
                    ));
                }
            },
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-cost-distinct-mv-zone",
                ));
            }
        };
        cleaned.zones.clear();
        let ef = lower_object_filter(&cleaned, ctx)?;
        return Ok(EngineValueExpr::PlayerStat(
            PlayerStatExpr::DistinctManaValuesMatching {
                zone,
                filter: Box::new(ef),
            },
        ));
    }
    lower_value_expr(scale_expr, ctx)
}

#[allow(clippy::too_many_arguments)]
fn lower_cost_modifier_into_program(
    subject: &v2::ObjectFilter,
    self_spell: bool,
    delta: &v2::ManaCost,
    less: bool,
    scale: Option<&v2::ValueExpr>,
    min_mana: Option<u8>,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if min_mana.is_some() {
        return Err(LoweringError::Unsupported(
            "v2:static-cost-modifier-min-mana",
        ));
    }

    let mut self_target_filter: Option<v2::ObjectFilter> = None;
    let mut self_from_zone = SpellCastZoneFilter::Any;
    let is_self_cost_mod = if self_spell {
        let bare_self_spell = *subject == v2::ObjectFilter::default()
            || is_bare_any_spell(subject)
            || is_bare_named_self_filter(subject)
            || *subject
                == (v2::ObjectFilter {
                    any_spell: true,
                    predicates: vec![v2::FilterPredicate::NamedSelf],
                    ..Default::default()
                });
        if !bare_self_spell {
            let mut stripped = subject.clone();
            stripped
                .predicates
                .retain(|p| !matches!(p, v2::FilterPredicate::NamedSelf));
            if let [v2::FilterPredicate::TargetsSubject(tgt)] = stripped.predicates.as_slice() {
                let mut rest = stripped.clone();
                rest.predicates.clear();
                let rest_ok = rest == v2::ObjectFilter::default() || is_bare_any_spell(&rest);
                if rest_ok
                    && let v2::SubjectRef::All(tf)
                    | v2::SubjectRef::Each(tf)
                    | v2::SubjectRef::Group(tf) = tgt.as_ref()
                {
                    self_target_filter = Some(tf.as_ref().clone());
                }
            }
            if self_target_filter.is_none()
                && stripped.predicates.is_empty()
                && let [zr] = stripped.zones.as_slice()
                && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
            {
                let mut rest = stripped.clone();
                rest.zones.clear();
                if rest == v2::ObjectFilter::default() || is_bare_any_spell(&rest) {
                    self_from_zone = match zr.zone {
                        v2::ZoneKind::Graveyard => SpellCastZoneFilter::Graveyard,
                        v2::ZoneKind::Hand => SpellCastZoneFilter::Hand,
                        v2::ZoneKind::Exile => SpellCastZoneFilter::Exile,
                        v2::ZoneKind::Library => SpellCastZoneFilter::OwnLibrary,
                        v2::ZoneKind::CommandZone => {
                            SpellCastZoneFilter::ZoneMask(SpellCastZoneFilter::ZONE_COMMAND)
                        }
                        _ => SpellCastZoneFilter::Any,
                    };
                }
            }
            if self_target_filter.is_none() && self_from_zone == SpellCastZoneFilter::Any {
                return Err(LoweringError::Unsupported(
                    "v2:static-self-cost-modifier-filtered",
                ));
            }
        }
        true
    } else if matches!(program.kind, ProgramKind::Spell(_)) {
        return Err(LoweringError::Unsupported(
            "v2:static-spell-cost-modifier-non-self",
        ));
    } else {
        false
    };

    if is_self_cost_mod {
        if !less {
            if self_from_zone != SpellCastZoneFilter::Any {
                return Err(LoweringError::Unsupported(
                    "v2:static-self-cost-modifier-filtered",
                ));
            }
            if self_target_filter.is_none()
                && matches!(scale, Some(v2::ValueExpr::TargetsBeyondFirst))
                && condition.is_none()
                && program.per_extra_target_cost.is_none()
            {
                let valid_kind = match &program.kind {
                    ProgramKind::Spell(_) => !program.has_type(CardType::Land),
                    ProgramKind::Permanent(perm) => {
                        perm.casting_cost.is_some() && !program.has_type(CardType::Land)
                    }
                };
                if !valid_kind {
                    return Err(LoweringError::Unsupported("v2:static-self-cost-increase"));
                }
                let mana = lower_v2_fixed_mana_cost(delta)
                    .map_err(|_| LoweringError::Unsupported("v2:static-self-cost-increase"))?;
                if mana.total() == RulesInteger::from(0) {
                    return Err(LoweringError::Unsupported("v2:static-self-cost-increase"));
                }
                program.per_extra_target_cost = Some(mana);
                return Ok(());
            }
            if let Ok(generic_u8) =
                lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")
                && generic_u8 > 0
            {
                let amount = match scale {
                    None => EngineValueExpr::Literal(RulesInteger::from(i64::from(generic_u8))),
                    Some(scale_expr) => {
                        let mut ve = lower_cost_scale_value_expr(scale_expr, ctx)?;
                        if !ve.is_world_evaluable() {
                            return Err(LoweringError::Unsupported(
                                "v2:static-self-cost-scale-nonworld",
                            ));
                        }
                        if generic_u8 > 1 {
                            ve = EngineValueExpr::Scale {
                                expr: Box::new(ve),
                                factor: RulesInteger::from(i64::from(generic_u8)),
                            };
                        }
                        ve
                    }
                };
                if let Some(tf) = self_target_filter {
                    if condition.is_some() {
                        return Err(LoweringError::Unsupported(
                            "v2:static-self-cost-modifier-filtered",
                        ));
                    }
                    let ef = lower_object_filter(&tf, ctx)?;
                    program.cast_reductions.push(CastReduction::Increase {
                        amount: Box::new(amount),
                        condition: None,
                        if_targets: Some(Box::new(ef)),
                    });
                    return Ok(());
                }
                let (lowered_cond, lowered_if_targets) = match condition {
                    None => (None, None),
                    Some(v2::ConditionExpr::TargetsFilter {
                        subject: tgt_subj,
                        filter,
                    }) if matches!(
                        tgt_subj.as_ref(),
                        v2::SubjectRef::SelfObject
                            | v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::It
                                    | v2::AnaphoraRef::ThatSpell
                                    | v2::AnaphoraRef::ThatSource
                            )
                    ) =>
                    {
                        let ef = lower_object_filter(filter, ctx)?;
                        (None, Some(Box::new(ef)))
                    }
                    Some(cond) => (Some(Box::new(lower_resolution_condition(cond, ctx)?)), None),
                };
                program.cast_reductions.push(CastReduction::Increase {
                    amount: Box::new(amount),
                    condition: lowered_cond,
                    if_targets: lowered_if_targets,
                });
                return Ok(());
            }
            return Err(LoweringError::Unsupported("v2:static-self-cost-increase"));
        }
        if self_from_zone == SpellCastZoneFilter::Any
            && let Ok(generic_u8) =
                lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")
        {
            if let Some(tf) = self_target_filter {
                if scale.is_some() || condition.is_some() || generic_u8 == 0 {
                    return Err(LoweringError::Unsupported(
                        "v2:static-self-cost-modifier-filtered",
                    ));
                }
                let ef = lower_object_filter(&tf, ctx)?;
                program.cast_reductions.push(CastReduction::IfTargets {
                    filter: Box::new(ef),
                    discount: generic_u8,
                });
                return Ok(());
            }
            match (scale, condition) {
                (
                    None,
                    Some(v2::ConditionExpr::TargetsFilter {
                        subject: tgt_subj,
                        filter,
                    }),
                ) if matches!(
                    tgt_subj.as_ref(),
                    v2::SubjectRef::SelfObject
                        | v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::ThatSource
                        )
                ) =>
                {
                    if generic_u8 == 0 {
                        return Err(LoweringError::Unsupported("v2:static-cost-discount-zero"));
                    }
                    let ef = lower_object_filter(filter, ctx)?;
                    program.cast_reductions.push(CastReduction::IfTargets {
                        filter: Box::new(ef),
                        discount: generic_u8,
                    });
                    return Ok(());
                }
                (None, Some(cond)) => {
                    if generic_u8 == 0 {
                        return Err(LoweringError::Unsupported("v2:static-cost-discount-zero"));
                    }
                    let rc = lower_resolution_condition(cond, ctx)?;
                    program.cast_reductions.push(CastReduction::Conditional {
                        condition: Box::new(rc),
                        discount: generic_u8,
                    });
                    return Ok(());
                }
                (Some(scale_expr), None) => {
                    let mut ve = lower_cost_scale_value_expr(scale_expr, ctx)?;
                    if !ve.is_world_evaluable() {
                        return Err(LoweringError::Unsupported(
                            "v2:static-self-cost-scale-nonworld",
                        ));
                    }
                    if generic_u8 > 1 {
                        ve = EngineValueExpr::Scale {
                            expr: Box::new(ve),
                            factor: RulesInteger::from(i64::from(generic_u8)),
                        };
                    }
                    program
                        .cast_reductions
                        .push(CastReduction::Dynamic(Box::new(ve)));
                    return Ok(());
                }
                (Some(scale_expr), Some(cond)) => {
                    if generic_u8 == 0 {
                        return Err(LoweringError::Unsupported("v2:static-cost-discount-zero"));
                    }
                    let ve = lower_cost_scale_value_expr(scale_expr, ctx)?;
                    if !ve.is_world_evaluable() {
                        return Err(LoweringError::Unsupported(
                            "v2:static-self-cost-scale-nonworld",
                        ));
                    }
                    let rc = lower_resolution_condition(cond, ctx)?;
                    program.cast_reductions.push(CastReduction::ManaDiscount {
                        mana: ManaCost::generic(RulesInteger::from(i64::from(generic_u8))),
                        condition: Some(Box::new(rc)),
                        if_targets: None,
                        scale: Some(Box::new(ve)),
                        colored_only: false,
                        from_zone: self_from_zone,
                    });
                    return Ok(());
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-self-cost-modifier-shape",
                    ));
                }
            }
        }
        let mana = if delta.symbols.as_slice() == [v2::ManaSymbol::VariableX] && scale.is_some() {
            ManaCost::generic(1.into())
        } else {
            lower_v2_fixed_mana_cost(delta)
                .map_err(|_| LoweringError::Unsupported("v2:static-cost-modifier-colored"))?
        };
        if mana.total() == RulesInteger::from(0) {
            return Err(LoweringError::Unsupported("v2:static-cost-discount-zero"));
        }
        if let Some(tf) = self_target_filter {
            if scale.is_some() || condition.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-self-cost-modifier-filtered",
                ));
            }
            let ef = lower_object_filter(&tf, ctx)?;
            program.cast_reductions.push(CastReduction::ManaDiscount {
                mana,
                condition: None,
                if_targets: Some(Box::new(ef)),
                scale: None,
                colored_only: false,
                from_zone: self_from_zone,
            });
            return Ok(());
        }
        let lowered_scale = match scale {
            None => None,
            Some(scale_expr) => {
                let ve = lower_cost_scale_value_expr(scale_expr, ctx)?;
                if !ve.is_world_evaluable() {
                    return Err(LoweringError::Unsupported(
                        "v2:static-self-cost-scale-nonworld",
                    ));
                }
                Some(Box::new(ve))
            }
        };
        let (lowered_cond, lowered_if_targets) = match condition {
            None => (None, None),
            Some(v2::ConditionExpr::TargetsFilter {
                subject: tgt_subj,
                filter,
            }) if matches!(
                tgt_subj.as_ref(),
                v2::SubjectRef::SelfObject
                    | v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatSpell
                            | v2::AnaphoraRef::ThatSource
                    )
            ) =>
            {
                let ef = lower_object_filter(filter, ctx)?;
                (None, Some(Box::new(ef)))
            }
            Some(cond) => (Some(Box::new(lower_resolution_condition(cond, ctx)?)), None),
        };
        program.cast_reductions.push(CastReduction::ManaDiscount {
            mana,
            condition: lowered_cond,
            if_targets: lowered_if_targets,
            scale: lowered_scale,
            colored_only: false,
            from_zone: self_from_zone,
        });
        return Ok(());
    }

    // Companion discount clause of Defiler-cycle `OptionalPayLifeColorDiscount`
    // ("Those spells cost {G} less to cast if you paid life this way.").
    if less
        && scale.is_none()
        && is_bare_any_spell(subject)
        && matches!(
            condition,
            Some(v2::ConditionExpr::EventCheck(
                v2::EventCheckKind::PriorObjectEvent(v2::PriorActionKind::LifePaidAsEntered)
            ))
        )
        && let Ok(mana) = lower_v2_fixed_mana_cost(delta)
        && mana.generic == RulesInteger::from(0)
        && mana.required.len() == 1
        && let Some((&disc_color, disc_qty)) = mana.required.iter().next()
        && *disc_qty == RulesInteger::from(1)
    {
        let already_paired = program
            .continuous
            .iter()
            .chain(&program.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    StaticContinuousAbility::CostModifier {
                        modifier: SpellCostModifier::OptionalPayLifeColorDiscount { color, .. },
                        ..
                    } if *color == disc_color
                )
            });
        if already_paired {
            return Ok(());
        }
    }

    // Keyword casting-cost modifier (e.g. "Dash costs you pay cost {2} less").
    if scale.is_none()
        && let Some(kw_kind) = is_pure_keyword_cast_cost_filter(subject)
        && let Ok(generic_u8) = lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")
        && generic_u8 > 0
    {
        let controller = match subject.controller {
            None => PlayerRelation::AnyParticipant,
            Some(ControllerRelation::You) => PlayerRelation::Controller,
            Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                PlayerRelation::Opponent
            }
            Some(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:static-cost-modifier-controller",
                ));
            }
        };
        let cond = lower_opt_static_cond(condition, ctx)?;
        return push_static_ability(
            program,
            StaticContinuousAbility::CostModifier {
                id: ctx.alloc_static_id(),
                modifier: SpellCostModifier::KeywordCastCost {
                    keyword: kw_kind,
                    controller,
                    delta: generic_u8,
                    less,
                    any_players_turn: false,
                },
            },
            cond,
        );
    }

    // Fold spell-relative keyword conditions ("Each creature spell you cast costs {1} less if it has mutate")
    // into the spell filter's required keywords.
    let mut folded_subject: Option<v2::ObjectFilter> = None;
    let effective_cond = if let Some(v2::ConditionExpr::HasKeyword {
        subject: cond_subj,
        keyword,
    }) = condition
        && matches!(
            cond_subj.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell)
        ) {
        let mut cloned = subject.clone();
        if !cloned.required_keywords.contains(keyword) {
            cloned.required_keywords.push(*keyword);
        }
        folded_subject = Some(cloned);
        None
    } else {
        condition
    };
    let effective_subject = folded_subject.as_ref().unwrap_or(subject);

    let is_damping_sphere_scale = !less
        && matches!(
            effective_subject.controller,
            Some(ControllerRelation::ActivePlayer)
        )
        && matches!(
            scale,
            Some(v2::ValueExpr::EventCountThisTurn {
                event: v2::TurnEventKind::SpellCast,
                player: Some(v2::PlayerRef::ThatPlayer),
                exclude_first: true,
            })
        );
    let increase_controller = match effective_subject.controller {
        None => Some(ControllerSelector::Any),
        Some(ControllerRelation::You) => Some(ControllerSelector::SourceController),
        Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
            Some(ControllerSelector::Opponents)
        }
        Some(ControllerRelation::EnchantedPlayer) => Some(ControllerSelector::EnchantedPlayer),
        Some(ControllerRelation::ActivePlayer) if is_damping_sphere_scale => {
            Some(ControllerSelector::Any)
        }
        Some(_) => None,
    };
    let (any_player, opponents_only) = match effective_subject.controller {
        None => (true, false),
        Some(ControllerRelation::You) => (false, false),
        Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => (false, true),
        Some(_) if !less && increase_controller.is_some() => (false, false),
        Some(_) => {
            return Err(LoweringError::Unsupported(
                "v2:static-cost-modifier-controller",
            ));
        }
    };
    let matching = lower_spell_filter(effective_subject, ctx)?;
    let cond = lower_opt_static_cond(effective_cond, ctx)?;

    let modifier = if less {
        if opponents_only {
            return Err(LoweringError::Unsupported(
                "v2:static-cost-discount-opponents-only",
            ));
        }
        if let Ok(generic_u8) = lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")
        {
            let amount = match scale {
                None => {
                    let nz = NonZeroU8::new(generic_u8)
                        .ok_or(LoweringError::Unsupported("v2:static-cost-discount-zero"))?;
                    SpellDiscount::Fixed(nz)
                }
                Some(scale_expr) => {
                    let mut ve = lower_cost_scale_value_expr(scale_expr, ctx)?;
                    if !ve.is_world_evaluable() {
                        return Err(LoweringError::Unsupported(
                            "v2:static-cost-discount-scale-nonworld",
                        ));
                    }
                    if generic_u8 > 1 {
                        ve = EngineValueExpr::Scale {
                            expr: Box::new(ve),
                            factor: RulesInteger::from(i64::from(generic_u8)),
                        };
                    }
                    SpellDiscount::Dynamic(Box::new(ve))
                }
            };
            SpellCostModifier::Discount {
                any_player,
                matching,
                amount,
            }
        } else {
            let mana = lower_v2_fixed_mana_cost(delta)
                .map_err(|_| LoweringError::Unsupported("v2:static-cost-modifier-colored"))?;
            if mana.total() == RulesInteger::from(0) {
                return Err(LoweringError::Unsupported("v2:static-cost-discount-zero"));
            }
            let lowered_scale = match scale {
                None => None,
                Some(scale_expr) => {
                    let ve = lower_cost_scale_value_expr(scale_expr, ctx)?;
                    if !ve.is_world_evaluable() {
                        return Err(LoweringError::Unsupported(
                            "v2:static-cost-discount-scale-nonworld",
                        ));
                    }
                    Some(Box::new(ve))
                }
            };
            SpellCostModifier::DiscountMana {
                any_player,
                matching,
                mana,
                colored_only: false,
                scale: lowered_scale,
            }
        }
    } else {
        let controller = increase_controller.ok_or(LoweringError::Unsupported(
            "v2:static-cost-modifier-controller",
        ))?;
        if let Ok(generic_u8) = lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")
        {
            let amount = match scale {
                None => {
                    let nz = NonZeroU8::new(generic_u8)
                        .ok_or(LoweringError::Unsupported("v2:static-cost-increase-zero"))?;
                    SpellDiscount::Fixed(nz)
                }
                Some(scale_expr) => {
                    let mut ve = if is_damping_sphere_scale {
                        EngineValueExpr::PlayerStat(PlayerStatExpr::ControllerSpellsCastThisTurn)
                    } else {
                        lower_cost_scale_value_expr(scale_expr, ctx)?
                    };
                    if !ve.is_world_evaluable() {
                        return Err(LoweringError::Unsupported("v2:static-cost-increase-scaled"));
                    }
                    if generic_u8 > 1 {
                        ve = EngineValueExpr::Scale {
                            expr: Box::new(ve),
                            factor: RulesInteger::from(i64::from(generic_u8)),
                        };
                    }
                    SpellDiscount::Dynamic(Box::new(ve))
                }
            };
            SpellCostModifier::Increase {
                controller,
                matching,
                amount,
            }
        } else {
            if scale.is_some() {
                return Err(LoweringError::Unsupported("v2:static-cost-increase-scaled"));
            }
            if controller == ControllerSelector::EnchantedPlayer {
                return Err(LoweringError::Unsupported(
                    "v2:static-cost-modifier-controller",
                ));
            }
            let mana = lower_v2_fixed_mana_cost(delta)
                .map_err(|_| LoweringError::Unsupported("v2:static-cost-modifier-colored"))?;
            if mana.total() == RulesInteger::from(0) {
                return Err(LoweringError::Unsupported("v2:static-cost-increase-zero"));
            }
            SpellCostModifier::IncreaseMana {
                any_player,
                opponents_only,
                matching,
                mana,
            }
        }
    };

    push_static_ability(
        program,
        StaticContinuousAbility::CostModifier {
            id: ctx.alloc_static_id(),
            modifier,
        },
        cond,
    )
}

fn lower_rule_restriction_into_program(
    subject: Option<&v2::SubjectRef>,
    rule: &v2::RuleRestrictionKind,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match rule {
        v2::RuleRestrictionKind::CantBeBlocked
            if matches!(
                condition,
                Some(v2::ConditionExpr::Not(inner))
                    if matches!(
                        inner.as_ref(),
                        v2::ConditionExpr::Flag(v2::ConditionFlag::AllDefendingCreaturesBlockSelf)
                    )
            ) =>
        {
            let sel = match subject {
                None | Some(v2::SubjectRef::SelfObject) => PermanentSelector {
                    controller: ControllerSelector::SourceItself,
                    ..PermanentSelector::default()
                },
                Some(subj) => lower_subject_to_permanent_selector(subj, ctx)?,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::AllDefendingCreaturesMustBlock,
                    )]),
                },
                None,
            )
        }
        v2::RuleRestrictionKind::CantCauseDiscardOrSacrifice(v2::PlayerRef::You)
            if subject.is_some_and(|s| {
                matches!(
                    s,
                    v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                        if is_opponent_spells_or_abilities_filter(f)
                )
            }) =>
        {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::OpponentEffectProhibition {
                    id: ctx.alloc_static_id(),
                    kind: spellwake_engine::characteristics::OpponentEffectProhibitionKind::DiscardOrSacrifice,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantCauseSearchLibrary(v2::PlayerRef::ItsController)
            if subject.is_some_and(|s| {
                matches!(
                    s,
                    v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                        if is_opponent_spells_or_abilities_filter(f)
                )
            }) =>
        {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::OpponentEffectProhibition {
                    id: ctx.alloc_static_id(),
                    kind: spellwake_engine::characteristics::OpponentEffectProhibitionKind::SearchOwnLibrary,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBeCountered => match subject {
            None | Some(v2::SubjectRef::SelfObject) => {
                if condition.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:static-conditional-self-uncounterable",
                    ));
                }
                program.cannot_be_countered = true;
                Ok(())
            }
            Some(v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)) => {
                let sf = lower_spell_filter(f, ctx)?;
                let perm = match f.controller {
                    Some(ControllerRelation::You) => {
                        CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(Box::new(sf))
                    }
                    None => CastPermissionRule::AllSpellsCannotBeCounteredFiltered(Box::new(sf)),
                    Some(_) => {
                        return Err(LoweringError::Unsupported(
                            "v2:static-uncounterable-controller",
                        ));
                    }
                };
                let cond = lower_opt_static_cond(condition, ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: perm,
                    },
                    cond,
                )
            }
            Some(_) => Err(LoweringError::Unsupported(
                "v2:static-uncounterable-subject",
            )),
        },
        v2::RuleRestrictionKind::CantTransform => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::PreventControlledTransform {
                        selector: Box::new(sel),
                        face_up_only: false,
                        during_controller_turn_only: false,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBeTurnedFaceUp { during_your_turn } => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::PreventControlledTransform {
                        selector: Box::new(sel),
                        face_up_only: true,
                        during_controller_turn_only: *during_your_turn,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::ActivatedAbilitiesWithTapCantBeActivated => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::PreventMatchingActivations {
                        selector: Box::new(sel),
                        tap_cost_only: true,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBeEnchanted | v2::RuleRestrictionKind::CantBeEquipped => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::CantBeTargetedByExtended {
                        selector: Box::new(sel),
                        any_spell: false,
                        any_activated_ability: false,
                        players: None,
                        non_colors: EngineColorMask::EMPTY,
                        opponent_spells_of_colors: EngineColorMask::EMPTY,
                        other_auras: false,
                        source_filter: None,
                        abilities_from_filter: None,
                        only_targets_subtype: None,
                        cant_be_enchanted: matches!(rule, v2::RuleRestrictionKind::CantBeEnchanted),
                        cant_be_equipped: matches!(rule, v2::RuleRestrictionKind::CantBeEquipped),
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBecomeSuspected => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::PreventCounters {
                        selector: Some(Box::new(sel)),
                        players: None,
                        counter_kind: Some(EngineCounterKind::Suspect),
                        prevent_removal: false,
                        max_counters: None,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CountersCantBeRemoved(ck) => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            let engine_ck = super::atoms::lower_counter_kind(ck)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::PreventCounters {
                        selector: Some(Box::new(sel)),
                        players: None,
                        counter_kind: Some(engine_ck),
                        prevent_removal: true,
                        max_counters: None,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantHaveMoreThanCounters { kind, max } => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            let engine_ck = super::atoms::lower_counter_kind(kind)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::PreventCounters {
                        selector: Some(Box::new(sel)),
                        players: None,
                        counter_kind: Some(engine_ck),
                        prevent_removal: false,
                        max_counters: Some(*max),
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::DamageDoesntCauseLifeLoss
            if matches!(
                subject,
                None | Some(v2::SubjectRef::Player(v2::PlayerRef::You))
            ) =>
        {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::ControllerLifeTotalCantChange { damage_only: true },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CanBeTargetedIgnoringHexproof {
            by: v2::PlayerRef::You,
            hexproof,
            shroud,
        } => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            if *hexproof
                && !*shroud
                && matches!(
                    subject,
                    Some(v2::SubjectRef::Player(
                        v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent
                    ))
                )
            {
                return push_static_ability(
                    program,
                    StaticContinuousAbility::IgnoreOpponentsPlayerHexproof {
                        id: ctx.alloc_static_id(),
                    },
                    cond,
                );
            }
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::IgnoreOpponentsHexproof {
                        selector: Box::new(sel),
                        include_shroud: *shroud,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantPhaseIn => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::UntapRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticUntapRule::PermanentsCannotPhaseIn,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantGainControlOfByOthers => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::ControlChangeProhibition {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::DamageNotRemovedDuringCleanup => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::DamageNotRemovedDuringCleanup,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBeDestroyedByMultipleSources => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::LethalRequiresSingleSource,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBeRegenerated { this_turn: true } => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::DamagedCreaturesCannotBeRegenerated,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::DamageToFilterCantBePreventedOrRedirected {
            target_filter,
            ..
        } => {
            let ef = lower_object_filter(target_filter, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::DamageToFilterCantBePreventedOrRedirected(Box::new(ef)),
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::DamageCantBePrevented => {
            if matches!(subject, Some(v2::SubjectRef::SelfObject)) && condition.is_none() {
                program
                    .printed_keywords
                    .insert(KeywordAbility::DamageCannotBePrevented);
                return Ok(());
            }
            if subject.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-damage-cant-be-prevented-subject",
                ));
            }
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::DamageCannotBePrevented,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CombatDamageCantBePrevented if subject.is_none() => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::CombatDamageCannotBePrevented {
                        controlled_creatures_only: false,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CombatDamageByFilterCantBePrevented(f)
            if subject.is_none()
                && f.controller == Some(ControllerRelation::You)
                && ((f.any_types == AstCardTypeMask::CREATURE && f.all_types.is_empty())
                    || (f.all_types == AstCardTypeMask::CREATURE && f.any_types.is_empty()))
                && f.forbidden_types.is_empty()
                && f.subtypes.is_empty()
                && f.forbidden_subtypes.is_empty()
                && f.predicates.is_empty()
                && f.flags.is_empty() =>
        {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::CombatDamageCannotBePrevented {
                        controlled_creatures_only: true,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana } => {
            let non_mana_only = *except_mana
                || matches!(
                    subject,
                    Some(v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f))
                        if f.predicates.contains(&v2::FilterPredicate::NotManaAbility)
                );
            let sel = match subject {
                Some(s) => lower_subject_to_zoned_permanent_selector(s, ctx)?,
                None => lower_opt_subject_to_permanent_selector(None, ctx)?,
            };
            let cond = lower_opt_static_cond(condition, ctx)?;
            let restriction = if non_mana_only {
                StaticRestriction::PreventMatchingNonManaActivations(Box::new(sel))
            } else {
                StaticRestriction::PreventMatchingActivations {
                    selector: Box::new(sel),
                    tap_cost_only: false,
                }
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: restriction,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBecomeUntapped => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::CannotBeUntapped(Box::new(sel)),
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBeTargetedBy(flt) => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            if is_all_graveyard_cards_subject(subject) && is_any_spells_or_abilities_filter(flt) {
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::PreventGraveyardTargeting,
                    },
                    cond,
                );
            }
            if is_any_spells_or_abilities_filter(flt) {
                if matches!(subject, Some(v2::SubjectRef::Player(v2::PlayerRef::You))) {
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::ControllerHasShroud,
                        },
                        cond,
                    );
                }
                let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::Abilities(
                            AbilityChange::grant_keywords([KeywordAbility::Shroud]),
                        )]),
                    },
                    cond,
                );
            }
            if is_opponent_spells_or_abilities_filter(flt) {
                if matches!(subject, Some(v2::SubjectRef::Player(v2::PlayerRef::You))) {
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::ControllerHasHexproof,
                        },
                        cond,
                    );
                }
                let sel = match subject {
                    Some(s) => lower_subject_to_zoned_permanent_selector(s, ctx)?,
                    None => lower_opt_subject_to_permanent_selector(None, ctx)?,
                };
                if sel.zone_scope
                    != spellwake_engine::characteristics::SelectorZoneScope::Battlefield
                {
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::CantBeTargetedByExtended {
                                selector: Box::new(sel),
                                any_spell: false,
                                any_activated_ability: false,
                                players: None,
                                non_colors: EngineColorMask::EMPTY,
                                opponent_spells_of_colors: EngineColorMask::EMPTY,
                                other_auras: false,
                                source_filter: Some(Box::new(ObjectFilter::any().opposing())),
                                abilities_from_filter: Some(Box::new(
                                    ObjectFilter::any().opposing(),
                                )),
                                only_targets_subtype: None,
                                cant_be_enchanted: false,
                                cant_be_equipped: false,
                            },
                        },
                        cond,
                    );
                }
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::Abilities(
                            AbilityChange::grant_keywords([KeywordAbility::Hexproof]),
                        )]),
                    },
                    cond,
                );
            }
            if is_opponent_abilities_only_filter(flt)
                && !matches!(subject, Some(v2::SubjectRef::Player(_)))
            {
                let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::Abilities(
                            AbilityChange::grant_keywords([KeywordAbility::HexproofFrom(
                                HexproofQuality::ActivatedOrTriggeredAbility,
                            )]),
                        )]),
                    },
                    cond,
                );
            }
            if !matches!(subject, Some(v2::SubjectRef::Player(_)))
                && let Some(kws) = lower_opponent_hexproof_from_filter(flt, ctx)
            {
                let sel = match subject {
                    Some(s) => lower_subject_to_zoned_permanent_selector(s, ctx)?,
                    None => lower_opt_subject_to_permanent_selector(None, ctx)?,
                };
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::Abilities(
                            AbilityChange::grant_keywords(kws),
                        )]),
                    },
                    cond,
                );
            }
            let sel = match subject {
                Some(s) => lower_subject_to_zoned_permanent_selector(s, ctx)?,
                None => lower_opt_subject_to_permanent_selector(None, ctx)?,
            };
            let spec = lower_cant_be_targeted_by_spec(flt, ctx)?;
            let has_basic = spec.auras_only || !spec.colors.is_empty();
            let has_ext = spec.any_spell
                || spec.any_activated_ability
                || !spec.non_colors.is_empty()
                || !spec.opponent_spells_of_colors.is_empty()
                || spec.source_filter.is_some()
                || spec.abilities_from_filter.is_some()
                || spec.only_targets_subtype.is_some();
            if has_basic {
                push_static_ability(
                    program,
                    StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::CantBeTargetedBy {
                            selector: Box::new(sel.clone()),
                            auras_only: spec.auras_only,
                            colors: spec.colors,
                            spells_only: false,
                        },
                    },
                    cond.clone(),
                )?;
            }
            if has_ext {
                push_static_ability(
                    program,
                    StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::CantBeTargetedByExtended {
                            selector: Box::new(sel),
                            any_spell: spec.any_spell,
                            any_activated_ability: spec.any_activated_ability,
                            players: None,
                            non_colors: spec.non_colors,
                            opponent_spells_of_colors: spec.opponent_spells_of_colors,
                            other_auras: false,
                            source_filter: spec.source_filter,
                            abilities_from_filter: spec.abilities_from_filter,
                            only_targets_subtype: spec.only_targets_subtype,
                            cant_be_enchanted: false,
                            cant_be_equipped: false,
                        },
                    },
                    cond,
                )?;
            }
            Ok(())
        }
        v2::RuleRestrictionKind::AreGoaded => {
            if matches!(
                subject,
                Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::EnchantedCreature))
            ) && condition.is_none()
            {
                push_attack_requirement(program, AttackRequirement::EnchantedCreatureIsGoaded);
                Ok(())
            } else {
                let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                let cond = lower_opt_static_cond(condition, ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                            grants_goaded: true,
                            ..Default::default()
                        })]),
                    },
                    cond,
                )
            }
        }
        v2::RuleRestrictionKind::CantBeCast => match subject {
            Some(v2::SubjectRef::SelfObject) => {
                if program.has_type(CardType::Land) {
                    return Err(LoweringError::Unsupported("v2:static-rule-cant-be-cast"));
                }
                let Some(cond) = condition else {
                    return Err(LoweringError::Unsupported("v2:static-rule-cant-be-cast"));
                };
                // "Cast this spell only if X" / "You can't cast ~ unless X" compiles as
                // `CantBeCast` conditioned on `Not(X)`, so negate `cond` to get the
                // cast-allowed predicate for `program.cast_timing`.
                let allowed_cond = match cond {
                    v2::ConditionExpr::Not(inner) => inner.as_ref().clone(),
                    other => v2::ConditionExpr::Not(Box::new(other.clone())),
                };
                let timing = match &allowed_cond {
                    v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn) => {
                        CastTimingRestriction::DuringYourTurn
                    }
                    v2::ConditionExpr::Not(inner)
                        if matches!(
                            inner.as_ref(),
                            v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)
                        ) =>
                    {
                        CastTimingRestriction::DuringOpponentsTurn
                    }
                    v2::ConditionExpr::EventCheck(v2::EventCheckKind::DuringStep(step)) => {
                        CastTimingRestriction::DuringStep(lower_step(*step)?)
                    }
                    other => {
                        let rc = lower_resolution_condition(other, ctx)?;
                        if !rc.is_world_evaluable() {
                            return Err(LoweringError::Unsupported("v2:static-rule-cant-be-cast"));
                        }
                        CastTimingRestriction::Condition(Box::new(rc))
                    }
                };
                program.cast_timing = Some(match program.cast_timing.take() {
                    None => timing,
                    Some(CastTimingRestriction::All(mut items)) => {
                        items.push(timing);
                        CastTimingRestriction::All(items)
                    }
                    Some(existing) => CastTimingRestriction::All(vec![existing, timing]),
                });
                Ok(())
            }
            Some(v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f))
                if f.zones.is_empty() =>
            {
                let rel = match f.controller {
                    None => PlayerRelation::AnyParticipant,
                    Some(ControllerRelation::You) => PlayerRelation::Controller,
                    Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                        PlayerRelation::Opponent
                    }
                    Some(_) => {
                        return Err(LoweringError::Unsupported("v2:static-rule-cant-be-cast"));
                    }
                };
                let sf = lower_spell_filter(f, ctx)?;
                let cond = lower_opt_static_cond(condition, ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::ProhibitCasting {
                            player: rel,
                            filter: Box::new(sf),
                            player_condition: None,
                        },
                    },
                    cond,
                )
            }
            _ => Err(LoweringError::Unsupported("v2:static-rule-cant-be-cast")),
        },
        v2::RuleRestrictionKind::CantAttack
        | v2::RuleRestrictionKind::CantBlock
        | v2::RuleRestrictionKind::CantAttackOrBlock
            if let Some(v2::ConditionExpr::Not(inner)) = condition
                && let v2::ConditionExpr::PlayerPaysCost {
                    player:
                        v2::PlayerRef::You
                        | v2::PlayerRef::ItsController
                        | v2::PlayerRef::ThatObjectController
                        | v2::PlayerRef::ThatPlayer,
                    cost,
                    scale,
                } = inner.as_ref() =>
        {
            let applies_to_attack = matches!(
                rule,
                v2::RuleRestrictionKind::CantAttack | v2::RuleRestrictionKind::CantAttackOrBlock
            );
            let applies_to_block = matches!(
                rule,
                v2::RuleRestrictionKind::CantBlock | v2::RuleRestrictionKind::CantAttackOrBlock
            );
            let prev_self = ctx.self_antecedent;
            ctx.self_antecedent = true;
            let tax_opt = try_lower_combat_declaration_tax_cost(
                cost,
                scale.as_deref(),
                applies_to_block && !applies_to_attack,
                ctx,
            )?;
            let extra_opt = if tax_opt.is_none() {
                try_lower_combat_declaration_extra_cost(cost, ctx)?
            } else {
                None
            };
            ctx.self_antecedent = prev_self;
            if let Some((generic_mana, life)) = tax_opt {
                let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                            CombatDeclarationTax {
                                applies_to_attack,
                                applies_to_block,
                                opposing_filter: None,
                                taxes_blockers_of_self: false,
                                defender_scope:
                                    spellwake_engine::characteristics::CombatTaxDefenderScope::Any,
                                generic_mana,
                                life,
                                extra_cost: None,
                                tax_controller: None,
                                tax_source: None,
                            },
                        ))]),
                    },
                    None,
                );
            }
            if let Some(extra) = extra_opt {
                let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                            CombatDeclarationTax {
                                applies_to_attack,
                                applies_to_block,
                                opposing_filter: None,
                                taxes_blockers_of_self: false,
                                defender_scope:
                                    spellwake_engine::characteristics::CombatTaxDefenderScope::Any,
                                generic_mana: None,
                                life: None,
                                extra_cost: Some(Box::new(extra)),
                                tax_controller: None,
                                tax_source: None,
                            },
                        ))]),
                    },
                    None,
                );
            }
            let restriction = match rule {
                v2::RuleRestrictionKind::CantAttack => BlockingRestriction::CannotAttack,
                v2::RuleRestrictionKind::CantBlock => BlockingRestriction::CannotBlock,
                v2::RuleRestrictionKind::CantAttackOrBlock => {
                    BlockingRestriction::CannotAttackOrBlock
                }
                _ => unreachable!(),
            };
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(restriction)]),
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantAttackUnless(unless_cond)
        | v2::RuleRestrictionKind::CantBlockUnless(unless_cond)
        | v2::RuleRestrictionKind::CantAttackOrBlockUnless(unless_cond) => {
            if let v2::ConditionExpr::PlayerPaysCost {
                player:
                    v2::PlayerRef::You
                    | v2::PlayerRef::ItsController
                    | v2::PlayerRef::ThatObjectController
                    | v2::PlayerRef::ThatPlayer,
                cost,
                scale,
            } = unless_cond.as_ref()
            {
                let applies_to_attack = matches!(
                    rule,
                    v2::RuleRestrictionKind::CantAttackUnless(_)
                        | v2::RuleRestrictionKind::CantAttackOrBlockUnless(_)
                );
                let applies_to_block = matches!(
                    rule,
                    v2::RuleRestrictionKind::CantBlockUnless(_)
                        | v2::RuleRestrictionKind::CantAttackOrBlockUnless(_)
                );
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let tax_opt = try_lower_combat_declaration_tax_cost(
                    cost,
                    scale.as_deref(),
                    applies_to_block && !applies_to_attack,
                    ctx,
                )?;
                let extra_opt = if tax_opt.is_none() {
                    try_lower_combat_declaration_extra_cost(cost, ctx)?
                } else {
                    None
                };
                ctx.self_antecedent = prev_self;
                if let Some((generic_mana, life)) = tax_opt {
                    let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector: sel,
                            parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                                CombatDeclarationTax {
                                    applies_to_attack,
                                    applies_to_block,
                                    opposing_filter: None,
                                    taxes_blockers_of_self: false,
                                    defender_scope: spellwake_engine::characteristics::CombatTaxDefenderScope::Any,
                                    generic_mana,
                                    life,
                                    extra_cost: None,
                                    tax_controller: None,
                                    tax_source: None,
                                },
                            ))]),
                        },
                        cond,
                    );
                }
                if let Some(extra) = extra_opt {
                    let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector: sel,
                            parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                                CombatDeclarationTax {
                                    applies_to_attack,
                                    applies_to_block,
                                    opposing_filter: None,
                                    taxes_blockers_of_self: false,
                                    defender_scope: spellwake_engine::characteristics::CombatTaxDefenderScope::Any,
                                    generic_mana: None,
                                    life: None,
                                    extra_cost: Some(Box::new(extra)),
                                    tax_controller: None,
                                    tax_source: None,
                                },
                            ))]),
                        },
                        cond,
                    );
                }
            }
            let restriction = match rule {
                v2::RuleRestrictionKind::CantAttackUnless(_) => BlockingRestriction::CannotAttack,
                v2::RuleRestrictionKind::CantBlockUnless(_) => BlockingRestriction::CannotBlock,
                v2::RuleRestrictionKind::CantAttackOrBlockUnless(_) => {
                    BlockingRestriction::CannotAttackOrBlock
                }
                _ => unreachable!(),
            };
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let negated = v2::ConditionExpr::Not(Box::new(unless_cond.as_ref().clone()));
            let combined = match condition {
                Some(outer) => v2::ConditionExpr::And(Box::new(outer.clone()), Box::new(negated)),
                None => negated,
            };
            let cond = lower_static_source_condition(&combined, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(restriction)]),
                },
                Some(cond),
            )
        }
        v2::RuleRestrictionKind::CantBeCopied => {
            Err(LoweringError::Unsupported("v2:static-rule-cant-be-copied"))
        }
        v2::RuleRestrictionKind::CantBeEnchantedBy(flt) => {
            if is_other_auras_filter(flt) {
                let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                let cond = lower_opt_static_cond(condition, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::CantBeTargetedByExtended {
                            selector: Box::new(sel),
                            any_spell: false,
                            any_activated_ability: false,
                            players: None,
                            non_colors: EngineColorMask::EMPTY,
                            opponent_spells_of_colors: EngineColorMask::EMPTY,
                            other_auras: true,
                            source_filter: None,
                            abilities_from_filter: None,
                            only_targets_subtype: None,
                            cant_be_enchanted: false,
                            cant_be_equipped: false,
                        },
                    },
                    cond,
                );
            }
            Err(LoweringError::Unsupported(
                "v2:static-rule-cant-be-enchanted-by",
            ))
        }
        v2::RuleRestrictionKind::CantPhaseOut => {
            Err(LoweringError::Unsupported("v2:static-rule-cant-phase-out"))
        }
        v2::RuleRestrictionKind::CantEnterBattlefield { from_zones } => {
            let map_zone = |zk: v2::ZoneKind| -> Option<spellwake_engine::program::ZoneKind> {
                match zk {
                    v2::ZoneKind::Graveyard => Some(spellwake_engine::program::ZoneKind::Graveyard),
                    v2::ZoneKind::Library => Some(spellwake_engine::program::ZoneKind::Library),
                    v2::ZoneKind::Hand => Some(spellwake_engine::program::ZoneKind::Hand),
                    v2::ZoneKind::Exile => Some(spellwake_engine::program::ZoneKind::Exile),
                    v2::ZoneKind::Stack => Some(spellwake_engine::program::ZoneKind::Stack),
                    v2::ZoneKind::Battlefield => {
                        Some(spellwake_engine::program::ZoneKind::Battlefield)
                    }
                    _ => None,
                }
            };
            let cond = lower_opt_static_cond(condition, ctx)?;
            let mut zones_out: Vec<spellwake_engine::program::ZoneKind> = Vec::new();
            for zk in from_zones {
                if let Some(ez) = map_zone(*zk) {
                    zones_out.push(ez);
                }
            }
            let ef = match subject {
                Some(v2::SubjectRef::Group(flt)) | Some(v2::SubjectRef::All(flt)) => {
                    for zr in &flt.zones {
                        if let Some(ez) = map_zone(zr.zone)
                            && !zones_out.contains(&ez)
                        {
                            zones_out.push(ez);
                        }
                    }
                    let mut stripped = (**flt).clone();
                    stripped.zones.clear();
                    lower_object_filter(&stripped, ctx)?
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-rule-cant-enter-battlefield",
                    ));
                }
            };
            push_static_ability(
                program,
                StaticContinuousAbility::ZoneEntryProhibition {
                    id: ctx.alloc_static_id(),
                    filter: Box::new(ef),
                    from_zones: zones_out,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CanBeTargetedWithoutHexproof => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            if matches!(
                subject,
                Some(v2::SubjectRef::Player(
                    v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent,
                ))
            ) {
                return push_static_ability(
                    program,
                    StaticContinuousAbility::IgnoreOpponentsPlayerHexproof {
                        id: ctx.alloc_static_id(),
                    },
                    cond,
                );
            }
            if let Some(v2::SubjectRef::Compound(parts)) = subject {
                let mut include_opponents_player = false;
                let mut perm_parts = Vec::new();
                for part in parts {
                    if matches!(
                        part,
                        v2::SubjectRef::Player(
                            v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent,
                        )
                    ) {
                        include_opponents_player = true;
                    } else {
                        perm_parts.push(part);
                    }
                }
                if include_opponents_player && !perm_parts.is_empty() {
                    push_static_ability(
                        program,
                        StaticContinuousAbility::IgnoreOpponentsPlayerHexproof {
                            id: ctx.alloc_static_id(),
                        },
                        cond.clone(),
                    )?;
                    for part in perm_parts {
                        let sel = lower_subject_to_permanent_selector(part, ctx)?;
                        push_static_ability(
                            program,
                            StaticContinuousAbility::Restriction {
                                id: ctx.alloc_static_id(),
                                rule: StaticRestriction::IgnoreOpponentsHexproof {
                                    selector: Box::new(sel),
                                    include_shroud: false,
                                },
                            },
                            cond.clone(),
                        )?;
                    }
                    return Ok(());
                }
            }
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::IgnoreOpponentsHexproof {
                        selector: Box::new(sel),
                        include_shroud: false,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantHaveCountersPutOn => {
            let rule = match subject {
                Some(v2::SubjectRef::Player(p)) => StaticRestriction::PreventCounters {
                    selector: None,
                    players: Some(lower_static_player_relation(*p)?),
                    counter_kind: None,
                    prevent_removal: false,
                    max_counters: None,
                },
                _ => {
                    let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                    StaticRestriction::PreventCounters {
                        selector: Some(Box::new(sel)),
                        players: None,
                        counter_kind: None,
                        prevent_removal: false,
                        max_counters: None,
                    }
                }
            };
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CategoryAbilitiesCantBeActivated(
            v2::ActivationAbilityCategory::Loyalty,
        ) if subject.is_none() => {
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::PreventLoyaltyActivations,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantBeSacrificed => {
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::CannotBeSacrificed(Box::new(sel)),
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantHaveSpecificCounters(kind) => {
            let ek = lower_counter_kind(kind)?;
            let rule = match subject {
                Some(v2::SubjectRef::Player(p)) => StaticRestriction::PreventCounters {
                    selector: None,
                    players: Some(lower_static_player_relation(*p)?),
                    counter_kind: Some(ek),
                    prevent_removal: false,
                    max_counters: None,
                },
                _ => {
                    if !ek.is_permanent() {
                        return Err(LoweringError::Unsupported(
                            "v2:static-cant-have-specific-counters-kind",
                        ));
                    }
                    let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                    StaticRestriction::PreventCounters {
                        selector: Some(Box::new(sel)),
                        players: None,
                        counter_kind: Some(ek),
                        prevent_removal: false,
                        max_counters: None,
                    }
                }
            };
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule,
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CanBeTargetedIgnoringHexproof {
            by,
            hexproof,
            shroud,
        } => {
            if *by == v2::PlayerRef::You && *hexproof && !*shroud {
                let cond = lower_opt_static_cond(condition, ctx)?;
                if let Some(v2::SubjectRef::Compound(parts)) = subject {
                    let mut include_opponents_player = false;
                    let mut perm_parts = Vec::new();
                    for part in parts {
                        if matches!(
                            part,
                            v2::SubjectRef::Player(
                                v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent,
                            )
                        ) {
                            include_opponents_player = true;
                        } else {
                            perm_parts.push(part);
                        }
                    }
                    if include_opponents_player && !perm_parts.is_empty() {
                        push_static_ability(
                            program,
                            StaticContinuousAbility::IgnoreOpponentsPlayerHexproof {
                                id: ctx.alloc_static_id(),
                            },
                            cond.clone(),
                        )?;
                        for part in perm_parts {
                            let sel = lower_subject_to_permanent_selector(part, ctx)?;
                            push_static_ability(
                                program,
                                StaticContinuousAbility::Restriction {
                                    id: ctx.alloc_static_id(),
                                    rule: StaticRestriction::IgnoreOpponentsHexproof {
                                        selector: Box::new(sel),
                                        include_shroud: false,
                                    },
                                },
                                cond.clone(),
                            )?;
                        }
                        return Ok(());
                    }
                }
                let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::IgnoreOpponentsHexproof {
                            selector: Box::new(sel),
                            include_shroud: false,
                        },
                    },
                    cond,
                )
            } else {
                Err(LoweringError::Unsupported(
                    "v2:static-can-be-targeted-ignoring-hexproof",
                ))
            }
        }
        v2::RuleRestrictionKind::CantCastSharingColorWithMostRecentSpell => {
            let player_rel = match subject {
                None | Some(v2::SubjectRef::Player(v2::PlayerRef::EachPlayer)) => {
                    PlayerRelation::AnyParticipant
                }
                Some(v2::SubjectRef::Player(p)) => lower_static_player_relation(*p)?,
                Some(_) => {
                    return Err(LoweringError::Unsupported("v2:static-subject-selector"));
                }
            };
            let cond = lower_opt_static_cond(condition, ctx)?;
            let mut filter = SpellFilter::any();
            filter.special =
                spellwake_engine::program::SpellSpecialFilter::SharesColorWithMostRecentSpell;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::ProhibitCasting {
                        player: player_rel,
                        filter: Box::new(filter),
                        player_condition: None,
                    },
                },
                cond,
            )
        }
        v2::RuleRestrictionKind::CantCauseSacrificeOrExile { player } => {
            if *player == v2::PlayerRef::You
                && matches!(
                    subject,
                    Some(v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f))
                        if is_opponent_spells_or_abilities_filter(f)
                )
            {
                let cond = lower_opt_static_cond(condition, ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::ProhibitOpponentsCausingSacrifice,
                    },
                    cond,
                )
            } else {
                Err(LoweringError::Unsupported(
                    "v2:static-cant-cause-sacrifice-or-exile",
                ))
            }
        }
        // Combat blocking / attacking restrictions mapped onto `StaticPart::BlockingRestriction`
        // or `StaticPart::CombatDeclarationTax` when gated by `Not(PlayerPaysCost { .. })`.
        combat_rule => {
            if let Some(v2::ConditionExpr::Not(inner_cond)) = condition
                && let v2::ConditionExpr::PlayerPaysCost {
                    player,
                    cost,
                    scale,
                } = inner_cond.as_ref()
            {
                let tax_spec: Option<(Option<Box<ObjectFilter>>, bool)> = match combat_rule {
                    v2::RuleRestrictionKind::CantBlockSubject(opposing)
                        if matches!(
                            player,
                            v2::PlayerRef::You
                                | v2::PlayerRef::ItsController
                                | v2::PlayerRef::ThatObjectController
                                | v2::PlayerRef::ThatPlayer
                        ) =>
                    {
                        match opposing.as_ref() {
                            v2::SubjectRef::All(f)
                            | v2::SubjectRef::Each(f)
                            | v2::SubjectRef::Group(f) => {
                                Some((Some(Box::new(lower_object_filter(f, ctx)?)), false))
                            }
                            _ => None,
                        }
                    }
                    v2::RuleRestrictionKind::CantBeBlocked
                        if matches!(
                            player,
                            v2::PlayerRef::DefendingPlayer
                                | v2::PlayerRef::ThatPlayer
                                | v2::PlayerRef::AnyOpponent
                        ) =>
                    {
                        Some((None, true))
                    }
                    _ => None,
                };
                if let Some((opposing_filter, taxes_blockers_of_self)) = tax_spec {
                    let prev_self = ctx.self_antecedent;
                    ctx.self_antecedent = true;
                    let tax_opt =
                        try_lower_combat_declaration_tax_cost(cost, scale.as_deref(), true, ctx)?;
                    ctx.self_antecedent = prev_self;
                    if let Some((generic_mana, life)) = tax_opt {
                        let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
                        return push_static_ability(
                            program,
                            StaticContinuousAbility::Battlefield {
                                id: ctx.alloc_static_id(),
                                selector: sel,
                                parts: StaticParts(vec![StaticPart::CombatDeclarationTax(
                                    Box::new(CombatDeclarationTax {
                                        applies_to_attack: false,
                                        applies_to_block: true,
                                        opposing_filter,
                                        taxes_blockers_of_self,
                                        defender_scope: spellwake_engine::characteristics::CombatTaxDefenderScope::Any,
                                        generic_mana,
                                        life,
                                        extra_cost: None,
                                        tax_controller: None,
                                        tax_source: None,
                                    }),
                                )]),
                            },
                            None,
                        );
                    }
                }
            }
            let sel = lower_opt_subject_to_permanent_selector(subject, ctx)?;
            let prev_self = ctx.self_antecedent;
            if matches!(
                sel.power_anchor,
                Some((
                    _,
                    DynamicStatAnchor::SourcePower | DynamicStatAnchor::SourceToughness
                ))
            ) {
                ctx.self_antecedent = true;
            }
            if matches!(
                combat_rule,
                v2::RuleRestrictionKind::CantAttackTarget(tgt)
                    if matches!(tgt.as_ref(), v2::SubjectRef::SelfObject)
            ) {
                ctx.self_antecedent = prev_self;
                let cond = lower_opt_static_cond(condition, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CombatTargetRule {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        rule: spellwake_engine::characteristics::CombatTargetRule::CannotBeAttacked,
                    },
                    cond,
                );
            }
            let parts_res = lower_combat_rule_to_static_parts(combat_rule, ctx);
            ctx.self_antecedent = prev_self;
            let parts = parts_res?;
            let cond = lower_opt_static_cond(condition, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(parts),
                },
                cond,
            )
        }
    }
}

fn lower_combat_rule_to_static_parts(
    rule: &v2::RuleRestrictionKind,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Vec<StaticPart>> {
    match rule {
        v2::RuleRestrictionKind::CantAttack => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::CannotAttack,
        )]),
        v2::RuleRestrictionKind::CantBlock => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::CannotBlock,
        )]),
        v2::RuleRestrictionKind::CantAttackOrBlock => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::CannotAttackOrBlock,
        )]),
        v2::RuleRestrictionKind::CantBeBlocked => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::CannotBeBlocked,
        )]),
        v2::RuleRestrictionKind::CantBeBlockedBy(f) => {
            if is_creatures_with_abilities_filter(f) {
                return Ok(vec![StaticPart::BlockingRestriction(
                    BlockingRestriction::OnlyBlockedByMatching(ObjectFilter::Clause(
                        ObjectClause::creature().with_flags(ObjectFilterFlags::NO_ABILITIES),
                    )),
                )]);
            }
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::CannotBeBlockedByMatching(lower_object_filter(f, ctx)?),
            )])
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptBy(f) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::OnlyBlockedByMatching(lower_object_filter(f, ctx)?),
            )])
        }
        v2::RuleRestrictionKind::CantBeBlockedByMoreThan(n) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::CannotBeBlockedByMoreThan(*n),
            )])
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptByCount(2) => Ok(vec![StaticPart::Abilities(
            AbilityChange::grant_keywords([KeywordAbility::Menace]),
        )]),
        v2::RuleRestrictionKind::CantBeBlockedExceptByCount(3) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::AtLeastThreeBlockers,
            )])
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptByCount(_) => Err(LoweringError::Unsupported(
            "v2:static-cant-be-blocked-except-by-count",
        )),
        v2::RuleRestrictionKind::CantAttackUnlessDefendingControls(f) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::CannotAttackUnlessDefenderControls(lower_object_filter(
                    f, ctx,
                )?),
            )])
        }
        v2::RuleRestrictionKind::CanBlockOnly(f) => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::CanBlockOnlyMatching(lower_object_filter(f, ctx)?),
        )]),
        v2::RuleRestrictionKind::MustBeBlocked => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::MustBeBlocked,
        )]),
        v2::RuleRestrictionKind::CantAttackAlone => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::CannotAttackAlone,
        )]),
        v2::RuleRestrictionKind::CantBlockAlone => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::CannotBlockAlone,
        )]),
        v2::RuleRestrictionKind::CantAttackOrBlockAlone => Ok(vec![
            StaticPart::BlockingRestriction(BlockingRestriction::CannotAttackAlone),
            StaticPart::BlockingRestriction(BlockingRestriction::CannotBlockAlone),
        ]),
        v2::RuleRestrictionKind::CantBlockSubject(subj) => match subj.as_ref() {
            v2::SubjectRef::SelfObject => Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::CannotBlockSource,
            )]),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent,
            ) if ctx.self_antecedent => Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::CannotBlockSource,
            )]),
            v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
                Ok(vec![StaticPart::BlockingRestriction(
                    BlockingRestriction::CannotBlockMatching(lower_object_filter(f, ctx)?),
                )])
            }
            _ => Err(LoweringError::Unsupported("v2:static-cant-block-subject")),
        },
        v2::RuleRestrictionKind::CantBlockOrBeBlockedBy(f) => {
            let ef = lower_object_filter(f, ctx)?;
            Ok(vec![
                StaticPart::BlockingRestriction(BlockingRestriction::CannotBlockMatching(ef)),
                StaticPart::BlockingRestriction(BlockingRestriction::CannotBeBlockedByMatching(ef)),
            ])
        }
        v2::RuleRestrictionKind::CantAttackTarget(tgt) => match tgt.as_ref() {
            v2::SubjectRef::Player(v2::PlayerRef::You) => {
                Ok(vec![StaticPart::BlockingRestriction(
                    BlockingRestriction::CannotAttackSourceController,
                )])
            }
            v2::SubjectRef::Compound(parts) if is_you_and_your_planeswalkers(parts) => {
                Ok(vec![StaticPart::BlockingRestriction(
                    BlockingRestriction::CannotAttackSourceController,
                )])
            }
            v2::SubjectRef::Player(v2::PlayerRef::ItsOwner) => {
                Ok(vec![StaticPart::BlockingRestriction(
                    BlockingRestriction::CannotAttackRestricted {
                        owner: true,
                        during_extra_turns: false,
                        already_attacked_this_turn: false,
                    },
                )])
            }
            v2::SubjectRef::Compound(parts) if is_its_owner_and_their_planeswalkers(parts) => {
                Ok(vec![StaticPart::BlockingRestriction(
                    BlockingRestriction::CannotAttackRestricted {
                        owner: true,
                        during_extra_turns: false,
                        already_attacked_this_turn: false,
                    },
                )])
            }
            _ => Err(LoweringError::Unsupported("v2:static-cant-attack-target")),
        },
        v2::RuleRestrictionKind::CantCrewVehicles => Ok(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::CannotCrewVehicles,
        )]),
        v2::RuleRestrictionKind::MustBeBlockedByAtLeast(1) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::MustBeBlocked,
            )])
        }
        v2::RuleRestrictionKind::MustBeBlockedByAtLeast(2) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::MustBeBlockedByTwoOrMore,
            )])
        }
        v2::RuleRestrictionKind::MustBeBlockedByAtLeast(3) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::AtLeastThreeBlockers,
            )])
        }
        v2::RuleRestrictionKind::MustBeBlockedByAtLeast(_) => Err(LoweringError::Unsupported(
            "v2:static-must-be-blocked-by-at-least",
        )),
        v2::RuleRestrictionKind::AllAbleMustBlockSelf(flt) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::MustBeBlockedByMatching {
                    filter: lower_object_filter(flt, ctx)?,
                    all: true,
                },
            )])
        }
        v2::RuleRestrictionKind::MustBeBlockedByFilter(flt) => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::MustBeBlockedByMatching {
                    filter: lower_object_filter(flt, ctx)?,
                    all: false,
                },
            )])
        }
        v2::RuleRestrictionKind::MustBeBlockedByExactly(1) => Ok(vec![
            StaticPart::BlockingRestriction(BlockingRestriction::MustBeBlocked),
            StaticPart::BlockingRestriction(BlockingRestriction::CannotBeBlockedByMoreThan(1)),
        ]),
        v2::RuleRestrictionKind::MustBeBlockedByExactly(2) => Ok(vec![
            StaticPart::BlockingRestriction(BlockingRestriction::MustBeBlockedByTwoOrMore),
            StaticPart::BlockingRestriction(BlockingRestriction::CannotBeBlockedByMoreThan(2)),
        ]),
        v2::RuleRestrictionKind::MustBeBlockedByExactly(3) => Ok(vec![
            StaticPart::BlockingRestriction(BlockingRestriction::AtLeastThreeBlockers),
            StaticPart::BlockingRestriction(BlockingRestriction::CannotBeBlockedByMoreThan(3)),
        ]),
        v2::RuleRestrictionKind::CantAttackDuringExtraTurns => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::CannotAttackRestricted {
                    owner: false,
                    during_extra_turns: true,
                    already_attacked_this_turn: false,
                },
            )])
        }
        v2::RuleRestrictionKind::CantAttackPlayerAlreadyAttackedThisTurn => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::CannotAttackRestricted {
                    owner: false,
                    during_extra_turns: false,
                    already_attacked_this_turn: true,
                },
            )])
        }
        v2::RuleRestrictionKind::CantBeRegenerated { this_turn: false } => {
            Ok(vec![StaticPart::BlockingRestriction(
                BlockingRestriction::CannotBeRegenerated,
            )])
        }
        _ => Err(LoweringError::Unsupported("v2:static-rule-restriction")),
    }
}

fn condition_mentions_your_turn(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn) => true,
        v2::ConditionExpr::Not(inner) => condition_mentions_your_turn(inner),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            condition_mentions_your_turn(a) || condition_mentions_your_turn(b)
        }
        _ => false,
    }
}

fn lower_player_restriction_into_program(
    player: v2::PlayerRef,
    restriction: v2::PlayerRestrictionKind,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if matches!(
        restriction,
        v2::PlayerRestrictionKind::CantCastSpells | v2::PlayerRestrictionKind::CantPlayLands
    ) {
        let rel = lower_static_player_relation(player)?;
        let (cond, player_condition) = lower_opt_player_scoped_static_cond(condition, ctx)?;
        let rule = match restriction {
            v2::PlayerRestrictionKind::CantCastSpells => StaticRestriction::ProhibitCasting {
                player: rel,
                filter: Box::new(SpellFilter::any()),
                player_condition,
            },
            v2::PlayerRestrictionKind::CantPlayLands => StaticRestriction::CantPlayLands {
                player: rel,
                player_condition,
            },
            _ => unreachable!(),
        };
        return push_static_ability(
            program,
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule,
            },
            cond,
        );
    }
    let cond = lower_opt_static_cond(condition, ctx)?;
    let ability = match restriction {
        v2::PlayerRestrictionKind::CantCastSpells => {
            let rel = lower_static_player_relation(player)?;
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::ProhibitCasting {
                    player: rel,
                    filter: Box::new(SpellFilter::any()),
                    player_condition: None,
                },
            }
        }
        v2::PlayerRestrictionKind::CantActivateAbilities { except_mana } => {
            if !matches!(player, v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer)
                || condition.is_some_and(condition_mentions_your_turn)
            {
                return Err(LoweringError::Unsupported(
                    "v2:static-player-cant-activate-abilities",
                ));
            }
            let rule = if except_mana {
                StaticRestriction::PreventMatchingNonManaActivations(Box::default())
            } else {
                StaticRestriction::PreventMatchingActivations {
                    selector: Box::default(),
                    tap_cost_only: false,
                }
            };
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule,
            }
        }
        v2::PlayerRestrictionKind::CastOnlyAsSorcery => match player {
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::OpponentsSorceryOnly,
                }
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-cast-only-as-sorcery-player",
                ));
            }
        },
        v2::PlayerRestrictionKind::PlaysWithHandRevealed => {
            let opponents_only = match player {
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => true,
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => false,
                _ => {
                    return Err(LoweringError::Unsupported("v2:static-reveal-hands-player"));
                }
            };
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::RevealHands { opponents_only },
            }
        }
        v2::PlayerRestrictionKind::CantGainLife => {
            let rule = match player {
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    StaticRestriction::OpponentsCannotGainLife
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    StaticRestriction::PlayersCannotGainLife
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-cant-gain-life-player",
                    ));
                }
            };
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule,
            }
        }
        v2::PlayerRestrictionKind::CantSearchLibraries => {
            let rel = lower_static_player_relation(player)?;
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::PlayersCantSearchLibraries(rel),
            }
        }
        v2::PlayerRestrictionKind::CantDrawMoreThanOne => match player {
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                StaticContinuousAbility::DrawRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDrawRule::OpponentsAtMostOne,
                }
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-cant-draw-more-than-one-player",
                ));
            }
        },
        v2::PlayerRestrictionKind::CantDrawCards => match player {
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                StaticContinuousAbility::DrawRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDrawRule::PlayersCannotDraw,
                }
            }
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                StaticContinuousAbility::DrawRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDrawRule::OpponentsCannotDraw,
                }
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-cant-draw-cards-player",
                ));
            }
        },
        v2::PlayerRestrictionKind::CantCastMoreThanOnePerTurn => {
            let rule = match player {
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    StaticRestriction::OneSpellPerTurn
                }
                v2::PlayerRef::You => StaticRestriction::ControllerOneSpellPerTurn,
                v2::PlayerRef::EnchantedPlayer => StaticRestriction::EnchantedPlayerCastLimit,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-one-spell-per-turn-player",
                    ));
                }
            };
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule,
            }
        }
        v2::PlayerRestrictionKind::NoMaxHandSize => {
            let rule = match player {
                v2::PlayerRef::You => StaticDrawRule::NoMaximumHandSize,
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    StaticDrawRule::AllPlayersNoMaximumHandSize
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-no-max-hand-size-player",
                    ));
                }
            };
            StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule,
            }
        }
        v2::PlayerRestrictionKind::CantWinGame => {
            return Err(LoweringError::Unsupported("v2:static-cant-win-game-alone"));
        }
        v2::PlayerRestrictionKind::CantLoseGame => match player {
            v2::PlayerRef::You => StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::ControllerCantLoseGame,
            },
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-cant-lose-game-player",
                ));
            }
        },
        v2::PlayerRestrictionKind::CantPlayFromHand => {
            return Err(LoweringError::Unsupported("v2:static-cant-play-from-hand"));
        }
        v2::PlayerRestrictionKind::DontLoseUnspentMana(colors) => {
            let players = match player {
                v2::PlayerRef::You => PlayerRelation::Controller,
                v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                    PlayerRelation::Opponent
                }
                v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => {
                    PlayerRelation::AnyParticipant
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-retain-mana-non-controller",
                    ));
                }
            };
            let mask = lower_color_mask(colors);
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::RetainMana {
                        colors: mask,
                        include_colorless: mask.is_empty(),
                        players,
                    },
                },
                cond,
            )?;
            return Ok(());
        }
        v2::PlayerRestrictionKind::ConvertUnspentMana(colors) => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:static-convert-mana-non-controller",
                ));
            }
            let color_set = lower_color_set(colors);
            let mt = if color_set.is_empty() {
                spellwake_engine::mana::ManaType::Colourless
            } else if color_set.len() == 1 {
                crate::v2_lowering::atoms::color_to_mana_type(color_set.into_iter().next().unwrap())
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:static-convert-mana-multi-color",
                ));
            };
            StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::ConvertUnspentMana(mt),
            }
        }
        v2::PlayerRestrictionKind::CantCastDuringEarlyTurns { max_turn } => {
            if player != v2::PlayerRef::You || cond.is_some() || max_turn == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:static-cant-cast-early-turns",
                ));
            }
            let restriction = CastTimingRestriction::NotDuringControllersFirstNTurns(max_turn);
            program.cast_timing = Some(match program.cast_timing.take() {
                None => restriction,
                Some(CastTimingRestriction::All(mut items)) => {
                    items.push(restriction);
                    CastTimingRestriction::All(items)
                }
                Some(prev) => CastTimingRestriction::All(vec![prev, restriction]),
            });
            return Ok(());
        }
        v2::PlayerRestrictionKind::CantActivateLoyaltyAbilities => match player {
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::PreventLoyaltyActivations,
                }
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-cant-activate-loyalty-player",
                ));
            }
        },
        v2::PlayerRestrictionKind::CantGetPoisonCounters => {
            let rel = lower_static_player_relation(player)?;
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::PreventCounters {
                    selector: None,
                    players: Some(rel),
                    counter_kind: Some(EngineCounterKind::Poison),
                    prevent_removal: false,
                    max_counters: None,
                },
            }
        }
        v2::PlayerRestrictionKind::CantPlayLands => {
            let rel = lower_static_player_relation(player)?;
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::CantPlayLands {
                    player: rel,
                    player_condition: None,
                },
            }
        }
        v2::PlayerRestrictionKind::LifeTotalCantChange => match player {
            v2::PlayerRef::You => StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::ControllerLifeTotalCantChange { damage_only: false },
            },
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-life-total-cant-change-player",
                ));
            }
        },
        v2::PlayerRestrictionKind::CantPayLifeForCosts { except_mana } => {
            if !matches!(player, v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer) {
                return Err(LoweringError::Unsupported(
                    "v2:static-cant-pay-life-for-costs",
                ));
            }
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::ProhibitLifeAndCreatureCosts(
                    spellwake_engine::characteristics::ProhibitedCostScope::LifeOnly {
                        except_mana,
                    },
                ),
            }
        }
        v2::PlayerRestrictionKind::CantCycle => {
            return Err(LoweringError::Unsupported("v2:static-cant-cycle"));
        }
        v2::PlayerRestrictionKind::CantSpendManaToCastSelf => {
            return Err(LoweringError::Unsupported(
                "v2:static-cant-spend-mana-to-cast-self",
            ));
        }
        v2::PlayerRestrictionKind::CantVentureMoreThanOncePerTurn => {
            return Err(LoweringError::Unsupported(
                "v2:static-cant-venture-more-than-once",
            ));
        }
        v2::PlayerRestrictionKind::CantLoseLife => {
            return Err(LoweringError::Unsupported("v2:static-cant-lose-life"));
        }
        v2::PlayerRestrictionKind::OnlyUntapChosenType(_) => {
            return Err(LoweringError::Unsupported(
                "v2:static-only-untap-chosen-type",
            ));
        }
        v2::PlayerRestrictionKind::RevealEachCardDrawn => {
            return Err(LoweringError::Unsupported(
                "v2:static-reveal-each-card-drawn",
            ));
        }
        v2::PlayerRestrictionKind::CantActivateNonManaOrLoyalty => {
            return Err(LoweringError::Unsupported(
                "v2:static-cant-activate-nonmana-or-loyalty",
            ));
        }
        v2::PlayerRestrictionKind::CantBecomeMonarch => {
            return Err(LoweringError::Unsupported("v2:static-cant-become-monarch"));
        }
        v2::PlayerRestrictionKind::CantBlockWithMoreThanOne => {
            return Err(LoweringError::Unsupported(
                "v2:static-cant-block-with-more-than-one",
            ));
        }
        v2::PlayerRestrictionKind::DrawFromBottom => {
            return Err(LoweringError::Unsupported("v2:static-draw-from-bottom"));
        }
        v2::PlayerRestrictionKind::PlayAnyNumberOfLands => {
            let rel = lower_static_player_relation(player)?;
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::UnlimitedLandPlays { player: rel },
            }
        }
        v2::PlayerRestrictionKind::AttackOnlyChosenDirection {
            include_planeswalkers: true,
        } if player == v2::PlayerRef::EachPlayer && cond.is_none() => {
            push_attack_requirement(program, AttackRequirement::AttackOnlyChosenDirection);
            return Ok(());
        }
        v2::PlayerRestrictionKind::AttackOnlyChosenDirection { .. } => {
            return Err(LoweringError::Unsupported(
                "v2:static-attack-only-chosen-direction",
            ));
        }
    };
    push_static_ability(program, ability, cond)
}

fn lower_set_subtypes_into_program(
    subject: &v2::SubjectRef,
    subtypes: &[String],
    keep_existing: bool,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if subtypes.is_empty() {
        return Err(LoweringError::Unsupported("v2:static-set-subtypes-empty"));
    }
    let selector = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
    let mut creature_subs = BTreeSet::new();
    let mut land_subs = BTreeSet::new();
    let mut artifact_subs = BTreeSet::new();
    let mut enchantment_subs = BTreeSet::new();

    for raw in subtypes {
        if let Some(lt) = LowerCtx::lookup_land_type(raw) {
            land_subs.insert(lt);
        } else if let Some(ct) = ctx.lookup_creature_type(raw) {
            creature_subs.insert(ct);
        } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
            artifact_subs.insert(at);
        } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
            enchantment_subs.insert(et);
        } else {
            return Err(LoweringError::Unsupported("v2:static-set-subtypes-unknown"));
        }
    }

    let base = StaticTypeChange {
        land_subtypes: if land_subs.is_empty() {
            SubtypeOperation::Keep
        } else if keep_existing {
            SubtypeOperation::Add(StaticLandSubtypeOperand::Literal(land_subs))
        } else {
            SubtypeOperation::Set(StaticLandSubtypeOperand::Literal(land_subs))
        },
        supertypes: TypeOperation::Keep,
        types: TypeOperation::Keep,
        subtypes: if creature_subs.is_empty() {
            SubtypeOperation::Keep
        } else if keep_existing {
            SubtypeOperation::Add(StaticSubtypeOperand::Literal(creature_subs))
        } else {
            SubtypeOperation::Set(StaticSubtypeOperand::Literal(creature_subs))
        },
    };

    let part = if artifact_subs.is_empty() && enchantment_subs.is_empty() {
        StaticPart::Type(base)
    } else {
        StaticPart::TypeWithSubtypes {
            base,
            artifact_subtypes: if artifact_subs.is_empty() {
                SubtypeOperation::Keep
            } else if keep_existing {
                SubtypeOperation::Add(artifact_subs)
            } else {
                SubtypeOperation::Set(artifact_subs)
            },
            enchantment_subtypes: if enchantment_subs.is_empty() {
                SubtypeOperation::Keep
            } else if keep_existing {
                SubtypeOperation::Add(enchantment_subs)
            } else {
                SubtypeOperation::Set(enchantment_subs)
            },
        }
    };

    push_static_ability(
        program,
        StaticContinuousAbility::Battlefield {
            id: ctx.alloc_static_id(),
            selector,
            parts: StaticParts(vec![part]),
        },
        None,
    )
}

fn lower_set_card_types_into_program(
    subject: &v2::SubjectRef,
    card_types: AstCardTypeMask,
    keep_existing: bool,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let types = lower_card_type_set(card_types);
    if types.is_empty() {
        return Err(LoweringError::Unsupported("v2:static-set-card-types-empty"));
    }
    let selector = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
    let type_op = if keep_existing {
        TypeOperation::Add(types)
    } else {
        TypeOperation::Set(types)
    };
    let part = StaticPart::Type(StaticTypeChange {
        land_subtypes: SubtypeOperation::Keep,
        supertypes: TypeOperation::Keep,
        types: type_op,
        subtypes: SubtypeOperation::Keep,
    });
    push_static_ability(
        program,
        StaticContinuousAbility::Battlefield {
            id: ctx.alloc_static_id(),
            selector,
            parts: StaticParts(vec![part]),
        },
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn lower_bound_xy_pt_static(
    subject: &v2::SubjectRef,
    power: v2::PtDelta,
    toughness: v2::PtDelta,
    grant_keywords: &[v2::KeywordSpec],
    condition: Option<&v2::ConditionExpr>,
    x_expr: Option<&v2::ValueExpr>,
    y_expr: Option<&v2::ValueExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let selector = lower_subject_to_permanent_selector(subject, ctx)?;
    let has_chosen_player = program_has_entry_chosen_player(program);
    let prev_self_ant = ctx.self_antecedent;
    let prev_host_ant = ctx.attached_host_antecedent;
    if matches!(subject, v2::SubjectRef::SelfObject) {
        ctx.self_antecedent = true;
    } else if matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EquippedCreature
                | v2::AnaphoraRef::EnchantedCreature
                | v2::AnaphoraRef::EnchantedPermanent
        )
    ) {
        ctx.attached_host_antecedent = true;
    }
    let axis = |delta: v2::PtDelta, ctx: &mut LowerCtx<'_>| -> LowerResult<NumericExpression> {
        match delta {
            v2::PtDelta::Fixed(n) => {
                Ok(NumericExpression::Literal(RulesInteger::from(i64::from(n))))
            }
            v2::PtDelta::PlusX => {
                let expr = x_expr.ok_or(LoweringError::Unsupported("v2:static-unbound-x-pt"))?;
                lower_world_numeric_expr(expr, has_chosen_player, ctx)
            }
            v2::PtDelta::MinusX => {
                let expr = x_expr.ok_or(LoweringError::Unsupported("v2:static-unbound-x-pt"))?;
                let base = lower_world_numeric_expr(expr, has_chosen_player, ctx)?;
                Ok(NumericExpression::Scale {
                    expr: Box::new(base),
                    multiplier: RulesInteger::from(-1),
                    offset: RulesInteger::from(0),
                })
            }
            v2::PtDelta::PlusY => {
                let expr =
                    y_expr.ok_or(LoweringError::Unsupported("v2:stage4c:static-unbound-y-pt"))?;
                lower_world_numeric_expr(expr, has_chosen_player, ctx)
            }
            v2::PtDelta::MinusY => {
                let expr =
                    y_expr.ok_or(LoweringError::Unsupported("v2:stage4c:static-unbound-y-pt"))?;
                let base = lower_world_numeric_expr(expr, has_chosen_player, ctx)?;
                Ok(NumericExpression::Scale {
                    expr: Box::new(base),
                    multiplier: RulesInteger::from(-1),
                    offset: RulesInteger::from(0),
                })
            }
        }
    };
    let pair_res = (|| -> LowerResult<NumericPair> {
        let p = axis(power, ctx)?;
        let t = axis(toughness, ctx)?;
        Ok(NumericPair {
            power: p,
            toughness: t,
        })
    })();
    let cond_res = if pair_res.is_ok() {
        lower_opt_static_cond(condition, ctx)
    } else {
        Ok(None)
    };
    ctx.self_antecedent = prev_self_ant;
    ctx.attached_host_antecedent = prev_host_ant;
    let pair = pair_res?;
    let mut parts = vec![StaticPart::ModifyPT(pair)];
    if !grant_keywords.is_empty() {
        append_battlefield_keyword_grants(grant_keywords, &mut parts, ctx)?;
    }
    let cond = cond_res?;
    push_static_ability(
        program,
        StaticContinuousAbility::Battlefield {
            id: ctx.alloc_static_id(),
            selector,
            parts: StaticParts(parts),
        },
        cond,
    )
}

fn lower_bind_variable_into_program(
    var: v2::VarName,
    expr: &v2::ValueExpr,
    inner: &v2::StaticAbility,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    // Support nested X/Y or standalone Y bindings for `+X/+Y` continuous P/T modifiers.
    if let v2::StaticAbility::BindVariable {
        var: inner_var,
        expr: inner_expr,
        inner: leaf,
    } = inner
        && let v2::StaticAbility::ContinuousModifyPT {
            subject,
            power,
            toughness,
            grant_keywords,
            scale: None,
            condition,
        } = leaf.as_ref()
    {
        match (var, *inner_var) {
            (v2::VarName::X, v2::VarName::Y) => {
                let (ns, _) = subst_var_x_in_subject(subject, expr);
                let (nc, _) = subst_var_x_in_opt_cond(condition, expr);
                let (mut ny, _) = subst_var_x_in_value(inner_expr, expr);
                if matches!(
                    expr,
                    v2::ValueExpr::ObjectStat { subject: s, .. }
                        if matches!(
                            s.as_ref(),
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard
                            )
                        )
                ) && let v2::ValueExpr::ObjectStat {
                    subject: ref mut ys,
                    ..
                } = ny
                    && matches!(ys.as_ref(), v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
                {
                    **ys = v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheExiledCard);
                }
                return lower_bound_xy_pt_static(
                    &ns,
                    *power,
                    *toughness,
                    grant_keywords,
                    nc.as_ref(),
                    Some(expr),
                    Some(&ny),
                    program,
                    ctx,
                );
            }
            (v2::VarName::Y, v2::VarName::X) => {
                let (ns, _) = subst_var_x_in_subject(subject, inner_expr);
                let (nc, _) = subst_var_x_in_opt_cond(condition, inner_expr);
                return lower_bound_xy_pt_static(
                    &ns,
                    *power,
                    *toughness,
                    grant_keywords,
                    nc.as_ref(),
                    Some(inner_expr),
                    Some(expr),
                    program,
                    ctx,
                );
            }
            _ => {}
        }
    }
    if var == v2::VarName::Y {
        if let v2::StaticAbility::ContinuousModifyPT {
            subject,
            power,
            toughness,
            grant_keywords,
            scale: None,
            condition,
        } = inner
        {
            return lower_bound_xy_pt_static(
                subject,
                *power,
                *toughness,
                grant_keywords,
                condition.as_ref(),
                None,
                Some(expr),
                program,
                ctx,
            );
        }
        return Err(LoweringError::Unsupported("v2:static-bind-non-x-var"));
    }
    if var != v2::VarName::X {
        return Err(LoweringError::Unsupported("v2:static-bind-non-x-var"));
    }
    if let v2::StaticAbility::AttackTax {
        target,
        cost,
        per_creature,
    } = inner
        && let Some(symbol) = lower_bound_x_attack_tax_symbol(expr)
    {
        let effective_mana = if *per_creature || symbol == AttackCostSymbol::CountersOnAttacker {
            match cost {
                v2::Cost::Mana(mc) => Some(mc),
                _ => None,
            }
        } else {
            extract_per_attacker_scaled_mana(cost, target)
        };
        if let Some(mc) = effective_mana
            && matches!(mc.symbols.as_slice(), [v2::ManaSymbol::VariableX])
        {
            let protect_player = match target {
                v2::SubjectRef::Player(v2::PlayerRef::You) => true,
                v2::SubjectRef::Compound(parts) if is_you_and_your_planeswalkers(parts) => true,
                v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
                    if is_your_planeswalkers_filter(f) =>
                {
                    false
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:static-attack-tax-target"));
                }
            };
            push_attack_requirement(
                program,
                AttackRequirement::PayPerAttacker {
                    protect_player,
                    symbol,
                },
            );
            return Ok(());
        }
    }
    // Dynamic Soulshift X (e.g. Kodama of the Center Tree: "has soulshift X, where X is ...").
    if let v2::StaticAbility::GrantKeywords {
        subject: v2::SubjectRef::SelfObject,
        keywords,
        condition: None,
    } = inner
        && let [
            v2::KeywordSpec {
                kind: v2::KeywordKind::Soulshift,
                param: Some(v2::KeywordParam::VariableX),
            },
        ] = keywords.as_slice()
    {
        let spirit_filter = v2::ObjectFilter {
            subtypes: vec!["Spirit".to_string()],
            zones: vec![v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::You,
            }],
            stat_bounds: vec![v2::StatBound {
                stat: spellwake_oracle_compiler::ast::StatKind::ManaValue,
                op: spellwake_oracle_compiler::ast::CompareOp::Le,
                value: Box::new(expr.clone()),
            }],
            any_card: true,
            ..Default::default()
        };
        let return_effect = v2::Effect::Optional {
            actor: v2::PlayerRef::You,
            body: vec![v2::Effect::ZoneOp {
                actor: v2::PlayerRef::You,
                op: v2::ZoneOpKind::Move,
                subject: v2::SubjectRef::TargetObject {
                    filter: Box::new(spirit_filter),
                    count: v2::TargetCount::Exact(1),
                    another: false,
                },
                from: Vec::new(),
                to: Some(v2::ZoneDest {
                    zone: v2::ZoneKind::Hand,
                    owner: v2::ZoneOwner::Default,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                }),
                modifiers: v2::EntryModifiers::default(),
                except: None,
                count: None,
            }],
        };
        let body = crate::v2_lowering::effect::lower_effect_body(&[return_effect], ctx)?;
        program.triggered.push(TriggeredAbility {
            id: ctx.alloc_triggered_id(),
            condition: TriggerSpec::dies(ObjectFilter::self_object()),
            grouping: TriggerGrouping::EachOccurrence,
            body,
        });
        return Ok(());
    }
    // Sliver Gravemother / Graywater's Fixer: "Each <filter> card in your graveyard has encore {X}, where X is its mana value."
    if let v2::StaticAbility::GrantKeywords {
        subject,
        keywords,
        condition,
    } = inner
        && matches!(
            expr,
            v2::ValueExpr::ObjectStat {
                subject: s,
                stat: StatKind::ManaValue,
            } if matches!(
                s.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::ThatCreature
                )
            )
        )
        && let [
            v2::KeywordSpec {
                kind: v2::KeywordKind::Encore,
                param: Some(v2::KeywordParam::Cost(costs)),
            },
        ] = keywords.as_slice()
        && matches!(
            costs.as_slice(),
            [v2::Cost::Mana(mc)] if matches!(mc.symbols.as_slice(), [v2::ManaSymbol::VariableX])
        )
    {
        return lower_grant_keywords_into_program(
            subject,
            &[v2::KeywordSpec {
                kind: v2::KeywordKind::Encore,
                param: None,
            }],
            condition.as_ref(),
            program,
            ctx,
        );
    }
    // Target-stat activation cost reduction (e.g. Belt of Giant Strength:
    // "Equip {10}. This ability costs {X} less to activate, where X is the power of the creature it targets.")
    if let v2::StaticAbility::ActivationCostModifier {
        scope: v2::ActivationCostScope::ThisAbility | v2::ActivationCostScope::SelfEquip { .. },
        less: true,
        delta,
        scale: None,
        min_mana: None,
        condition: None,
        ..
    } = inner
        && matches!(delta.symbols.as_slice(), [v2::ManaSymbol::VariableX])
        && let v2::ValueExpr::ObjectStat { subject, stat } = expr
        && let v2::SubjectRef::Group(flt) = subject.as_ref()
        && flt
            .predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::TargetOfSpell))
        && let Some(last_ab) = program.activated.last()
    {
        let stat_kind = match stat {
            StatKind::Power => spellwake_engine::program::ObjectStatKind::Power,
            StatKind::Toughness => spellwake_engine::program::ObjectStatKind::Toughness,
            StatKind::ManaValue => spellwake_engine::program::ObjectStatKind::ManaValue,
            _ => return Err(LoweringError::Unsupported("v2:value:object-stat-subject")),
        };
        program.activation_tables.cost_reductions.insert(
            last_ab.id,
            EngineValueExpr::ObjectStat {
                subject: spellwake_engine::program::ValueObjectRef::TriggerSubject,
                stat: stat_kind,
            },
        );
        return Ok(());
    }
    // Kentaro, the Smiling Cat: "You may pay {X} rather than pay the mana cost for <filter> spells you cast, where X is that spell's mana value."
    if let v2::StaticAbility::ZoneCastPermission {
        player,
        filter,
        subject: None,
        zone: None,
        mode: v2::CastPermissionMode::AlternativeCost(costs),
        condition,
    } = inner
        && matches!(
            expr,
            v2::ValueExpr::ObjectStat {
                subject: s,
                stat: StatKind::ManaValue,
            } if matches!(
                s.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::ThatSpell
                )
            )
        )
        && matches!(
            costs.as_slice(),
            [v2::Cost::Mana(mc)] if matches!(mc.symbols.as_slice(), [v2::ManaSymbol::VariableX])
        )
    {
        let each_player = match player {
            v2::PlayerRef::You => false,
            v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
            _ => return Err(LoweringError::Unsupported("v2:static-alt-cost-player")),
        };
        let sf = match filter {
            Some(f) => lower_spell_filter(f, ctx)?,
            None => SpellFilter::any(),
        };
        let cond = lower_opt_static_cond(condition.as_ref(), ctx)?;
        return push_static_ability(
            program,
            StaticContinuousAbility::CostModifier {
                id: ctx.alloc_static_id(),
                modifier: SpellCostModifier::AlternativeForMatching {
                    filter: sf,
                    mana: ManaCost::free(),
                    once_each_turn: false,
                    own_turn_only: false,
                    pay_life_mv: false,
                    pay_generic_mv: true,
                    each_player,
                    extra_cost: None,
                    grant_flash: false,
                },
            },
            cond,
        );
    }
    // Minthara / Volcano Hellion: "This creature has ward/echo {X}, where X is <expr>."
    if let v2::StaticAbility::GrantKeywords {
        subject: v2::SubjectRef::SelfObject,
        keywords,
        condition: None,
    } = inner
        && let [
            v2::KeywordSpec {
                kind,
                param: Some(v2::KeywordParam::Cost(costs)),
            },
        ] = keywords.as_slice()
        && matches!(kind, v2::KeywordKind::Ward | v2::KeywordKind::Echo)
        && matches!(
            costs.as_slice(),
            [v2::Cost::Mana(mc)] if matches!(mc.symbols.as_slice(), [v2::ManaSymbol::VariableX])
        )
    {
        let extra_generic = lower_value_expr(expr, ctx)?;
        let trigger = match kind {
            v2::KeywordKind::Ward => {
                crate::v2_lowering::keywords::lower_dynamic_ward_trigger(extra_generic, ctx)
            }
            v2::KeywordKind::Echo => {
                crate::v2_lowering::keywords::lower_dynamic_echo_trigger(extra_generic, ctx)
            }
            _ => unreachable!(),
        };
        program.triggered.push(trigger);
        return Ok(());
    }
    let effective_expr: std::borrow::Cow<'_, v2::ValueExpr> =
        if matches!(expr, v2::ValueExpr::PriorDifference)
            && let v2::StaticAbility::CostModifier { condition, .. } = inner
        {
            match condition {
                Some(v2::ConditionExpr::Compare { lhs, op, rhs }) => match op {
                    spellwake_oracle_compiler::ast::CompareOp::Lt
                    | spellwake_oracle_compiler::ast::CompareOp::Le => {
                        std::borrow::Cow::Owned(v2::ValueExpr::Sub(rhs.clone(), lhs.clone()))
                    }
                    spellwake_oracle_compiler::ast::CompareOp::Gt
                    | spellwake_oracle_compiler::ast::CompareOp::Ge => {
                        std::borrow::Cow::Owned(v2::ValueExpr::Sub(lhs.clone(), rhs.clone()))
                    }
                    spellwake_oracle_compiler::ast::CompareOp::Eq => {
                        std::borrow::Cow::Borrowed(expr)
                    }
                },
                Some(v2::ConditionExpr::Not(inner_cond))
                    if let v2::ConditionExpr::PlayerCheck {
                        player,
                        kind: v2::PlayerConditionKind::LifeAboveStarting { margin: 0 },
                    } = inner_cond.as_ref() =>
                {
                    std::borrow::Cow::Owned(v2::ValueExpr::Sub(
                        Box::new(v2::ValueExpr::StartingLifeTotal(*player)),
                        Box::new(v2::ValueExpr::PlayerStat {
                            player: *player,
                            stat: spellwake_oracle_compiler::ast::PlayerStatKind::LifeTotal,
                        }),
                    ))
                }
                _ => std::borrow::Cow::Borrowed(expr),
            }
        } else {
            std::borrow::Cow::Borrowed(expr)
        };
    let rewritten = subst_var_x_in_static(inner, &effective_expr)
        .ok_or(LoweringError::Unsupported("v2:static-bind-variable"))?;
    lower_static_into_program(&rewritten, program, ctx)
}

fn subst_var_x_in_value(val: &v2::ValueExpr, replacement: &v2::ValueExpr) -> (v2::ValueExpr, bool) {
    match val {
        v2::ValueExpr::Var(v2::VarName::X) => (replacement.clone(), true),
        v2::ValueExpr::Add(a, b) => {
            let (na, ca) = subst_var_x_in_value(a, replacement);
            let (nb, cb) = subst_var_x_in_value(b, replacement);
            (v2::ValueExpr::Add(Box::new(na), Box::new(nb)), ca || cb)
        }
        v2::ValueExpr::Sub(a, b) => {
            let (na, ca) = subst_var_x_in_value(a, replacement);
            let (nb, cb) = subst_var_x_in_value(b, replacement);
            (v2::ValueExpr::Sub(Box::new(na), Box::new(nb)), ca || cb)
        }
        v2::ValueExpr::Mul(a, b) => {
            let (na, ca) = subst_var_x_in_value(a, replacement);
            let (nb, cb) = subst_var_x_in_value(b, replacement);
            (v2::ValueExpr::Mul(Box::new(na), Box::new(nb)), ca || cb)
        }
        v2::ValueExpr::Min(a, b) => {
            let (na, ca) = subst_var_x_in_value(a, replacement);
            let (nb, cb) = subst_var_x_in_value(b, replacement);
            (v2::ValueExpr::Min(Box::new(na), Box::new(nb)), ca || cb)
        }
        v2::ValueExpr::Div {
            expr,
            denom,
            rounding,
        } => {
            let (ne, ce) = subst_var_x_in_value(expr, replacement);
            (
                v2::ValueExpr::Div {
                    expr: Box::new(ne),
                    denom: *denom,
                    rounding: *rounding,
                },
                ce,
            )
        }
        v2::ValueExpr::DifferenceBetween(a, b) => {
            let (na, ca) = subst_var_x_in_value(a, replacement);
            let (nb, cb) = subst_var_x_in_value(b, replacement);
            (
                v2::ValueExpr::DifferenceBetween(Box::new(na), Box::new(nb)),
                ca || cb,
            )
        }
        v2::ValueExpr::Count(flt) => {
            let (nf, cf) = subst_var_x_in_filter(flt, replacement);
            (v2::ValueExpr::Count(Box::new(nf)), cf)
        }
        v2::ValueExpr::AggregateStat { op, stat, filter } => {
            let (nf, cf) = subst_var_x_in_filter(filter, replacement);
            (
                v2::ValueExpr::AggregateStat {
                    op: *op,
                    stat: *stat,
                    filter: Box::new(nf),
                },
                cf,
            )
        }
        other => (other.clone(), false),
    }
}

fn rewrite_x_mana_cost_to_generic(mc: &v2::ManaCost) -> Option<v2::ManaCost> {
    if mc.symbols.is_empty() {
        return None;
    }
    let mut x_count: u8 = 0;
    for sym in &mc.symbols {
        if matches!(sym, v2::ManaSymbol::VariableX) {
            x_count = x_count.checked_add(1)?;
        } else {
            return None;
        }
    }
    if x_count == 0 {
        return None;
    }
    Some(v2::ManaCost {
        symbols: vec![v2::ManaSymbol::Generic(u16::from(x_count))],
    })
}

fn subst_var_x_in_replacement(
    rep: &v2::Replacement,
    expr: &v2::ValueExpr,
) -> Option<v2::Replacement> {
    match rep {
        v2::Replacement::EntersWithCounters {
            subject,
            kind,
            count,
            additional,
        } => {
            let (nc, changed) = subst_var_x_in_value(count, expr);
            changed.then(|| v2::Replacement::EntersWithCounters {
                subject: subject.clone(),
                kind: kind.clone(),
                count: nc,
                additional: *additional,
            })
        }
        v2::Replacement::DamageRule(v2::DamageReplacement::ModifyDynamic {
            source,
            target,
            add,
        }) => {
            let (na, changed) = subst_var_x_in_value(add, expr);
            changed.then(|| {
                v2::Replacement::DamageRule(v2::DamageReplacement::ModifyDynamic {
                    source: source.clone(),
                    target: target.clone(),
                    add: na,
                })
            })
        }
        v2::Replacement::DamageRule(v2::DamageReplacement::ModifyNoncombat {
            source,
            target,
            add,
        }) => {
            let (na, changed) = subst_var_x_in_value(add, expr);
            changed.then(|| {
                v2::Replacement::DamageRule(v2::DamageReplacement::ModifyNoncombat {
                    source: source.clone(),
                    target: target.clone(),
                    add: na,
                })
            })
        }
        v2::Replacement::DamageRule(v2::DamageReplacement::PreventFixed {
            source,
            target,
            amount,
        }) => {
            let (na, changed) = subst_var_x_in_value(amount, expr);
            changed.then(|| {
                v2::Replacement::DamageRule(v2::DamageReplacement::PreventFixed {
                    source: source.clone(),
                    target: target.clone(),
                    amount: na,
                })
            })
        }
        v2::Replacement::DamageRule(v2::DamageReplacement::PreventCombatFixed {
            source,
            target,
            amount,
        }) => {
            let (na, changed) = subst_var_x_in_value(amount, expr);
            changed.then(|| {
                v2::Replacement::DamageRule(v2::DamageReplacement::PreventCombatFixed {
                    source: source.clone(),
                    target: target.clone(),
                    amount: na,
                })
            })
        }
        v2::Replacement::ConditionalEnters { condition, inner } => {
            let ni = subst_var_x_in_replacement(inner, expr)?;
            Some(v2::Replacement::ConditionalEnters {
                condition: condition.clone(),
                inner: Box::new(ni),
            })
        }
        v2::Replacement::Compound(items) => {
            let mut any_changed = false;
            let mut new_items = Vec::with_capacity(items.len());
            for item in items {
                if let Some(rewritten) = subst_var_x_in_replacement(item, expr) {
                    new_items.push(rewritten);
                    any_changed = true;
                } else {
                    new_items.push(item.clone());
                }
            }
            any_changed.then_some(v2::Replacement::Compound(new_items))
        }
        _ => None,
    }
}

fn subst_var_x_in_filter(
    flt: &v2::ObjectFilter,
    replacement: &v2::ValueExpr,
) -> (v2::ObjectFilter, bool) {
    let mut changed = false;
    let mut out = flt.clone();
    for bound in &mut out.stat_bounds {
        let (nv, c) = subst_var_x_in_value(&bound.value, replacement);
        if c {
            *bound.value = nv;
            changed = true;
        }
    }
    for pred in &mut out.predicates {
        if let v2::FilterPredicate::AnyOf(branches) = pred {
            for b in branches {
                let (nb, c) = subst_var_x_in_filter(b, replacement);
                if c {
                    *b = nb;
                    changed = true;
                }
            }
        }
    }
    (out, changed)
}

fn subst_var_x_in_subject(
    subj: &v2::SubjectRef,
    replacement: &v2::ValueExpr,
) -> (v2::SubjectRef, bool) {
    match subj {
        v2::SubjectRef::Each(flt) => {
            let (nf, c) = subst_var_x_in_filter(flt, replacement);
            (v2::SubjectRef::Each(Box::new(nf)), c)
        }
        v2::SubjectRef::All(flt) => {
            let (nf, c) = subst_var_x_in_filter(flt, replacement);
            (v2::SubjectRef::All(Box::new(nf)), c)
        }
        v2::SubjectRef::Group(flt) => {
            let (nf, c) = subst_var_x_in_filter(flt, replacement);
            (v2::SubjectRef::Group(Box::new(nf)), c)
        }
        v2::SubjectRef::Compound(items) => {
            let mut any_changed = false;
            let mut new_items = Vec::with_capacity(items.len());
            for item in items {
                let (ni, c) = subst_var_x_in_subject(item, replacement);
                any_changed |= c;
                new_items.push(ni);
            }
            (v2::SubjectRef::Compound(new_items), any_changed)
        }
        other => (other.clone(), false),
    }
}

fn subst_var_x_in_opt_cond(
    cond: &Option<v2::ConditionExpr>,
    replacement: &v2::ValueExpr,
) -> (Option<v2::ConditionExpr>, bool) {
    match cond {
        Some(c) => {
            let (nc, ch) = subst_var_x_in_cond(c, replacement);
            (Some(nc), ch)
        }
        None => (None, false),
    }
}

fn subst_var_x_in_rule_restriction(
    rule: &v2::RuleRestrictionKind,
    replacement: &v2::ValueExpr,
) -> (v2::RuleRestrictionKind, bool) {
    match rule {
        v2::RuleRestrictionKind::CantBeBlockedBy(f) => {
            let (nf, c) = subst_var_x_in_filter(f, replacement);
            (v2::RuleRestrictionKind::CantBeBlockedBy(Box::new(nf)), c)
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptBy(f) => {
            let (nf, c) = subst_var_x_in_filter(f, replacement);
            (
                v2::RuleRestrictionKind::CantBeBlockedExceptBy(Box::new(nf)),
                c,
            )
        }
        v2::RuleRestrictionKind::CantBlockOrBeBlockedBy(f) => {
            let (nf, c) = subst_var_x_in_filter(f, replacement);
            (
                v2::RuleRestrictionKind::CantBlockOrBeBlockedBy(Box::new(nf)),
                c,
            )
        }
        v2::RuleRestrictionKind::CanBlockOnly(f) => {
            let (nf, c) = subst_var_x_in_filter(f, replacement);
            (v2::RuleRestrictionKind::CanBlockOnly(Box::new(nf)), c)
        }
        v2::RuleRestrictionKind::CantBeTargetedBy(f) => {
            let (nf, c) = subst_var_x_in_filter(f, replacement);
            (v2::RuleRestrictionKind::CantBeTargetedBy(Box::new(nf)), c)
        }
        v2::RuleRestrictionKind::CantAttackUnlessDefendingControls(f) => {
            let (nf, c) = subst_var_x_in_filter(f, replacement);
            (
                v2::RuleRestrictionKind::CantAttackUnlessDefendingControls(Box::new(nf)),
                c,
            )
        }
        v2::RuleRestrictionKind::CantAttackUnless(cond) => {
            let (nc, c) = subst_var_x_in_cond(cond, replacement);
            (v2::RuleRestrictionKind::CantAttackUnless(Box::new(nc)), c)
        }
        v2::RuleRestrictionKind::CantBlockUnless(cond) => {
            let (nc, c) = subst_var_x_in_cond(cond, replacement);
            (v2::RuleRestrictionKind::CantBlockUnless(Box::new(nc)), c)
        }
        v2::RuleRestrictionKind::CantAttackOrBlockUnless(cond) => {
            let (nc, c) = subst_var_x_in_cond(cond, replacement);
            (
                v2::RuleRestrictionKind::CantAttackOrBlockUnless(Box::new(nc)),
                c,
            )
        }
        other => (other.clone(), false),
    }
}

fn subst_var_x_in_static(
    inner: &v2::StaticAbility,
    expr: &v2::ValueExpr,
) -> Option<v2::StaticAbility> {
    match inner {
        v2::StaticAbility::ContinuousModifyPT {
            subject,
            power,
            toughness,
            grant_keywords,
            scale: None,
            condition,
        } if matches!(power, v2::PtDelta::PlusX | v2::PtDelta::MinusX)
            || matches!(toughness, v2::PtDelta::PlusX | v2::PtDelta::MinusX) =>
        {
            let (ns, _) = subst_var_x_in_subject(subject, expr);
            let (nc, _) = subst_var_x_in_opt_cond(condition, expr);
            Some(v2::StaticAbility::ContinuousModifyPT {
                subject: ns,
                power: *power,
                toughness: *toughness,
                grant_keywords: grant_keywords.clone(),
                scale: Some(Box::new(expr.clone())),
                condition: nc,
            })
        }
        v2::StaticAbility::ContinuousModifyPT {
            subject,
            power,
            toughness,
            grant_keywords,
            scale,
            condition,
        } => {
            let (ns, cs) = subst_var_x_in_subject(subject, expr);
            let (nsc, csc) = match scale {
                Some(existing_scale) => {
                    let (v, c) = subst_var_x_in_value(existing_scale, expr);
                    (Some(Box::new(v)), c)
                }
                None => (None, false),
            };
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            (cs || csc || cc).then(|| v2::StaticAbility::ContinuousModifyPT {
                subject: ns,
                power: *power,
                toughness: *toughness,
                grant_keywords: grant_keywords.clone(),
                scale: nsc,
                condition: nc,
            })
        }
        v2::StaticAbility::DynamicBasePT { power, toughness } => {
            let (np, cp) = match power {
                Some(e) => {
                    let (ne, c) = subst_var_x_in_value(e, expr);
                    (Some(ne), c)
                }
                None => (None, false),
            };
            let (nt, ct) = match toughness {
                Some(e) => {
                    let (ne, c) = subst_var_x_in_value(e, expr);
                    (Some(ne), c)
                }
                None => (None, false),
            };
            (cp || ct).then_some(v2::StaticAbility::DynamicBasePT {
                power: np,
                toughness: nt,
            })
        }
        v2::StaticAbility::CostModifier {
            subject,
            self_spell,
            delta,
            less,
            scale,
            min_mana,
            condition,
        } => {
            let (nf, cf) = subst_var_x_in_filter(subject, expr);
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            if scale.is_none()
                && let Some(new_delta) = rewrite_x_mana_cost_to_generic(delta)
            {
                return Some(v2::StaticAbility::CostModifier {
                    subject: nf,
                    self_spell: *self_spell,
                    delta: new_delta,
                    less: *less,
                    scale: Some(expr.clone()),
                    min_mana: *min_mana,
                    condition: nc,
                });
            }
            let (nsc, csc) = match scale {
                Some(s) => {
                    let (ns, c) = subst_var_x_in_value(s, expr);
                    (Some(ns), c)
                }
                None => (None, false),
            };
            (cf || cc || csc).then(|| v2::StaticAbility::CostModifier {
                subject: nf,
                self_spell: *self_spell,
                delta: delta.clone(),
                less: *less,
                scale: nsc,
                min_mana: *min_mana,
                condition: nc,
            })
        }
        v2::StaticAbility::ActivationCostModifier {
            scope,
            activator,
            delta,
            less,
            scale,
            min_mana,
            condition,
        } => {
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            if scale.is_none()
                && let Some(new_delta) = rewrite_x_mana_cost_to_generic(delta)
            {
                return Some(v2::StaticAbility::ActivationCostModifier {
                    scope: scope.clone(),
                    activator: *activator,
                    delta: new_delta,
                    less: *less,
                    scale: Some(expr.clone()),
                    min_mana: *min_mana,
                    condition: nc,
                });
            }
            let (nsc, csc) = match scale {
                Some(s) => {
                    let (ns, c) = subst_var_x_in_value(s, expr);
                    (Some(ns), c)
                }
                None => (None, false),
            };
            let (nscope, cscope) = match scope {
                v2::ActivationCostScope::OfObjects {
                    filter,
                    except_mana,
                } => {
                    let (nf, cf) = subst_var_x_in_filter(filter, expr);
                    (
                        v2::ActivationCostScope::OfObjects {
                            filter: Box::new(nf),
                            except_mana: *except_mana,
                        },
                        cf,
                    )
                }
                v2::ActivationCostScope::SelfEquip {
                    target_filter: Some(tf),
                } => {
                    let (nf, cf) = subst_var_x_in_filter(tf, expr);
                    (
                        v2::ActivationCostScope::SelfEquip {
                            target_filter: Some(Box::new(nf)),
                        },
                        cf,
                    )
                }
                v2::ActivationCostScope::Category {
                    kind,
                    source_filter: Some(sf),
                } => {
                    let (nf, cf) = subst_var_x_in_filter(sf, expr);
                    (
                        v2::ActivationCostScope::Category {
                            kind: *kind,
                            source_filter: Some(Box::new(nf)),
                        },
                        cf,
                    )
                }
                other => (other.clone(), false),
            };
            (cc || csc || cscope).then(|| v2::StaticAbility::ActivationCostModifier {
                scope: nscope,
                activator: *activator,
                delta: delta.clone(),
                less: *less,
                scale: nsc,
                min_mana: *min_mana,
                condition: nc,
            })
        }
        v2::StaticAbility::EntersWithCountersStatic {
            subject,
            kind,
            count,
            additional,
            condition,
        } => {
            let (ns, cs) = subst_var_x_in_subject(subject, expr);
            let (ncount, ccount) = subst_var_x_in_value(count, expr);
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            (cs || ccount || cc).then(|| v2::StaticAbility::EntersWithCountersStatic {
                subject: ns,
                kind: kind.clone(),
                count: ncount,
                additional: *additional,
                condition: nc,
            })
        }
        v2::StaticAbility::ConditionalReplacement {
            condition,
            replacement,
        } => {
            let (nc, cc) = subst_var_x_in_cond(condition, expr);
            let nr = subst_var_x_in_replacement(replacement, expr);
            (cc || nr.is_some()).then(|| v2::StaticAbility::ConditionalReplacement {
                condition: nc,
                replacement: Box::new(nr.unwrap_or_else(|| replacement.as_ref().clone())),
            })
        }
        v2::StaticAbility::Conditional { condition, inner } => {
            let (nc, cc) = subst_var_x_in_cond(condition, expr);
            let ni = subst_var_x_in_static(inner, expr);
            if cc || ni.is_some() {
                Some(v2::StaticAbility::Conditional {
                    condition: nc,
                    inner: Box::new(ni.unwrap_or_else(|| inner.as_ref().clone())),
                })
            } else {
                None
            }
        }
        v2::StaticAbility::HandSize {
            player,
            rule: v2::HandSizeRule::Set(val),
        } => {
            let (nv, changed) = subst_var_x_in_value(val, expr);
            changed.then_some(v2::StaticAbility::HandSize {
                player: *player,
                rule: v2::HandSizeRule::Set(nv),
            })
        }
        v2::StaticAbility::NextSpellModifier { filter, effect } => {
            let (nf, cf) = subst_var_x_in_filter(filter, expr);
            let ne = subst_var_x_in_static(effect, expr);
            (cf || ne.is_some()).then(|| v2::StaticAbility::NextSpellModifier {
                filter: nf,
                effect: Box::new(ne.unwrap_or_else(|| effect.as_ref().clone())),
            })
        }
        v2::StaticAbility::GrantKeywords {
            subject,
            keywords,
            condition,
        } => {
            let (ns, mut any_changed) = subst_var_x_in_subject(subject, expr);
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            any_changed |= cc;
            let new_kws: Vec<v2::KeywordSpec> = keywords
                .iter()
                .map(|kw| match &kw.param {
                    Some(v2::KeywordParam::VariableX) => {
                        any_changed = true;
                        v2::KeywordSpec {
                            kind: kw.kind,
                            param: Some(v2::KeywordParam::VariableXBound(Box::new(expr.clone()))),
                        }
                    }
                    Some(v2::KeywordParam::Cost(costs))
                        if matches!(
                            costs.as_slice(),
                            [v2::Cost::Mana(mc)]
                                if mc.symbols.as_slice()
                                    == [v2::ManaSymbol::VariableX]
                        ) =>
                    {
                        any_changed = true;
                        v2::KeywordSpec {
                            kind: kw.kind,
                            param: Some(v2::KeywordParam::VariableXBound(Box::new(expr.clone()))),
                        }
                    }
                    Some(v2::KeywordParam::VariableXBound(v)) => {
                        let (nv, changed) = subst_var_x_in_value(v, expr);
                        if changed {
                            any_changed = true;
                            v2::KeywordSpec {
                                kind: kw.kind,
                                param: Some(v2::KeywordParam::VariableXBound(Box::new(nv))),
                            }
                        } else {
                            kw.clone()
                        }
                    }
                    _ => kw.clone(),
                })
                .collect();
            any_changed.then_some(v2::StaticAbility::GrantKeywords {
                subject: ns,
                keywords: new_kws,
                condition: nc,
            })
        }
        v2::StaticAbility::RuleRestriction {
            subject,
            rule,
            condition,
        } => {
            let (ns, cs) = match subject {
                Some(s) => {
                    let (ns, c) = subst_var_x_in_subject(s, expr);
                    (Some(ns), c)
                }
                None => (None, false),
            };
            let (nr, cr) = subst_var_x_in_rule_restriction(rule, expr);
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            (cs || cr || cc).then_some(v2::StaticAbility::RuleRestriction {
                subject: ns,
                rule: nr,
                condition: nc,
            })
        }
        v2::StaticAbility::CantCastSpellsMatching {
            player,
            filter,
            condition,
        } => {
            let (nf, cf) = subst_var_x_in_filter(filter, expr);
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            (cf || cc).then_some(v2::StaticAbility::CantCastSpellsMatching {
                player: *player,
                filter: nf,
                condition: nc,
            })
        }
        v2::StaticAbility::ZoneCastPermission {
            player,
            filter,
            subject,
            zone,
            mode,
            condition,
        } => {
            let (nf, cf) = match filter {
                Some(f) => {
                    let (nf, c) = subst_var_x_in_filter(f, expr);
                    (Some(nf), c)
                }
                None => (None, false),
            };
            let (ns, cs) = match subject {
                Some(s) => {
                    let (ns, c) = subst_var_x_in_subject(s, expr);
                    (Some(ns), c)
                }
                None => (None, false),
            };
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            (cf || cs || cc).then(|| v2::StaticAbility::ZoneCastPermission {
                player: *player,
                filter: nf,
                subject: ns,
                zone: *zone,
                mode: mode.clone(),
                condition: nc,
            })
        }
        v2::StaticAbility::SubjectRule {
            subject,
            rule,
            condition,
        } => {
            let (ns, cs) = subst_var_x_in_subject(subject, expr);
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            (cs || cc).then(|| v2::StaticAbility::SubjectRule {
                subject: ns,
                rule: rule.clone(),
                condition: nc,
            })
        }
        v2::StaticAbility::SetSubtypes {
            subject,
            subtypes,
            keep_existing,
        } => {
            let (ns, cs) = subst_var_x_in_subject(subject, expr);
            cs.then(|| v2::StaticAbility::SetSubtypes {
                subject: ns,
                subtypes: subtypes.clone(),
                keep_existing: *keep_existing,
            })
        }
        v2::StaticAbility::SetCardTypes {
            subject,
            card_types,
            keep_existing,
        } => {
            let (ns, cs) = subst_var_x_in_subject(subject, expr);
            cs.then_some(v2::StaticAbility::SetCardTypes {
                subject: ns,
                card_types: *card_types,
                keep_existing: *keep_existing,
            })
        }
        v2::StaticAbility::RemoveAllAbilities {
            subject,
            except_mana,
        } => {
            let (ns, cs) = subst_var_x_in_subject(subject, expr);
            cs.then_some(v2::StaticAbility::RemoveAllAbilities {
                subject: ns,
                except_mana: *except_mana,
            })
        }
        v2::StaticAbility::SetBasePT {
            subject,
            power,
            toughness,
        } => {
            let (ns, cs) = subst_var_x_in_subject(subject, expr);
            cs.then_some(v2::StaticAbility::SetBasePT {
                subject: ns,
                power: *power,
                toughness: *toughness,
            })
        }
        v2::StaticAbility::PreventDamageStatic {
            combat_only,
            noncombat_only,
            source,
            target,
        } => {
            let (ns, cs) = match source {
                Some(s) => {
                    let (ns, c) = subst_var_x_in_subject(s, expr);
                    (Some(ns), c)
                }
                None => (None, false),
            };
            let (nt, ct) = match target {
                Some(t) => {
                    let (nt, c) = subst_var_x_in_subject(t, expr);
                    (Some(nt), c)
                }
                None => (None, false),
            };
            (cs || ct).then_some(v2::StaticAbility::PreventDamageStatic {
                combat_only: *combat_only,
                noncombat_only: *noncombat_only,
                source: ns,
                target: nt,
            })
        }
        v2::StaticAbility::PlayerRestriction {
            player,
            restriction,
            condition,
        } => {
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            cc.then_some(v2::StaticAbility::PlayerRestriction {
                player: *player,
                restriction: *restriction,
                condition: nc,
            })
        }
        v2::StaticAbility::CantUntapMoreThan {
            player,
            max,
            filter,
            condition,
        } => {
            let (nf, cf) = match filter {
                Some(f) => {
                    let (nf, c) = subst_var_x_in_filter(f, expr);
                    (Some(nf), c)
                }
                None => (None, false),
            };
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            (cf || cc).then_some(v2::StaticAbility::CantUntapMoreThan {
                player: *player,
                max: *max,
                filter: nf,
                condition: nc,
            })
        }
        v2::StaticAbility::FilterRule { filter, kind } => {
            let (nf, cf) = subst_var_x_in_filter(filter, expr);
            cf.then_some(v2::StaticAbility::FilterRule {
                filter: nf,
                kind: *kind,
            })
        }
        v2::StaticAbility::GrantAbility {
            subject,
            ability,
            condition,
        } => {
            let (ns, cs) = subst_var_x_in_subject(subject, expr);
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            let self_expr = rewrite_that_object_to_self_in_value(expr);
            let mut ca = false;
            let mut new_face = ability.as_ref().clone();
            for st in &mut new_face.statics {
                if let Some(rewritten) = subst_var_x_in_static(st, &self_expr) {
                    *st = rewritten;
                    ca = true;
                }
            }
            (cs || cc || ca).then(|| v2::StaticAbility::GrantAbility {
                subject: ns,
                ability: Box::new(new_face),
                condition: nc,
            })
        }
        v2::StaticAbility::ZoneCastPermissionExt {
            player,
            filter,
            zones,
            mode,
            spend_as_any_color,
            mana_source_filter,
            on_cast_rider,
            condition,
        } => {
            let (nf, cf) = match filter {
                Some(f) => {
                    let (nf, c) = subst_var_x_in_filter(f, expr);
                    (Some(nf), c)
                }
                None => (None, false),
            };
            let (nc, cc) = subst_var_x_in_opt_cond(condition, expr);
            (cf || cc).then(|| v2::StaticAbility::ZoneCastPermissionExt {
                player: *player,
                filter: nf,
                zones: zones.clone(),
                mode: mode.clone(),
                spend_as_any_color: *spend_as_any_color,
                mana_source_filter: mana_source_filter.clone(),
                on_cast_rider: on_cast_rider.clone(),
                condition: nc,
            })
        }
        v2::StaticAbility::AdditionalCost {
            costs,
            optional,
            spell_filter,
        } => {
            let mut any_changed = false;
            let new_costs: Vec<v2::Cost> = costs
                .iter()
                .map(|c| match c {
                    v2::Cost::CollectEvidence(v) => {
                        let (nv, ch) = subst_var_x_in_value(v, expr);
                        any_changed |= ch;
                        v2::Cost::CollectEvidence(nv)
                    }
                    v2::Cost::PayLife(v) => {
                        let (nv, ch) = subst_var_x_in_value(v, expr);
                        any_changed |= ch;
                        v2::Cost::PayLife(nv)
                    }
                    v2::Cost::Mill(v) => {
                        let (nv, ch) = subst_var_x_in_value(v, expr);
                        any_changed |= ch;
                        v2::Cost::Mill(nv)
                    }
                    other => other.clone(),
                })
                .collect();
            any_changed.then_some(v2::StaticAbility::AdditionalCost {
                costs: new_costs,
                optional: *optional,
                spell_filter: spell_filter.clone(),
            })
        }
        v2::StaticAbility::Compound(parts) => {
            let mut any_changed = false;
            let mut new_parts = Vec::with_capacity(parts.len());
            for part in parts {
                if let Some(rewritten) = subst_var_x_in_static(part, expr) {
                    new_parts.push(rewritten);
                    any_changed = true;
                } else {
                    new_parts.push(part.clone());
                }
            }
            any_changed.then_some(v2::StaticAbility::Compound(new_parts))
        }
        _ => None,
    }
}

fn build_visibility_permission(
    player: v2::PlayerRef,
    kind: v2::VisibilityKind,
) -> LowerResult<CastPermissionRule> {
    match kind {
        v2::VisibilityKind::LookAtTop(zr) => {
            if player == v2::PlayerRef::You
                && zr.zone == v2::ZoneKind::Library
                && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
            {
                Ok(CastPermissionRule::SeeLibraryTop { public: false })
            } else {
                Err(LoweringError::Unsupported("v2:static-visibility-look-top"))
            }
        }
        v2::VisibilityKind::LookAtExiledWithSelf => {
            if player == v2::PlayerRef::You {
                Ok(CastPermissionRule::LookAtSourceExiledCards)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:static-visibility-exiled-non-you",
                ))
            }
        }
        v2::VisibilityKind::PlayWithTopRevealed => match player {
            v2::PlayerRef::You => Ok(CastPermissionRule::SeeLibraryTop { public: true }),
            v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => {
                Ok(CastPermissionRule::AllPlayersRevealLibraryTop)
            }
            _ => Err(LoweringError::Unsupported(
                "v2:static-visibility-top-revealed-player",
            )),
        },
    }
}

fn lower_visibility_rule_into_program(
    player: v2::PlayerRef,
    kind: v2::VisibilityKind,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let permission = build_visibility_permission(player, kind)?;
    push_static_ability(
        program,
        StaticContinuousAbility::CastPermission {
            id: ctx.alloc_static_id(),
            permission,
        },
        None,
    )
}

fn is_bare_any_spell_filter(f: &v2::ObjectFilter) -> bool {
    f.any_spell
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
        && !f.any_permanent
        && !f.any_card
        && !f.is_ability
}

fn is_controls_commander_condition(cond: &v2::ConditionExpr) -> bool {
    let v2::ConditionExpr::Controls {
        player: v2::PlayerRef::You,
        filter,
        min_count: 1,
    } = cond
    else {
        return false;
    };
    filter.flags == v2::FilterFlags::IS_COMMANDER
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
        && filter.controller.is_none()
        && filter.owner.is_none()
        && filter.zones.is_empty()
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

#[allow(clippy::too_many_arguments)]
fn lower_zone_cast_permission_into_program(
    player: v2::PlayerRef,
    filter: Option<&v2::ObjectFilter>,
    subject: Option<&v2::SubjectRef>,
    zone: Option<&v2::ZoneRef>,
    mode: &v2::CastPermissionMode,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    // Push candidate-level `"if it shares a <property> with a card exiled with this ..."`
    // conditions down into the cast permission's `filter` (e.g. Cemetery Illuminator).
    let pushed_filter_storage: Option<v2::ObjectFilter>;
    let (filter, condition) = if let Some(v2::ConditionExpr::SharesTypeWith {
        subject: cond_subj,
        other,
        kind,
    }) = condition
        && matches!(
            cond_subj.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThatSpell
            )
        )
        && let v2::SubjectRef::Group(other_flt) = other.as_ref()
        && other_flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
    {
        let mut next = filter.cloned().unwrap_or_default();
        next.predicates
            .push(v2::FilterPredicate::SharesPropertyWith {
                property: *kind,
                reference: Box::new((**other).clone()),
                negated: false,
            });
        pushed_filter_storage = Some(next);
        (pushed_filter_storage.as_ref(), None)
    } else {
        (filter, condition)
    };
    let is_spell_face = !matches!(program.kind, ProgramKind::Permanent(_));
    let is_self_cast_target = zone.is_none()
        && player == v2::PlayerRef::You
        && (filter.is_none() || filter.is_some_and(is_bare_any_spell_filter))
        && (matches!(subject, Some(v2::SubjectRef::SelfObject))
            || (subject.is_none() && is_spell_face));
    match mode {
        v2::CastPermissionMode::AsThoughFlash { extra_cost } => {
            let is_self_target_flash_cond = matches!(
                condition,
                Some(v2::ConditionExpr::TargetsFilter { subject: s, .. })
                    if matches!(
                        s.as_ref(),
                        v2::SubjectRef::SelfObject
                            | v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::It
                                    | v2::AnaphoraRef::ThatSpell
                                    | v2::AnaphoraRef::ThatSource
                            )
                    )
            );
            let is_self = is_self_cast_target
                || (subject.is_none()
                    && zone.is_none()
                    && player == v2::PlayerRef::You
                    && (filter.is_none()
                        || (filter.is_some_and(is_bare_any_spell_filter)
                            && (extra_cost.is_some() || is_self_target_flash_cond))));
            if is_self {
                match (extra_cost.as_deref(), condition) {
                    (Some(v2::Cost::Mana(mc)), None) => {
                        let mana = lower_v2_fixed_mana_cost(mc)?;
                        if program
                            .conditional_flash
                            .replace(SelfFlashPermission::PayExtraMana(mana))
                            .is_some()
                        {
                            return Err(LoweringError::Unsupported(
                                "v2:static-duplicate-self-flash",
                            ));
                        }
                        return Ok(());
                    }
                    (Some(cost), None) => {
                        let extra = lower_extra_cost_atom(cost, ctx)?;
                        if program
                            .conditional_flash
                            .replace(SelfFlashPermission::PayExtraCost(vec![extra]))
                            .is_some()
                        {
                            return Err(LoweringError::Unsupported(
                                "v2:static-duplicate-self-flash",
                            ));
                        }
                        return Ok(());
                    }
                    (
                        None,
                        Some(v2::ConditionExpr::TargetsFilter {
                            subject: tgt_subj,
                            filter: tgt_flt,
                        }),
                    ) if matches!(
                        tgt_subj.as_ref(),
                        v2::SubjectRef::SelfObject
                            | v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::It
                                    | v2::AnaphoraRef::ThatSpell
                                    | v2::AnaphoraRef::ThatSource
                            )
                    ) =>
                    {
                        let ef = lower_object_filter(tgt_flt, ctx)?;
                        if program
                            .conditional_flash
                            .replace(SelfFlashPermission::IfTargets(Box::new(ef)))
                            .is_some()
                        {
                            return Err(LoweringError::Unsupported(
                                "v2:static-duplicate-self-flash",
                            ));
                        }
                        return Ok(());
                    }
                    (None, Some(c)) => {
                        let rc = lower_resolution_condition(c, ctx)?;
                        if !rc.is_world_evaluable() {
                            return Err(LoweringError::Unsupported(
                                "v2:static-self-flash-nonworld",
                            ));
                        }
                        if program
                            .conditional_flash
                            .replace(SelfFlashPermission::Condition(Box::new(rc)))
                            .is_some()
                        {
                            return Err(LoweringError::Unsupported(
                                "v2:static-duplicate-self-flash",
                            ));
                        }
                        return Ok(());
                    }
                    (None, None) => {
                        program.printed_keywords.insert(KeywordAbility::Flash);
                        return Ok(());
                    }
                    _ => {
                        return Err(LoweringError::Unsupported("v2:static-self-flash-complex"));
                    }
                }
            }
            if extra_cost.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-flash-permission-extra-cost",
                ));
            }
            let cond = lower_opt_static_cond(condition, ctx)?;
            let any_player = match player {
                v2::PlayerRef::You => false,
                v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-flash-permission-player",
                    ));
                }
            };
            let matching = match filter {
                Some(f) => lower_spell_filter(f, ctx)?,
                None => SpellFilter::any(),
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission: CastPermissionRule::Flash {
                        any_player,
                        matching,
                    },
                },
                cond,
            )
        }
        v2::CastPermissionMode::PlayFromZone {
            top_only,
            lands,
            spells,
        } => lower_play_from_zone_permission(
            player, filter, subject, zone, *top_only, *lands, *spells, false, false, condition,
            program, ctx,
        ),
        v2::CastPermissionMode::CastFromZone => lower_play_from_zone_permission(
            player, filter, subject, zone, false, false, true, false, false, condition, program,
            ctx,
        ),
        v2::CastPermissionMode::OncePerTurn { free, alt_cost } => {
            if let Some(costs) = alt_cost {
                if *free || subject.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:static-once-per-turn-alt-cost",
                    ));
                }
                let cast_zone = match zone {
                    None => None,
                    Some(zr)
                        if zr.zone == v2::ZoneKind::Hand
                            && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default) =>
                    {
                        Some(SpellCastZoneFilter::Hand)
                    }
                    Some(_) => {
                        return Err(LoweringError::Unsupported(
                            "v2:static-once-per-turn-alt-cost",
                        ));
                    }
                };
                return lower_static_alt_cost_for_matching(
                    player,
                    filter,
                    cast_zone,
                    costs,
                    true,
                    condition,
                    program,
                    ctx,
                    "v2:static-once-per-turn-alt-cost",
                );
            }
            if !*free && zone.is_some() {
                return lower_play_from_zone_permission(
                    player, filter, subject, zone, false, false, true, true, false, condition,
                    program, ctx,
                );
            }
            // `"You may pay {0} rather than pay the equip cost of the first equip ability you
            // activate each turn"` (Bruenor Battlehammer).
            if *free
                && zone.is_none()
                && subject.is_none()
                && player == v2::PlayerRef::You
                && let Some(f) = filter
                && f.is_ability
                && f.required_keywords == [v2::KeywordKind::Equip]
                && f.all_types.is_empty()
                && f.any_types.is_empty()
                && f.forbidden_types.is_empty()
                && f.subtypes.is_empty()
                && f.zones.is_empty()
                && f.predicates.is_empty()
                && f.flags.is_empty()
            {
                let cond = lower_opt_static_cond(condition, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::ActivatedAbilityCost {
                            scope: ActivatedCostScope::Equip,
                            controller: PlayerRelation::Controller,
                            delta: 0,
                            less: true,
                            scale: None,
                            minimum_total_mana: 0,
                            except_mana: true,
                            first_each_turn: true,
                            zero_cost: true,
                        },
                    },
                    cond,
                );
            }
            let eff_exile_zone = zone.copied().or_else(|| {
                filter
                    .filter(|f| f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Exile)
                    .map(|f| f.zones[0])
            });
            if *free && let Some(zr) = eff_exile_zone {
                if zr.zone == v2::ZoneKind::Exile
                    && player == v2::PlayerRef::You
                    && !matches!(subject, Some(v2::SubjectRef::SelfObject))
                {
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    let perm = build_exile_cast_permission(
                        zr, filter, subject, false, true, true, false, true, ctx,
                    )?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: perm,
                        },
                        cond,
                    );
                }
                if zr.zone == v2::ZoneKind::Hand
                    && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                    && subject.is_none()
                {
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    let each_player = match player {
                        v2::PlayerRef::You => false,
                        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-once-per-turn-player",
                            ));
                        }
                    };
                    let mut sf = match filter {
                        Some(f) => lower_spell_filter(f, ctx)?,
                        None => SpellFilter::any(),
                    };
                    if sf.cast_zone != SpellCastZoneFilter::Any
                        && sf.cast_zone != SpellCastZoneFilter::Hand
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:static-zone-cast-once-per-turn",
                        ));
                    }
                    sf.cast_zone = SpellCastZoneFilter::Hand;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CostModifier {
                            id: ctx.alloc_static_id(),
                            modifier: SpellCostModifier::AlternativeForMatching {
                                filter: sf,
                                mana: ManaCost::free(),
                                once_each_turn: true,
                                own_turn_only: false,
                                pay_life_mv: false,
                                pay_generic_mv: false,
                                each_player,
                                extra_cost: None,
                                grant_flash: false,
                            },
                        },
                        cond,
                    );
                }
            }
            if *free && zone.is_none() {
                let cond = lower_opt_static_cond(condition, ctx)?;
                let each_player = match player {
                    v2::PlayerRef::You => false,
                    v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                    _ => {
                        return Err(LoweringError::Unsupported("v2:static-once-per-turn-player"));
                    }
                };
                let sf = match filter {
                    Some(f) => lower_spell_filter(f, ctx)?,
                    None => SpellFilter::any(),
                };
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CostModifier {
                        id: ctx.alloc_static_id(),
                        modifier: SpellCostModifier::AlternativeForMatching {
                            filter: sf,
                            mana: ManaCost::free(),
                            once_each_turn: true,
                            own_turn_only: false,
                            pay_life_mv: false,
                            pay_generic_mv: false,
                            each_player,
                            extra_cost: None,
                            grant_flash: false,
                        },
                    },
                    cond,
                );
            }
            Err(LoweringError::Unsupported(
                "v2:static-zone-cast-once-per-turn",
            ))
        }
        v2::CastPermissionMode::FirstSpellFree => {
            if zone.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-first-spell-free-with-zone",
                ));
            }
            let cond = lower_opt_static_cond(condition, ctx)?;
            let each_player = match player {
                v2::PlayerRef::You => false,
                v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-first-spell-free-player",
                    ));
                }
            };
            let sf = match filter {
                Some(f) => lower_spell_filter(f, ctx)?,
                None => SpellFilter::any(),
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CostModifier {
                    id: ctx.alloc_static_id(),
                    modifier: SpellCostModifier::FirstSpellRule {
                        filter: sf,
                        own_turn_only: false,
                        each_player,
                        free: true,
                        pay_life_mv: false,
                        discount: 0,
                        scaled_mana_discount: None,
                    },
                },
                cond,
            )
        }
        v2::CastPermissionMode::WithoutPaying => {
            if is_self_cast_target {
                let cc = match condition {
                    Some(c) if is_controls_commander_condition(c) => {
                        ConditionalCastCost::ControlsCommander(ManaCost::free())
                    }
                    Some(c) => {
                        let rc = lower_resolution_condition(c, ctx)?;
                        if !rc.is_world_evaluable() {
                            return Err(LoweringError::Unsupported(
                                "v2:cost:alt-cast-nonworld-cond",
                            ));
                        }
                        ConditionalCastCost::Condition {
                            condition: Box::new(rc),
                            mana: ManaCost::free(),
                        }
                    }
                    None => ConditionalCastCost::Alternative {
                        condition: None,
                        mana: ManaCost::free(),
                        extra: Vec::new(),
                    },
                };
                if program.conditional_cost.replace(cc).is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:cost:duplicate-conditional-cost",
                    ));
                }
                return Ok(());
            }
            let cond = lower_opt_static_cond(condition, ctx)?;
            if let Some(zr) = zone {
                if zr.zone == v2::ZoneKind::Exile
                    && player == v2::PlayerRef::You
                    && !matches!(subject, Some(v2::SubjectRef::SelfObject))
                {
                    let perm = build_exile_cast_permission(
                        *zr, filter, subject, false, true, true, false, false, ctx,
                    )?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: perm,
                        },
                        cond,
                    );
                }
                if zr.zone == v2::ZoneKind::Hand
                    && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                    && subject.is_none()
                {
                    let each_player = match player {
                        v2::PlayerRef::You => false,
                        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-without-paying-player",
                            ));
                        }
                    };
                    let mut sf = match filter {
                        Some(f) => lower_spell_filter(f, ctx)?,
                        None => SpellFilter::any(),
                    };
                    if sf.cast_zone != SpellCastZoneFilter::Any
                        && sf.cast_zone != SpellCastZoneFilter::Hand
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:static-without-paying-with-zone",
                        ));
                    }
                    sf.cast_zone = SpellCastZoneFilter::Hand;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CostModifier {
                            id: ctx.alloc_static_id(),
                            modifier: SpellCostModifier::AlternativeForMatching {
                                filter: sf,
                                mana: ManaCost::free(),
                                once_each_turn: false,
                                own_turn_only: false,
                                pay_life_mv: false,
                                pay_generic_mv: false,
                                each_player,
                                extra_cost: None,
                                grant_flash: false,
                            },
                        },
                        cond,
                    );
                }
                return Err(LoweringError::Unsupported(
                    "v2:static-without-paying-with-zone",
                ));
            }
            let each_player = match player {
                v2::PlayerRef::You => false,
                v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-without-paying-player",
                    ));
                }
            };
            let sf = match filter {
                Some(f) => lower_spell_filter(f, ctx)?,
                None => SpellFilter::any(),
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CostModifier {
                    id: ctx.alloc_static_id(),
                    modifier: SpellCostModifier::AlternativeForMatching {
                        filter: sf,
                        mana: ManaCost::free(),
                        once_each_turn: false,
                        own_turn_only: false,
                        pay_life_mv: false,
                        pay_generic_mv: false,
                        each_player,
                        extra_cost: None,
                        grant_flash: false,
                    },
                },
                cond,
            )
        }
        v2::CastPermissionMode::AlternativeCost(costs) => {
            if is_self_cast_target {
                return match condition {
                    Some(c) => lower_conditional_alternative_cast_costs(c, costs, program, ctx),
                    None => lower_alternative_cast_costs(costs, program, ctx),
                };
            }
            if let Some(zr) = zone {
                if zr.zone == v2::ZoneKind::Graveyard
                    && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                    && player == v2::PlayerRef::You
                    && filter.is_none()
                    && matches!(subject, Some(v2::SubjectRef::SelfObject))
                    && !costs.is_empty()
                    && !program.has_type(CardType::Land)
                {
                    if program.graveyard_self_cast.is_some() {
                        return Err(LoweringError::Unsupported(
                            "v2:static-duplicate-graveyard-self-cast",
                        ));
                    }
                    let is_energy_only = |mc: &v2::ManaCost| {
                        !mc.symbols.is_empty()
                            && mc
                                .symbols
                                .iter()
                                .all(|s| matches!(s, v2::ManaSymbol::Energy))
                    };
                    let has_mana_payment = costs
                        .iter()
                        .any(|c| matches!(c, v2::Cost::Mana(mc) if !is_energy_only(mc)));
                    if has_mana_payment {
                        let mut mana = ManaCost::free();
                        let mut extra = Vec::new();
                        for atom in costs {
                            match atom {
                                v2::Cost::Mana(mc) if !is_energy_only(mc) => {
                                    let fixed = lower_v2_fixed_mana_cost(mc)?;
                                    merge_mana_cost(&mut mana, &fixed);
                                }
                                other => {
                                    let lowered = lower_extra_cost_atom(other, ctx)?;
                                    if is_battlefield_only_source_cost(&lowered) {
                                        return Err(LoweringError::Unsupported(
                                            "v2:static-gy-alt-cost-battlefield-source",
                                        ));
                                    }
                                    extra.push(lowered);
                                }
                            }
                        }
                        if let Some(cond_expr) = condition {
                            let rc = lower_resolution_condition(cond_expr, ctx)?;
                            if !rc.is_world_evaluable() {
                                return Err(LoweringError::Unsupported(
                                    "v2:static-cond:not-world-evaluable",
                                ));
                            }
                            program.graveyard_self_cast =
                                Some(GraveyardSelfCast::ConditionalAlternative {
                                    mana,
                                    extra,
                                    condition: Box::new(rc),
                                    exile_if_graveyard: false,
                                });
                        } else {
                            program.graveyard_self_cast =
                                Some(GraveyardSelfCast::WithAlternativeCost { mana, extra });
                        }
                        return Ok(());
                    }
                    if condition.is_some() {
                        return Err(LoweringError::Unsupported("v2:static-gy-extra-cost-cond"));
                    }
                    let mut extra = Vec::with_capacity(costs.len());
                    for atom in costs {
                        let lowered = lower_extra_cost_atom(atom, ctx)?;
                        if is_battlefield_only_source_cost(&lowered) {
                            return Err(LoweringError::Unsupported(
                                "v2:static-gy-extra-cost-battlefield-source",
                            ));
                        }
                        extra.push(lowered);
                    }
                    program.graveyard_self_cast = Some(GraveyardSelfCast::WithExtraCost(extra));
                    return Ok(());
                }
                if zr.zone == v2::ZoneKind::Hand
                    && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                    && subject.is_none()
                {
                    return lower_static_alt_cost_for_matching(
                        player,
                        filter,
                        Some(SpellCastZoneFilter::Hand),
                        costs,
                        false,
                        condition,
                        program,
                        ctx,
                        "v2:static-zone-cast-alt-cost",
                    );
                }
                if matches!(zr.zone, v2::ZoneKind::Graveyard | v2::ZoneKind::Exile)
                    && matches!(
                        zr.owner,
                        v2::ZoneOwner::You | v2::ZoneOwner::Default | v2::ZoneOwner::Any
                    )
                    && player == v2::PlayerRef::You
                    && subject.is_none()
                    && let [extra_atom] = costs.as_slice()
                {
                    let extra_cost = lower_extra_cost_atom(extra_atom, ctx)?;
                    let linked_to_source =
                        filter.is_some_and(|f| f.flags.contains(v2::FilterFlags::EXILED_WITH_SELF));
                    let ef = match filter {
                        Some(f) => {
                            let mut cleaned = f.clone();
                            cleaned.zones.clear();
                            cleaned.flags = v2::FilterFlags(
                                cleaned.flags.0 & !v2::FilterFlags::EXILED_WITH_SELF.0,
                            );
                            if cleaned.is_empty() {
                                ObjectFilter::any()
                            } else {
                                lower_object_filter(&cleaned, ctx)?
                            }
                        }
                        None => ObjectFilter::any(),
                    };
                    let (own_turn_only, remaining_cond) = match condition {
                        Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)) => {
                            (true, None)
                        }
                        other => (false, other),
                    };
                    let cond = lower_opt_static_cond(remaining_cond, ctx)?;
                    let zone_kind = match zr.zone {
                        v2::ZoneKind::Graveyard => CastPermissionZone::Graveyard,
                        v2::ZoneKind::Exile => CastPermissionZone::Exile,
                        _ => unreachable!(),
                    };
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::ZoneCastExt(Box::new(
                                ZoneCastPermissionSpec {
                                    zones: vec![zone_kind],
                                    filter: Box::new(ef),
                                    own_turn_only,
                                    linked_to_source,
                                    additional_cost: Some(Box::new(extra_cost)),
                                    ..ZoneCastPermissionSpec::default()
                                },
                            )),
                        },
                        cond,
                    );
                }
                return Err(LoweringError::Unsupported("v2:static-alt-cost-with-zone"));
            }
            lower_static_alt_cost_for_matching(
                player,
                filter,
                None,
                costs,
                false,
                condition,
                program,
                ctx,
                "v2:static-zone-cast-alt-cost",
            )
        }
    }
}

pub(crate) fn is_pay_life_equal_to_mv_cost(costs: &[v2::Cost]) -> bool {
    matches!(
        costs,
        [v2::Cost::PayLife(v2::ValueExpr::ObjectStat {
            subject,
            stat: StatKind::ManaValue,
        })] if matches!(
            subject.as_ref(),
            v2::SubjectRef::SelfObject
                | v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatSpell
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatObject
                )
        )
    )
}

#[allow(clippy::too_many_arguments)]
fn lower_static_alt_cost_for_matching(
    player: v2::PlayerRef,
    filter: Option<&v2::ObjectFilter>,
    cast_zone: Option<SpellCastZoneFilter>,
    costs: &[v2::Cost],
    once_each_turn: bool,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
    err_code: &'static str,
) -> LowerResult<()> {
    let cond = lower_opt_static_cond(condition, ctx)?;
    let (mana, pay_life_mv, extra_cost) = if let [v2::Cost::Mana(mc)] = costs {
        let is_energy_only = !mc.symbols.is_empty()
            && mc
                .symbols
                .iter()
                .all(|s| matches!(s, v2::ManaSymbol::Energy));
        if is_energy_only {
            let ec = lower_extra_cost_atom(&v2::Cost::Mana(mc.clone()), ctx)?;
            (ManaCost::free(), false, Some(Box::new(ec)))
        } else {
            (lower_v2_fixed_mana_cost(mc)?, false, None)
        }
    } else if is_pay_life_equal_to_mv_cost(costs) {
        (ManaCost::free(), true, None)
    } else if let [atom] = costs {
        let ec =
            lower_extra_cost_atom(atom, ctx).map_err(|_| LoweringError::Unsupported(err_code))?;
        (ManaCost::free(), false, Some(Box::new(ec)))
    } else {
        return Err(LoweringError::Unsupported(err_code));
    };
    let each_player = match player {
        v2::PlayerRef::You => false,
        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
        _ => {
            return Err(LoweringError::Unsupported("v2:static-alt-cost-player"));
        }
    };
    let mut sf = match filter {
        Some(f) => lower_spell_filter(f, ctx)?,
        None => SpellFilter::any(),
    };
    if let Some(cz) = cast_zone {
        if sf.cast_zone != SpellCastZoneFilter::Any && sf.cast_zone != cz {
            return Err(LoweringError::Unsupported(err_code));
        }
        sf.cast_zone = cz;
    }
    push_static_ability(
        program,
        StaticContinuousAbility::CostModifier {
            id: ctx.alloc_static_id(),
            modifier: SpellCostModifier::AlternativeForMatching {
                filter: sf,
                mana,
                once_each_turn,
                own_turn_only: false,
                pay_life_mv,
                pay_generic_mv: false,
                each_player,
                extra_cost,
                grant_flash: false,
            },
        },
        cond,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_exile_cast_permission(
    zr: v2::ZoneRef,
    filter: Option<&v2::ObjectFilter>,
    subject: Option<&v2::SubjectRef>,
    lands: bool,
    spells: bool,
    free: bool,
    any_color: bool,
    once_each_turn: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<CastPermissionRule> {
    if !matches!(
        zr.owner,
        v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::You
            | v2::ZoneOwner::Opponent
            | v2::ZoneOwner::Opponents
    ) {
        return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
    }
    let mut cleaned_filter = filter.cloned();
    let mut max_mv: Option<Box<EngineValueExpr>> = None;
    let mut exiled_this_turn = false;
    if let Some(ref mut f) = cleaned_filter {
        if f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Exile {
            f.zones.clear();
        }
        if f.flags.contains(v2::FilterFlags::ENTERED_THIS_TURN) {
            f.flags = v2::FilterFlags(f.flags.0 & !v2::FilterFlags::ENTERED_THIS_TURN.0);
            exiled_this_turn = true;
        }
        let mut dyn_bound_idx: Option<usize> = None;
        for (idx, sb) in f.stat_bounds.iter().enumerate() {
            if sb.stat == StatKind::ManaValue
                && sb.op == spellwake_oracle_compiler::ast::CompareOp::Le
                && !matches!(sb.value.as_ref(), v2::ValueExpr::Const(_))
            {
                if dyn_bound_idx.is_some() {
                    return Err(LoweringError::Unsupported("v2:filter:dynamic-mv-bound"));
                }
                dyn_bound_idx = Some(idx);
            }
        }
        if let Some(idx) = dyn_bound_idx {
            let sb = f.stat_bounds.remove(idx);
            let ve = lower_cost_scale_value_expr(&sb.value, ctx)?;
            if !ve.is_world_evaluable() {
                return Err(LoweringError::Unsupported("v2:filter:dynamic-mv-bound"));
            }
            max_mv = Some(Box::new(ve));
        }
    }
    let filter_ref = cleaned_filter.as_ref();
    let ef = match filter_ref {
        Some(f) if lands && !spells => {
            if f.any_spell {
                return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
            }
            let mut land_f = f.clone();
            land_f.all_types = land_f.all_types.union(AstCardTypeMask::LAND);
            lower_object_filter(&land_f, ctx)?
        }
        Some(f) => lower_object_filter(f, ctx)?,
        None if lands && !spells => ObjectFilter::land(),
        None => ObjectFilter::any(),
    };
    let exile_ef = match zr.owner {
        v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All => ef,
        v2::ZoneOwner::You | v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => {
            let owner_rel = if zr.owner == v2::ZoneOwner::You {
                ControllerRelation::OwnerYou
            } else {
                ControllerRelation::OwnerOpponent
            };
            let mut owned_flt = filter_ref.cloned().unwrap_or_default();
            if lands && !spells {
                if owned_flt.any_spell {
                    return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
                }
                owned_flt.all_types = owned_flt.all_types.union(AstCardTypeMask::LAND);
            }
            if let Some(existing) = owned_flt.owner {
                let same = match owner_rel {
                    ControllerRelation::OwnerYou => {
                        matches!(
                            existing,
                            ControllerRelation::You | ControllerRelation::OwnerYou
                        )
                    }
                    ControllerRelation::OwnerOpponent => matches!(
                        existing,
                        ControllerRelation::Opponent
                            | ControllerRelation::Opponents
                            | ControllerRelation::OwnerOpponent
                    ),
                    _ => false,
                };
                if !same {
                    return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
                }
            } else {
                owned_flt.owner = Some(owner_rel);
            }
            let lowered = lower_object_filter(&owned_flt, ctx)?;
            if lands
                && !lowered.any_clause(|&c| {
                    !c.forbidden_types.contains(CardType::Land)
                        && (c.any_types.is_empty() || c.any_types.contains(CardType::Land))
                        && (c.required_types.is_empty()
                            || c.required_types == EngineCardTypeMask::LAND)
                })
            {
                return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
            }
            lowered
        }
        _ => {
            return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
        }
    };
    let linked = filter_ref.is_some_and(|f| f.flags.contains(v2::FilterFlags::EXILED_WITH_SELF))
        || matches!(
            subject,
            Some(v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::TheExiledCard | v2::AnaphoraRef::ExiledObject
            ))
        );
    if max_mv.is_some() || exiled_this_turn {
        return Ok(CastPermissionRule::ZoneCastExt(Box::new(
            spellwake_engine::characteristics::ZoneCastPermissionSpec {
                zones: vec![spellwake_engine::characteristics::CastPermissionZone::Exile],
                filter: Box::new(exile_ef),
                lands_allowed: lands,
                once_each_turn,
                own_turn_only: false,
                without_paying_mana_cost: free,
                spend_mana_as_any_color: any_color,
                linked_to_source: linked,
                exiled_this_turn,
                max_mv,
                ..Default::default()
            },
        )));
    }
    Ok(CastPermissionRule::ExileMatchingExt {
        filter: Box::new(exile_ef),
        linked_to_source: linked,
        free,
        any_color,
        lands_allowed: lands,
        once_each_turn,
        own_turn_only: false,
    })
}

fn build_zone_spend_any_color_modifier(
    zr: v2::ZoneRef,
    top_only: bool,
    filter: Option<&v2::ObjectFilter>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<StaticModifierRule> {
    let cast_zone = match zr.zone {
        v2::ZoneKind::Library
            if top_only && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default) =>
        {
            SpellCastZoneFilter::OwnLibrary
        }
        v2::ZoneKind::Graveyard
            if !top_only && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default) =>
        {
            SpellCastZoneFilter::Graveyard
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:static-zone-cast-permission-ext",
            ));
        }
    };
    let mut sf = match filter {
        Some(f) => lower_spell_filter(f, ctx)?,
        None => SpellFilter::any(),
    };
    if sf.cast_zone != SpellCastZoneFilter::Any && sf.cast_zone != cast_zone {
        return Err(LoweringError::Unsupported(
            "v2:static-zone-cast-permission-ext",
        ));
    }
    sf.cast_zone = cast_zone;
    Ok(StaticModifierRule::SpendManaAsAnyColor {
        player: PlayerRelation::Controller,
        filter: Some(Box::new(sf)),
        ability_source: None,
        any_type: false,
    })
}

#[allow(clippy::too_many_arguments)]
fn lower_zone_cast_permission_ext_into_program(
    player: v2::PlayerRef,
    filter: Option<&v2::ObjectFilter>,
    zones: &[(v2::ZoneRef, bool)],
    mode: &v2::CastPermissionMode,
    spend_as_any_color: bool,
    mana_source_filter: Option<&v2::ObjectFilter>,
    on_cast_rider: Option<&[v2::Effect]>,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let pushed_filter_storage: Option<v2::ObjectFilter>;
    let (filter, condition) = if let Some(v2::ConditionExpr::SharesTypeWith {
        subject: cond_subj,
        other,
        kind,
    }) = condition
        && matches!(
            cond_subj.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThatSpell
            )
        )
        && let v2::SubjectRef::Group(other_flt) = other.as_ref()
        && other_flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
    {
        let mut next = filter.cloned().unwrap_or_default();
        next.predicates
            .push(v2::FilterPredicate::SharesPropertyWith {
                property: *kind,
                reference: Box::new((**other).clone()),
                negated: false,
            });
        pushed_filter_storage = Some(next);
        (pushed_filter_storage.as_ref(), None)
    } else {
        (filter, condition)
    };
    let (spend_as_any_color, snow_mana_as_any_color) = match mana_source_filter {
        None => (spend_as_any_color, false),
        Some(src_flt) if spend_as_any_color && is_plain_snow_source_filter(src_flt) => {
            (false, true)
        }
        Some(_) => {
            return Err(LoweringError::Unsupported(
                "v2:static-zone-cast-permission-ext",
            ));
        }
    };
    let is_any_player = matches!(
        player,
        v2::PlayerRef::ActivePlayer
            | v2::PlayerRef::EachPlayer
            | v2::PlayerRef::AnyPlayer
            | v2::PlayerRef::ThatPlayer
    );
    let rider_flags = extract_zone_cast_rider_flags(on_cast_rider, is_any_player, ctx)?;
    let spend_as_any_color = spend_as_any_color || rider_flags.spend_any_color;

    let mut extracted_filter: Option<v2::ObjectFilter> = None;
    let mut extracted_zones: Vec<(v2::ZoneRef, bool)> = Vec::new();
    let mut put_into_gy_this_turn_non_bf = false;
    let mut milled_this_turn = false;
    let mut from_library_this_turn = false;
    if zones.is_empty()
        && let Some((cleaned, zr, non_bf, milled, from_lib)) =
            extract_gy_this_turn_from_among_filter(filter)
    {
        extracted_filter = Some(cleaned);
        extracted_zones.push((zr, false));
        put_into_gy_this_turn_non_bf = non_bf;
        milled_this_turn = milled;
        from_library_this_turn = from_lib;
    }
    let filter = extracted_filter.as_ref().or(filter);
    let zones: &[(v2::ZoneRef, bool)] = if extracted_zones.is_empty() {
        zones
    } else {
        &extracted_zones
    };

    if zones.is_empty() {
        if !spend_as_any_color && !rider_flags.has_ext_rider() {
            match mode {
                v2::CastPermissionMode::OncePerTurn {
                    free: false,
                    alt_cost: Some(costs),
                } => {
                    return lower_static_alt_cost_for_matching(
                        player,
                        filter,
                        None,
                        costs,
                        true,
                        condition,
                        program,
                        ctx,
                        "v2:static-zone-cast-permission-ext",
                    );
                }
                v2::CastPermissionMode::OncePerTurn {
                    free: true,
                    alt_cost: None,
                } => {
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    let each_player = match player {
                        v2::PlayerRef::You => false,
                        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-zone-cast-permission-ext",
                            ));
                        }
                    };
                    let sf = match filter {
                        Some(f) => lower_spell_filter(f, ctx)?,
                        None => SpellFilter::any(),
                    };
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CostModifier {
                            id: ctx.alloc_static_id(),
                            modifier: SpellCostModifier::AlternativeForMatching {
                                filter: sf,
                                mana: ManaCost::free(),
                                once_each_turn: true,
                                own_turn_only: false,
                                pay_life_mv: false,
                                pay_generic_mv: false,
                                each_player,
                                extra_cost: None,
                                grant_flash: false,
                            },
                        },
                        cond,
                    );
                }
                _ => {}
            }
        }
        return Err(LoweringError::Unsupported(
            "v2:static-zone-cast-permission-ext",
        ));
    }

    let needs_zone_cast_ext = rider_flags.has_ext_rider()
        || put_into_gy_this_turn_non_bf
        || milled_this_turn
        || from_library_this_turn
        || snow_mana_as_any_color
        || is_any_player
        || filter.is_some_and(|f| {
            f.stat_bounds.iter().any(|sb| {
                sb.stat == StatKind::ManaValue
                    && sb.op == spellwake_oracle_compiler::ast::CompareOp::Le
                    && !matches!(sb.value.as_ref(), v2::ValueExpr::Const(_))
            }) || (zones.iter().any(|(z, _)| z.zone == v2::ZoneKind::Exile)
                && f.flags.contains(v2::FilterFlags::ENTERED_THIS_TURN))
                || (zones.iter().any(|(z, _)| z.zone == v2::ZoneKind::Graveyard)
                    && filter_has_gy_this_turn_marker(f))
        })
        || (zones.len() > 1
            && matches!(
                mode,
                v2::CastPermissionMode::OncePerTurn { .. }
                    | v2::CastPermissionMode::WithoutPaying
                    | v2::CastPermissionMode::AlternativeCost(_)
            ));
    if needs_zone_cast_ext {
        let (spec, own_turn_only) = build_zone_cast_ext_spec(
            player,
            filter,
            zones,
            mode,
            spend_as_any_color,
            snow_mana_as_any_color,
            &rider_flags,
            put_into_gy_this_turn_non_bf,
            milled_this_turn,
            from_library_this_turn,
            condition,
            ctx,
        )?;
        let eff_cond = if own_turn_only {
            None
        } else {
            lower_opt_static_cond(condition, ctx)?
        };
        return push_static_ability(
            program,
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::ZoneCastExt(Box::new(spec)),
            },
            eff_cond,
        );
    }

    if let [(zr, zone_top_only)] = zones {
        match mode {
            v2::CastPermissionMode::PlayFromZone {
                top_only: mode_top,
                lands,
                spells,
            } => {
                let eff_top = *zone_top_only || *mode_top;
                if spend_as_any_color {
                    if zr.zone == v2::ZoneKind::Exile {
                        return lower_play_from_zone_permission(
                            player,
                            filter,
                            None,
                            Some(zr),
                            eff_top,
                            *lands,
                            *spells,
                            false,
                            true,
                            condition,
                            program,
                            ctx,
                        );
                    }
                    if player == v2::PlayerRef::You && *spells {
                        let spend_rule =
                            build_zone_spend_any_color_modifier(*zr, eff_top, filter, ctx)?;
                        let cond = lower_opt_static_cond(condition, ctx)?;
                        lower_play_from_zone_permission(
                            player,
                            filter,
                            None,
                            Some(zr),
                            eff_top,
                            *lands,
                            *spells,
                            false,
                            false,
                            condition,
                            program,
                            ctx,
                        )?;
                        return push_static_ability(
                            program,
                            StaticContinuousAbility::Modifier {
                                id: ctx.alloc_static_id(),
                                rule: spend_rule,
                            },
                            cond,
                        );
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:static-zone-cast-permission-ext",
                    ));
                }
                return lower_play_from_zone_permission(
                    player,
                    filter,
                    None,
                    Some(zr),
                    eff_top,
                    *lands,
                    *spells,
                    false,
                    false,
                    condition,
                    program,
                    ctx,
                );
            }
            v2::CastPermissionMode::CastFromZone => {
                if spend_as_any_color {
                    if zr.zone == v2::ZoneKind::Exile {
                        return lower_play_from_zone_permission(
                            player,
                            filter,
                            None,
                            Some(zr),
                            *zone_top_only,
                            false,
                            true,
                            false,
                            true,
                            condition,
                            program,
                            ctx,
                        );
                    }
                    if player == v2::PlayerRef::You {
                        let spend_rule =
                            build_zone_spend_any_color_modifier(*zr, *zone_top_only, filter, ctx)?;
                        let cond = lower_opt_static_cond(condition, ctx)?;
                        lower_play_from_zone_permission(
                            player,
                            filter,
                            None,
                            Some(zr),
                            *zone_top_only,
                            false,
                            true,
                            false,
                            false,
                            condition,
                            program,
                            ctx,
                        )?;
                        return push_static_ability(
                            program,
                            StaticContinuousAbility::Modifier {
                                id: ctx.alloc_static_id(),
                                rule: spend_rule,
                            },
                            cond,
                        );
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:static-zone-cast-permission-ext",
                    ));
                }
                return lower_play_from_zone_permission(
                    player,
                    filter,
                    None,
                    Some(zr),
                    *zone_top_only,
                    false,
                    true,
                    false,
                    false,
                    condition,
                    program,
                    ctx,
                );
            }
            v2::CastPermissionMode::OncePerTurn { free, alt_cost } => {
                if let Some(costs) = alt_cost {
                    if !*free
                        && !*zone_top_only
                        && !spend_as_any_color
                        && zr.zone == v2::ZoneKind::Hand
                        && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                    {
                        return lower_static_alt_cost_for_matching(
                            player,
                            filter,
                            Some(SpellCastZoneFilter::Hand),
                            costs,
                            true,
                            condition,
                            program,
                            ctx,
                            "v2:static-zone-cast-permission-ext",
                        );
                    }
                    let (spec, own_turn_only) = build_zone_cast_ext_spec(
                        player,
                        filter,
                        zones,
                        mode,
                        spend_as_any_color,
                        snow_mana_as_any_color,
                        &rider_flags,
                        put_into_gy_this_turn_non_bf,
                        milled_this_turn,
                        from_library_this_turn,
                        condition,
                        ctx,
                    )?;
                    let eff_cond = if own_turn_only {
                        None
                    } else {
                        lower_opt_static_cond(condition, ctx)?
                    };
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::ZoneCastExt(Box::new(spec)),
                        },
                        eff_cond,
                    );
                }
                if !*free {
                    if !spend_as_any_color || (zr.zone == v2::ZoneKind::Exile && !*zone_top_only) {
                        return lower_play_from_zone_permission(
                            player,
                            filter,
                            None,
                            Some(zr),
                            *zone_top_only,
                            false,
                            true,
                            true,
                            spend_as_any_color,
                            condition,
                            program,
                            ctx,
                        );
                    }
                    if player == v2::PlayerRef::You {
                        let spend_rule =
                            build_zone_spend_any_color_modifier(*zr, *zone_top_only, filter, ctx)?;
                        let cond = lower_opt_static_cond(condition, ctx)?;
                        lower_play_from_zone_permission(
                            player,
                            filter,
                            None,
                            Some(zr),
                            *zone_top_only,
                            false,
                            true,
                            true,
                            false,
                            condition,
                            program,
                            ctx,
                        )?;
                        return push_static_ability(
                            program,
                            StaticContinuousAbility::Modifier {
                                id: ctx.alloc_static_id(),
                                rule: spend_rule,
                            },
                            cond,
                        );
                    }
                    return Err(LoweringError::Unsupported(
                        "v2:static-zone-cast-permission-ext",
                    ));
                }
                if !*zone_top_only && zr.zone == v2::ZoneKind::Exile && player == v2::PlayerRef::You
                {
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    let perm = build_exile_cast_permission(
                        *zr,
                        filter,
                        None,
                        false,
                        true,
                        true,
                        spend_as_any_color,
                        true,
                        ctx,
                    )?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: perm,
                        },
                        cond,
                    );
                }
                if !*zone_top_only
                    && !spend_as_any_color
                    && zr.zone == v2::ZoneKind::Hand
                    && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                {
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    let each_player = match player {
                        v2::PlayerRef::You => false,
                        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-zone-cast-permission-ext",
                            ));
                        }
                    };
                    let mut sf = match filter {
                        Some(f) => lower_spell_filter(f, ctx)?,
                        None => SpellFilter::any(),
                    };
                    if sf.cast_zone != SpellCastZoneFilter::Any
                        && sf.cast_zone != SpellCastZoneFilter::Hand
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:static-zone-cast-permission-ext",
                        ));
                    }
                    sf.cast_zone = SpellCastZoneFilter::Hand;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CostModifier {
                            id: ctx.alloc_static_id(),
                            modifier: SpellCostModifier::AlternativeForMatching {
                                filter: sf,
                                mana: ManaCost::free(),
                                once_each_turn: true,
                                own_turn_only: false,
                                pay_life_mv: false,
                                pay_generic_mv: false,
                                each_player,
                                extra_cost: None,
                                grant_flash: false,
                            },
                        },
                        cond,
                    );
                }
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
            v2::CastPermissionMode::WithoutPaying if !*zone_top_only => {
                if zr.zone == v2::ZoneKind::Exile && player == v2::PlayerRef::You {
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    let perm = build_exile_cast_permission(
                        *zr,
                        filter,
                        None,
                        false,
                        true,
                        true,
                        spend_as_any_color,
                        false,
                        ctx,
                    )?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: perm,
                        },
                        cond,
                    );
                }
                if !spend_as_any_color
                    && zr.zone == v2::ZoneKind::Hand
                    && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                {
                    let cond = lower_opt_static_cond(condition, ctx)?;
                    let each_player = match player {
                        v2::PlayerRef::You => false,
                        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-zone-cast-permission-ext",
                            ));
                        }
                    };
                    let mut sf = match filter {
                        Some(f) => lower_spell_filter(f, ctx)?,
                        None => SpellFilter::any(),
                    };
                    if sf.cast_zone != SpellCastZoneFilter::Any
                        && sf.cast_zone != SpellCastZoneFilter::Hand
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:static-zone-cast-permission-ext",
                        ));
                    }
                    sf.cast_zone = SpellCastZoneFilter::Hand;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CostModifier {
                            id: ctx.alloc_static_id(),
                            modifier: SpellCostModifier::AlternativeForMatching {
                                filter: sf,
                                mana: ManaCost::free(),
                                once_each_turn: false,
                                own_turn_only: false,
                                pay_life_mv: false,
                                pay_generic_mv: false,
                                each_player,
                                extra_cost: None,
                                grant_flash: false,
                            },
                        },
                        cond,
                    );
                }
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
            v2::CastPermissionMode::AlternativeCost(costs)
                if !*zone_top_only
                    && !spend_as_any_color
                    && zr.zone == v2::ZoneKind::Hand
                    && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default) =>
            {
                return lower_static_alt_cost_for_matching(
                    player,
                    filter,
                    Some(SpellCastZoneFilter::Hand),
                    costs,
                    false,
                    condition,
                    program,
                    ctx,
                    "v2:static-zone-cast-permission-ext",
                );
            }
            v2::CastPermissionMode::AsThoughFlash { extra_cost: None }
                if !*zone_top_only && !spend_as_any_color =>
            {
                let any_player = match player {
                    v2::PlayerRef::You => false,
                    v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => true,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:static-zone-cast-permission-ext",
                        ));
                    }
                };
                let cast_zone = match (zr.zone, zr.owner) {
                    (v2::ZoneKind::Hand, v2::ZoneOwner::You | v2::ZoneOwner::Default) => {
                        SpellCastZoneFilter::Hand
                    }
                    (v2::ZoneKind::Graveyard, v2::ZoneOwner::You | v2::ZoneOwner::Default) => {
                        SpellCastZoneFilter::Graveyard
                    }
                    (
                        v2::ZoneKind::Exile,
                        v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All,
                    ) => SpellCastZoneFilter::Exile,
                    (v2::ZoneKind::Library, v2::ZoneOwner::You | v2::ZoneOwner::Default)
                        if !any_player =>
                    {
                        SpellCastZoneFilter::OwnLibrary
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:static-zone-cast-permission-ext",
                        ));
                    }
                };
                let mut matching = match filter {
                    Some(f) => lower_spell_filter(f, ctx)?,
                    None => SpellFilter::any(),
                };
                if matching.cast_zone != SpellCastZoneFilter::Any && matching.cast_zone != cast_zone
                {
                    return Err(LoweringError::Unsupported(
                        "v2:static-zone-cast-permission-ext",
                    ));
                }
                matching.cast_zone = cast_zone;
                let cond = lower_opt_static_cond(condition, ctx)?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::Flash {
                            any_player,
                            matching,
                        },
                    },
                    cond,
                );
            }
            _ => {
                let (spec, own_turn_only) = build_zone_cast_ext_spec(
                    player,
                    filter,
                    zones,
                    mode,
                    spend_as_any_color,
                    snow_mana_as_any_color,
                    &rider_flags,
                    put_into_gy_this_turn_non_bf,
                    milled_this_turn,
                    from_library_this_turn,
                    condition,
                    ctx,
                )?;
                let eff_cond = if own_turn_only {
                    None
                } else {
                    lower_opt_static_cond(condition, ctx)?
                };
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: CastPermissionRule::ZoneCastExt(Box::new(spec)),
                    },
                    eff_cond,
                );
            }
        }
    }

    // Multiple zones: only unlimited `PlayFromZone` / `CastFromZone` may decompose
    // cleanly into independent per-zone permissions without altering per-turn caps.
    let (mode_top, lands, spells) = match mode {
        v2::CastPermissionMode::PlayFromZone {
            top_only,
            lands,
            spells,
        } => (*top_only, *lands, *spells),
        v2::CastPermissionMode::CastFromZone => (false, false, true),
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:static-zone-cast-permission-ext",
            ));
        }
    };
    if player != v2::PlayerRef::You || (!lands && !spells) || (spend_as_any_color && !spells) {
        return Err(LoweringError::Unsupported(
            "v2:static-zone-cast-permission-ext",
        ));
    }
    let cond = lower_opt_static_cond(condition, ctx)?;
    let mut pending: Vec<StaticContinuousAbility> = Vec::new();
    for &(zr, z_top) in zones {
        let eff_top = z_top || mode_top;
        let perm = build_non_self_play_from_zone_permission(
            zr,
            filter,
            None,
            eff_top,
            lands,
            spells,
            false,
            spend_as_any_color && zr.zone == v2::ZoneKind::Exile,
            ctx,
        )?;
        pending.push(StaticContinuousAbility::CastPermission {
            id: ctx.alloc_static_id(),
            permission: perm,
        });
        if spend_as_any_color && zr.zone != v2::ZoneKind::Exile {
            let spend_rule = build_zone_spend_any_color_modifier(zr, eff_top, filter, ctx)?;
            pending.push(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: spend_rule,
            });
        }
    }
    for ab in pending {
        push_static_ability(program, ab, cond.clone())?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_non_self_play_from_zone_permission(
    zr: v2::ZoneRef,
    filter: Option<&v2::ObjectFilter>,
    subject: Option<&v2::SubjectRef>,
    top_only: bool,
    lands: bool,
    spells: bool,
    once_each_turn: bool,
    any_color: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<CastPermissionRule> {
    if !lands && !spells {
        return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
    }
    if any_color
        && !matches!(zr.zone, v2::ZoneKind::Exile)
        && !(zr.zone == v2::ZoneKind::Library && top_only)
    {
        return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
    }
    if zr.zone == v2::ZoneKind::Exile {
        if top_only {
            return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
        }
        return build_exile_cast_permission(
            zr,
            filter,
            subject,
            lands,
            spells,
            false,
            any_color,
            once_each_turn,
            ctx,
        );
    }
    let ef = match filter {
        Some(f) if lands && !spells => {
            if f.any_spell {
                return Err(LoweringError::Unsupported("v2:static-play-from-zone-kind"));
            }
            let mut land_f = f.clone();
            land_f.all_types = land_f.all_types.union(AstCardTypeMask::LAND);
            lower_object_filter(&land_f, ctx)?
        }
        Some(f) => lower_object_filter(f, ctx)?,
        None if lands && !spells => ObjectFilter::land(),
        None => ObjectFilter::any(),
    };
    match zr.zone {
        v2::ZoneKind::Library
            if top_only
                && matches!(
                    zr.owner,
                    v2::ZoneOwner::You | v2::ZoneOwner::Default | v2::ZoneOwner::ThatPlayer
                ) =>
        {
            if any_color || zr.owner == v2::ZoneOwner::ThatPlayer {
                Ok(CastPermissionRule::ZoneCastExt(Box::new(
                    spellwake_engine::characteristics::ZoneCastPermissionSpec {
                        zones: vec![
                            spellwake_engine::characteristics::CastPermissionZone::LibraryTop,
                        ],
                        filter: Box::new(ef),
                        lands_allowed: lands,
                        once_each_turn,
                        spend_mana_as_any_color: any_color,
                        bound_zone_owner: zr.owner == v2::ZoneOwner::ThatPlayer,
                        ..Default::default()
                    },
                )))
            } else if once_each_turn {
                Ok(CastPermissionRule::PlayLibraryTopFiltered {
                    lands_allowed: lands,
                    filter: Box::new(ef),
                    once_each_turn: true,
                    own_turn_only: false,
                })
            } else {
                Ok(CastPermissionRule::PlayLibraryTopMatching {
                    lands_allowed: lands,
                    filter: Box::new(ef),
                })
            }
        }
        v2::ZoneKind::Graveyard
            if !top_only && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default) =>
        {
            Ok(CastPermissionRule::GraveyardMatching {
                lands_allowed: lands,
                filter: Box::new(ef),
                once_each_turn,
            })
        }
        _ => Err(LoweringError::Unsupported("v2:static-play-from-zone-kind")),
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_play_from_zone_permission(
    player: v2::PlayerRef,
    filter: Option<&v2::ObjectFilter>,
    subject: Option<&v2::SubjectRef>,
    zone: Option<&v2::ZoneRef>,
    top_only: bool,
    lands: bool,
    spells: bool,
    once_each_turn: bool,
    any_color: bool,
    raw_cond: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if matches!(
        player,
        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer | v2::PlayerRef::ThatPlayer
    ) && let Some(zr) = zone
        && zr.zone == v2::ZoneKind::Exile
        && !top_only
    {
        let ef = match filter {
            Some(f) => lower_object_filter(f, ctx)?,
            None => ObjectFilter::any(),
        };
        let static_cond = lower_opt_static_cond(raw_cond, ctx)?;
        return push_static_ability(
            program,
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::ZoneCastExt(Box::new(
                    spellwake_engine::characteristics::ZoneCastPermissionSpec {
                        zones: vec![spellwake_engine::characteristics::CastPermissionZone::Exile],
                        filter: Box::new(ef),
                        lands_allowed: lands,
                        once_each_turn,
                        own_turn_only: raw_cond.is_some(),
                        spend_mana_as_any_color: any_color,
                        linked_to_source: true,
                        any_player: true,
                        any_type: any_color,
                        ..Default::default()
                    },
                )),
            },
            static_cond,
        );
    }
    if player != v2::PlayerRef::You {
        return Err(LoweringError::Unsupported(
            "v2:static-play-from-zone-player",
        ));
    }
    if let Some(zr) = zone
        && zr.zone == v2::ZoneKind::Graveyard
        && matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
        && !top_only
        && subject.is_none()
        && let Some(flt) = filter
        && let Some(stripped_flt) = strip_per_permanent_type_predicate(flt)
    {
        let (own_turn_only, rem_cond) = match raw_cond {
            Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)) => (true, None),
            other => (false, other),
        };
        let static_cond = lower_opt_static_cond(rem_cond, ctx)?;
        let ef = lower_object_filter(&stripped_flt, ctx)?;
        return push_static_ability(
            program,
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::ZoneCastExt(Box::new(ZoneCastPermissionSpec {
                    zones: vec![CastPermissionZone::Graveyard],
                    filter: Box::new(ef),
                    lands_allowed: lands,
                    own_turn_only,
                    per_permanent_type_each_turn: true,
                    ..ZoneCastPermissionSpec::default()
                })),
            },
            static_cond,
        );
    }
    let Some(zr) = zone else {
        return Err(LoweringError::Unsupported(
            "v2:static-play-from-zone-missing",
        ));
    };

    if matches!(subject, Some(v2::SubjectRef::SelfObject)) {
        if once_each_turn
            || any_color
            || top_only
            || filter.is_some_and(|f| !f.is_empty())
            || (!lands && !spells)
        {
            return Err(LoweringError::Unsupported("v2:static-self-zone-cast"));
        }
        match zr.zone {
            v2::ZoneKind::Graveyard
                if matches!(zr.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default) =>
            {
                if let Some(c) = raw_cond {
                    let rc = match c {
                        v2::ConditionExpr::PlayerCheck {
                            player: v2::PlayerRef::You,
                            kind:
                                v2::PlayerConditionKind::RolledDieResult {
                                    op: spellwake_oracle_compiler::ast::CompareOp::Eq,
                                    value,
                                },
                        } => ResolutionCondition {
                            left: EngineValueExpr::StateTrackInt(Box::new(
                                spellwake_engine::toolbox::StateTrackKeySpec {
                                    scope: spellwake_engine::toolbox::StateTrackScope::Player(
                                        Box::new(
                                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                                ResolvingPlayer::Controller,
                                            ),
                                        ),
                                    ),
                                    name: format!("rolled_die_this_turn:{value}"),
                                },
                            )),
                            comparison: Comparison::GreaterOrEqual,
                            right: EngineValueExpr::literal(1_i64),
                        },
                        _ => lower_resolution_condition(c, ctx)?,
                    };
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::GraveyardSelfConditional {
                                condition: Box::new(rc),
                                exile_if_graveyard: false,
                            },
                        },
                        None,
                    );
                }
                if program.graveyard_self_cast.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:static-duplicate-graveyard-self-cast",
                    ));
                }
                program.graveyard_self_cast = Some(GraveyardSelfCast::Unconditional);
                return Ok(());
            }
            v2::ZoneKind::Exile
                if matches!(
                    zr.owner,
                    v2::ZoneOwner::You
                        | v2::ZoneOwner::Default
                        | v2::ZoneOwner::Any
                        | v2::ZoneOwner::All
                ) =>
            {
                if let Some(c) = raw_cond {
                    let rc = lower_resolution_condition(c, ctx)?;
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::ExileSelfConditional {
                                condition: Box::new(rc),
                            },
                        },
                        None,
                    );
                }
                program.cast_from_own_exile = true;
                return Ok(());
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:static-self-zone-cast"));
            }
        }
    }

    let static_cond = lower_opt_static_cond(raw_cond, ctx)?;
    let permission = build_non_self_play_from_zone_permission(
        *zr,
        filter,
        subject,
        top_only,
        lands,
        spells,
        once_each_turn,
        any_color,
        ctx,
    )?;
    push_static_ability(
        program,
        StaticContinuousAbility::CastPermission {
            id: ctx.alloc_static_id(),
            permission,
        },
        static_cond,
    )
}

fn is_plain_all_creatures_filter(filter: &v2::ObjectFilter) -> bool {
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
        any_spell,
        is_ability,
    } = filter;
    all_types.union(*any_types) == AstCardTypeMask::CREATURE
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
        && zones.is_empty()
        && combat.is_none()
        && tapped.is_none()
        && token.is_none()
        && required_keywords.is_empty()
        && forbidden_keywords.is_empty()
        && stat_bounds.is_empty()
        && flags.is_empty()
        && predicates.is_empty()
        && !*any_permanent
        && !*any_card
        && !*any_spell
        && !*is_ability
}

fn is_plain_typed_permanent_filter(
    filter: &v2::ObjectFilter,
    required_type: AstCardTypeMask,
    required_controller: Option<ControllerRelation>,
    required_token: Option<bool>,
) -> bool {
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
        any_spell,
        is_ability,
    } = filter;
    all_types.union(*any_types) == required_type
        && *controller == required_controller
        && *token == required_token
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
        && required_keywords.is_empty()
        && forbidden_keywords.is_empty()
        && stat_bounds.is_empty()
        && flags.is_empty()
        && predicates.is_empty()
        && !*any_permanent
        && !*any_card
        && !*any_spell
        && !*is_ability
}

fn lower_trigger_modifier_into_program(
    kind: v2::TriggerModifierKind,
    filter: &v2::ObjectFilter,
    permanent_filter: Option<&v2::ObjectFilter>,
    extra_count: u8,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match kind {
        v2::TriggerModifierKind::EntersDontTrigger => {
            let entering = lower_filter_to_permanent_selector(filter, false, ctx)?;
            let source = match permanent_filter {
                Some(pf) => Some(Box::new(lower_filter_to_permanent_selector(
                    pf, false, ctx,
                )?)),
                None => None,
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::SuppressEntersTriggers {
                        entering: Box::new(entering),
                        source,
                    },
                },
                None,
            )
        }
        v2::TriggerModifierKind::AdditionalOnAbility => {
            if extra_count == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:static-trigger-modifier-zero",
                ));
            }
            // Handle `"if a triggered ability of ~ or <other> triggers"` where the parser encodes
            // `~` as an empty `ObjectFilter::default()` in the first branch of `AnyOf`.
            if let Some((base, branches)) = extract_single_any_of(filter)
                && base.is_empty()
                && branches.len() == 2
                && branches[0].is_empty()
                && !branches[1].is_empty()
            {
                let self_sel = PermanentSelector {
                    controller: ControllerSelector::SourceItself,
                    ..PermanentSelector::default()
                };
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let other_res = lower_subject_to_permanent_selector(
                    &v2::SubjectRef::All(Box::new(branches[1].clone())),
                    ctx,
                );
                ctx.self_antecedent = prev_self;
                let mut other_sel = other_res?;
                other_sel.exclude_source = true;
                push_static_ability(
                    program,
                    StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::AdditionalTrigger(Box::new(
                            TriggerMultiplierRule {
                                additional: extra_count,
                                event: TriggerMultiplierEvent::Any,
                                triggering_source: Some(self_sel),
                                exclude_self: false,
                                exclude_sacrifice_triggers: false,
                                target_owned_emblems: false,
                            },
                        )),
                    },
                    None,
                )?;
                return push_static_ability(
                    program,
                    StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule: StaticModifierRule::AdditionalTrigger(Box::new(
                            TriggerMultiplierRule {
                                additional: extra_count,
                                event: TriggerMultiplierEvent::Any,
                                triggering_source: Some(other_sel),
                                exclude_self: true,
                                exclude_sacrifice_triggers: false,
                                target_owned_emblems: false,
                            },
                        )),
                    },
                    None,
                );
            }
            if let Some(parts) = try_split_disjoint_any_of_filter(filter) {
                for part in parts {
                    lower_trigger_modifier_into_program(
                        kind,
                        &part,
                        permanent_filter,
                        extra_count,
                        program,
                        ctx,
                    )?;
                }
                return Ok(());
            }
            let triggering_source = if filter.is_empty() {
                None
            } else {
                Some(lower_subject_to_zoned_permanent_selector(
                    &v2::SubjectRef::All(Box::new(filter.clone())),
                    ctx,
                )?)
            };
            let exclude_self = filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::AdditionalTrigger(Box::new(TriggerMultiplierRule {
                        additional: extra_count,
                        event: TriggerMultiplierEvent::Any,
                        triggering_source,
                        exclude_self,
                        exclude_sacrifice_triggers: false,
                        target_owned_emblems: false,
                    })),
                },
                None,
            )
        }
        v2::TriggerModifierKind::AdditionalOnEnters
        | v2::TriggerModifierKind::AdditionalOnDies
        | v2::TriggerModifierKind::AdditionalOnEntersOrLeaves
        | v2::TriggerModifierKind::AdditionalOnAttacks
        | v2::TriggerModifierKind::AdditionalOnSpellCastOrCopy
        | v2::TriggerModifierKind::AdditionalOnCombatDamageToPlayer => {
            if extra_count == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:static-trigger-modifier-zero",
                ));
            }
            let is_pure_owned_emblem_filter = |pf: &v2::ObjectFilter| -> bool {
                pf.all_types.is_empty()
                    && pf.any_types.is_empty()
                    && pf.forbidden_types.is_empty()
                    && pf.required_supertypes.is_empty()
                    && pf.forbidden_supertypes.is_empty()
                    && pf.subtypes.len() == 1
                    && pf.subtypes[0].eq_ignore_ascii_case("emblem")
                    && pf.forbidden_subtypes.is_empty()
                    && pf.any_colors.is_empty()
                    && pf.forbidden_colors.is_empty()
                    && pf.color_arity.is_none()
                    && pf.controller.is_none()
                    && pf.owner == Some(ControllerRelation::OwnerYou)
                    && pf.zones.is_empty()
                    && pf.combat.is_none()
                    && pf.tapped.is_none()
                    && pf.token.is_none()
                    && pf.required_keywords.is_empty()
                    && pf.forbidden_keywords.is_empty()
                    && pf.stat_bounds.is_empty()
                    && pf.flags.is_empty()
                    && !pf.any_permanent
                    && !pf.any_card
                    && !pf.any_spell
                    && !pf.is_ability
                    && pf.predicates.is_empty()
            };
            if let Some(pf) = permanent_filter {
                if let Some((base, branches)) = extract_single_any_of(pf)
                    && base.is_empty()
                    && branches.len() == 2
                    && (is_pure_owned_emblem_filter(&branches[0])
                        ^ is_pure_owned_emblem_filter(&branches[1]))
                {
                    for part in branches {
                        lower_trigger_modifier_into_program(
                            kind,
                            filter,
                            Some(&part),
                            extra_count,
                            program,
                            ctx,
                        )?;
                    }
                    return Ok(());
                }
                if let Some(parts) = try_split_disjoint_any_of_filter(pf) {
                    for part in parts {
                        lower_trigger_modifier_into_program(
                            kind,
                            filter,
                            Some(&part),
                            extra_count,
                            program,
                            ctx,
                        )?;
                    }
                    return Ok(());
                }
            }
            let (triggering_source, exclude_self, target_owned_emblems) = match permanent_filter {
                None => (None, false, false),
                Some(pf) if pf.is_empty() => (None, false, false),
                Some(pf) => {
                    if matches!(
                        pf.controller,
                        Some(
                            ControllerRelation::Opponent
                                | ControllerRelation::Opponents
                                | ControllerRelation::NotYou
                        )
                    ) {
                        return Err(LoweringError::Unsupported(
                            "v2:static-trigger-modifier-opponent-source",
                        ));
                    }
                    let is_pure_self_ref = pf.all_types.is_empty()
                        && pf.any_types.is_empty()
                        && pf.forbidden_types.is_empty()
                        && pf.required_supertypes.is_empty()
                        && pf.forbidden_supertypes.is_empty()
                        && pf.subtypes.is_empty()
                        && pf.forbidden_subtypes.is_empty()
                        && pf.any_colors.is_empty()
                        && pf.forbidden_colors.is_empty()
                        && pf.color_arity.is_none()
                        && pf.controller.is_none()
                        && pf.owner.is_none()
                        && pf.zones.is_empty()
                        && pf.combat.is_none()
                        && pf.tapped.is_none()
                        && pf.token.is_none()
                        && pf.required_keywords.is_empty()
                        && pf.forbidden_keywords.is_empty()
                        && pf.stat_bounds.is_empty()
                        && pf.flags.is_empty()
                        && !pf.any_permanent
                        && !pf.any_card
                        && !pf.any_spell
                        && !pf.is_ability
                        && pf.predicates.as_slice() == [v2::FilterPredicate::NamedSelf];
                    if is_pure_owned_emblem_filter(pf) {
                        (None, false, true)
                    } else {
                        let sel = if is_pure_self_ref {
                            PermanentSelector {
                                controller: ControllerSelector::SourceItself,
                                ..PermanentSelector::default()
                            }
                        } else {
                            lower_subject_to_permanent_selector(
                                &v2::SubjectRef::All(Box::new(pf.clone())),
                                ctx,
                            )?
                        };
                        (
                            Some(sel),
                            pf.flags.contains(v2::FilterFlags::EXCLUDE_SELF),
                            false,
                        )
                    }
                }
            };
            let (event, exclude_sacrifice_triggers) = match kind {
                v2::TriggerModifierKind::AdditionalOnEnters => {
                    let ef = lower_object_filter(filter, ctx)?;
                    (TriggerMultiplierEvent::Enters(ef), false)
                }
                v2::TriggerModifierKind::AdditionalOnDies => {
                    let ef = lower_object_filter(filter, ctx)?;
                    (TriggerMultiplierEvent::Dies(ef), true)
                }
                v2::TriggerModifierKind::AdditionalOnEntersOrLeaves => {
                    let ef = lower_object_filter(filter, ctx)?;
                    (
                        TriggerMultiplierEvent::AnyOf(vec![
                            TriggerMultiplierEvent::Enters(ef),
                            TriggerMultiplierEvent::LeavesBattlefield(ef),
                        ]),
                        false,
                    )
                }
                v2::TriggerModifierKind::AdditionalOnAttacks => {
                    let ef = lower_object_filter(filter, ctx)?;
                    (TriggerMultiplierEvent::Attacks(ef), false)
                }
                v2::TriggerModifierKind::AdditionalOnSpellCastOrCopy => {
                    let sf = lower_spell_filter(filter, ctx)?;
                    (TriggerMultiplierEvent::SpellCastOrCopy(sf), false)
                }
                v2::TriggerModifierKind::AdditionalOnCombatDamageToPlayer => {
                    let types = filter.all_types.union(filter.any_types);
                    let types_ok = types.is_empty() || types == AstCardTypeMask::CREATURE;
                    let source_controller = match filter.controller {
                        None => ControllerFilter::Any,
                        Some(ControllerRelation::You) => ControllerFilter::You,
                        Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                            ControllerFilter::Opponent
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-trigger-modifier-damage-source-filter",
                            ));
                        }
                    };
                    let no_extra = filter.forbidden_types.is_empty()
                        && filter.required_supertypes.is_empty()
                        && filter.forbidden_supertypes.is_empty()
                        && filter.subtypes.is_empty()
                        && filter.forbidden_subtypes.is_empty()
                        && filter.any_colors.is_empty()
                        && filter.forbidden_colors.is_empty()
                        && filter.color_arity.is_none()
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
                    if !(types_ok && no_extra) {
                        return Err(LoweringError::Unsupported(
                            "v2:static-trigger-modifier-damage-source-filter",
                        ));
                    }
                    (
                        TriggerMultiplierEvent::DealsDamage {
                            combat_only: true,
                            to_player_only: true,
                            source_controller,
                        },
                        false,
                    )
                }
                _ => unreachable!("guarded by outer match"),
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::AdditionalTrigger(Box::new(TriggerMultiplierRule {
                        additional: extra_count,
                        event,
                        triggering_source,
                        exclude_self,
                        exclude_sacrifice_triggers,
                        target_owned_emblems,
                    })),
                },
                None,
            )
        }
        v2::TriggerModifierKind::AdditionalTriggers => {
            // `v2::TriggerModifierKind::AdditionalTriggers` represents events without a dedicated
            // trigger multiplier event kind (such as turning face up or drawing a card).
            let _ = permanent_filter;
            Err(LoweringError::Unsupported(
                "v2:static-trigger-modifier-event-unspecified",
            ))
        }
        v2::TriggerModifierKind::EntersOrDiesDontTrigger => Err(LoweringError::Unsupported(
            "v2:static-enters-or-dies-dont-trigger",
        )),
        v2::TriggerModifierKind::AdditionalOnTurnFaceUp => Err(LoweringError::Unsupported(
            "v2:static-trigger-modifier-turn-face-up",
        )),
        v2::TriggerModifierKind::AdditionalOnDungeonRoom => {
            if permanent_filter.is_some()
                || extra_count == 0
                || !filter.predicates.is_empty()
                || !filter.flags.is_empty()
                || !filter.zones.is_empty()
                || !matches!(
                    filter.owner,
                    None | Some(ControllerRelation::You | ControllerRelation::OwnerYou)
                )
            {
                return Err(LoweringError::Unsupported(
                    "v2:static-trigger-modifier-dungeon-room",
                ));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::AdditionalTrigger(Box::new(TriggerMultiplierRule {
                        additional: extra_count,
                        event: TriggerMultiplierEvent::DungeonRoom,
                        triggering_source: None,
                        exclude_self: false,
                        exclude_sacrifice_triggers: false,
                        target_owned_emblems: false,
                    })),
                },
                None,
            )
        }
        v2::TriggerModifierKind::WardDontTrigger => {
            Err(LoweringError::Unsupported("v2:static-ward-dont-trigger"))
        }
    }
}

fn lower_hand_size_into_program(
    player: v2::PlayerRef,
    rule: &v2::HandSizeRule,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match rule {
        v2::HandSizeRule::Delta(delta) => {
            if *delta == 0 {
                return Err(LoweringError::Unsupported("v2:static-hand-size-zero-delta"));
            }
            let delta_i8 = i8::try_from(*delta)
                .map_err(|_| LoweringError::Unsupported("v2:static-hand-size-delta-overflow"))?;
            let rel = lower_static_player_relation(player)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::ModifyMaxHandSize {
                        player: rel,
                        delta: delta_i8,
                    },
                },
                None,
            )
        }
        v2::HandSizeRule::Set(val) => {
            let rule = if player == v2::PlayerRef::You
                && let Some(n) = lower_value_const(val).and_then(|v| u8::try_from(v).ok())
            {
                StaticDrawRule::MaxHandSize(n)
            } else {
                let affected = lower_static_hand_size_player(player)?;
                let expr = lower_value_expr(val, ctx)?;
                StaticDrawRule::MaxHandSizeExpr {
                    player: affected,
                    value: Box::new(expr),
                }
            };
            push_static_ability(
                program,
                StaticContinuousAbility::DrawRule {
                    id: ctx.alloc_static_id(),
                    rule,
                },
                None,
            )
        }
    }
}

fn rewrite_cond_that_player_to_attached_host(cond: &v2::ConditionExpr) -> v2::ConditionExpr {
    let rw_player = |p: v2::PlayerRef| {
        if matches!(p, v2::PlayerRef::ThatPlayer) {
            v2::PlayerRef::ItsController
        } else {
            p
        }
    };
    match cond {
        v2::ConditionExpr::Not(inner) => {
            v2::ConditionExpr::Not(Box::new(rewrite_cond_that_player_to_attached_host(inner)))
        }
        v2::ConditionExpr::And(a, b) => v2::ConditionExpr::And(
            Box::new(rewrite_cond_that_player_to_attached_host(a)),
            Box::new(rewrite_cond_that_player_to_attached_host(b)),
        ),
        v2::ConditionExpr::Or(a, b) => v2::ConditionExpr::Or(
            Box::new(rewrite_cond_that_player_to_attached_host(a)),
            Box::new(rewrite_cond_that_player_to_attached_host(b)),
        ),
        v2::ConditionExpr::PlayerCheck { player, kind } => v2::ConditionExpr::PlayerCheck {
            player: rw_player(*player),
            kind: *kind,
        },
        other => other.clone(),
    }
}

fn lower_subject_rule_into_program(
    subject: &v2::SubjectRef,
    rule: &v2::SubjectStaticRule,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let rewritten_cond = if matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
                | v2::AnaphoraRef::EnchantedPermanent
                | v2::AnaphoraRef::EquippedCreature
        )
    ) {
        condition.map(rewrite_cond_that_player_to_attached_host)
    } else {
        None
    };
    let effective_cond = rewritten_cond.as_ref().or(condition);
    let cond = lower_opt_static_cond(effective_cond, ctx)?;
    match rule {
        v2::SubjectStaticRule::CanAttackWithDefender => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::CanAttackAsThoughNoDefender,
                    )]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::DoesntUntap => match subject {
            v2::SubjectRef::SelfObject => push_static_ability(
                program,
                StaticContinuousAbility::UntapRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticUntapRule::SourceSkipsUntap,
                },
                cond,
            ),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EnchantedCreature | v2::AnaphoraRef::EnchantedPermanent,
            ) => push_static_ability(
                program,
                StaticContinuousAbility::UntapRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticUntapRule::EnchantedCreatureSkipsUntap,
                },
                cond,
            ),
            _ => {
                let sel = lower_subject_to_permanent_selector(subject, ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                            doesnt_untap: true,
                            ..AbilityChange::default()
                        })]),
                    },
                    cond,
                )
            }
        },
        v2::SubjectStaticRule::MustAttack => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::MustAttackEachCombatIfAble,
                    )]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::CanBlockAdditional(n) => {
            if *n == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:static-can-block-additional-zero",
                ));
            }
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            let parts = (0..*n)
                .map(|_| StaticPart::BlockingRestriction(BlockingRestriction::AdditionalBlock))
                .collect();
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(parts),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::CanBlockAnyNumber => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::CanBlockAnyNumber,
                    )]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::EntersTapped => {
            if matches!(subject, v2::SubjectRef::SelfObject) && cond.is_none() {
                return set_entry_tap(program, EntryTap::Always);
            }
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::OthersEnterTapped(Box::new(sel)),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::EntersUntapped => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::EnterUntapped(Box::new(sel)),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::MayNotUntap => {
            if !matches!(subject, v2::SubjectRef::SelfObject) {
                return Err(LoweringError::Unsupported(
                    "v2:static-may-not-untap-non-self",
                ));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::UntapRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticUntapRule::MayChooseNotToUntapSource,
                },
                cond,
            )
        }
        v2::SubjectStaticRule::AllCreatureTypes => {
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Add(StaticSubtypeOperand::AllCreatureTypes),
                    })]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::UntapDuringEachOtherUntap => {
            let rule = if matches!(subject, v2::SubjectRef::SelfObject) {
                StaticUntapRule::UntapDuringOtherPlayersUntap
            } else {
                let sel = lower_subject_to_permanent_selector(subject, ctx)?;
                StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(Box::new(sel))
            };
            push_static_ability(
                program,
                StaticContinuousAbility::UntapRule {
                    id: ctx.alloc_static_id(),
                    rule,
                },
                cond,
            )
        }
        v2::SubjectStaticRule::AdditionalTypesChosen | v2::SubjectStaticRule::IsChosenType => {
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Add(
                            StaticSubtypeOperand::SourceEntryCreatureType,
                        ),
                    })]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::IsChosenColor => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Color(ColorOperation::Set(
                        StaticColorOperand::SourceEntryColor,
                    ))]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::AssignDamageByToughness => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::AssignDamageByToughness,
                    )]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::AssignDamageAsUnblocked => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::AssignDamageAsThoughUnblocked,
                    )]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::AllMustBlock => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::AllDefendingCreaturesMustBlock,
                    )]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::IgnoreKeywordForBlocking(kw) => {
            if *kw == v2::KeywordKind::Hexproof {
                let sel = lower_subject_to_permanent_selector(subject, ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::IgnoreOpponentsHexproof {
                            selector: Box::new(sel),
                            include_shroud: false,
                        },
                    },
                    cond,
                )
            } else if let Some(ignore) = lower_blocking_keyword_ignore(*kw) {
                let (effective_subject, restriction) =
                    prepare_ignore_keyword_for_blocking(subject, *kw, ignore);
                let sel = lower_subject_to_permanent_selector(&effective_subject, ctx)?;
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: StaticParts(vec![StaticPart::BlockingRestriction(restriction)]),
                    },
                    cond,
                )
            } else {
                Err(LoweringError::Unsupported(
                    "v2:static-ignore-keyword-for-blocking",
                ))
            }
        }
        v2::SubjectStaticRule::CopyActivatedAbilities(flt) => {
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            let (zone, ef) = lower_static_zone_and_filter(flt, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::InheritZoneAbilities {
                        zone,
                        filter: Box::new(ef),
                        scope: spellwake_engine::characteristics::InheritAbilityScope::Activated,
                    }]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::RemoveTypes(mask) => {
            let removed = lower_card_type_set(*mask);
            if removed.is_empty() {
                return Err(LoweringError::Unsupported("v2:static-remove-empty-types"));
            }
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Remove(removed),
                        subtypes: SubtypeOperation::Keep,
                    })]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::SetSupertypes {
            supertypes,
            keep_existing,
        } => {
            let op = lower_static_supertype_op(
                *supertypes,
                *keep_existing,
                "v2:static-set-supertypes-empty",
            )?;
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: op,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Keep,
                    })]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::LoseAllLandTypes => {
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Set(StaticLandSubtypeOperand::Literal(
                            BTreeSet::new(),
                        )),
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Keep,
                    })]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::LoseAllCreatureTypes => {
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Set(StaticSubtypeOperand::Literal(
                            BTreeSet::new(),
                        )),
                    })]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::SetColors {
            colors,
            keep_existing,
        } => {
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            let color_set = lower_color_set(*colors);
            let op = if *keep_existing {
                ColorOperation::Add(StaticColorOperand::Literal(color_set))
            } else {
                ColorOperation::Set(StaticColorOperand::Literal(color_set))
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Color(op)]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::LoseKeywords(kws) => {
            let mut removed = BTreeSet::new();
            for kw in kws {
                removed.extend(lower_keyword_abilities(kw, ctx)?);
            }
            if removed.is_empty() {
                return Err(LoweringError::Unsupported("v2:static-lose-keywords-empty"));
            }
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                        removed_keywords: removed,
                        ..AbilityChange::default()
                    })]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::CantHaveOrGainKeywords(kws) => {
            let mut suppressed = BTreeSet::new();
            for kw in kws {
                suppressed.extend(lower_keyword_abilities(kw, ctx)?);
            }
            if suppressed.is_empty() {
                return Err(LoweringError::Unsupported("v2:static-lose-keywords-empty"));
            }
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                        suppressed_keywords: suppressed,
                        ..AbilityChange::default()
                    })]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::CanBlockAdditionalExpr(expr) => {
            let Some(n) = lower_value_const(expr)
                .and_then(|v| u8::try_from(v).ok())
                .filter(|&v| v > 0)
            else {
                return Err(LoweringError::Unsupported(
                    "v2:static-can-block-additional-expr",
                ));
            };
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            let parts = (0..n)
                .map(|_| StaticPart::BlockingRestriction(BlockingRestriction::AdditionalBlock))
                .collect();
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(parts),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::LethalDamageByPower => {
            let matches_controlled_creatures = matches!(
                subject,
                v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
                    if is_plain_typed_permanent_filter(
                        f,
                        AstCardTypeMask::CREATURE,
                        Some(ControllerRelation::You),
                        None,
                    )
            );
            if !matches_controlled_creatures {
                return Err(LoweringError::Unsupported(
                    "v2:static-lethal-damage-by-power-subject",
                ));
            }
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::LethalUsesPower,
                },
                cond,
            )
        }
        v2::SubjectStaticRule::CanAttackOpponentsAsThoughHaste => Err(LoweringError::Unsupported(
            "v2:static-can-attack-opponents-as-though-haste",
        )),
        v2::SubjectStaticRule::SetNameAndCreatureTypeLastChosen => Err(LoweringError::Unsupported(
            "v2:static-set-name-and-creature-type-last-chosen",
        )),
        v2::SubjectStaticRule::MustAttackPlayer(target_player) => {
            let target = match target_player {
                v2::PlayerRef::OpponentWithMostLife => {
                    spellwake_engine::characteristics::MustAttackPlayerTarget::OpponentWithMostLife
                }
                v2::PlayerRef::ItsController | v2::PlayerRef::EnchantedPlayer => {
                    spellwake_engine::characteristics::MustAttackPlayerTarget::AttachedController
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:static-must-attack-player"));
                }
            };
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::CombatTargetRule {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    rule: spellwake_engine::characteristics::CombatTargetRule::MustAttackPlayer(
                        target,
                    ),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::UseToughnessForAction {
            crew,
            saddle,
            station,
        } => {
            let abilities =
                (u8::from(*crew)) | (u8::from(*saddle) << 1) | (u8::from(*station) << 2);
            if abilities == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:static-use-toughness-for-action",
                ));
            }
            let sel = lower_subject_to_permanent_selector(subject, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::CrewAndSaddlePowerBonus {
                        selector: Box::new(sel),
                        abilities,
                        contribution:
                            spellwake_engine::characteristics::PowerAbilityContribution::UseToughness,
                    },
                },
                cond,
            )
        }
        v2::SubjectStaticRule::CanBlockAsThoughUntapped => Err(LoweringError::Unsupported(
            "v2:static-can-block-as-though-untapped",
        )),
        v2::SubjectStaticRule::BoastTwicePerTurn => {
            Err(LoweringError::Unsupported("v2:static-boast-twice-per-turn"))
        }
        v2::SubjectStaticRule::AssignDamageAsPositivePower => Err(LoweringError::Unsupported(
            "v2:static-assign-damage-as-positive-power",
        )),
        v2::SubjectStaticRule::HasChosenAbilities => {
            if ctx.entry_chosen_ability_combos.is_empty() {
                return Err(LoweringError::Unsupported("v2:static-has-chosen-abilities"));
            }
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            let combos = ctx.entry_chosen_ability_combos.clone();
            for (idx, combo) in combos.into_iter().enumerate() {
                let idx_u8 = u8::try_from(idx)
                    .map_err(|_| LoweringError::Unsupported("v2:static-has-chosen-abilities"))?;
                let opt_cond = spellwake_engine::toolbox::ConditionExpr::Resolution(Box::new(
                    spellwake_engine::program::ResolutionCondition {
                        left: EngineValueExpr::SourceState(SourceStateExpr::EntryOptionChosen(
                            idx_u8,
                        )),
                        comparison: Comparison::GreaterOrEqual,
                        right: EngineValueExpr::literal(1),
                    },
                ));
                let merged = match cond.clone() {
                    Some(prev) => Some(spellwake_engine::toolbox::ConditionExpr::And(vec![
                        prev, opt_cond,
                    ])),
                    None => Some(opt_cond),
                };
                let parts = vec![StaticPart::Abilities(AbilityChange::grant_keywords(combo))];
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel.clone(),
                        parts: StaticParts(parts),
                    },
                    merged,
                )?;
            }
            Ok(())
        }
        v2::SubjectStaticRule::EveryNonbasicLandType { .. } => Err(LoweringError::Unsupported(
            "v2:static-every-nonbasic-land-type",
        )),
        v2::SubjectStaticRule::IsChosenColorWithKeep { keep_existing } => {
            let sel = lower_subject_to_zoned_permanent_selector(subject, ctx)?;
            let op = if *keep_existing {
                ColorOperation::Add(StaticColorOperand::SourceEntryColor)
            } else {
                ColorOperation::Set(StaticColorOperand::SourceEntryColor)
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::Color(op)]),
                },
                cond,
            )
        }
        v2::SubjectStaticRule::ExtraPowerUpActivation => Err(LoweringError::Unsupported(
            "v2:static-extra-power-up-activation",
        )),
    }
}

fn lower_global_flag_into_program(
    flag: v2::StaticFlagKind,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match flag {
        v2::StaticFlagKind::CostReductionRule => {
            if program
                .continuous
                .iter()
                .chain(&program.additional_battlefield_abilities)
                .any(|ab| {
                    matches!(
                        ab,
                        StaticContinuousAbility::CostModifier {
                            modifier: SpellCostModifier::OptionalPayLifeColorDiscount { .. },
                            ..
                        }
                    )
                })
            {
                Ok(())
            } else {
                Err(LoweringError::Unsupported("v2:static-cost-reduction-rule"))
            }
        }
        v2::StaticFlagKind::DontLoseForZeroLife => push_static_ability(
            program,
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::ControllerCantLoseForZeroLife,
            },
            None,
        ),
        v2::StaticFlagKind::EntersUnderOpponentControl => {
            set_entry_tap(program, EntryTap::ChosenOpponentControls)
        }
        v2::StaticFlagKind::FlashSacrificeAtCleanup => push_static_ability(
            program,
            StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::FlashSacrificeAtCleanup,
            },
            None,
        ),
        v2::StaticFlagKind::EntersPrepared => {
            if !matches!(program.kind, ProgramKind::Permanent(_)) {
                return Err(LoweringError::Unsupported(
                    "v2:static-enters-prepared-nonpermanent",
                ));
            }
            program.enters_prepared = true;
            Ok(())
        }
        v2::StaticFlagKind::AllColors => push_static_ability(
            program,
            StaticContinuousAbility::CharacteristicDefining {
                id: ctx.alloc_static_id(),
                parts: DefiningParts(vec![DefiningPart::Colors(BTreeSet::from(Color::ALL))]),
            },
            None,
        ),
        v2::StaticFlagKind::CrewPowerBonus(bonus) => {
            let bonus_u8 = u8::try_from(bonus)
                .ok()
                .filter(|&v| v > 0)
                .ok_or(LoweringError::Unsupported("v2:static-crew-power-bonus"))?;
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::CrewAndSaddlePowerBonus {
                        selector: Box::new(PermanentSelector {
                            controller: ControllerSelector::SourceItself,
                            ..PermanentSelector::default()
                        }),
                        abilities: 1,
                        contribution:
                            spellwake_engine::characteristics::PowerAbilityContribution::Bonus(
                                bonus_u8,
                            ),
                    },
                },
                None,
            )
        }
        v2::StaticFlagKind::CanBeCommander => {
            program.can_be_commander = true;
            Ok(())
        }
        v2::StaticFlagKind::MayExertOnAttack => {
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
                    vec![
                        Instruction::OptionalSequence {
                            chooser: ResolvingPlayer::Controller,
                            instructions: 1,
                        },
                        Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Source,
                            ObjectMutation::TapState(TapStateOp::Exert),
                        ))),
                    ],
                ),
            });
            Ok(())
        }
        v2::StaticFlagKind::AppliesInAllZones => Err(LoweringError::Unsupported(
            "v2:static-flag-applies-in-all-zones",
        )),
        v2::StaticFlagKind::NamedSourcesCantActivate => Err(LoweringError::Unsupported(
            "v2:static-flag-named-sources-cant-activate",
        )),
        v2::StaticFlagKind::LoyaltyAsInstant => push_static_ability(
            program,
            StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::LoyaltyAsInstant { selector: None },
            },
            None,
        ),
        v2::StaticFlagKind::AnyNumberInDeck => {
            program.any_number_in_deck = true;
            Ok(())
        }
        v2::StaticFlagKind::DraftFaceUp => {
            program.draft_metadata.get_or_insert_default().draft_face_up = true;
            Ok(())
        }
        v2::StaticFlagKind::RetainAttachment(scope) => match scope {
            v2::RetainAttachmentScope::SelfOnly => {
                if program.permanent().and_then(|p| p.attachment).is_none() {
                    return Err(LoweringError::Unsupported(
                        "v2:static-retain-attachment-non-attachment",
                    ));
                }
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: PermanentSelector {
                            attached_to_source: true,
                            ..PermanentSelector::default()
                        },
                        parts: StaticParts(vec![StaticPart::RetainSourceAttachmentOnProtection]),
                    },
                    None,
                )
            }
            v2::RetainAttachmentScope::Auras => Err(LoweringError::Unsupported(
                "v2:static-retain-attachment-auras",
            )),
            v2::RetainAttachmentScope::AurasAlreadyAttached => Err(LoweringError::Unsupported(
                "v2:static-retain-attachment-auras-already-attached",
            )),
            v2::RetainAttachmentScope::AurasAndEquipmentAlreadyAttached { .. } => {
                Err(LoweringError::Unsupported(
                    "v2:static-retain-attachment-auras-and-equipment-already-attached",
                ))
            }
        },
        v2::StaticFlagKind::DevotionBonus(_) => {
            Err(LoweringError::Unsupported("v2:static-flag-devotion-bonus"))
        }
        v2::StaticFlagKind::NotLegendaryIfToken => Err(LoweringError::Unsupported(
            "v2:static-flag-not-legendary-if-token",
        )),
        v2::StaticFlagKind::ControlOpponentsWhileSearching => Err(LoweringError::Unsupported(
            "v2:static-flag-control-opponents-while-searching",
        )),
        v2::StaticFlagKind::VoteAdditionalTime => push_static_ability(
            program,
            StaticContinuousAbility::AdditionalVotes {
                id: ctx.alloc_static_id(),
                count: 1,
            },
            None,
        ),
        v2::StaticFlagKind::ChooseColorBeforeGame => Err(LoweringError::Unsupported(
            "v2:static-flag-choose-color-before-game",
        )),
        v2::StaticFlagKind::DamageAsThoughWither => Err(LoweringError::Unsupported(
            "v2:static-flag-damage-as-though-wither",
        )),
        v2::StaticFlagKind::AttackingPlayerChoosesBlockers => Err(LoweringError::Unsupported(
            "v2:static-flag-attacking-player-chooses-blockers",
        )),
        v2::StaticFlagKind::DeckMaxCopies(_) => {
            Err(LoweringError::Unsupported("v2:static-flag-deck-max-copies"))
        }
        v2::StaticFlagKind::DamageToYouAsInfect => Err(LoweringError::Unsupported(
            "v2:static-flag-damage-to-you-as-infect",
        )),
        v2::StaticFlagKind::MinimumSpellCost(_) => Err(LoweringError::Unsupported(
            "v2:static-flag-minimum-spell-cost",
        )),
        v2::StaticFlagKind::UnspentManaLossDealsDamage => Err(LoweringError::Unsupported(
            "v2:static-flag-unspent-mana-loss-deals-damage",
        )),
        v2::StaticFlagKind::GainLifeFromRadiation => Err(LoweringError::Unsupported(
            "v2:static-flag-gain-life-from-radiation",
        )),
        v2::StaticFlagKind::ChangeAllColorWordsToChosen => Err(LoweringError::Unsupported(
            "v2:static-flag-change-all-color-words-to-chosen",
        )),
        v2::StaticFlagKind::ActivateExhaustAsThoughNotActivated => Err(LoweringError::Unsupported(
            "v2:static-flag-activate-exhaust-as-though-not-activated",
        )),
        v2::StaticFlagKind::XCantBeZero => {
            let restriction = CastTimingRestriction::XNonZero;
            program.cast_timing = Some(match program.cast_timing.take() {
                None => restriction,
                Some(CastTimingRestriction::All(mut items)) => {
                    items.push(restriction);
                    CastTimingRestriction::All(items)
                }
                Some(prev) => CastTimingRestriction::All(vec![prev, restriction]),
            });
            Ok(())
        }
    }
}

fn lower_static_supertype_op(
    supertypes: AstSupertypeMask,
    keep_existing: bool,
    empty_err: &'static str,
) -> LowerResult<TypeOperation<Supertype>> {
    if (supertypes.0 & AstSupertypeMask::HISTORIC.0) != 0 {
        return Err(LoweringError::Unsupported("v2:supertype:historic-mutation"));
    }
    let _ = lower_supertype_mask(supertypes)?;
    let set = lower_supertype_set(supertypes);
    if set.is_empty() {
        return Err(LoweringError::Unsupported(empty_err));
    }
    Ok(if keep_existing {
        TypeOperation::Add(set)
    } else {
        TypeOperation::Set(set)
    })
}

fn lower_filter_rule_into_program(
    filter: &v2::ObjectFilter,
    kind: v2::FilterStaticKind,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match kind {
        v2::FilterStaticKind::DoubleDamage => {
            let (src_flt, src_ctrl) = lower_damage_source_filter(Some(filter), ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDamageRule::ModifyDamage {
                        source: src_flt,
                        source_controller: src_ctrl,
                        recipient: StaticDamageRecipient::Any,
                        kind: StaticDamageKind::Any,
                        op: StaticDamageOp::Multiply(2),
                    },
                },
                None,
            )
        }
        v2::FilterStaticKind::AlsoAttacksIfAble => {
            let sel = lower_subject_to_permanent_selector(
                &v2::SubjectRef::All(Box::new(filter.clone())),
                ctx,
            )?;
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: sel,
                    parts: StaticParts(vec![StaticPart::BlockingRestriction(
                        BlockingRestriction::MustAttackEachCombatIfAble,
                    )]),
                },
                None,
            )
        }
        v2::FilterStaticKind::ActivateAbilitiesAsHaste => {
            let sel = lower_subject_to_permanent_selector(
                &v2::SubjectRef::All(Box::new(filter.clone())),
                ctx,
            )?;
            push_static_ability(
                program,
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::ActivateAbilitiesAsThoughHaste(Box::new(sel)),
                },
                None,
            )
        }
        v2::FilterStaticKind::SpendManaAsAnyColor | v2::FilterStaticKind::SpendManaAsAnyType => {
            let any_type = kind == v2::FilterStaticKind::SpendManaAsAnyType;
            let player = match filter.controller {
                Some(ControllerRelation::You) => PlayerRelation::Controller,
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                    PlayerRelation::Opponent
                }
                None => PlayerRelation::AnyParticipant,
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-spend-mana-as-any-color-player",
                    ));
                }
            };
            let mut cleaned = filter.clone();
            cleaned.controller = None;
            let spell_filter = if cleaned == v2::ObjectFilter::default() {
                None
            } else if cleaned.owner.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-spend-mana-as-any-color-owner",
                ));
            } else if cleaned
                == (v2::ObjectFilter {
                    any_spell: true,
                    ..Default::default()
                })
            {
                let mut upgraded = false;
                for ab in program
                    .continuous
                    .iter_mut()
                    .chain(program.additional_battlefield_abilities.iter_mut())
                {
                    if enable_any_color_on_exile_cast_permission(ab) {
                        upgraded = true;
                    }
                }
                if upgraded {
                    return Ok(());
                }
                return Err(LoweringError::Unsupported(
                    "v2:static-spend-mana-as-any-color-anaphoric-spell",
                ));
            } else {
                let sf = lower_spell_filter(&cleaned, ctx)?;
                if sf.cast_zone == SpellCastZoneFilter::LinkedExile {
                    return Err(LoweringError::Unsupported(
                        "v2:static-spend-mana-as-any-color-linked-exile",
                    ));
                }
                Some(Box::new(sf))
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::SpendManaAsAnyColor {
                        player,
                        filter: spell_filter,
                        ability_source: None,
                        any_type,
                    },
                },
                None,
            )
        }
        v2::FilterStaticKind::SpendManaAsAnyColorForAbilities
        | v2::FilterStaticKind::SpendManaAsAnyTypeForAbilities => {
            let any_type = kind == v2::FilterStaticKind::SpendManaAsAnyTypeForAbilities;
            let ability_source = if is_bare_named_self_filter(filter) {
                Some(Box::new(ObjectFilter::self_object()))
            } else if *filter == v2::ObjectFilter::default() {
                None
            } else {
                Some(Box::new(lower_object_filter(filter, ctx)?))
            };
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::SpendManaAsAnyColor {
                        player: PlayerRelation::Controller,
                        filter: None,
                        ability_source,
                        any_type,
                    },
                },
                None,
            )
        }
        v2::FilterStaticKind::AttachmentRestriction => {
            let obj_filter = lower_object_filter(filter, ctx)?;
            push_static_ability(
                program,
                StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::AttachmentRestriction(Box::new(obj_filter)),
                },
                None,
            )
        }
    }
}

fn is_prior_action_cost_scale(scale: &v2::ValueExpr) -> bool {
    match scale {
        v2::ValueExpr::PriorActionCount(_) => true,
        v2::ValueExpr::Count(flt) => flt
            .predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::AffectedByPriorAction(_))),
        _ => false,
    }
}

pub(super) fn try_lower_optional_cost_reduction_pair(
    first: &v2::StaticAbility,
    second: &v2::StaticAbility,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<CastReduction>> {
    let v2::StaticAbility::AdditionalCost {
        costs,
        optional: true,
        spell_filter: None,
    } = first
    else {
        return Ok(None);
    };
    let v2::StaticAbility::CostModifier {
        self_spell: true,
        delta,
        less: true,
        scale: Some(scale_expr),
        min_mana: None,
        condition: None,
        ..
    } = second
    else {
        return Ok(None);
    };
    if !is_prior_action_cost_scale(scale_expr) {
        return Ok(None);
    }
    let [cost_atom] = costs.as_slice() else {
        return Ok(None);
    };
    let Ok(per_card) = lower_pure_generic_mana_u8(delta, "v2:static-self-cost-delta") else {
        return Ok(None);
    };
    if per_card == 0 {
        return Ok(None);
    }
    match cost_atom {
        v2::Cost::Exile {
            count: v2::ValueExpr::Var(v2::VarName::X),
            filter,
            from,
        } => {
            let zones = if !from.is_empty() {
                from.as_slice()
            } else {
                filter.zones.as_slice()
            };
            if matches!(
                zones,
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Graveyard,
                    owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
                }]
            ) && ((filter.any_types == AstCardTypeMask::CREATURE && filter.all_types.is_empty())
                || (filter.all_types == AstCardTypeMask::CREATURE && filter.any_types.is_empty()))
                && filter.forbidden_types.is_empty()
                && filter.subtypes.is_empty()
                && filter.predicates.is_empty()
            {
                return Ok(Some(CastReduction::ExileGraveyardCreatures { per_card }));
            }
            if matches!(
                zones,
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Hand,
                    owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
                }]
            ) && filter.any_types.is_empty()
                && filter.all_types.is_empty()
                && filter.forbidden_types.is_empty()
                && filter.subtypes.is_empty()
                && filter.predicates.is_empty()
                && let Some(color) = single_color_from_mask(filter.any_colors)
            {
                return Ok(Some(CastReduction::ExileHandCards { color, per_card }));
            }
            Ok(None)
        }
        v2::Cost::Sacrifice {
            count: v2::ValueExpr::Var(v2::VarName::X),
            filter,
        } => {
            let ef = lower_object_filter(filter, ctx)?;
            Ok(Some(CastReduction::SacrificePermanents {
                filter: Box::new(ef),
                per_card,
            }))
        }
        v2::Cost::TapUntapped {
            count: v2::ValueExpr::Var(v2::VarName::X),
            filter,
        } if ((filter.any_types == AstCardTypeMask::CREATURE && filter.all_types.is_empty())
            || (filter.all_types == AstCardTypeMask::CREATURE && filter.any_types.is_empty()))
            && filter.forbidden_types.is_empty()
            && filter.subtypes.is_empty()
            && filter.predicates.is_empty() =>
        {
            Ok(Some(CastReduction::TapCreatures { per_card }))
        }
        _ => Ok(None),
    }
}

fn try_lower_optional_cost_reduction_compound<'a>(
    parts: &'a [v2::StaticAbility],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(CastReduction, &'a [v2::StaticAbility])>> {
    match parts {
        [first, second] => {
            if let Some(reduction) = try_lower_optional_cost_reduction_pair(first, second, ctx)? {
                return Ok(Some((reduction, &[])));
            }
            if let v2::StaticAbility::Compound(inner) = second
                && let Some((head, tail)) = inner.split_first()
                && let Some(reduction) = try_lower_optional_cost_reduction_pair(first, head, ctx)?
            {
                return Ok(Some((reduction, tail)));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn single_color_from_mask(mask: AstColorMask) -> Option<spellwake_engine::characteristics::Color> {
    use spellwake_engine::characteristics::Color;
    match mask.0 {
        1 => Some(Color::White),
        2 => Some(Color::Blue),
        4 => Some(Color::Black),
        8 => Some(Color::Red),
        16 => Some(Color::Green),
        _ => None,
    }
}

fn try_combine_win_lose_compound(
    parts: &[v2::StaticAbility],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<
    Option<(
        StaticContinuousAbility,
        Option<spellwake_engine::toolbox::ConditionExpr>,
    )>,
> {
    if parts.len() != 2 {
        return Ok(None);
    }
    match (&parts[0], &parts[1]) {
        (
            v2::StaticAbility::PlayerRestriction {
                player: v2::PlayerRef::You,
                restriction: v2::PlayerRestrictionKind::CantLoseGame,
                condition: c1,
            },
            v2::StaticAbility::PlayerRestriction {
                player: v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent,
                restriction: v2::PlayerRestrictionKind::CantWinGame,
                condition: c2,
            },
        ) if c1 == c2 => {
            let cond = lower_opt_static_cond(c1.as_ref(), ctx)?;
            Ok(Some((
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::ControllerCantLoseOpponentsCantWin,
                },
                cond,
            )))
        }
        (
            v2::StaticAbility::PlayerRestriction {
                player: v2::PlayerRef::You,
                restriction: v2::PlayerRestrictionKind::CantWinGame,
                condition: c1,
            },
            v2::StaticAbility::PlayerRestriction {
                player: v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent,
                restriction: v2::PlayerRestrictionKind::CantLoseGame,
                condition: c2,
            },
        ) if c1 == c2 => {
            let cond = lower_opt_static_cond(c1.as_ref(), ctx)?;
            Ok(Some((
                StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::ControllerCantWinOpponentsCantLose,
                },
                cond,
            )))
        }
        _ => Ok(None),
    }
}

fn lower_temp_next_spell_modifier(
    filter: &v2::ObjectFilter,
    effect: &v2::StaticAbility,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let mut stripped = filter.clone();
    stripped.controller = None;
    let ef = lower_object_filter(&stripped, ctx)?;
    let caster_rp_opt = match filter.controller {
        Some(ControllerRelation::You) => Some(ResolvingPlayer::Controller),
        Some(ControllerRelation::ThatPlayer) => {
            Some(lower_resolving_player(v2::PlayerRef::ThatPlayer, acc, ctx)?)
        }
        None => None,
        Some(_) => {
            return Err(LoweringError::Unsupported(
                "v2:temp-next-spell-modifier-caster",
            ));
        }
    };

    match effect {
        v2::StaticAbility::Compound(parts) => {
            for part in parts {
                lower_temp_next_spell_modifier(filter, part, duration.clone(), acc, ctx)?;
            }
            Ok(())
        }
        v2::StaticAbility::RuleRestriction {
            subject: None,
            rule: v2::RuleRestrictionKind::CantBeCountered,
            condition: None,
        } => {
            if caster_rp_opt != Some(ResolvingPlayer::Controller) {
                return Err(LoweringError::Unsupported(
                    "v2:temp-next-spell-modifier-caster",
                ));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::CantBeCountered {
                        colors: EngineColorMask::EMPTY,
                        filter: Some(ef),
                        controller_only: true,
                        next_only: true,
                        target_spell: false,
                        spells_only: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::ZoneCastPermission {
            player,
            filter: inner_filter,
            subject: None,
            zone: None,
            mode: v2::CastPermissionMode::AsThoughFlash { extra_cost: None },
            condition: None,
        } => {
            if inner_filter.as_ref().is_some_and(|f| f != filter) {
                return Err(LoweringError::Unsupported("v2:temp-next-spell-modifier"));
            }
            let rp = lower_resolving_player(*player, acc, ctx)?;
            if caster_rp_opt.is_some_and(|c| c != rp) {
                return Err(LoweringError::Unsupported(
                    "v2:temp-next-spell-modifier-caster",
                ));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::FilteredFlash {
                        player: rp,
                        filter: ef,
                        next_only: true,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::ZoneCastPermission {
            player,
            filter: inner_filter,
            subject: None,
            zone: None,
            mode: v2::CastPermissionMode::WithoutPaying,
            condition: None,
        } => {
            if inner_filter.as_ref().is_some_and(|f| f != filter) {
                return Err(LoweringError::Unsupported("v2:temp-next-spell-modifier"));
            }
            let rp = lower_resolving_player(*player, acc, ctx)?;
            if caster_rp_opt.is_some_and(|c| c != rp) {
                return Err(LoweringError::Unsupported(
                    "v2:temp-next-spell-modifier-caster",
                ));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::NextSpellModifier {
                        player: rp,
                        filter: Some(ef),
                        free: true,
                        keyword: None,
                        cast_keyword: None,
                        affinity_filter: None,
                        grant_ability: None,
                        entry_counters: Vec::new(),
                        entry_tapped: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::CostModifier {
            subject,
            self_spell: false,
            delta,
            less,
            scale,
            min_mana: None,
            condition: None,
        } => {
            let Some(caster_rp) = caster_rp_opt else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-next-spell-modifier-caster",
                ));
            };
            if subject != filter && !is_bare_any_spell(subject) {
                return Err(LoweringError::Unsupported("v2:temp-next-spell-modifier"));
            }
            let amount = if let Some(scale_expr) = scale {
                if delta.symbols.as_slice() == [v2::ManaSymbol::VariableX] {
                    return Err(LoweringError::Unsupported("v2:temp-next-spell-cost-mana"));
                }
                let n = lower_pure_generic_mana_u8(delta, "v2:temp-next-spell-cost-mana")?;
                let scale_val = lower_value_expr(scale_expr, ctx)?;
                if n == 1 {
                    scale_val
                } else {
                    scale_val.scaled(i64::from(n))
                }
            } else if delta.symbols.as_slice() == [v2::ManaSymbol::VariableX] {
                lower_value_expr(&v2::ValueExpr::Var(v2::VarName::X), ctx)?
            } else {
                let n = lower_pure_generic_mana_u8(delta, "v2:temp-next-spell-cost-mana")?;
                EngineValueExpr::Literal(RulesInteger::from(i64::from(n)))
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::SpellCostModifier {
                        players: AffectedPlayers::One(caster_rp),
                        filter: ef,
                        amount: Box::new(amount),
                        increase: !*less,
                        next_only: true,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::StaticAbility::GrantKeywords {
            subject,
            keywords,
            condition: None,
        } if !keywords.is_empty() => {
            let Some(caster_rp) = caster_rp_opt else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-next-spell-modifier-caster",
                ));
            };
            let subject_ok = match subject {
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell) => true,
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                    f.as_ref() == filter
                }
                _ => false,
            };
            if !subject_ok {
                return Err(LoweringError::Unsupported("v2:temp-next-spell-modifier"));
            }
            for kw in keywords {
                let rule = match (kw.kind, &kw.param) {
                    (v2::KeywordKind::Cascade, None) => TemporaryRuleKind::NextSpellModifier {
                        player: caster_rp,
                        filter: Some(ef),
                        free: false,
                        keyword: None,
                        cast_keyword: Some(NextSpellCastKeyword::Cascade),
                        affinity_filter: None,
                        grant_ability: None,
                        entry_counters: Vec::new(),
                        entry_tapped: false,
                    },
                    (v2::KeywordKind::Storm, None) => TemporaryRuleKind::NextSpellModifier {
                        player: caster_rp,
                        filter: Some(ef),
                        free: false,
                        keyword: None,
                        cast_keyword: Some(NextSpellCastKeyword::Storm),
                        affinity_filter: None,
                        grant_ability: None,
                        entry_counters: Vec::new(),
                        entry_tapped: false,
                    },
                    (v2::KeywordKind::Affinity, Some(v2::KeywordParam::Filter(aff_flt))) => {
                        if aff_flt.any_card || aff_flt.any_spell || aff_flt.is_ability {
                            return Err(LoweringError::Unsupported(
                                "v2:temp-next-spell-affinity-non-permanent",
                            ));
                        }
                        let aff_ef = lower_object_filter(aff_flt, ctx)?;
                        TemporaryRuleKind::next_spell_affinity(caster_rp, ef, aff_ef)
                    }
                    _ => {
                        if let Some(grant) = try_lower_granted_spell_keyword(kw, ctx)? {
                            TemporaryRuleKind::NextSpellModifier {
                                player: caster_rp,
                                filter: Some(ef),
                                free: false,
                                keyword: None,
                                cast_keyword: None,
                                affinity_filter: None,
                                grant_ability: Some(Box::new(grant)),
                                entry_counters: Vec::new(),
                                entry_tapped: false,
                            }
                        } else {
                            let engine_kw = lower_keyword_ability(kw, ctx)?;
                            TemporaryRuleKind::NextSpellModifier {
                                player: caster_rp,
                                filter: Some(ef),
                                free: false,
                                keyword: Some(engine_kw),
                                cast_keyword: None,
                                affinity_filter: None,
                                grant_ability: None,
                                entry_counters: Vec::new(),
                                entry_tapped: false,
                            }
                        }
                    }
                };
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(rule, duration.clone()),
                )));
            }
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:temp-next-spell-modifier")),
    }
}

fn lower_temp_rule_restriction(
    subject: Option<&v2::SubjectRef>,
    rule: &v2::RuleRestrictionKind,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match rule {
        v2::RuleRestrictionKind::CanBeTargetedIgnoringHexproof {
            by: v2::PlayerRef::You,
            hexproof: true,
            shroud: false,
        } => {
            let parts: Vec<&v2::SubjectRef> = match subject {
                Some(v2::SubjectRef::Compound(parts)) if !parts.is_empty() => {
                    parts.iter().collect()
                }
                Some(single) => vec![single],
                None => {
                    return Err(LoweringError::Unsupported(
                        "v2:temp-rule-restriction-no-subject",
                    ));
                }
            };
            for part in parts {
                if matches!(
                    part,
                    v2::SubjectRef::Player(
                        v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent
                    )
                ) {
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::temporary_static(
                                StaticContinuousAbility::IgnoreOpponentsPlayerHexproof {
                                    id: ctx.alloc_static_id(),
                                },
                            ),
                            duration.clone(),
                        ),
                    )));
                } else {
                    let sel = lower_subject_to_permanent_selector(part, ctx)?;
                    if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
                    }
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::temporary_static(
                                StaticContinuousAbility::Restriction {
                                    id: ctx.alloc_static_id(),
                                    rule: StaticRestriction::IgnoreOpponentsHexproof {
                                        selector: Box::new(sel),
                                        include_shroud: false,
                                    },
                                },
                            ),
                            duration.clone(),
                        ),
                    )));
                }
            }
            Ok(())
        }
        v2::RuleRestrictionKind::DamageCantBePrevented if subject.is_none() => {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::DamageCantBePrevented,
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantBeCast => {
            let Some(v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)) =
                subject
            else {
                return Err(LoweringError::Unsupported("v2:static-rule-restriction"));
            };
            let players = match f.controller {
                None => AffectedPlayers::EachPlayer,
                Some(ControllerRelation::You) => AffectedPlayers::One(ResolvingPlayer::Controller),
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
                    AffectedPlayers::EachOpponent
                }
                Some(ControllerRelation::TargetOpponent) => {
                    acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
                    AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
                }
                Some(ControllerRelation::TargetPlayer) => {
                    acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
                    AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
                }
                Some(ControllerRelation::ThatPlayer) => {
                    let p =
                        super::atoms::lower_resolving_player(v2::PlayerRef::ThatPlayer, acc, ctx)?;
                    AffectedPlayers::One(p)
                }
                Some(_) => return Err(LoweringError::Unsupported("v2:static-rule-restriction")),
            };
            let mut stripped = f.as_ref().clone();
            stripped.controller = None;
            let zone = if stripped.zones.is_empty() {
                None
            } else if stripped.zones.len() == 1 {
                let z = match stripped.zones[0].zone {
                    v2::ZoneKind::Hand => Some(spellwake_engine::program::SourceZoneFilter::Hand),
                    v2::ZoneKind::Graveyard => {
                        Some(spellwake_engine::program::SourceZoneFilter::Graveyard)
                    }
                    v2::ZoneKind::Exile => Some(spellwake_engine::program::SourceZoneFilter::Exile),

                    _ => None,
                };
                if z.is_some() {
                    stripped.zones.clear();
                    z
                } else {
                    return Err(LoweringError::Unsupported("v2:static-rule-restriction"));
                }
            } else {
                return Err(LoweringError::Unsupported("v2:static-rule-restriction"));
            };
            let filter = if stripped.is_empty() {
                None
            } else {
                Some(lower_object_filter(&stripped, ctx)?)
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::CantCastSpells {
                        players,
                        zone,
                        filter,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantBeCountered => {
            let (filter, controller_only) = match subject {
                None => (None, true),
                Some(
                    v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
                ) => {
                    let ctrl_only = match f.controller {
                        Some(ControllerRelation::You) => true,
                        None => false,
                        Some(_) => {
                            return Err(LoweringError::Unsupported(
                                "v2:temp-uncounterable-controller",
                            ));
                        }
                    };
                    let mut stripped = f.as_ref().clone();
                    stripped.controller = None;
                    (Some(lower_object_filter(&stripped, ctx)?), ctrl_only)
                }
                Some(_) => {
                    return Err(LoweringError::Unsupported("v2:temp-uncounterable-subject"));
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::CantBeCountered {
                        colors: EngineColorMask::EMPTY,
                        filter,
                        controller_only,
                        next_only: false,
                        target_spell: false,
                        spells_only: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CanBeTargetedWithoutHexproof => {
            let Some(subj) = subject else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-rule-restriction-no-subject",
                ));
            };
            let sel = lower_subject_to_permanent_selector(subj, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::IgnoreOpponentsHexproof {
                            selector: Box::new(sel),
                            include_shroud: false,
                        },
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantHaveCountersPutOn => {
            let rule = match subject {
                Some(v2::SubjectRef::Player(p)) => StaticRestriction::PreventCounters {
                    selector: None,
                    players: Some(lower_static_player_relation(*p)?),
                    counter_kind: None,
                    prevent_removal: false,
                    max_counters: None,
                },
                Some(subj) => {
                    let sel = lower_subject_to_permanent_selector(subj, ctx)?;
                    if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
                    }
                    StaticRestriction::PreventCounters {
                        selector: Some(Box::new(sel)),
                        players: None,
                        counter_kind: None,
                        prevent_removal: false,
                        max_counters: None,
                    }
                }
                None => {
                    return Err(LoweringError::Unsupported(
                        "v2:temp-rule-restriction-no-subject",
                    ));
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana }
            if matches!(
                subject,
                Some(v2::SubjectRef::All(_) | v2::SubjectRef::Each(_) | v2::SubjectRef::Group(_))
            ) =>
        {
            let non_mana_only = *except_mana
                || matches!(
                    subject,
                    Some(
                        v2::SubjectRef::All(f)
                            | v2::SubjectRef::Each(f)
                            | v2::SubjectRef::Group(f)
                    ) if f.predicates.contains(&v2::FilterPredicate::NotManaAbility)
                );
            let Some(subj) = subject else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-rule-restriction-no-subject",
                ));
            };
            let sel = lower_subject_to_permanent_selector(subj, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            let restriction = if non_mana_only {
                StaticRestriction::PreventMatchingNonManaActivations(Box::new(sel))
            } else {
                StaticRestriction::PreventMatchingActivations {
                    selector: Box::new(sel),
                    tap_cost_only: false,
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: restriction,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantBecomeUntapped
            if matches!(
                subject,
                Some(v2::SubjectRef::All(_) | v2::SubjectRef::Each(_) | v2::SubjectRef::Group(_))
            ) =>
        {
            let Some(subj) = subject else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-rule-restriction-no-subject",
                ));
            };
            let sel = lower_subject_to_permanent_selector(subj, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::CannotBeUntapped(Box::new(sel)),
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantBeRegenerated { .. } => {
            let Some(subj) = subject else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-rule-restriction-no-subject",
                ));
            };
            let query = lower_subject_to_query(subj, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::CannotBeRegenerated,
                    )]),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CategoryAbilitiesCantBeActivated(
            v2::ActivationAbilityCategory::Loyalty,
        ) if subject.is_none() => {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::PreventLoyaltyActivations,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantHaveSpecificCounters(kind) => {
            let ek = lower_counter_kind(kind)?;
            let rule = match subject {
                Some(v2::SubjectRef::Player(p)) => StaticRestriction::PreventCounters {
                    selector: None,
                    players: Some(lower_static_player_relation(*p)?),
                    counter_kind: Some(ek),
                    prevent_removal: false,
                    max_counters: None,
                },
                Some(subj) => {
                    let sel = lower_subject_to_permanent_selector(subj, ctx)?;
                    if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
                    }
                    StaticRestriction::PreventCounters {
                        selector: Some(Box::new(sel)),
                        players: None,
                        counter_kind: Some(ek),
                        prevent_removal: false,
                        max_counters: None,
                    }
                }
                None => {
                    return Err(LoweringError::Unsupported(
                        "v2:temp-rule-restriction-no-subject",
                    ));
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantBeSacrificed
            if matches!(
                subject,
                Some(v2::SubjectRef::All(_) | v2::SubjectRef::Each(_) | v2::SubjectRef::Group(_))
            ) =>
        {
            let Some(subj) = subject else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-rule-restriction-no-subject",
                ));
            };
            let sel = lower_subject_to_permanent_selector(subj, ctx)?;
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule: StaticRestriction::CannotBeSacrificed(Box::new(sel)),
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantBeCounteredBy(by_flt) => {
            let Ok(spec) = lower_cant_be_targeted_by_spec(by_flt, ctx) else {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            };
            if spec.colors.is_empty()
                || spec.auras_only
                || spec.any_spell
                || !spec.non_colors.is_empty()
                || !spec.opponent_spells_of_colors.is_empty()
            {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            let colors = spec.colors;
            let (filter, controller_only) = match subject {
                None => (None, true),
                Some(
                    v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
                ) => {
                    let ctrl_only = match f.controller {
                        Some(ControllerRelation::You) => true,
                        None => false,
                        Some(_) => {
                            return Err(LoweringError::Unsupported(
                                "v2:temp-uncounterable-controller",
                            ));
                        }
                    };
                    let mut stripped = f.as_ref().clone();
                    stripped.controller = None;
                    (Some(lower_object_filter(&stripped, ctx)?), ctrl_only)
                }
                Some(_) => {
                    return Err(LoweringError::Unsupported("v2:temp-uncounterable-subject"));
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::CantBeCountered {
                        colors,
                        filter,
                        controller_only,
                        next_only: false,
                        target_spell: false,
                        spells_only: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::RuleRestrictionKind::CantBeTargetedBy(flt)
            if matches!(
                subject,
                Some(
                    v2::SubjectRef::All(_)
                        | v2::SubjectRef::Each(_)
                        | v2::SubjectRef::Group(_)
                        | v2::SubjectRef::Compound(_)
                )
            ) =>
        {
            let Some(subj) = subject else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-rule-restriction-no-subject",
                ));
            };
            let (sel, players) = match subj {
                v2::SubjectRef::Compound(parts) => {
                    let mut player_rel = None;
                    let mut perm_sel = None;
                    for part in parts {
                        match part {
                            v2::SubjectRef::Player(v2::PlayerRef::EachPlayer)
                                if player_rel.is_none() =>
                            {
                                player_rel = Some(PlayerRelation::AnyParticipant);
                            }
                            v2::SubjectRef::All(_)
                            | v2::SubjectRef::Each(_)
                            | v2::SubjectRef::Group(_)
                                if perm_sel.is_none() =>
                            {
                                perm_sel = Some(lower_subject_to_permanent_selector(part, ctx)?);
                            }
                            _ => {
                                return Err(LoweringError::Unsupported(
                                    "v2:subject:player-as-object",
                                ));
                            }
                        }
                    }
                    let Some(sel) = perm_sel else {
                        return Err(LoweringError::Unsupported("v2:subject:player-as-object"));
                    };
                    (sel, player_rel)
                }
                _ => (lower_subject_to_permanent_selector(subj, ctx)?, None),
            };
            if !selector_allowed_in_temp_static(&sel, ctx.is_spell_body) {
                return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
            }
            let spec = lower_cant_be_targeted_by_spec(flt, ctx)?;
            let has_basic = spec.auras_only || !spec.colors.is_empty();
            let has_ext = spec.any_spell
                || spec.any_activated_ability
                || !spec.non_colors.is_empty()
                || !spec.opponent_spells_of_colors.is_empty();
            if has_basic && players.is_none() {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::CantBeTargetedBy {
                                selector: Box::new(sel.clone()),
                                auras_only: spec.auras_only,
                                colors: spec.colors,
                                spells_only: false,
                            },
                        }),
                        duration.clone(),
                    ),
                )));
            } else if has_basic && players.is_some() {
                return Err(LoweringError::Unsupported("v2:subject:player-as-object"));
            }
            if has_ext {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::CantBeTargetedByExtended {
                                selector: Box::new(sel),
                                any_spell: spec.any_spell,
                                any_activated_ability: spec.any_activated_ability,
                                players,
                                non_colors: spec.non_colors,
                                opponent_spells_of_colors: spec.opponent_spells_of_colors,
                                other_auras: false,
                                source_filter: None,
                                abilities_from_filter: None,
                                only_targets_subtype: None,
                                cant_be_enchanted: false,
                                cant_be_equipped: false,
                            },
                        }),
                        duration,
                    ),
                )));
            }
            Ok(())
        }
        v2::RuleRestrictionKind::CantBeCopied => {
            Err(LoweringError::Unsupported("v2:temp-rule-cant-be-copied"))
        }
        v2::RuleRestrictionKind::CantCauseSacrificeOrExile { .. } => Err(
            LoweringError::Unsupported("v2:temp-cant-cause-sacrifice-or-exile"),
        ),
        combat_rule => {
            let Some(subj) = subject else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-rule-restriction-no-subject",
                ));
            };
            let query = lower_subject_to_query(subj, acc, ctx)?;
            let parts = lower_combat_rule_to_resolved_parts(combat_rule, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(parts), duration),
            )));
            Ok(())
        }
    }
}

fn lower_combat_rule_to_resolved_parts(
    rule: &v2::RuleRestrictionKind,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Vec<ResolvedPartSpec>> {
    let static_parts = lower_combat_rule_to_static_parts(rule, ctx)?;
    let mut out = Vec::with_capacity(static_parts.len());
    for part in static_parts {
        match part {
            StaticPart::BlockingRestriction(br) => {
                out.push(ResolvedPartSpec::BlockingRestriction(br));
            }
            StaticPart::Abilities(ab) => {
                out.push(ResolvedPartSpec::Abilities(ab));
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:temp-combat-rule-part"));
            }
        }
    }
    Ok(out)
}

fn lower_temp_player_restriction(
    player: v2::PlayerRef,
    restriction: v2::PlayerRestrictionKind,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let players = lower_affected_players(player, acc, ctx)?;
    let rule = match restriction {
        v2::PlayerRestrictionKind::CantCastSpells => TemporaryRuleKind::CantCastSpells {
            players,
            zone: None,
            filter: None,
        },
        v2::PlayerRestrictionKind::CantActivateAbilities { except_mana } => {
            TemporaryRuleKind::CantActivateAbilities {
                players,
                nonmana_only: except_mana,
            }
        }
        v2::PlayerRestrictionKind::CantGainLife => {
            TemporaryRuleKind::PlayerCantGainLife { players }
        }
        v2::PlayerRestrictionKind::NoMaxHandSize if player == v2::PlayerRef::You => {
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::NoMaximumHandSize,
            })
        }
        v2::PlayerRestrictionKind::NoMaxHandSize
            if matches!(player, v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer) =>
        {
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::AllPlayersNoMaximumHandSize,
            })
        }
        v2::PlayerRestrictionKind::CastOnlyAsSorcery
            if matches!(
                player,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
            ) =>
        {
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::OpponentsSorceryOnly,
            })
        }
        v2::PlayerRestrictionKind::CantSearchLibraries => {
            let rel = lower_static_player_relation(player)?;
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::PlayersCantSearchLibraries(rel),
            })
        }
        v2::PlayerRestrictionKind::CantDrawMoreThanOne
            if matches!(
                player,
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent
            ) =>
        {
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::OpponentsAtMostOne,
            })
        }
        v2::PlayerRestrictionKind::CantDrawCards => match player {
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                TemporaryRuleKind::temporary_static(StaticContinuousAbility::DrawRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDrawRule::PlayersCannotDraw,
                })
            }
            v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                TemporaryRuleKind::temporary_static(StaticContinuousAbility::DrawRule {
                    id: ctx.alloc_static_id(),
                    rule: StaticDrawRule::OpponentsCannotDraw,
                })
            }
            _ => return Err(LoweringError::Unsupported("v2:temp-player-restriction")),
        },
        v2::PlayerRestrictionKind::CantCastMoreThanOnePerTurn => match player {
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::OneSpellPerTurn,
                })
            }
            v2::PlayerRef::You => {
                TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                    id: ctx.alloc_static_id(),
                    rule: StaticRestriction::ControllerOneSpellPerTurn,
                })
            }
            _ => return Err(LoweringError::Unsupported("v2:temp-player-restriction")),
        },
        v2::PlayerRestrictionKind::CantLoseGame => {
            TemporaryRuleKind::TemporaryPlayerRestriction {
                players,
                kind: spellwake_engine::program::TempPlayerRestrictionKind::CantLoseGame,
            }
        }
        v2::PlayerRestrictionKind::CantWinGame => {
            TemporaryRuleKind::TemporaryPlayerRestriction {
                players,
                kind: spellwake_engine::program::TempPlayerRestrictionKind::CantWinGame,
            }
        }
        v2::PlayerRestrictionKind::CantLoseLife => {
            TemporaryRuleKind::TemporaryPlayerRestriction {
                players,
                kind: spellwake_engine::program::TempPlayerRestrictionKind::CantLoseLife,
            }
        }
        v2::PlayerRestrictionKind::CantBecomeMonarch => {
            TemporaryRuleKind::TemporaryPlayerRestriction {
                players,
                kind: spellwake_engine::program::TempPlayerRestrictionKind::CantBecomeMonarch,
            }
        }
        v2::PlayerRestrictionKind::DontLoseUnspentMana(colors) if player == v2::PlayerRef::You => {
            let color_set = lower_color_set(colors);
            let mana_types: Vec<spellwake_engine::mana::ManaType> = if color_set.is_empty() {
                vec![
                    spellwake_engine::mana::ManaType::White,
                    spellwake_engine::mana::ManaType::Blue,
                    spellwake_engine::mana::ManaType::Black,
                    spellwake_engine::mana::ManaType::Red,
                    spellwake_engine::mana::ManaType::Green,
                    spellwake_engine::mana::ManaType::Colourless,
                ]
            } else {
                color_set
                    .into_iter()
                    .map(crate::v2_lowering::atoms::color_to_mana_type)
                    .collect()
            };
            for mt in mana_types {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                            id: ctx.alloc_static_id(),
                            rule: StaticModifierRule::retain_single_mana(mt),
                        }),
                        duration.clone(),
                    ),
                )));
            }
            return Ok(());
        }
        v2::PlayerRestrictionKind::ConvertUnspentMana(colors) if player == v2::PlayerRef::You => {
            let color_set = lower_color_set(colors);
            let mt = if color_set.is_empty() {
                spellwake_engine::mana::ManaType::Colourless
            } else if color_set.len() == 1 {
                crate::v2_lowering::atoms::color_to_mana_type(color_set.into_iter().next().unwrap())
            } else {
                return Err(LoweringError::Unsupported("v2:temp-player-restriction"));
            };
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::ConvertUnspentMana(mt),
            })
        }
        v2::PlayerRestrictionKind::CantPlayLands => TemporaryRuleKind::CantPlayLands {
            players,
            filter: None,
        },
        v2::PlayerRestrictionKind::CantActivateLoyaltyAbilities => {
            TemporaryRuleKind::TemporaryPlayerRestriction {
                players,
                kind: spellwake_engine::program::TempPlayerRestrictionKind::CantActivateLoyaltyAbilities,
            }
        }
        v2::PlayerRestrictionKind::CantGetPoisonCounters => {
            let rel = lower_static_player_relation(player)?;
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::PreventCounters {
                    selector: None,
                    players: Some(rel),
                    counter_kind: Some(EngineCounterKind::Poison),
                    prevent_removal: false,
                    max_counters: None,
                },
            })
        }
        v2::PlayerRestrictionKind::LifeTotalCantChange if player == v2::PlayerRef::You => {
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                id: ctx.alloc_static_id(),
                rule: StaticRestriction::ControllerLifeTotalCantChange { damage_only: false },
            })
        }
        v2::PlayerRestrictionKind::PlaysWithHandRevealed => {
            TemporaryRuleKind::TemporaryPlayerRestriction {
                players,
                kind: spellwake_engine::program::TempPlayerRestrictionKind::PlaysWithHandRevealed,
            }
        }
        v2::PlayerRestrictionKind::CantPlayFromHand => {
            TemporaryRuleKind::TemporaryPlayerRestriction {
                players,
                kind: spellwake_engine::program::TempPlayerRestrictionKind::CantPlayFromHand,
            }
        }
        v2::PlayerRestrictionKind::CastOnlyAsSorcery
        | v2::PlayerRestrictionKind::CantDrawMoreThanOne
        | v2::PlayerRestrictionKind::NoMaxHandSize
        | v2::PlayerRestrictionKind::DontLoseUnspentMana(_)
        | v2::PlayerRestrictionKind::ConvertUnspentMana(_)
        | v2::PlayerRestrictionKind::CantCastDuringEarlyTurns { .. }
        | v2::PlayerRestrictionKind::CantPayLifeForCosts { .. }
        | v2::PlayerRestrictionKind::CantCycle
        | v2::PlayerRestrictionKind::CantSpendManaToCastSelf
        | v2::PlayerRestrictionKind::CantVentureMoreThanOncePerTurn
        | v2::PlayerRestrictionKind::OnlyUntapChosenType(_)
        | v2::PlayerRestrictionKind::RevealEachCardDrawn
        | v2::PlayerRestrictionKind::CantActivateNonManaOrLoyalty
        | v2::PlayerRestrictionKind::LifeTotalCantChange
        | v2::PlayerRestrictionKind::CantBlockWithMoreThanOne
        | v2::PlayerRestrictionKind::DrawFromBottom
        | v2::PlayerRestrictionKind::PlayAnyNumberOfLands
        | v2::PlayerRestrictionKind::AttackOnlyChosenDirection { .. } => {
            return Err(LoweringError::Unsupported("v2:temp-player-restriction"));
        }
    };
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::temporary_rule(rule, duration),
    )));
    Ok(())
}

fn lower_temp_zone_cast_permission(
    player: v2::PlayerRef,
    filter: Option<&v2::ObjectFilter>,
    zone: Option<&v2::ZoneRef>,
    mode: &v2::CastPermissionMode,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let rp = lower_resolving_player(player, acc, ctx)?;
    match mode {
        v2::CastPermissionMode::AsThoughFlash { extra_cost: None } if zone.is_none() => {
            let ef = match filter {
                Some(f) => lower_object_filter(f, ctx)?,
                None => ObjectFilter::any(),
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::FilteredFlash {
                        player: rp,
                        filter: ef,
                        next_only: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::CastPermissionMode::PlayFromZone {
            top_only: false,
            lands,
            spells,
        } => {
            if !*lands && !*spells {
                return Err(LoweringError::Unsupported("v2:temp-zone-cast-kind"));
            }
            let Some(zr) = zone else {
                return Err(LoweringError::Unsupported("v2:temp-zone-cast-missing-zone"));
            };
            let src_zone = lower_source_zone_filter(*zr)?;
            let ef = if *lands && !*spells {
                match filter {
                    Some(f) => {
                        if f.any_spell {
                            return Err(LoweringError::Unsupported("v2:temp-zone-cast-kind"));
                        }
                        let mut land_f = f.clone();
                        land_f.all_types = land_f.all_types.union(AstCardTypeMask::LAND);
                        Some(lower_object_filter(&land_f, ctx)?)
                    }
                    None => Some(ObjectFilter::land()),
                }
            } else {
                match filter {
                    Some(f) => Some(lower_object_filter(f, ctx)?),
                    None => None,
                }
            };
            let cast_only = !*lands;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::ZoneCastPermission {
                        player: rp,
                        zone: src_zone,
                        filter: ef,
                        cast_only,
                        free: false,
                        any_color: false,
                        once: false,
                        sorcery_only: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::CastPermissionMode::PlayFromZone {
            top_only: true,
            lands,
            spells,
        } => {
            if (!*lands && !*spells) || player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported("v2:temp-zone-cast-permission"));
            }
            let Some(zr) = zone else {
                return Err(LoweringError::Unsupported("v2:temp-zone-cast-missing-zone"));
            };
            let perm = build_non_self_play_from_zone_permission(
                *zr, filter, None, true, *lands, *spells, false, false, ctx,
            )?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::CastPermission {
                        id: ctx.alloc_static_id(),
                        permission: perm,
                    }),
                    duration,
                ),
            )));
            Ok(())
        }
        v2::CastPermissionMode::CastFromZone => {
            let Some(zr) = zone else {
                return Err(LoweringError::Unsupported("v2:temp-zone-cast-missing-zone"));
            };
            let src_zone = lower_source_zone_filter(*zr)?;
            let ef = match filter {
                Some(f) => Some(lower_object_filter(f, ctx)?),
                None => None,
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::ZoneCastPermission {
                        player: rp,
                        zone: src_zone,
                        filter: ef,
                        cast_only: true,
                        free: false,
                        any_color: false,
                        once: false,
                        sorcery_only: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::CastPermissionMode::OncePerTurn {
            free,
            alt_cost: None,
        } => {
            let Some(zr) = zone else {
                return Err(LoweringError::Unsupported("v2:temp-zone-cast-permission"));
            };
            let src_zone = lower_source_zone_filter(*zr)?;
            let ef = match filter {
                Some(f) => Some(lower_object_filter(f, ctx)?),
                None => None,
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::ZoneCastPermission {
                        player: rp,
                        zone: src_zone,
                        filter: ef,
                        cast_only: true,
                        free: *free,
                        any_color: false,
                        once: true,
                        sorcery_only: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        v2::CastPermissionMode::WithoutPaying => {
            let Some(zr) = zone else {
                return Err(LoweringError::Unsupported("v2:temp-zone-cast-permission"));
            };
            let src_zone = lower_source_zone_filter(*zr)?;
            let ef = match filter {
                Some(f) => Some(lower_object_filter(f, ctx)?),
                None => None,
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::ZoneCastPermission {
                        player: rp,
                        zone: src_zone,
                        filter: ef,
                        cast_only: true,
                        free: true,
                        any_color: false,
                        once: false,
                        sorcery_only: false,
                    },
                    duration,
                ),
            )));
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:temp-zone-cast-permission")),
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_temp_zone_cast_permission_ext(
    player: v2::PlayerRef,
    filter: Option<&v2::ObjectFilter>,
    zones: &[(v2::ZoneRef, bool)],
    mode: &v2::CastPermissionMode,
    spend_as_any_color: bool,
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let [(zr, zone_top_only)] = zones else {
        return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
    };
    let (eff_top, lands, spells, free, once) = match mode {
        v2::CastPermissionMode::PlayFromZone {
            top_only,
            lands,
            spells,
        } => (*zone_top_only || *top_only, *lands, *spells, false, false),
        v2::CastPermissionMode::CastFromZone => (*zone_top_only, false, true, false, false),
        v2::CastPermissionMode::OncePerTurn {
            free,
            alt_cost: None,
        } => (*zone_top_only, false, true, *free, true),
        v2::CastPermissionMode::WithoutPaying => (*zone_top_only, false, true, true, false),
        _ => return Err(LoweringError::Unsupported("v2:temp-static-unsupported")),
    };
    if !lands && !spells {
        return Err(LoweringError::Unsupported("v2:temp-zone-cast-kind"));
    }
    if eff_top {
        if player != v2::PlayerRef::You || free || once || (spend_as_any_color && !spells) {
            return Err(LoweringError::Unsupported("v2:temp-static-unsupported"));
        }
        let perm = build_non_self_play_from_zone_permission(
            *zr, filter, None, true, lands, spells, false, false, ctx,
        )?;
        let spend_rule = if spend_as_any_color {
            Some(build_zone_spend_any_color_modifier(*zr, true, filter, ctx)?)
        } else {
            None
        };
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::temporary_static(StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission: perm,
                }),
                duration.clone(),
            ),
        )));
        if let Some(rule) = spend_rule {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                        id: ctx.alloc_static_id(),
                        rule,
                    }),
                    duration,
                ),
            )));
        }
        return Ok(());
    }
    let rp = lower_resolving_player(player, acc, ctx)?;
    let src_zone = lower_source_zone_filter(*zr)?;
    let ef = if lands && !spells {
        match filter {
            Some(f) => {
                if f.any_spell {
                    return Err(LoweringError::Unsupported("v2:temp-zone-cast-kind"));
                }
                let mut land_f = f.clone();
                land_f.all_types = land_f.all_types.union(AstCardTypeMask::LAND);
                Some(lower_object_filter(&land_f, ctx)?)
            }
            None => Some(ObjectFilter::land()),
        }
    } else {
        match filter {
            Some(f) => Some(lower_object_filter(f, ctx)?),
            None => None,
        }
    };
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::temporary_rule(
            TemporaryRuleKind::ZoneCastPermission {
                player: rp,
                zone: src_zone,
                filter: ef,
                cast_only: !lands,
                free,
                any_color: spend_as_any_color,
                once,
                sorcery_only: false,
            },
            duration,
        ),
    )));
    Ok(())
}

// Mirrors the orthogonal fields of `v2::StaticAbility::ActivationCostModifier`.
#[allow(clippy::too_many_arguments)]
fn lower_activation_cost_modifier_into_program(
    scope: &v2::ActivationCostScope,
    activator: Option<v2::PlayerRef>,
    delta: &v2::ManaCost,
    less: bool,
    scale: Option<&v2::ValueExpr>,
    min_mana: Option<u8>,
    condition: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let delta_u8 = lower_pure_generic_mana_u8(delta, "v2:static-activation-cost-mana")?;
    let scale_expr = match scale {
        Some(e) => {
            let ve = lower_value_expr(e, ctx)?;
            if !ve.is_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:static-activation-cost-scale-nonworld",
                ));
            }
            Some(Box::new(ve))
        }
        None => None,
    };
    let mut controller = match activator {
        None => PlayerRelation::AnyParticipant,
        Some(p) => lower_static_player_relation(p)?,
    };

    let mut rule_except_mana = true;
    let engine_scope = match scope {
        v2::ActivationCostScope::ThisAbility | v2::ActivationCostScope::SelfEquip { .. } => {
            let target_filter = match scope {
                v2::ActivationCostScope::SelfEquip { target_filter } => target_filter.as_ref(),
                _ => None,
            };
            let (effective_target_filter, remaining_cond) = match (target_filter, condition) {
                (Some(tf), c) => (Some(tf), c),
                (
                    None,
                    Some(v2::ConditionExpr::TargetsFilter {
                        subject: tgt_subj,
                        filter,
                    }),
                ) if matches!(
                    tgt_subj.as_ref(),
                    v2::SubjectRef::SelfObject
                        | v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatSource
                                | v2::AnaphoraRef::ThatSpell
                        )
                ) =>
                {
                    (Some(filter), None)
                }
                (None, c) => (None, c),
            };
            let equip_ids: Vec<ActivatedAbilityId> = program
                .activated
                .iter()
                .filter(|ab| {
                    matches!(
                        ab.body.instructions.as_slice(),
                        [Instruction::MutateObject(spec)]
                            if matches!(
                                spec.op,
                                ObjectMutation::Attach(AttachOp::ToObject {
                                    ability: Some(AttachAbility::Equip),
                                    ..
                                })
                            )
                    )
                })
                .map(|ab| ab.id)
                .collect();
            if equip_ids.is_empty() {
                if matches!(scope, v2::ActivationCostScope::SelfEquip { .. })
                    && effective_target_filter.is_none()
                    && delta_u8 > 0
                {
                    let cond = lower_opt_static_cond(remaining_cond, ctx)?;
                    let rule = StaticModifierRule::ActivatedAbilityCost {
                        scope: ActivatedCostScope::SelfEquip,
                        controller,
                        delta: delta_u8,
                        less,
                        minimum_total_mana: min_mana.unwrap_or(0),
                        except_mana: true,
                        scale: scale_expr,
                        first_each_turn: false,
                        zero_cost: false,
                    };
                    return push_static_ability(
                        program,
                        StaticContinuousAbility::Modifier {
                            id: ctx.alloc_static_id(),
                            rule,
                        },
                        cond,
                    );
                }
                return Err(LoweringError::Unsupported(
                    "v2:static-activation-cost-self-ability",
                ));
            }
            if !less || min_mana.is_some() || activator.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-activation-cost-self-ability",
                ));
            }
            if let Some(tf) = effective_target_filter {
                if scale_expr.is_some() || remaining_cond.is_some() || delta_u8 == 0 {
                    return Err(LoweringError::Unsupported(
                        "v2:static-activation-cost-self-ability",
                    ));
                }
                let ef = lower_object_filter(tf, ctx)?;
                for &id in &equip_ids {
                    if program
                        .activation_tables
                        .target_cost_reductions
                        .contains_key(&id)
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:static-activation-cost-self-ability",
                        ));
                    }
                }
                for id in equip_ids {
                    program
                        .activation_tables
                        .target_cost_reductions
                        .insert(id, (ef, delta_u8));
                }
                return Ok(());
            }
            let base_reduction = match scale_expr {
                None => {
                    if delta_u8 == 0 {
                        return Err(LoweringError::Unsupported(
                            "v2:static-activation-cost-self-ability",
                        ));
                    }
                    EngineValueExpr::Literal(RulesInteger::from(i64::from(delta_u8)))
                }
                Some(ve) => {
                    if delta_u8 == 0 {
                        return Err(LoweringError::Unsupported(
                            "v2:static-activation-cost-self-ability",
                        ));
                    }
                    if delta_u8 > 1 {
                        EngineValueExpr::Scale {
                            expr: ve,
                            factor: RulesInteger::from(i64::from(delta_u8)),
                        }
                    } else {
                        *ve
                    }
                }
            };
            let reduction_expr = match remaining_cond {
                None => base_reduction,
                Some(cond) => {
                    let rc = lower_resolution_condition(cond, ctx)?;
                    if !rc.left.is_world_evaluable() || !rc.right.is_world_evaluable() {
                        return Err(LoweringError::Unsupported(
                            "v2:static-activation-cost-self-ability",
                        ));
                    }
                    EngineValueExpr::Conditional {
                        left: Box::new(rc.left),
                        comparison: rc.comparison,
                        right: Box::new(rc.right),
                        then_value: Box::new(base_reduction),
                        else_value: Box::new(EngineValueExpr::Literal(RulesInteger::from(0))),
                    }
                }
            };
            for id in equip_ids {
                let merged = match program.activation_tables.cost_reductions.remove(&id) {
                    Some(prev) => {
                        EngineValueExpr::Add(Box::new(prev), Box::new(reduction_expr.clone()))
                    }
                    None => reduction_expr.clone(),
                };
                program.activation_tables.cost_reductions.insert(id, merged);
            }
            return Ok(());
        }
        v2::ActivationCostScope::Any { except_mana } => {
            rule_except_mana = *except_mana;
            ActivatedCostScope::Any
        }
        v2::ActivationCostScope::OfObjects {
            filter,
            except_mana,
        } => {
            rule_except_mana = *except_mana;
            if let [z] = filter.zones.as_slice()
                && z.zone == v2::ZoneKind::Graveyard
                && matches!(z.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
            {
                let mut stripped = filter.as_ref().clone();
                stripped.zones.clear();
                let ef = lower_object_filter(&stripped, ctx)?;
                ActivatedCostScope::GraveyardCardFilter(Box::new(ef))
            } else if filter.zones.is_empty() {
                let target_positions: Vec<usize> = filter
                    .predicates
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| {
                        matches!(p, v2::FilterPredicate::TargetsSubject(_)).then_some(i)
                    })
                    .collect();
                if let [idx] = target_positions.as_slice()
                    && let v2::FilterPredicate::TargetsSubject(tgt_subj) = &filter.predicates[*idx]
                {
                    let mut stripped = filter.as_ref().clone();
                    stripped.predicates.remove(*idx);
                    let src_ef = lower_object_filter(&stripped, ctx)?;
                    let tgt_ef = match tgt_subj.as_ref() {
                        v2::SubjectRef::SelfObject => ObjectFilter::self_object(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::EnchantedCreature
                            | v2::AnaphoraRef::EquippedCreature
                            | v2::AnaphoraRef::EnchantedPermanent,
                        ) => ObjectFilter::Clause(ObjectClause::any().attached_to_self()),
                        v2::SubjectRef::Group(tf)
                        | v2::SubjectRef::All(tf)
                        | v2::SubjectRef::Each(tf)
                            if tf.zones.is_empty() =>
                        {
                            lower_object_filter(tf, ctx)?
                        }
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:targets-subject",
                            ));
                        }
                    };
                    ActivatedCostScope::PermanentAndTargeting {
                        source: Box::new(src_ef),
                        target: Box::new(tgt_ef),
                    }
                } else {
                    let ef = lower_object_filter(filter, ctx)?;
                    ActivatedCostScope::PermanentFilter(Box::new(ef))
                }
            } else {
                return Err(LoweringError::Unsupported("v2:static-activation-cost-zone"));
            }
        }
        v2::ActivationCostScope::Category {
            kind,
            source_filter,
        } => {
            let mut category_perm_source: Option<Box<ObjectFilter>> = None;
            if let Some(src) = source_filter {
                // Only fold controller-only planeswalker filter on Loyalty (e.g. Eidolon of Obstruction).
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
                    controller: src_controller,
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
                    any_spell,
                    is_ability,
                } = src.as_ref();
                let types_union = all_types.union(*any_types);
                let no_extra_fields = forbidden_types.is_empty()
                    && required_supertypes.is_empty()
                    && forbidden_supertypes.is_empty()
                    && forbidden_subtypes.is_empty()
                    && any_colors.is_empty()
                    && forbidden_colors.is_empty()
                    && color_arity.is_none()
                    && zones.is_empty()
                    && combat.is_none()
                    && tapped.is_none()
                    && token.is_none()
                    && required_keywords.is_empty()
                    && forbidden_keywords.is_empty()
                    && stat_bounds.is_empty()
                    && flags.is_empty()
                    && predicates.is_empty()
                    && !*any_spell
                    && !*is_ability;
                let is_planeswalker_ctrl_only = *kind == v2::ActivationAbilityCategory::Loyalty
                    && types_union == AstCardTypeMask::PLANESWALKER
                    && subtypes.is_empty()
                    && !*any_permanent
                    && !*any_card;
                let is_equipment_ctrl_only = *kind == v2::ActivationAbilityCategory::Equip
                    && (types_union.is_empty() || types_union == AstCardTypeMask::ARTIFACT)
                    && (subtypes.is_empty()
                        || (subtypes.len() == 1 && subtypes[0].eq_ignore_ascii_case("equipment")))
                    && !*any_card;
                let is_bare_perm_ctrl_only = matches!(
                    kind,
                    v2::ActivationAbilityCategory::Equip
                        | v2::ActivationAbilityCategory::Boast
                        | v2::ActivationAbilityCategory::Loyalty
                        | v2::ActivationAbilityCategory::Exhaust
                        | v2::ActivationAbilityCategory::PowerUp
                ) && types_union.is_empty()
                    && subtypes.is_empty()
                    && !*any_card;
                let is_bare_card_owner_only = matches!(
                    kind,
                    v2::ActivationAbilityCategory::Cycling
                        | v2::ActivationAbilityCategory::Ninjutsu
                        | v2::ActivationAbilityCategory::Unearth
                        | v2::ActivationAbilityCategory::Encore
                ) && types_union.is_empty()
                    && subtypes.is_empty()
                    && !*any_permanent;
                let effective_rel = match (src_controller, owner) {
                    (Some(c), None)
                        if is_planeswalker_ctrl_only
                            || is_equipment_ctrl_only
                            || is_bare_perm_ctrl_only =>
                    {
                        Some(*c)
                    }
                    (None, Some(o)) if is_bare_card_owner_only => Some(*o),
                    (Some(c), None) if is_bare_card_owner_only => Some(*c),
                    _ => None,
                };
                if no_extra_fields
                    && activator.is_none()
                    && let Some(rel) = effective_rel
                {
                    controller = match rel {
                        ControllerRelation::You | ControllerRelation::OwnerYou => {
                            PlayerRelation::Controller
                        }
                        ControllerRelation::Opponent
                        | ControllerRelation::Opponents
                        | ControllerRelation::OwnerOpponent => PlayerRelation::Opponent,
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:static-activation-cost-category-source",
                            ));
                        }
                    };
                } else if src.zones.is_empty()
                    && matches!(
                        kind,
                        v2::ActivationAbilityCategory::Equip
                            | v2::ActivationAbilityCategory::Boast
                            | v2::ActivationAbilityCategory::Loyalty
                            | v2::ActivationAbilityCategory::Exhaust
                            | v2::ActivationAbilityCategory::PowerUp
                    )
                {
                    let ef = lower_object_filter(src, ctx)?;
                    category_perm_source = Some(Box::new(ef));
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:static-activation-cost-category-source",
                    ));
                }
            }
            let base_cat = match kind {
                v2::ActivationAbilityCategory::Equip => ActivatedCostScope::Equip,
                v2::ActivationAbilityCategory::Boast => ActivatedCostScope::Boast,
                v2::ActivationAbilityCategory::Cycling => ActivatedCostScope::Cycling,
                v2::ActivationAbilityCategory::Ninjutsu => ActivatedCostScope::Ninjutsu,
                v2::ActivationAbilityCategory::Unearth => ActivatedCostScope::Unearth,
                v2::ActivationAbilityCategory::Encore => ActivatedCostScope::Encore,
                v2::ActivationAbilityCategory::Loyalty => ActivatedCostScope::Loyalty,
                v2::ActivationAbilityCategory::Exhaust => ActivatedCostScope::Exhaust,
                v2::ActivationAbilityCategory::PowerUp => ActivatedCostScope::PowerUp,
                v2::ActivationAbilityCategory::Outlast
                | v2::ActivationAbilityCategory::Eternalize
                | v2::ActivationAbilityCategory::Embalm
                | v2::ActivationAbilityCategory::Plot
                | v2::ActivationAbilityCategory::Warp
                | v2::ActivationAbilityCategory::Bestow => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-activation-cost-category",
                    ));
                }
            };
            match category_perm_source {
                Some(source) => ActivatedCostScope::CategoryOnPermanent {
                    category: Box::new(base_cat),
                    source,
                },
                None => base_cat,
            }
        }
        v2::ActivationCostScope::Targeting {
            equip_only,
            source_filter,
            target_filter,
        } => {
            let tgt_ef = if is_bare_named_self_filter(target_filter) {
                ObjectFilter::self_object()
            } else {
                lower_object_filter(target_filter, ctx)?
            };
            match (equip_only, source_filter) {
                (true, None) => ActivatedCostScope::EquipTargeting(Box::new(tgt_ef)),
                (false, None) => ActivatedCostScope::Targeting(Box::new(tgt_ef)),
                (false, Some(src)) if src.zones.is_empty() => {
                    let src_ef = lower_object_filter(src, ctx)?;
                    ActivatedCostScope::PermanentAndTargeting {
                        source: Box::new(src_ef),
                        target: Box::new(tgt_ef),
                    }
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-activation-cost-targeting-source",
                    ));
                }
            }
        }
    };

    let (first_each_turn, remaining_cond) = match condition {
        Some(v2::ConditionExpr::Flag(v2::ConditionFlag::FirstTimeEachTurn)) => (true, None),
        Some(v2::ConditionExpr::And(a, b))
            if matches!(
                a.as_ref(),
                v2::ConditionExpr::Flag(v2::ConditionFlag::FirstTimeEachTurn)
            ) =>
        {
            (true, Some(b.as_ref()))
        }
        Some(v2::ConditionExpr::And(a, b))
            if matches!(
                b.as_ref(),
                v2::ConditionExpr::Flag(v2::ConditionFlag::FirstTimeEachTurn)
            ) =>
        {
            (true, Some(a.as_ref()))
        }
        other => (false, other),
    };
    let cond = lower_opt_static_cond(remaining_cond, ctx)?;
    push_static_ability(
        program,
        StaticContinuousAbility::Modifier {
            id: ctx.alloc_static_id(),
            rule: StaticModifierRule::ActivatedAbilityCost {
                scope: engine_scope,
                controller,
                delta: delta_u8,
                less,
                scale: scale_expr,
                minimum_total_mana: min_mana.unwrap_or(0),
                except_mana: rule_except_mana,
                first_each_turn,
                zero_cost: false,
            },
        },
        cond,
    )
}

fn lower_opt_subject_to_permanent_selector(
    subject: Option<&v2::SubjectRef>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PermanentSelector> {
    match subject {
        None => Ok(PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..PermanentSelector::default()
        }),
        Some(subj) => lower_subject_to_permanent_selector(subj, ctx),
    }
}

fn is_plain_targeting_source_fields(flt: &v2::ObjectFilter) -> bool {
    flt.all_types.is_empty()
        && flt.any_types.is_empty()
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
        && !flt.any_permanent
        && !flt.any_card
}

fn is_spells_or_abilities_with_controller(
    flt: &v2::ObjectFilter,
    expected_ctrl: Option<ControllerRelation>,
) -> bool {
    let ctrl_matches = |c: Option<ControllerRelation>| match expected_ctrl {
        None => c.is_none(),
        Some(ControllerRelation::Opponent | ControllerRelation::Opponents) => {
            matches!(
                c,
                Some(ControllerRelation::Opponent | ControllerRelation::Opponents)
            )
        }
        other => c == other,
    };
    if is_plain_targeting_source_fields(flt)
        && flt.predicates.is_empty()
        && flt.any_spell
        && flt.is_ability
        && ctrl_matches(flt.controller)
    {
        return true;
    }
    if is_plain_targeting_source_fields(flt)
        && !flt.any_spell
        && !flt.is_ability
        && flt.controller.is_none()
        && let [v2::FilterPredicate::AnyOf(branches)] = flt.predicates.as_slice()
        && branches.len() == 2
    {
        let mut saw_spell = false;
        let mut saw_ability = false;
        for b in branches {
            if !is_plain_targeting_source_fields(b)
                || !b.predicates.is_empty()
                || !ctrl_matches(b.controller)
            {
                return false;
            }
            if b.any_spell && !b.is_ability {
                saw_spell = true;
            } else if b.is_ability && !b.any_spell {
                saw_ability = true;
            } else {
                return false;
            }
        }
        return saw_spell && saw_ability;
    }
    false
}

fn is_any_spells_or_abilities_filter(flt: &v2::ObjectFilter) -> bool {
    is_spells_or_abilities_with_controller(flt, None)
}

fn is_opponent_spells_or_abilities_filter(flt: &v2::ObjectFilter) -> bool {
    is_spells_or_abilities_with_controller(flt, Some(ControllerRelation::Opponents))
}

fn is_opponent_abilities_only_filter(flt: &v2::ObjectFilter) -> bool {
    is_plain_targeting_source_fields(flt)
        && flt.predicates.is_empty()
        && flt.is_ability
        && !flt.any_spell
        && matches!(
            flt.controller,
            Some(ControllerRelation::Opponent | ControllerRelation::Opponents)
        )
}

fn try_lower_per_recipient_pt_scale(
    scale: Option<&v2::ValueExpr>,
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<spellwake_engine::characteristics::RecipientMetric>> {
    match scale {
        Some(v2::ValueExpr::KeywordNumericValue {
            subject: kw_subj,
            keyword: v2::KeywordKind::Bushido,
        }) if is_own_color_count_subject(kw_subj, subject) => Ok(Some(
            spellwake_engine::characteristics::RecipientMetric::BushidoTotal,
        )),
        Some(v2::ValueExpr::Count(flt)) => {
            let mut stripped = flt.as_ref().clone();
            let mut matched_attached_it = false;
            stripped.predicates.retain(|p| {
                if !matched_attached_it
                    && let v2::FilterPredicate::AttachedTo(inner) = p
                    && is_own_color_count_subject(inner, subject)
                {
                    matched_attached_it = true;
                    return false;
                }
                true
            });
            if !matched_attached_it {
                return Ok(None);
            }
            let ef = lower_object_filter(&stripped, ctx)?;
            Ok(Some(
                spellwake_engine::characteristics::RecipientMetric::AttachedMatching(Box::new(ef)),
            ))
        }
        _ => Ok(None),
    }
}

fn is_own_color_count_subject(
    color_subj: &v2::SubjectRef,
    affected_subject: &v2::SubjectRef,
) -> bool {
    if matches!(
        color_subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent
        )
    ) {
        return true;
    }
    if matches!(color_subj, v2::SubjectRef::SelfObject)
        && matches!(affected_subject, v2::SubjectRef::SelfObject)
    {
        return true;
    }
    color_subj == affected_subject
        && matches!(
            affected_subject,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EquippedCreature
                    | v2::AnaphoraRef::EnchantedPermanent
            )
        )
}

fn is_plain_color_source_filter(src: &v2::ObjectFilter, expected_colors: AstColorMask) -> bool {
    src.any_permanent
        && !src.any_card
        && !src.any_spell
        && !src.is_ability
        && src.any_colors == expected_colors
        && src.all_types.is_empty()
        && src.any_types.is_empty()
        && src.forbidden_types.is_empty()
        && src.required_supertypes.is_empty()
        && src.forbidden_supertypes.is_empty()
        && src.subtypes.is_empty()
        && src.forbidden_subtypes.is_empty()
        && src.forbidden_colors.is_empty()
        && src.color_arity.is_none()
        && src.controller.is_none()
        && src.owner.is_none()
        && src.zones.is_empty()
        && src.combat.is_none()
        && src.tapped.is_none()
        && src.token.is_none()
        && src.required_keywords.is_empty()
        && src.forbidden_keywords.is_empty()
        && src.stat_bounds.is_empty()
        && src.flags.is_empty()
        && src.predicates.is_empty()
}

fn is_all_graveyard_cards_subject(subject: Option<&v2::SubjectRef>) -> bool {
    let Some(v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)) = subject
    else {
        return false;
    };
    matches!(
        f.zones.as_slice(),
        [v2::ZoneRef {
            zone: v2::ZoneKind::Graveyard,
            owner: v2::ZoneOwner::Any
                | v2::ZoneOwner::All
                | v2::ZoneOwner::EachPlayer
                | v2::ZoneOwner::Default,
            ..
        }]
    ) && f.all_types.is_empty()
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

fn is_your_planeswalkers_filter(f: &v2::ObjectFilter) -> bool {
    f.controller == Some(ControllerRelation::You)
        && f.all_types.union(f.any_types) == AstCardTypeMask::PLANESWALKER
        && f.forbidden_types.is_empty()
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

fn is_you_and_your_planeswalkers(parts: &[v2::SubjectRef]) -> bool {
    if parts.len() != 2 {
        return false;
    }
    matches!(
        (&parts[0], &parts[1]),
        (
            v2::SubjectRef::Player(v2::PlayerRef::You),
            v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
        ) | (
            v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
            v2::SubjectRef::Player(v2::PlayerRef::You)
        ) if is_your_planeswalkers_filter(f)
    )
}

fn is_its_owner_and_their_planeswalkers(parts: &[v2::SubjectRef]) -> bool {
    if parts.len() != 2 {
        return false;
    }
    let is_owner_pws = |f: &v2::ObjectFilter| {
        ((f.any_types == AstCardTypeMask::PLANESWALKER && f.all_types.is_empty())
            || (f.all_types == AstCardTypeMask::PLANESWALKER && f.any_types.is_empty()))
            && f.forbidden_types.is_empty()
            && f.subtypes.is_empty()
            && f.forbidden_subtypes.is_empty()
            && (matches!(
                f.controller,
                Some(
                    ControllerRelation::ThatPlayer
                        | ControllerRelation::OwnerThatPlayer
                        | ControllerRelation::ItsController
                )
            ) || f.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::ControlledByPlayerRef(v2::PlayerRef::ItsOwner)
                )
            }))
    };
    matches!(
        (&parts[0], &parts[1]),
        (
            v2::SubjectRef::Player(v2::PlayerRef::ItsOwner),
            v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)
        ) | (
            v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f),
            v2::SubjectRef::Player(v2::PlayerRef::ItsOwner)
        ) if is_owner_pws(f)
    )
}

fn enable_any_color_on_exile_cast_permission(ab: &mut StaticContinuousAbility) -> bool {
    match ab {
        StaticContinuousAbility::CastPermission {
            permission:
                CastPermissionRule::ExileMatching { any_color, .. }
                | CastPermissionRule::ExileMatchingExt { any_color, .. },
            ..
        } => {
            *any_color = true;
            true
        }
        _ => false,
    }
}

fn subst_var_x_in_cond(
    cond: &v2::ConditionExpr,
    replacement: &v2::ValueExpr,
) -> (v2::ConditionExpr, bool) {
    match cond {
        v2::ConditionExpr::Compare { lhs, op, rhs } => {
            let (nl, cl) = subst_var_x_in_value(lhs, replacement);
            let (nr, cr) = subst_var_x_in_value(rhs, replacement);
            (
                v2::ConditionExpr::Compare {
                    lhs: Box::new(nl),
                    op: *op,
                    rhs: Box::new(nr),
                },
                cl || cr,
            )
        }
        v2::ConditionExpr::And(a, b) => {
            let (na, ca) = subst_var_x_in_cond(a, replacement);
            let (nb, cb) = subst_var_x_in_cond(b, replacement);
            (v2::ConditionExpr::And(Box::new(na), Box::new(nb)), ca || cb)
        }
        v2::ConditionExpr::Or(a, b) => {
            let (na, ca) = subst_var_x_in_cond(a, replacement);
            let (nb, cb) = subst_var_x_in_cond(b, replacement);
            (v2::ConditionExpr::Or(Box::new(na), Box::new(nb)), ca || cb)
        }
        v2::ConditionExpr::Not(inner) => {
            let (ni, ci) = subst_var_x_in_cond(inner, replacement);
            (v2::ConditionExpr::Not(Box::new(ni)), ci)
        }
        other => (other.clone(), false),
    }
}

fn extract_hexproof_qualities_from_branch(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> Option<Vec<KeywordAbility>> {
    let mut effective_colors = flt.any_colors;
    let matching_color_source_pred = match flt.predicates.as_slice() {
        [] => false,
        [v2::FilterPredicate::FromSource(src)]
            if flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.subtypes.is_empty()
                && flt.color_arity.is_none()
                && !flt.any_permanent
                && !flt.any_card
                && !src.any_colors.is_empty()
                && (flt.any_colors.is_empty() || flt.any_colors == src.any_colors)
                && is_plain_color_source_filter(src, src.any_colors) =>
        {
            effective_colors = src.any_colors;
            true
        }
        _ => return None,
    };
    if !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
        || !flt.forbidden_colors.is_empty()
        || flt.owner.is_some()
        || !flt.zones.is_empty()
        || flt.combat.is_some()
        || flt.tapped.is_some()
        || flt.token.is_some()
        || !flt.required_keywords.is_empty()
        || !flt.forbidden_keywords.is_empty()
        || !flt.stat_bounds.is_empty()
        || !flt.flags.is_empty()
        || (!matching_color_source_pred && !flt.predicates.is_empty())
    {
        return None;
    }
    let has_colors = !effective_colors.is_empty();
    let has_arity = flt.color_arity.is_some();
    let has_types = !flt.all_types.is_empty() || !flt.any_types.is_empty();
    let has_subs = !flt.subtypes.is_empty();
    if u8::from(has_colors) + u8::from(has_arity) + u8::from(has_types) + u8::from(has_subs) != 1 {
        return None;
    }
    if has_colors {
        let kws: Vec<KeywordAbility> = lower_color_set(effective_colors)
            .into_iter()
            .map(|c| KeywordAbility::HexproofFrom(HexproofQuality::Color(c)))
            .collect();
        return (!kws.is_empty()).then_some(kws);
    }
    if let Some(arity) = flt.color_arity {
        return match arity {
            ColorArity::Monocolored => Some(vec![KeywordAbility::HexproofFrom(
                HexproofQuality::Monocolored,
            )]),
            ColorArity::Multicolored => Some(vec![KeywordAbility::HexproofFrom(
                HexproofQuality::Multicolored,
            )]),
            ColorArity::Colorless | ColorArity::Colored => None,
        };
    }
    if has_types {
        if !flt.all_types.is_empty()
            && (flt.all_types.0.count_ones() > 1 || !flt.any_types.is_empty())
        {
            return None;
        }
        let kws: Vec<KeywordAbility> = lower_card_type_set(flt.all_types.union(flt.any_types))
            .into_iter()
            .map(|ct| KeywordAbility::HexproofFrom(HexproofQuality::CardType(ct)))
            .collect();
        return (!kws.is_empty()).then_some(kws);
    }
    if has_subs {
        if flt.subtypes.len() > 1 && !flt.subtypes_match_any {
            return None;
        }
        let mut kws = Vec::with_capacity(flt.subtypes.len());
        for raw in &flt.subtypes {
            let ct = ctx.lookup_creature_type(raw)?;
            kws.push(KeywordAbility::HexproofFrom(HexproofQuality::Subtype(ct)));
        }
        return (!kws.is_empty()).then_some(kws);
    }
    None
}

fn lower_opponent_hexproof_from_filter(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> Option<Vec<KeywordAbility>> {
    let is_opp = |c: Option<ControllerRelation>| {
        matches!(
            c,
            Some(ControllerRelation::Opponent | ControllerRelation::Opponents)
        )
    };
    if flt.any_spell && flt.is_ability && is_opp(flt.controller) {
        return extract_hexproof_qualities_from_branch(flt, ctx);
    }
    if let [v2::FilterPredicate::AnyOf(branches)] = flt.predicates.as_slice()
        && branches.len() == 2
        && is_plain_targeting_source_fields(flt)
        && !flt.any_spell
        && !flt.is_ability
    {
        let outer_opp = is_opp(flt.controller);
        let b0 = &branches[0];
        let b1 = &branches[1];
        let opp_ok = (outer_opp && b0.controller.is_none() && b1.controller.is_none())
            || (flt.controller.is_none() && is_opp(b0.controller) && is_opp(b1.controller));
        if opp_ok
            && ((b0.any_spell && !b0.is_ability && b1.is_ability && !b1.any_spell)
                || (b1.any_spell && !b1.is_ability && b0.is_ability && !b0.any_spell))
        {
            let k0 = extract_hexproof_qualities_from_branch(b0, ctx)?;
            let k1 = extract_hexproof_qualities_from_branch(b1, ctx)?;
            if k0 == k1 {
                return Some(k0);
            }
        }
    }
    None
}

fn extract_plain_colored_spell_or_ability_branch(
    flt: &v2::ObjectFilter,
) -> Option<(bool, bool, AstColorMask)> {
    if !flt.subtypes.is_empty()
        || !flt.all_types.is_empty()
        || !flt.any_types.is_empty()
        || !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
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
    {
        return None;
    }
    let colors = match flt.predicates.as_slice() {
        [] if !flt.any_colors.is_empty() => flt.any_colors,
        [v2::FilterPredicate::FromSource(src)]
            if flt.is_ability
                && !src.any_colors.is_empty()
                && (flt.any_colors.is_empty() || flt.any_colors == src.any_colors)
                && is_plain_color_source_filter(src, src.any_colors) =>
        {
            src.any_colors
        }
        _ => return None,
    };
    Some((flt.any_spell, flt.is_ability, colors))
}

fn single_color_mask_to_mana_type(
    colors: spellwake_oracle_compiler::ast::ColorMask,
) -> Option<spellwake_engine::mana::ManaType> {
    let mask = lower_color_mask(colors);
    let mut found = None;
    for (c, mt) in [
        (Color::White, spellwake_engine::mana::ManaType::White),
        (Color::Blue, spellwake_engine::mana::ManaType::Blue),
        (Color::Black, spellwake_engine::mana::ManaType::Black),
        (Color::Red, spellwake_engine::mana::ManaType::Red),
        (Color::Green, spellwake_engine::mana::ManaType::Green),
    ] {
        if mask.contains(c) {
            if found.is_some() {
                return None;
            }
            found = Some(mt);
        }
    }
    found
}

#[derive(Default)]
struct CantBeTargetedBySpec {
    auras_only: bool,
    colors: EngineColorMask,
    any_spell: bool,
    any_activated_ability: bool,
    non_colors: EngineColorMask,
    opponent_spells_of_colors: EngineColorMask,
    source_filter: Option<Box<spellwake_engine::program::ObjectFilter>>,
    abilities_from_filter: Option<Box<spellwake_engine::program::ObjectFilter>>,
    only_targets_subtype: Option<spellwake_contracts::creature_types::CreatureTypeId>,
}

fn extract_only_targets_subtype_branch(
    flt: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> Option<(
    bool,
    bool,
    spellwake_contracts::creature_types::CreatureTypeId,
)> {
    if !(flt.any_spell || flt.is_ability) {
        return None;
    }
    if flt.flags != v2::FilterFlags::SINGLE_TARGET {
        return None;
    }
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
        || flt.any_permanent
        || flt.any_card
    {
        return None;
    }
    let [v2::FilterPredicate::TargetsSubject(subj)] = flt.predicates.as_slice() else {
        return None;
    };
    let (v2::SubjectRef::Group(tgt) | v2::SubjectRef::All(tgt) | v2::SubjectRef::Each(tgt)) =
        subj.as_ref()
    else {
        return None;
    };
    let sub = extract_single_creature_subtype_filter(tgt, false, ctx)?;
    if tgt.controller.is_some() {
        return None;
    }
    Some((flt.any_spell, flt.is_ability, sub))
}

fn is_plain_noncolor_source_filter(src: &v2::ObjectFilter, expected_forb: AstColorMask) -> bool {
    src.any_permanent
        && !src.any_card
        && !src.any_spell
        && !src.is_ability
        && src.any_colors.is_empty()
        && src.forbidden_colors == expected_forb
        && src.all_types.is_empty()
        && src.any_types.is_empty()
        && src.forbidden_types.is_empty()
        && src.required_supertypes.is_empty()
        && src.forbidden_supertypes.is_empty()
        && src.subtypes.is_empty()
        && src.forbidden_subtypes.is_empty()
        && src.color_arity.is_none()
        && src.controller.is_none()
        && src.owner.is_none()
        && src.zones.is_empty()
        && src.combat.is_none()
        && src.tapped.is_none()
        && src.token.is_none()
        && src.required_keywords.is_empty()
        && src.forbidden_keywords.is_empty()
        && src.stat_bounds.is_empty()
        && src.flags.is_empty()
        && src.predicates.is_empty()
}

fn extract_plain_noncolored_spell_or_ability_branch(
    flt: &v2::ObjectFilter,
) -> Option<(bool, bool, AstColorMask)> {
    if !flt.subtypes.is_empty()
        || !flt.all_types.is_empty()
        || !flt.any_types.is_empty()
        || !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
        || !flt.any_colors.is_empty()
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
        || flt.any_card
        || (flt.any_permanent && (!flt.is_ability || flt.any_spell))
    {
        return None;
    }
    let colors = match flt.predicates.as_slice() {
        [] if !flt.forbidden_colors.is_empty() => flt.forbidden_colors,
        [v2::FilterPredicate::FromSource(src)]
            if flt.is_ability
                && !src.forbidden_colors.is_empty()
                && (flt.forbidden_colors.is_empty()
                    || flt.forbidden_colors == src.forbidden_colors)
                && is_plain_noncolor_source_filter(src, src.forbidden_colors) =>
        {
            src.forbidden_colors
        }
        _ => return None,
    };
    Some((flt.any_spell, flt.is_ability, colors))
}

fn is_other_auras_filter(flt: &v2::ObjectFilter) -> bool {
    let aura_sub = flt.subtypes.len() == 1 && flt.subtypes[0].eq_ignore_ascii_case("aura");
    let types_ok = (flt.all_types.is_empty() || flt.all_types == AstCardTypeMask::ENCHANTMENT)
        && (flt.any_types.is_empty() || flt.any_types == AstCardTypeMask::ENCHANTMENT);
    aura_sub
        && types_ok
        && flt.flags == v2::FilterFlags::EXCLUDE_SELF
        && !flt.any_spell
        && !flt.is_ability
        && !flt.any_card
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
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

fn is_plain_enchantments_you_control(f: &v2::ObjectFilter) -> bool {
    let ench_only = (f.all_types == AstCardTypeMask::ENCHANTMENT && f.any_types.is_empty())
        || (f.any_types == AstCardTypeMask::ENCHANTMENT && f.all_types.is_empty());
    let zone_ok = f.zones.is_empty()
        || matches!(
            f.zones.as_slice(),
            [v2::ZoneRef {
                zone: v2::ZoneKind::Battlefield,
                owner: v2::ZoneOwner::Default
                    | v2::ZoneOwner::Any
                    | v2::ZoneOwner::All
                    | v2::ZoneOwner::You,
            }]
        );
    ench_only
        && zone_ok
        && f.controller == Some(ControllerRelation::You)
        && !f.any_permanent
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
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
}

fn lower_bound_x_attack_tax_symbol(expr: &v2::ValueExpr) -> Option<AttackCostSymbol> {
    match expr {
        v2::ValueExpr::DomainCount(v2::PlayerRef::You) => Some(AttackCostSymbol::DomainCount),
        v2::ValueExpr::Count(flt) if is_plain_enchantments_you_control(flt) => {
            Some(AttackCostSymbol::EnchantmentsControlled)
        }
        v2::ValueExpr::CounterCount {
            subject,
            kind: v2::CounterKind::Any,
        } if matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatPermanent
            )
        ) =>
        {
            Some(AttackCostSymbol::CountersOnAttacker)
        }
        _ => None,
    }
}

fn lower_cant_be_targeted_by_spec(
    flt: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<CantBeTargetedBySpec> {
    if let [v2::FilterPredicate::AnyOf(branches)] = flt.predicates.as_slice()
        && branches.len() >= 2
        && is_plain_targeting_source_fields(flt)
        && flt.controller.is_none()
        && !flt.any_spell
        && !flt.is_ability
    {
        if branches.len() == 2 {
            if let (Some((s0, a0, c0)), Some((s1, a1, c1))) = (
                extract_plain_colored_spell_or_ability_branch(&branches[0]),
                extract_plain_colored_spell_or_ability_branch(&branches[1]),
            ) && c0 == c1
                && ((s0 && !a0 && a1 && !s1) || (s1 && !a1 && a0 && !s0))
            {
                return Ok(CantBeTargetedBySpec {
                    colors: lower_color_mask(c0),
                    ..Default::default()
                });
            }
            if let (Some((s0, a0, c0)), Some((s1, a1, c1))) = (
                extract_plain_noncolored_spell_or_ability_branch(&branches[0]),
                extract_plain_noncolored_spell_or_ability_branch(&branches[1]),
            ) && c0 == c1
                && ((s0 && !a0 && a1 && !s1) || (s1 && !a1 && a0 && !s0))
            {
                return Ok(CantBeTargetedBySpec {
                    non_colors: lower_color_mask(c0),
                    ..Default::default()
                });
            }
            if let (Some((s0, a0, sub0)), Some((s1, a1, sub1))) = (
                extract_only_targets_subtype_branch(&branches[0], ctx),
                extract_only_targets_subtype_branch(&branches[1], ctx),
            ) && sub0 == sub1
                && ((s0 && !a0 && a1 && !s1) || (s1 && !a1 && a0 && !s0))
            {
                return Ok(CantBeTargetedBySpec {
                    only_targets_subtype: Some(sub0),
                    ..Default::default()
                });
            }
        }
        let mut merged = CantBeTargetedBySpec::default();
        for branch in branches {
            let s = lower_cant_be_targeted_by_spec(branch, ctx)?;
            if !merged.non_colors.is_empty()
                && !s.non_colors.is_empty()
                && merged.non_colors != s.non_colors
            {
                return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
            }
            if merged.source_filter.is_some() && s.source_filter.is_some() {
                return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
            }
            if merged.abilities_from_filter.is_some() && s.abilities_from_filter.is_some() {
                return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
            }
            if merged.only_targets_subtype.is_some()
                && s.only_targets_subtype.is_some()
                && merged.only_targets_subtype != s.only_targets_subtype
            {
                return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
            }
            merged.auras_only |= s.auras_only;
            merged.colors = merged.colors.union(s.colors);
            merged.any_spell |= s.any_spell;
            merged.any_activated_ability |= s.any_activated_ability;
            merged.non_colors = merged.non_colors.union(s.non_colors);
            merged.opponent_spells_of_colors = merged
                .opponent_spells_of_colors
                .union(s.opponent_spells_of_colors);
            if s.source_filter.is_some() {
                merged.source_filter = s.source_filter;
            }
            if s.abilities_from_filter.is_some() {
                merged.abilities_from_filter = s.abilities_from_filter;
            }
            if s.only_targets_subtype.is_some() {
                merged.only_targets_subtype = s.only_targets_subtype;
            }
        }
        if !merged.non_colors.is_empty() && !merged.opponent_spells_of_colors.is_empty() {
            return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
        }
        return Ok(merged);
    }
    if let Some((true, true, sub)) = extract_only_targets_subtype_branch(flt, ctx) {
        return Ok(CantBeTargetedBySpec {
            only_targets_subtype: Some(sub),
            ..Default::default()
        });
    }
    if flt.any_spell
        && flt.is_ability
        && matches!(
            flt.predicates.as_slice(),
            [v2::FilterPredicate::ActivatedAbilityOnly]
        )
        && is_plain_targeting_source_fields(flt)
        && flt.controller.is_none()
    {
        return Ok(CantBeTargetedBySpec {
            any_spell: true,
            any_activated_ability: true,
            ..Default::default()
        });
    }
    if is_bare_any_spell(flt) {
        return Ok(CantBeTargetedBySpec {
            any_spell: true,
            ..Default::default()
        });
    }
    if flt.any_spell
        && !flt.is_ability
        && matches!(
            flt.controller,
            Some(ControllerRelation::Opponent | ControllerRelation::Opponents)
        )
        && !flt.any_colors.is_empty()
        && !flt.any_permanent
        && !flt.any_card
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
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
        return Ok(CantBeTargetedBySpec {
            opponent_spells_of_colors: lower_color_mask(flt.any_colors),
            ..Default::default()
        });
    }
    if flt.any_spell
        && flt.is_ability
        && !flt.forbidden_colors.is_empty()
        && flt.any_colors.is_empty()
        && flt.controller.is_none()
        && !flt.any_permanent
        && !flt.any_card
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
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
        && match flt.predicates.as_slice() {
            [] => true,
            [v2::FilterPredicate::FromSource(src)] => {
                is_plain_noncolor_source_filter(src, flt.forbidden_colors)
            }
            _ => false,
        }
    {
        return Ok(CantBeTargetedBySpec {
            non_colors: lower_color_mask(flt.forbidden_colors),
            ..Default::default()
        });
    }
    if flt.is_ability
        && !flt.any_spell
        && is_plain_targeting_source_fields(flt)
        && let [v2::FilterPredicate::FromSource(src)] = flt.predicates.as_slice()
    {
        let mut src_flt = (**src).clone();
        if src_flt.controller.is_none() && flt.controller.is_some() {
            src_flt.controller = flt.controller;
        }
        let ef = lower_object_filter(&src_flt, ctx)
            .map_err(|_| LoweringError::Unsupported("v2:static-cant-be-targeted-by"))?;
        return Ok(CantBeTargetedBySpec {
            abilities_from_filter: Some(Box::new(ef)),
            ..Default::default()
        });
    }
    let auras_only = flt.subtypes.len() == 1 && flt.subtypes[0].eq_ignore_ascii_case("aura");
    if !auras_only
        && flt.any_spell
        && !flt.is_ability
        && flt.predicates.is_empty()
        && flt.zones.is_empty()
        && (!flt.any_colors.is_empty()
            || !flt.forbidden_colors.is_empty()
            || !flt.all_types.is_empty()
            || !flt.any_types.is_empty()
            || !flt.subtypes.is_empty()
            || flt.controller.is_some())
    {
        let mut spell_flt = flt.clone();
        spell_flt.any_spell = false;
        let ef = lower_object_filter(&spell_flt, ctx)
            .map_err(|_| LoweringError::Unsupported("v2:static-cant-be-targeted-by"))?;
        return Ok(CantBeTargetedBySpec {
            source_filter: Some(Box::new(ef)),
            ..Default::default()
        });
    }
    let has_other_subtypes = !auras_only && !flt.subtypes.is_empty();
    let matching_color_source_pred = match flt.predicates.as_slice() {
        [] => false,
        [v2::FilterPredicate::FromSource(src)]
            if !auras_only
                && flt.any_spell
                && flt.is_ability
                && !flt.any_colors.is_empty()
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && !flt.any_permanent
                && !flt.any_card
                && is_plain_color_source_filter(src, flt.any_colors) =>
        {
            true
        }
        _ => {
            return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
        }
    };
    if has_other_subtypes
        || !flt.all_types.is_empty()
        || !flt.any_types.is_empty()
        || flt.any_permanent
        || flt.any_card
        || !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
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
        || (!matching_color_source_pred && !flt.predicates.is_empty())
    {
        return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
    }
    let colors = lower_color_mask(flt.any_colors);
    if auras_only {
        if !colors.is_empty() || flt.is_ability {
            return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
        }
    } else if colors.is_empty() || !flt.any_spell || !flt.is_ability {
        return Err(LoweringError::Unsupported("v2:static-cant-be-targeted-by"));
    }
    Ok(CantBeTargetedBySpec {
        auras_only,
        colors,
        ..Default::default()
    })
}

fn lower_static_zone_and_filter(
    flt: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(StaticZone, ObjectFilter)> {
    let mut stripped = flt.clone();
    let zone = match flt.zones.as_slice() {
        []
        | [
            v2::ZoneRef {
                zone: v2::ZoneKind::Battlefield,
                owner: v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::Default,
            },
        ] => StaticZone::AnyBattlefield,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Battlefield,
                owner: v2::ZoneOwner::You,
            },
        ] => StaticZone::ControlledBattlefield,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            },
        ] => StaticZone::OwnGraveyard,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::All | v2::ZoneOwner::Any | v2::ZoneOwner::EachPlayer,
            },
        ] => StaticZone::AllGraveyards,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Exile,
                owner,
            },
        ] => {
            if flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
                match owner {
                    v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All => {}
                    v2::ZoneOwner::You => {
                        if let Some(existing) = stripped.owner {
                            if !matches!(
                                existing,
                                ControllerRelation::You | ControllerRelation::OwnerYou
                            ) {
                                return Err(LoweringError::Unsupported("v2:static-inherit-zone"));
                            }
                        } else {
                            stripped.owner = Some(ControllerRelation::OwnerYou);
                        }
                    }
                    v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => {
                        if let Some(existing) = stripped.owner {
                            if !matches!(
                                existing,
                                ControllerRelation::Opponent
                                    | ControllerRelation::Opponents
                                    | ControllerRelation::OwnerOpponent
                            ) {
                                return Err(LoweringError::Unsupported("v2:static-inherit-zone"));
                            }
                        } else {
                            stripped.owner = Some(ControllerRelation::OwnerOpponent);
                        }
                    }
                    _ => {
                        return Err(LoweringError::Unsupported("v2:static-inherit-zone"));
                    }
                }
                StaticZone::LinkedExile
            } else if *owner == v2::ZoneOwner::You {
                StaticZone::OwnExile
            } else if matches!(
                owner,
                v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All
            ) {
                StaticZone::AllExile
            } else {
                return Err(LoweringError::Unsupported("v2:static-inherit-zone"));
            }
        }
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Hand,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            },
        ] => StaticZone::OwnHand,
        _ => return Err(LoweringError::Unsupported("v2:static-inherit-zone")),
    };
    stripped.zones.clear();
    let ef = lower_object_filter(&stripped, ctx)?;
    Ok((zone, ef))
}

fn lower_has_abilities_of_into_program(
    subject: &v2::SubjectRef,
    source: &v2::SubjectRef,
    scope: v2::AbilityCopyScope,
    exclude_loyalty: bool,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    use spellwake_engine::characteristics::InheritAbilityScope;
    let inherit_scope = if exclude_loyalty {
        match scope {
            v2::AbilityCopyScope::ActivatedOnly => InheritAbilityScope::ActivatedExceptLoyalty,
            _ => return Err(LoweringError::Unsupported("v2:static-has-abilities-of")),
        }
    } else {
        match scope {
            v2::AbilityCopyScope::ActivatedOnly => InheritAbilityScope::Activated,
            v2::AbilityCopyScope::LoyaltyOnly => InheritAbilityScope::LoyaltyOnly,
            v2::AbilityCopyScope::ActivatedAndTriggered => {
                InheritAbilityScope::ActivatedAndTriggered
            }
            _ => return Err(LoweringError::Unsupported("v2:static-has-abilities-of")),
        }
    };
    let sel = lower_subject_to_permanent_selector(subject, ctx)?;
    let (zone, ef) = match source {
        v2::SubjectRef::SelfObject => (StaticZone::SourceObject, ObjectFilter::any()),
        v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) | v2::SubjectRef::Group(flt) => {
            if flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
                || flt.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::ExiledThisWay
                        ) | v2::FilterPredicate::AmongPriorCards
                    )
                })
            {
                let mut cleaned = flt.clone();
                cleaned.zones.clear();
                cleaned.flags =
                    v2::FilterFlags(cleaned.flags.0 & !v2::FilterFlags::EXILED_WITH_SELF.0);
                cleaned.predicates.retain(|p| {
                    !matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::ExiledThisWay
                        ) | v2::FilterPredicate::AmongPriorCards
                    )
                });
                let ef = if cleaned.is_empty() {
                    ObjectFilter::any()
                } else {
                    lower_object_filter(&cleaned, ctx)?
                };
                (StaticZone::LinkedExile, ef)
            } else {
                lower_static_zone_and_filter(flt, ctx)?
            }
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::TheExiledCard | v2::AnaphoraRef::ExiledObject,
        )
        | v2::SubjectRef::ExiledCardsUsedToCraft => (StaticZone::LinkedExile, ObjectFilter::any()),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::SameTarget
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ChosenObject,
        )
        | v2::SubjectRef::LastChosenCard => (StaticZone::ChosenObject, ObjectFilter::any()),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThatObject)
            if ctx.link_exiles_to_source =>
        {
            (StaticZone::LinkedExile, ObjectFilter::any())
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThatObject) => {
            (StaticZone::ChosenObject, ObjectFilter::any())
        }
        _ => return Err(LoweringError::Unsupported("v2:static-has-abilities-of")),
    };
    push_static_ability(
        program,
        StaticContinuousAbility::Battlefield {
            id: ctx.alloc_static_id(),
            selector: sel,
            parts: StaticParts(vec![StaticPart::InheritZoneAbilities {
                zone,
                filter: Box::new(ef),
                scope: inherit_scope,
            }]),
        },
        None,
    )
}

fn lower_static_player_relation(player: v2::PlayerRef) -> LowerResult<PlayerRelation> {
    match player {
        v2::PlayerRef::You => Ok(PlayerRelation::Controller),
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => Ok(PlayerRelation::Opponent),
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => Ok(PlayerRelation::AnyParticipant),
        _ => Err(LoweringError::Unsupported("v2:static-player-relation")),
    }
}

fn lower_pure_generic_mana_u8(delta: &v2::ManaCost, err_code: &'static str) -> LowerResult<u8> {
    let mana = lower_v2_fixed_mana_cost(delta).map_err(|_| LoweringError::Unsupported(err_code))?;
    if !mana.required.is_empty() {
        return Err(LoweringError::Unsupported(err_code));
    }
    let val_usize = mana
        .generic
        .to_usize()
        .ok_or(LoweringError::Unsupported(err_code))?;
    let val_u8 = u8::try_from(val_usize).map_err(|_| LoweringError::Unsupported(err_code))?;
    if val_u8 == 0 {
        return Err(LoweringError::Unsupported(err_code));
    }
    Ok(val_u8)
}

fn push_attack_requirement(program: &mut Program, req: AttackRequirement) {
    if program.attack_requirement.is_none() {
        program.attack_requirement = Some(req);
    } else {
        program.additional_attack_requirements.push(req);
    }
}

fn is_bare_any_spell(f: &v2::ObjectFilter) -> bool {
    f.any_spell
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
        && !f.any_permanent
        && !f.any_card
        && !f.is_ability
}

/// Lower a permanent static `"The first <filter> spell you cast each turn ..."` into a
/// conditional static spell cost modifier or spell keyword grant gated by
/// `SpellsCastMatchingThisTurn { players: One(Controller), filter } == 0`.
fn lower_permanent_next_spell_modifier(
    filter: &v2::ObjectFilter,
    effect: &v2::StaticAbility,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if let v2::StaticAbility::Compound(parts) = effect {
        if parts.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:static-next-spell-modifier-permanent",
            ));
        }
        for part in parts {
            lower_permanent_next_spell_modifier(filter, part, program, ctx)?;
        }
        return Ok(());
    }
    let from_zone = match filter.zones.as_slice() {
        [] => None,
        [zr] => {
            if filter.controller.is_none()
                && !matches!(
                    zr.owner,
                    v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All
                )
            {
                return Err(LoweringError::Unsupported(
                    "v2:static-next-spell-modifier-permanent",
                ));
            }
            Some(lower_source_zone_filter(*zr)?)
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:static-next-spell-modifier-permanent",
            ));
        }
    };
    let matching = lower_spell_filter(filter, ctx)?;
    let is_plain_spell_placeholder = |f: &v2::ObjectFilter| {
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
    };
    if filter.controller.is_none() {
        match effect {
            v2::StaticAbility::CostModifier {
                subject,
                self_spell: false,
                delta,
                less: true,
                scale: None,
                min_mana: None,
                condition: None,
            } if subject == filter || is_plain_spell_placeholder(subject) => {
                let generic_u8 =
                    lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")?;
                if generic_u8 == 0 {
                    return Err(LoweringError::Unsupported("v2:static-cost-discount-zero"));
                }
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CostModifier {
                        id: ctx.alloc_static_id(),
                        modifier: SpellCostModifier::FirstSpellRule {
                            filter: matching,
                            own_turn_only: false,
                            each_player: true,
                            free: false,
                            pay_life_mv: false,
                            discount: generic_u8,
                            scaled_mana_discount: None,
                        },
                    },
                    None,
                );
            }
            v2::StaticAbility::ZoneCastPermission {
                player: v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer,
                filter: inner_flt,
                subject: inner_subj,
                zone: None,
                mode: v2::CastPermissionMode::WithoutPaying,
                condition: None,
            } if inner_flt
                .as_ref()
                .is_none_or(|f| f == filter || is_plain_spell_placeholder(f))
                && inner_subj.as_ref().is_none_or(|s| {
                    matches!(
                        s,
                        v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell)
                    )
                }) =>
            {
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CostModifier {
                        id: ctx.alloc_static_id(),
                        modifier: SpellCostModifier::FirstSpellRule {
                            filter: matching,
                            own_turn_only: false,
                            each_player: true,
                            free: true,
                            pay_life_mv: false,
                            discount: 0,
                            scaled_mana_discount: None,
                        },
                    },
                    None,
                );
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-next-spell-modifier-permanent",
                ));
            }
        }
    }
    if filter.controller != Some(ControllerRelation::You) {
        return Err(LoweringError::Unsupported(
            "v2:static-next-spell-modifier-permanent",
        ));
    }
    let any_player = false;
    let mut clean_for_obj = filter.clone();
    clean_for_obj.controller = None;
    clean_for_obj.zones.clear();
    let obj_filter = lower_object_filter(&clean_for_obj, ctx)?;
    let first_spell_cond = spellwake_engine::toolbox::ConditionExpr::from_resolution(
        spellwake_engine::program::ResolutionCondition {
            left: EngineValueExpr::PlayerStat(
                spellwake_engine::program::PlayerStatExpr::SpellsCastMatchingThisTurn {
                    players: AffectedPlayers::One(ResolvingPlayer::Controller),
                    filter: Box::new(obj_filter),
                    from_zone,
                },
            ),
            comparison: spellwake_engine::program::Comparison::Equal,
            right: EngineValueExpr::literal(0),
        },
    );

    match effect {
        v2::StaticAbility::CostModifier {
            subject,
            self_spell: false,
            delta,
            less,
            scale,
            min_mana: None,
            condition: None,
        } if subject == filter || is_plain_spell_placeholder(subject) => {
            if *less
                && scale.is_none()
                && let Ok(generic_u8) =
                    lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")
            {
                if generic_u8 == 0 {
                    return Err(LoweringError::Unsupported("v2:static-cost-discount-zero"));
                }
                return push_static_ability(
                    program,
                    StaticContinuousAbility::CostModifier {
                        id: ctx.alloc_static_id(),
                        modifier: SpellCostModifier::FirstSpellRule {
                            filter: matching,
                            own_turn_only: false,
                            each_player: false,
                            free: false,
                            pay_life_mv: false,
                            discount: generic_u8,
                            scaled_mana_discount: None,
                        },
                    },
                    None,
                );
            }
            let modifier = if *less {
                if let Ok(generic_u8) =
                    lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")
                {
                    let amount = match scale {
                        None => {
                            let nz = NonZeroU8::new(generic_u8).ok_or(
                                LoweringError::Unsupported("v2:static-cost-discount-zero"),
                            )?;
                            SpellDiscount::Fixed(nz)
                        }
                        Some(scale_expr) => {
                            let mut ve = lower_value_expr(scale_expr, ctx)?;
                            if !ve.is_world_evaluable() {
                                return Err(LoweringError::Unsupported(
                                    "v2:static-cost-discount-scale-nonworld",
                                ));
                            }
                            if generic_u8 > 1 {
                                ve = EngineValueExpr::Scale {
                                    expr: Box::new(ve),
                                    factor: RulesInteger::from(i64::from(generic_u8)),
                                };
                            }
                            SpellDiscount::Dynamic(Box::new(ve))
                        }
                    };
                    SpellCostModifier::Discount {
                        any_player,
                        matching,
                        amount,
                    }
                } else {
                    let mana = lower_v2_fixed_mana_cost(delta).map_err(|_| {
                        LoweringError::Unsupported("v2:static-cost-modifier-colored")
                    })?;
                    if mana.total() == RulesInteger::from(0) {
                        return Err(LoweringError::Unsupported("v2:static-cost-discount-zero"));
                    }
                    let lowered_scale = match scale {
                        None => None,
                        Some(scale_expr) => {
                            let ve = lower_value_expr(scale_expr, ctx)?;
                            if !ve.is_world_evaluable() {
                                return Err(LoweringError::Unsupported(
                                    "v2:static-cost-discount-scale-nonworld",
                                ));
                            }
                            Some(Box::new(ve))
                        }
                    };
                    SpellCostModifier::DiscountMana {
                        any_player,
                        matching,
                        mana,
                        colored_only: false,
                        scale: lowered_scale,
                    }
                }
            } else {
                if scale.is_some() {
                    return Err(LoweringError::Unsupported("v2:static-cost-increase-scaled"));
                }
                if let Ok(generic_u8) =
                    lower_pure_generic_mana_u8(delta, "v2:static-cost-modifier-colored")
                {
                    let nz = NonZeroU8::new(generic_u8)
                        .ok_or(LoweringError::Unsupported("v2:static-cost-increase-zero"))?;
                    SpellCostModifier::Increase {
                        controller: if any_player {
                            ControllerSelector::Any
                        } else {
                            ControllerSelector::SourceController
                        },
                        matching,
                        amount: SpellDiscount::Fixed(nz),
                    }
                } else {
                    let mana = lower_v2_fixed_mana_cost(delta).map_err(|_| {
                        LoweringError::Unsupported("v2:static-cost-modifier-colored")
                    })?;
                    if mana.total() == RulesInteger::from(0) {
                        return Err(LoweringError::Unsupported("v2:static-cost-increase-zero"));
                    }
                    SpellCostModifier::IncreaseMana {
                        any_player,
                        opponents_only: false,
                        matching,
                        mana,
                    }
                }
            };
            push_static_ability(
                program,
                StaticContinuousAbility::CostModifier {
                    id: ctx.alloc_static_id(),
                    modifier,
                },
                Some(first_spell_cond),
            )
        }
        v2::StaticAbility::GrantKeywords {
            subject,
            keywords,
            condition: None,
        } if !keywords.is_empty()
            && match subject {
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell) => true,
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                    f.as_ref() == filter || is_plain_spell_placeholder(f)
                }
                _ => false,
            } =>
        {
            for kw in keywords {
                if kw.kind == v2::KeywordKind::Cascade && kw.param.is_none() {
                    push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::GrantSpellCascade {
                                any_player,
                                matching,
                                count: NonZeroU8::MIN,
                            },
                        },
                        Some(first_spell_cond.clone()),
                    )?;
                } else if kw.kind == v2::KeywordKind::Affinity
                    && !any_player
                    && let Some(v2::KeywordParam::Filter(aff_flt)) = &kw.param
                {
                    let ab = lower_spell_affinity_discount(matching, aff_flt, ctx)?;
                    push_static_ability(program, ab, Some(first_spell_cond.clone()))?;
                } else if let Some(grant) = try_lower_granted_spell_keyword(kw, ctx)? {
                    push_static_ability(
                        program,
                        StaticContinuousAbility::CastPermission {
                            id: ctx.alloc_static_id(),
                            permission: CastPermissionRule::GrantSpellAbility {
                                any_player,
                                matching,
                                grant: Box::new(grant),
                            },
                        },
                        Some(first_spell_cond.clone()),
                    )?;
                } else {
                    for engine_kw in lower_keyword_abilities(kw, ctx)? {
                        push_static_ability(
                            program,
                            StaticContinuousAbility::CastPermission {
                                id: ctx.alloc_static_id(),
                                permission: CastPermissionRule::GrantSpellKeyword {
                                    any_player,
                                    matching,
                                    keyword: engine_kw,
                                },
                            },
                            Some(first_spell_cond.clone()),
                        )?;
                    }
                }
            }
            Ok(())
        }
        v2::StaticAbility::RuleRestriction {
            subject,
            rule: v2::RuleRestrictionKind::CantBeCountered,
            condition: None,
        } if match subject {
            None
            | Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell)) => {
                true
            }
            Some(v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f)) => {
                f.as_ref() == filter || is_plain_spell_placeholder(f)
            }
            _ => false,
        } =>
        {
            push_static_ability(
                program,
                StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission: CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(
                        Box::new(matching),
                    ),
                },
                Some(first_spell_cond),
            )
        }
        v2::StaticAbility::ZoneCastPermission {
            player: v2::PlayerRef::You,
            filter: inner_flt,
            subject: inner_subj,
            zone: None,
            mode: v2::CastPermissionMode::WithoutPaying,
            condition: None,
        } if inner_flt
            .as_ref()
            .is_none_or(|f| f == filter || is_plain_spell_placeholder(f))
            && inner_subj.as_ref().is_none_or(|s| {
                matches!(
                    s,
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell)
                )
            }) =>
        {
            push_static_ability(
                program,
                StaticContinuousAbility::CostModifier {
                    id: ctx.alloc_static_id(),
                    modifier: SpellCostModifier::FirstSpellRule {
                        filter: matching,
                        own_turn_only: false,
                        each_player: false,
                        free: true,
                        pay_life_mv: false,
                        discount: 0,
                        scaled_mana_discount: None,
                    },
                },
                None,
            )
        }
        v2::StaticAbility::ZoneCastPermission {
            player: v2::PlayerRef::You,
            filter: inner_flt,
            subject: inner_subj,
            zone: None,
            mode: v2::CastPermissionMode::AsThoughFlash { extra_cost: None },
            condition: None,
        } if inner_flt
            .as_ref()
            .is_none_or(|f| f == filter || is_plain_spell_placeholder(f))
            && inner_subj.as_ref().is_none_or(|s| {
                matches!(
                    s,
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell)
                )
            }) =>
        {
            push_static_ability(
                program,
                StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission: CastPermissionRule::Flash {
                        any_player: false,
                        matching,
                    },
                },
                Some(first_spell_cond),
            )
        }
        _ => Err(LoweringError::Unsupported(
            "v2:static-next-spell-modifier-permanent",
        )),
    }
}

fn extract_single_creature_subtype_filter(
    f: &v2::ObjectFilter,
    allow_graveyard_zone: bool,
    ctx: &LowerCtx<'_>,
) -> Option<spellwake_contracts::creature_types::CreatureTypeId> {
    if (!allow_graveyard_zone && !f.zones.is_empty())
        || !f.forbidden_types.is_empty()
        || !f.required_supertypes.is_empty()
        || !f.forbidden_supertypes.is_empty()
        || !f.forbidden_subtypes.is_empty()
        || !f.any_colors.is_empty()
        || !f.forbidden_colors.is_empty()
        || f.color_arity.is_some()
        || f.owner.is_some()
        || f.combat.is_some()
        || f.tapped.is_some()
        || f.token.is_some()
        || !f.required_keywords.is_empty()
        || !f.forbidden_keywords.is_empty()
        || !f.stat_bounds.is_empty()
        || !f.flags.is_empty()
        || !f.predicates.is_empty()
    {
        return None;
    }
    let types = f.all_types.union(f.any_types);
    if !types.is_empty() && types != AstCardTypeMask::CREATURE {
        return None;
    }
    if f.subtypes.len() != 1 || f.subtypes_match_any {
        return None;
    }
    ctx.lookup_creature_type(&f.subtypes[0])
}

/// Lower an optional additional casting cost (`As an additional cost to cast this spell, you may ...`)
/// into `AdditionalCastCost::Kicker` / `KickerX` / `KickerExtra` on `program`.
fn lower_optional_additional_cast_costs(
    costs: &[v2::Cost],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if costs.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:static-optional-additional-cost",
        ));
    }
    let castable = match &program.kind {
        ProgramKind::Spell(_) => !program.has_type(CardType::Land),
        ProgramKind::Permanent(perm) => {
            perm.casting_cost.is_some() && !program.has_type(CardType::Land)
        }
    };
    if !castable {
        return Err(LoweringError::Unsupported(
            "v2:static-optional-additional-cost",
        ));
    }
    if !costs.is_empty()
        && matches!(
            costs.last(),
            Some(v2::Cost::PayCostAnyNumberOfTimes(inner))
                if matches!(inner.as_ref(), v2::Cost::Mana(_))
        )
        && costs.iter().all(|c| {
            matches!(c, v2::Cost::Mana(_))
                || matches!(
                    c,
                    v2::Cost::PayCostAnyNumberOfTimes(inner)
                        if matches!(inner.as_ref(), v2::Cost::Mana(_))
                )
        })
    {
        let mut parsed = Vec::with_capacity(costs.len());
        for c in costs {
            let mc = match c {
                v2::Cost::Mana(mc) => mc,
                v2::Cost::PayCostAnyNumberOfTimes(inner) => match inner.as_ref() {
                    v2::Cost::Mana(mc) => mc,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            };
            let mana = lower_v2_fixed_mana_cost(mc)?;
            if mana.total() <= RulesInteger::from(0) {
                parsed.clear();
                break;
            }
            parsed.push(mana);
        }
        if !parsed.is_empty() {
            for mana in parsed {
                program
                    .additional_cast_costs
                    .push(AdditionalCastCost::Multikicker(mana));
            }
            return Ok(());
        }
    }
    if let [v2::Cost::Mana(mc)] = costs {
        let (mana, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
        if !hybrids.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:static-optional-additional-cost",
            ));
        }
        if snow == 0 {
            let additional = match x {
                0 if mana.total() > RulesInteger::from(0) => AdditionalCastCost::Kicker(mana),
                1 => AdditionalCastCost::KickerX(mana),
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:static-optional-additional-cost",
                    ));
                }
            };
            program.additional_cast_costs.push(additional);
            return Ok(());
        }
        if x == 0
            && let Some(nz) = NonZeroU8::new(snow)
        {
            program
                .additional_cast_costs
                .push(AdditionalCastCost::KickerExtra {
                    mana,
                    extra: vec![ExtraActivationCost::PaySnowMana(nz)],
                });
            return Ok(());
        }
        return Err(LoweringError::Unsupported(
            "v2:static-optional-additional-cost",
        ));
    }

    let mut mana = ManaCost::free();
    let mut snow_mana: u8 = 0;
    let mut extra = Vec::new();
    for atom in costs {
        if let v2::Cost::Mana(mc) = atom {
            let (part, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
            if x != 0 || !hybrids.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:static-optional-additional-cost",
                ));
            }
            merge_mana_cost(&mut mana, &part);
            snow_mana = snow_mana
                .checked_add(snow)
                .ok_or(LoweringError::Unsupported(
                    "v2:static-optional-additional-cost",
                ))?;
        } else {
            let lowered = lower_extra_cost_atom(atom, ctx)?;
            if is_battlefield_only_source_cost(&lowered) {
                return Err(LoweringError::Unsupported(
                    "v2:static-optional-additional-cost",
                ));
            }
            extra.push(lowered);
        }
    }
    if let Some(nz) = NonZeroU8::new(snow_mana) {
        extra.push(ExtraActivationCost::PaySnowMana(nz));
    }
    if extra.is_empty() {
        if mana.total() == RulesInteger::from(0) {
            return Err(LoweringError::Unsupported(
                "v2:static-optional-additional-cost",
            ));
        }
        program
            .additional_cast_costs
            .push(AdditionalCastCost::Kicker(mana));
    } else {
        program
            .additional_cast_costs
            .push(AdditionalCastCost::KickerExtra { mana, extra });
    }
    Ok(())
}

fn flatten_compound_static_parts(parts: &[v2::StaticAbility]) -> Vec<v2::StaticAbility> {
    let mut out = Vec::with_capacity(parts.len());
    fn push_flat(items: &[v2::StaticAbility], out: &mut Vec<v2::StaticAbility>) {
        for item in items {
            if let v2::StaticAbility::Compound(inner) = item {
                push_flat(inner, out);
            } else {
                out.push(item.clone());
            }
        }
    }
    push_flat(parts, &mut out);
    out
}

fn substitute_keyword_in_filter(
    flt: &v2::ObjectFilter,
    from: v2::KeywordKind,
    to: v2::KeywordKind,
) -> (v2::ObjectFilter, bool) {
    let mut out = flt.clone();
    let mut changed = false;
    for kw in &mut out.required_keywords {
        if *kw == from {
            *kw = to;
            changed = true;
        }
    }
    for pred in &mut out.predicates {
        if let v2::FilterPredicate::AnyOf(branches) = pred {
            for b in branches {
                let (nb, c) = substitute_keyword_in_filter(b, from, to);
                if c {
                    *b = nb;
                    changed = true;
                }
            }
        }
    }
    (out, changed)
}

fn substitute_keyword_in_subject(
    subj: &v2::SubjectRef,
    from: v2::KeywordKind,
    to: v2::KeywordKind,
) -> (v2::SubjectRef, bool) {
    match subj {
        v2::SubjectRef::All(f) => {
            let (nf, c) = substitute_keyword_in_filter(f, from, to);
            (v2::SubjectRef::All(Box::new(nf)), c)
        }
        v2::SubjectRef::Each(f) => {
            let (nf, c) = substitute_keyword_in_filter(f, from, to);
            (v2::SubjectRef::Each(Box::new(nf)), c)
        }
        v2::SubjectRef::Group(f) => {
            let (nf, c) = substitute_keyword_in_filter(f, from, to);
            (v2::SubjectRef::Group(Box::new(nf)), c)
        }
        other => (other.clone(), false),
    }
}

fn substitute_keyword_in_condition(
    cond: &v2::ConditionExpr,
    from: v2::KeywordKind,
    to: v2::KeywordKind,
) -> (v2::ConditionExpr, bool) {
    match cond {
        v2::ConditionExpr::HasKeyword { subject, keyword } if *keyword == from => (
            v2::ConditionExpr::HasKeyword {
                subject: subject.clone(),
                keyword: to,
            },
            true,
        ),
        v2::ConditionExpr::Controls {
            player,
            filter,
            min_count,
        } => {
            let (nf, c) = substitute_keyword_in_filter(filter, from, to);
            (
                v2::ConditionExpr::Controls {
                    player: *player,
                    filter: Box::new(nf),
                    min_count: *min_count,
                },
                c,
            )
        }
        v2::ConditionExpr::InZone { subject, zone } => {
            let (ns, c) = substitute_keyword_in_subject(subject, from, to);
            (
                v2::ConditionExpr::InZone {
                    subject: Box::new(ns),
                    zone: *zone,
                },
                c,
            )
        }
        v2::ConditionExpr::Compare { lhs, op, rhs } => {
            let (nl, cl) = match lhs.as_ref() {
                v2::ValueExpr::Count(flt) => {
                    let (nf, c) = substitute_keyword_in_filter(flt, from, to);
                    (v2::ValueExpr::Count(Box::new(nf)), c)
                }
                other => (other.clone(), false),
            };
            (
                v2::ConditionExpr::Compare {
                    lhs: Box::new(nl),
                    op: *op,
                    rhs: rhs.clone(),
                },
                cl,
            )
        }
        v2::ConditionExpr::PriorActionMatched { action, filter } => {
            let (nf, c) = substitute_keyword_in_filter(filter, from, to);
            (
                v2::ConditionExpr::PriorActionMatched {
                    action: *action,
                    filter: Box::new(nf),
                },
                c,
            )
        }
        v2::ConditionExpr::And(a, b) => {
            let (na, ca) = substitute_keyword_in_condition(a, from, to);
            let (nb, cb) = substitute_keyword_in_condition(b, from, to);
            (v2::ConditionExpr::And(Box::new(na), Box::new(nb)), ca || cb)
        }
        v2::ConditionExpr::Or(a, b) => {
            let (na, ca) = substitute_keyword_in_condition(a, from, to);
            let (nb, cb) = substitute_keyword_in_condition(b, from, to);
            (v2::ConditionExpr::Or(Box::new(na), Box::new(nb)), ca || cb)
        }
        v2::ConditionExpr::Not(inner) => {
            let (ni, ci) = substitute_keyword_in_condition(inner, from, to);
            (v2::ConditionExpr::Not(Box::new(ni)), ci)
        }
        other => (other.clone(), false),
    }
}

fn lower_same_is_true_for_from_preceding(
    prev_grant: &v2::StaticAbility,
    keywords: &[v2::KeywordSpec],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let v2::StaticAbility::GrantKeywords {
        subject,
        keywords: prev_kws,
        condition: Some(prev_cond),
    } = prev_grant
    else {
        return Err(LoweringError::Unsupported("v2:static-same-is-true-for"));
    };
    let [prev_kw] = prev_kws.as_slice() else {
        return Err(LoweringError::Unsupported("v2:static-same-is-true-for"));
    };
    if prev_kw.param.is_some() || keywords.is_empty() {
        return Err(LoweringError::Unsupported("v2:static-same-is-true-for"));
    }
    for kw in keywords {
        if kw.param.is_none()
            && matches!(
                kw.kind,
                v2::KeywordKind::Protection | v2::KeywordKind::Landwalk
            )
            && try_lower_inherited_keyword_family_static(subject, prev_cond, kw.kind, program, ctx)?
        {
            continue;
        }
        let (new_cond, changed) = substitute_keyword_in_condition(prev_cond, prev_kw.kind, kw.kind);
        if !changed {
            return Err(LoweringError::Unsupported("v2:static-same-is-true-for"));
        }
        let cloned = v2::StaticAbility::GrantKeywords {
            subject: subject.clone(),
            keywords: vec![kw.clone()],
            condition: Some(new_cond),
        };
        lower_static_into_program(&cloned, program, ctx)?;
    }
    Ok(())
}

fn extract_donor_zone_and_filter_for_keyword_family(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(StaticZone, ObjectFilter)>> {
    let mut flt = match cond {
        v2::ConditionExpr::InZone { subject, zone } => match subject.as_ref() {
            v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                let mut cloned = f.as_ref().clone();
                if cloned.zones.is_empty() {
                    cloned.zones.push(*zone);
                }
                cloned
            }
            _ => return Ok(None),
        },
        v2::ConditionExpr::HasKeyword { subject, .. } => match subject.as_ref() {
            v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                f.as_ref().clone()
            }
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    flt.required_keywords.clear();
    let has_exiled_this_way = flt.predicates.iter().any(|p| {
        matches!(
            p,
            v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
        )
    });
    let has_counter_predicate = flt
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::HasCounterKind(_)));
    let is_linked_exile = flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
        || (has_exiled_this_way && !has_counter_predicate)
        || flt
            .predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards));
    let zone = if is_linked_exile {
        flt.zones.clear();
        flt.flags = v2::FilterFlags(flt.flags.0 & !v2::FilterFlags::EXILED_WITH_SELF.0);
        flt.predicates.retain(|p| {
            !matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
                    | v2::FilterPredicate::AmongPriorCards
            )
        });
        StaticZone::LinkedExile
    } else if has_exiled_this_way && has_counter_predicate {
        flt.zones.clear();
        flt.predicates.retain(|p| {
            !matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
            )
        });
        StaticZone::AllExile
    } else if let [zr] = flt.zones.as_slice() {
        let z = match (zr.zone, zr.owner) {
            (v2::ZoneKind::Graveyard, v2::ZoneOwner::You) => StaticZone::OwnGraveyard,
            (v2::ZoneKind::Graveyard, _) => StaticZone::AllGraveyards,
            (v2::ZoneKind::Exile, v2::ZoneOwner::You) => StaticZone::OwnExile,
            (v2::ZoneKind::Exile, _) => StaticZone::AllExile,
            (v2::ZoneKind::Hand, v2::ZoneOwner::You | v2::ZoneOwner::Default) => {
                StaticZone::OwnHand
            }
            (v2::ZoneKind::Battlefield, _) => {
                if flt.controller == Some(ControllerRelation::You) {
                    flt.controller = None;
                    StaticZone::ControlledBattlefield
                } else {
                    StaticZone::AnyBattlefield
                }
            }
            _ => return Ok(None),
        };
        flt.zones.clear();
        z
    } else if flt.zones.is_empty() {
        if flt.controller == Some(ControllerRelation::You) {
            flt.controller = None;
            StaticZone::ControlledBattlefield
        } else {
            StaticZone::AnyBattlefield
        }
    } else {
        return Ok(None);
    };
    let ef = if flt.is_empty() {
        ObjectFilter::any()
    } else {
        lower_object_filter(&flt, ctx)?
    };
    Ok(Some((zone, ef)))
}

fn try_lower_inherited_keyword_family_static(
    subject: &v2::SubjectRef,
    prev_cond: &v2::ConditionExpr,
    kind: v2::KeywordKind,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let scope = match kind {
        v2::KeywordKind::Protection => {
            spellwake_engine::characteristics::InheritAbilityScope::ProtectionKeywords
        }
        v2::KeywordKind::Landwalk => {
            spellwake_engine::characteristics::InheritAbilityScope::LandwalkKeywords
        }
        _ => return Ok(false),
    };
    let Some((zone, ef)) = extract_donor_zone_and_filter_for_keyword_family(prev_cond, ctx)? else {
        return Ok(false);
    };
    let sel = lower_subject_to_permanent_selector(subject, ctx)?;
    push_static_ability(
        program,
        StaticContinuousAbility::Battlefield {
            id: ctx.alloc_static_id(),
            selector: sel,
            parts: StaticParts(vec![StaticPart::InheritZoneAbilities {
                zone,
                filter: Box::new(ef),
                scope,
            }]),
        },
        None,
    )?;
    Ok(true)
}

pub(crate) fn try_lower_inherited_keyword_family_effect(
    prev: &v2::Effect,
    kind: v2::KeywordKind,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let scope = match kind {
        v2::KeywordKind::Protection => {
            spellwake_engine::characteristics::InheritAbilityScope::ProtectionKeywords
        }
        v2::KeywordKind::Landwalk => {
            spellwake_engine::characteristics::InheritAbilityScope::LandwalkKeywords
        }
        _ => return Ok(false),
    };
    let (cond, subject, duration) = match prev {
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } if else_body.is_empty() && then_body.len() == 1 => match &then_body[0] {
            v2::Effect::MutateObject {
                subject,
                mutation: v2::ObjectMutation::GrantKeywords(_),
                duration,
            } => (condition, subject, duration),
            _ => return Ok(false),
        },
        _ => return Ok(false),
    };
    let Some((zone, ef)) = extract_donor_zone_and_filter_for_keyword_family(cond, ctx)? else {
        return Ok(false);
    };
    let sel = lower_subject_to_permanent_selector(subject, ctx)?;
    let dur = super::atoms::lower_duration_with_ctx(duration, ctx)?;
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::temporary_rule(
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector: sel,
                parts: StaticParts(vec![StaticPart::InheritZoneAbilities {
                    zone,
                    filter: Box::new(ef),
                    scope,
                }]),
            }),
            dur,
        ),
    )));
    Ok(true)
}

fn is_plain_snow_source_filter(flt: &v2::ObjectFilter) -> bool {
    flt.required_supertypes == AstSupertypeMask::SNOW
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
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
        && flt.predicates.is_empty()
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability
}

fn extract_zone_cast_rider_flags(
    on_cast_rider: Option<&[v2::Effect]>,
    any_player: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ZoneCastRiderFlags> {
    let mut flags = ZoneCastRiderFlags::default();
    let Some(rider) = on_cast_rider else {
        return Ok(flags);
    };
    if rider.is_empty() {
        return Ok(flags);
    }
    let mut trigger_effects: Vec<v2::Effect> = Vec::new();
    for eff in rider {
        let body: &[v2::Effect] = match eff {
            v2::Effect::BranchCondition {
                condition:
                    v2::ConditionExpr::PriorActionMatched {
                        action:
                            v2::PriorActionKind::CastThisWay | v2::PriorActionKind::PlayedOrCastThisWay,
                        filter,
                    },
                then_body,
                else_body,
            } if else_body.is_empty() && is_plain_spell_rider_filter(filter) => {
                then_body.as_slice()
            }
            v2::Effect::IfPrevious {
                succeeded: true,
                body,
            } => body.as_slice(),
            other => std::slice::from_ref(other),
        };
        match body {
            [
                v2::Effect::ApplyContinuous {
                    effect,
                    duration: v2::Duration::Instant,
                },
            ] if matches!(
                effect.as_ref(),
                v2::StaticAbility::AlternativeCost(costs) if is_pay_life_equal_to_mv_cost(costs)
            ) =>
            {
                flags.pay_life_mv = true;
            }
            [
                v2::Effect::MutatePlayer {
                    player: v2::PlayerRef::You,
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::SpendManaAsAnyType),
                    ..
                },
            ] => {
                flags.spend_any_color = true;
                flags.any_type = true;
            }
            [
                v2::Effect::ApplyReplacement {
                    replacement,
                    duration: v2::Duration::Instant | v2::Duration::UntilEndOfTurn,
                },
            ] if match replacement.as_ref() {
                v2::Replacement::Rule(v2::ReplacementRuleKind::LeaveBattlefieldExileInstead) => {
                    true
                }
                v2::Replacement::EventInstead {
                    event:
                        v2::TriggerEvent::ZoneChange {
                            to: Some(v2::ZoneKind::Graveyard),
                            ..
                        },
                    instead,
                } => matches!(
                    instead.as_slice(),
                    [v2::Effect::ZoneOp {
                        op: v2::ZoneOpKind::Exile { .. },
                        ..
                    }]
                ),
                _ => false,
            } =>
            {
                flags.exile_on_gy = true;
            }
            [
                v2::Effect::ApplyReplacement {
                    replacement,
                    duration: v2::Duration::Instant | v2::Duration::UntilEndOfTurn,
                },
            ] if matches!(
                replacement.as_ref(),
                v2::Replacement::EntersTapped { unless: None }
            ) =>
            {
                flags.enters_tapped = true;
            }
            [
                v2::Effect::ApplyReplacement {
                    replacement,
                    duration: v2::Duration::Instant | v2::Duration::UntilEndOfTurn,
                },
            ] if matches!(
                replacement.as_ref(),
                v2::Replacement::EntersWithCounters {
                    subject: Some(v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::It,
                    )),
                    ..
                }
            ) =>
            {
                let v2::Replacement::EntersWithCounters { kind, count, .. } = replacement.as_ref()
                else {
                    unreachable!()
                };
                let ek = lower_counter_kind(kind)?;
                let n = lower_value_const(count)
                    .and_then(|v| u8::try_from(v).ok())
                    .filter(|&v| v > 0)
                    .ok_or(LoweringError::Unsupported(
                        "v2:static-zone-cast-permission-ext",
                    ))?;
                if flags.entry_counter.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:static-zone-cast-permission-ext",
                    ));
                }
                flags.entry_counter = Some((ek, n));
            }
            [
                v2::Effect::MutateObject {
                    subject:
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent,
                        ),
                    mutation: v2::ObjectMutation::GrantKeywords(kws),
                    duration: v2::Duration::UntilEndOfTurn,
                },
            ] if kws.len() == 1
                && kws[0].kind == v2::KeywordKind::Haste
                && kws[0].param.is_none() =>
            {
                flags.grant_haste_eot = true;
            }
            other if !other.is_empty() => {
                trigger_effects.extend(other.iter().cloned());
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
        }
    }
    if !trigger_effects.is_empty() {
        let effs_to_lower: Vec<v2::Effect> = if any_player {
            trigger_effects
                .iter()
                .map(rewrite_cast_actor_to_you_in_effect)
                .collect()
        } else {
            trigger_effects
        };
        let lowered = crate::v2_lowering::effect::lower_effect_body(&effs_to_lower, ctx)
            .map_err(|_| LoweringError::Unsupported("v2:static-zone-cast-permission-ext"))?;
        if lowered.target != BodyTarget::None || lowered.references_target() {
            return Err(LoweringError::Unsupported(
                "v2:static-zone-cast-permission-ext",
            ));
        }
        flags.on_cast_trigger = Some(Box::new(lowered));
    }
    Ok(flags)
}

fn extract_gy_this_turn_from_among_filter(
    filter: Option<&v2::ObjectFilter>,
) -> Option<(v2::ObjectFilter, v2::ZoneRef, bool, bool, bool)> {
    if let Some((cleaned, zr)) = extract_put_into_gy_non_bf_filter(filter) {
        return Some((cleaned, zr, true, false, false));
    }
    let f = filter?;
    if let [v2::FilterPredicate::AnyOf(branches)] = f.predicates.as_slice()
        && branches.len() == 2
    {
        for (idx, branch) in branches.iter().enumerate() {
            if let Some((cleaned_b, zr, non_bf, milled, from_lib)) =
                extract_gy_this_turn_from_among_filter(Some(branch))
            {
                let mut new_branches = branches.clone();
                new_branches[idx] = cleaned_b;
                let mut outer = f.clone();
                outer.predicates = vec![v2::FilterPredicate::AnyOf(new_branches)];
                return Some((outer, zr, non_bf, milled, from_lib));
            }
        }
    }
    let [
        v2::FilterPredicate::AnyOf(branches),
        v2::FilterPredicate::AmongPriorCards,
    ] = f.predicates.as_slice()
    else {
        return None;
    };
    let [branch] = branches.as_slice() else {
        return None;
    };
    let [
        zr @ v2::ZoneRef {
            zone: v2::ZoneKind::Graveyard,
            owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
        },
    ] = branch.zones.as_slice()
    else {
        return None;
    };
    if branch.predicates.as_slice() == [v2::FilterPredicate::MilledThisTurn] {
        let mut cleaned = f.clone();
        cleaned.predicates.clear();
        return Some((cleaned, *zr, false, true, false));
    }
    if branch.predicates.is_empty()
        && branch.flags.contains(v2::FilterFlags::DIED_THIS_TURN)
        && branch.flags.contains(v2::FilterFlags::NOT_ON_BATTLEFIELD)
    {
        let mut cleaned = f.clone();
        cleaned.predicates.clear();
        return Some((cleaned, *zr, false, false, true));
    }
    None
}

fn filter_has_gy_this_turn_marker(f: &v2::ObjectFilter) -> bool {
    let direct = f
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::MilledThisTurn))
        || f.predicates.iter().any(|p| {
            matches!(p, v2::FilterPredicate::Exclude(excl) if is_battlefield_died_this_turn_subject(excl))
        })
        || (f.flags.contains(v2::FilterFlags::DIED_THIS_TURN)
            && f.flags.contains(v2::FilterFlags::NOT_ON_BATTLEFIELD));
    if direct {
        return true;
    }
    if let [v2::FilterPredicate::AnyOf(branches)] = f.predicates.as_slice() {
        return branches.iter().any(filter_has_gy_this_turn_marker);
    }
    false
}

// Internal lowering builder threading orthogonal zone-cast IR fields.
#[allow(clippy::too_many_arguments)]
fn build_zone_cast_ext_spec(
    player: v2::PlayerRef,
    filter: Option<&v2::ObjectFilter>,
    zones: &[(v2::ZoneRef, bool)],
    mode: &v2::CastPermissionMode,
    spend_as_any_color: bool,
    snow_mana_as_any_color: bool,
    rider_flags: &ZoneCastRiderFlags,
    put_into_gy_this_turn_non_bf: bool,
    mut milled_this_turn: bool,
    mut from_library_this_turn: bool,
    condition: Option<&v2::ConditionExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(ZoneCastPermissionSpec, bool)> {
    let pay_life_from_rider = rider_flags.pay_life_mv;
    let (any_player, active_player_turn) = match player {
        v2::PlayerRef::You => (false, false),
        v2::PlayerRef::ActivePlayer => (true, true),
        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer | v2::PlayerRef::ThatPlayer => {
            (true, false)
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:static-zone-cast-permission-ext",
            ));
        }
    };
    if zones.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:static-zone-cast-permission-ext",
        ));
    }
    let mut alt_cost = CastPermissionAltCost::None;
    let (
        mode_top,
        lands,
        spells,
        once_each_turn,
        without_paying_mana_cost,
        pay_life_equal_to_mv,
        additional_cost,
    ) = match mode {
        v2::CastPermissionMode::PlayFromZone {
            top_only,
            lands,
            spells,
        } => (
            *top_only,
            *lands,
            *spells,
            false,
            false,
            pay_life_from_rider,
            None,
        ),
        v2::CastPermissionMode::CastFromZone => {
            (false, false, true, false, false, pay_life_from_rider, None)
        }
        v2::CastPermissionMode::WithoutPaying => {
            if pay_life_from_rider {
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
            (false, false, true, false, true, false, None)
        }
        v2::CastPermissionMode::OncePerTurn { free, alt_cost } => {
            if let Some(costs) = alt_cost {
                if *free {
                    return Err(LoweringError::Unsupported(
                        "v2:static-zone-cast-permission-ext",
                    ));
                }
                if is_pay_life_equal_to_mv_cost(costs) {
                    (false, false, true, true, false, true, None)
                } else if let [single] = costs.as_slice()
                    && !matches!(single, v2::Cost::Mana(_))
                {
                    let extra = lower_extra_cost_atom(single, ctx)?;
                    (
                        false,
                        false,
                        true,
                        true,
                        false,
                        pay_life_from_rider,
                        Some(Box::new(extra)),
                    )
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:static-zone-cast-permission-ext",
                    ));
                }
            } else {
                (
                    false,
                    false,
                    true,
                    true,
                    *free,
                    pay_life_from_rider && !*free,
                    None,
                )
            }
        }
        v2::CastPermissionMode::AlternativeCost(costs) => {
            if is_pay_life_equal_to_mv_cost(costs) {
                alt_cost = CastPermissionAltCost::PayLifeEqualToManaValue;
                (false, false, true, false, false, true, None)
            } else if let [v2::Cost::Mana(mc)] = costs.as_slice() {
                let mana = lower_v2_fixed_mana_cost(mc)?;
                alt_cost = if mana.total() == RulesInteger::from(0) {
                    CastPermissionAltCost::Free
                } else {
                    CastPermissionAltCost::Mana(mana)
                };
                (false, false, true, false, false, pay_life_from_rider, None)
            } else if let [single] = costs.as_slice()
                && !matches!(single, v2::Cost::Mana(_))
            {
                let extra = lower_extra_cost_atom(single, ctx)?;
                (
                    false,
                    false,
                    true,
                    false,
                    false,
                    pay_life_from_rider,
                    Some(Box::new(extra)),
                )
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
        }
        v2::CastPermissionMode::AsThoughFlash { .. } | v2::CastPermissionMode::FirstSpellFree => {
            return Err(LoweringError::Unsupported(
                "v2:static-zone-cast-permission-ext",
            ));
        }
    };
    if !lands && !spells {
        return Err(LoweringError::Unsupported(
            "v2:static-zone-cast-permission-ext",
        ));
    }

    let mut engine_zones = Vec::with_capacity(zones.len());
    let mut required_owner: Option<ControllerRelation> = None;
    for &(zr, z_top) in zones {
        let eff_top = z_top || mode_top;
        let (ez, zone_owner_req) = match (zr.zone, zr.owner, eff_top) {
            (v2::ZoneKind::Hand, v2::ZoneOwner::You | v2::ZoneOwner::Default, false) => {
                (CastPermissionZone::Hand, Some(ControllerRelation::OwnerYou))
            }
            (v2::ZoneKind::Graveyard, v2::ZoneOwner::You | v2::ZoneOwner::Default, false) => (
                CastPermissionZone::Graveyard,
                Some(ControllerRelation::OwnerYou),
            ),
            (
                v2::ZoneKind::Graveyard,
                v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents,
                false,
            ) => (
                CastPermissionZone::Graveyard,
                Some(ControllerRelation::OwnerOpponent),
            ),
            (v2::ZoneKind::Graveyard, v2::ZoneOwner::Any | v2::ZoneOwner::All, false) => {
                (CastPermissionZone::Graveyard, None)
            }
            (v2::ZoneKind::Library, v2::ZoneOwner::You | v2::ZoneOwner::Default, true) => (
                CastPermissionZone::LibraryTop,
                Some(ControllerRelation::OwnerYou),
            ),
            (
                v2::ZoneKind::Exile,
                v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All,
                false,
            ) => (CastPermissionZone::Exile, None),
            (v2::ZoneKind::Exile, v2::ZoneOwner::You, false) => (
                CastPermissionZone::Exile,
                Some(ControllerRelation::OwnerYou),
            ),
            (v2::ZoneKind::Exile, v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents, false) => (
                CastPermissionZone::Exile,
                Some(ControllerRelation::OwnerOpponent),
            ),
            (v2::ZoneKind::CommandZone, v2::ZoneOwner::You | v2::ZoneOwner::Default, false) => (
                CastPermissionZone::Command,
                Some(ControllerRelation::OwnerYou),
            ),
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
        };
        if let Some(req) = zone_owner_req {
            if let Some(prev) = required_owner
                && prev != req
            {
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
            required_owner = Some(req);
        }
        if !engine_zones.contains(&ez) {
            engine_zones.push(ez);
        }
    }

    let mut cleaned = filter.cloned().unwrap_or_default();
    let mut lands = lands;
    let mut put_into_gy_this_turn_non_bf = put_into_gy_this_turn_non_bf;
    let linked_to_source = cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF);
    if linked_to_source {
        cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
    }
    let has_exile = engine_zones.contains(&CastPermissionZone::Exile);
    let has_graveyard = engine_zones.contains(&CastPermissionZone::Graveyard);
    let exiled_this_turn = has_exile && cleaned.flags.contains(v2::FilterFlags::ENTERED_THIS_TURN);
    if exiled_this_turn {
        cleaned.flags.0 &= !v2::FilterFlags::ENTERED_THIS_TURN.0;
    }
    if has_graveyard {
        strip_gy_this_turn_from_filter(
            &mut cleaned,
            &mut put_into_gy_this_turn_non_bf,
            &mut milled_this_turn,
            &mut from_library_this_turn,
        );
        if let [v2::FilterPredicate::AnyOf(branches)] = cleaned.predicates.as_mut_slice() {
            for b in branches.iter_mut() {
                strip_gy_this_turn_from_filter(
                    b,
                    &mut put_into_gy_this_turn_non_bf,
                    &mut milled_this_turn,
                    &mut from_library_this_turn,
                );
            }
        }
    }
    // Normalize `AnyOf([land_branch, spell_branch])` (e.g. "a historic land or a historic spell",
    // "a land or a permanent spell") so `lands_allowed = true` and the shared card filter lowers.
    if !lands
        && spells
        && let [v2::FilterPredicate::AnyOf(branches)] = cleaned.predicates.as_slice()
        && let Some(merged_flt) = merge_land_or_spell_any_of(&cleaned, branches)
    {
        cleaned = merged_flt;
        lands = true;
    }

    // Extract a single dynamic `mana value <= <world ValueExpr>` bound (e.g. Maralen, Fae Ascendant).
    let mut max_mv: Option<Box<EngineValueExpr>> = None;
    let mut dyn_bound_idx: Option<usize> = None;
    for (idx, sb) in cleaned.stat_bounds.iter().enumerate() {
        if sb.stat == StatKind::ManaValue
            && sb.op == spellwake_oracle_compiler::ast::CompareOp::Le
            && !matches!(sb.value.as_ref(), v2::ValueExpr::Const(_))
        {
            if dyn_bound_idx.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
            dyn_bound_idx = Some(idx);
        }
    }
    if let Some(idx) = dyn_bound_idx {
        let sb = cleaned.stat_bounds.remove(idx);
        let ve = lower_cost_scale_value_expr(&sb.value, ctx)?;
        if !ve.is_world_evaluable() {
            return Err(LoweringError::Unsupported(
                "v2:static-zone-cast-permission-ext",
            ));
        }
        max_mv = Some(Box::new(ve));
    }

    if let Some(req_owner) = required_owner {
        if let Some(existing) = cleaned.owner {
            let compat = match req_owner {
                ControllerRelation::OwnerYou => matches!(
                    existing,
                    ControllerRelation::You | ControllerRelation::OwnerYou
                ),
                ControllerRelation::OwnerOpponent => matches!(
                    existing,
                    ControllerRelation::Opponent
                        | ControllerRelation::Opponents
                        | ControllerRelation::OwnerOpponent
                ),
                _ => existing == req_owner,
            };
            if !compat {
                return Err(LoweringError::Unsupported(
                    "v2:static-zone-cast-permission-ext",
                ));
            }
        } else {
            cleaned.owner = Some(req_owner);
        }
    }

    if lands && !spells {
        if cleaned.any_spell {
            return Err(LoweringError::Unsupported(
                "v2:static-zone-cast-permission-ext",
            ));
        }
        cleaned.all_types = cleaned.all_types.union(AstCardTypeMask::LAND);
    }

    let ef = lower_object_filter(&cleaned, ctx)?;
    let own_turn_only = active_player_turn
        || match condition {
            Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)) if !any_player => true,
            Some(v2::ConditionExpr::Flag(
                v2::ConditionFlag::IsTheirTurn | v2::ConditionFlag::IsYourTurn,
            )) if any_player => true,
            _ => false,
        };

    Ok((
        ZoneCastPermissionSpec {
            zones: engine_zones,
            filter: Box::new(ef),
            lands_allowed: lands,
            once_each_turn,
            own_turn_only,
            without_paying_mana_cost,
            pay_life_equal_to_mv,
            spend_mana_as_any_color: spend_as_any_color,
            linked_to_source,
            exiled_this_turn,
            additional_cost,
            max_mv,
            enters_tapped: rider_flags.enters_tapped,
            entry_counter: rider_flags.entry_counter,
            grant_haste_eot: rider_flags.grant_haste_eot,
            put_into_gy_this_turn_non_bf,
            milled_this_turn,
            from_library_this_turn,
            any_player,
            snow_mana_as_any_color,
            on_cast_trigger: rider_flags.on_cast_trigger.clone(),
            alt_cost: if matches!(alt_cost, CastPermissionAltCost::None) {
                if without_paying_mana_cost {
                    CastPermissionAltCost::Free
                } else if pay_life_equal_to_mv {
                    CastPermissionAltCost::PayLifeEqualToManaValue
                } else {
                    CastPermissionAltCost::None
                }
            } else {
                alt_cost
            },
            enters_with_counter: rider_flags.entry_counter.map(|(k, _)| k),
            exile_on_gy: rider_flags.exile_on_gy,
            any_type: rider_flags.any_type,
            bound_zone_owner: false,
            plot_from_zone: false,
            grant_plot_equal_to_mana_cost: false,
            per_permanent_type_each_turn: false,
        },
        own_turn_only,
    ))
}

#[derive(Default)]
struct ZoneCastRiderFlags {
    pay_life_mv: bool,
    spend_any_color: bool,
    any_type: bool,
    enters_tapped: bool,
    entry_counter: Option<(EngineCounterKind, u8)>,
    exile_on_gy: bool,
    grant_haste_eot: bool,
    on_cast_trigger: Option<Box<ExecutableBody>>,
}

impl ZoneCastRiderFlags {
    fn has_ext_rider(&self) -> bool {
        self.pay_life_mv
            || self.any_type
            || self.enters_tapped
            || self.entry_counter.is_some()
            || self.exile_on_gy
            || self.grant_haste_eot
            || self.on_cast_trigger.is_some()
    }
}

fn rewrite_cast_actor_to_you_in_effect(eff: &v2::Effect) -> v2::Effect {
    match eff {
        v2::Effect::ZoneOp {
            actor,
            op,
            subject,
            from,
            to,
            modifiers,
            except,
            count,
        } => v2::Effect::ZoneOp {
            actor: match actor {
                v2::PlayerRef::ThatPlayer | v2::PlayerRef::ActivePlayer => v2::PlayerRef::You,
                other => *other,
            },
            op: op.clone(),
            subject: rewrite_cast_actor_to_you_in_subject(subject),
            from: from
                .iter()
                .copied()
                .map(rewrite_cast_actor_to_you_in_zone)
                .collect(),
            to: to.clone().map(|mut d| {
                if d.owner == v2::ZoneOwner::ThatPlayer {
                    d.owner = v2::ZoneOwner::You;
                }
                if d.under_control == Some(v2::ZoneOwner::ThatPlayer) {
                    d.under_control = Some(v2::ZoneOwner::You);
                }
                d
            }),
            modifiers: modifiers.clone(),
            except: except.clone(),
            count: count.clone(),
        },
        other => other.clone(),
    }
}

fn is_plain_spell_rider_filter(flt: &v2::ObjectFilter) -> bool {
    let type_ok = flt.all_types.is_empty()
        && (flt.any_types.is_empty() || flt.any_types == AstCardTypeMask::CREATURE);
    type_ok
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
        && flt.predicates.is_empty()
        && !flt.is_ability
}

fn extract_put_into_gy_non_bf_filter(
    filter: Option<&v2::ObjectFilter>,
) -> Option<(v2::ObjectFilter, v2::ZoneRef)> {
    let f = filter?;
    let [
        v2::FilterPredicate::AnyOf(branches),
        v2::FilterPredicate::AmongPriorCards,
    ] = f.predicates.as_slice()
    else {
        return None;
    };
    let [branch] = branches.as_slice() else {
        return None;
    };
    let [
        zr @ v2::ZoneRef {
            zone: v2::ZoneKind::Graveyard,
            owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
        },
    ] = branch.zones.as_slice()
    else {
        return None;
    };
    let [v2::FilterPredicate::Exclude(excl)] = branch.predicates.as_slice() else {
        return None;
    };
    let v2::SubjectRef::Group(excl_flt) = excl.as_ref() else {
        return None;
    };
    if matches!(
        excl_flt.zones.as_slice(),
        [v2::ZoneRef {
            zone: v2::ZoneKind::Battlefield,
            ..
        }]
    ) && (excl_flt.flags.contains(v2::FilterFlags::ENTERED_THIS_TURN)
        || excl_flt.flags.contains(v2::FilterFlags::DIED_THIS_TURN))
    {
        let mut cleaned = f.clone();
        cleaned.predicates.clear();
        return Some((cleaned, *zr));
    }
    None
}

fn is_battlefield_died_this_turn_subject(subj: &v2::SubjectRef) -> bool {
    let v2::SubjectRef::Group(excl_flt) = subj else {
        return false;
    };
    matches!(
        excl_flt.zones.as_slice(),
        [v2::ZoneRef {
            zone: v2::ZoneKind::Battlefield,
            ..
        }]
    ) && (excl_flt.flags.contains(v2::FilterFlags::ENTERED_THIS_TURN)
        || excl_flt.flags.contains(v2::FilterFlags::DIED_THIS_TURN))
}

fn strip_gy_this_turn_from_filter(
    flt: &mut v2::ObjectFilter,
    put_into_gy_this_turn_non_bf: &mut bool,
    milled_this_turn: &mut bool,
    from_library_this_turn: &mut bool,
) {
    let mut kept_preds = Vec::with_capacity(flt.predicates.len());
    for pred in flt.predicates.drain(..) {
        match pred {
            v2::FilterPredicate::MilledThisTurn => {
                *milled_this_turn = true;
            }
            v2::FilterPredicate::Exclude(ref excl)
                if is_battlefield_died_this_turn_subject(excl) =>
            {
                *put_into_gy_this_turn_non_bf = true;
            }
            other => kept_preds.push(other),
        }
    }
    flt.predicates = kept_preds;
    if flt.flags.contains(v2::FilterFlags::DIED_THIS_TURN)
        && flt.flags.contains(v2::FilterFlags::NOT_ON_BATTLEFIELD)
    {
        flt.flags.0 &= !(v2::FilterFlags::DIED_THIS_TURN.0 | v2::FilterFlags::NOT_ON_BATTLEFIELD.0);
        *from_library_this_turn = true;
    }
    if *milled_this_turn || *from_library_this_turn || *put_into_gy_this_turn_non_bf {
        flt.predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
    }
}

fn merge_land_or_spell_any_of(
    outer: &v2::ObjectFilter,
    branches: &[v2::ObjectFilter],
) -> Option<v2::ObjectFilter> {
    let [a, b] = branches else {
        return None;
    };
    let is_land_branch = |f: &v2::ObjectFilter| {
        (f.all_types == AstCardTypeMask::LAND && f.any_types.is_empty())
            || (f.all_types.is_empty() && f.any_types == AstCardTypeMask::LAND)
    };
    let (land_b, spell_b) = if is_land_branch(a) && !is_land_branch(b) {
        (a, b)
    } else if is_land_branch(b) && !is_land_branch(a) {
        (b, a)
    } else {
        return None;
    };
    let mut norm_land = land_b.clone();
    norm_land.all_types = AstCardTypeMask::EMPTY;
    norm_land.any_types = AstCardTypeMask::EMPTY;
    norm_land.any_permanent = false;
    norm_land.any_spell = false;

    let mut norm_spell = spell_b.clone();
    let perm_nonland = AstCardTypeMask(AstCardTypeMask::PERMANENT.0 & !AstCardTypeMask::LAND.0);
    let instant_sorcery = AstCardTypeMask::INSTANT.union(AstCardTypeMask::SORCERY);
    let spell_is_permanent_only = norm_spell.any_permanent
        || norm_spell.any_types == AstCardTypeMask::PERMANENT
        || norm_spell.any_types == perm_nonland
        || norm_spell.forbidden_types == instant_sorcery;
    if norm_spell.any_types == AstCardTypeMask::PERMANENT || norm_spell.any_types == perm_nonland {
        norm_spell.any_types = AstCardTypeMask::EMPTY;
    }
    if norm_spell.forbidden_types == instant_sorcery {
        norm_spell.forbidden_types = AstCardTypeMask::EMPTY;
    }
    norm_spell.any_permanent = false;
    norm_spell.any_spell = false;
    if norm_land != norm_spell {
        return None;
    }
    let mut merged = outer.clone();
    merged.predicates.clear();
    merged.flags = merged.flags.union(norm_land.flags);
    merged.required_supertypes = merged
        .required_supertypes
        .union(norm_land.required_supertypes);
    merged.forbidden_supertypes = merged
        .forbidden_supertypes
        .union(norm_land.forbidden_supertypes);
    merged.forbidden_types = merged.forbidden_types.union(norm_land.forbidden_types);
    merged.any_colors = merged.any_colors.union(norm_land.any_colors);
    merged.forbidden_colors = merged.forbidden_colors.union(norm_land.forbidden_colors);
    if spell_is_permanent_only {
        merged.any_permanent = true;
    }
    Some(merged)
}

fn rewrite_cast_actor_to_you_in_zone(zr: v2::ZoneRef) -> v2::ZoneRef {
    v2::ZoneRef {
        zone: zr.zone,
        owner: match zr.owner {
            v2::ZoneOwner::ThatPlayer => v2::ZoneOwner::You,
            other => other,
        },
    }
}

fn rewrite_cast_actor_to_you_in_subject(subj: &v2::SubjectRef) -> v2::SubjectRef {
    match subj {
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer | v2::PlayerRef::ActivePlayer) => {
            v2::SubjectRef::Player(v2::PlayerRef::You)
        }
        v2::SubjectRef::TopCardOf(zr) => {
            v2::SubjectRef::TopCardOf(rewrite_cast_actor_to_you_in_zone(*zr))
        }
        v2::SubjectRef::BottomCardOf(zr) => {
            v2::SubjectRef::BottomCardOf(rewrite_cast_actor_to_you_in_zone(*zr))
        }
        v2::SubjectRef::Group(f) => {
            v2::SubjectRef::Group(Box::new(rewrite_cast_actor_to_you_in_filter(f)))
        }
        v2::SubjectRef::All(f) => {
            v2::SubjectRef::All(Box::new(rewrite_cast_actor_to_you_in_filter(f)))
        }
        v2::SubjectRef::Each(f) => {
            v2::SubjectRef::Each(Box::new(rewrite_cast_actor_to_you_in_filter(f)))
        }
        other => other.clone(),
    }
}

fn rewrite_cast_actor_to_you_in_filter(flt: &v2::ObjectFilter) -> v2::ObjectFilter {
    let mut out = flt.clone();
    if matches!(
        out.controller,
        Some(ControllerRelation::ThatPlayer | ControllerRelation::ActivePlayer)
    ) {
        out.controller = Some(ControllerRelation::You);
    }
    if matches!(
        out.owner,
        Some(
            ControllerRelation::ThatPlayer
                | ControllerRelation::OwnerThatPlayer
                | ControllerRelation::ActivePlayer
        )
    ) {
        out.owner = Some(ControllerRelation::OwnerYou);
    }
    out.zones = out
        .zones
        .into_iter()
        .map(rewrite_cast_actor_to_you_in_zone)
        .collect();
    out
}

fn try_lower_granted_spell_keyword(
    kw: &v2::KeywordSpec,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<GrantedSpellKeyword>> {
    match kw.kind {
        v2::KeywordKind::Flashback => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Flashback(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Flashback(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Harmonize => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Harmonize(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Harmonize(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Escape => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => {
                let (cost, exile) = extract_escape_cost_for_grant(costs)?;
                Ok(Some(GrantedSpellKeyword::Escape { cost, exile }))
            }
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Encore => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Encore(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Encore(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Undaunted => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Undaunted)),
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Storm => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Storm)),
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Cascade => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Cascade(NonZeroU8::MIN))),
            Some(v2::KeywordParam::Number(n)) => {
                let nz = u8::try_from(*n)
                    .ok()
                    .and_then(NonZeroU8::new)
                    .ok_or(LoweringError::Unsupported("v2:keyword:parameterized"))?;
                Ok(Some(GrantedSpellKeyword::Cascade(nz)))
            }
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Replicate => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Replicate(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Replicate(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Affinity => match &kw.param {
            Some(v2::KeywordParam::Filter(flt)) => {
                let ef = lower_object_filter(flt, ctx)?;
                Ok(Some(GrantedSpellKeyword::Affinity(ef)))
            }
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Riot => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Riot)),
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::ReadAhead => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::ReadAhead)),
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Blitz => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Blitz(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Blitz(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Dash => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Dash(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Dash(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Prowl => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Prowl(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Freerunning => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Freerunning(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Ninjutsu => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Ninjutsu(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Cycling => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Cycling(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Dredge => match &kw.param {
            Some(v2::KeywordParam::Number(n)) if *n > 0 => {
                let qty = u8::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:keyword:parameterized"))?;
                Ok(Some(GrantedSpellKeyword::Dredge(qty)))
            }
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Suspend => match &kw.param {
            Some(v2::KeywordParam::NumberAndCost(time, costs)) if *time > 0 => {
                let t = u8::try_from(*time)
                    .map_err(|_| LoweringError::Unsupported("v2:keyword:parameterized"))?;
                let cost = match extract_single_fixed_mana_cost(costs) {
                    Some(res) => res?,
                    None => return Err(LoweringError::Unsupported("v2:keyword:parameterized")),
                };
                Ok(Some(GrantedSpellKeyword::Suspend { time: t, cost }))
            }
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Conspire => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Conspire)),
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Demonstrate => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Demonstrate)),
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Assist => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Assist)),
            Some(_) => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Casualty => match &kw.param {
            Some(v2::KeywordParam::Number(n)) if *n > 0 => {
                let qty = u8::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:keyword:parameterized"))?;
                Ok(Some(GrantedSpellKeyword::Casualty(qty)))
            }
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Warp => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Warp(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Evoke => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Evoke(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Emerge => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::EmergeEqualToManaCost)),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Emerge(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Embalm => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Embalm(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Embalm(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Offspring => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Offspring(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::WebSlinging => match &kw.param {
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::WebSlinging(res?))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Ripple => match &kw.param {
            Some(v2::KeywordParam::Number(n)) if *n > 0 => {
                let qty = u8::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:keyword:parameterized"))?;
                Ok(Some(GrantedSpellKeyword::Ripple(qty)))
            }
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Miracle => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Miracle(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Miracle(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Scavenge => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::ScavengeEqualToManaCost)),
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Madness => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::MadnessEqualToManaCost)),
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Mayhem => match &kw.param {
            None => Ok(Some(GrantedSpellKeyword::Mayhem(None))),
            Some(v2::KeywordParam::Cost(costs)) => match extract_single_fixed_mana_cost(costs) {
                Some(res) => Ok(Some(GrantedSpellKeyword::Mayhem(Some(res?)))),
                None => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
            },
            _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        },
        v2::KeywordKind::Flying
        | v2::KeywordKind::FirstStrike
        | v2::KeywordKind::DoubleStrike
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
        | v2::KeywordKind::Ward
        | v2::KeywordKind::Equip
        | v2::KeywordKind::Kicker
        | v2::KeywordKind::Multikicker
        | v2::KeywordKind::Spree
        | v2::KeywordKind::Protection
        | v2::KeywordKind::Enchant
        | v2::KeywordKind::Toxic
        | v2::KeywordKind::Afflict
        | v2::KeywordKind::Annihilator
        | v2::KeywordKind::Convoke
        | v2::KeywordKind::Delve
        | v2::KeywordKind::Prowess
        | v2::KeywordKind::Wither
        | v2::KeywordKind::Infect
        | v2::KeywordKind::Undying
        | v2::KeywordKind::Persist
        | v2::KeywordKind::Exalted
        | v2::KeywordKind::Extort
        | v2::KeywordKind::Fear
        | v2::KeywordKind::Intimidate
        | v2::KeywordKind::Skulk
        | v2::KeywordKind::Shadow
        | v2::KeywordKind::Horsemanship
        | v2::KeywordKind::Flanking
        | v2::KeywordKind::Banding
        | v2::KeywordKind::Changeling
        | v2::KeywordKind::Devoid
        | v2::KeywordKind::SplitSecond
        | v2::KeywordKind::Rebound
        | v2::KeywordKind::Retrace
        | v2::KeywordKind::Buyback
        | v2::KeywordKind::Entwine
        | v2::KeywordKind::Overload
        | v2::KeywordKind::Foretell
        | v2::KeywordKind::Plot
        | v2::KeywordKind::Unearth
        | v2::KeywordKind::Bestow
        | v2::KeywordKind::Morph
        | v2::KeywordKind::Disguise
        | v2::KeywordKind::Crew
        | v2::KeywordKind::Saddle
        | v2::KeywordKind::Station
        | v2::KeywordKind::Partner
        | v2::KeywordKind::Companion
        | v2::KeywordKind::Fuse
        | v2::KeywordKind::Plainswalk
        | v2::KeywordKind::Islandwalk
        | v2::KeywordKind::Swampwalk
        | v2::KeywordKind::Mountainwalk
        | v2::KeywordKind::Forestwalk
        | v2::KeywordKind::Landwalk
        | v2::KeywordKind::CumulativeUpkeep
        | v2::KeywordKind::Echo
        | v2::KeywordKind::Megamorph
        | v2::KeywordKind::Vanishing
        | v2::KeywordKind::Fading
        | v2::KeywordKind::Soulbond
        | v2::KeywordKind::Evolve
        | v2::KeywordKind::Outlast
        | v2::KeywordKind::Exploit
        | v2::KeywordKind::Renown
        | v2::KeywordKind::Awaken
        | v2::KeywordKind::Surge
        | v2::KeywordKind::Escalate
        | v2::KeywordKind::Fabricate
        | v2::KeywordKind::Improvise
        | v2::KeywordKind::Aftermath
        | v2::KeywordKind::Eternalize
        | v2::KeywordKind::Ascend
        | v2::KeywordKind::JumpStart
        | v2::KeywordKind::Mentor
        | v2::KeywordKind::Spectacle
        | v2::KeywordKind::Afterlife
        | v2::KeywordKind::Mutate
        | v2::KeywordKind::Boast
        | v2::KeywordKind::Disturb
        | v2::KeywordKind::Decayed
        | v2::KeywordKind::Daybound
        | v2::KeywordKind::Nightbound
        | v2::KeywordKind::Cleave
        | v2::KeywordKind::Training
        | v2::KeywordKind::Reconfigure
        | v2::KeywordKind::Compleated
        | v2::KeywordKind::Myriad
        | v2::KeywordKind::Enlist
        | v2::KeywordKind::Squad
        | v2::KeywordKind::Prototype
        | v2::KeywordKind::ForMirrodin
        | v2::KeywordKind::Backup
        | v2::KeywordKind::Bargain
        | v2::KeywordKind::Craft
        | v2::KeywordKind::Impending
        | v2::KeywordKind::StartYourEngines
        | v2::KeywordKind::Mobilize
        | v2::KeywordKind::Phasing
        | v2::KeywordKind::Rampage
        | v2::KeywordKind::Bushido
        | v2::KeywordKind::Modular
        | v2::KeywordKind::Sunburst
        | v2::KeywordKind::Bloodthirst
        | v2::KeywordKind::Graft
        | v2::KeywordKind::Recover
        | v2::KeywordKind::Frenzy
        | v2::KeywordKind::Absorb
        | v2::KeywordKind::AuraSwap
        | v2::KeywordKind::Fortify
        | v2::KeywordKind::Gravestorm
        | v2::KeywordKind::Poisonous
        | v2::KeywordKind::Transfigure
        | v2::KeywordKind::Champion
        | v2::KeywordKind::Hideaway
        | v2::KeywordKind::Reinforce
        | v2::KeywordKind::Devour
        | v2::KeywordKind::LevelUp
        | v2::KeywordKind::UmbraArmor
        | v2::KeywordKind::BattleCry
        | v2::KeywordKind::LivingWeapon
        | v2::KeywordKind::Unleash
        | v2::KeywordKind::Cipher
        | v2::KeywordKind::Tribute
        | v2::KeywordKind::Dethrone
        | v2::KeywordKind::HiddenAgenda
        | v2::KeywordKind::Melee
        | v2::KeywordKind::Ingest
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
        | v2::KeywordKind::Sneak
        | v2::KeywordKind::Teamwork
        | v2::KeywordKind::Amplify
        | v2::KeywordKind::Gift
        | v2::KeywordKind::Provoke
        | v2::KeywordKind::Transmute
        | v2::KeywordKind::Increment
        | v2::KeywordKind::Paradigm
        | v2::KeywordKind::Offering
        | v2::KeywordKind::Haunt
        | v2::KeywordKind::Storied
        | v2::KeywordKind::Tiered
        | v2::KeywordKind::Epic
        | v2::KeywordKind::StickerKicker
        | v2::KeywordKind::SpaceSculptor
        | v2::KeywordKind::BandsWithOther => Ok(None),
    }
}

fn extract_single_fixed_mana_cost(costs: &[v2::Cost]) -> Option<LowerResult<ManaCost>> {
    match costs {
        [v2::Cost::Mana(mc)] => Some(lower_v2_fixed_mana_cost(mc)),
        _ => None,
    }
}

pub(crate) fn extract_escape_cost_for_grant(costs: &[v2::Cost]) -> LowerResult<(ManaCost, u8)> {
    let mut mana: Option<ManaCost> = None;
    let mut exile: Option<u8> = None;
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
                let qty = u8::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:keyword:parameterized"))?;
                exile = Some(qty);
            }
            _ => return Err(LoweringError::Unsupported("v2:keyword:parameterized")),
        }
    }
    match (mana, exile) {
        (Some(cost), Some(exile)) => Ok((cost, exile)),
        _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
    }
}

fn lower_non_battlefield_spell_grant_target(
    subject: &v2::SubjectRef,
    zone_scope: SelectorZoneScope,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(bool, SpellFilter)> {
    let (any_player, cast_zone) = match zone_scope {
        SelectorZoneScope::NonBattlefield(
            spellwake_engine::characteristics::OwnerSelector::SourceController,
        ) => (false, SpellCastZoneFilter::Any),
        SelectorZoneScope::Stack(_)
        | SelectorZoneScope::NonBattlefield(_)
        | SelectorZoneScope::MultiZone { .. } => {
            return Err(LoweringError::Unsupported("v2:static:zone-scope"));
        }
        SelectorZoneScope::Graveyard(ControllerSelector::SourceController) => {
            (false, SpellCastZoneFilter::Graveyard)
        }
        SelectorZoneScope::Graveyard(ControllerSelector::Any) => {
            (true, SpellCastZoneFilter::Graveyard)
        }
        SelectorZoneScope::Hand(ControllerSelector::SourceController) => {
            (false, SpellCastZoneFilter::Hand)
        }
        SelectorZoneScope::Hand(ControllerSelector::Any) => (true, SpellCastZoneFilter::Hand),
        SelectorZoneScope::Library(ControllerSelector::SourceController) => {
            (false, SpellCastZoneFilter::OwnLibrary)
        }
        SelectorZoneScope::Exile(ControllerSelector::SourceController) => {
            (false, SpellCastZoneFilter::Exile)
        }
        SelectorZoneScope::Exile(ControllerSelector::Any) => (true, SpellCastZoneFilter::Exile),
        SelectorZoneScope::Battlefield
        | SelectorZoneScope::Hand(_)
        | SelectorZoneScope::Graveyard(_)
        | SelectorZoneScope::Library(_)
        | SelectorZoneScope::Exile(_) => {
            return Err(LoweringError::Unsupported(
                "v2:selector:non-battlefield-zone",
            ));
        }
    };
    let (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)) = subject
    else {
        return Err(LoweringError::Unsupported(
            "v2:selector:non-battlefield-zone",
        ));
    };
    if matches!(
        f.controller,
        Some(ControllerRelation::Opponent | ControllerRelation::Opponents)
    ) || matches!(
        f.owner,
        Some(
            ControllerRelation::Opponent
                | ControllerRelation::Opponents
                | ControllerRelation::OwnerOpponent
        )
    ) {
        return Err(LoweringError::Unsupported(
            "v2:selector:non-battlefield-zone",
        ));
    }
    let mut stripped = f.as_ref().clone();
    stripped.zones.clear();
    stripped.owner = None;
    stripped.controller = None;
    stripped.flags = v2::FilterFlags(stripped.flags.0 & !v2::FilterFlags::NOT_ON_BATTLEFIELD.0);
    let mut matching = lower_spell_filter(&stripped, ctx)?;
    if matching.cast_zone != SpellCastZoneFilter::Any && matching.cast_zone != cast_zone {
        return Err(LoweringError::Unsupported(
            "v2:selector:non-battlefield-zone",
        ));
    }
    matching.cast_zone = cast_zone;
    Ok((any_player, matching))
}

fn lower_opt_player_scoped_static_cond(
    cond: Option<&v2::ConditionExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(
    Option<spellwake_engine::toolbox::ConditionExpr>,
    Option<Box<spellwake_engine::program::ResolutionCondition>>,
)> {
    let Some(c) = cond else {
        return Ok((None, None));
    };
    match lower_opt_static_cond(Some(c), ctx) {
        Ok(world_cond) => Ok((world_cond, None)),
        Err(LoweringError::Unsupported("v2:static-cond:not-world-evaluable")) => {
            let prev = ctx.last_player_target;
            ctx.last_player_target = Some(ResolvingPlayer::UniqueRelatedPlayer);
            let res = super::condition::lower_resolution_condition(c, ctx);
            ctx.last_player_target = prev;
            let rc = res?;
            if rc.is_trigger_world_evaluable() {
                Ok((None, Some(Box::new(rc))))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:static-cond:not-world-evaluable",
                ))
            }
        }
        Err(err) => Err(err),
    }
}

fn lower_static_hand_size_player(player: v2::PlayerRef) -> LowerResult<AffectedPlayers> {
    match player {
        v2::PlayerRef::You => Ok(AffectedPlayers::One(ResolvingPlayer::Controller)),
        v2::PlayerRef::ChosenPlayer => {
            Ok(AffectedPlayers::One(ResolvingPlayer::SourceChosenPlayer))
        }
        v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
            Ok(AffectedPlayers::EachOpponent)
        }
        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => Ok(AffectedPlayers::EachPlayer),
        v2::PlayerRef::EachOtherPlayer => Ok(AffectedPlayers::EachOtherPlayer),
        _ => Err(LoweringError::Unsupported("v2:static-hand-size-set-player")),
    }
}

fn lower_companion_restriction(
    cond: &v2::ConditionExpr,
    allow_lands_wrapper: bool,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    use spellwake_engine::characteristics::CompanionConstraint;

    let constraint = match cond {
        v2::ConditionExpr::DeckNoCardExceedsDuplicateManaSymbol(max) => {
            CompanionConstraint::MaxDuplicateManaSymbols(*max)
        }
        v2::ConditionExpr::Compare {
            lhs,
            op: spellwake_oracle_compiler::ast::CompareOp::Ge,
            rhs,
        } => match (lhs.as_ref(), rhs.as_ref()) {
            (
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::You,
                    stat: spellwake_oracle_compiler::ast::PlayerStatKind::CardsInLibrary,
                },
                v2::ValueExpr::Add(a, b),
            ) if matches!(a.as_ref(), v2::ValueExpr::MinimumDeckSize) => {
                let extra = lower_value_const(b)
                    .and_then(|v| u16::try_from(v).ok())
                    .ok_or(LoweringError::Unsupported(
                        "v2:static-companion-restriction",
                    ))?;
                CompanionConstraint::MinDeckSizeExtra(extra)
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-companion-restriction",
                ));
            }
        },
        v2::ConditionExpr::SubjectMatches { subject, filter } => {
            let v2::SubjectRef::All(deck_flt) = subject.as_ref() else {
                return Err(LoweringError::Unsupported(
                    "v2:static-companion-restriction",
                ));
            };
            if filter.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
                CompanionConstraint::NonlandDistinctNames
            } else if filter
                .predicates
                .iter()
                .any(|p| matches!(p, v2::FilterPredicate::WithActivatedAbility { .. }))
            {
                CompanionConstraint::PermanentsHaveActivatedAbility
            } else if filter
                .predicates
                .iter()
                .any(|p| matches!(p, v2::FilterPredicate::SharesAllCardTypes))
            {
                CompanionConstraint::NonlandSharesCardType
            } else if let Some(v2::FilterPredicate::ManaValueParity { odd }) =
                filter.predicates.first()
            {
                CompanionConstraint::ManaValueParity {
                    odd: *odd,
                    allow_lands: allow_lands_wrapper,
                }
            } else if let Some(v2::FilterPredicate::AnyOf(branches)) = filter.predicates.first()
                && let Some(v2::FilterPredicate::ManaValueParity { odd }) =
                    branches.iter().find_map(|b| b.predicates.first())
            {
                CompanionConstraint::ManaValueParity {
                    odd: *odd,
                    allow_lands: true,
                }
            } else if !filter.subtypes.is_empty() {
                let mut ids = Vec::with_capacity(filter.subtypes.len());
                for name in &filter.subtypes {
                    let id = ctx
                        .vocab
                        .resolve_label(name)
                        .ok_or(LoweringError::Unsupported(
                            "v2:static-companion-restriction",
                        ))?;
                    ids.push(id);
                }
                CompanionConstraint::CreaturesOnlySubtypes(ids)
            } else if let Some(bound) = filter.stat_bounds.first()
                && bound.stat == spellwake_oracle_compiler::ast::StatKind::ManaValue
                && let Some(n) = lower_value_const(&bound.value).and_then(|v| u8::try_from(v).ok())
            {
                match bound.op {
                    spellwake_oracle_compiler::ast::CompareOp::Le if deck_flt.any_permanent => {
                        CompanionConstraint::PermanentsMaxManaValue(n)
                    }
                    spellwake_oracle_compiler::ast::CompareOp::Ge => {
                        CompanionConstraint::MinManaValue {
                            min: n,
                            allow_lands: allow_lands_wrapper,
                        }
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:static-companion-restriction",
                        ));
                    }
                }
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:static-companion-restriction",
                ));
            }
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:static-companion-restriction",
            ));
        }
    };

    push_static_ability(
        program,
        StaticContinuousAbility::Companion {
            id: ctx.alloc_static_id(),
            constraint,
        },
        None,
    )
}

fn lower_cumulative_upkeep_action(
    body: &[v2::Effect],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    use spellwake_engine::program::{
        BodyTarget, ExecutableBody, RepeatLoopSpec, TriggerEvent, TriggerGrouping,
        TriggerPlayerScope, TriggerSpec, TriggeredAbility,
    };
    use spellwake_engine::toolbox::{
        ConditionExpr as EngineConditionExpr, CounterOp, ExecValue, GraveyardSemantics,
        MutateObjectSpec, ObjectMutation, ObjectQuery, ZoneDest, ZoneOpSpec,
    };
    use spellwake_engine::turn::Step;

    if body.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:static-cumulative-upkeep-action",
        ));
    }
    let prev_in_trigger = ctx.in_trigger;
    let prev_self = ctx.self_antecedent;
    ctx.in_trigger = true;
    ctx.self_antecedent = true;
    let mut iter_acc = super::ctx::BodyAcc::new();
    let lower_res = crate::v2_lowering::effect::lower_effects_into(body, &mut iter_acc, ctx);
    ctx.in_trigger = prev_in_trigger;
    ctx.self_antecedent = prev_self;
    lower_res?;

    if iter_acc.target_set || iter_acc.instructions.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:static-cumulative-upkeep-action",
        ));
    }

    let paid_all = ctx.alloc_binding()?;
    let age_count = EngineValueExpr::CounterCount {
        subject: spellwake_engine::program::CounterSubjectRef::AbilitySource,
        kind: Some(spellwake_engine::effects::CounterKind::Age),
    };
    let mut instructions = vec![
        Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Source,
            ObjectMutation::Counters(CounterOp::Add {
                kind: spellwake_engine::effects::CounterKind::Age,
                amount: EngineValueExpr::literal(1),
            }),
        ))),
        Instruction::BindEnv {
            binding: paid_all,
            value: Box::new(ExecValue::Bool(false)),
        },
        Instruction::OptionalSequence {
            chooser: ResolvingPlayer::Controller,
            instructions: 2,
        },
        Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
            body: ExecutableBody::new(BodyTarget::None, iter_acc.instructions),
            count: Some(age_count),
            continue_if: None,
            check_before_first: false,
            optional_repeat_by: None,
            reset_continue_slot: None,
            max_iterations: 256,
            completed_iterations: 0,
        })),
        Instruction::BindEnv {
            binding: paid_all,
            value: Box::new(ExecValue::Bool(true)),
        },
    ];
    let branch_idx = instructions.len();
    instructions.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::Not(Box::new(
            EngineConditionExpr::BoundBool(paid_all),
        ))),
        destination: branch_idx + 2,
    });
    instructions.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
        ObjectQuery::Source,
        ZoneDest::Graveyard {
            semantics: GraveyardSemantics::Sacrifice,
        },
    ))));

    program.triggered.push(TriggeredAbility {
        id: ctx.alloc_triggered_id(),
        condition: TriggerSpec::new(TriggerEvent::StepBegan {
            step: Step::Upkeep,
            player: TriggerPlayerScope::Relation(PlayerRelation::Controller),
        }),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(BodyTarget::None, instructions),
    });
    Ok(())
}

fn subject_is_attached_host(subject: &v2::SubjectRef) -> bool {
    matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EquippedCreature
                | v2::AnaphoraRef::EnchantedCreature
                | v2::AnaphoraRef::EnchantedPermanent
        )
    )
}

fn condition_uses_attached_host(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::SubjectMatches { subject, .. }
        | v2::ConditionExpr::SubjectState { subject, .. }
        | v2::ConditionExpr::SubjectIsOnlyControllerChosenColor(subject) => {
            subject_is_attached_host(subject)
        }
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            condition_uses_attached_host(a) || condition_uses_attached_host(b)
        }
        v2::ConditionExpr::Not(inner) => condition_uses_attached_host(inner),
        _ => false,
    }
}

fn static_ability_uses_attached_host(ability: &v2::StaticAbility) -> bool {
    match ability {
        v2::StaticAbility::ContinuousModifyPT { subject, .. }
        | v2::StaticAbility::GrantKeywords { subject, .. }
        | v2::StaticAbility::GrantAbility { subject, .. }
        | v2::StaticAbility::SetSubtypes { subject, .. }
        | v2::StaticAbility::SetCardTypes { subject, .. }
        | v2::StaticAbility::RemoveAllAbilities { subject, .. } => {
            subject_is_attached_host(subject)
        }
        v2::StaticAbility::RuleRestriction { subject, .. } => {
            subject.as_ref().is_some_and(subject_is_attached_host)
        }
        v2::StaticAbility::Conditional { inner, .. }
        | v2::StaticAbility::BindVariable { inner, .. } => static_ability_uses_attached_host(inner),
        _ => false,
    }
}

fn try_lower_copy_revealed_card_and_cast(
    effects: &[v2::Effect],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<ExecutableBody>> {
    let Some(v2::Effect::CopyObject {
        actor: v2::PlayerRef::You,
        subject,
        count,
        modifiers,
        exceptions,
    }) = effects.first()
    else {
        return Ok(None);
    };
    if !matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatCard
                | v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatObject
                | v2::AnaphoraRef::RevealedCard
        )
    ) || !matches!(count, v2::ValueExpr::Const(1))
        || modifiers != &v2::EntryModifiers::default()
        || !exceptions.is_empty()
    {
        return Ok(None);
    }
    let Some(second) = effects.get(1) else {
        return Ok(None);
    };
    let (optional, grant_eff) = match second {
        v2::Effect::Optional {
            actor: v2::PlayerRef::You,
            body,
        } if body.len() == 1 => (true, &body[0]),
        other => (false, other),
    };
    let v2::Effect::MutatePlayer {
        player: v2::PlayerRef::You,
        mutation:
            v2::PlayerMutation::GrantPlayPermission {
                subject: cast_subj,
                cast_only: _,
                free,
                ..
            },
        duration: v2::Duration::Instant,
    } = grant_eff
    else {
        return Ok(None);
    };
    if !matches!(
        cast_subj.as_ref(),
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::TheCopy | v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard
        )
    ) {
        return Ok(None);
    }
    let cost_reduction = match effects.get(2) {
        None => None,
        Some(v2::Effect::ApplyContinuous {
            effect,
            duration: v2::Duration::UntilEndOfTurn | v2::Duration::Instant,
        }) if effects.len() == 3 => {
            if let v2::StaticAbility::CostModifier {
                delta,
                less: true,
                scale: None,
                min_mana: None,
                condition: None,
                ..
            } = effect.as_ref()
            {
                Some(super::cost::lower_v2_fixed_mana_cost(delta)?)
            } else {
                return Ok(None);
            }
        }
        _ => return Ok(None),
    };
    let _ = ctx;
    let mut spec = spellwake_engine::toolbox::ImmediateCastSpec::new(
        ObjectQuery::TriggerSubject,
        spellwake_engine::toolbox::PlayerSelector::Resolving(ResolvingPlayer::Controller),
        optional,
        *free,
        false,
    );
    spec.cost_reduction = cost_reduction;
    spec.copy_card = true;
    Ok(Some(ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::StackOp(Box::new(
            spellwake_engine::toolbox::StackOpSpec::immediate_cast(spec),
        ))],
    )))
}

fn lower_may_reveal_first_card_drawn(
    rider: &[v2::Effect],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
    cond: Option<spellwake_engine::toolbox::ConditionExpr>,
) -> LowerResult<()> {
    if rider.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:static-may-reveal-first-card-drawn",
        ));
    }
    for branch in rider {
        let v2::Effect::BranchCondition {
            condition:
                v2::ConditionExpr::PriorActionMatched {
                    action: v2::PriorActionKind::RevealedThisWay,
                    filter,
                },
            then_body,
            else_body,
        } = branch
        else {
            return Err(LoweringError::Unsupported(
                "v2:static-may-reveal-first-card-drawn",
            ));
        };
        if !else_body.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:static-may-reveal-first-card-drawn",
            ));
        }
        let inner_effects: &[v2::Effect] = match then_body.as_slice() {
            [v2::Effect::ReflexiveTrigger(inner)] => inner.as_slice(),
            other => other,
        };
        if inner_effects.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:static-may-reveal-first-card-drawn",
            ));
        }
        let engine_filter = super::filter::lower_object_filter(filter, ctx)?;
        let prev_in_trigger = ctx.in_trigger;
        let prev_has_obj = ctx.trigger_has_object_subject;
        ctx.in_trigger = true;
        ctx.trigger_has_object_subject = true;
        let body_res =
            if let Some(copy_body) = try_lower_copy_revealed_card_and_cast(inner_effects, ctx)? {
                Ok(copy_body)
            } else {
                super::effect::lower_effect_body(inner_effects, ctx)
            };
        ctx.in_trigger = prev_in_trigger;
        ctx.trigger_has_object_subject = prev_has_obj;
        let body = body_res?;
        push_static_ability(
            program,
            StaticContinuousAbility::DrawRule {
                id: ctx.alloc_static_id(),
                rule: StaticDrawRule::RevealFirstCardDrawn {
                    filter: Box::new(engine_filter),
                    body: Box::new(body),
                },
            },
            cond.clone(),
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn lower_pay_alternative_keyword_cost(
    subject: Option<&v2::SubjectRef>,
    keyword: Option<v2::KeywordKind>,
    category: Option<v2::ActivationAbilityCategory>,
    first_each_turn: bool,
    alt_cost: &[v2::Cost],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
    cond: Option<spellwake_engine::toolbox::ConditionExpr>,
) -> LowerResult<()> {
    // Pattern 1: "You may pay {0} rather than pay the power-up cost of the first power-up ability you activate..."
    if subject.is_none()
        && keyword.is_none()
        && let Some(cat) = category
        && let [v2::Cost::Mana(mc)] = alt_cost
        && super::cost::lower_v2_fixed_mana_cost(mc)
            .ok()
            .is_some_and(|c| c == ManaCost::free())
    {
        let scope = match cat {
            v2::ActivationAbilityCategory::PowerUp => ActivatedCostScope::PowerUp,
            v2::ActivationAbilityCategory::Equip => ActivatedCostScope::Equip,
            v2::ActivationAbilityCategory::Exhaust => ActivatedCostScope::Exhaust,
            v2::ActivationAbilityCategory::Boast => ActivatedCostScope::Boast,
            v2::ActivationAbilityCategory::Ninjutsu => ActivatedCostScope::Ninjutsu,
            v2::ActivationAbilityCategory::Unearth => ActivatedCostScope::Unearth,
            v2::ActivationAbilityCategory::Encore => ActivatedCostScope::Encore,
            v2::ActivationAbilityCategory::Loyalty => ActivatedCostScope::Loyalty,
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-pay-alternative-keyword-cost",
                ));
            }
        };
        return push_static_ability(
            program,
            StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::ActivatedAbilityCost {
                    scope,
                    controller: PlayerRelation::Controller,
                    delta: 0,
                    less: true,
                    scale: None,
                    minimum_total_mana: 0,
                    except_mana: false,
                    first_each_turn,
                    zero_cost: true,
                },
            },
            cond,
        );
    }

    // Pattern 2: "You may remove a <counter> from <filter> rather than pay <self>'s crew/saddle cost."
    if matches!(subject, Some(v2::SubjectRef::SelfObject))
        && !first_each_turn
        && let Some(kw) = keyword
        && let [
            v2::Cost::RemoveCounters {
                kind: counter_kind,
                count,
                subject: Some(from_subj),
            },
        ] = alt_cost
    {
        let power_kind = match kw {
            v2::KeywordKind::Crew => spellwake_engine::activated::PowerAbility::Crew,
            v2::KeywordKind::Saddle => spellwake_engine::activated::PowerAbility::Saddle,
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-pay-alternative-keyword-cost",
                ));
            }
        };
        let Some(amount) = super::value::lower_value_const(count)
            .and_then(|v| u8::try_from(v).ok())
            .filter(|&a| a > 0)
        else {
            return Err(LoweringError::Unsupported(
                "v2:static-pay-alternative-keyword-cost",
            ));
        };
        let engine_counter = super::atoms::lower_counter_kind(counter_kind)?;
        let from_flt = match from_subj {
            v2::SubjectRef::Group(f)
            | v2::SubjectRef::Each(f)
            | v2::SubjectRef::All(f)
            | v2::SubjectRef::Counted { filter: f, .. } => f.as_ref(),
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:static-pay-alternative-keyword-cost",
                ));
            }
        };
        let engine_filter = super::filter::lower_object_filter(from_flt, ctx)?;
        return push_static_ability(
            program,
            StaticContinuousAbility::AlternativePowerCost {
                id: ctx.alloc_static_id(),
                kind: power_kind,
                remove_counter: engine_counter,
                amount,
                from_filter: Box::new(engine_filter),
            },
            cond,
        );
    }

    Err(LoweringError::Unsupported(
        "v2:static-pay-alternative-keyword-cost",
    ))
}

fn rewrite_that_object_to_self_in_value(expr: &v2::ValueExpr) -> v2::ValueExpr {
    match expr {
        v2::ValueExpr::ObjectStat { subject, stat }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::It
                )
            ) =>
        {
            v2::ValueExpr::ObjectStat {
                subject: Box::new(v2::SubjectRef::SelfObject),
                stat: *stat,
            }
        }
        v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
            Box::new(rewrite_that_object_to_self_in_value(a)),
            Box::new(rewrite_that_object_to_self_in_value(b)),
        ),
        v2::ValueExpr::Sub(a, b) => v2::ValueExpr::Sub(
            Box::new(rewrite_that_object_to_self_in_value(a)),
            Box::new(rewrite_that_object_to_self_in_value(b)),
        ),
        v2::ValueExpr::Mul(a, b) => v2::ValueExpr::Mul(
            Box::new(rewrite_that_object_to_self_in_value(a)),
            Box::new(rewrite_that_object_to_self_in_value(b)),
        ),
        other => other.clone(),
    }
}

/// CR 613.6: When a single compound static ability generates multiple unconditional
/// `Battlefield` continuous effects targeting the exact same `PermanentSelector` (e.g.,
/// Layer-4 type/subtype change plus Layer-6 ability grants like Bludgeon Brawl), merge
/// their `StaticParts` into one `StaticContinuousAbility::Battlefield` so Layer 4 locks
/// the affected object set for subsequent layers.
fn merge_compound_same_selector_battlefield_statics(
    program: &mut Program,
    before_ids: &[StaticAbilityId],
) {
    let mut newly_added: Vec<StaticContinuousAbility> = Vec::new();
    let mut kept_continuous: Option<StaticContinuousAbility> = None;
    if let Some(ab) = program.continuous.take() {
        if !before_ids.contains(&ab.id())
            && !program.static_conditions.contains_key(&ab.id())
            && matches!(ab, StaticContinuousAbility::Battlefield { .. })
        {
            newly_added.push(ab);
        } else {
            kept_continuous = Some(ab);
        }
    }
    let mut kept_additional: Vec<StaticContinuousAbility> = Vec::new();
    for ab in program.additional_battlefield_abilities.drain(..) {
        if !before_ids.contains(&ab.id())
            && !program.static_conditions.contains_key(&ab.id())
            && matches!(ab, StaticContinuousAbility::Battlefield { .. })
        {
            newly_added.push(ab);
        } else {
            kept_additional.push(ab);
        }
    }
    let mut merged: Vec<StaticContinuousAbility> = Vec::new();
    for ab in newly_added {
        if let StaticContinuousAbility::Battlefield { selector, parts, .. } = &ab
            && let Some(StaticContinuousAbility::Battlefield {
                parts: existing_parts,
                ..
            }) = merged.iter_mut().find(|prev| {
                matches!(prev, StaticContinuousAbility::Battlefield { selector: s, .. } if s == selector)
            })
        {
            let mut combined = existing_parts.0.clone();
            combined.extend(parts.0.clone());
            let has_type_part = combined
                .iter()
                .any(|p| p.bucket() == spellwake_engine::characteristics::CharacteristicBucket::Type);
            let abilities_part_count = combined
                .iter()
                .filter(|p| matches!(p, StaticPart::Abilities(_)))
                .count();
            let buckets_ok = has_type_part
                && abilities_part_count <= 1
                && {
                    let mut seen = BTreeSet::new();
                    combined.iter().all(|p| {
                        let b = p.bucket();
                        b == spellwake_engine::characteristics::CharacteristicBucket::Abilities
                            || seen.insert(b)
                    })
                };
            if buckets_ok {
                existing_parts.0 = combined;
            } else {
                merged.push(ab);
            }
        } else {
            merged.push(ab);
        }
    }
    program.continuous = kept_continuous;
    program.additional_battlefield_abilities = kept_additional;
    for ab in merged {
        if program.continuous.is_none() {
            program.continuous = Some(ab);
        } else {
            program.additional_battlefield_abilities.push(ab);
        }
    }
}

fn condition_mentions_attached_host(cond: &v2::ConditionExpr) -> bool {
    if condition_uses_attached_host(cond) {
        return true;
    }
    match cond {
        v2::ConditionExpr::SubjectAttachedTo { target, .. } => {
            target.flags.contains(v2::FilterFlags::ENCHANTED)
                || target.flags.contains(v2::FilterFlags::EQUIPPED)
        }
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            condition_mentions_attached_host(a) || condition_mentions_attached_host(b)
        }
        v2::ConditionExpr::Not(inner) => condition_mentions_attached_host(inner),
        _ => false,
    }
}
