//! Spell casting validation, cost payment, and stack placement.
use super::*;

type PayLifeColorDiscounts = (
    BTreeMap<crate::mana::ManaType, Vec<u16>>,
    Vec<(ObjectId, u16)>,
);

#[derive(Clone)]
struct GraveyardPermissionCandidate {
    source: ObjectId,
    ability: crate::characteristics::StaticAbilityId,
    once_each_turn: bool,
    exile_on_gy: bool,
    exile_on_leave_battlefield: bool,
    used_type: Option<CardType>,
    entry_counter: Option<(CounterKind, u8)>,
    granted_triggers: Vec<crate::program::TriggeredAbility>,
}

impl EffectWindow {
    fn target_kickers(
        text: &crate::characteristics::PrintedText,
        payment: &crate::mana::CastingPayment,
    ) -> (usize, BTreeMap<usize, usize>) {
        let kicker_counts: BTreeMap<usize, usize> = text
            .additional_cast_costs
            .iter()
            .enumerate()
            .filter_map(|(i, cost)| {
                if matches!(
                    cost,
                    crate::program::AdditionalCastCost::Kicker(_)
                        | crate::program::AdditionalCastCost::Multikicker(_)
                        | crate::program::AdditionalCastCost::MultikickerExtra { .. }
                        | crate::program::AdditionalCastCost::KickerX(_)
                        | crate::program::AdditionalCastCost::KickerExtra { .. }
                        | crate::program::AdditionalCastCost::BuybackExtra { .. }
                ) {
                    payment
                        .additional
                        .get(&i)
                        .and_then(RulesInteger::to_usize)
                        .map(|n| (i, n))
                } else {
                    None
                }
            })
            .collect();
        let mut kicker_count: usize = kicker_counts.values().copied().sum();
        if text.teamwork.is_some()
            && payment
                .objects
                .iter()
                .any(|r| matches!(r, crate::mana::CastResource::TapCreatureForSpell(_)))
        {
            kicker_count = kicker_count.saturating_add(1);
        }
        (kicker_count, kicker_counts)
    }

    /// Expand the clauses for an announcement on the post-mana game state.
    /// A cast supplies its exact additional costs and resources. An activation
    /// binds the ability source and uses the controller of the ability.
    /// The complete proposal still checks timing, payment and joint constraints.
    ///
    /// # Errors
    /// Returns the same evaluation errors as binding the announcement.
    pub fn announcement_target_domains(
        &self,
        actor: SeatId,
        source: ObjectId,
        spec: &crate::program::MultiTargetSpec,
        chosen_x: Option<&RulesInteger>,
        cast: Option<&crate::mana::CastingPayment>,
    ) -> Result<Option<Vec<crate::targets::TargetSlotDomain>>, EffectError> {
        let current = self.evaluated_characteristics_shared()?;
        let object = current.get(source).ok_or(EffectError::NotCastableSpell)?;
        let ctx = TargetSourceContext {
            id: Some(source),
            names: Some(&object.current_names),
            related_player: None,
        };
        let protection = protection::ProtectionSource::from(object);
        let bound;
        let (spec, protection, (count, counts)) = if let Some(payment) = cast {
            (
                spec,
                protection.with_controller(actor),
                Self::target_kickers(&object.printed_text, payment),
            )
        } else {
            bound = spec.clone().with_ability_source(source);
            (
                &bound,
                protection.with_ability_controller(actor),
                (0, BTreeMap::new()),
            )
        };
        self.multi_target_slot_domains(
            spec,
            actor,
            ctx,
            &protection,
            chosen_x,
            count,
            &counts,
            &current,
            None,
        )
    }

    /// Checks active battlefield, emblem, and temporary `GrantSpellAbility { grant: StickerKicker(cost) }`
    /// rules matching `spell` being cast by `actor` (Unfinity Sticker Kicker, e.g. Wicker Picker).
    fn static_granted_sticker_kicker_cost(
        &self,
        evaluated: &EvaluatedCharacteristics,
        spell: &crate::characteristics::ObjectCharacteristics,
        physical: &GameObject,
        actor: SeatId,
    ) -> Option<ManaCost> {
        let rule_cost =
            |ab: &crate::characteristics::StaticContinuousAbility,
             rule_controller: Option<SeatId>,
             entry_type: Option<spellwake_contracts::creature_types::CreatureTypeId>|
             -> Option<ManaCost> {
                let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = ab
                else {
                    return None;
                };
                let crate::characteristics::GrantedSpellKeyword::StickerKicker(sk_cost) =
                    grant.as_ref()
                else {
                    return None;
                };
                if !*any_player && rule_controller != Some(actor) {
                    return None;
                }
                if self.spell_filter_matches_cast(
                    *matching,
                    spell,
                    physical,
                    actor,
                    false,
                    entry_type,
                    rule_controller,
                ) {
                    Some(sk_cost.clone())
                } else {
                    None
                }
            };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            for ab in perm.active_battlefield_rules() {
                if let Some(c) = rule_cost(ab, perm.controller, perm.entry_creature_type) {
                    return Some(c);
                }
            }
        }
        for (seat, ab) in &evaluated.emblem_rules {
            if let Some(c) = rule_cost(ab, Some(*seat), None) {
                return Some(c);
            }
        }
        for active in &self.temporary_rules {
            if let Some(ab) = self.active_temporary_static(active, evaluated)
                && let Some(c) = rule_cost(ab, Some(active.controller), None)
            {
                return Some(c);
            }
        }
        None
    }

    /// Checks active battlefield and temporary `GrantSpellAbility { grant: Flashback(_) }`
    /// rules matching `spell` in `actor`'s graveyard. Returns `Some(None)` when flashback cost
    /// equals the card's mana cost, `Some(Some(cost))` for an explicit flashback cost, or `None`.
    fn static_granted_flashback_cost(
        &self,
        spell: ObjectId,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
        override_prog: Option<&Program>,
    ) -> Option<Option<ManaCost>> {
        let mut cand = evaluated.get(spell)?.clone();
        if !self.in_own_or_shared_graveyard(cand.zone, actor) {
            return None;
        }
        if cand.controller.is_none() {
            cand.controller = Some(actor);
        }
        if let Some(ov) = override_prog {
            cand.current_types = ov.card_types.clone();
            cand.defined.types = ov.card_types.clone();
            cand.current_colors = ov.defined_colors();
            cand.defined.mana_value = ov.mana_value();
        }
        let cand = &cand;
        let empty_subtypes = BTreeSet::new();
        let mut found: Option<Option<ManaCost>> = None;
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(p_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = ab
                else {
                    continue;
                };
                let crate::characteristics::GrantedSpellKeyword::Flashback(cost_opt) =
                    grant.as_ref()
                else {
                    continue;
                };
                // CR 611.3 / Shaman's Trance ruling: A static ability granting flashback to
                // cards "in your graveyard" applies strictly to cards in the ability
                // controller's own graveyard. Shaman's Trance lets `actor` cast from other
                // graveyards (checked via `in_own_or_shared_graveyard` above) using flashback
                // already present on those cards, without extending `actor`'s own static grants
                // into opponents' graveyards.
                if !*any_player && cand.zone != ObjectZone::Graveyard(p_ctrl) {
                    continue;
                }
                if matching.cast_zone != crate::program::SpellCastZoneFilter::Any
                    && matching.cast_zone != crate::program::SpellCastZoneFilter::Graveyard
                {
                    continue;
                }
                if !self.matches_object_filter(
                    matching.object,
                    cand,
                    p_ctrl,
                    Some(perm.object),
                    &empty_subtypes,
                    evaluated,
                ) {
                    continue;
                }
                match (&found, cost_opt) {
                    (None, _) => found = Some(cost_opt.clone()),
                    (Some(None), Some(_)) => found = Some(cost_opt.clone()),
                    _ => {}
                }
            }
        }
        for active in &self.temporary_rules {
            let crate::program::TemporaryRuleKind::TemporaryStatic { ability, .. } = &active.rule
            else {
                continue;
            };
            let crate::characteristics::StaticContinuousAbility::CastPermission {
                permission:
                    crate::characteristics::CastPermissionRule::GrantSpellAbility {
                        any_player,
                        matching,
                        grant,
                    },
                ..
            } = ability.as_ref()
            else {
                continue;
            };
            let crate::characteristics::GrantedSpellKeyword::Flashback(cost_opt) = grant.as_ref()
            else {
                continue;
            };
            if !*any_player && cand.zone != ObjectZone::Graveyard(active.controller) {
                continue;
            }
            if matching.cast_zone != crate::program::SpellCastZoneFilter::Any
                && matching.cast_zone != crate::program::SpellCastZoneFilter::Graveyard
            {
                continue;
            }
            if !self.matches_object_filter(
                matching.object,
                cand,
                active.controller,
                active.source_object,
                &empty_subtypes,
                evaluated,
            ) {
                continue;
            }
            match (&found, cost_opt) {
                (None, _) => found = Some(cost_opt.clone()),
                (Some(None), Some(_)) => found = Some(cost_opt.clone()),
                _ => {}
            }
        }
        found
    }

    /// Find an active battlefield `GrantSpellAbility` rule granting `Mayhem`
    /// to `spell` when cast by `actor` from a graveyard.
    pub(super) fn static_granted_mayhem_cost(
        &self,
        actor: SeatId,
        spell: ObjectId,
        evaluated: &EvaluatedCharacteristics,
        override_prog: Option<&Program>,
    ) -> Option<Option<ManaCost>> {
        let mut cand = evaluated.get(spell)?.clone();
        if cand.controller.is_none() {
            cand.controller = Some(actor);
        }
        if let Some(ov) = override_prog {
            cand.current_types = ov.card_types.clone();
            cand.defined.types = ov.card_types.clone();
            cand.current_colors = ov.defined_colors();
            cand.defined.mana_value = ov.mana_value();
        }
        let cand = &cand;
        let empty_subtypes = BTreeSet::new();
        let mut found: Option<Option<ManaCost>> = None;
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(p_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = ab
                else {
                    continue;
                };
                let crate::characteristics::GrantedSpellKeyword::Mayhem(cost_opt) = grant.as_ref()
                else {
                    continue;
                };
                // CR 611.3 / Shaman's Trance ruling: A static ability granting flashback to
                // cards "in your graveyard" applies strictly to cards in the ability
                // controller's own graveyard. Shaman's Trance lets `actor` cast from other
                // graveyards (checked via `in_own_or_shared_graveyard` above) using flashback
                // already present on those cards, without extending `actor`'s own static grants
                // into opponents' graveyards.
                if !*any_player && cand.zone != ObjectZone::Graveyard(p_ctrl) {
                    continue;
                }
                if matching.cast_zone != crate::program::SpellCastZoneFilter::Any
                    && matching.cast_zone != crate::program::SpellCastZoneFilter::Graveyard
                {
                    continue;
                }
                if !self.matches_object_filter(
                    matching.object,
                    cand,
                    p_ctrl,
                    Some(perm.object),
                    &empty_subtypes,
                    evaluated,
                ) {
                    continue;
                }
                match (&found, cost_opt) {
                    (None, _) => found = Some(cost_opt.clone()),
                    (Some(None), Some(_)) => found = Some(cost_opt.clone()),
                    _ => {}
                }
            }
        }
        found
    }

    /// Find an active battlefield grant for the selected alternative cost.
    fn granted_spell_cost(
        &self,
        spell: ObjectId,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
        select: impl Fn(&crate::characteristics::GrantedSpellKeyword) -> Option<ManaCost>,
    ) -> Option<ManaCost> {
        let cand = evaluated.get(spell)?;
        let mut cand_as_cast = cand.clone();
        if cand_as_cast.controller.is_none() {
            cand_as_cast.controller = Some(actor);
        }
        let empty_subtypes = BTreeSet::new();
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(p_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = ab
                else {
                    continue;
                };
                let Some(price) = select(grant) else {
                    continue;
                };
                if !*any_player && p_ctrl != actor {
                    continue;
                }
                if !self.matches_object_filter(
                    matching.object,
                    &cand_as_cast,
                    p_ctrl,
                    Some(perm.object),
                    &empty_subtypes,
                    evaluated,
                ) {
                    continue;
                }
                return Some(price);
            }
        }
        None
    }

    /// A dash grant without an explicit price uses the spell's mana cost.
    fn granted_dash_cost(
        &self,
        spell: ObjectId,
        actor: SeatId,
        base_cost: &ManaCost,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<ManaCost> {
        let cand = evaluated.get(spell)?;
        let mut cand_as_cast = cand.clone();
        if cand_as_cast.controller.is_none() {
            cand_as_cast.controller = Some(actor);
        }
        let empty_subtypes = BTreeSet::new();
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(p_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let id = ab.id();
                if perm.abilities.continuous != Some(id)
                    && !perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&id)
                {
                    continue;
                }
                let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = ab
                else {
                    continue;
                };
                let crate::characteristics::GrantedSpellKeyword::Dash(cost_opt) = grant.as_ref()
                else {
                    continue;
                };
                if !*any_player && p_ctrl != actor {
                    continue;
                }
                if !self.matches_object_filter(
                    matching.object,
                    &cand_as_cast,
                    p_ctrl,
                    Some(perm.object),
                    &empty_subtypes,
                    evaluated,
                ) {
                    continue;
                }
                return Some(cost_opt.clone().unwrap_or_else(|| base_cost.clone()));
            }
        }
        for active in &self.temporary_rules {
            let crate::program::TemporaryRuleKind::TemporaryStatic { ability, .. } = &active.rule
            else {
                continue;
            };
            let crate::characteristics::StaticContinuousAbility::CastPermission {
                permission:
                    crate::characteristics::CastPermissionRule::GrantSpellAbility {
                        any_player,
                        matching,
                        grant,
                    },
                ..
            } = ability.as_ref()
            else {
                continue;
            };
            let crate::characteristics::GrantedSpellKeyword::Dash(cost_opt) = grant.as_ref() else {
                continue;
            };
            if !*any_player && active.controller != actor {
                continue;
            }
            if !self.matches_object_filter(
                matching.object,
                &cand_as_cast,
                active.controller,
                active.source_object,
                &empty_subtypes,
                evaluated,
            ) {
                continue;
            }
            return Some(cost_opt.clone().unwrap_or_else(|| base_cost.clone()));
        }
        None
    }

    /// Returns `true` when `spell` has CR 702.132 Assist (either printed on `program` or granted
    /// by an active battlefield/temporary `CastPermissionRule::GrantSpellAbility { grant: Assist }`).
    /// Includes effects granting assist, evaluated for the prospective caster.
    pub fn spell_has_assist(
        &self,
        program: &Program,
        spell: ObjectId,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if program.assist {
            return true;
        }
        let Some(cand) = evaluated.get(spell) else {
            return false;
        };
        let mut cand_as_cast = cand.clone();
        if cand_as_cast.controller.is_none() {
            cand_as_cast.controller = Some(actor);
        }
        let empty_subtypes = BTreeSet::new();
        let zone_matches =
            |cz: crate::program::SpellCastZoneFilter, perm_id: Option<ObjectId>| match cz {
                crate::program::SpellCastZoneFilter::Any => true,
                crate::program::SpellCastZoneFilter::Hand => {
                    matches!(cand.zone, ObjectZone::Hand(_))
                }
                crate::program::SpellCastZoneFilter::NotOwnersHand => {
                    cand.zone != ObjectZone::Hand(cand.owner)
                }
                crate::program::SpellCastZoneFilter::Graveyard => {
                    matches!(cand.zone, ObjectZone::Graveyard(_))
                }
                crate::program::SpellCastZoneFilter::Exile => cand.zone == ObjectZone::Exile,
                crate::program::SpellCastZoneFilter::OwnLibrary => {
                    cand.zone == ObjectZone::Library(actor)
                }
                crate::program::SpellCastZoneFilter::LinkedExile => {
                    cand.zone == ObjectZone::Exile
                        && perm_id.is_some_and(|pid| {
                            self.characteristics
                                .linked_exiles
                                .get(&pid)
                                .is_some_and(|cards| cards.contains(&spell))
                        })
                }
                crate::program::SpellCastZoneFilter::ZoneMask(mask) => {
                    crate::program::SpellCastZoneFilter::matches_zone_mask(
                        mask,
                        matches!(cand.zone, ObjectZone::Hand(_)),
                        matches!(cand.zone, ObjectZone::Graveyard(_)),
                        cand.zone == ObjectZone::Exile,
                        matches!(cand.zone, ObjectZone::Library(_)),
                        cand.zone == ObjectZone::Command,
                    )
                }
            };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(p_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = ab
                    && matches!(
                        grant.as_ref(),
                        crate::characteristics::GrantedSpellKeyword::Assist
                    )
                    && (*any_player || p_ctrl == actor)
                    && zone_matches(matching.cast_zone, Some(perm.object))
                    && self.matches_object_filter(
                        matching.object,
                        &cand_as_cast,
                        p_ctrl,
                        Some(perm.object),
                        &empty_subtypes,
                        evaluated,
                    )
                {
                    return true;
                }
            }
        }
        for active in &self.temporary_rules {
            let crate::program::TemporaryRuleKind::TemporaryStatic { ability, .. } = &active.rule
            else {
                continue;
            };
            if let crate::characteristics::StaticContinuousAbility::CastPermission {
                permission:
                    crate::characteristics::CastPermissionRule::GrantSpellAbility {
                        any_player,
                        matching,
                        grant,
                    },
                ..
            } = ability.as_ref()
                && matches!(
                    grant.as_ref(),
                    crate::characteristics::GrantedSpellKeyword::Assist
                )
                && (*any_player || active.controller == actor)
                && zone_matches(matching.cast_zone, active.source_object)
                && self.matches_object_filter(
                    matching.object,
                    &cand_as_cast,
                    active.controller,
                    active.source_object,
                    &empty_subtypes,
                    evaluated,
                )
            {
                return true;
            }
        }
        false
    }
}

/// Extract a hybrid or Phyrexian mana symbol encoded inside `ConditionalCastCost::EvokeExtra`.
pub(super) fn evoke_hybrid_symbol(
    cost: &crate::activated::ExtraActivationCost,
) -> Option<crate::mana::HybridSymbol> {
    use crate::activated::{ExtraActivationCost, ExtraLifeCost};
    use crate::mana::{HybridAlternative, HybridSymbol};
    let ExtraActivationCost::Either(left, right) = cost else {
        return None;
    };
    let single_mana = |mc: &ManaCost| -> Option<ManaType> {
        if mc.generic != 0.into() || mc.required.len() != 1 {
            return None;
        }
        let (&mt, amt) = mc.required.iter().next()?;
        (*amt == 1.into()).then_some(mt)
    };
    let ExtraActivationCost::PayMana(left_mc) = left.as_ref() else {
        return None;
    };
    let first = single_mana(left_mc)?;
    let alternative = match right.as_ref() {
        ExtraActivationCost::PayMana(right_mc) => {
            if let Some(second) = single_mana(right_mc) {
                HybridAlternative::Mana(second)
            } else if right_mc.required.is_empty() && right_mc.generic == 2.into() {
                HybridAlternative::TwoGeneric
            } else {
                return None;
            }
        }
        ExtraActivationCost::PayLife(ExtraLifeCost::Fixed(2)) => HybridAlternative::TwoLife,
        _ => return None,
    };
    Some(HybridSymbol { first, alternative })
}

impl EffectWindow {
    /// CR 701.19: Casts a card with `cast_while_searching_library` (e.g. Panglacial Wurm)
    /// directly from `actor`'s own library while a `LibraryTopFrame` search is active,
    /// returning both the cast transition and the updated search frame with the cast card removed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cast_while_searching_library(
        &self,
        expected: u64,
        actor: SeatId,
        spell: ObjectId,
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
        turn: Option<&TurnScheduler>,
        frame: &LibraryTopFrame,
    ) -> Result<(CastTransition, LibraryTopFrame), EffectError> {
        if !frame.is_active_library_search(actor)
            || !frame.domain_top_first().contains(&spell)
            || self.window.resolving().map(|e| e.id()) != Some(frame.entry())
        {
            return Err(EffectError::WrongPhase);
        }
        let caster = frame.searched_library_owner();
        // A controlled search can have a different chooser. Searching a
        // different player's library grants no right to cast that player's cards.
        if self.current_searcher()? != caster {
            return Err(EffectError::InvalidCastResource);
        }
        let source = self
            .window
            .cards()
            .get(spell)
            .ok_or(EffectError::UnknownObject)?;
        if source.zone() != ObjectZone::Library(caster) {
            return Err(EffectError::InvalidCastResource);
        }
        let printed = source
            .base_program(&self.programs)
            .ok_or(EffectError::NotCastableSpell)?;
        if !printed.cast_while_searching_library {
            return Err(EffectError::InvalidCastResource);
        }
        let resolving_cast = ResolvingCast {
            parent: frame.entry(),
            kind: ExileCastAbility::WhileSearchingLibrary,
            mana_abilities: &[],
            immediate_override: None,
            chooser_override: (frame.chooser() != caster).then_some(frame.chooser()),
        };
        let transition = self.cast_in_context(
            expected,
            caster,
            spell,
            target,
            payment,
            turn,
            Some(resolving_cast),
        )?;
        // Fail closed if casting produced an unexpected nested pending work item that would
        // conflict with resuming the active library search frame.
        if !matches!(
            transition.state().pending_work,
            None | Some(PendingWork::Resolution(_)) | Some(PendingWork::CastRecovery(_))
        ) {
            return Err(EffectError::WrongPhase);
        }
        let updated_frame = if matches!(
            transition.state().pending_work,
            Some(PendingWork::CastRecovery(_))
        ) {
            frame.clone()
        } else {
            transition
                .state()
                .search_frame(transition.state().current_instruction()?)?
        };
        Ok((transition, updated_frame))
    }

    /// Quote the exact CR 601.2f effective mana cost, pre-clamp generic offset, and any active
    /// minimum total cost (e.g. Trinisphere) for a mid-resolution exile/madness cast.
    #[allow(clippy::too_many_arguments)]
    pub fn quote_exile_cast_mana_cost(
        &self,
        parent: StackEntryId,
        actor: SeatId,
        spell: ObjectId,
        ability: ExileCastAbility,
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
    ) -> Option<(ManaCost, RulesInteger, Option<RulesInteger>)> {
        let mut quoted: Option<ManaCost> = None;
        let mut minimum_total: Option<RulesInteger> = None;
        let resolving_cast = ResolvingCast {
            parent,
            kind: ability,
            mana_abilities: &[],
            immediate_override: None,
            chooser_override: None,
        };
        let _ = self.cast_in_context_inner(
            self.revision,
            actor,
            spell,
            target,
            payment.clone(),
            None,
            Some(resolving_cast),
            Some((&mut quoted, &mut minimum_total, 0.into())),
        );
        let base_cost = quoted?;
        // Compute exact unclamped generic delta via a padded CR 601.2f Step 2->3 pass so
        // reductions clamped at 0 (e.g. Ruby Medallion on `{X}{R}`) and Trinisphere bumps
        // are exact for any linear X / twobrid / Entwine addition.
        let pad: RulesInteger = 1_000_000_000i64.into();
        let mut padded: Option<ManaCost> = None;
        let mut _ignored_min: Option<RulesInteger> = None;
        let _ = self.cast_in_context_inner(
            self.revision,
            actor,
            spell,
            target,
            payment,
            None,
            Some(resolving_cast),
            Some((&mut padded, &mut _ignored_min, pad.clone())),
        );
        let generic_offset = padded
            .map(|p| p.generic.minus(&pad).minus(&base_cost.generic))
            .unwrap_or_else(|| 0.into());
        Some((base_cost, generic_offset, minimum_total))
    }

    /// Evaluate the active engine mana-spend policy (`SpendManaAsAnyColor` + `ManaSpendConversion`)
    /// for `actor` casting `spell` under the current board, emblem, temporary-rule, and exile-grant state.
    pub fn cast_mana_spend_policy(
        &self,
        actor: SeatId,
        spell: ObjectId,
    ) -> crate::mana::ManaSpendPolicy {
        let Ok(current) = self.evaluated_characteristics() else {
            return crate::mana::ManaSpendPolicy::default();
        };
        let Some(source) = self.window.cards().get(spell) else {
            return crate::mana::ManaSpendPolicy::default();
        };
        let Some(current_spell) = current.get(spell) else {
            return crate::mana::ManaSpendPolicy::default();
        };
        let program = source.base_program(&self.programs);
        let aura_or_equipment = program.is_some_and(|program| {
            (matches!(
                program.permanent().and_then(|p| p.attachment.as_ref()),
                Some(crate::attachment::AttachmentKind::Aura(_))
            ) && current_spell.has_type(CardType::Enchantment))
                || (current_spell.has_type(CardType::Artifact)
                    && program.permanent().and_then(|p| p.attachment.as_ref())
                        == Some(&crate::attachment::AttachmentKind::Equipment))
        });
        let temp_zone_grant = self.temporary_zone_cast_grant(spell, actor, &current, program, None);
        let static_exile_grant = self.static_exile_cast_grant(spell, actor, &current);
        self.collect_cast_mana_spend_policy(
            &current,
            actor,
            spell,
            current_spell,
            source,
            aura_or_equipment,
            temp_zone_grant.any_color,
            temp_zone_grant.any_type,
            &static_exile_grant,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_cast_mana_spend_policy(
        &self,
        current: &EvaluatedCharacteristics,
        actor: SeatId,
        spell: ObjectId,
        current_spell: &ObjectCharacteristics,
        source: &GameObject,
        aura_or_equipment: bool,
        temp_zone_any_color: bool,
        temp_zone_any_type: bool,
        static_exile_grant: &crate::effects::library_access::StaticExileCastGrant,
    ) -> crate::mana::ManaSpendPolicy {
        let mut flexible_any_type: Option<bool> = self.flexible_exile_mana(spell, actor);
        for permanent in current.objects.values().filter(|permanent| {
            permanent.zone == ObjectZone::Battlefield || permanent.is_active_command_conspiracy()
        }) {
            let Some(perm_ctrl) = permanent.active_rule_controller() else {
                continue;
            };
            for rule in permanent.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                            player,
                            filter,
                            ability_source: None,
                            any_type,
                        },
                    ..
                } = rule
                else {
                    continue;
                };
                let player_ok = match player {
                    crate::program::PlayerRelation::Controller => perm_ctrl == actor,
                    crate::program::PlayerRelation::Opponent => self
                        .characteristics
                        .is_opponent_of(self.window.participants(), perm_ctrl, actor),
                    crate::program::PlayerRelation::OtherPlayer => perm_ctrl != actor,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                if !player_ok {
                    continue;
                }
                if let Some(f) = filter
                    && (!self.spell_filter_matches_cast(
                        **f,
                        current_spell,
                        source,
                        actor,
                        aura_or_equipment,
                        permanent.entry_creature_type,
                        Some(perm_ctrl),
                    ) || !self.spell_filter_matches_chosen_name(
                        **f,
                        current_spell,
                        Some(permanent.object),
                    ))
                {
                    continue;
                }
                flexible_any_type = Some(flexible_any_type.unwrap_or(false) || *any_type);
            }
        }
        for (seat, rule) in &current.emblem_rules {
            let crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                        player,
                        filter,
                        ability_source: None,
                        any_type,
                    },
                ..
            } = rule
            else {
                continue;
            };
            let player_ok = match player {
                crate::program::PlayerRelation::Controller => *seat == actor,
                crate::program::PlayerRelation::Opponent => {
                    self.characteristics
                        .is_opponent_of(self.window.participants(), *seat, actor)
                }
                crate::program::PlayerRelation::OtherPlayer => *seat != actor,
                crate::program::PlayerRelation::AnyParticipant => true,
            };
            if !player_ok {
                continue;
            }
            if let Some(f) = filter
                && !self.spell_filter_matches_cast(
                    **f,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    Some(*seat),
                )
            {
                continue;
            }
            flexible_any_type = Some(flexible_any_type.unwrap_or(false) || *any_type);
        }
        for active in &self.temporary_rules {
            let Some(rule) = self.active_temporary_static(active, current) else {
                continue;
            };
            let crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                        player,
                        filter,
                        ability_source: None,
                        any_type,
                    },
                ..
            } = rule
            else {
                continue;
            };
            let player_ok =
                match player {
                    crate::program::PlayerRelation::Controller => active.controller == actor,
                    crate::program::PlayerRelation::Opponent => self
                        .characteristics
                        .is_opponent_of(self.window.participants(), active.controller, actor),
                    crate::program::PlayerRelation::OtherPlayer => active.controller != actor,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
            if !player_ok {
                continue;
            }
            if let Some(f) = filter
                && (!self.spell_filter_matches_cast(
                    **f,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    Some(active.controller),
                ) || !self.spell_filter_matches_chosen_name(
                    **f,
                    current_spell,
                    active.source_object,
                ))
            {
                continue;
            }
            flexible_any_type = Some(flexible_any_type.unwrap_or(false) || *any_type);
        }
        if temp_zone_any_color
            || temp_zone_any_type
            || static_exile_grant.any_color
            || static_exile_grant.any_type
        {
            flexible_any_type = Some(
                flexible_any_type.unwrap_or(false)
                    || temp_zone_any_type
                    || static_exile_grant.any_type,
            );
        }
        let conversions = current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield && p.controller == Some(actor))
            .flat_map(|p| p.active_battlefield_rules())
            .chain(
                current
                    .emblem_rules
                    .iter()
                    .filter(|(seat, _)| *seat == actor)
                    .map(|(_, rule)| rule),
            )
            .chain(self.temporary_rules.iter().filter_map(|active| {
                (active.controller == actor)
                    .then(|| self.active_temporary_static(active, current))
                    .flatten()
            }))
            .filter_map(|rule| match rule {
                crate::characteristics::StaticContinuousAbility::ManaSpendConversion {
                    from,
                    to,
                    colorless_only,
                    self_activations_only: false,
                    ..
                } => Some(crate::mana::ManaSpendConversionRule {
                    from: from.clone(),
                    to: to.clone(),
                    colorless_only: *colorless_only,
                }),
                _ => None,
            })
            .collect();
        crate::mana::ManaSpendPolicy {
            any_color: flexible_any_type,
            conversions,
        }
    }

    #[allow(clippy::too_many_arguments)] // One complete cast announcement plus an optional resolving parent.
    /// Quote the exact CR 601.2f effective mana cost for casting `spell` (normal or face-down)
    /// under current battlefield, emblem, temporary, commander-tax, and minimum-cost modifiers.
    /// Executes the exact same announcement and cost-calculation pipeline as real casting
    /// without mutating game state.
    pub fn quote_cast_mana_cost(
        &self,
        actor: SeatId,
        spell: ObjectId,
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
        face_down: Option<crate::face_down::FaceDownKind>,
        turn: Option<&TurnScheduler>,
    ) -> Option<ManaCost> {
        let mut quoted: Option<ManaCost> = None;
        if let Some(kind) = face_down {
            let current = self.current_characteristics(spell).ok()??;
            if current.zone != ObjectZone::Hand(actor)
                && !self.window.cards().get(spell).is_some_and(|object| {
                    self.commander_in_command(object, actor).is_some()
                        || (object.owner() == actor && self.warped_on(spell).is_some())
                })
            {
                return None;
            }
            if !current.abilities.face_up.iter().any(|&index| {
                current
                    .printed_text
                    .face_up_abilities
                    .get(index)
                    .is_some_and(|rule| rule.kind() == kind)
            }) {
                return None;
            }
            let mut announced = self.clone();
            announced.window.set_orientation(spell, Some(kind)).ok()?;
            let mut ignored_min: Option<RulesInteger> = None;
            let _ = announced.cast_in_context_inner(
                self.revision,
                actor,
                spell,
                target,
                payment,
                turn,
                None,
                Some((&mut quoted, &mut ignored_min, 0.into())),
            );
        } else {
            let mut ignored_min: Option<RulesInteger> = None;
            let _ = self.cast_in_context_inner(
                self.revision,
                actor,
                spell,
                target,
                payment,
                turn,
                None,
                Some((&mut quoted, &mut ignored_min, 0.into())),
            );
        }
        quoted
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub(super) fn cast_in_context(
        &self,
        expected: u64,
        actor: SeatId,
        spell: ObjectId,
        target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
        turn: Option<&TurnScheduler>,
        resolving_cast: Option<ResolvingCast<'_>>,
    ) -> Result<CastTransition, EffectError> {
        self.cast_in_context_inner(
            expected,
            actor,
            spell,
            target,
            payment,
            turn,
            resolving_cast,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn cast_in_context_inner(
        &self,
        expected: u64,
        actor: SeatId,
        spell: ObjectId,
        mut target: Option<TargetRef>,
        payment: crate::mana::CastingPayment,
        turn: Option<&TurnScheduler>,
        resolving_cast: Option<ResolvingCast<'_>>,
        quote_only: Option<(
            &mut Option<ManaCost>,
            &mut Option<RulesInteger>,
            RulesInteger,
        )>,
    ) -> Result<CastTransition, EffectError> {
        let resolving_parent = resolving_cast.map(|cast| cast.parent);
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let pre_cast_snapshot = payment.open_mana_window.then(|| Box::new(self.clone()));
        let source = self
            .window
            .cards()
            .get(spell)
            .ok_or(EffectError::UnknownObject)?;
        let hand_copy =
            if matches!(source.zone(), ObjectZone::Hand(_)) && source.face_down().is_none() {
                self.characteristics
                    .copied_definition_in_world(spell, self.window.cards(), &self.programs)
                    .map(|(p, _)| p)
            } else {
                None
            };
        let printed = hand_copy.or_else(|| source.base_program(&self.programs));
        let siege = resolving_cast.is_some_and(|cast| cast.kind == ExileCastAbility::Siege);
        let split = printed.and_then(|card| card.split.as_deref());
        if payment.fused {
            let Some(split) = split else {
                return Err(EffectError::InvalidCastResource);
            };
            if !split.fuse
                || split.aftermath
                || split.is_room()
                || source.zone() != ObjectZone::Hand(actor)
                || source.face_down().is_some()
                || resolving_cast.is_some()
                || payment.split_half.is_some()
                || payment.adventure
                || payment.disturb
                || payment.modal_back
                || payment.prototype
                || payment.prepare
            {
                return Err(EffectError::InvalidCastResource);
            }
        }
        let selected = if payment.fused {
            None
        } else {
            match (split, payment.split_half, payment.adventure) {
                (Some(split), half, false) => {
                    Some((split, half.unwrap_or(crate::program::SplitHalf::Left)))
                }
                (None, None, _) => None,
                _ => return Err(EffectError::InvalidCastResource),
            }
        };
        let aftermath = selected.is_some_and(|(split, half)| {
            split.aftermath && half == crate::program::SplitHalf::Right
        });
        let vengeance = payment.adventure
            && printed
                .and_then(|front| front.adventure.as_deref())
                .is_some_and(|adv| {
                    adv.spell_subtypes
                        .contains(&crate::program::SpellSubtype::Vengeance)
                });
        if (aftermath || vengeance) && !matches!(source.zone(), ObjectZone::Graveyard(_)) {
            return Err(EffectError::InvalidCastResource);
        }
        let own_aftermath =
            (aftermath || vengeance) && self.in_own_or_shared_graveyard(source.zone(), actor);
        let disturb = if payment.disturb {
            if !self.in_own_or_shared_graveyard(source.zone(), actor)
                || payment.adventure
                || payment.modal_back
                || payment.prototype
                || payment.prepare
                || payment.split_half.is_some()
                || payment.use_alternative
                || payment.alternative_cost_source.is_some()
                || resolving_cast.is_some()
            {
                return Err(EffectError::InvalidCastResource);
            }
            Some(
                printed
                    .and_then(|front| front.disturb.as_deref())
                    .ok_or(EffectError::InvalidCastResource)?,
            )
        } else {
            None
        };
        if (payment.modal_back || payment.prototype || payment.prepare)
            && (siege
                || payment.adventure
                || payment.split_half.is_some()
                || (usize::from(payment.modal_back)
                    + usize::from(payment.prototype)
                    + usize::from(payment.prepare)
                    > 1))
        {
            return Err(EffectError::InvalidCastResource);
        }
        if payment.prepare
            && (source.zone() != ObjectZone::Battlefield
                || source.controller() != Some(actor)
                || !self.characteristics.prepared.contains(&spell)
                || resolving_cast.is_some()
                || payment.use_alternative
                || payment.alternative_cost_source.is_some())
        {
            return Err(EffectError::InvalidCastResource);
        }
        if payment.prototype
            && (payment.use_alternative || payment.alternative_cost_source.is_some())
        {
            return Err(EffectError::InvalidCastResource);
        }
        let cast_transformed = if payment.use_alternative
            && source.face_down().is_none()
            && !siege
            && disturb.is_none()
            && !payment.modal_back
            && !payment.prototype
            && !payment.prepare
            && !payment.adventure
            && !payment.fused
            && payment.split_half.is_none()
            && !payment
                .objects
                .iter()
                .any(|r| matches!(r, crate::mana::CastResource::Escape(_)))
            && let Some(front) = printed
            && let Some(crate::program::ConditionalCastCost::CastTransformed(price)) =
                &front.conditional_cost
        {
            Some((
                front
                    .transform_back
                    .as_deref()
                    .ok_or(EffectError::InvalidCastResource)?,
                price,
            ))
        } else {
            None
        };
        let definition = if let Some(disturb) = disturb {
            Some(&disturb.back)
        } else if let Some((back, _)) = cast_transformed {
            Some(back)
        } else if siege {
            Some(
                printed
                    .and_then(|front| front.siege_back.as_deref())
                    .ok_or(EffectError::InvalidCastResource)?,
            )
        } else if payment.modal_back {
            let back = printed
                .and_then(|front| front.modal_back.as_deref())
                .ok_or(EffectError::InvalidCastResource)?;
            if back.has_type(CardType::Land) {
                return Err(EffectError::NotCastableSpell);
            }
            Some(back)
        } else if payment.prototype {
            Some(
                printed
                    .and_then(|front| front.prototype.as_deref())
                    .ok_or(EffectError::InvalidCastResource)?,
            )
        } else if payment.prepare {
            Some(
                printed
                    .and_then(|front| front.prepare_spell.as_deref())
                    .ok_or(EffectError::InvalidCastResource)?,
            )
        } else if let Some((split, half)) = selected {
            Some(
                split
                    .try_half(half)
                    .ok_or(EffectError::InvalidCastResource)?,
            )
        } else if payment.adventure {
            Some(
                printed
                    .and_then(|front| front.adventure.as_deref())
                    .ok_or(EffectError::InvalidCastResource)?,
            )
        } else {
            printed
        };
        let mut prepared_preview_spell: Option<ObjectId> = None;
        let proposed_cards =
            if siege || disturb.is_some() || payment.modal_back || cast_transformed.is_some() {
                let mut cards = self.window.cards().clone();
                cards
                    .select_reverse_spell(spell)
                    .map_err(StackWindowError::from)?;
                Some(cards)
            } else if payment.prototype {
                let mut cards = self.window.cards().clone();
                cards
                    .select_prototype(spell)
                    .map_err(StackWindowError::from)?;
                Some(cards)
            } else if payment.prepare {
                let spell_def = definition.ok_or(EffectError::InvalidCastResource)?;
                let mut cards = self.window.cards().clone();
                let copy_id = cards
                    .insert_spell_copy(actor, spell_def.clone())
                    .map_err(StackWindowError::from)?;
                prepared_preview_spell = Some(copy_id);
                Some(cards)
            } else if let Some((_, half)) = selected {
                let mut cards = self.window.cards().clone();
                cards
                    .select_split_half(spell, half)
                    .map_err(StackWindowError::from)?;
                Some(cards)
            } else if payment.adventure {
                let mut cards = self.window.cards().clone();
                cards
                    .select_adventure(spell)
                    .map_err(StackWindowError::from)?;
                Some(cards)
            } else {
                None
            };
        use crate::mana::CastResource;
        let foretold_turn = self.foretold_on(spell).filter(|_| source.owner() == actor);
        let from_foretell = foretold_turn.is_some();
        if let Some(placed) = foretold_turn
            && (placed >= turn.ok_or(TimingError::TurnRequired)?.position().number
                || payment.use_alternative)
        {
            return Err(EffectError::InvalidCastResource);
        }
        let plotted_turn = self
            .plotted_on(spell)
            .filter(|_| source.zone() == ObjectZone::Exile && source.owner() == actor);
        let warped = self
            .warped
            .get(&spell)
            .filter(|_| source.zone() == ObjectZone::Exile && source.owner() == actor);
        if let Some(warped) = warped
            && *warped >= turn.ok_or(TimingError::TurnRequired)?.position().number
        {
            return Err(EffectError::InvalidCastResource);
        }
        let from_plot = plotted_turn.is_some();
        if let Some(plotted_turn) = plotted_turn {
            let schedule = turn.ok_or(TimingError::TurnRequired)?;
            validate_main_phase(&self.window, Some(schedule), actor)?;
            if plotted_turn >= schedule.position().number || payment.use_alternative {
                return Err(EffectError::InvalidCastResource);
            }
        }
        let commander = self.commander_in_command(source, actor);
        let cast_from_command = resolving_cast
            .is_some_and(|cast| cast.kind == ExileCastAbility::Commander)
            && commander.is_some();
        let cast_graveyard_target = resolving_cast
            .as_ref()
            .is_some_and(|cast| cast.kind == ExileCastAbility::TargetedGraveyard)
            && self.in_own_or_shared_graveyard(source.zone(), actor);
        let cast_revealed = matches!(
            resolving_cast.as_ref().map(|value| value.kind),
            Some(ExileCastAbility::RevealedLibrary)
        ) && source.zone() == ObjectZone::Library(actor)
            && self.window.cards().library(actor).first() == Some(&spell);
        let cast_while_searching = resolving_cast
            .as_ref()
            .is_some_and(|cast| cast.kind == ExileCastAbility::WhileSearchingLibrary)
            && source.zone() == ObjectZone::Library(actor)
            && printed.is_some_and(|p| p.cast_while_searching_library);
        let owner_from_opp_hand = matches!(source.zone(), ObjectZone::Hand(holder) if self.characteristics.is_opponent_of(self.window.participants(), actor, holder))
            && source.owner() == actor
            && printed.is_some_and(|p| {
                p.continuous
                    .as_deref()
                    .into_iter()
                    .chain(&p.additional_battlefield_abilities)
                    .any(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::CastPermission {
                                permission:
                                    crate::characteristics::CastPermissionRule::OwnerMayCastFromOpponentHand,
                                ..
                            }
                        )
                    })
            });
        let from_hand = source.zone() == ObjectZone::Hand(actor) || owner_from_opp_hand;
        if from_hand
            && self.characteristics.ext.program_hands.contains(&actor)
            && self
                .window
                .cards()
                .iter()
                .find(|c| c.zone() == ObjectZone::Hand(actor))
                .map(GameObject::id)
                != Some(source.id())
        {
            return Err(EffectError::InvalidCastResource);
        }
        let cast_for_miracle = source.zone() == ObjectZone::Hand(source.owner())
            && resolving_cast.is_some_and(|cast| cast.kind == ExileCastAbility::Miracle);
        let cast_from_hand = cast_for_miracle
            || (from_hand
                && resolving_cast.is_some_and(|cast| cast.kind == ExileCastAbility::MatchingHand));
        let cast_immediate =
            resolving_cast.is_some_and(|cast| cast.kind == ExileCastAbility::ImmediateCast);
        if cast_immediate && matches!(source.zone(), ObjectZone::Battlefield | ObjectZone::Stack) {
            return Err(EffectError::InvalidCastResource);
        }
        if resolving_parent.is_some()
            && !cast_immediate
            && (!cast_from_command
                && !cast_graveyard_target
                && !cast_revealed
                && !cast_while_searching
                && !cast_from_hand
                && source.zone() != ObjectZone::Exile
                || (source.owner() != actor
                    && !resolving_cast.is_some_and(|cast| {
                        matches!(
                            cast.kind,
                            ExileCastAbility::FoundSpell
                                | ExileCastAbility::Siege
                                | ExileCastAbility::Miracle
                                | ExileCastAbility::Rebound
                                | ExileCastAbility::Suspend
                                | ExileCastAbility::Madness
                                | ExileCastAbility::Cascade
                        )
                    }))
                || (payment.use_alternative
                    && !resolving_cast.is_some_and(|cast| {
                        matches!(
                            cast.kind,
                            ExileCastAbility::Impulse | ExileCastAbility::WhileSearchingLibrary
                        )
                    })))
        {
            return Err(EffectError::InvalidCastResource);
        }
        let from_graveyard = self.in_own_or_shared_graveyard(source.zone(), actor);
        let in_any_graveyard = matches!(source.zone(), ObjectZone::Graveyard(_));
        let pre_eval = if from_graveyard || own_aftermath || disturb.is_some() {
            if let Some(ref prop) = proposed_cards {
                let active_plane_ids: Vec<ObjectId> = self
                    .window
                    .cards()
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Command)
                    .filter(|o| {
                        self.copiable_program(o.id())
                            .is_some_and(|p| p.has_type(CardType::Plane))
                    })
                    .map(GameObject::id)
                    .collect();
                Some(Arc::new(crate::characteristics::evaluate(
                    crate::characteristics::CharacteristicWorld {
                        active_player: self.window.active_player(),
                        active_planes: &active_plane_ids,
                        step: turn.map(|t| t.position().step).or(self.current_step),
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        entry_creature_types: &self.entry_creature_type_choices,
                        mana: &self.mana,
                        combat: self.combat.as_ref(),
                        cards: prop,
                        programs: &self.programs,
                        state: &self.characteristics,
                        vocabulary: &self.creature_vocabulary,
                        name_rules: &self.name_rules,
                    },
                )?))
            } else {
                Some(self.evaluated_characteristics_shared()?)
            }
        } else {
            None
        };
        let graveyard_view = pre_eval.as_ref().and_then(|ev| ev.get(spell));
        let gy_abilities_removed =
            graveyard_view.is_some_and(|v| v.abilities.cast_abilities_removed);
        if (own_aftermath || disturb.is_some() || (from_graveyard && cast_transformed.is_some()))
            && gy_abilities_removed
        {
            return Err(EffectError::InvalidCastResource);
        }
        let mayhem_alt_prog =
            definition.filter(|_| payment.adventure || payment.split_half.is_some());
        let granted_mayhem_cost = if from_graveyard && !gy_abilities_removed {
            pre_eval
                .as_ref()
                .and_then(|ev| self.static_granted_mayhem_cost(actor, spell, ev, mayhem_alt_prog))
        } else {
            None
        };
        let discarded_this_turn = self
            .cast_history
            .as_ref()
            .and_then(|h| h.discarded.get(&spell))
            == Some(&actor);
        let mayhem = from_graveyard
            && !gy_abilities_removed
            && payment.use_alternative
            && discarded_this_turn
            && (granted_mayhem_cost.is_some()
                || definition.is_some_and(|p| {
                    matches!(
                        p.conditional_cost,
                        Some(
                            crate::program::ConditionalCastCost::Mayhem(_)
                                | crate::program::ConditionalCastCost::MayhemHybrid(_)
                        )
                    )
                }));
        let escape_card_ids: Vec<ObjectId> = payment
            .objects
            .iter()
            .filter_map(|r| match r {
                CastResource::Escape(id) => Some(*id),
                _ => None,
            })
            .collect();
        let escape_cards = escape_card_ids.len();
        let escape_distinct_card_types = |ids: &[ObjectId]| -> usize {
            let mut types = BTreeSet::new();
            for &id in ids {
                if let Some(prog) = self.copiable_program(id) {
                    for ty in &prog.card_types {
                        types.insert(*ty);
                    }
                }
            }
            types.len()
        };
        let printed_escape_matches = from_graveyard
            && !gy_abilities_removed
            && payment.use_alternative
            && definition.is_some_and(|p| match &p.conditional_cost {
                Some(crate::program::ConditionalCastCost::Escape {
                    exile,
                    min_card_types,
                    ..
                }) => {
                    if *min_card_types > 0 {
                        escape_cards >= usize::from(*exile)
                            && escape_distinct_card_types(&escape_card_ids)
                                >= usize::from(*min_card_types)
                    } else {
                        usize::from(*exile) == escape_cards
                    }
                }
                _ => false,
            });
        let printed_escape_any = from_graveyard
            && !gy_abilities_removed
            && payment.use_alternative
            && definition.is_some_and(|p| {
                matches!(
                    p.conditional_cost,
                    Some(crate::program::ConditionalCastCost::Escape { .. })
                )
            });
        let granted_escape_matches = from_graveyard
            && payment.use_alternative
            && graveyard_view.is_some_and(|v| {
                v.keywords.iter().any(|kw| {
                    matches!(
                        kw,
                        KeywordAbility::EscapeEqualToManaCost { exile }
                            if usize::from(*exile) == escape_cards
                    )
                })
            });
        let via_granted_escape = granted_escape_matches && !printed_escape_matches;
        let via_escape = printed_escape_any || via_granted_escape;
        if escape_cards > 0 && !via_escape {
            return Err(EffectError::InvalidCastResource);
        }
        let mut discards = payment
            .objects
            .iter()
            .filter(|r| matches!(r, CastResource::Retrace(_) | CastResource::JumpStart(_)));
        let graveyard_discard = discards.next().copied();
        if discards.next().is_some()
            || (graveyard_discard.is_some() && (!from_graveyard || via_escape || mayhem))
        {
            return Err(EffectError::InvalidCastResource);
        }
        let may_pay_flashback = from_graveyard
            && !cast_graveyard_target
            && !mayhem
            && !via_escape
            && disturb.is_none()
            && graveyard_discard.is_none();
        let printed_flashback = may_pay_flashback
            && !gy_abilities_removed
            && definition.is_some_and(|p| p.flashback.is_some());
        let granted_flashback_by_keyword = may_pay_flashback
            && graveyard_view
                .is_some_and(|v| v.has_keyword(KeywordAbility::FlashbackEqualToManaCost));
        let static_granted_flashback: Option<Option<ManaCost>> = if may_pay_flashback {
            pre_eval.as_ref().and_then(|ev| {
                self.static_granted_flashback_cost(spell, actor, ev, mayhem_alt_prog)
            })
        } else {
            None
        };
        let granted_flashback = (may_pay_flashback
            && self.has_granted_flashback(spell, actor)
            && definition
                .is_some_and(|p| p.has_type(CardType::Instant) || p.has_type(CardType::Sorcery)))
            || granted_flashback_by_keyword
            || static_granted_flashback.is_some();
        let granted_flashback_override_cost = self
            .granted_flashback_costs
            .get(&spell)
            .cloned()
            .or_else(|| static_granted_flashback.flatten());
        if payment.use_granted_flashback
            && (!granted_flashback
                || payment.use_alternative
                || payment.graveyard_permission.is_some()
                || payment.alternative_cost_source.is_some()
                || resolving_parent.is_some())
        {
            return Err(EffectError::InvalidCastResource);
        }
        let via_granted_flashback = granted_flashback
            && (payment.use_granted_flashback
                || !printed_flashback && payment.graveyard_permission.is_none());
        let via_printed_flashback = printed_flashback && !via_granted_flashback;
        let via_flashback = via_granted_flashback || via_printed_flashback;
        if payment
            .objects
            .iter()
            .filter(|resource| matches!(resource, CastResource::RevealColorlessCreature(_)))
            .count()
            != usize::from(definition.is_some_and(|p| p.reveal_colorless_creature_cast_cost))
        {
            return Err(EffectError::InvalidCastResource);
        }
        if payment
            .objects
            .iter()
            .filter(|resource| matches!(resource, CastResource::SacrificeForSpell(_)))
            .count()
            != usize::from(definition.is_some_and(|p| p.sacrifice_creature_cast_cost))
        {
            return Err(EffectError::InvalidCastResource);
        }
        if payment
            .objects
            .iter()
            .filter(|r| matches!(r, CastResource::DiscardForSpell(_)))
            .count()
            != usize::from(definition.is_some_and(|p| p.discard_cast_cost))
        {
            return Err(EffectError::InvalidCastResource);
        }
        if payment
            .objects
            .iter()
            .filter(|resource| matches!(resource, CastResource::ExileGraveyardCreatureForSpell(_)))
            .count()
            != definition.map_or(0, |program| {
                usize::from(program.graveyard_creature_exile_cost)
            })
        {
            return Err(EffectError::InvalidCastResource);
        }
        let flashback_taps = payment
            .objects
            .iter()
            .filter(|resource| matches!(resource, CastResource::TapForFlashback(_)))
            .count();
        let needed_taps = if via_printed_flashback {
            definition.map_or(0, |p| usize::from(p.flashback_tap_white_creatures))
        } else {
            0
        };
        if flashback_taps != needed_taps {
            return Err(EffectError::InvalidCastResource);
        }
        let flashback_sacrifices = payment
            .objects
            .iter()
            .filter(|resource| matches!(resource, CastResource::FlashbackSacrifice(_)))
            .count();
        let required_flashback_sacrifices = if via_printed_flashback {
            definition.map_or(0, |program| program.flashback_sacrifice_creatures as usize)
        } else {
            0
        };
        if flashback_sacrifices != required_flashback_sacrifices {
            return Err(EffectError::InvalidCastResource);
        }
        let face_down_price = ManaCost::generic(3.into());
        let triggered_base_price = ManaCost::free();
        let cast_as_named_prog = if source.face_down().is_none()
            && (payment.use_alternative || definition.is_some_and(|p| p.has_type(CardType::Land)))
        {
            self.cast_as_though_named_program(actor, source)?
        } else {
            None
        };
        let program = cast_as_named_prog
            .as_ref()
            .or_else(|| source.face_down().map(|kind| kind.definition()))
            .or(definition)
            .ok_or(EffectError::NotCastableSpell)?;
        let cast_mutating = payment.use_alternative
            && !via_granted_escape
            && matches!(
                program.conditional_cost,
                Some(
                    crate::program::ConditionalCastCost::Mutate(_)
                        | crate::program::ConditionalCastCost::MutateHybrid(_)
                )
            );
        let cast_bestowed = payment.use_alternative
            && !via_granted_escape
            && matches!(
                program.conditional_cost,
                Some(crate::program::ConditionalCastCost::Bestow { .. })
            );
        let current = if from_foretell
            || cast_bestowed
            || payment.adventure
            || payment.modal_back
            || payment.prototype
            || payment.prepare
            || siege
            || disturb.is_some()
            || cast_transformed.is_some()
            || selected.is_some()
        {
            let mut face_up = self.characteristics.clone();
            face_up.foretold.remove(&spell);
            if cast_bestowed {
                face_up.bestowed_spells.insert(spell);
            }
            let active_plane_ids: Vec<ObjectId> = self
                .planechase
                .as_ref()
                .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
                .unwrap_or_default();
            Arc::new(evaluate(CharacteristicWorld {
                active_player: self.window.active_player(),
                active_planes: &active_plane_ids,
                participants: self.window.participants(),
                life: Some(&self.life),
                entry_creature_types: &self.entry_creature_type_choices,
                mana: &self.mana,
                combat: self.combat.as_ref(),
                cards: proposed_cards
                    .as_ref()
                    .unwrap_or_else(|| self.window.cards()),
                programs: &self.programs,
                state: &face_up,
                vocabulary: &self.creature_vocabulary,
                name_rules: &self.name_rules,
                step: turn.map(|t| t.position().step).or(self.current_step),
            })?)
        } else if let Some(ev) = pre_eval {
            ev
        } else {
            self.evaluated_characteristics_shared()?
        };
        let self_graveyard_permission = from_graveyard
            && !gy_abilities_removed
            && (current
                .get(spell)
                .and_then(|card| card.printed_text.graveyard_self_cast.as_ref())
                .is_some_and(|permission| match permission {
                    crate::program::GraveyardSelfCast::Unconditional
                    | crate::program::GraveyardSelfCast::WithExtraCost(_)
                    | crate::program::GraveyardSelfCast::WithAlternativeCost { .. }
                    | crate::program::GraveyardSelfCast::GraveyardOrExile => true,
                    crate::program::GraveyardSelfCast::WhileControllingSubtype(kind) => {
                        current.objects.values().any(|permanent| {
                            permanent.zone == ObjectZone::Battlefield
                                && permanent.controller == Some(actor)
                                && permanent.current_creature_subtypes.contains(kind)
                        })
                    }
                    crate::program::GraveyardSelfCast::ConditionalAlternative {
                        condition, ..
                    } => self
                        .resolve_value_expr_at(actor, &condition.left, None)
                        .ok()
                        .zip(self.resolve_value_expr_at(actor, &condition.right, None).ok())
                        .is_some_and(|(lhs, rhs)| condition.comparison.evaluate(&lhs, &rhs)),
                    crate::program::GraveyardSelfCast::BestowOnly => cast_bestowed,
                    crate::program::GraveyardSelfCast::MutateOnly => cast_mutating,
                })
                || (matches!(program.kind, ProgramKind::Spell(_))
                    && current
                        .get(spell)
                        .is_some_and(|v| v.has_keyword(KeywordAbility::BeamMeUpEqualToManaCost)))
                || (payment.use_alternative
                    && (matches!(
                        current
                            .get(spell)
                            .and_then(|c| c.printed_text.conditional_cost.as_ref()),
                        Some(crate::program::ConditionalCastCost::Harmonize(_))
                    ) || current.get(spell).is_some_and(|v| {
                        v.has_keyword(KeywordAbility::HarmonizeEqualToManaCost)
                    })))
                || current.get(spell).is_some_and(|card| {
                    card.printed_text
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&card.printed_text.additional_battlefield_abilities)
                        .any(|ab| {
                            let crate::characteristics::StaticContinuousAbility::CastPermission {
                                permission:
                                    crate::characteristics::CastPermissionRule::GraveyardSelfConditional {
                                        condition,
                                        ..
                                    },
                                ..
                            } = ab
                            else {
                                return false;
                            };
                            if matches!(condition.left, crate::program::ValueExpr::StateTrackInt(_))
                                || matches!(condition.right, crate::program::ValueExpr::StateTrackInt(_))
                            {
                                return self
                                    .resolve_value_expr_at(actor, &condition.left, None)
                                    .ok()
                                    .zip(self.resolve_value_expr_at(actor, &condition.right, None).ok())
                                    .is_some_and(|(lhs, rhs)| condition.comparison.evaluate(&lhs, &rhs));
                            }
                            let ctx = crate::characteristics::WorldEvalCtx {
                                active_player: self.window.active_player(),
                                step: turn.map(|t| t.position().step).or(self.current_step),
                                participants: self.window.participants(),
                                life: Some(&self.life),
                                combat: self.combat.as_ref(),
                                cards: self.window.cards(),
                                programs: &self.programs,
                                state: &self.characteristics,
                                objects: &current.objects,
                                source: spell,
                                controller: actor,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            crate::characteristics::eval_world_condition(&ctx, condition)
                        })
                }));
        let self_exile_permission = source.zone() == ObjectZone::Exile
            && source.owner() == actor
            && source.face_down().is_none()
            && (matches!(
                current
                    .get(spell)
                    .and_then(|card| card.printed_text.graveyard_self_cast.as_ref()),
                Some(crate::program::GraveyardSelfCast::GraveyardOrExile)
            ) || current.get(spell).is_some_and(|card| {
                card.printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&card.printed_text.additional_battlefield_abilities)
                    .any(|ab| {
                        let crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::ExileSelfConditional {
                                    condition,
                                },
                            ..
                        } = ab
                        else {
                            return false;
                        };
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: turn.map(|t| t.position().step).or(self.current_step),
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &current.objects,
                            source: spell,
                            controller: actor,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_condition(&ctx, condition)
                    })
            }));
        let static_exile_grant = if turn.is_some() {
            self.static_exile_cast_grant(spell, actor, &current)
        } else {
            library_access::StaticExileCastGrant::default()
        };
        let graveyard_permission_candidates = if in_any_graveyard
            && !cast_graveyard_target
            && !via_escape
            && !mayhem
            && !via_flashback
            && graveyard_discard.is_none()
            && turn.is_some()
        {
            let spell_view = current.get(spell);
            let is_creature = spell_view.is_some_and(|card| card.is_creature());
            let mut cands = Vec::new();
            for permanent in current.objects.values() {
                if permanent.zone != ObjectZone::Battlefield || permanent.controller != Some(actor)
                {
                    continue;
                }
                for ab in permanent
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&permanent.printed_text.additional_battlefield_abilities)
                {
                    let active = permanent.abilities.continuous == Some(ab.id())
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ab.id());
                    if !active {
                        continue;
                    }
                    match ab {
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            id,
                            permission:
                                crate::characteristics::CastPermissionRule::GraveyardCreatureCast,
                        } if from_graveyard
                            && is_creature
                            && (self.is_active_seat(actor) || self.window.is_active(actor))
                            && !self.source_cast_uses.contains(&(permanent.object, *id)) =>
                        {
                            cands.push(GraveyardPermissionCandidate {
                                source: permanent.object,
                                ability: *id,
                                once_each_turn: true,
                                exile_on_gy: false,
                                exile_on_leave_battlefield: false,
                                used_type: None,
                                entry_counter: None,
                                granted_triggers: Vec::new(),
                            });
                        }
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            id,
                            permission:
                                crate::characteristics::CastPermissionRule::GraveyardMatching {
                                    filter,
                                    once_each_turn,
                                    ..
                                },
                        } if from_graveyard
                            && (!*once_each_turn
                                || !self.source_cast_uses.contains(&(permanent.object, *id)))
                            && spell_view.is_some_and(|sv| {
                                self.matches_object_filter(
                                    **filter,
                                    sv,
                                    actor,
                                    Some(permanent.object),
                                    &BTreeSet::new(),
                                    &current,
                                )
                            }) =>
                        {
                            cands.push(GraveyardPermissionCandidate {
                                source: permanent.object,
                                ability: *id,
                                once_each_turn: *once_each_turn,
                                exile_on_gy: false,
                                exile_on_leave_battlefield: false,
                                used_type: None,
                                entry_counter: None,
                                granted_triggers: Vec::new(),
                            });
                        }
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            id,
                            permission:
                                crate::characteristics::CastPermissionRule::GraveyardMatchingOwnTurn {
                                    filter,
                                    once_each_turn,
                                    ..
                                },
                        } if from_graveyard
                            && (self.is_active_seat(actor) || self.window.is_active(actor))
                            && (!*once_each_turn
                                || !self.source_cast_uses.contains(&(permanent.object, *id)))
                            && spell_view.is_some_and(|sv| {
                                self.matches_object_filter(
                                    **filter,
                                    sv,
                                    actor,
                                    Some(permanent.object),
                                    &BTreeSet::new(),
                                    &current,
                                )
                            }) =>
                        {
                            cands.push(GraveyardPermissionCandidate {
                                source: permanent.object,
                                ability: *id,
                                once_each_turn: *once_each_turn,
                                exile_on_gy: false,
                                exile_on_leave_battlefield: false,
                                used_type: None,
                                entry_counter: None,
                                granted_triggers: Vec::new(),
                            });
                        }
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            id,
                            permission:
                                crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                        } if !spec.plot_from_zone
                            && !spec.grant_plot_equal_to_mana_cost
                            && spec.zones.contains(
                                &crate::characteristics::CastPermissionZone::Graveyard,
                            )
                            && (spec.any_zone_owner || from_graveyard)
                            && self.zone_cast_gy_history_ok(spec, spell)
                            && (!matches!(
                                spec.alt_cost,
                                crate::characteristics::CastPermissionAltCost::Sneak(_)
                            ) || payment.use_alternative)
                            && (!spec.own_turn_only
                                || self.is_active_seat(actor)
                                || self.window.is_active(actor))
                            && (!spec.once_each_turn
                                || !self.source_cast_uses.contains(&(permanent.object, *id)))
                            && self.zone_cast_max_mv_ok(
                                spec.max_mv.as_deref(),
                                spell_view,
                                actor,
                                permanent.object,
                                &current,
                            )
                            && spell_view.is_some_and(|sv| {
                                self.matches_object_filter(
                                    *spec.filter,
                                    sv,
                                    actor,
                                    Some(permanent.object),
                                    &BTreeSet::new(),
                                    &current,
                                )
                            }) =>
                        {
                            if spec.per_permanent_type_each_turn {
                                let used = self.source_cast_type_uses.get(&(permanent.object, *id));
                                let chosen_type = spell_view.and_then(|sv| {
                                    [
                                        CardType::Artifact,
                                        CardType::Battle,
                                        CardType::Creature,
                                        CardType::Enchantment,
                                        CardType::Planeswalker,
                                    ]
                                    .into_iter()
                                    .find(|ct| {
                                        sv.has_type(*ct)
                                            && !used.is_some_and(|set| set.contains(ct))
                                    })
                                });
                                if let Some(ct) = chosen_type {
                                    cands.push(GraveyardPermissionCandidate {
                                        source: permanent.object,
                                        ability: *id,
                                        once_each_turn: false,
                                        exile_on_gy: spec.exile_on_gy,
                                        exile_on_leave_battlefield: spec.exile_on_leave_battlefield,
                                        used_type: Some(ct),
                                        entry_counter: spec.entry_counter,
                                        granted_triggers: spec.granted_triggers.clone(),
                                    });
                                }
                            } else {
                                cands.push(GraveyardPermissionCandidate {
                                    source: permanent.object,
                                    ability: *id,
                                    once_each_turn: spec.once_each_turn,
                                    exile_on_gy: spec.exile_on_gy,
                                    exile_on_leave_battlefield: spec.exile_on_leave_battlefield,
                                    used_type: None,
                                    entry_counter: spec.entry_counter,
                                    granted_triggers: spec.granted_triggers.clone(),
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            for (seat, ab) in &current.emblem_rules {
                if *seat != actor {
                    continue;
                }
                match ab {
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id,
                        permission:
                            crate::characteristics::CastPermissionRule::GraveyardMatching {
                                filter, ..
                            },
                    } if from_graveyard
                        && spell_view.is_some_and(|sv| {
                            self.matches_object_filter(
                                **filter,
                                sv,
                                actor,
                                None,
                                &BTreeSet::new(),
                                &current,
                            )
                        }) =>
                    {
                        cands.push(GraveyardPermissionCandidate {
                            source: ObjectId::SENTINEL,
                            ability: *id,
                            once_each_turn: false,
                            exile_on_gy: false,
                            exile_on_leave_battlefield: false,
                            used_type: None,
                            entry_counter: None,
                            granted_triggers: Vec::new(),
                        });
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id,
                        permission:
                            crate::characteristics::CastPermissionRule::GraveyardMatchingOwnTurn {
                                filter,
                                ..
                            },
                    } if from_graveyard
                        && (self.is_active_seat(actor) || self.window.is_active(actor))
                        && spell_view.is_some_and(|sv| {
                            self.matches_object_filter(
                                **filter,
                                sv,
                                actor,
                                None,
                                &BTreeSet::new(),
                                &current,
                            )
                        }) =>
                    {
                        cands.push(GraveyardPermissionCandidate {
                            source: ObjectId::SENTINEL,
                            ability: *id,
                            once_each_turn: false,
                            exile_on_gy: false,
                            exile_on_leave_battlefield: false,
                            used_type: None,
                            entry_counter: None,
                            granted_triggers: Vec::new(),
                        });
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id,
                        permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    } if !spec.plot_from_zone
                        && !spec.grant_plot_equal_to_mana_cost
                        && spec
                            .zones
                            .contains(&crate::characteristics::CastPermissionZone::Graveyard)
                        && (spec.any_zone_owner || from_graveyard)
                        && self.zone_cast_gy_history_ok(spec, spell)
                        && (!spec.own_turn_only
                            || self.is_active_seat(actor)
                            || self.window.is_active(actor))
                        && !spec.once_each_turn
                        && self.zone_cast_max_mv_ok(
                            spec.max_mv.as_deref(),
                            spell_view,
                            actor,
                            ObjectId::SENTINEL,
                            &current,
                        )
                        && spell_view.is_some_and(|sv| {
                            self.matches_object_filter(
                                *spec.filter,
                                sv,
                                actor,
                                None,
                                &BTreeSet::new(),
                                &current,
                            )
                        }) =>
                    {
                        cands.push(GraveyardPermissionCandidate {
                            source: ObjectId::SENTINEL,
                            ability: *id,
                            once_each_turn: false,
                            exile_on_gy: spec.exile_on_gy,
                            exile_on_leave_battlefield: spec.exile_on_leave_battlefield,
                            used_type: None,
                            entry_counter: spec.entry_counter,
                            granted_triggers: spec.granted_triggers.clone(),
                        });
                    }
                    _ => {}
                }
            }
            cands
        } else {
            vec![]
        };
        let graveyard_permission = match (
            payment.graveyard_permission,
            graveyard_permission_candidates.as_slice(),
        ) {
            (Some(selected), candidates) => Some(
                candidates
                    .iter()
                    .find(|cand| cand.source == selected)
                    .cloned()
                    .ok_or(EffectError::InvalidCastResource)?,
            ),
            (None, []) => None,
            (None, [only]) => Some(only.clone()),
            (None, _) => return Err(EffectError::InvalidCastResource),
        };
        let available_types = self.free_exile_types_for(spell, actor, Some(program));
        let type_payment = match (payment.exile_cast_type, available_types.as_slice()) {
            (None, []) => None,
            (None, [only]) => Some(*only),
            (Some(chosen), available) if available.contains(&chosen) => Some(chosen),
            _ => return Err(EffectError::InvalidCastResource),
        };
        let temp_zone_grant = if turn.is_some() {
            self.temporary_zone_cast_grant(spell, actor, &current, Some(program), turn)
        } else {
            super::TemporaryZoneCastGrant::default()
        };
        let temp_zone_allowed = temp_zone_grant.zone_allowed;
        let temp_zone_free = temp_zone_grant.free;
        let temp_zone_any_color = temp_zone_grant.any_color;
        let temp_zone_any_type = temp_zone_grant.any_type;
        let temp_zone_exile_on_gy = temp_zone_grant.exile_on_gy;
        let temp_zone_consumed_idx = temp_zone_grant.consumed_idx;
        let temp_zone_cost_reduction = temp_zone_grant.cost_reduction;
        let from_free_exile = turn.is_some()
            && (self.may_cast_free_face(spell, actor, Some(program))
                || temp_zone_free
                || static_exile_grant.free);
        let via_exile_alt_cost = if turn.is_some() && source.zone() == ObjectZone::Exile {
            self.exile_alt_cost_grant(spell, actor)
        } else {
            None
        };
        if (from_free_exile || via_exile_alt_cost.is_some())
            && (payment.use_alternative || payment.alternative_cost_source.is_some())
        {
            return Err(EffectError::InvalidCastResource);
        }
        let from_exile_permission = turn.is_some()
            && (self.play_exile_permission(spell, actor, !payment.adventure)
                || self.may_cast_from_granted_exile(spell, actor)
                || static_exile_grant.allowed);
        let used_other_exile_permission = from_plot
            || from_foretell
            || warped.is_some()
            || self_exile_permission
            || resolving_parent.is_some()
            || (turn.is_some()
                && (self.play_exile_permission(spell, actor, !payment.adventure)
                    || self.may_cast_from_granted_exile(spell, actor)
                    || self.may_cast_free_face(spell, actor, Some(program))
                    || temp_zone_allowed));
        let static_exile_once_permission = if source.zone() == ObjectZone::Exile
            && (!used_other_exile_permission
                || static_exile_grant.free
                || static_exile_grant.any_color
                || static_exile_grant.any_type)
        {
            static_exile_grant.consumed_once
        } else {
            None
        };
        let library_top_once_permission = if turn.is_some()
            && resolving_parent.is_none()
            && !temp_zone_allowed
            && matches!(
                source.zone(),
                ObjectZone::Library(lib_owner)
                    if self.window.cards().library(lib_owner).first() == Some(&spell)
            ) {
            self.library_top_once_permission(&current, spell, actor)
        } else {
            None
        };
        let (outside_the_game_allowed, outside_the_game_once_permission) = if turn.is_some()
            && resolving_parent.is_none()
            && matches!(source.zone(), ObjectZone::OutsideTheGame(_))
        {
            let spell_view = current.get(spell);
            let mut unlimited = false;
            let mut once_cand: Option<(ObjectId, crate::characteristics::StaticAbilityId)> = None;
            for permanent in current.objects.values() {
                if permanent.zone != ObjectZone::Battlefield {
                    continue;
                }
                let controlled_by_actor = permanent.controller == Some(actor);
                for ab in permanent
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&permanent.printed_text.additional_battlefield_abilities)
                {
                    let active = permanent.abilities.continuous == Some(ab.id())
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ab.id());
                    if !active {
                        continue;
                    }
                    if let crate::characteristics::StaticContinuousAbility::CastPermission {
                        id,
                        permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    } = ab
                        && (controlled_by_actor || spec.any_player)
                        && spec.supports_outside_the_game_modifiers()
                        && spec
                            .zones
                            .contains(&crate::characteristics::CastPermissionZone::OutsideTheGame)
                        && (!spec.own_turn_only
                            || self.is_active_seat(actor)
                            || self.window.is_active(actor))
                        && (!spec.once_each_turn
                            || !self.source_cast_uses.contains(&(permanent.object, *id)))
                        && self.zone_cast_max_mv_ok(
                            spec.max_mv.as_deref(),
                            spell_view,
                            actor,
                            permanent.object,
                            &current,
                        )
                        && spell_view.is_some_and(|sv| {
                            self.matches_object_filter(
                                *spec.filter,
                                sv,
                                actor,
                                Some(permanent.object),
                                &BTreeSet::new(),
                                &current,
                            )
                        })
                    {
                        if spec.once_each_turn {
                            if once_cand.is_none() {
                                once_cand = Some((permanent.object, *id));
                            }
                        } else {
                            unlimited = true;
                        }
                    }
                }
            }
            if unlimited {
                (true, None)
            } else if let Some(once) = once_cand {
                (true, Some(once))
            } else {
                (false, None)
            }
        } else {
            (false, None)
        };
        let from_prepared_exile_host: Option<ObjectId> =
            if source.zone() == ObjectZone::Exile && source.is_spell_copy() {
                self.characteristics
                    .ext
                    .prepared_exile_copies
                    .iter()
                    .find_map(|(&perm, &cid)| {
                        (cid == spell
                            && self.characteristics.prepared.contains(&perm)
                            && self.window.cards().get(perm).is_some_and(|o| {
                                o.zone() == ObjectZone::Battlefield && o.controller() == Some(actor)
                            }))
                        .then_some(perm)
                    })
            } else {
                None
            };
        if !from_hand
            && !payment.prepare
            && from_prepared_exile_host.is_none()
            && resolving_parent.is_none()
            && !from_plot
            && !from_free_exile
            && !from_exile_permission
            && !self_exile_permission
            && !temp_zone_allowed
            && !outside_the_game_allowed
            && !(turn.is_some()
                && matches!(
                    source.zone(),
                    ObjectZone::Library(lib_owner)
                        if self.window.cards().library(lib_owner).first() == Some(&spell)
                            && {
                                // CR 202.3e / 601.2e: Evaluate top-of-library mana value filters
                                // using the spell's proposed stack MV (including chosen X).
                                if let Some(x) = payment.chosen_x.as_ref()
                                    && x.is_positive()
                                    && program.x_mana_symbols > 0
                                    && current.objects.contains_key(&spell)
                                {
                                    let mut proposed = (*current).clone();
                                    if let Some(view) = proposed.objects.get_mut(&spell) {
                                        let extra = x.times(&RulesInteger::from(i64::from(
                                            program.x_mana_symbols,
                                        )));
                                        view.defined.mana_value =
                                            view.defined.mana_value.plus(&extra);
                                    }
                                    self.library_top_access(&proposed, lib_owner, actor).playable
                                } else {
                                    self.library_top_access(&current, lib_owner, actor).playable
                                }
                            }
                ))
            && !from_foretell
            && warped.is_none()
            && commander.is_none()
            && !via_escape
            && !mayhem
            && !via_flashback
            && disturb.is_none()
            && !own_aftermath
            && graveyard_permission.is_none()
            && !self_graveyard_permission
            && !(turn.is_some() && self.may_cast_from_graveyard_by_permission(spell, actor))
            && graveyard_discard.is_none()
        {
            return Err(EffectError::NotOwnHand);
        }
        let eval_spell = prepared_preview_spell.unwrap_or(spell);
        let base_current_spell = current
            .get(eval_spell)
            .ok_or(EffectError::InconsistentProgram)?;
        // Some divided spells define X from the sacrificed permanent. It
        // is fixed before targets and shares are checked, even without {X}.
        let mut payment = payment;
        let sacrifice_x = program.division_from_sacrificed_mana_value();
        if sacrifice_x {
            let mut sacrificed = payment.objects.iter().filter_map(|cost| match cost {
                CastResource::SacrificeForSpell(id) => Some(*id),
                _ => None,
            });
            let value = sacrificed
                .next()
                .and_then(|id| self.permanent_mana_value(id))
                .ok_or(EffectError::InvalidCastResource)?;
            if sacrificed.next().is_some() || payment.chosen_x.as_ref().is_some_and(|x| *x != value)
            {
                return Err(EffectError::InvalidCastResource);
            }
            payment.chosen_x = Some(value);
        }
        // CR 202.3e: While being cast on the stack, a spell's mana value includes chosen X
        // multiplied by the number of {X} symbols in its mana cost (e.g. Sanctum Prelate,
        // Lavinia, Gaddock Teeg, Void Winnower).
        let current_spell_with_x;
        let current_spell = if source.face_down().is_none()
            && program.x_mana_symbols > 0
            && let Some(x) = payment.chosen_x.as_ref().filter(|x| x.is_positive())
        {
            let mut adjusted = base_current_spell.clone();
            let extra = x.times(&RulesInteger::from(i64::from(program.x_mana_symbols)));
            adjusted.defined.mana_value = adjusted.defined.mana_value.plus(&extra);
            current_spell_with_x = adjusted;
            &current_spell_with_x
        } else {
            base_current_spell
        };
        let aura_or_equipment = ((cast_bestowed
            || matches!(
                program.permanent().and_then(|p| p.attachment.as_ref()),
                Some(crate::attachment::AttachmentKind::Aura(_))
            ))
            && current_spell.has_type(CardType::Enchantment))
            || (current_spell.has_type(CardType::Artifact)
                && program.permanent().and_then(|p| p.attachment.as_ref())
                    == Some(&crate::attachment::AttachmentKind::Equipment));
        let cast_program = if source.face_down().is_some() {
            None
        } else {
            Some(program)
        };
        self.check_spell_cast_prohibitions(
            spell,
            source,
            actor,
            program,
            cast_program,
            current_spell,
            aura_or_equipment,
            &current,
            turn,
        )?;
        let mut alternative_life = false;
        let mut external_alt_flash = false;
        let mut via_granted_blitz = false;
        let external_alternative: Option<(
            ObjectId,
            crate::characteristics::StaticAbilityId,
            bool,
            ManaCost,
        )> = if let Some(source_id) = payment.alternative_cost_source {
            if turn.is_none()
                || source.face_down().is_some()
                || payment.use_alternative
                || via_flashback
                || via_escape
                || mayhem
                || from_foretell
                || from_plot
                || resolving_cast.is_some_and(|cast| {
                    !matches!(
                        cast.kind,
                        ExileCastAbility::Impulse | ExileCastAbility::WhileSearchingLibrary
                    )
                })
            {
                return Err(EffectError::InvalidCastResource);
            }
            let has_temp_pay_life = self.temporary_rules.iter().any(|active| {
                !active.consumed
                    && active.source_object == Some(source_id)
                    && active.resolved_players.contains(&actor)
                    && matches!(
                        &active.rule,
                        crate::program::TemporaryRuleKind::NextSpellModifier {
                            filter,
                            cost_override: Some(
                                crate::program::NextSpellCostOverride::PayLifeEqualToManaValue
                            ),
                            ..
                        } if filter.is_none_or(|f| {
                            self.matches_object_filter(
                                f,
                                current_spell,
                                active.controller,
                                active.source_object,
                                &BTreeSet::new(),
                                &current,
                            )
                        })
                    )
            });
            if has_temp_pay_life {
                None
            } else {
                let permanent = current
                    .get(source_id)
                    .filter(|p| p.zone == ObjectZone::Battlefield)
                    .ok_or(EffectError::InvalidCastResource)?;
                let controller_matches = permanent.controller == Some(actor);
                let mut matched: Option<(
                    crate::characteristics::StaticAbilityId,
                    bool,
                    bool,
                    ManaCost,
                )> = None;
                for ability in permanent
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&permanent.printed_text.additional_battlefield_abilities)
                {
                    let active = permanent.abilities.continuous == Some(ability.id())
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id());
                    if !active {
                        continue;
                    }
                    let spec = match ability {
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::FreeColorlessHandSpellOnce,
                        ..
                    } if controller_matches
                        && source.zone() == ObjectZone::Hand(actor)
                        && current_spell.current_colors.is_empty() =>
                    {
                        Some((true, false, ManaCost::free()))
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::PayLifeForEnchantmentOwnTurnOnce,
                        ..
                    } if controller_matches
                        && (self.is_active_seat(actor) || self.window.is_active(actor))
                        && current_spell.has_type(CardType::Enchantment) =>
                    {
                        Some((true, true, ManaCost::free()))
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::FreeSubtypeCreatureSpells(
                                subtype,
                            ),
                        ..
                    } if controller_matches
                        && current_spell.is_creature()
                        && current_spell.current_creature_subtypes.contains(subtype) =>
                    {
                        Some((false, false, ManaCost::free()))
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::FirstSpellRule {
                                filter,
                                own_turn_only,
                                each_player,
                                free,
                                pay_life_mv,
                                ..
                            },
                        ..
                    } if (*each_player || controller_matches)
                        && (*free || *pay_life_mv)
                        && (!*own_turn_only || self.is_active_seat(actor) || self.window.is_active(actor))
                        && self.spell_filter_matches_cast_with_source(
                            *filter,
                            current_spell,
                            source,
                            actor,
                            aura_or_equipment,
                            permanent.entry_creature_type,
                            Some(permanent.object),
                            Some(&current),
                            permanent.controller,
                        )
                        && (filter.ordinal_this_turn.is_some()
                            || self.prior_matching_spells_cast_this_turn(actor, *filter) == 0) =>
                    {
                        Some((!*each_player, *pay_life_mv, ManaCost::free()))
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::AlternativeForMatching {
                                filter,
                                mana,
                                once_each_turn,
                                own_turn_only,
                                pay_life_mv,
                                pay_generic_mv,
                                each_player,
                                grant_flash,
                                ..
                            },
                        ..
                    } if (*each_player || controller_matches)
                        && (!*own_turn_only || self.is_active_seat(actor) || self.window.is_active(actor))
                        && self.spell_filter_matches_cast_with_source(
                            *filter,
                            current_spell,
                            source,
                            actor,
                            aura_or_equipment,
                            permanent.entry_creature_type,
                            Some(source_id),
                            Some(&current),
                            permanent.controller,
                        ) =>
                    {
                        if *grant_flash {
                            external_alt_flash = true;
                        }
                        let resolved_mana = if *pay_generic_mv {
                            ManaCost::generic(current_spell.defined.mana_value.clone())
                        } else {
                            mana.clone()
                        };
                        Some((*once_each_turn, *pay_life_mv, resolved_mana))
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::AlternativeForMatchingWithRider {
                                filter,
                                mana,
                                grant_haste_and_sac_eot,
                            },
                        ..
                    } if controller_matches
                        && self.spell_filter_matches_cast_with_source(
                            *filter,
                            current_spell,
                            source,
                            actor,
                            aura_or_equipment,
                            permanent.entry_creature_type,
                            Some(source_id),
                            Some(&current),
                            permanent.controller,
                        ) =>
                    {
                        if *grant_haste_and_sac_eot
                            && matches!(program.kind, ProgramKind::Permanent(_))
                        {
                            via_granted_blitz = true;
                        }
                        Some((false, false, mana.clone()))
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                        ..
                    } if (controller_matches || spec.any_player)
                        && !spec.plot_from_zone
                        && !spec.grant_plot_equal_to_mana_cost
                        && (!spec.own_turn_only || self.is_active_seat(actor) || self.window.is_active(actor))
                        && self.zone_cast_ext_matches_zone(spec, source, actor, Some(source_id))
                        && self.zone_cast_max_mv_ok(
                            spec.max_mv.as_deref(),
                            Some(current_spell),
                            actor,
                            source_id,
                            &current,
                        )
                        && self.matches_object_filter(
                            *spec.filter,
                            current_spell,
                            actor,
                            Some(source_id),
                            &BTreeSet::new(),
                            &current,
                        ) =>
                    {
                        match &spec.alt_cost {
                            crate::characteristics::CastPermissionAltCost::Free => {
                                Some((spec.once_each_turn, false, ManaCost::free()))
                            }
                            crate::characteristics::CastPermissionAltCost::PayLifeEqualToManaValue => {
                                Some((spec.once_each_turn, true, ManaCost::free()))
                            }
                            crate::characteristics::CastPermissionAltCost::Mana(mana) => {
                                Some((spec.once_each_turn, false, mana.clone()))
                            }
                            crate::characteristics::CastPermissionAltCost::None
                            | crate::characteristics::CastPermissionAltCost::Sneak(_)
                            | crate::characteristics::CastPermissionAltCost::WaterbendManaValue => {
                                None
                            }
                        }
                    }
                    _ => None,
                };
                    if let Some((once, pay_life, alt_mana)) = spec
                        && (!once || !self.source_cast_uses.contains(&(source_id, ability.id())))
                    {
                        matched = Some((ability.id(), once, pay_life, alt_mana));
                        break;
                    }
                }
                let (ability_id, once, pay_life, alt_mana) =
                    matched.ok_or(EffectError::InvalidCastResource)?;
                alternative_life = pay_life;
                Some((source_id, ability_id, once, alt_mana))
            }
        } else if payment.use_alternative
            && turn.is_some()
            && source.face_down().is_none()
            && !via_flashback
            && !via_escape
            && !mayhem
            && !from_foretell
            && !from_plot
            && current_spell.printed_text.conditional_cost.is_none()
        {
            // Emblem & temporary-static `AlternativeForMatching` (e.g. Tamiyo, Field Researcher
            // emblem; Amped Raptor / The Infamous Cruelclaw temporary cast permissions).
            let mut matched: Option<(
                ObjectId,
                crate::characteristics::StaticAbilityId,
                bool,
                bool,
                ManaCost,
            )> = None;
            let mut try_alt_rule =
                |rule_src: ObjectId,
                 rule_ctrl: SeatId,
                 ability: &crate::characteristics::StaticContinuousAbility| {
                    if matched.is_some() {
                        return;
                    }
                    if let crate::characteristics::StaticContinuousAbility::CostModifier {
                        id,
                        modifier:
                            crate::characteristics::SpellCostModifier::AlternativeForMatching {
                                filter,
                                mana,
                                once_each_turn,
                                own_turn_only,
                                pay_life_mv,
                                pay_generic_mv,
                                each_player,
                                grant_flash,
                                ..
                            },
                    } = ability
                        && (*each_player || rule_ctrl == actor)
                        && (!*own_turn_only
                            || self.is_active_seat(actor)
                            || self.window.is_active(actor))
                        && (!*once_each_turn || !self.source_cast_uses.contains(&(rule_src, *id)))
                        && self.spell_filter_matches_cast_with_source(
                            *filter,
                            current_spell,
                            source,
                            actor,
                            aura_or_equipment,
                            None,
                            (rule_src != ObjectId::SENTINEL).then_some(rule_src),
                            Some(&current),
                            Some(rule_ctrl),
                        )
                    {
                        if *grant_flash {
                            external_alt_flash = true;
                        }
                        let resolved_mana = if *pay_generic_mv {
                            ManaCost::generic(current_spell.defined.mana_value.clone())
                        } else {
                            mana.clone()
                        };
                        matched =
                            Some((rule_src, *id, *once_each_turn, *pay_life_mv, resolved_mana));
                    }
                };
            for (seat, ability) in &current.emblem_rules {
                try_alt_rule(ObjectId::SENTINEL, *seat, ability);
            }
            for active in &self.temporary_rules {
                if let Some(ability) = self.active_temporary_static(active, &current) {
                    try_alt_rule(
                        active.source_object.unwrap_or(ObjectId::SENTINEL),
                        active.controller,
                        ability,
                    );
                }
            }
            matched.map(|(src, ability_id, once, pay_life, alt_mana)| {
                alternative_life = pay_life;
                (src, ability_id, once, alt_mana)
            })
        } else {
            None
        };
        let mut returns = payment.objects.iter().filter_map(|r| {
            if let CastResource::Sneak(id) = r {
                Some(*id)
            } else {
                None
            }
        });
        let granted_graveyard_sneak =
            if in_any_graveyard && payment.use_alternative && !via_granted_escape {
                self.granted_graveyard_sneak_cost(&current, current_spell, actor)
            } else {
                None
            };
        let sneak_defender = if payment.use_alternative
            && !via_granted_escape
            && (matches!(
                current_spell.printed_text.conditional_cost,
                Some(crate::program::ConditionalCastCost::Sneak { .. })
            ) || granted_graveyard_sneak.is_some())
        {
            if !(self.is_active_seat(actor) || self.window.is_active(actor))
                || turn.is_none_or(|t| t.position().step != crate::turn::Step::DeclareBlockers)
            {
                return Err(EffectError::InvalidCastResource);
            }
            Some(self.unblocked_defender(
                returns.next().ok_or(EffectError::InvalidCastResource)?,
                actor,
                &current,
            )?)
        } else {
            None
        };
        if returns.next().is_some() {
            return Err(EffectError::InvalidCastResource);
        }
        let mut consumed_temp_rules = Vec::new();
        let mut temporary_flash = external_alt_flash;
        let mut granted_next_spell_cascades: usize = 0;
        let mut granted_next_spell_storms: usize = 0;
        let mut granted_next_spell_demonstrates: usize = 0;
        for perm in current.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(p_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = ab
                    && (*any_player || p_ctrl == actor)
                    && matching.matches_characteristics(current_spell, aura_or_equipment, None)
                {
                    // Battlefield `GrantSpellAbility { Demonstrate }` is already triggered
                    // in `occurrence.rs` on `CastCompleted`; only temporary-rule Demonstrate
                    // grants need a delayed self-cast trigger here.
                    if matches!(
                        grant.as_ref(),
                        crate::characteristics::GrantedSpellKeyword::Storm
                    ) {
                        granted_next_spell_storms = granted_next_spell_storms.saturating_add(1);
                    }
                }
            }
        }
        for (seat, ab) in &current.emblem_rules {
            if let crate::characteristics::StaticContinuousAbility::CastPermission {
                permission:
                    crate::characteristics::CastPermissionRule::GrantSpellAbility {
                        any_player,
                        matching,
                        grant,
                    },
                ..
            } = ab
                && (*any_player || *seat == actor)
                && matching.matches_characteristics(current_spell, aura_or_equipment, None)
            {
                match grant.as_ref() {
                    crate::characteristics::GrantedSpellKeyword::Storm => {
                        granted_next_spell_storms = granted_next_spell_storms.saturating_add(1);
                    }
                    crate::characteristics::GrantedSpellKeyword::Demonstrate => {
                        granted_next_spell_demonstrates =
                            granted_next_spell_demonstrates.saturating_add(1);
                    }
                    _ => {}
                }
            }
        }
        let mut pending_next_spell_counters: Vec<(crate::effects::CounterKind, RulesInteger)> =
            Vec::new();
        // Every matching "next spell" effect is used by the cast, even when another
        // permission or ordinary timing already allows it. Commit consumption only
        // on the successful candidate below, after all cast checks have passed.
        for (rule_idx, active) in self.temporary_rules.iter().enumerate() {
            if !active.consumed
                && active.resolved_players.contains(&actor)
                && let crate::program::TemporaryRuleKind::NextSpellModifier {
                    filter,
                    entry_counters,
                    ..
                } = &active.rule
                && !entry_counters.is_empty()
                && filter.is_none_or(|f| {
                    self.matches_object_filter(
                        f,
                        current_spell,
                        active.controller,
                        active.source_object,
                        &BTreeSet::new(),
                        &current,
                    )
                })
            {
                for (kind, expr) in entry_counters {
                    let amt = match expr {
                        crate::program::ValueExpr::Literal(n) => n.clone(),
                        other => self.resolve_value_expr_with_source(
                            active.controller,
                            other,
                            None,
                            active.source_object,
                        )?,
                    };
                    if amt.is_positive() {
                        pending_next_spell_counters.push((*kind, amt));
                    }
                }
                consumed_temp_rules.push(rule_idx);
            }
            if self
                .next_spell_keyword_for_cast(active, &current, current_spell, actor)
                .is_some()
            {
                consumed_temp_rules.push(rule_idx);
            }
            if let Some(cast_kw) =
                self.next_spell_cast_keyword_for_cast(active, &current, current_spell, actor)
            {
                consumed_temp_rules.push(rule_idx);
                match cast_kw {
                    crate::program::NextSpellCastKeyword::Cascade => {
                        granted_next_spell_cascades = granted_next_spell_cascades.saturating_add(1);
                    }
                    crate::program::NextSpellCastKeyword::Storm => {
                        granted_next_spell_storms = granted_next_spell_storms.saturating_add(1);
                    }
                }
            }
            if !active.consumed
                && active.resolved_players.contains(&actor)
                && let crate::program::TemporaryRuleKind::NextSpellModifier {
                    filter,
                    grant_ability: Some(grant),
                    ..
                } = &active.rule
                && matches!(
                    grant.as_ref(),
                    crate::characteristics::GrantedSpellKeyword::Demonstrate
                )
                && filter.as_ref().is_none_or(|f| {
                    self.matches_object_filter(
                        *f,
                        current_spell,
                        active.controller,
                        None,
                        &BTreeSet::new(),
                        &current,
                    )
                })
            {
                granted_next_spell_demonstrates = granted_next_spell_demonstrates.saturating_add(1);
                consumed_temp_rules.push(rule_idx);
            }
            if let Some(crate::characteristics::StaticContinuousAbility::CastPermission {
                permission:
                    crate::characteristics::CastPermissionRule::GrantSpellAbility {
                        any_player,
                        matching,
                        grant,
                    },
                ..
            }) = self.active_temporary_static(active, &current)
                && (*any_player || active.controller == actor)
                && matching.matches_characteristics(current_spell, aura_or_equipment, None)
            {
                match grant.as_ref() {
                    crate::characteristics::GrantedSpellKeyword::Demonstrate => {
                        granted_next_spell_demonstrates =
                            granted_next_spell_demonstrates.saturating_add(1);
                    }
                    crate::characteristics::GrantedSpellKeyword::Storm => {
                        granted_next_spell_storms = granted_next_spell_storms.saturating_add(1);
                    }
                    _ => {}
                }
            }
            if let Some(crate::characteristics::StaticContinuousAbility::CastPermission {
                permission:
                    crate::characteristics::CastPermissionRule::GrantSpellCascade {
                        any_player,
                        matching,
                        count,
                        ..
                    },
                ..
            }) = self.active_temporary_static(active, &current)
                && (*any_player || active.controller == actor)
                && self.spell_filter_matches_cast_with_source(
                    *matching,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    active.source_object,
                    Some(&current),
                    Some(active.controller),
                )
            {
                granted_next_spell_cascades =
                    granted_next_spell_cascades.saturating_add(usize::from(count.get()));
            }
            if !active.consumed
                && active.resolved_players.contains(&actor)
                && let crate::program::TemporaryRuleKind::FilteredFlash {
                    filter, next_only, ..
                } = &active.rule
                && self.matches_object_filter(
                    *filter,
                    current_spell,
                    active.controller,
                    None,
                    &BTreeSet::new(),
                    &current,
                )
            {
                temporary_flash = true;
                if *next_only {
                    consumed_temp_rules.push(rule_idx);
                }
            }
        }
        let mut flash_extra_mana: Option<ManaCost> = None;
        let mut flash_extra_cost_active = false;
        let flash = sneak_defender.is_some()
            || (payment.use_alternative
                && !via_granted_escape
                && matches!(
                    program.conditional_cost,
                    Some(crate::program::ConditionalCastCost::Offering { .. })
                ))
            || current_spell.has_keyword(KeywordAbility::Flash)
            || self.spell_has_granted_keyword_in(
                &current,
                current_spell,
                actor,
                KeywordAbility::Flash,
                Some(aura_or_equipment),
            )
            || self.flash_through_cleanup.contains(&actor)
            || temporary_flash
            || current.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield
                && !perm.phased_out
                && perm
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&perm.printed_text.additional_battlefield_abilities)
                    .any(|ab| {
                        let active = perm.abilities.continuous == Some(ab.id())
                            || perm
                                .abilities
                                .additional_battlefield_abilities
                                .contains(&ab.id());
                        active
                            && matches!(
                                ab,
                                crate::characteristics::StaticContinuousAbility::CastPermission {
                                    permission: crate::characteristics::CastPermissionRule::Flash {
                                        any_player,
                                        matching,
                                    },
                                    ..
                                } if (*any_player || perm.controller == Some(actor))
                                    && self.spell_filter_matches_cast(
                                        *matching,
                                        current_spell,
                                        source,
                                        actor,
                                        aura_or_equipment,
                                        perm.entry_creature_type,
                                        perm.controller,
                                    )
                            )
                    })
            })
            || self.temporary_rules.iter().any(|active| {
                let Some(ab) = self.active_temporary_static(active, &current) else {
                    return false;
                };
                matches!(
                    ab,
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission: crate::characteristics::CastPermissionRule::Flash {
                            any_player,
                            matching,
                        },
                        ..
                    } if (*any_player || active.controller == actor)
                        && self.spell_filter_matches_cast(
                            *matching,
                            current_spell,
                            source,
                            actor,
                            aura_or_equipment,
                            None,
                            Some(active.controller),
                        )
                )
            });
        let has_flash_sac_cleanup = current_spell
            .printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(&current_spell.printed_text.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    crate::characteristics::StaticContinuousAbility::Restriction {
                        rule: crate::characteristics::StaticRestriction::FlashSacrificeAtCleanup,
                        ..
                    }
                )
            });
        let used_flash_sac_cleanup = has_flash_sac_cleanup
            && resolving_parent.is_none()
            && !current_spell.has_type(CardType::Instant)
            && validate_main_phase(&self.window, turn, actor).is_err();
        let mut flash = flash || has_flash_sac_cleanup;
        if !flash && let Some(self_flash) = &program.conditional_flash {
            match self_flash {
                crate::program::SelfFlashPermission::Condition(cond) => {
                    let resolved = cond
                        .substitute_chosen_x(&payment.chosen_x.clone().unwrap_or_else(|| 0.into()));
                    let lhs = self.resolve_value_expr_with_source(
                        actor,
                        &resolved.left,
                        None,
                        Some(spell),
                    )?;
                    let rhs = self.resolve_value_expr_with_source(
                        actor,
                        &resolved.right,
                        None,
                        Some(spell),
                    )?;
                    if resolved.comparison.evaluate(&lhs, &rhs) {
                        flash = true;
                    }
                }
                crate::program::SelfFlashPermission::PayExtraMana(extra) => {
                    if resolving_parent.is_none()
                        && !current_spell.has_type(CardType::Instant)
                        && validate_main_phase(&self.window, turn, actor).is_err()
                    {
                        flash = true;
                        flash_extra_mana = Some(extra.clone());
                    }
                }
                crate::program::SelfFlashPermission::PayExtraCost(_) => {
                    if resolving_parent.is_none()
                        && !current_spell.has_type(CardType::Instant)
                        && validate_main_phase(&self.window, turn, actor).is_err()
                    {
                        flash = true;
                        flash_extra_cost_active = true;
                    }
                }
                crate::program::SelfFlashPermission::IfTargets(filter) => {
                    if self.cast_target_matches_filter(target, &payment, **filter, actor, &current)
                    {
                        flash = true;
                    }
                }
            }
        }
        let mut spliced = self.prepare_splice(&payment.splice, actor, current_spell, &current)?;
        let mut mode_targets = Vec::new();
        let mut mode_clauses = Vec::new();
        let via_gy_alt_cost = if from_graveyard
            && !cast_graveyard_target
            && !via_flashback
            && !via_escape
            && !mayhem
            && disturb.is_none()
            && !own_aftermath
            && graveyard_discard.is_none()
            && graveyard_permission.is_none()
            && !temp_zone_allowed
            && resolving_parent.is_none()
            && external_alternative.is_none()
            && !from_free_exile
            && !payment.use_alternative
        {
            match current_spell.printed_text.graveyard_self_cast.as_ref() {
                Some(
                    crate::program::GraveyardSelfCast::WithAlternativeCost { mana, .. }
                    | crate::program::GraveyardSelfCast::ConditionalAlternative { mana, .. },
                ) => Some(mana),
                _ => None,
            }
        } else {
            None
        };
        let mut chose_modes_at_random = false;
        let mut selected_targets_at_random = false;
        let (cost, mut payload) = match &program.kind {
            ProgramKind::Spell(spell) => {
                if resolving_parent.is_none()
                    && !current_spell.has_type(CardType::Instant)
                    && !flash
                {
                    validate_main_phase(&self.window, turn, actor)?;
                }
                (
                    if via_printed_flashback {
                        current_spell
                            .printed_text
                            .flashback
                            .as_ref()
                            .ok_or(EffectError::NotCastableSpell)?
                    } else if spell.uncastable_mana_cost {
                        if from_free_exile
                            || resolving_parent.is_some()
                            || external_alternative.is_some()
                            || via_gy_alt_cost.is_some()
                            || via_exile_alt_cost.is_some()
                            || from_foretell
                            || from_plot
                            || cast_for_miracle
                            || cast_transformed.is_some()
                            || (payment.use_alternative
                                && current_spell.printed_text.conditional_cost.is_some())
                        {
                            &triggered_base_price
                        } else {
                            return Err(EffectError::NotCastableSpell);
                        }
                    } else {
                        &spell.cost
                    },
                    if payment.fused {
                        let split = split.ok_or(EffectError::InvalidCastResource)?;
                        let fused = self.compose_fused_spell(
                            program,
                            split,
                            &mut target,
                            &payment,
                            actor,
                            &current,
                            current_spell,
                        )?;
                        mode_clauses = fused.clauses;
                        mode_targets = fused.targets;
                        fused.payload
                    } else if spell.modes.is_some() {
                        if !payment.fixed_targets.is_empty() {
                            return Err(EffectError::UnexpectedTarget);
                        }
                        if target.is_some() {
                            return Err(EffectError::UnexpectedTarget);
                        }
                        let entwined = current_spell
                            .printed_text
                            .additional_cast_costs
                            .iter()
                            .enumerate()
                            .any(|(index, cost)| {
                                matches!(
                                    cost,
                                    crate::program::AdditionalCastCost::Entwine(_)
                                        | crate::program::AdditionalCastCost::EntwineExtra { .. }
                                ) && payment.additional.contains_key(&index)
                            });
                        let kicker_counts: BTreeMap<usize, usize> = program
                            .additional_cast_costs
                            .iter()
                            .enumerate()
                            .filter_map(|(index, cost)| {
                                if matches!(
                                    cost,
                                    crate::program::AdditionalCastCost::Kicker(_)
                                        | crate::program::AdditionalCastCost::Multikicker(_)
                                        | crate::program::AdditionalCastCost::MultikickerExtra {
                                            ..
                                        }
                                        | crate::program::AdditionalCastCost::KickerX(_)
                                        | crate::program::AdditionalCastCost::KickerExtra { .. }
                                        | crate::program::AdditionalCastCost::BuybackExtra { .. }
                                ) {
                                    payment
                                        .additional
                                        .get(&index)
                                        .and_then(RulesInteger::to_usize)
                                        .map(|n| (index, n))
                                } else {
                                    None
                                }
                            })
                            .collect();
                        let kicker_count: usize = kicker_counts.values().copied().sum();
                        let bonus_max_modes = resolving_cast
                            .and_then(|cast| cast.immediate_override)
                            .map_or(0, |ov| ov.bonus_max_modes);
                        let (body, modes, targets, mode_multi) = self.select_modes_with_kicker(
                            spell,
                            &payment.modes,
                            entwined,
                            kicker_count,
                            &kicker_counts,
                            payment.chosen_x.as_ref(),
                            &payment.target_division,
                            &current,
                            current_spell,
                            actor,
                            bonus_max_modes,
                            resolving_cast
                                .and_then(|cast| cast.immediate_override)
                                .map(|ov| &ov.mode_slots),
                        )?;
                        if spell.modes.as_ref().is_some_and(|m| {
                            (m.random
                                || matches!(
                                    m.dynamic_count.as_deref(),
                                    Some(crate::program::DynamicModalCount::Random(_))
                                ))
                                && !entwined
                                && !modes.is_empty()
                        }) {
                            chose_modes_at_random = true;
                        }
                        if mode_multi.selected_at_random {
                            selected_targets_at_random = true;
                        }
                        mode_clauses = modes
                            .iter()
                            .flat_map(modes::SelectedMode::clauses)
                            .cloned()
                            .collect();
                        mode_targets = targets;
                        StackPayload::from_modal_body(
                            body,
                            CopiableSpellTraits::from_program(program),
                            modes,
                            mode_multi,
                        )
                    } else {
                        if !payment.modes.is_empty() {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let printed_body = match &current_spell.printed_text.conditional_cost {
                            Some(
                                crate::program::ConditionalCastCost::Overload {
                                    each: unbracketed,
                                    ..
                                }
                                | crate::program::ConditionalCastCost::Cleave { unbracketed, .. }
                                | crate::program::ConditionalCastCost::CleaveHybrid {
                                    unbracketed,
                                    ..
                                },
                            ) if payment.use_alternative && !via_granted_escape => {
                                unbracketed.as_ref()
                            }
                            _ => &spell.body,
                        };
                        let mut body = printed_body
                            .for_target_payment(|cost| match cost {
                                crate::program::TargetPayment::Gift => {
                                    payment.gift_recipient.is_some()
                                }
                                crate::program::TargetPayment::Kicker(index) => payment
                                    .additional
                                    .get(&index)
                                    .is_some_and(RulesInteger::is_positive),
                            })
                            .into_owned();
                        // Lock X-dependent target predicates at announcement. Resolution
                        // rechecks the same bound contract after the spell is stacked.
                        if let Some(x) = payment.chosen_x.as_ref() {
                            let x = u32::try_from(x.to_usize().unwrap_or(0)).unwrap_or(u32::MAX);
                            body.target = Box::new(body.target.with_chosen_x(x));
                        }
                        if payment.use_alternative
                            && !via_granted_escape
                            && let Some(crate::program::ConditionalCastCost::Awaken {
                                counters,
                                ..
                            }) = &current_spell.printed_text.conditional_cost
                        {
                            let land_filter = crate::program::ObjectFilter::land().controlled();
                            let elemental_subtypes = self
                                .creature_vocabulary
                                .resolve_label("Elemental")
                                .map_or(crate::characteristics::SubtypeOperation::Keep, |elem| {
                                    crate::characteristics::SubtypeOperation::Add(
                                        crate::characteristics::InstructionSubtypeOperand::Literal(
                                            BTreeSet::from([elem]),
                                        ),
                                    )
                                });
                            let awaken_clause = ExecutableBody::new(
                                BodyTarget::Object {
                                    zone: crate::program::TargetZone::Battlefield,
                                    filter: land_filter,
                                },
                                vec![
                                    Instruction::MutateObject(Box::new(
                                        crate::toolbox::MutateObjectSpec::all(
                                            crate::toolbox::ObjectQuery::Targets,
                                            crate::toolbox::ObjectMutation::Counters(
                                                crate::toolbox::CounterOp::Add {
                                                    kind: CounterKind::PlusOne,
                                                    amount: crate::program::ValueExpr::Literal(
                                                        RulesInteger::from(i64::from(*counters)),
                                                    ),
                                                },
                                            ),
                                        ),
                                    )),
                                    Instruction::ApplyContinuous(Box::new(
                                        crate::toolbox::ApplyContinuousSpec::resolved_parts(
                                            crate::toolbox::ObjectQuery::Targets,
                                            crate::characteristics::ResolvedPartsSpec(vec![
                                                crate::characteristics::ResolvedPartSpec::Type(
                                                    crate::characteristics::TypeChangeSpec {
                                                        land_subtypes:
                                                            crate::characteristics::SubtypeOperation::Keep,
                                                        supertypes:
                                                            crate::characteristics::TypeOperation::Keep,
                                                        types: crate::characteristics::TypeOperation::Add(
                                                            BTreeSet::from([CardType::Creature]),
                                                        ),
                                                        subtypes: elemental_subtypes,
                                                    },
                                                ),
                                                crate::characteristics::ResolvedPartSpec::SetPT(
                                                    crate::characteristics::PowerToughness::zero(),
                                                ),
                                                crate::characteristics::ResolvedPartSpec::Abilities(
                                                    crate::characteristics::AbilityChange {
                                                        granted_keywords: BTreeSet::from([
                                                            crate::characteristics::KeywordAbility::Haste,
                                                        ]),
                                                        ..Default::default()
                                                    },
                                                ),
                                            ]),
                                            crate::characteristics::ResolvedDuration::NoStatedDuration,
                                        ),
                                    )),
                                ],
                            );
                            let has_fixed = body
                                .instructions
                                .iter()
                                .any(|op| matches!(op, Instruction::FixedTargetClause(_)));
                            if !has_fixed
                                && !matches!(
                                    *body.target,
                                    BodyTarget::None | BodyTarget::MultiTarget(_)
                                )
                            {
                                let orig = std::mem::replace(
                                    &mut body,
                                    ExecutableBody::new(BodyTarget::None, Vec::new()),
                                );
                                body.instructions
                                    .push(Instruction::FixedTargetClause(Box::new(orig)));
                            }
                            body.instructions
                                .push(Instruction::FixedTargetClause(Box::new(awaken_clause)));
                        }
                        let fixed_clause_count = body
                            .instructions
                            .iter()
                            .filter(|op| matches!(op, Instruction::FixedTargetClause(_)))
                            .count();
                        if fixed_clause_count > 0 {
                            let routed_single =
                                if fixed_clause_count == 1 && payment.fixed_targets.is_empty() {
                                    target.take().map(|t| [t])
                                } else {
                                    None
                                };
                            if target.is_some() {
                                return Err(EffectError::UnexpectedTarget);
                            }
                            let fixed_choices: &[TargetRef] = match &routed_single {
                                Some(single) => single.as_slice(),
                                None => &payment.fixed_targets,
                            };
                            let (body, segments, targets) = self.expand_fixed_clauses(
                                &body,
                                fixed_choices,
                                actor,
                                &current,
                                current_spell,
                            )?;
                            mode_clauses = segments
                                .iter()
                                .flat_map(modes::SelectedMode::clauses)
                                .cloned()
                                .collect();
                            mode_targets = targets;
                            let mut payload = StackPayload::from_body(
                                body,
                                Some(CopiableSpellTraits::from_program(program)),
                            );
                            if let StackPayload::Instructions(p) = &mut payload {
                                p.modes = segments;
                            }
                            payload
                        } else {
                            if !payment.fixed_targets.is_empty() {
                                return Err(EffectError::UnexpectedTarget);
                            }
                            StackPayload::from_body(
                                body,
                                Some(CopiableSpellTraits::from_program(program)),
                            )
                        }
                    },
                )
            }
            ProgramKind::Permanent(permanent) if !program.has_type(CardType::Land) => {
                if payment.fused || !payment.modes.is_empty() || !payment.fixed_targets.is_empty() {
                    return Err(EffectError::InvalidCastResource);
                }
                let cost = if let Some(disturb) = disturb {
                    &disturb.cost
                } else if let Some((_, transformed_price)) = cast_transformed {
                    transformed_price
                } else if source.face_down().is_some() {
                    &face_down_price
                } else if (from_free_exile
                    || resolving_parent.is_some()
                    || external_alternative.is_some()
                    || via_gy_alt_cost.is_some()
                    || via_exile_alt_cost.is_some()
                    || (payment.use_alternative
                        && current_spell.printed_text.conditional_cost.is_some()))
                    && permanent.casting_cost.is_none()
                {
                    &triggered_base_price
                } else {
                    permanent
                        .casting_cost
                        .as_ref()
                        .ok_or(EffectError::NotCastableSpell)?
                };
                if resolving_parent.is_none()
                    && !current_spell.has_type(CardType::Instant)
                    && !flash
                {
                    validate_main_phase(&self.window, turn, actor)?;
                }
                (cost, StackPayload::Permanent)
            }
            _ => return Err(EffectError::NotCastableSpell),
        };
        let enchant = if cast_bestowed {
            Some(crate::attachment::EnchantRestriction::Creature)
        } else {
            program
                .permanent()
                .and_then(|permanent| match &permanent.attachment {
                    Some(crate::attachment::AttachmentKind::Aura(enchant)) => Some(**enchant),
                    _ => None,
                })
        };
        let target_contract = if cast_mutating {
            BodyTarget::SINGLE_CREATURE
        } else {
            payload
                .body()
                .map(|body| body.target.as_ref().clone())
                .unwrap_or_else(|| enchant.map_or(BodyTarget::None, |value| value.target()))
        };
        let requires_own_combat = program.cast_during_own_combat
            || (payment.fused
                && split.is_some_and(|s| {
                    s.left.cast_during_own_combat || s.right.cast_during_own_combat
                }));
        if requires_own_combat
            && (!(self.is_active_seat(actor) || self.window.is_active(actor))
                || turn
                    .map(|s| s.position().step)
                    .or(self.current_step)
                    .is_none_or(|s| s.phase() != crate::turn::Phase::Combat))
        {
            return Err(EffectError::InvalidCastResource);
        }
        let via_alternative = via_flashback
            || via_gy_alt_cost.is_some()
            || via_exile_alt_cost.is_some()
            || payment.use_alternative
            || external_alternative.is_some();
        if payment.fused
            && let Some(split) = split
        {
            for half in [&split.left, &split.right] {
                if let Some(timing) = &half.cast_timing
                    && !self.cast_timing_satisfied_with_x(
                        timing,
                        source.id(),
                        actor,
                        turn,
                        payment.chosen_x.as_ref(),
                        via_alternative,
                    )?
                {
                    return Err(EffectError::InvalidCastResource);
                }
            }
        } else if let Some(timing) = &program.cast_timing
            && !self.cast_timing_satisfied_with_x(
                timing,
                source.id(),
                actor,
                turn,
                payment.chosen_x.as_ref(),
                via_alternative,
            )?
        {
            return Err(EffectError::InvalidCastResource);
        }
        if payload.body().is_some_and(|body| {
            matches!(
                body.instructions.as_slice(),
                [Instruction::ZoneOp(spec)]
                    if matches!(
                        spec.destination,
                        crate::toolbox::ZoneDest::Delayed(
                            crate::toolbox::DelayedZoneAction::ReturnChosenXGraveyardCreatures
                        )
                    )
            )
        }) {
            let schedule = turn.ok_or(TimingError::TurnRequired)?;
            if !self
                .opponents_of(actor)?
                .iter()
                .any(|seat| self.is_active_seat(*seat))
                || schedule.position().step.phase() != crate::turn::Phase::Combat
            {
                return Err(EffectError::InvalidCastResource);
            }
            if payment.chosen_x.clone().unwrap_or_else(|| 0.into())
                != RulesInteger::from_usize(payment.permanent_targets.len())
            {
                return Err(EffectError::InvalidCastResource);
            }
        }
        let resolved_bound_x = if payment.chosen_x.is_none()
            && program.x_mana_symbols == 0
            && let Some(body) = payload.body()
            && (body.has_x_target_count() || body.has_up_to_x_target_count())
            && let Some(Instruction::MutatePlayer(spec)) = body.instructions.first()
            && let crate::toolbox::PlayerMutation::BindResolutionX(expr) = &spec.op
        {
            let world_ctx = crate::characteristics::WorldEvalCtx {
                active_player: self.window.active_player(),
                step: self.current_step,
                participants: self.window.participants(),
                life: Some(&self.life),
                combat: self.combat.as_ref(),
                cards: self.window.cards(),
                programs: &self.programs,
                state: &self.characteristics,
                objects: &current.objects,
                source: spell,
                controller: actor,
                name_rules: &self.name_rules,
                trigger_subject: None,
                related_player: None,
                defending_player: None,
                mana: Some(&self.mana),
            };
            Some(crate::characteristics::eval_world_value_expr(&world_ctx, expr).max(0.into()))
        } else {
            None
        };
        let effective_x_target_bound = payment
            .chosen_x
            .clone()
            .or(resolved_bound_x)
            .unwrap_or_else(|| 0.into());
        if payload
            .body()
            .is_some_and(ExecutableBody::has_x_target_count)
            && effective_x_target_bound != RulesInteger::from_usize(payment.permanent_targets.len())
        {
            return Err(EffectError::InvalidCastResource);
        }
        if payload
            .body()
            .is_some_and(ExecutableBody::has_up_to_x_target_count)
            && RulesInteger::from_usize(payment.permanent_targets.len()) > effective_x_target_bound
        {
            return Err(EffectError::InvalidCastResource);
        }
        let one_per_opponent = matches!(target_contract, BodyTarget::Object { zone: crate::program::TargetZone::Battlefield, filter } if filter.is_opposing_even_mana_value());
        let target_bounds = payload
            .body()
            .and_then(ExecutableBody::permanent_target_bounds)
            .map(|bounds| {
                if payload.body().is_some_and(|body| {
                    matches!(
                        body.instructions.as_slice(),
                        [Instruction::ZoneOp(spec)]
                            if matches!(
                                spec.destination,
                                crate::toolbox::ZoneDest::Delayed(
                                    crate::toolbox::DelayedZoneAction::ReturnChosenXGraveyardCreatures
                                )
                            )
                    ) || body.has_x_target_count()
                        || body.has_up_to_x_target_count()
                }) {
                    (
                        payment.permanent_targets.len(),
                        payment.permanent_targets.len(),
                    )
                } else {
                    bounds
                }
            });
        if let Some(dependent) = payload.body().and_then(ExecutableBody::dependent_targets) {
            let primary = target.ok_or(EffectError::TargetRequired)?;
            if payment.permanent_targets.len() > dependent.maximum() {
                return Err(EffectError::InvalidCastResource);
            }
            for (index, &chosen) in payment.permanent_targets.iter().enumerate() {
                if self.protected_target_in_window(
                    chosen,
                    &protection::ProtectionSource::from(current_spell).with_controller(actor),
                    &current,
                ) || !self.legal_dependent_target(dependent, primary, chosen, &current)
                {
                    return Err(EffectError::IllegalTarget);
                }
                mode_targets.push(TargetChoice {
                    id: TargetId(
                        u32::try_from(index + 1).map_err(|_| EffectError::InvalidCastResource)?,
                    ),
                    clause: TargetClauseId(1),
                    target: chosen,
                });
            }
            mode_clauses = vec![
                TargetClause {
                    id: TargetClauseId(0),
                    minimum: 1,
                    maximum: 1,
                },
                TargetClause {
                    id: TargetClauseId(1),
                    minimum: 0,
                    maximum: dependent.maximum(),
                },
            ];
        } else if let Some((minimum, maximum)) = target_bounds {
            if target.is_some() || !(minimum..=maximum).contains(&payment.permanent_targets.len()) {
                return Err(EffectError::InvalidCastResource);
            }
            if let Some(body) = payload.body() {
                self.validate_multi_target_constraints(body, &payment.permanent_targets, &current)?;
            }
            for (ordinal, &chosen) in payment.permanent_targets.iter().enumerate() {
                if self.protected_target_in_window(
                    chosen,
                    &protection::ProtectionSource::from(current_spell).with_controller(actor),
                    &current,
                ) || !self.legal_target_kind_in(&target_contract, chosen, actor, &current)
                {
                    return Err(EffectError::IllegalTarget);
                }
                mode_targets.push(TargetChoice {
                    id: TargetId(
                        u32::try_from(ordinal).map_err(|_| EffectError::InvalidCastResource)?,
                    ),
                    clause: TargetClauseId(0),
                    target: chosen,
                });
            }
            self.enforce_must_target_rules(
                actor,
                &payment.permanent_targets,
                &target_contract,
                &protection::ProtectionSource::from(current_spell).with_controller(actor),
                &current,
            )?;
            let dynamic_division_total: Option<RulesInteger> = payload
                .body()
                .and_then(ExecutableBody::target_division_total)
                .or_else(|| {
                    let expr = payload
                        .body()
                        .and_then(ExecutableBody::target_division_expr)?;
                    let val = if expr.is_chosen_x() {
                        payment.chosen_x.clone().unwrap_or_else(|| 0.into())
                    } else {
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &current.objects,
                            source: spell,
                            controller: actor,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_value_expr(&ctx, expr)
                    };
                    Some(val.max(0.into()))
                });
            if let Some(total) = dynamic_division_total {
                let shares = &payment.target_division;
                if !total.is_divided_between(mode_targets.len(), shares)
                    || payment
                        .permanent_targets
                        .iter()
                        .copied()
                        .collect::<BTreeSet<_>>()
                        .len()
                        != shares.len()
                {
                    return Err(EffectError::InvalidCastResource);
                }
                let StackPayload::Instructions(bound) = &mut payload else {
                    return Err(EffectError::InconsistentProgram);
                };
                bound.target_division.extend(
                    mode_targets
                        .iter()
                        .zip(shares)
                        .map(|(choice, share)| (choice.id, share.clone())),
                );
            }
            if one_per_opponent {
                let StackPayload::Instructions(bound) = &mut payload else {
                    return Err(EffectError::InconsistentProgram);
                };
                let mut represented = BTreeSet::new();
                for choice in &mode_targets {
                    let TargetRef::Object(id) = choice.target else {
                        return Err(EffectError::IllegalTarget);
                    };
                    let seat = current
                        .get(id)
                        .and_then(|view| view.controller)
                        .ok_or(EffectError::IllegalTarget)?;
                    if !represented.insert(seat) {
                        return Err(EffectError::IllegalTarget);
                    }
                    bound.target_controllers.insert(choice.id, seat);
                }
            }
        } else if !payment.permanent_targets.is_empty() {
            return Err(EffectError::UnexpectedTarget);
        }
        let is_multi_target = target_contract.is_multi_target();
        if let BodyTarget::MultiTarget(multi_spec) = &target_contract {
            if target.is_some()
                || !payment.permanent_targets.is_empty()
                || !payment.fixed_targets.is_empty()
            {
                return Err(EffectError::UnexpectedTarget);
            }
            let (kicker_count, kicker_counts) =
                Self::target_kickers(&current_spell.printed_text, &payment);
            let (clauses, choices, random) = self.bind_spell_slots(
                multi_spec,
                &payment,
                actor,
                spell,
                current_spell,
                kicker_count,
                &kicker_counts,
                &current,
                &mut payload,
            )?;
            mode_clauses = clauses;
            mode_targets = choices;
            selected_targets_at_random |= random;
        } else if !payment.slot_targets.is_empty() {
            return Err(EffectError::UnexpectedTarget);
        }
        if !payment.target_division.is_empty()
            && !target_contract
                .multi_target()
                .is_some_and(|spec| spec.division_slot.is_some())
            && !matches!(
                &payload,
                StackPayload::Instructions(p) if !p.target_division.is_empty()
            )
            && payload
                .body()
                .and_then(ExecutableBody::target_division_total)
                .is_none()
            && payload
                .body()
                .and_then(ExecutableBody::target_division_expr)
                .is_none()
        {
            return Err(EffectError::InvalidCastResource);
        }
        match (&target_contract, target) {
            (_, None) if is_multi_target => {}
            (_, None) if target_bounds.is_some() => {}
            (BodyTarget::None, Some(_)) => return Err(EffectError::UnexpectedTarget),
            (BodyTarget::None, None) => {}
            (_, None) => return Err(EffectError::TargetRequired),
            (_, Some(target)) => {
                if self.protected_target_in_window(
                    target,
                    &protection::ProtectionSource::from(current_spell).with_controller(actor),
                    &current,
                ) {
                    return Err(EffectError::IllegalTarget);
                }
                let legal = if cast_mutating {
                    self.legal_mutation_target(source.owner(), target, &current)
                } else if let Some(enchant) = enchant {
                    self.aura_target_legal(enchant, target, actor, &current)
                } else {
                    self.legal_body_target_in(
                        payload.body().ok_or(EffectError::IllegalTarget)?,
                        target,
                        actor,
                        &current,
                    )
                };
                if !legal {
                    return Err(EffectError::IllegalTarget);
                }
                if let TargetRef::Object(target_obj) = target
                    && let Some(target_view) = current.get(target_obj)
                {
                    let excluded = BTreeSet::new();
                    let forbidden = program
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&program.additional_battlefield_abilities)
                        .any(|rule| {
                            let crate::characteristics::StaticContinuousAbility::CastTargetRestriction {
                                forbidden_filter,
                                ..
                            } = rule
                            else {
                                return false;
                            };
                            self.matches_object_filter(
                                **forbidden_filter,
                                target_view,
                                actor,
                                Some(spell),
                                &excluded,
                                &current,
                            )
                        });
                    if forbidden {
                        return Err(EffectError::IllegalTarget);
                    }
                }
                if enchant.is_none()
                    && let Some(body) = payload.body()
                {
                    self.enforce_must_target_rules(
                        actor,
                        &[target],
                        &body.target,
                        &protection::ProtectionSource::from(current_spell).with_controller(actor),
                        &current,
                    )?;
                }
            }
        }
        let mut emerge = payment.objects.iter().filter_map(|res| {
            if let CastResource::Emerge(id) = res {
                Some(*id)
            } else {
                None
            }
        });
        let sacrifice = emerge.next();
        // An explicit sacrifice selects emerge, even when the spell has another
        // alternative cost. Only the chosen cost may receive the reduction.
        let mut granted_emerge_cost = if sacrifice.is_some()
            && payment.use_alternative
            && !via_granted_escape
            && !matches!(
                current_spell.printed_text.conditional_cost,
                Some(crate::program::ConditionalCastCost::Emerge { .. })
            ) {
            self.granted_spell_cost(spell, actor, &current, |grant| {
                use crate::characteristics::GrantedSpellKeyword;
                match grant {
                    GrantedSpellKeyword::Emerge(price) => Some(price.clone()),
                    GrantedSpellKeyword::EmergeEqualToManaCost => Some(cost.clone()),
                    _ => None,
                }
            })
        } else {
            None
        };
        let emerge_type = match &current_spell.printed_text.conditional_cost {
            Some(crate::program::ConditionalCastCost::Emerge { from, .. })
                if payment.use_alternative && !via_granted_escape =>
            {
                Some(*from)
            }
            _ if granted_emerge_cost.is_some() => Some(CardType::Creature),
            _ => None,
        };
        let emerge_discount = match (emerge_type, sacrifice) {
            (None, None) => None,
            (Some(from), Some(id))
                if emerge.next().is_none()
                    && id != spell
                    && current.get(id).is_some_and(|s| {
                        s.zone == ObjectZone::Battlefield
                            && s.controller == Some(actor)
                            && s.has_type(from)
                    }) =>
            {
                let value = self
                    .permanent_mana_value(id)
                    .ok_or(EffectError::InvalidCastResource)?;
                Some(value)
            }
            _ => return Err(EffectError::InvalidCastResource),
        };
        let mut offering = payment.objects.iter().filter_map(|res| {
            if let CastResource::Offering(id) = res {
                Some(*id)
            } else {
                None
            }
        });
        let offering_sacrifice = offering.next();
        let offering_quality = match &current_spell.printed_text.conditional_cost {
            Some(crate::program::ConditionalCastCost::Offering { quality, .. })
                if payment.use_alternative && !via_granted_escape =>
            {
                Some(*quality)
            }
            _ => None,
        };
        let offering_discount = match (offering_quality, offering_sacrifice) {
            (None, None) => None,
            (Some(quality), Some(id))
                if offering.next().is_none()
                    && id != spell
                    && current.get(id).is_some_and(|s| {
                        s.zone == ObjectZone::Battlefield
                            && s.controller == Some(actor)
                            && match quality {
                                crate::program::OfferingQuality::Subtype(sub) => {
                                    s.current_creature_subtypes.contains(&sub)
                                }
                                crate::program::OfferingQuality::CardType(ct) => s.has_type(ct),
                            }
                    }) =>
            {
                let sac_cost = self
                    .permanent_mana_cost(id)
                    .ok_or(EffectError::InvalidCastResource)?;
                Some(sac_cost)
            }
            _ => return Err(EffectError::InvalidCastResource),
        };
        let required_hand_exiles = match &current_spell.printed_text.conditional_cost {
            Some(crate::program::ConditionalCastCost::ExileHandCards { count, .. })
                if payment.use_alternative && !via_granted_escape =>
            {
                usize::from(*count)
            }
            _ => 0,
        };
        let has_hand_exile_reduction = current_spell
            .printed_text
            .cast_reductions
            .iter()
            .any(|r| matches!(r, crate::program::CastReduction::ExileHandCards { .. }));
        if !has_hand_exile_reduction
            && payment
                .objects
                .iter()
                .filter(|resource| matches!(resource, CastResource::ExileHandForAlternative(_)))
                .count()
                != required_hand_exiles
        {
            return Err(EffectError::InvalidCastResource);
        }
        let required_taps = match &current_spell.printed_text.conditional_cost {
            Some(crate::program::ConditionalCastCost::TapPermanents { count, .. })
                if payment.use_alternative && !via_granted_escape =>
            {
                usize::from(*count)
            }
            _ => 0,
        };
        if payment
            .objects
            .iter()
            .filter(|resource| matches!(resource, CastResource::TapForAlternative(_)))
            .count()
            != required_taps
        {
            return Err(EffectError::InvalidCastResource);
        }
        let mut web = payment.objects.iter().filter_map(|resource| {
            if let CastResource::WebSlinging(id) = resource {
                Some(*id)
            } else {
                None
            }
        });
        let web_paid = payment.use_alternative
            && !via_granted_escape
            && matches!(
                current_spell.printed_text.conditional_cost,
                Some(crate::program::ConditionalCastCost::WebSlinging(_))
            );
        if web_paid {
            let id = web.next().ok_or(EffectError::InvalidCastResource)?;
            if !self
                .window
                .cards()
                .get(id)
                .is_some_and(|o| o.tapped() == Some(true))
                || !current.get(id).is_some_and(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.is_creature()
                        && o.controller == Some(actor)
                })
            {
                return Err(EffectError::InvalidCastResource);
            }
        }
        if web.next().is_some() {
            return Err(EffectError::InvalidCastResource);
        }
        let harmonize_paid = payment.use_alternative
            && !via_flashback
            && !via_granted_escape
            && (matches!(
                current_spell.printed_text.conditional_cost,
                Some(crate::program::ConditionalCastCost::Harmonize(_))
            ) || (from_graveyard
                && current_spell.has_keyword(KeywordAbility::HarmonizeEqualToManaCost)));
        let harmonize_power_discount: RulesInteger = if harmonize_paid {
            let mut harmonize_taps = payment.objects.iter().filter_map(|resource| {
                if let CastResource::TapCreatureForSpell(id) = resource {
                    Some(*id)
                } else {
                    None
                }
            });
            if let Some(tap_id) = harmonize_taps.next() {
                if harmonize_taps.next().is_some() {
                    return Err(EffectError::InvalidCastResource);
                }
                let Some(creature) = current.get(tap_id) else {
                    return Err(EffectError::InvalidCastResource);
                };
                if !self
                    .window
                    .cards()
                    .get(tap_id)
                    .is_some_and(|o| o.tapped() == Some(false))
                    || creature.zone != ObjectZone::Battlefield
                    || !creature.is_creature()
                    || creature.controller != Some(actor)
                    || creature.cant_become_tapped_except_attacking
                {
                    return Err(EffectError::InvalidCastResource);
                }
                creature
                    .power_toughness
                    .as_ref()
                    .map_or_else(|| 0.into(), |pt| pt.derived.power.clone().max(0.into()))
            } else {
                0.into()
            }
        } else {
            0.into()
        };
        let mut evoke_hybrid_symbols: Vec<crate::mana::HybridSymbol> = Vec::new();
        let mut selected_hybrid_variant = false;
        let mut via_granted_dash = false;
        let mut via_granted_evoke = false;
        let zone_cast_ext_alt = if turn.is_some()
            && external_alternative.is_none()
            && !from_free_exile
            && !from_plot
            && !from_foretell
            && !via_flashback
            && !via_escape
            && !mayhem
            && resolving_cast.is_none()
        {
            self.zone_cast_ext_alt_cost(
                &current,
                current_spell,
                source,
                actor,
                payment.use_alternative,
            )
        } else {
            None
        };
        let zone_cast_ext_once_permission = zone_cast_ext_alt.as_ref().and_then(|(once, _)| *once);
        let mut cost = if let Some((_, alt_cost)) = &zone_cast_ext_alt {
            match alt_cost {
                crate::characteristics::CastPermissionAltCost::Free
                | crate::characteristics::CastPermissionAltCost::WaterbendManaValue => {
                    ManaCost::free()
                }
                crate::characteristics::CastPermissionAltCost::PayLifeEqualToManaValue => {
                    alternative_life = true;
                    ManaCost::free()
                }
                crate::characteristics::CastPermissionAltCost::Mana(mana) => mana.clone(),
                crate::characteristics::CastPermissionAltCost::None
                | crate::characteristics::CastPermissionAltCost::Sneak(_) => cost.clone(),
            }
        } else if let Some((_, _, _, alt_mana)) = &external_alternative {
            alt_mana.clone()
        } else if from_foretell {
            if let Some(crate::program::ExileAction::Foretell { price, .. }) =
                &current_spell.printed_text.exile_action
            {
                price.clone()
            } else if let Some(discount) = self
                .characteristics
                .foretold_granted_discount
                .get(&spell)
                .copied()
                .or_else(|| {
                    current_spell.keywords.iter().find_map(|kw| match kw {
                        KeywordAbility::ForetellReduced { generic_discount } => {
                            Some(*generic_discount)
                        }
                        _ => None,
                    })
                })
            {
                if matches!(&program.kind, ProgramKind::Spell(s) if s.uncastable_mana_cost) {
                    return Err(EffectError::NotCastableSpell);
                }
                let mut discounted = cost.clone();
                discounted.generic = discounted
                    .generic
                    .minus(&i64::from(discount).into())
                    .max(0.into());
                discounted
            } else {
                return Err(EffectError::InvalidCastResource);
            }
        } else if resolving_cast.is_some_and(|cast| cast.kind == ExileCastAbility::Madness) {
            current_spell
                .printed_text
                .madness
                .as_ref()
                .ok_or(EffectError::InvalidCastResource)?
                .mana
                .clone()
        } else if cast_for_miracle {
            self.miracle_cost_for_card(source.owner(), spell, &current)
                .ok_or(EffectError::InvalidCastResource)?
        } else if let Some(ov) = resolving_cast.and_then(|cast| cast.immediate_override) {
            if ov.pay_life_equal_to_mv {
                alternative_life = true;
            }
            let mut price = if ov.without_paying_mana_cost {
                ManaCost::free()
            } else if ov.pay_suspend_cost {
                program
                    .exile_action
                    .as_ref()
                    .and_then(crate::program::ExileAction::suspend_mana_cost)
                    .ok_or(EffectError::InvalidCastResource)?
                    .clone()
            } else {
                if matches!(&program.kind, ProgramKind::Spell(s) if s.uncastable_mana_cost) {
                    return Err(EffectError::NotCastableSpell);
                }
                cost.clone()
            };
            if let Some(extra) = &ov.extra_mana_cost {
                price.generic = price.generic.plus(&extra.generic);
                for (&color, amount) in &extra.required {
                    let slot = price.required.entry(color).or_insert_with(|| 0.into());
                    *slot = slot.plus(amount);
                }
            }
            if let Some(red) = &ov.cost_reduction {
                price.generic = price.generic.minus(&red.generic).max(0.into());
                for (&color, amount) in &red.required {
                    if let Some(slot) = price.required.get_mut(&color) {
                        *slot = slot.minus(amount).max(0.into());
                        if !slot.is_positive() {
                            price.required.remove(&color);
                        }
                    }
                }
            }
            price
        } else if from_free_exile
            || from_plot
            || resolving_cast.is_some_and(|cast| {
                !matches!(
                    cast.kind,
                    ExileCastAbility::Impulse | ExileCastAbility::WhileSearchingLibrary
                )
            })
        {
            // CR 118.9a: Only one alternative cost may be applied to a spell. Casting without
            // paying its mana cost (Suspend, Cascade, Plot, Rebound, etc.) is already an
            // alternative cost, so another alternative cost (e.g. Impending, Overload) cannot
            // also be chosen.
            if payment.use_alternative || payment.alternative_cost_source.is_some() {
                return Err(EffectError::InvalidCastResource);
            }
            ManaCost::free()
        } else if via_granted_escape {
            if via_flashback {
                return Err(EffectError::InvalidCastResource);
            }
            if matches!(&program.kind, ProgramKind::Spell(s) if s.uncastable_mana_cost) {
                return Err(EffectError::NotCastableSpell);
            }
            cost.clone()
        } else if let Some((_, transformed_price)) = cast_transformed {
            if via_flashback {
                return Err(EffectError::InvalidCastResource);
            }
            transformed_price.clone()
        } else if payment.use_alternative {
            let has_temp_pay_life = current_spell.printed_text.conditional_cost.is_none()
                && self.temporary_rules.iter().any(|active| {
                    !active.consumed
                        && active.resolved_players.contains(&actor)
                        && matches!(
                            &active.rule,
                            crate::program::TemporaryRuleKind::NextSpellModifier {
                                filter,
                                cost_override: Some(
                                    crate::program::NextSpellCostOverride::PayLifeEqualToManaValue
                                ),
                                ..
                            } if filter.is_none_or(|f| {
                                self.matches_object_filter(
                                    f,
                                    current_spell,
                                    active.controller,
                                    active.source_object,
                                    &BTreeSet::new(),
                                    &current,
                                )
                            })
                        )
                });
            if let Some(price) = granted_emerge_cost.take() {
                if via_flashback || via_escape || mayhem {
                    return Err(EffectError::InvalidCastResource);
                }
                price
            } else if has_temp_pay_life {
                cost.clone()
            } else if current_spell.printed_text.conditional_cost.is_none()
                && mayhem
                && let Some(mayhem_cost) = granted_mayhem_cost.as_ref()
            {
                mayhem_cost.clone().unwrap_or_else(|| cost.clone())
            } else if current_spell.printed_text.conditional_cost.is_none()
                && let Some(dash_cost) = self.granted_dash_cost(spell, actor, cost, &current)
            {
                if via_flashback {
                    return Err(EffectError::InvalidCastResource);
                }
                via_granted_dash = true;
                dash_cost
            } else if current_spell.printed_text.conditional_cost.is_none()
                && let Some(evoke_cost) =
                    self.granted_spell_cost(spell, actor, &current, |grant| match grant {
                        crate::characteristics::GrantedSpellKeyword::Evoke(price) => {
                            Some(price.clone())
                        }
                        _ => None,
                    })
            {
                if via_flashback {
                    return Err(EffectError::InvalidCastResource);
                }
                via_granted_evoke = true;
                evoke_cost
            } else {
                use crate::program::ConditionalCastCost;
                let alternative = current_spell
                    .printed_text
                    .conditional_cost
                    .as_ref()
                    .ok_or(EffectError::InvalidCastResource)?;
                let eligible = match alternative {
                    ConditionalCastCost::EndStep { kind, .. }
                    | ConditionalCastCost::EndStepExtra { kind, .. } => {
                        *kind != crate::program::EndStepCast::Warp
                            || source.zone() == ObjectZone::Hand(actor)
                            || (from_graveyard
                                && current_spell.printed_text.graveyard_self_cast.is_some())
                    }
                    ConditionalCastCost::Emerge { .. } => emerge_discount.is_some(),
                    ConditionalCastCost::Overload { .. }
                    | ConditionalCastCost::Cleave { .. }
                    | ConditionalCastCost::CleaveHybrid { .. }
                    | ConditionalCastCost::Evoke(_)
                    | ConditionalCastCost::EvokeExtra { .. } => true,
                    ConditionalCastCost::CastTransformed(_) => cast_transformed.is_some(),
                    ConditionalCastCost::Sneak { .. } => sneak_defender.is_some(),
                    ConditionalCastCost::Mutate(_) => cast_mutating,
                    ConditionalCastCost::MutateHybrid(costs) => cast_mutating && !costs.is_empty(),
                    ConditionalCastCost::Bestow { .. } => cast_bestowed,
                    ConditionalCastCost::Escape {
                        exile,
                        min_card_types,
                        ..
                    } => {
                        via_escape
                            && if *min_card_types > 0 {
                                escape_cards >= usize::from(*exile)
                                    && escape_distinct_card_types(&escape_card_ids)
                                        >= usize::from(*min_card_types)
                            } else {
                                escape_cards == usize::from(*exile)
                            }
                    }
                    ConditionalCastCost::Prowl(_) => self
                        .cast_history
                        .as_ref()
                        .and_then(|h| h.combat_types.get(&actor))
                        .is_some_and(|types| {
                            !types.is_disjoint(&current_spell.current_creature_subtypes)
                        }),
                    ConditionalCastCost::Freerunning { .. } => self
                        .cast_history
                        .as_ref()
                        .is_some_and(|h| h.freerunning.contains(&actor)),
                    ConditionalCastCost::Mayhem(_) => mayhem,
                    ConditionalCastCost::MayhemHybrid(costs) => mayhem && !costs.is_empty(),
                    ConditionalCastCost::ExileHandCards { .. } => required_hand_exiles > 0,
                    ConditionalCastCost::TapPermanents { .. } => required_taps > 0,
                    ConditionalCastCost::WebSlinging(_) => web_paid,
                    ConditionalCastCost::ControlsCommander(_) => {
                        current.objects.values().any(|permanent| {
                            permanent.zone == ObjectZone::Battlefield
                                && permanent.controller == Some(actor)
                                && self
                                    .window
                                    .cards()
                                    .get(permanent.object)
                                    .and_then(|card| card.card_id())
                                    .is_some_and(|id| self.commanders.contains_key(&id))
                        })
                    }
                    ConditionalCastCost::Condition { condition, .. } => {
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: turn.map(|t| t.position().step).or(self.current_step),
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &current.objects,
                            source: spell,
                            controller: actor,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_condition(&ctx, condition)
                    }
                    ConditionalCastCost::Surge { .. } => {
                        turn.is_some()
                            && self.cast_history.as_ref().is_some_and(|history| {
                                history.casters.iter().any(|p| {
                                    crate::variants::are_teammates(&self.seat_teams, actor, *p)
                                })
                            })
                    }
                    ConditionalCastCost::Spectacle(_) => {
                        turn.is_some()
                            && self.cast_history.as_ref().is_some_and(|history| {
                                self.opponents_of(actor).is_ok_and(|opps| {
                                    history.lost_life.iter().any(|p| opps.contains(p))
                                })
                            })
                    }
                    ConditionalCastCost::Awaken { .. } | ConditionalCastCost::Impending { .. } => {
                        true
                    }
                    ConditionalCastCost::Offering { .. } => offering_discount.is_some(),
                    ConditionalCastCost::Harmonize(_) => {
                        from_graveyard || source.zone() == ObjectZone::Hand(actor)
                    }
                    ConditionalCastCost::Alternative { condition, .. } => {
                        condition.as_deref().is_none_or(|cond| {
                            let ctx = crate::characteristics::WorldEvalCtx {
                                active_player: self.window.active_player(),
                                step: turn.map(|t| t.position().step).or(self.current_step),
                                participants: self.window.participants(),
                                life: Some(&self.life),
                                combat: self.combat.as_ref(),
                                cards: self.window.cards(),
                                programs: &self.programs,
                                state: &self.characteristics,
                                objects: &current.objects,
                                source: spell,
                                controller: actor,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            crate::characteristics::eval_world_condition(&ctx, cond)
                        })
                    }
                };
                if via_flashback || !eligible {
                    return Err(EffectError::InvalidCastResource);
                }
                if let ConditionalCastCost::EvokeExtra { mana, extra_costs }
                | ConditionalCastCost::EndStepExtra {
                    mana, extra_costs, ..
                }
                | ConditionalCastCost::Alternative {
                    mana,
                    extra: extra_costs,
                    ..
                } = alternative
                {
                    let mut evoke_cost = mana.clone();
                    for extra in extra_costs {
                        if let Some(sym) = evoke_hybrid_symbol(extra) {
                            let slot = evoke_cost
                                .required
                                .entry(sym.first)
                                .or_insert_with(|| 0.into());
                            *slot = slot.plus(&1.into());
                            evoke_hybrid_symbols.push(sym);
                        }
                    }
                    evoke_cost
                } else if let crate::program::ConditionalCastCost::Sneak {
                    mana,
                    hybrid_symbols,
                }
                | crate::program::ConditionalCastCost::CleaveHybrid {
                    mana,
                    hybrid_symbols,
                    ..
                } = alternative
                {
                    evoke_hybrid_symbols.extend(hybrid_symbols.iter().copied());
                    mana.clone()
                } else if let crate::program::ConditionalCastCost::MutateHybrid(costs)
                | crate::program::ConditionalCastCost::MayhemHybrid(costs) = alternative
                {
                    if !payment.hybrid_choices.is_empty() {
                        let idx = match (costs.len(), payment.hybrid_choices.as_slice()) {
                            (2, [crate::mana::HybridSide::First]) => 0,
                            (2, [crate::mana::HybridSide::Second]) => 1,
                            (3, [a, b])
                                if !matches!(a, crate::mana::HybridSide::Third)
                                    && !matches!(b, crate::mana::HybridSide::Third) =>
                            {
                                usize::from(*a == crate::mana::HybridSide::Second)
                                    + usize::from(*b == crate::mana::HybridSide::Second)
                            }
                            (4, [a, b])
                                if !matches!(a, crate::mana::HybridSide::Third)
                                    && !matches!(b, crate::mana::HybridSide::Third) =>
                            {
                                usize::from(*a == crate::mana::HybridSide::Second) * 2
                                    + usize::from(*b == crate::mana::HybridSide::Second)
                            }
                            _ => return Err(EffectError::InvalidCastResource),
                        };
                        selected_hybrid_variant = true;
                        costs
                            .get(idx)
                            .cloned()
                            .ok_or(EffectError::InvalidCastResource)?
                    } else {
                        let mut supply: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                        if let Some(mp) = &payment.mana {
                            // Explicit `payment.mana.spend` already represents total mana spend
                            // (unrestricted + restricted per `prepare_restricted_mana_payment`).
                            for s in &mp.spend {
                                let slot = supply.entry(s.mana_type).or_insert_with(|| 0.into());
                                *slot = slot.plus(&s.amount);
                            }
                        } else {
                            for mt in [
                                ManaType::White,
                                ManaType::Blue,
                                ManaType::Black,
                                ManaType::Red,
                                ManaType::Green,
                                ManaType::Colourless,
                            ] {
                                let avail = self.unrestricted_mana(actor, mt);
                                if avail.is_positive() {
                                    supply.insert(mt, avail);
                                }
                            }
                            for r in &payment.restricted_mana {
                                let slot = supply.entry(r.mana_type).or_insert_with(|| 0.into());
                                *slot = slot.plus(&r.amount);
                            }
                        }
                        let total_supply = supply
                            .values()
                            .fold(RulesInteger::from(0), |acc, v| acc.plus(v));
                        let required_ok = |candidate: &ManaCost| -> bool {
                            candidate.required.iter().all(|(mt, req)| {
                                !req.is_positive()
                                    || supply.get(mt).is_some_and(|avail| avail >= req)
                            })
                        };
                        let fully_affordable = |candidate: &ManaCost| -> bool {
                            if !required_ok(candidate) {
                                return false;
                            }
                            let req_sum = candidate
                                .required
                                .values()
                                .fold(RulesInteger::from(0), |acc, v| acc.plus(v));
                            total_supply >= req_sum.plus(&candidate.generic)
                        };
                        costs
                            .iter()
                            .find(|candidate| fully_affordable(candidate))
                            .or_else(|| costs.iter().find(|candidate| required_ok(candidate)))
                            .or_else(|| costs.first())
                            .cloned()
                            .ok_or(EffectError::InvalidCastResource)?
                    }
                } else {
                    alternative.mana().clone()
                }
            }
        } else if let Some(sneak_mana) = &granted_graveyard_sneak {
            sneak_mana.clone()
        } else if let Some(gy_mana) = via_gy_alt_cost {
            gy_mana.clone()
        } else if let Some(exile_alt_mana) = &via_exile_alt_cost {
            exile_alt_mana.clone()
        } else if via_granted_flashback
            && let Some(override_cost) = granted_flashback_override_cost.as_ref()
        {
            override_cost.clone()
        } else if via_printed_flashback
            && !current_spell.printed_text.flashback_extra_costs.is_empty()
        {
            let mut fb_cost = cost.clone();
            for extra in &current_spell.printed_text.flashback_extra_costs {
                if let Some(sym) = evoke_hybrid_symbol(extra) {
                    let slot = fb_cost
                        .required
                        .entry(sym.first)
                        .or_insert_with(|| 0.into());
                    *slot = slot.plus(&1.into());
                    evoke_hybrid_symbols.push(sym);
                }
            }
            fb_cost
        } else {
            cost.clone()
        };
        let mut next_spell_free_used = false;
        for (rule_idx, active) in self.temporary_rules.iter().enumerate() {
            if active.consumed || !active.resolved_players.contains(&actor) {
                continue;
            }
            if let crate::program::TemporaryRuleKind::NextSpellModifier {
                filter,
                cost_override: Some(override_kind),
                ..
            } = &active.rule
                && filter.is_none_or(|f| {
                    self.matches_object_filter(
                        f,
                        current_spell,
                        active.controller,
                        active.source_object,
                        &BTreeSet::new(),
                        &current,
                    )
                })
            {
                match override_kind {
                    crate::program::NextSpellCostOverride::Free => {
                        cost = ManaCost::free();
                        consumed_temp_rules.push(rule_idx);
                        next_spell_free_used = true;
                        break;
                    }
                    crate::program::NextSpellCostOverride::PayLifeEqualToManaValue => {
                        consumed_temp_rules.push(rule_idx);
                        if payment.use_alternative
                            || (payment.alternative_cost_source.is_some()
                                && payment.alternative_cost_source == active.source_object)
                        {
                            cost = ManaCost::free();
                            alternative_life = true;
                            next_spell_free_used = true;
                        }
                        break;
                    }
                }
            }
        }
        if let Some(extra) = &flash_extra_mana {
            cost.generic = cost.generic.plus(&extra.generic);
            for (&color, amount) in &extra.required {
                let slot = cost.required.entry(color).or_insert_with(|| 0.into());
                *slot = slot.plus(amount);
            }
        }
        let pays_printed_cost = disturb.is_none()
            && !next_spell_free_used
            && !from_free_exile
            && external_alternative.is_none()
            && zone_cast_ext_alt.is_none()
            && via_gy_alt_cost.is_none()
            && via_exile_alt_cost.is_none()
            && source.face_down().is_none()
            && !via_printed_flashback
            && !(via_granted_flashback && granted_flashback_override_cost.is_some())
            && !from_foretell
            && !from_plot
            && (!payment.use_alternative || via_granted_escape)
            && resolving_cast.is_none_or(|cast| {
                matches!(
                    cast.kind,
                    ExileCastAbility::Impulse | ExileCastAbility::WhileSearchingLibrary
                )
            });
        let symbols = if !evoke_hybrid_symbols.is_empty() {
            evoke_hybrid_symbols.as_slice()
        } else if pays_printed_cost {
            program.hybrid_symbols.as_slice()
        } else {
            &[]
        };
        let hybrid_choices: &[crate::mana::HybridSide] = if selected_hybrid_variant {
            &[]
        } else {
            &payment.hybrid_choices
        };
        let mut phyrexian_life = cost
            .choose_hybrid(symbols, hybrid_choices)
            .ok_or(EffectError::InvalidCastResource)?;
        let life_price = source
            .face_down()
            .is_none()
            .then_some(program.additional_life_cost.as_ref())
            .flatten();
        let variable_kicker = current_spell
            .printed_text
            .additional_cast_costs
            .iter()
            .enumerate()
            .any(|(i, cost)| {
                matches!(cost, crate::program::AdditionalCastCost::KickerX(_))
                    && payment.additional.contains_key(&i)
            });
        let cast_for_madness =
            resolving_cast.is_some_and(|cast| cast.kind == ExileCastAbility::Madness);
        let priced_x_symbols = if cast_for_miracle {
            program.miracle.as_ref().map_or(0, |m| m.x_symbols)
        } else if cast_for_madness {
            current_spell
                .printed_text
                .madness
                .as_ref()
                .ok_or(EffectError::InvalidCastResource)?
                .x_symbols
        } else if from_foretell
            && let Some(crate::program::ExileAction::Foretell { x_symbols, .. }) =
                &current_spell.printed_text.exile_action
        {
            *x_symbols
        } else if via_printed_flashback {
            program.flashback_x_mana_symbols
        } else if via_granted_flashback && granted_flashback_override_cost.is_some() {
            0
        } else if payment.use_alternative
            && let Some(
                crate::program::ConditionalCastCost::EndStepExtra { x_symbols, .. }
                | crate::program::ConditionalCastCost::Overload { x_symbols, .. }
                | crate::program::ConditionalCastCost::Cleave { x_symbols, .. }
                | crate::program::ConditionalCastCost::CleaveHybrid { x_symbols, .. }
                | crate::program::ConditionalCastCost::Bestow { x_symbols, .. }
                | crate::program::ConditionalCastCost::Freerunning { x_symbols, .. }
                | crate::program::ConditionalCastCost::Surge { x_symbols, .. },
            ) = &current_spell.printed_text.conditional_cost
        {
            *x_symbols
        } else {
            program.x_mana_symbols
        };
        if payment.chosen_creature_type.is_some() {
            use crate::activated::{ExtraActivationCost, SourceActivationCost};
            use crate::program::AdditionalCastCost;
            let chooses_type = |cost: &ExtraActivationCost| {
                matches!(
                    cost,
                    ExtraActivationCost::SourceAction(SourceActivationCost::ChooseCreatureType)
                )
            };
            if !program.extra_cast_costs.iter().any(chooses_type)
                && !payment.additional.keys().any(|&index| matches!(current_spell.printed_text.additional_cast_costs.get(index),
                    Some(AdditionalCastCost::KickerExtra{extra,..} | AdditionalCastCost::BuybackExtra{extra,..} | AdditionalCastCost::EntwineExtra{extra,..} | AdditionalCastCost::MultikickerExtra{extra,..} | AdditionalCastCost::ReplicateExtra{extra,..}) if extra.iter().any(chooses_type))) {
                return Err(EffectError::InvalidCastResource);
            }
        }
        let active_kicker_extra_uses_x = current_spell
            .printed_text
            .additional_cast_costs
            .iter()
            .enumerate()
            .any(|(i, c)| {
                payment.additional.contains_key(&i)
                    && matches!(
                        c,
                        crate::program::AdditionalCastCost::KickerExtra { extra, .. }
                        | crate::program::AdditionalCastCost::BuybackExtra { extra, .. }
                        | crate::program::AdditionalCastCost::EntwineExtra { extra, .. }
                        | crate::program::AdditionalCastCost::MultikickerExtra { extra, .. }
                        | crate::program::AdditionalCastCost::ReplicateExtra { extra, .. }
                            if extra
                                .iter()
                                .any(crate::activated::ExtraActivationCost::uses_chosen_x)
                    )
            });
        let active_alt_extra_uses_x = payment.use_alternative
            && !via_granted_escape
            && matches!(
                &current_spell.printed_text.conditional_cost,
                Some(
                    crate::program::ConditionalCastCost::Alternative { extra, .. }
                        | crate::program::ConditionalCastCost::EvokeExtra {
                            extra_costs: extra,
                            ..
                        }
                        | crate::program::ConditionalCastCost::EndStepExtra {
                            extra_costs: extra,
                            ..
                        }
                        | crate::program::ConditionalCastCost::Bestow {
                            extra_costs: extra,
                            ..
                        }
                        | crate::program::ConditionalCastCost::Freerunning {
                            extra_costs: extra,
                            ..
                        }
                ) if extra
                    .iter()
                    .any(crate::activated::ExtraActivationCost::uses_chosen_x)
            );
        let active_gy_self_extra_uses_x = from_graveyard
            && matches!(
                current_spell.printed_text.graveyard_self_cast.as_ref(),
                Some(
                    crate::program::GraveyardSelfCast::WithExtraCost(extra)
                        | crate::program::GraveyardSelfCast::WithAlternativeCost { extra, .. }
                        | crate::program::GraveyardSelfCast::ConditionalAlternative { extra, .. }
                ) if extra
                    .iter()
                    .any(crate::activated::ExtraActivationCost::uses_chosen_x)
            );
        let active_flashback_extra_uses_x = via_printed_flashback
            && current_spell
                .printed_text
                .flashback_extra_costs
                .iter()
                .any(crate::activated::ExtraActivationCost::uses_chosen_x);
        let escalate_extra_costs = if let ProgramKind::Spell(spell) = &program.kind
            && let Some(spec) = &spell.modes
        {
            Self::escalate_extra_costs_for_modes(spec, payment.modes.len())
        } else {
            Vec::new()
        };
        let active_escalate_extra_uses_x = escalate_extra_costs
            .iter()
            .any(crate::activated::ExtraActivationCost::uses_chosen_x);
        let active_madness_extra_uses_x = cast_for_madness
            && current_spell
                .printed_text
                .madness
                .as_ref()
                .is_some_and(|m| {
                    m.extra_costs
                        .iter()
                        .any(crate::activated::ExtraActivationCost::uses_chosen_x)
                });
        let extra_cast_uses_x = program
            .extra_cast_costs
            .iter()
            .any(crate::activated::ExtraActivationCost::uses_chosen_x)
            || active_escalate_extra_uses_x
            || active_kicker_extra_uses_x
            || active_alt_extra_uses_x
            || active_gy_self_extra_uses_x
            || active_flashback_extra_uses_x
            || active_madness_extra_uses_x;
        let chosen_x = if sacrifice_x {
            payment.chosen_x.clone()
        } else if priced_x_symbols == 0
            && (!cast_for_miracle || program.x_mana_symbols == 0)
            && (!cast_for_madness || program.x_mana_symbols == 0)
            && !program.graveyard_exile_x_cost
            && !variable_kicker
            && !life_price.is_some_and(ValueExpr::is_chosen_x)
            && !extra_cast_uses_x
            || source.face_down().is_some()
        {
            if payment.chosen_x.is_some() {
                return Err(EffectError::InvalidCastResource);
            }
            None
        } else {
            let x = payment.chosen_x.clone().unwrap_or_else(|| 0.into());
            // An alternative price containing no X requires a choice of zero (CR 107.3b).
            let fixed_alternative = from_free_exile
                || external_alternative.is_some()
                || via_gy_alt_cost.is_some()
                || via_exile_alt_cost.is_some()
                || (via_printed_flashback
                    && priced_x_symbols == 0
                    && !active_flashback_extra_uses_x)
                || (from_foretell
                    && current_spell.printed_text.exile_action.is_some()
                    && priced_x_symbols == 0)
                || from_plot
                || resolving_cast.is_some_and(|cast| {
                    !matches!(
                        cast.kind,
                        ExileCastAbility::Impulse | ExileCastAbility::WhileSearchingLibrary
                    ) && !(cast.kind == ExileCastAbility::Madness
                        && (priced_x_symbols != 0 || active_madness_extra_uses_x))
                })
                || (payment.use_alternative
                    && !via_granted_escape
                    && priced_x_symbols == 0
                    && !active_alt_extra_uses_x);
            if x < 0.into()
                || (priced_x_symbols == 0 && (cast_for_miracle || cast_for_madness)
                    || program.x_mana_symbols != 0
                        && fixed_alternative
                        && !cast_for_miracle
                        && !cast_for_madness)
                    && x.is_positive()
            {
                return Err(EffectError::InvalidCastResource);
            }
            cost.generic = cost
                .generic
                .plus(&x.times(&i64::from(priced_x_symbols).into()));
            Some(x)
        };
        if (program.y_mana_symbols > 0 || program.z_mana_symbols > 0)
            && let ProgramKind::Spell(spell_def) = &program.kind
            && let Some(multi_spec) = spell_def.body.target.multi_target()
        {
            for (slot_idx, slot) in multi_spec.slots.iter().enumerate() {
                let chosen_len = payment.slot_targets.get(slot_idx).map_or(0, Vec::len);
                if matches!(slot.max, crate::program::TargetBound::ChosenY)
                    && program.y_mana_symbols > 0
                {
                    let y_cost = RulesInteger::from_usize(chosen_len)
                        .times(&i64::from(program.y_mana_symbols).into());
                    cost.generic = cost.generic.plus(&y_cost);
                }
                if matches!(slot.max, crate::program::TargetBound::ChosenZ)
                    && program.z_mana_symbols > 0
                {
                    let z_cost = RulesInteger::from_usize(chosen_len)
                        .times(&i64::from(program.z_mana_symbols).into());
                    cost.generic = cost.generic.plus(&z_cost);
                }
            }
        }
        let exile_count = payment
            .objects
            .iter()
            .filter(|resource| matches!(resource, CastResource::ExileGraveyardCardForSpell(_)))
            .count();
        let expected_exiles = if program.graveyard_exile_x_cost {
            chosen_x.clone().unwrap_or_else(|| 0.into())
        } else {
            0.into()
        };
        if RulesInteger::from_usize(exile_count) != expected_exiles {
            return Err(EffectError::InvalidCastResource);
        }
        let commander_tax_life = program.extra_cast_costs.iter().find_map(|c| match c {
            crate::activated::ExtraActivationCost::PayLife(
                crate::activated::ExtraLifeCost::CommanderTaxInstead { life, optional },
            ) => Some((*life, *optional)),
            _ => None,
        });
        let mut commander_tax_life_due: Option<RulesInteger> = None;
        if let Some(record) = commander.and_then(|card| self.commander_record(card)) {
            let prev_casts = record.command_zone_casts();
            if let Some((life_per_cast, _optional)) = commander_tax_life {
                if prev_casts.is_positive() {
                    commander_tax_life_due =
                        Some(prev_casts.times(&i64::from(life_per_cast).into()));
                }
            } else {
                cost.generic = cost.generic.plus(&prev_casts.times(&2.into()));
            }
        }
        let mut bought_back = false;
        let mut collected_evidence = program
            .extra_cast_costs
            .iter()
            .any(|c| matches!(c, crate::activated::ExtraActivationCost::CollectEvidence(_)));
        let mut kicked = BTreeMap::new();
        let mut replicated = BTreeMap::new();
        let mut granted_replicate = BTreeMap::new();
        let printed_costs = &current_spell.printed_text.additional_cast_costs;
        let grants = current.replicate_grants(actor, current_spell);
        for (&index, times) in &payment.additional {
            use crate::program::AdditionalCastCost;
            let derived;
            let ability = if let Some(printed) = printed_costs.get(index) {
                printed
            } else {
                let grant = grants
                    .get(index - printed_costs.len())
                    .ok_or(EffectError::InvalidCastResource)?;
                let mut price = program
                    .printed_mana_cost()
                    .cloned()
                    .ok_or(EffectError::InvalidCastResource)?;
                if let Some(x) = chosen_x.as_ref() {
                    price.generic = price
                        .generic
                        .plus(&x.times(&i64::from(program.x_mana_symbols).into()));
                }
                derived = AdditionalCastCost::Replicate(price);
                granted_replicate.insert(*grant, index);
                &derived
            };
            if !times.is_positive()
                || (!matches!(
                    ability,
                    AdditionalCastCost::Multikicker(_)
                        | AdditionalCastCost::MultikickerExtra { .. }
                        | AdditionalCastCost::Replicate(_)
                        | AdditionalCastCost::ReplicateExtra { .. }
                ) && times != &1.into())
            {
                return Err(EffectError::InvalidCastResource);
            }
            if matches!(
                ability,
                AdditionalCastCost::Buyback(_) | AdditionalCastCost::BuybackExtra { .. }
            ) {
                bought_back = true;
            } else if matches!(
                ability,
                AdditionalCastCost::Replicate(_) | AdditionalCastCost::ReplicateExtra { .. }
            ) {
                replicated.insert(index, times.clone());
            } else if !matches!(
                ability,
                AdditionalCastCost::Entwine(_) | AdditionalCastCost::EntwineExtra { .. }
            ) {
                kicked.insert(index, times.clone());
            }
            if matches!(
                ability,
                AdditionalCastCost::KickerExtra { extra, .. }
                    | AdditionalCastCost::BuybackExtra { extra, .. }
                    | AdditionalCastCost::EntwineExtra { extra, .. }
                    | AdditionalCastCost::MultikickerExtra { extra, .. }
                    | AdditionalCastCost::ReplicateExtra { extra, .. }
                    if extra.iter().any(|c| {
                        matches!(c, crate::activated::ExtraActivationCost::CollectEvidence(_))
                    })
            ) {
                collected_evidence = true;
            }
            if matches!(ability, AdditionalCastCost::KickerX(_)) {
                cost.generic = cost
                    .generic
                    .plus(chosen_x.as_ref().ok_or(EffectError::InvalidCastResource)?);
            }
            let price = ability.mana();
            cost.generic = cost.generic.plus(&price.generic.times(times));
            for (&color, price) in &price.required {
                let current = cost.required.entry(color).or_insert_with(|| 0.into());
                *current = current.plus(&price.times(times));
            }
        }
        let paid_sticker_kicker = if payment.sticker_kicker {
            let physical_card = self
                .window
                .cards()
                .get(spell)
                .ok_or(EffectError::InvalidCastResource)?;
            let sk_cost = self
                .static_granted_sticker_kicker_cost(&current, current_spell, physical_card, actor)
                .ok_or(EffectError::InvalidCastResource)?;
            cost.generic = cost.generic.plus(&sk_cost.generic);
            for (&color, amount) in &sk_cost.required {
                let existing = cost.required.entry(color).or_insert_with(|| 0.into());
                *existing = existing.plus(amount);
            }
            true
        } else {
            false
        };
        for addition in &spliced {
            cost.generic = cost.generic.plus(&addition.cost.generic);
            for (&color, amount) in &addition.cost.required {
                let existing = cost.required.entry(color).or_insert_with(|| 0.into());
                *existing = existing.plus(amount);
            }
        }
        if let ProgramKind::Spell(spell) = &program.kind
            && let Some(spec) = &spell.modes
        {
            if !spec.mode_costs.is_empty() {
                for choice in &payment.modes {
                    let mode_price = spec
                        .mode_costs
                        .get(usize::from(choice.mode))
                        .ok_or(EffectError::InvalidCastResource)?;
                    cost.generic = cost.generic.plus(&mode_price.generic);
                    for (&color, amount) in &mode_price.required {
                        let existing = cost.required.entry(color).or_insert_with(|| 0.into());
                        *existing = existing.plus(amount);
                    }
                }
            }
            if let Some(esc) = &spec.escalate_mana {
                let extra = payment.modes.len().saturating_sub(1);
                if extra > 0 {
                    let times = RulesInteger::from_usize(extra);
                    cost.generic = cost.generic.plus(&esc.generic.times(&times));
                    for (&color, amount) in &esc.required {
                        let existing = cost.required.entry(color).or_insert_with(|| 0.into());
                        *existing = existing.plus(&amount.times(&times));
                    }
                }
            }
        }
        if source.face_down().is_none()
            && let Some(per_extra) = &program.per_extra_target_cost
        {
            let extra_targets =
                (usize::from(target.is_some()) + mode_targets.len()).saturating_sub(1);
            if extra_targets > 0 {
                let times = RulesInteger::from_usize(extra_targets);
                cost.generic = cost.generic.plus(&per_extra.generic.times(&times));
                for (&color, amount) in &per_extra.required {
                    let existing = cost.required.entry(color).or_insert_with(|| 0.into());
                    *existing = existing.plus(&amount.times(&times));
                }
            }
        }
        let keyword_cast_matches = |kind: crate::characteristics::CastKeywordCostKind| -> bool {
            use crate::characteristics::CastKeywordCostKind as K;
            use crate::program::{ConditionalCastCost, EndStepCast};
            match kind {
                K::Dash => {
                    payment.use_alternative
                        && !via_granted_escape
                        && (via_granted_dash
                            || matches!(
                                current_spell.printed_text.conditional_cost,
                                Some(
                                    ConditionalCastCost::EndStep {
                                        kind: EndStepCast::Dash,
                                        ..
                                    } | ConditionalCastCost::EndStepExtra {
                                        kind: EndStepCast::Dash,
                                        ..
                                    },
                                )
                            ))
                }
                K::Blitz => {
                    payment.use_alternative
                        && !via_granted_escape
                        && matches!(
                            current_spell.printed_text.conditional_cost,
                            Some(
                                ConditionalCastCost::EndStep {
                                    kind: EndStepCast::Blitz,
                                    ..
                                } | ConditionalCastCost::EndStepExtra {
                                    kind: EndStepCast::Blitz,
                                    ..
                                },
                            )
                        )
                }
                K::Warp => {
                    payment.use_alternative
                        && !via_granted_escape
                        && matches!(
                            current_spell.printed_text.conditional_cost,
                            Some(
                                ConditionalCastCost::EndStep {
                                    kind: EndStepCast::Warp,
                                    ..
                                } | ConditionalCastCost::EndStepExtra {
                                    kind: EndStepCast::Warp,
                                    ..
                                },
                            )
                        )
                }
                K::Flashback => via_flashback,
                K::Buyback => bought_back,
                K::Bestow => cast_bestowed,
                K::Evoke => {
                    payment.use_alternative
                        && !via_granted_escape
                        && matches!(
                            current_spell.printed_text.conditional_cost,
                            Some(
                                ConditionalCastCost::Evoke(_)
                                    | ConditionalCastCost::EvokeExtra { .. }
                            )
                        )
                }
                K::Mutate => cast_mutating,
                K::Escape => via_escape,
                K::Foretell => from_foretell,
                K::Madness => {
                    resolving_cast.is_some_and(|cast| cast.kind == ExileCastAbility::Madness)
                }
                K::Kicker => !kicked.is_empty(),
                K::Spectacle => {
                    payment.use_alternative
                        && !via_granted_escape
                        && matches!(
                            current_spell.printed_text.conditional_cost,
                            Some(ConditionalCastCost::Spectacle(_))
                        )
                }
                K::Prowl => {
                    payment.use_alternative
                        && !via_granted_escape
                        && matches!(
                            current_spell.printed_text.conditional_cost,
                            Some(ConditionalCastCost::Prowl(_))
                        )
                }
                K::Surge => {
                    payment.use_alternative
                        && !via_granted_escape
                        && matches!(
                            current_spell.printed_text.conditional_cost,
                            Some(ConditionalCastCost::Surge { .. })
                        )
                }
                K::Plot | K::Morph => false,
            }
        };
        let keyword_cost_controller_matches =
            |relation: crate::program::PlayerRelation, rule_ctrl: SeatId| -> bool {
                match relation {
                    crate::program::PlayerRelation::Controller => actor == rule_ctrl,
                    crate::program::PlayerRelation::Opponent => self
                        .opponents_of(rule_ctrl)
                        .is_ok_and(|ops| ops.contains(&actor)),
                    crate::program::PlayerRelation::OtherPlayer => actor != rule_ctrl,
                    crate::program::PlayerRelation::AnyParticipant => true,
                }
            };
        for permanent in current
            .objects
            .values()
            .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
        {
            for rule in permanent
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
            {
                let active_rule = |id: &crate::characteristics::StaticAbilityId| {
                    permanent.abilities.continuous == Some(*id)
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(id)
                };
                match rule {
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        id,
                        modifier:
                            crate::characteristics::SpellCostModifier::IncreaseExceptType {
                                exempt,
                                amount,
                            },
                    } if active_rule(id) && !current_spell.has_type(*exempt) => {
                        cost.generic = cost.generic.plus(&i64::from(amount.get()).into());
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        id,
                        modifier:
                            crate::characteristics::SpellCostModifier::Increase {
                                controller,
                                matching,
                                amount,
                            },
                    } if active_rule(id)
                        && match controller {
                            crate::characteristics::ControllerSelector::Any => true,
                            crate::characteristics::ControllerSelector::SourceController => {
                                permanent.controller == Some(actor)
                            }
                            crate::characteristics::ControllerSelector::Opponents => {
                                permanent.controller.is_some_and(|c| {
                                    self.opponents_of(c).is_ok_and(|opps| opps.contains(&actor))
                                })
                            }
                            crate::characteristics::ControllerSelector::NotSourceController => {
                                permanent.controller.is_some_and(|c| c != actor)
                            }
                            crate::characteristics::ControllerSelector::EnchantedPlayer => {
                                permanent.attached_to == Some(TargetRef::Player(actor))
                            }
                            crate::characteristics::ControllerSelector::ChosenPlayer => {
                                self.characteristics
                                    .entry_player_choices
                                    .get(&permanent.object)
                                    .copied()
                                    == Some(actor)
                            }
                            _ => false,
                        }
                        && self.cast_targets_match_spell_target_shape(
                            target,
                            &payment,
                            matching.target_shape,
                            Some(permanent),
                            actor,
                            &current,
                        )
                        && matching.matches_characteristics(
                            current_spell,
                            aura_or_equipment,
                            permanent.entry_creature_type,
                        )
                        && self.spell_filter_matches_chosen_name(
                            *matching,
                            current_spell,
                            Some(permanent.object),
                        ) =>
                    {
                        let delta = match amount {
                            crate::characteristics::SpellDiscount::Fixed(n) => {
                                RulesInteger::from(i64::from(n.get()))
                            }
                            crate::characteristics::SpellDiscount::Dynamic(expr) => {
                                if expr.is_world_evaluable() {
                                    let ctx = crate::characteristics::WorldEvalCtx {
                                        active_player: self.window.active_player(),
                                        step: self.current_step,
                                        participants: self.window.participants(),
                                        life: Some(&self.life),
                                        combat: self.combat.as_ref(),
                                        cards: self.window.cards(),
                                        programs: &self.programs,
                                        state: &self.characteristics,
                                        objects: &current.objects,
                                        source: permanent.object,
                                        controller: actor,
                                        name_rules: &self.name_rules,
                                        trigger_subject: Some(spell),
                                        related_player: None,
                                        defending_player: None,
                                        mana: Some(&self.mana),
                                    };
                                    crate::characteristics::eval_world_value_expr(&ctx, expr)
                                        .max(0.into())
                                } else {
                                    self.resolve_value_expr_with_source(
                                        actor,
                                        expr,
                                        None,
                                        Some(spell),
                                    )?
                                    .max(0.into())
                                }
                            }
                            crate::characteristics::SpellDiscount::SourcePlusOneCounters => {
                                self.counters_of_kind(permanent.object, CounterKind::PlusOne)
                            }
                            crate::characteristics::SpellDiscount::PerExperienceCounter(per) => {
                                self.experience_counters(actor)
                                    .times(&i64::from(per.get()).into())
                            }
                            crate::characteristics::SpellDiscount::PerTarget(per) => {
                                let count = Self::cast_target_count(target, &payment);
                                RulesInteger::from(count as i64)
                                    .times(&i64::from(per.get()).into())
                            }
                            crate::characteristics::SpellDiscount::ControlledCreaturesWithPlusOneCounters => {
                                self.counted_cast_discount(
                                    crate::program::CastCostCount::ControlledCreaturesWithPlusOneCounters,
                                    spell,
                                    actor,
                                    &current,
                                )
                            }
                        };
                        cost.generic = cost.generic.plus(&delta);
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        id,
                        modifier:
                            crate::characteristics::SpellCostModifier::IncreaseMana {
                                any_player,
                                opponents_only,
                                matching,
                                mana,
                            },
                    } if active_rule(id)
                        && (*any_player
                            || (*opponents_only
                                && permanent.controller.is_some_and(|c| {
                                    self.opponents_of(c).is_ok_and(|opps| opps.contains(&actor))
                                }))
                            || (!*opponents_only && permanent.controller == Some(actor)))
                        && self.cast_targets_match_spell_target_shape(
                            target,
                            &payment,
                            matching.target_shape,
                            Some(permanent),
                            actor,
                            &current,
                        )
                        && matching.matches_characteristics(
                            current_spell,
                            aura_or_equipment,
                            permanent.entry_creature_type,
                        )
                        && self.spell_filter_matches_chosen_name(
                            *matching,
                            current_spell,
                            Some(permanent.object),
                        ) =>
                    {
                        cost.generic = cost.generic.plus(&mana.generic);
                        for (mana_type, qty) in &mana.required {
                            let entry = cost.required.entry(*mana_type).or_insert_with(|| 0.into());
                            *entry = entry.plus(qty);
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        id,
                        modifier:
                            crate::characteristics::SpellCostModifier::KeywordCastCost {
                                keyword,
                                controller,
                                delta,
                                less: false,
                                ..
                            },
                    } if active_rule(id)
                        && permanent.controller.is_some_and(|ctrl| {
                            keyword_cost_controller_matches(*controller, ctrl)
                        })
                        && keyword_cast_matches(*keyword) =>
                    {
                        cost.generic = cost.generic.plus(&i64::from(*delta).into());
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        id,
                        modifier:
                            crate::characteristics::SpellCostModifier::KeywordCastCostDynamic {
                                keyword,
                                controller,
                                per_unit,
                                less: false,
                                scale,
                            },
                    } if active_rule(id)
                        && permanent.controller.is_some_and(|ctrl| {
                            keyword_cost_controller_matches(*controller, ctrl)
                        })
                        && keyword_cast_matches(*keyword) =>
                    {
                        if let Some(ctrl) = permanent.controller {
                            let n = self
                                .resolve_value_expr_with_source(
                                    ctrl,
                                    scale,
                                    None,
                                    Some(permanent.object),
                                )?
                                .max(0.into());
                            let delta = n.times(&i64::from(*per_unit).into());
                            cost.generic = cost.generic.plus(&delta);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut apply_non_permanent_cost_increase =
            |rule_ctrl: SeatId,
             source_obj: Option<ObjectId>,
             rule: &crate::characteristics::StaticContinuousAbility|
             -> Result<(), EffectError> {
                match rule {
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::IncreaseExceptType {
                                exempt,
                                amount,
                            },
                        ..
                    } if !current_spell.has_type(*exempt) => {
                        cost.generic = cost.generic.plus(&i64::from(amount.get()).into());
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::Increase {
                                controller,
                                matching,
                                amount,
                            },
                        ..
                    } if match controller {
                        crate::characteristics::ControllerSelector::Any => true,
                        crate::characteristics::ControllerSelector::SourceController => {
                            rule_ctrl == actor
                        }
                        crate::characteristics::ControllerSelector::Opponents => self
                            .opponents_of(rule_ctrl)
                            .is_ok_and(|opps| opps.contains(&actor)),
                        crate::characteristics::ControllerSelector::NotSourceController => {
                            rule_ctrl != actor
                        }
                        _ => false,
                    } && self.cast_targets_match_spell_target_shape(
                        target,
                        &payment,
                        matching.target_shape,
                        source_obj.and_then(|sid| current.get(sid)),
                        rule_ctrl,
                        &current,
                    ) && matching.matches_characteristics(
                        current_spell,
                        aura_or_equipment,
                        None,
                    ) && self.spell_filter_matches_chosen_name(
                        *matching,
                        current_spell,
                        source_obj,
                    ) =>
                    {
                        let delta = match amount {
                            crate::characteristics::SpellDiscount::Fixed(n) => {
                                RulesInteger::from(i64::from(n.get()))
                            }
                            crate::characteristics::SpellDiscount::Dynamic(expr) => {
                                self.resolve_value_expr_with_source(
                                    actor,
                                    expr,
                                    None,
                                    Some(spell),
                                )?
                                .max(0.into())
                            }
                            crate::characteristics::SpellDiscount::PerExperienceCounter(per) => {
                                self.experience_counters(actor)
                                    .times(&i64::from(per.get()).into())
                            }
                            crate::characteristics::SpellDiscount::PerTarget(per) => {
                                let count = Self::cast_target_count(target, &payment);
                                RulesInteger::from(count as i64)
                                    .times(&i64::from(per.get()).into())
                            }
                            crate::characteristics::SpellDiscount::ControlledCreaturesWithPlusOneCounters => {
                                self.counted_cast_discount(
                                    crate::program::CastCostCount::ControlledCreaturesWithPlusOneCounters,
                                    spell,
                                    actor,
                                    &current,
                                )
                            }
                            crate::characteristics::SpellDiscount::SourcePlusOneCounters => {
                                source_obj.map_or_else(
                                    || 0.into(),
                                    |obj| self.counters_of_kind(obj, CounterKind::PlusOne),
                                )
                            }
                        };
                        cost.generic = cost.generic.plus(&delta);
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::IncreaseMana {
                                any_player,
                                opponents_only,
                                matching,
                                mana,
                            },
                        ..
                    } if (*any_player
                        || (*opponents_only
                            && self
                                .opponents_of(rule_ctrl)
                                .is_ok_and(|opps| opps.contains(&actor)))
                        || (!*opponents_only && rule_ctrl == actor))
                        && self.cast_targets_match_spell_target_shape(
                            target,
                            &payment,
                            matching.target_shape,
                            source_obj.and_then(|sid| current.get(sid)),
                            rule_ctrl,
                            &current,
                        )
                        && matching.matches_characteristics(
                            current_spell,
                            aura_or_equipment,
                            None,
                        )
                        && self.spell_filter_matches_chosen_name(
                            *matching,
                            current_spell,
                            source_obj,
                        ) =>
                    {
                        cost.generic = cost.generic.plus(&mana.generic);
                        for (mana_type, qty) in &mana.required {
                            let entry = cost.required.entry(*mana_type).or_insert_with(|| 0.into());
                            *entry = entry.plus(qty);
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::CostModifier {
                        modifier:
                            crate::characteristics::SpellCostModifier::KeywordCastCost {
                                keyword,
                                controller,
                                delta,
                                less: false,
                                ..
                            },
                        ..
                    } if keyword_cost_controller_matches(*controller, rule_ctrl)
                        && keyword_cast_matches(*keyword) =>
                    {
                        cost.generic = cost.generic.plus(&i64::from(*delta).into());
                    }
                    _ => {}
                }
                Ok(())
            };
        for (seat, rule) in &current.emblem_rules {
            apply_non_permanent_cost_increase(*seat, None, rule)?;
        }
        for active in &self.temporary_rules {
            if let Some(rule) = self.active_temporary_static(active, &current) {
                apply_non_permanent_cost_increase(active.controller, active.source_object, rule)?;
            }
        }
        // Self-spell cost increases (CR 601.2f: increases apply before reductions).
        let mut static_entering_counters: Vec<(crate::effects::CounterKind, RulesInteger)> =
            Vec::new();
        for (&source_id, amount) in &payment.static_optional_mana {
            if !amount.is_positive() {
                return Err(EffectError::InvalidCastResource);
            }
            let Some(perm) = current
                .objects
                .get(&source_id)
                .filter(|p| p.zone == ObjectZone::Battlefield && p.controller == Some(actor))
            else {
                return Err(EffectError::InvalidCastResource);
            };
            let Some(counter_kind) = perm.active_battlefield_rules().find_map(|rule| match rule {
                crate::characteristics::StaticContinuousAbility::CostModifier {
                    modifier:
                        crate::characteristics::SpellCostModifier::OptionalVariableManaForCounters {
                            filter,
                            counter_kind,
                        },
                    ..
                } if self.matches_object_filter(
                    **filter,
                    current_spell,
                    actor,
                    Some(source_id),
                    &BTreeSet::new(),
                    &current,
                ) =>
                {
                    Some(*counter_kind)
                }
                _ => None,
            }) else {
                return Err(EffectError::InvalidCastResource);
            };
            cost.generic = cost.generic.plus(amount);
            static_entering_counters.push((counter_kind, amount.clone()));
        }
        for reduction in &current_spell.printed_text.cast_reductions {
            if let crate::program::CastReduction::Increase {
                amount,
                condition,
                if_targets,
            } = reduction
            {
                let cond_ok = match condition {
                    None => true,
                    Some(cond) => {
                        let lhs = self.resolve_value_expr_with_source(
                            actor,
                            &cond.left,
                            None,
                            Some(spell),
                        )?;
                        let rhs = self.resolve_value_expr_with_source(
                            actor,
                            &cond.right,
                            None,
                            Some(spell),
                        )?;
                        cond.comparison.evaluate(&lhs, &rhs)
                    }
                };
                let target_ok = match if_targets {
                    None => true,
                    Some(filter) => {
                        self.cast_target_matches_filter(target, &payment, **filter, actor, &current)
                    }
                };
                if cond_ok && target_ok {
                    let delta = self
                        .resolve_value_expr_with_source(actor, amount, None, Some(spell))?
                        .max(0.into());
                    cost.generic = cost.generic.plus(&delta);
                }
            }
        }
        if granted_emerge_cost.is_some() {
            return Err(EffectError::InvalidCastResource);
        }
        // CR 601.2f: Apply temporary cost increases before reductions.
        for (rule_idx, active) in self.temporary_rules.iter().enumerate() {
            if active.consumed {
                continue;
            }
            if let crate::program::TemporaryRuleKind::SpellCostModifier {
                filter,
                amount,
                increase: true,
                next_only,
                ..
            } = &active.rule
                && active.resolved_players.contains(&actor)
                && self.matches_object_filter(
                    *filter,
                    current_spell,
                    active.controller,
                    None,
                    &BTreeSet::new(),
                    &current,
                )
                && let crate::program::ValueExpr::Literal(delta) = amount.as_ref()
                && delta.is_positive()
            {
                cost.generic = cost.generic.plus(delta);
                if *next_only {
                    consumed_temp_rules.push(rule_idx);
                }
            }
        }
        if let Some((_, _, ref pad)) = quote_only
            && pad.is_positive()
        {
            cost.generic = cost.generic.plus(pad);
        }
        if let Some(discount) = emerge_discount {
            cost.generic = cost.generic.minus(&discount).max(0.into());
        }
        if let Some(discount) = offering_discount {
            cost.reduce_by_mana_cost(&discount);
        }
        if let Some(ref discount) = temp_zone_cost_reduction {
            cost.reduce_by_mana_cost(discount);
        }
        for (rule_idx, active) in self.temporary_rules.iter().enumerate() {
            if active.consumed {
                continue;
            }
            match &active.rule {
                crate::program::TemporaryRuleKind::SpellCostModifier {
                    filter,
                    amount,
                    increase: false,
                    next_only,
                    ..
                } if active.resolved_players.contains(&actor)
                    && self.matches_object_filter(
                        *filter,
                        current_spell,
                        active.controller,
                        None,
                        &BTreeSet::new(),
                        &current,
                    ) =>
                {
                    if let crate::program::ValueExpr::Literal(delta) = amount.as_ref()
                        && delta.is_positive()
                    {
                        cost.generic = cost.generic.minus(delta).max(0.into());
                        if *next_only {
                            consumed_temp_rules.push(rule_idx);
                        }
                    }
                }
                crate::program::TemporaryRuleKind::NextSpellModifier {
                    filter,
                    affinity_filter: Some(affinity_filter),
                    ..
                } if active.resolved_players.contains(&actor)
                    && filter.is_none_or(|f| {
                        self.matches_object_filter(
                            f,
                            current_spell,
                            active.controller,
                            active.source_object,
                            &BTreeSet::new(),
                            &current,
                        )
                    }) =>
                {
                    let count = current
                        .objects
                        .values()
                        .filter(|p| {
                            p.zone == ObjectZone::Battlefield
                                && p.controller == Some(actor)
                                && self.matches_object_filter(
                                    *affinity_filter,
                                    p,
                                    actor,
                                    active.source_object,
                                    &BTreeSet::new(),
                                    &current,
                                )
                        })
                        .count();
                    cost.generic = cost
                        .generic
                        .minus(&RulesInteger::from_usize(count))
                        .max(0.into());
                    consumed_temp_rules.push(rule_idx);
                }
                _ => {}
            }
        }
        if harmonize_power_discount.is_positive() {
            cost.generic = cost.generic.minus(&harmonize_power_discount).max(0.into());
        }
        for reduction in &current_spell.printed_text.cast_reductions {
            let discount = match reduction {
                crate::program::CastReduction::BattlefieldValue(value) => {
                    self.battlefield_cost_value(*value, actor, &current)?
                }
                crate::program::CastReduction::ExileGraveyardCreatures { per_card } => {
                    RulesInteger::from_usize(
                        payment
                            .objects
                            .iter()
                            .filter(|r| matches!(r, CastResource::ExileCreatureForReduction(_)))
                            .count(),
                    )
                    .times(&i64::from(*per_card).into())
                }
                crate::program::CastReduction::ExileHandCards { per_card, .. } => {
                    RulesInteger::from_usize(
                        payment
                            .objects
                            .iter()
                            .filter(|r| matches!(r, CastResource::ExileHandForAlternative(_)))
                            .count(),
                    )
                    .times(&i64::from(*per_card).into())
                }
                crate::program::CastReduction::SacrificePermanents { per_card, .. } => {
                    RulesInteger::from_usize(
                        payment
                            .objects
                            .iter()
                            .filter(|r| matches!(r, CastResource::SacrificeForSpell(_)))
                            .count(),
                    )
                    .times(&i64::from(*per_card).into())
                }
                crate::program::CastReduction::TapCreatures { per_card } => {
                    RulesInteger::from_usize(
                        payment
                            .objects
                            .iter()
                            .filter(|r| matches!(r, CastResource::TapCreatureForSpell(_)))
                            .count(),
                    )
                    .times(&i64::from(*per_card).into())
                }
                crate::program::CastReduction::RemoveCounters { per_counter, .. } => {
                    let total_removed: u64 = payment
                        .objects
                        .iter()
                        .filter_map(|r| match r {
                            CastResource::RemoveCounterForReduction { count, .. } => {
                                Some(u64::from(*count))
                            }
                            _ => None,
                        })
                        .sum();
                    RulesInteger::from(i64::try_from(total_removed).unwrap_or(i64::MAX))
                        .times(&i64::from(*per_counter).into())
                }
                crate::program::CastReduction::PerObject(count) => {
                    self.counted_cast_discount(*count, spell, actor, &current)
                }
                crate::program::CastReduction::Affinity(selector) => {
                    crate::characteristics::count_permanents(
                        self.window.cards(),
                        &current,
                        spell,
                        actor,
                        selector,
                        &self.name_rules,
                        Some(&self.characteristics),
                        Some(self.window.participants()),
                    )
                }
                crate::program::CastReduction::StackTargetThreatensCreature {
                    minimum_power,
                    discount,
                } => {
                    if target.is_some_and(|target| {
                        self.stack_entry_targets_controlled_permanent(
                            target,
                            actor,
                            &current,
                            Some(*minimum_power),
                        )
                    }) {
                        i64::from(*discount).into()
                    } else {
                        0.into()
                    }
                }
                crate::program::CastReduction::CountZone {
                    zone,
                    filter,
                    per_card,
                } => self
                    .resolve_value_expr_at(
                        actor,
                        &crate::program::ValueExpr::Count {
                            zone: *zone,
                            filter: filter.clone(),
                            controller_scope: None,
                        },
                        None,
                    )?
                    .times(&i64::from(*per_card).into()),
                crate::program::CastReduction::Conditional {
                    condition,
                    discount,
                } => {
                    let eval_cast_side =
                        |expr: &crate::program::ValueExpr| -> Result<RulesInteger, EffectError> {
                            match expr {
                                crate::program::ValueExpr::SourceState(
                                    crate::program::SourceStateExpr::EvidenceCollected,
                                ) => Ok(i64::from(collected_evidence).into()),
                                crate::program::ValueExpr::SourceState(
                                    crate::program::SourceStateExpr::KickedIndex(idx),
                                ) => Ok(i64::from(kicked.contains_key(idx)).into()),
                                _ => self.resolve_value_expr_with_source(
                                    actor,
                                    expr,
                                    None,
                                    Some(spell),
                                ),
                            }
                        };
                    let lhs = eval_cast_side(&condition.left)?;
                    let rhs = eval_cast_side(&condition.right)?;
                    if condition.comparison.evaluate(&lhs, &rhs) {
                        i64::from(*discount).into()
                    } else {
                        0.into()
                    }
                }
                crate::program::CastReduction::IfTargets { filter, discount } => {
                    if self.cast_target_matches_filter(target, &payment, **filter, actor, &current)
                    {
                        i64::from(*discount).into()
                    } else {
                        0.into()
                    }
                }
                crate::program::CastReduction::Undaunted => {
                    RulesInteger::from_usize(self.opponents_of(actor).map_or(0, |opps| opps.len()))
                }
                crate::program::CastReduction::Dynamic(expr) => {
                    self.resolve_value_expr_with_source(actor, expr, None, Some(spell))?
                }
                crate::program::CastReduction::Increase { .. } => 0.into(),
                crate::program::CastReduction::ManaDiscount {
                    mana,
                    condition,
                    if_targets,
                    scale,
                    colored_only,
                    from_zone,
                } => {
                    let zone_ok = match from_zone {
                        crate::program::SpellCastZoneFilter::Any => true,
                        crate::program::SpellCastZoneFilter::Graveyard => {
                            matches!(source.zone(), ObjectZone::Graveyard(_))
                        }
                        crate::program::SpellCastZoneFilter::Hand => {
                            matches!(source.zone(), ObjectZone::Hand(_))
                        }
                        crate::program::SpellCastZoneFilter::Exile => {
                            source.zone() == ObjectZone::Exile
                        }
                        crate::program::SpellCastZoneFilter::OwnLibrary => {
                            source.zone() == ObjectZone::Library(source.owner())
                        }
                        crate::program::SpellCastZoneFilter::NotOwnersHand => {
                            source.zone() != ObjectZone::Hand(source.owner())
                        }
                        crate::program::SpellCastZoneFilter::ZoneMask(mask) => {
                            use crate::program::SpellCastZoneFilter as Z;
                            match source.zone() {
                                ObjectZone::Hand(_) => (mask & Z::ZONE_HAND) != 0,
                                ObjectZone::Graveyard(_) => (mask & Z::ZONE_GRAVEYARD) != 0,
                                ObjectZone::Exile => (mask & Z::ZONE_EXILE) != 0,
                                ObjectZone::Library(_) => (mask & Z::ZONE_LIBRARY) != 0,
                                ObjectZone::Command => (mask & Z::ZONE_COMMAND) != 0,
                                _ => false,
                            }
                        }
                        crate::program::SpellCastZoneFilter::LinkedExile => false,
                    };
                    let cond_ok = match condition {
                        None => true,
                        Some(cond) => {
                            let eval_cast_side = |expr: &crate::program::ValueExpr| -> Result<RulesInteger, EffectError> {
                                match expr {
                                    crate::program::ValueExpr::SourceState(
                                        crate::program::SourceStateExpr::EvidenceCollected,
                                    ) => Ok(i64::from(collected_evidence).into()),
                                    crate::program::ValueExpr::SourceState(
                                        crate::program::SourceStateExpr::KickedIndex(idx),
                                    ) => Ok(i64::from(kicked.contains_key(idx)).into()),
                                    _ => self.resolve_value_expr_with_source(
                                        actor,
                                        expr,
                                        None,
                                        Some(spell),
                                    ),
                                }
                            };
                            let lhs = eval_cast_side(&cond.left)?;
                            let rhs = eval_cast_side(&cond.right)?;
                            cond.comparison.evaluate(&lhs, &rhs)
                        }
                    };
                    let target_ok = match if_targets {
                        None => true,
                        Some(filter) => self.cast_target_matches_filter(
                            target, &payment, **filter, actor, &current,
                        ),
                    };
                    if zone_ok && cond_ok && target_ok {
                        let factor = match scale {
                            None => RulesInteger::from(1),
                            Some(expr) => self
                                .resolve_value_expr_with_source(actor, expr, None, Some(spell))?
                                .max(0.into()),
                        };
                        if factor.is_positive() {
                            let scaled = scale_mana_cost(mana, &factor);
                            apply_mana_discount(&mut cost, &scaled, *colored_only);
                        }
                    }
                    0.into()
                }
            };
            cost.generic = cost.generic.minus(&discount).max(0.into());
        }
        let printed_value = if source.face_down().is_some() {
            0.into()
        } else {
            let mut value = program.mana_value();
            if let Some(x) = &chosen_x {
                value = value.plus(&x.times(&i64::from(program.x_mana_symbols).into()));
            }
            value
        };
        for source in current.objects.values().filter(|p| {
            p.object != spell
                && match p.zone {
                    ObjectZone::Command => self
                        .window
                        .cards()
                        .get(p.object)
                        .is_some_and(|c| c.owner() == actor),
                    ObjectZone::Battlefield => p.controller == Some(actor),
                    _ => false,
                }
        }) {
            for rule in source
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
            {
                if let crate::characteristics::StaticContinuousAbility::CostModifier { id, modifier: crate::characteristics::SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { subtype, amount } }=rule
                    && (source.abilities.continuous==Some(*id) || source.abilities.additional_battlefield_abilities.contains(id))
                    && current_spell.current_creature_subtypes.contains(subtype) {
                    cost.generic=cost.generic.minus(&i64::from(amount.get()).into()).max(0.into());
                }
            }
        }
        let mut total_half_generic_discount: u32 = 0;
        for permanent in current.objects.values() {
            use crate::characteristics::{
                SpellCostModifier, SpellDiscount, StaticContinuousAbility,
            };
            let is_command_eminence = permanent.zone == ObjectZone::Command
                && !permanent.is_active_command_conspiracy()
                && permanent
                    .printed_text
                    .static_conditions
                    .values()
                    .any(condition_mentions_command_zone);
            if permanent.zone != ObjectZone::Battlefield
                && !permanent.is_active_command_conspiracy()
                && !is_command_eminence
            {
                continue;
            }
            for rule in permanent
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
            {
                let active_rule = |id: &crate::characteristics::StaticAbilityId| {
                    let enabled = permanent.abilities.continuous == Some(*id)
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(id);
                    if !enabled {
                        return false;
                    }
                    if is_command_eminence {
                        permanent
                            .printed_text
                            .static_conditions
                            .get(id)
                            .is_some_and(condition_mentions_command_zone)
                    } else {
                        true
                    }
                };
                if let StaticContinuousAbility::CostModifier {
                    id,
                    modifier:
                        SpellCostModifier::Discount {
                            any_player,
                            opponents_only,
                            matching,
                            amount,
                        },
                } = rule
                    && (*any_player || *opponents_only)
                    && active_rule(id)
                    && (!*opponents_only
                        || permanent.controller.is_some_and(|ctrl| {
                            self.opponents_of(ctrl)
                                .is_ok_and(|opps| opps.contains(&actor))
                        }))
                    && self.cast_targets_match_spell_target_shape(
                        target,
                        &payment,
                        matching.target_shape,
                        Some(permanent),
                        actor,
                        &current,
                    )
                    && matching.matches_characteristics(
                        current_spell,
                        aura_or_equipment,
                        permanent.entry_creature_type,
                    )
                    && self.spell_filter_matches_chosen_name(
                        *matching,
                        current_spell,
                        Some(permanent.object),
                    )
                {
                    let delta = match amount {
                        SpellDiscount::Fixed(amount) => RulesInteger::from(i64::from(amount.get())),
                        SpellDiscount::SourcePlusOneCounters => {
                            self.counters_of_kind(permanent.object, CounterKind::PlusOne)
                        }
                        SpellDiscount::PerExperienceCounter(value) => self
                            .experience_counters(actor)
                            .times(&i64::from(value.get()).into()),
                        SpellDiscount::PerTarget(value) => {
                            let count = Self::cast_target_count(target, &payment);
                            RulesInteger::from(count as i64).times(&i64::from(value.get()).into())
                        }
                        SpellDiscount::ControlledCreaturesWithPlusOneCounters => self
                            .counted_cast_discount(
                            crate::program::CastCostCount::ControlledCreaturesWithPlusOneCounters,
                            spell,
                            actor,
                            &current,
                        ),
                        SpellDiscount::Dynamic(expr) => {
                            let ctx = crate::characteristics::WorldEvalCtx {
                                active_player: self.window.active_player(),
                                step: self.current_step,
                                participants: self.window.participants(),
                                life: Some(&self.life),
                                combat: self.combat.as_ref(),
                                cards: self.window.cards(),
                                programs: &self.programs,
                                state: &self.characteristics,
                                objects: &current.objects,
                                source: permanent.object,
                                controller: actor,
                                name_rules: &self.name_rules,
                                trigger_subject: Some(spell),
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            crate::characteristics::eval_world_value_expr(&ctx, expr).max(0.into())
                        }
                    };
                    cost.generic = cost.generic.minus(&delta).max(0.into());
                }
                if let StaticContinuousAbility::CostModifier {
                    id,
                    modifier:
                        SpellCostModifier::FirstSpellRule {
                            filter,
                            own_turn_only,
                            each_player: true,
                            discount,
                            ..
                        },
                } = rule
                    && active_rule(id)
                    && *discount > 0
                    && (!*own_turn_only
                        || self.is_active_seat(actor)
                        || self.window.is_active(actor))
                    && self.spell_filter_matches_cast(
                        *filter,
                        current_spell,
                        source,
                        actor,
                        aura_or_equipment,
                        permanent.entry_creature_type,
                        permanent.controller,
                    )
                    && (filter.ordinal_this_turn.is_some()
                        || self.prior_matching_spells_cast_this_turn(actor, *filter) == 0)
                {
                    cost.generic = cost
                        .generic
                        .minus(&i64::from(*discount).into())
                        .max(0.into());
                }
                if let StaticContinuousAbility::CostModifier {
                    id,
                    modifier:
                        SpellCostModifier::DiscountHalfGeneric {
                            any_player,
                            matching,
                            halves,
                        },
                } = rule
                    && active_rule(id)
                    && (*any_player || permanent.controller == Some(actor))
                    && self.cast_targets_match_spell_target_shape(
                        target,
                        &payment,
                        matching.target_shape,
                        Some(permanent),
                        actor,
                        &current,
                    )
                    && self.spell_filter_matches_cast(
                        *matching,
                        current_spell,
                        source,
                        actor,
                        aura_or_equipment,
                        permanent.entry_creature_type,
                        permanent.controller,
                    )
                {
                    total_half_generic_discount =
                        total_half_generic_discount.saturating_add(u32::from(*halves));
                }
                if let StaticContinuousAbility::CostModifier {
                    id,
                    modifier:
                        SpellCostModifier::DiscountMana {
                            any_player,
                            opponents_only,
                            matching,
                            mana,
                            colored_only,
                            scale,
                        },
                } = rule
                    && active_rule(id)
                    && if *opponents_only {
                        permanent.controller.is_some_and(|ctrl| {
                            self.opponents_of(ctrl)
                                .is_ok_and(|opps| opps.contains(&actor))
                        })
                    } else {
                        *any_player || permanent.controller == Some(actor)
                    }
                    && self.cast_targets_match_spell_target_shape(
                        target,
                        &payment,
                        matching.target_shape,
                        Some(permanent),
                        actor,
                        &current,
                    )
                    && self.spell_filter_matches_cast(
                        *matching,
                        current_spell,
                        source,
                        actor,
                        aura_or_equipment,
                        permanent.entry_creature_type,
                        permanent.controller,
                    )
                {
                    let factor = match scale {
                        None => RulesInteger::from(1),
                        Some(expr) => {
                            let controller = permanent.controller.unwrap_or(actor);
                            self.resolve_value_expr_with_source(
                                controller,
                                expr,
                                None,
                                Some(permanent.object),
                            )?
                            .max(0.into())
                        }
                    };
                    if factor.is_positive() {
                        let scaled = scale_mana_cost(mana, &factor);
                        apply_mana_discount(&mut cost, &scaled, *colored_only);
                    }
                }
                if let StaticContinuousAbility::CostModifier {
                    id,
                    modifier:
                        SpellCostModifier::KeywordCastCost {
                            keyword,
                            controller,
                            delta,
                            less: true,
                            ..
                        },
                } = rule
                    && active_rule(id)
                    && permanent
                        .controller
                        .is_some_and(|ctrl| keyword_cost_controller_matches(*controller, ctrl))
                    && keyword_cast_matches(*keyword)
                {
                    cost.generic = cost.generic.minus(&i64::from(*delta).into()).max(0.into());
                }
                if let StaticContinuousAbility::CostModifier {
                    id,
                    modifier:
                        SpellCostModifier::KeywordCastCostDynamic {
                            keyword,
                            controller,
                            per_unit,
                            less: true,
                            scale,
                        },
                } = rule
                    && active_rule(id)
                    && let Some(ctrl) = permanent.controller
                    && keyword_cost_controller_matches(*controller, ctrl)
                    && keyword_cast_matches(*keyword)
                {
                    let n = self
                        .resolve_value_expr_with_source(ctrl, scale, None, Some(permanent.object))?
                        .max(0.into());
                    let delta = n.times(&i64::from(*per_unit).into());
                    cost.generic = cost.generic.minus(&delta).max(0.into());
                }
            }
            if permanent.active_rule_controller() != Some(actor) {
                continue;
            }
            if permanent.printed_text.continuous.as_deref().into_iter().chain(&permanent.printed_text.additional_battlefield_abilities).any(|ability|
                matches!(ability, StaticContinuousAbility::CostModifier { id, modifier: SpellCostModifier::ChosenTypeOneLessOfEachColor } if permanent.abilities.continuous==Some(*id) || permanent.abilities.additional_battlefield_abilities.contains(id)))
                && permanent.entry_creature_type.is_some_and(|kind|current_spell.current_creature_subtypes.contains(&kind)) {
                cost.required.retain(|color,amount| {
                    if *color!=ManaType::Colourless {*amount=amount.minus(&1.into());}
                    amount.is_positive()
                });
            }
            for rule in permanent
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
            {
                let active_rule = |id: &crate::characteristics::StaticAbilityId| {
                    permanent.abilities.continuous == Some(*id)
                        || permanent
                            .abilities
                            .additional_battlefield_abilities
                            .contains(id)
                };
                let discount = match rule {
                    StaticContinuousAbility::CostModifier {
                        id,
                        modifier:
                            SpellCostModifier::Discount {
                                any_player: false,
                                opponents_only: false,
                                matching,
                                amount,
                            },
                    } if active_rule(id)
                        && self.cast_targets_match_spell_target_shape(
                            target,
                            &payment,
                            matching.target_shape,
                            Some(permanent),
                            actor,
                            &current,
                        )
                        && matching.matches_characteristics(
                            current_spell,
                            aura_or_equipment,
                            permanent.entry_creature_type,
                        )
                        && self.spell_filter_matches_chosen_name(
                            *matching,
                            current_spell,
                            Some(permanent.object),
                        ) =>
                    {
                        match amount {
                            SpellDiscount::SourcePlusOneCounters => {
                                self.counters_of_kind(permanent.object, CounterKind::PlusOne)
                            }
                            SpellDiscount::PerExperienceCounter(value) => self
                                .experience_counters(actor)
                                .times(&i64::from(value.get()).into()),
                            SpellDiscount::PerTarget(value) => {
                                let count = Self::cast_target_count(target, &payment);
                                RulesInteger::from(count as i64)
                                    .times(&i64::from(value.get()).into())
                            }
                            SpellDiscount::Fixed(value) => {
                                RulesInteger::from(i64::from(value.get()))
                            }
                            SpellDiscount::ControlledCreaturesWithPlusOneCounters => self
                                .counted_cast_discount(
                                crate::program::CastCostCount::ControlledCreaturesWithPlusOneCounters,
                                spell,
                                actor,
                                &current,
                            ),
                            SpellDiscount::Dynamic(expr) => {
                                let ctx = crate::characteristics::WorldEvalCtx {
                                    active_player: self.window.active_player(),
                                    step: self.current_step,
                                    participants: self.window.participants(),
                                    life: Some(&self.life),
                                    combat: self.combat.as_ref(),
                                    cards: self.window.cards(),
                                    programs: &self.programs,
                                    state: &self.characteristics,
                                    objects: &current.objects,
                                    source: permanent.object,
                                    controller: actor,
                                    name_rules: &self.name_rules,
                                    trigger_subject: Some(spell),
                                    related_player: None,
                                    defending_player: None,
                                    mana: Some(&self.mana),
                                };
                                crate::characteristics::eval_world_value_expr(&ctx, expr)
                                    .max(0.into())
                            }
                        }
                    }
                    StaticContinuousAbility::CostModifier {
                        id,
                        modifier: SpellCostModifier::HighManaValueProtected { minimum, reduction },
                    } if active_rule(id)
                        && printed_value >= i64::from(minimum.get()).into() =>
                    {
                        i64::from(reduction.get()).into()
                    }
                    StaticContinuousAbility::CostModifier {
                        id,
                        modifier:
                            SpellCostModifier::FirstSpellRule {
                                filter,
                                own_turn_only,
                                each_player: false,
                                discount,
                                ..
                            },
                    } if active_rule(id)
                        && *discount > 0
                        && (!*own_turn_only || self.is_active_seat(actor) || self.window.is_active(actor))
                        && self.spell_filter_matches_cast_with_source(
                            *filter,
                            current_spell,
                            source,
                            actor,
                            aura_or_equipment,
                            permanent.entry_creature_type,
                            Some(permanent.object),
                            Some(&current),
                            permanent.controller,
                        )
                        && (filter.ordinal_this_turn.is_some()
                            || self.prior_matching_spells_cast_this_turn(actor, *filter) == 0) =>
                    {
                        RulesInteger::from(i64::from(*discount))
                    }
                    _ => continue,
                };
                cost.generic = cost.generic.minus(&discount).max(0.into());
            }
        }
        for (seat, rule) in &current.emblem_rules {
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::Discount {
                        any_player,
                        opponents_only,
                        matching,
                        amount,
                    },
                ..
            } = rule
                && if *opponents_only {
                    self.opponents_of(*seat)
                        .is_ok_and(|opps| opps.contains(&actor))
                } else {
                    *any_player || *seat == actor
                }
                && self.cast_targets_match_spell_target_shape(
                    target,
                    &payment,
                    matching.target_shape,
                    None,
                    *seat,
                    &current,
                )
                && matching.matches_characteristics(current_spell, aura_or_equipment, None)
                && self.spell_filter_matches_chosen_name(*matching, current_spell, None)
            {
                let disc = match amount {
                    crate::characteristics::SpellDiscount::Fixed(value) => {
                        RulesInteger::from(i64::from(value.get()))
                    }
                    crate::characteristics::SpellDiscount::Dynamic(expr) => {
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &current.objects,
                            source: ObjectId::SENTINEL,
                            controller: *seat,
                            name_rules: &self.name_rules,
                            trigger_subject: Some(spell),
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_value_expr(&ctx, expr).max(0.into())
                    }
                    crate::characteristics::SpellDiscount::PerTarget(value) => {
                        let count = Self::cast_target_count(target, &payment);
                        RulesInteger::from(count as i64).times(&i64::from(value.get()).into())
                    }
                    crate::characteristics::SpellDiscount::PerExperienceCounter(value) => self
                        .experience_counters(*seat)
                        .times(&i64::from(value.get()).into()),
                    crate::characteristics::SpellDiscount::ControlledCreaturesWithPlusOneCounters => {
                        self.counted_cast_discount(
                            crate::program::CastCostCount::ControlledCreaturesWithPlusOneCounters,
                            spell,
                            *seat,
                            &current,
                        )
                    }
                    crate::characteristics::SpellDiscount::SourcePlusOneCounters => 0.into(),
                };
                cost.generic = cost.generic.minus(&disc).max(0.into());
            }
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::FirstSpellRule {
                        filter,
                        own_turn_only,
                        each_player,
                        discount,
                        ..
                    },
                ..
            } = rule
                && (*each_player || *seat == actor)
                && *discount > 0
                && (!*own_turn_only || self.is_active_seat(actor) || self.window.is_active(actor))
                && self.spell_filter_matches_cast(
                    *filter,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    Some(*seat),
                )
                && (filter.ordinal_this_turn.is_some()
                    || self.prior_matching_spells_cast_this_turn(actor, *filter) == 0)
            {
                cost.generic = cost
                    .generic
                    .minus(&i64::from(*discount).into())
                    .max(0.into());
            }
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::DiscountMana {
                        any_player,
                        opponents_only,
                        matching,
                        mana,
                        colored_only,
                        scale,
                    },
                ..
            } = rule
                && if *opponents_only {
                    self.opponents_of(*seat)
                        .is_ok_and(|opps| opps.contains(&actor))
                } else {
                    *any_player || *seat == actor
                }
                && self.cast_targets_match_spell_target_shape(
                    target,
                    &payment,
                    matching.target_shape,
                    None,
                    *seat,
                    &current,
                )
                && self.spell_filter_matches_cast(
                    *matching,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    Some(*seat),
                )
            {
                let factor = match scale {
                    None => RulesInteger::from(1),
                    Some(expr) => self.resolve_value_expr_at(*seat, expr, None)?.max(0.into()),
                };
                if factor.is_positive() {
                    let scaled = scale_mana_cost(mana, &factor);
                    apply_mana_discount(&mut cost, &scaled, *colored_only);
                }
            }
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::DiscountHalfGeneric {
                        any_player,
                        matching,
                        halves,
                    },
                ..
            } = rule
                && (*any_player || *seat == actor)
                && self.cast_targets_match_spell_target_shape(
                    target,
                    &payment,
                    matching.target_shape,
                    None,
                    *seat,
                    &current,
                )
                && self.spell_filter_matches_cast(
                    *matching,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    Some(*seat),
                )
            {
                total_half_generic_discount =
                    total_half_generic_discount.saturating_add(u32::from(*halves));
            }
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::KeywordCastCost {
                        keyword,
                        controller,
                        delta,
                        less: true,
                        ..
                    },
                ..
            } = rule
                && keyword_cost_controller_matches(*controller, *seat)
                && keyword_cast_matches(*keyword)
            {
                cost.generic = cost.generic.minus(&i64::from(*delta).into()).max(0.into());
            }
        }
        for active in &self.temporary_rules {
            let Some(rule) = self.active_temporary_static(active, &current) else {
                continue;
            };
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::Discount {
                        any_player,
                        opponents_only,
                        matching,
                        amount,
                    },
                ..
            } = rule
                && if *opponents_only {
                    self.opponents_of(active.controller)
                        .is_ok_and(|opps| opps.contains(&actor))
                } else {
                    *any_player || active.controller == actor
                }
                && self.cast_targets_match_spell_target_shape(
                    target,
                    &payment,
                    matching.target_shape,
                    active.source_object.and_then(|sid| current.get(sid)),
                    active.controller,
                    &current,
                )
                && matching.matches_characteristics(current_spell, aura_or_equipment, None)
                && self.spell_filter_matches_chosen_name(
                    *matching,
                    current_spell,
                    active.source_object,
                )
            {
                let disc = match amount {
                    crate::characteristics::SpellDiscount::Fixed(value) => {
                        RulesInteger::from(i64::from(value.get()))
                    }
                    crate::characteristics::SpellDiscount::Dynamic(expr) => {
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &current.objects,
                            source: active.source_object.unwrap_or(ObjectId::SENTINEL),
                            controller: active.controller,
                            name_rules: &self.name_rules,
                            trigger_subject: Some(spell),
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_value_expr(&ctx, expr).max(0.into())
                    }
                    crate::characteristics::SpellDiscount::PerTarget(value) => {
                        let count = Self::cast_target_count(target, &payment);
                        RulesInteger::from(count as i64).times(&i64::from(value.get()).into())
                    }
                    crate::characteristics::SpellDiscount::PerExperienceCounter(value) => self
                        .experience_counters(active.controller)
                        .times(&i64::from(value.get()).into()),
                    crate::characteristics::SpellDiscount::ControlledCreaturesWithPlusOneCounters => {
                        self.counted_cast_discount(
                            crate::program::CastCostCount::ControlledCreaturesWithPlusOneCounters,
                            spell,
                            actor,
                            &current,
                        )
                    }
                    crate::characteristics::SpellDiscount::SourcePlusOneCounters => active
                        .source_object
                        .map_or_else(
                            || 0.into(),
                            |obj| self.counters_of_kind(obj, CounterKind::PlusOne),
                        ),
                };
                cost.generic = cost.generic.minus(&disc).max(0.into());
            }
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::DiscountMana {
                        any_player,
                        opponents_only,
                        matching,
                        mana,
                        colored_only,
                        scale,
                    },
                ..
            } = rule
                && if *opponents_only {
                    self.opponents_of(active.controller)
                        .is_ok_and(|opps| opps.contains(&actor))
                } else {
                    *any_player || active.controller == actor
                }
                && self.cast_targets_match_spell_target_shape(
                    target,
                    &payment,
                    matching.target_shape,
                    active.source_object.and_then(|sid| current.get(sid)),
                    active.controller,
                    &current,
                )
                && self.spell_filter_matches_cast(
                    *matching,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    Some(active.controller),
                )
            {
                let factor = match scale {
                    None => RulesInteger::from(1),
                    Some(expr) => self
                        .resolve_value_expr_at(active.controller, expr, None)?
                        .max(0.into()),
                };
                if factor.is_positive() {
                    let scaled = scale_mana_cost(mana, &factor);
                    apply_mana_discount(&mut cost, &scaled, *colored_only);
                }
            }
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::DiscountHalfGeneric {
                        any_player,
                        matching,
                        halves,
                    },
                ..
            } = rule
                && (*any_player || active.controller == actor)
                && self.cast_targets_match_spell_target_shape(
                    target,
                    &payment,
                    matching.target_shape,
                    active.source_object.and_then(|sid| current.get(sid)),
                    active.controller,
                    &current,
                )
                && self.spell_filter_matches_cast(
                    *matching,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    Some(active.controller),
                )
            {
                total_half_generic_discount =
                    total_half_generic_discount.saturating_add(u32::from(*halves));
            }
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::KeywordCastCost {
                        keyword,
                        controller,
                        delta,
                        less: true,
                        ..
                    },
                ..
            } = rule
                && keyword_cost_controller_matches(*controller, active.controller)
                && keyword_cast_matches(*keyword)
            {
                cost.generic = cost.generic.minus(&i64::from(*delta).into()).max(0.into());
            }
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::FirstSpellRule {
                        filter,
                        own_turn_only,
                        each_player,
                        discount,
                        ..
                    },
                ..
            } = rule
                && (*each_player || active.controller == actor)
                && *discount > 0
                && (!*own_turn_only || self.is_active_seat(actor) || self.window.is_active(actor))
                && self.spell_filter_matches_cast(
                    *filter,
                    current_spell,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    Some(active.controller),
                )
                && (filter.ordinal_this_turn.is_some()
                    || self.prior_matching_spells_cast_this_turn(actor, *filter) == 0)
            {
                cost.generic = cost
                    .generic
                    .minus(&i64::from(*discount).into())
                    .max(0.into());
            }
        }
        if total_half_generic_discount >= 2 {
            cost.generic = cost
                .generic
                .minus(&i64::from(total_half_generic_discount / 2).into())
                .max(0.into());
        }
        // CR 601.2f step 4: Effects that directly affect the total cost (e.g. Trinisphere).
        let mut minimum_total_mana: u8 = 0;
        for permanent in current.objects.values() {
            if permanent.zone != ObjectZone::Battlefield {
                continue;
            }
            for rule in permanent.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CostModifier {
                    modifier: crate::characteristics::SpellCostModifier::MinimumSpellCost(min_cost),
                    ..
                } = rule
                {
                    minimum_total_mana = minimum_total_mana.max(*min_cost);
                }
            }
        }
        if minimum_total_mana > 0 {
            let min_int = RulesInteger::from(i64::from(minimum_total_mana));
            let current_mv = cost
                .required
                .values()
                .fold(cost.generic.clone(), |acc, n| acc.plus(n));
            if current_mv < min_int {
                cost.generic = cost.generic.plus(&min_int.minus(&current_mv));
            }
        }
        let mut unpaid_mana = cost.clone();
        self.allocate_cast_resources(
            &mut unpaid_mana,
            &payment.objects,
            &current,
            current_spell,
            actor,
        )?;
        if let Some((quoted, min_total_out, _)) = quote_only {
            *quoted = Some(unpaid_mana);
            *min_total_out =
                (minimum_total_mana > 0).then(|| RulesInteger::from(i64::from(minimum_total_mana)));
            return Err(EffectError::InsufficientMana);
        }
        let mana_spend_policy = self.collect_cast_mana_spend_policy(
            &current,
            actor,
            spell,
            current_spell,
            source,
            aura_or_equipment,
            temp_zone_any_color,
            temp_zone_any_type,
            &static_exile_grant,
        );
        let (optional_life_discounts, zero_reduction_optional_life) = self
            .optional_pay_life_color_discounts_for(
                &current,
                current_spell,
                actor,
                &payment.static_optional_life,
                &mut unpaid_mana,
            );
        if !payment.static_optional_life.iter().all(|id| {
            zero_reduction_optional_life
                .iter()
                .any(|(source, _)| source == id)
        }) {
            return Err(EffectError::InvalidCastResource);
        }
        let defer_life_sub = payment.open_mana_window
            || resolving_cast
                .as_ref()
                .is_some_and(|c| !c.mana_abilities.is_empty());
        let avail_with_restricted = |kind: ManaType| -> RulesInteger {
            let restricted = payment
                .restricted_mana
                .iter()
                .filter(|r| r.mana_type == kind)
                .fold(RulesInteger::from(0), |acc, r| acc.plus(&r.amount));
            self.unrestricted_mana(actor, kind).plus(&restricted)
        };
        let defer_optional_life = defer_life_sub && payment.static_optional_life.is_empty();
        let mut total_optional_life: RulesInteger = 0.into();
        if !optional_life_discounts.is_empty()
            && payment.static_optional_life.is_empty()
            && !defer_life_sub
        {
            let discounted_life = crate::mana::apply_optional_pay_life_color_discounts(
                &mut unpaid_mana,
                &optional_life_discounts,
                &mana_spend_policy,
                payment.mana.as_ref(),
                avail_with_restricted,
            );
            total_optional_life = total_optional_life.plus(&discounted_life);
        }
        for (src_id, life_amt) in &zero_reduction_optional_life {
            if payment.static_optional_life.contains(src_id) {
                total_optional_life =
                    total_optional_life.plus(&RulesInteger::from(i64::from(*life_amt)));
            }
        }
        if total_optional_life.is_positive() {
            let needed_life = phyrexian_life.plus(&total_optional_life);
            if current.life_and_creature_costs_prohibited()
                || !self.can_pay_life_at(&current, actor, &needed_life)
            {
                return Err(EffectError::InvalidCastResource);
            }
            phyrexian_life = needed_life;
        }
        let pay_life_subs = self.pay_life_instead_of_mana_symbols_for(&current, actor);
        if !pay_life_subs.is_empty() && !defer_life_sub {
            let substituted_life = crate::mana::apply_pay_life_instead_of_mana(
                &mut unpaid_mana,
                &pay_life_subs,
                &mana_spend_policy,
                payment.mana.as_ref(),
                avail_with_restricted,
            );
            if substituted_life.is_positive() {
                let needed_life = phyrexian_life.plus(&substituted_life);
                if current.life_and_creature_costs_prohibited()
                    || !self.can_pay_life_at(&current, actor, &needed_life)
                {
                    return Err(EffectError::InvalidCastResource);
                }
                phyrexian_life = needed_life;
            }
        }
        // CR 702.132 Assist: another player may pay some or all of the spell's generic mana cost.
        let assist_payment: Option<(SeatId, crate::mana::ManaPayment)> =
            if payment.assist_player.is_some() || payment.assist_mana.is_some() {
                if !self.spell_has_assist(program, spell, actor, &current) {
                    return Err(EffectError::InvalidCastResource);
                }
                let helper = payment
                    .assist_player
                    .ok_or(EffectError::InvalidCastResource)?;
                if helper == actor || !self.window.participants().contains(&helper) {
                    return Err(EffectError::InvalidCastResource);
                }
                if let Some(helper_mana) = payment.assist_mana.as_ref() {
                    let helper_total = helper_mana
                        .spend
                        .iter()
                        .fold(RulesInteger::from(0), |acc, u| acc.plus(&u.amount));
                    if helper_total > unpaid_mana.generic {
                        return Err(EffectError::InvalidCastResource);
                    }
                    if helper_total.is_positive() {
                        unpaid_mana.generic = unpaid_mana.generic.minus(&helper_total);
                        Some((helper, helper_mana.clone()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
        // CR 702.174 Gift: as an additional cost to cast a spell with gift, the caster may
        // choose an opponent to promise the gift to.
        if let Some(recipient) = payment.gift_recipient
            && (program.gift.is_none()
                || source.face_down().is_some()
                || !self.opponents_of(actor)?.contains(&recipient))
        {
            return Err(EffectError::InvalidCastResource);
        }
        // CR 601.2h: "You can't spend mana to cast this spell" (Hogaak, Arisen Necropolis).
        // After convoke/delve/improvise and cost reductions, any remaining unpaid mana would
        // require spending mana from the pool and must be rejected.
        let cant_spend_mana = program
            .continuous
            .as_deref()
            .into_iter()
            .chain(program.additional_battlefield_abilities.iter())
            .any(|ab| {
                matches!(
                    ab,
                    crate::characteristics::StaticContinuousAbility::Restriction {
                        rule: crate::characteristics::StaticRestriction::CantSpendManaToCastSelf,
                        ..
                    }
                )
            });
        if cant_spend_mana && unpaid_mana.total() > RulesInteger::from(0) {
            return Err(EffectError::InvalidCastResource);
        }
        let mut window = if payment.prepare {
            self.window
                .admit_prepared_spell_copy(self.window.revision(), actor, program.clone())?
        } else {
            self.window
                .admit_card_spell(self.window.revision(), actor, spell, resolving_parent)?
        };
        let entry = window
            .entries()
            .last()
            .ok_or(EffectError::InconsistentProgram)?
            .id();
        if let Some((_, half)) = selected {
            let Some(StackKind::CardSpell(stacked)) =
                window.entries().last().map(|entry| entry.kind())
            else {
                return Err(EffectError::InconsistentProgram);
            };
            window.select_split_half(*stacked, half)?;
        }
        if siege || disturb.is_some() || payment.modal_back || cast_transformed.is_some() {
            let Some(StackKind::CardSpell(stacked)) =
                window.entries().last().map(|entry| entry.kind())
            else {
                return Err(EffectError::InconsistentProgram);
            };
            window.select_siege_back(*stacked)?;
        }
        if payment.prototype {
            let Some(StackKind::CardSpell(stacked)) =
                window.entries().last().map(|entry| entry.kind())
            else {
                return Err(EffectError::InconsistentProgram);
            };
            window.select_prototype_spell(*stacked)?;
        }
        if payment.adventure {
            window.select_adventure_spell(entry)?;
        }
        let mut life_payment = match life_price {
            Some(expr) if expr.is_chosen_x() => chosen_x.clone(),
            Some(ValueExpr::Literal(n)) => Some(n.clone()),
            None => None,
            _ => return Err(EffectError::InconsistentProgram),
        };
        if let Some(tax_life) = commander_tax_life_due {
            life_payment = Some(life_payment.unwrap_or_else(|| 0.into()).plus(&tax_life));
        }
        // Life surcharges and mana modifiers price the same announcement,
        // including grouped, modal, splice and repeated target references.
        let announced_targets = Self::cast_target_set(target, &payment);
        let target_count = i64::try_from(announced_targets.len()).unwrap_or(i64::MAX);
        for rule in program
            .continuous
            .as_deref()
            .into_iter()
            .chain(program.additional_battlefield_abilities.iter())
        {
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::AdditionalExtraCost {
                        cost: extra_cost,
                        is_activation: false,
                        self_only: true,
                        scale,
                        ..
                    },
                ..
            } = rule
                && let crate::activated::ExtraActivationCost::PayLife(
                    crate::activated::ExtraLifeCost::Fixed(n),
                ) = extra_cost.as_ref()
            {
                let mult = match scale {
                    crate::characteristics::AdditionalCostScale::Fixed => 1i64,
                    crate::characteristics::AdditionalCostScale::PerTarget => target_count,
                    crate::characteristics::AdditionalCostScale::PerManaSymbol(mt) => {
                        i64::try_from(
                            cost.required
                                .get(mt)
                                .and_then(RulesInteger::to_usize)
                                .unwrap_or(0),
                        )
                        .unwrap_or(0)
                    }
                };
                let extra_life = i64::from(*n).saturating_mul(mult);
                if extra_life > 0 {
                    life_payment = Some(
                        life_payment
                            .unwrap_or_else(|| 0.into())
                            .plus(&RulesInteger::from(extra_life)),
                    );
                }
            }
        }
        for perm in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for rule in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CostModifier {
                    modifier:
                        crate::characteristics::SpellCostModifier::AdditionalExtraCost {
                            filter,
                            cost: extra_cost,
                            is_activation: false,
                            self_only: false,
                            scale,
                            ..
                        },
                    ..
                } = rule
                    && let crate::activated::ExtraActivationCost::PayLife(
                        crate::activated::ExtraLifeCost::Fixed(n),
                    ) = extra_cost.as_ref()
                {
                    let (c0, c1) = filter.clauses();
                    let spell_matches = std::iter::once(&c0).chain(c1.as_ref()).any(|clause| {
                        let ctrl_ok = match clause.controller {
                            crate::program::ControllerFilter::Any => true,
                            crate::program::ControllerFilter::You => perm_ctrl == actor,
                            crate::program::ControllerFilter::Opponent => self
                                .opponents_of(perm_ctrl)
                                .is_ok_and(|opps| opps.contains(&actor)),
                            crate::program::ControllerFilter::NotYou => perm_ctrl != actor,
                            _ => false,
                        };
                        if !ctrl_ok {
                            return false;
                        }
                        if clause
                            .flags
                            .contains(crate::program::ObjectFilterFlags::TARGETS_SOURCE)
                            && !announced_targets.contains(&TargetRef::Object(perm.object))
                        {
                            return false;
                        }
                        if !clause.any_types.is_empty()
                            && !program
                                .card_types
                                .iter()
                                .any(|ct| clause.any_types.contains(*ct))
                        {
                            return false;
                        }
                        if !clause.forbidden_types.is_empty()
                            && program
                                .card_types
                                .iter()
                                .any(|ct| clause.forbidden_types.contains(*ct))
                        {
                            return false;
                        }
                        true
                    });
                    if !spell_matches {
                        continue;
                    }
                    let mult = match scale {
                        crate::characteristics::AdditionalCostScale::Fixed => 1i64,
                        crate::characteristics::AdditionalCostScale::PerTarget => target_count,
                        crate::characteristics::AdditionalCostScale::PerManaSymbol(mt) => {
                            i64::try_from(
                                cost.required
                                    .get(mt)
                                    .and_then(RulesInteger::to_usize)
                                    .unwrap_or(0),
                            )
                            .unwrap_or(0)
                        }
                    };
                    let extra_life = i64::from(*n).saturating_mul(mult);
                    if extra_life > 0 {
                        life_payment = Some(
                            life_payment
                                .unwrap_or_else(|| 0.into())
                                .plus(&RulesInteger::from(extra_life)),
                        );
                    }
                }
            }
        }
        if (self.is_active_seat(actor) || self.window.is_active(actor))
            && turn.is_some_and(|turn| {
                matches!(
                    turn.position().step,
                    crate::turn::Step::PrecombatMain | crate::turn::Step::PostcombatMain
                )
            })
        {
            window.mark_main_phase_cast(entry)?;
        }
        let life_payment = if alternative_life {
            Some(
                life_payment
                    .unwrap_or_else(|| 0.into())
                    .plus(&program.mana_value()),
            )
        } else {
            life_payment
        };
        let life_payment = if phyrexian_life.is_positive() {
            Some(phyrexian_life.plus(&life_payment.unwrap_or_else(|| 0.into())))
        } else {
            life_payment
        };
        let life_payment = if via_printed_flashback && program.flashback_life > 0 {
            Some(
                life_payment
                    .unwrap_or_else(|| 0.into())
                    .plus(&i64::from(program.flashback_life).into()),
            )
        } else {
            life_payment
        };
        if let Some(x) = chosen_x {
            window.set_chosen_x(entry, x)?;
        }
        if let Some(target) = target {
            mode_targets.insert(
                0,
                TargetChoice {
                    id: TargetId(0),
                    clause: TargetClauseId(0),
                    target,
                },
            );
        }
        if let Some((minimum, maximum)) = target_bounds {
            mode_clauses = vec![TargetClause {
                id: TargetClauseId(0),
                minimum,
                maximum,
            }];
        } else if mode_clauses.is_empty() {
            mode_clauses = mode_targets
                .iter()
                .map(|choice| TargetClause {
                    id: choice.clause,
                    minimum: 1,
                    maximum: 1,
                })
                .collect();
        }
        if !spliced.is_empty()
            && let StackPayload::Instructions(ref base) = payload
        {
            let mut offset = base.body.instructions.len();
            for addition in &mut spliced {
                let shift =
                    isize::try_from(offset).map_err(|_| EffectError::InconsistentProgram)?;
                if shift != 0 {
                    for op in &mut addition.body.instructions {
                        op.shift_jumps(shift, 0);
                    }
                }
                offset = offset
                    .checked_add(addition.body.instructions.len())
                    .ok_or(EffectError::InconsistentProgram)?;
            }
        }
        let via_granted_beam_me_up = from_graveyard
            && !gy_abilities_removed
            && matches!(program.kind, ProgramKind::Spell(_))
            && current_spell.has_keyword(KeywordAbility::BeamMeUpEqualToManaCost)
            && !via_flashback
            && !via_escape
            && !mayhem
            && disturb.is_none()
            && graveyard_discard.is_none()
            && graveyard_permission.is_none()
            && !temp_zone_allowed
            && resolving_parent.is_none()
            && external_alternative.is_none()
            && !from_free_exile
            && !payment.use_alternative
            && via_gy_alt_cost.is_none();
        if (resolving_cast
            .and_then(|cast| cast.immediate_override)
            .is_some_and(|ov| ov.exile_if_would_go_to_graveyard)
            || temp_zone_exile_on_gy
            || graveyard_permission
                .as_ref()
                .is_some_and(|cand| cand.exile_on_gy)
            || via_granted_beam_me_up
            || (via_gy_alt_cost.is_some()
                && matches!(
                    current_spell.printed_text.graveyard_self_cast,
                    Some(
                        crate::program::GraveyardSelfCast::WithAlternativeCost {
                            exile_if_graveyard: true,
                            ..
                        } | crate::program::GraveyardSelfCast::ConditionalAlternative {
                            exile_if_graveyard: true,
                            ..
                        }
                    )
                ))
            || (from_graveyard
                && current_spell
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&current_spell.printed_text.additional_battlefield_abilities)
                    .any(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::CastPermission {
                                permission:
                                    crate::characteristics::CastPermissionRule::GraveyardSelfConditional {
                                        exile_if_graveyard: true,
                                        ..
                                    },
                                ..
                            }
                        )
                    })))
            && let StackPayload::Instructions(bound) = &mut payload
        {
            bound.exile_if_graveyard = true;
            bound.exile_on_resolve = true;
        }
        splice::append_splice_text(&mut payload, &spliced, &mut mode_clauses, &mut mode_targets)?;
        if !mode_clauses.is_empty() {
            window.bind_targets(entry, mode_clauses, mode_targets)?;
        }
        if payment.use_alternative {
            window.mark_conditional_cost(entry)?;
            if let Some(defender) = sneak_defender {
                window.note_attacking_defender(entry, defender)?;
            }
        }
        let bargained = payment
            .objects
            .iter()
            .any(|r| matches!(r, CastResource::Bargain(_)));
        let paid_casualty = payment
            .objects
            .iter()
            .any(|r| matches!(r, CastResource::Casualty(_)));
        if bought_back || bargained || !kicked.is_empty() {
            window.set_additional_costs(entry, bought_back, bargained, kicked)?;
        }
        if collected_evidence {
            window.mark_evidence_collected(entry)?;
        }
        if let Some(recipient) = payment.gift_recipient {
            window.set_gift_promised(entry, recipient)?;
        }
        if !static_entering_counters.is_empty() {
            window.set_static_entering_counters(entry, static_entering_counters)?;
        }
        if let Some(returned_id) = payment.objects.iter().find_map(|r| match r {
            CastResource::WebSlinging(id) | CastResource::Sneak(id) => Some(*id),
            _ => None,
        }) && let Some(snap) = self.capture_object_snapshot(returned_id, &current)
        {
            window.set_returned_cost_lki(entry, snap)?;
        }
        if !payment.additional.is_empty()
            || !replicated.is_empty()
            || payment.objects.iter().any(|r| {
                matches!(
                    r,
                    CastResource::SacrificeForSpell(_)
                        | CastResource::DiscardForSpell(_)
                        | CastResource::TapCreatureForSpell(_)
                        | CastResource::ExileGraveyardCreatureForSpell(_)
                        | CastResource::ExileGraveyardCardForSpell(_)
                        | CastResource::Casualty(_)
                        | CastResource::ExtraCost(_)
                        | CastResource::RemoveCounterForReduction { .. }
                )
            })
        {
            window.mark_additional_cost_paid(entry)?;
        }
        let paid_granted_replicate = !granted_replicate.is_empty();
        if !replicated.is_empty() {
            window.set_replicate(entry, replicated, granted_replicate)?;
        }
        let gy_alt_exile = via_gy_alt_cost.is_some()
            && matches!(
                current_spell.printed_text.graveyard_self_cast,
                Some(
                    crate::program::GraveyardSelfCast::WithAlternativeCost {
                        exile_if_graveyard: true,
                        ..
                    } | crate::program::GraveyardSelfCast::ConditionalAlternative {
                        exile_if_graveyard: true,
                        ..
                    }
                )
            );
        if aftermath {
            window.mark_exile_cast(entry, crate::stack_window::ExileCast::Aftermath)?;
        } else if via_granted_beam_me_up {
            window.mark_exile_cast(entry, crate::stack_window::ExileCast::BeamMeUp)?;
        } else if disturb.is_some() || cast_graveyard_target || gy_alt_exile {
            window.mark_exile_cast(entry, crate::stack_window::ExileCast::IfGraveyard)?;
        } else if via_flashback {
            window.mark_exile_cast(entry, crate::stack_window::ExileCast::Flashback)?;
        } else if harmonize_paid {
            window.mark_exile_cast(entry, crate::stack_window::ExileCast::Harmonize)?;
        } else if matches!(graveyard_discard, Some(CastResource::JumpStart(_))) {
            window.mark_exile_cast(entry, crate::stack_window::ExileCast::JumpStart)?;
        }
        let mut next = self.clone();
        if payment.prepare {
            next.characteristics.prepared.remove(&spell);
            next.characteristics
                .ext
                .prepared_exile_copies
                .remove(&spell);
        }
        if let Some(host_perm) = from_prepared_exile_host {
            next.characteristics.prepared.remove(&host_perm);
            next.characteristics
                .ext
                .prepared_exile_copies
                .remove(&host_perm);
        }
        if let Some(idx) = temp_zone_consumed_idx {
            consumed_temp_rules.push(idx);
        }
        let mut mark_entry_uncounterable = false;
        let mut uncounterable_colors = crate::program::ColorMask::EMPTY;
        for (rule_idx, active) in self.temporary_rules.iter().enumerate() {
            if active.consumed {
                continue;
            }
            if let crate::program::TemporaryRuleKind::CantBeCountered {
                colors,
                filter,
                controller_only,
                next_only: true,
                ..
            } = &active.rule
            {
                if *controller_only && active.controller != actor {
                    continue;
                }
                let matches_spell = filter.is_none_or(|f| {
                    self.matches_object_filter(
                        f,
                        current_spell,
                        active.controller,
                        None,
                        &BTreeSet::new(),
                        &current,
                    )
                });
                if matches_spell {
                    consumed_temp_rules.push(rule_idx);
                    if colors.is_empty() {
                        mark_entry_uncounterable = true;
                    } else {
                        uncounterable_colors = uncounterable_colors.union(*colors);
                    }
                }
            }
        }
        for rule_idx in consumed_temp_rules {
            if let Some(active) = next.temporary_rules.get_mut(rule_idx) {
                active.consumed = true;
            }
        }
        let cast_card_id = next.window.cards().get(spell).and_then(|o| o.card_id());
        for active in &mut next.temporary_rules {
            if matches!(
                active.duration,
                crate::characteristics::ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilNextCast
                )
            ) && (active.resolved_objects.contains(&spell)
                || cast_card_id.is_some_and(|cid| {
                    active
                        .resolved_objects
                        .iter()
                        .any(|&o| next.window.cards().get(o).and_then(|c| c.card_id()) == Some(cid))
                })
                || (active.resolved_objects.is_empty() && active.controller == actor))
            {
                active.consumed = true;
            }
        }
        next.characteristics
            .expire_until_next_cast(spell, cast_card_id, next.window.cards());
        if mark_entry_uncounterable {
            next.uncounterable_stack_entries.insert(entry);
        }
        if matches!(
            zone_cast_ext_alt,
            Some((
                _,
                crate::characteristics::CastPermissionAltCost::WaterbendManaValue
            ))
        ) {
            next.pending_waterbend_alt_mv
                .insert(entry, program.mana_value());
        }
        if !uncounterable_colors.is_empty() {
            let slot = next
                .uncounterable_by_colors
                .entry(entry)
                .or_insert(crate::program::ColorMask::EMPTY);
            *slot = slot.union(uncounterable_colors);
        }
        next.revision = revision;
        next.payloads.insert(entry, payload);
        if via_granted_dash {
            next.granted_dash_entries.insert(entry);
        }
        if via_granted_blitz {
            next.granted_blitz_entries.insert(entry);
        }
        if via_granted_evoke {
            next.granted_evoke_entries.insert(entry);
        }
        if let Some(kind) = type_payment {
            let (&grant, _) = next
                .typed_exile_cohorts
                .iter()
                .find(|(_, cohort)| cohort.player == actor && cohort.cards.contains(&spell))
                .ok_or(EffectError::InconsistentProgram)?;
            next.typed_exile_pending.insert(entry, (grant, kind));
        }
        let permissions = graveyard_permission
            .as_ref()
            .and_then(|cand| cand.once_each_turn.then_some((cand.source, cand.ability)))
            .into_iter()
            .chain(static_exile_once_permission)
            .chain(library_top_once_permission)
            .chain(outside_the_game_once_permission)
            .chain(zone_cast_ext_once_permission)
            .chain(
                external_alternative
                    .and_then(|(source, ability, once, _)| once.then_some((source, ability))),
            )
            .collect::<Vec<_>>();
        if !permissions.is_empty() {
            next.source_cast_pending.insert(entry, permissions);
        }
        if let Some(cand) = graveyard_permission.as_ref()
            && let Some(used_type) = cand.used_type
        {
            next.source_cast_type_uses
                .entry((cand.source, cand.ability))
                .or_default()
                .insert(used_type);
        }
        next.characteristics.foretold.remove(&spell);
        next.characteristics
            .foretold_granted_discount
            .remove(&spell);
        next.window = window;
        let mut append = RulesJournal::default();
        let announcement = self.rules_snapshot(turn)?;
        let admitted_object = match next
            .window
            .entries()
            .last()
            .ok_or(EffectError::InconsistentProgram)?
            .kind()
        {
            StackKind::CardSpell(id) => *id,
            _ => return Err(EffectError::InconsistentProgram),
        };
        if hand_copy.is_some() && !payment.prepare {
            next.characteristics
                .transfer_hand_copy_to_stack(spell, admitted_object);
        }
        if cast_for_madness {
            next.window.mark_cast_with_madness(entry);
        }
        if via_escape {
            next.window.mark_cast_with_escape(entry);
        }
        if flash_extra_cost_active {
            next.window.mark_cast_with_flash_extra_cost(entry);
        }
        if cast_bestowed {
            next.characteristics.bestowed_spells.insert(admitted_object);
        }
        if !payment.modes.is_empty() {
            next.characteristics
                .spell_chosen_mode_counts
                .insert(admitted_object, payment.modes.len());
        }
        if resolving_cast.is_some_and(|cast| cast.kind == ExileCastAbility::Suspend)
            && current_spell.is_creature()
        {
            next.characteristics
                .suspend_haste
                .insert(admitted_object, (actor, None));
        }
        let resulting_mana_value = next.stack_spell_mana_value(admitted_object)?;
        if let Some(cast) = resolving_cast
            && cast.kind == ExileCastAbility::Cascade
        {
            let cascade = next
                .cascade_batch(cast.parent)
                .ok_or(EffectError::InconsistentProgram)?;
            if !cascade.allows_result(spell, &resulting_mana_value) {
                return Err(EffectError::InvalidCastResource);
            }
        }
        let movement = crate::object_identity::ObjectMovement {
            before: source.clone(),
            after: next
                .window
                .cards()
                .get(admitted_object)
                .ok_or(EffectError::InconsistentProgram)?
                .clone(),
        };
        let announcement_record_start = append.records.len();
        next.emit_from(
            crate::occurrence::EventCause::CastAnnouncement { entry },
            &announcement,
            turn,
            &mut append,
            |previous, current, controllers| {
                let mut events = if payment.prepare {
                    vec![crate::occurrence::RulesOccurrence::PreparedSpellCast {
                        source: spell,
                        entry,
                    }]
                } else {
                    vec![zone_occurrence_at(
                        previous,
                        current,
                        &movement,
                        crate::occurrence::ZoneReason::CastAnnouncement,
                        controllers,
                    )?]
                };
                events.extend(spliced.iter().map(|addition| {
                    crate::occurrence::RulesOccurrence::HandCardRevealed {
                        object: addition.card.clone(),
                    }
                }));
                if chose_modes_at_random {
                    events.push(crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: crate::program::PlayerTriggerAction::ChoseModesAtRandom,
                    });
                }
                if selected_targets_at_random {
                    events.push(crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: crate::program::PlayerTriggerAction::SelectedTargetsAtRandom,
                    });
                }
                Ok(events)
            },
        )?;
        let announcement_event = append.records[announcement_record_start..].iter().find_map(|record| match record {
            crate::occurrence::RulesRecord::Event(event) if matches!(&event.cause, crate::occurrence::EventCause::CastAnnouncement { entry: actual } if *actual == entry) => Some(event.id),
            _ => None,
        }).ok_or(EffectError::InconsistentProgram)?;
        if let Some(cand) = graveyard_permission {
            if cand.exile_on_leave_battlefield {
                next.pending_permanent_exile_on_leave.insert(entry);
            }
            if !cand.granted_triggers.is_empty() {
                next.pending_permanent_granted_triggers
                    .insert(entry, cand.granted_triggers);
            }
            if let Some((kind, count)) = cand.entry_counter
                && count > 0
            {
                next.pending_next_spell_entry_counters
                    .entry(entry)
                    .or_default()
                    .push((kind, RulesInteger::from(i64::from(count))));
            }
        }
        if !pending_next_spell_counters.is_empty() {
            next.pending_next_spell_entry_counters
                .entry(entry)
                .or_default()
                .extend(pending_next_spell_counters);
        }
        if used_flash_sac_cleanup {
            next.characteristics
                .flash_sac_cleanup_spells
                .insert(admitted_object);
        }
        if granted_next_spell_cascades > 0
            || granted_next_spell_storms > 0
            || granted_next_spell_demonstrates > 0
            || paid_sticker_kicker
        {
            let spell_appearance = next
                .rules_snapshot(turn)?
                .view()
                .appearance(admitted_object)
                .ok_or(EffectError::InconsistentProgram)?;
            for _ in 0..granted_next_spell_demonstrates {
                let ability = crate::program::TriggeredAbility::demonstrate(
                    crate::program::TriggeredAbilityId(0),
                );
                next.triggers.delay_event_trigger(
                    spell_appearance.clone(),
                    actor,
                    ability.condition,
                    Vec::new(),
                    ability.body,
                    crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                    true,
                    None,
                    None,
                    None,
                    Vec::new(),
                );
            }
            for _ in 0..granted_next_spell_cascades {
                let ability = crate::program::TriggeredAbility::cascade(
                    crate::program::TriggeredAbilityId(0),
                );
                next.triggers.delay_event_trigger(
                    spell_appearance.clone(),
                    actor,
                    ability.condition,
                    Vec::new(),
                    ability.body,
                    crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                    true,
                    None,
                    None,
                    None,
                    Vec::new(),
                );
            }
            for _ in 0..granted_next_spell_storms {
                let ability = crate::program::TriggeredAbility::spell_copies(
                    crate::program::TriggeredAbilityId(0),
                    crate::program::CastCopyKeyword::Storm,
                );
                next.triggers.delay_event_trigger(
                    spell_appearance.clone(),
                    actor,
                    ability.condition,
                    Vec::new(),
                    ability.body,
                    crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                    true,
                    None,
                    None,
                    None,
                    Vec::new(),
                );
            }
            if paid_sticker_kicker {
                // Unfinity Sticker Kicker (e.g. Wicker Picker):
                // "If you do, you get {TK}, then you may put a sticker on it."
                let ticket_kind = crate::effects::CounterKind::from_oracle_label("ticket")
                    .expect("ticket counter kind exists");
                let body = crate::program::ExecutableBody::new(
                    crate::program::BodyTarget::None,
                    vec![
                        Instruction::MutatePlayer(Box::new(crate::toolbox::MutatePlayerSpec::new(
                            crate::toolbox::PlayerSelector::Resolving(
                                crate::program::ResolvingPlayer::Controller,
                            ),
                            crate::toolbox::PlayerMutation::Counter {
                                kind: ticket_kind,
                                amount: crate::program::ValueExpr::Literal(RulesInteger::from(1)),
                                pay: false,
                            },
                        ))),
                        Instruction::OptionalSequence {
                            chooser: crate::program::ResolvingPlayer::Controller,
                            instructions: 1,
                        },
                        Instruction::MutateObject(Box::new(crate::toolbox::MutateObjectSpec::all(
                            crate::toolbox::ObjectQuery::Source,
                            crate::toolbox::ObjectMutation::StateMarker(
                                crate::toolbox::ObjectStateMarkerOp::PutSticker {
                                    kind: crate::toolbox::StickerKind::Any,
                                    optional: true,
                                    free: false,
                                    max_ticket_cost: None,
                                },
                            ),
                        ))),
                    ],
                );
                next.triggers.delay_event_trigger(
                    spell_appearance.clone(),
                    actor,
                    crate::program::TriggerSpec::self_cast(),
                    Vec::new(),
                    body,
                    crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                    true,
                    None,
                    None,
                    None,
                    Vec::new(),
                );
            }
        }
        let has_attached_spell_copy_trigger = current.objects.values().any(|permanent| {
            permanent.zone == ObjectZone::Battlefield
                && self.characteristics.attachments.get(&permanent.object)
                    == Some(&TargetRef::Player(actor))
                && permanent.printed_text.triggered.iter().any(|trigger| {
                    permanent.abilities.triggered.contains(&trigger.id)
                        && matches!(
                            &*trigger.condition.event,
                            crate::program::TriggerEvent::SpellCast {
                                caster: crate::program::TriggerPlayerScope::EnchantedPlayer,
                                ..
                            }
                        )
                        && trigger.body.instructions.iter().any(|op| {
                            matches!(
                                op,
                                Instruction::StackOp(spec)
                                    if matches!(
                                        spec.op,
                                        crate::toolbox::StackOpKind::CopyOnCast(
                                            crate::program::CastCopyKeyword::OfferCopyToOtherPlayers
                                        )
                                    )
                            )
                        })
                })
        });
        let prepared = PreparedCastPayment {
            library_tops: self
                .window
                .participants()
                .iter()
                .filter_map(|&seat| {
                    self.window
                        .cards()
                        .library(seat)
                        .first()
                        .map(|&id| (seat, id))
                })
                .collect(),
            entry,
            actor,
            cost,
            unpaid_mana,
            payment,
            life_payment,
            mana_value: resulting_mana_value,
            sunburst: current_spell
                .printed_text
                .entry_counter_abilities
                .contains(&crate::program::EntryCounterAbility::Sunburst),
            copy_source_needed: paid_granted_replicate
                || granted_next_spell_storms > 0
                || paid_casualty
                || current_spell
                    .printed_text
                    .triggered
                    .iter()
                    .any(|t| t.cast_copy_keyword().is_some())
                || (source.zone() == ObjectZone::Library(actor)
                    || self.triggers.watches_next_spell(actor)
                    || has_attached_spell_copy_trigger)
                    && (current_spell.has_type(CardType::Instant)
                        || current_spell.has_type(CardType::Sorcery)),
            paid_casualty,
            original_spell: source.clone(),
            announcement_event,
            graveyard_below: if cast_graveyard_target {
                self.window
                    .cards()
                    .graveyard(actor)
                    .iter()
                    .skip_while(|&&id| id != spell)
                    .skip(1)
                    .copied()
                    .collect()
            } else if let ObjectZone::Library(owner) = source.zone() {
                self.window
                    .cards()
                    .library(owner)
                    .iter()
                    .skip_while(|&&id| id != spell)
                    .skip(1)
                    .copied()
                    .collect()
            } else {
                Vec::new()
            },
            foretold_at: self.characteristics.foretold.get(&spell).copied(),
            plotted_at: self.plotted.get(&spell).copied(),
            warped_at: self.warped.get(&spell).copied(),
            time_counters: self.characteristics.time_counters.get(&spell).cloned(),
            assist_payment,
            mana_spend_policy,
            deferred_optional_life_discounts: if defer_optional_life {
                optional_life_discounts
            } else {
                BTreeMap::new()
            },
            deferred_pay_life_subs: if defer_life_sub {
                pay_life_subs
            } else {
                BTreeMap::new()
            },
        };
        if prepared.payment.open_mana_window {
            let receipt = ManaPaymentRecord {
                from_lots: Default::default(),
                source: entry,
                payer: actor,
                cost: prepared.cost.clone(),
                spend: Vec::new(),
                restricted_mana: Vec::new(),
            };
            let chooser_override = resolving_cast.and_then(|c| c.chooser_override);
            let helper = prepared
                .payment
                .assist_player
                .filter(|_| prepared.payment.assist_mana.is_none());
            if helper.is_some() && !prepared.unpaid_mana.generic.is_positive() {
                return Err(EffectError::InvalidCastResource);
            }
            let frame = CastRecoveryFrame {
                assisting: helper.is_some(),
                revision: next.revision,
                chooser: helper.or(chooser_override).unwrap_or(actor),
                caster: actor,
                spell: admitted_object,
                life_cost: if helper.is_some() {
                    0.into()
                } else {
                    prepared.life_payment.clone().unwrap_or_else(|| 0.into())
                },
                mana_cost: if helper.is_some() {
                    ManaCost {
                        generic: prepared.unpaid_mana.generic.clone(),
                        required: BTreeMap::new(),
                    }
                } else {
                    prepared.unpaid_mana.clone()
                },
                mana_spend_policy: if helper.is_some() {
                    crate::mana::ManaSpendPolicy::default()
                } else {
                    prepared.mana_spend_policy.clone()
                },
            };
            let parent_cursor = if resolving_cast.is_some() {
                match next.pending_work.take() {
                    Some(PendingWork::Resolution(cursor)) => Some(cursor),
                    other => {
                        next.pending_work = other;
                        None
                    }
                }
            } else {
                None
            };
            next.deferred_mana_cast = Some(DeferredManaCast {
                prepared,
                remaining: Vec::new(),
                parent_entry: resolving_cast.map(|c| c.parent),
                kind: resolving_cast.map_or(ExileCastAbility::Impulse, |c| c.kind),
                turn: turn.cloned(),
                parent_cursor,
                damage_journal: DamageJournal::default(),
                pre_cast_snapshot,
                library_moved_non_stack: false,
                chooser_override,
            });
            next.pending_work = Some(PendingWork::CastRecovery(Box::new(frame)));
            return Ok(CastTransition::new(next, receipt, append));
        }
        if let Some(cast) = resolving_cast {
            if cast.mana_abilities.iter().any(|act| {
                !current
                    .get(act.source)
                    .and_then(|p| p.mana_output(act.ability))
                    .is_some_and(|out| out.skips_source_tap())
                    && prepared.payment.objects.iter().any(|resource| {
                        matches!(
                            resource,
                            CastResource::TapForFlashback(_)
                                | CastResource::TapForAlternative(_)
                                | CastResource::Convoke { .. }
                                | CastResource::Improvise(_)
                        ) && resource.object() == act.source
                    })
            }) {
                return Err(EffectError::InvalidCastResource);
            }
            if cast.mana_abilities.iter().any(|act| {
                act.cost_objects.iter().any(|cost| {
                    prepared
                        .payment
                        .objects
                        .iter()
                        .any(|resource| resource.object() == *cost)
                })
            }) {
                return Err(EffectError::InvalidCastResource);
            }
            if let Some((consumed, damage_journal)) =
                next.activate_cast_mana(cast, actor, &mut append)?
            {
                let receipt = ManaPaymentRecord {
                    from_lots: Default::default(),
                    source: entry,
                    payer: actor,
                    cost: prepared.cost.clone(),
                    spend: Vec::new(),
                    restricted_mana: Vec::new(),
                };
                next.deferred_mana_cast = Some(DeferredManaCast {
                    prepared,
                    remaining: cast.mana_abilities[consumed..].to_vec(),
                    parent_entry: Some(cast.parent),
                    kind: cast.kind,
                    turn: turn.cloned(),
                    parent_cursor: None,
                    damage_journal,
                    pre_cast_snapshot: None,
                    library_moved_non_stack: false,
                    chooser_override: cast.chooser_override,
                });
                return Ok(CastTransition::new(next, receipt, append));
            }
        }
        next.finish_cast_payment(prepared, turn, append)
    }

    /// CR 601.2i / 702.153a: Register the Casualty delayed trigger after 601.2h cost payments
    /// complete, only if the spell still has printed or statically granted Casualty at 601.2i.
    pub(super) fn register_casualty_trigger_if_still_present(
        &mut self,
        entry: StackEntryId,
        actor: SeatId,
        completed: &crate::effects::occurrence_flow::RulesSnapshot,
    ) -> Result<(), EffectError> {
        let Some(stack_entry) = self.window.stack_entry_by_id(entry) else {
            return Ok(());
        };
        let Some(admitted_object) = self.window.spell_object(stack_entry) else {
            return Ok(());
        };
        let post_eval = &completed.view().evaluated;
        let still_has_casualty = self
            .copiable_program(admitted_object)
            .is_some_and(|p| p.casualty.is_some())
            || post_eval.get(admitted_object).is_some_and(|spell_view| {
                post_eval
                    .objects
                    .values()
                    .filter(|p| p.zone == ObjectZone::Battlefield)
                    .any(|p| {
                        p.controller.is_some_and(|p_ctrl| {
                            p.active_battlefield_rules().any(|ab| {
                                matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::CastPermission {
                                        permission:
                                            crate::characteristics::CastPermissionRule::GrantSpellAbility {
                                                any_player,
                                                matching,
                                                grant,
                                            },
                                        ..
                                    } if matches!(
                                        grant.as_ref(),
                                        crate::characteristics::GrantedSpellKeyword::Casualty(_)
                                    ) && (*any_player || p_ctrl == actor)
                                        && matching.matches_characteristics(spell_view, false, None)
                                )
                            })
                        })
                    })
                    || self.temporary_rules.iter().any(|active| {
                        matches!(
                            self.active_temporary_static(active, post_eval),
                            Some(
                                crate::characteristics::StaticContinuousAbility::CastPermission {
                                    permission:
                                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                                            any_player,
                                            matching,
                                            grant,
                                        },
                                    ..
                                }
                            ) if matches!(
                                grant.as_ref(),
                                crate::characteristics::GrantedSpellKeyword::Casualty(_)
                            ) && (*any_player || active.controller == actor)
                                && matching.matches_characteristics(spell_view, false, None)
                        )
                    })
            });
        if still_has_casualty
            && let Some(spell_appearance) = completed.view().appearance(admitted_object)
        {
            let ability = crate::program::TriggeredAbility::spell_copies(
                crate::program::TriggeredAbilityId(0),
                crate::program::CastCopyKeyword::Casualty,
            );
            self.triggers.delay_event_trigger(
                spell_appearance,
                actor,
                ability.condition,
                Vec::new(),
                ability.body,
                crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                true,
                None,
                None,
                None,
                Vec::new(),
            );
        }
        Ok(())
    }

    /// Find a static `ZoneCastExt` graveyard permission granting Sneak to `spell` for `actor`.
    fn granted_graveyard_sneak_cost(
        &self,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
        spell: &crate::characteristics::ObjectCharacteristics,
        actor: SeatId,
    ) -> Option<ManaCost> {
        for permanent in evaluated.objects.values() {
            if permanent.zone != ObjectZone::Battlefield {
                continue;
            }
            for ability in permanent
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
            {
                let active = permanent.abilities.continuous == Some(ability.id())
                    || permanent
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id());
                if !active {
                    continue;
                }
                if let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    ..
                } = ability
                    && (spec.any_player || permanent.controller == Some(actor))
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::Graveyard)
                    && matches!(spell.zone, ObjectZone::Graveyard(_))
                    && (spec.any_zone_owner || self.in_own_or_shared_graveyard(spell.zone, actor))
                    && self.zone_cast_gy_history_ok(spec, spell.object)
                    && let crate::characteristics::CastPermissionAltCost::Sneak(ref mana) =
                        spec.alt_cost
                    && self.zone_cast_max_mv_ok(
                        spec.max_mv.as_deref(),
                        Some(spell),
                        actor,
                        permanent.object,
                        evaluated,
                    )
                    && self.matches_object_filter(
                        *spec.filter,
                        spell,
                        actor,
                        Some(permanent.object),
                        &BTreeSet::new(),
                        evaluated,
                    )
                {
                    return Some(mana.clone());
                }
            }
        }
        None
    }

    fn zone_cast_ext_matches_zone(
        &self,
        spec: &crate::characteristics::ZoneCastPermissionSpec,
        source: &GameObject,
        actor: SeatId,
        grant_source: Option<ObjectId>,
    ) -> bool {
        match source.zone() {
            ObjectZone::Hand(owner) => {
                owner == actor
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::Hand)
            }
            ObjectZone::Graveyard(_) => {
                spec.zones
                    .contains(&crate::characteristics::CastPermissionZone::Graveyard)
                    && (spec.any_zone_owner
                        || self.in_own_or_shared_graveyard(source.zone(), actor))
                    && self.zone_cast_gy_history_ok(spec, source.id())
            }
            ObjectZone::Library(lib_owner) => {
                self.window.cards().library(lib_owner).first() == Some(&source.id())
                    && (spec.any_zone_owner || lib_owner == actor)
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::LibraryTop)
            }
            ObjectZone::Exile => {
                spec.zones
                    .contains(&crate::characteristics::CastPermissionZone::Exile)
                    && (!spec.linked_to_source
                        || grant_source
                            .is_some_and(|src| self.is_linked_exile_of(src, source.id())))
                    && (!spec.exiled_this_turn || source.id() >= self.turn_start_incarnation)
            }
            ObjectZone::OutsideTheGame(_) => {
                spec.supports_outside_the_game_modifiers()
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::OutsideTheGame)
            }
            _ => false,
        }
    }

    /// Find a matching `ZoneCastExt` alternative cost (`Free`, `PayLifeEqualToManaValue`, or `Mana`)
    /// for casting `spell` from its current zone (e.g. Bolas's Citadel, One with the Multiverse,
    /// Festival of Embers).
    pub(super) fn zone_cast_ext_alt_cost(
        &self,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
        spell: &crate::characteristics::ObjectCharacteristics,
        source: &GameObject,
        actor: SeatId,
        use_alternative: bool,
    ) -> Option<(
        Option<(ObjectId, crate::characteristics::StaticAbilityId)>,
        crate::characteristics::CastPermissionAltCost,
    )> {
        let from_hand = matches!(source.zone(), ObjectZone::Hand(_));
        if from_hand && !use_alternative {
            return None;
        }
        let check_spec =
            |perm_id: Option<ObjectId>,
             perm_ctrl: Option<SeatId>,
             ab_id: crate::characteristics::StaticAbilityId,
             spec: &crate::characteristics::ZoneCastPermissionSpec| {
                if spec.plot_from_zone
                    || spec.grant_plot_equal_to_mana_cost
                    || matches!(
                        spec.alt_cost,
                        crate::characteristics::CastPermissionAltCost::None
                            | crate::characteristics::CastPermissionAltCost::Sneak(_)
                    )
                {
                    return None;
                }
                if !spec.any_player && perm_ctrl != Some(actor) {
                    return None;
                }
                if spec.own_turn_only
                    && !(self.is_active_seat(actor) || self.window.is_active(actor))
                {
                    return None;
                }
                if spec.once_each_turn
                    && let Some(src) = perm_id
                    && self.source_cast_uses.contains(&(src, ab_id))
                {
                    return None;
                }
                if spec.once_each_turn && !use_alternative && !from_hand {
                    return None;
                }
                if !self.zone_cast_ext_matches_zone(spec, source, actor, perm_id) {
                    return None;
                }
                if !self.zone_cast_max_mv_ok(
                    spec.max_mv.as_deref(),
                    Some(spell),
                    actor,
                    perm_id.unwrap_or(ObjectId::SENTINEL),
                    evaluated,
                ) {
                    return None;
                }
                if !self.matches_object_filter(
                    *spec.filter,
                    spell,
                    actor,
                    perm_id,
                    &BTreeSet::new(),
                    evaluated,
                ) {
                    return None;
                }
                let once = spec
                    .once_each_turn
                    .then(|| (perm_id.unwrap_or(ObjectId::SENTINEL), ab_id));
                Some((once, spec.alt_cost.clone()))
            };

        for permanent in evaluated.objects.values() {
            if permanent.zone != ObjectZone::Battlefield {
                continue;
            }
            for ability in permanent
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&permanent.printed_text.additional_battlefield_abilities)
            {
                let active = permanent.abilities.continuous == Some(ability.id())
                    || permanent
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id());
                if !active {
                    continue;
                }
                if let crate::characteristics::StaticContinuousAbility::CastPermission {
                    id,
                    permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                } = ability
                    && let Some(found) =
                        check_spec(Some(permanent.object), permanent.controller, *id, spec)
                {
                    return Some(found);
                }
            }
        }
        for (seat, ability) in &evaluated.emblem_rules {
            if let crate::characteristics::StaticContinuousAbility::CastPermission {
                id,
                permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
            } = ability
                && let Some(found) = check_spec(None, Some(*seat), *id, spec)
            {
                return Some(found);
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::CastPermission {
                id,
                permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
            }) = self.active_temporary_static(active, evaluated)
                && let Some(found) =
                    check_spec(active.source_object, Some(active.controller), *id, spec)
            {
                return Some(found);
            }
        }
        None
    }

    /// CR 115.9: Enforce Flagbearer-style `MustTargetFilter` static rules when choosing targets.
    pub(super) fn enforce_must_target_rules(
        &self,
        actor: SeatId,
        chosen: &[TargetRef],
        target_contract: &BodyTarget,
        prot_source: &protection::ProtectionSource,
        current: &EvaluatedCharacteristics,
    ) -> Result<(), EffectError> {
        if chosen.is_empty() {
            return Ok(());
        }
        for targets in self.must_target_sets(actor, current) {
            if !chosen.iter().any(|t| targets.contains(t))
                && targets.iter().any(|&t| {
                    !self.protected_target_in_window(t, prot_source, current)
                        && self.legal_target_kind_in(target_contract, t, actor, current)
                })
            {
                return Err(EffectError::IllegalTarget);
            }
        }
        Ok(())
    }

    /// Each distinct rule requires one matching target across the announcement
    /// if possible. Intersect these sets with legal domains before projection.
    #[must_use]
    pub fn must_target_sets(
        &self,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
    ) -> BTreeSet<BTreeSet<TargetRef>> {
        let mut sets = BTreeSet::new();
        let empty = BTreeSet::new();
        for rule_perm in current.objects.values() {
            if rule_perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(rule_ctrl) = rule_perm.controller else {
                continue;
            };
            for ab in rule_perm.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::MustTargetFilter {
                    chooser,
                    filter,
                    ..
                } = ab
                else {
                    continue;
                };
                let chooser_matches = match chooser {
                    crate::program::PlayerRelation::Controller => actor == rule_ctrl,
                    crate::program::PlayerRelation::Opponent => self
                        .opponents_of(rule_ctrl)
                        .is_ok_and(|seats| seats.contains(&actor)),
                    crate::program::PlayerRelation::OtherPlayer => actor != rule_ctrl,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                if !chooser_matches {
                    continue;
                }
                let required_player_subtype = match filter.as_ref() {
                    crate::program::ObjectFilter::Clause(clause) => match clause.subtypes {
                        crate::program::SubtypeFilter::Has(id) => Some(id),
                        crate::program::SubtypeFilter::AnyOfList(list) => {
                            list.iter().find_map(|sub| match sub {
                                crate::program::SingleSubtype::Creature(id) => Some(*id),
                                _ => None,
                            })
                        }
                        _ => None,
                    },
                    _ => None,
                };
                let player_has_subtype =
                    |seat: SeatId,
                     req_sub: spellwake_contracts::creature_types::CreatureTypeId|
                     -> bool {
                        current.objects.values().any(|perm| {
                        perm.zone == ObjectZone::Battlefield
                            && perm.controller.is_some_and(|perm_ctrl| {
                                perm.active_battlefield_rules().any(|mod_ab| {
                                    matches!(
                                        mod_ab,
                                        crate::characteristics::StaticContinuousAbility::Modifier {
                                            rule: crate::characteristics::StaticModifierRule::PlayerIsSubtype {
                                                player,
                                                subtype,
                                            },
                                            ..
                                        } if *subtype == req_sub
                                            && match player {
                                                crate::program::PlayerRelation::Controller => seat == perm_ctrl,
                                                crate::program::PlayerRelation::Opponent => self
                                                    .opponents_of(perm_ctrl)
                                                    .is_ok_and(|seats| seats.contains(&seat)),
                                                crate::program::PlayerRelation::OtherPlayer => seat != perm_ctrl,
                                                crate::program::PlayerRelation::AnyParticipant => true,
                                            }
                                    )
                                })
                            })
                    })
                    };
                let mut targets = BTreeSet::new();
                for obj in current.objects.values() {
                    if obj.zone == ObjectZone::Battlefield
                        && self.matches_object_filter(
                            **filter,
                            obj,
                            rule_ctrl,
                            Some(rule_perm.object),
                            &empty,
                            current,
                        )
                    {
                        targets.insert(TargetRef::Object(obj.object));
                    }
                }
                if let Some(subtype) = required_player_subtype {
                    for &seat in self.window.participants() {
                        if player_has_subtype(seat, subtype) {
                            targets.insert(TargetRef::Player(seat));
                        }
                    }
                }
                if !targets.is_empty() {
                    sets.insert(targets);
                }
            }
        }
        sets
    }

    /// Resolve a `CastPermissionRule::CastAsThoughNamedCard` replacement program when `actor`
    /// casts a matching card from hand (e.g. The Colossal Dreadmaw, Form of the Mulldrifter).
    fn cast_as_though_named_program(
        &self,
        actor: SeatId,
        source: &GameObject,
    ) -> Result<Option<Program>, EffectError> {
        if source.zone() != ObjectZone::Hand(actor) {
            return Ok(None);
        }
        let evaluated = self.evaluated_characteristics()?;
        let Some(source_char) = evaluated.get(source.id()) else {
            return Ok(None);
        };
        let empty = BTreeSet::new();
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield && !perm.is_active_command_conspiracy() {
                continue;
            }
            let Some(ctrl) = perm.active_rule_controller() else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::CastAsThoughNamedCard {
                            player,
                            filter,
                            card_name,
                        },
                    ..
                } = ab
                else {
                    continue;
                };
                let player_ok = match player {
                    crate::program::PlayerRelation::Controller => actor == ctrl,
                    crate::program::PlayerRelation::Opponent => self
                        .opponents_of(ctrl)
                        .is_ok_and(|seats| seats.contains(&actor)),
                    crate::program::PlayerRelation::OtherPlayer => actor != ctrl,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                if player_ok
                    && self.matches_object_filter(
                        **filter,
                        source_char,
                        ctrl,
                        Some(perm.object),
                        &empty,
                        &evaluated,
                    )
                    && let Some(named_prog) = self.lookup_conjure_program(card_name)
                {
                    return Ok(Some(named_prog));
                }
            }
        }
        Ok(None)
    }

    pub(super) fn cast_timing_satisfied(
        &self,
        restriction: &crate::program::CastTimingRestriction,
        source: ObjectId,
        caster: SeatId,
        turn: Option<&TurnScheduler>,
    ) -> Result<bool, EffectError> {
        self.cast_timing_satisfied_with_x(restriction, source, caster, turn, None, false)
    }

    fn cast_timing_satisfied_with_x(
        &self,
        restriction: &crate::program::CastTimingRestriction,
        source: ObjectId,
        caster: SeatId,
        turn: Option<&TurnScheduler>,
        chosen_x: Option<&RulesInteger>,
        via_alternative: bool,
    ) -> Result<bool, EffectError> {
        use crate::program::CastTimingRestriction as R;
        use crate::turn::{Phase, Step};
        let step = turn.map(|s| s.position().step).or(self.current_step);
        let active = self.window.active_player();
        let caster_is_active = self.is_active_seat(caster);
        match restriction {
            R::Sorcery => Ok(caster_is_active
                && self.window.entries().is_empty()
                && matches!(step, Some(Step::PrecombatMain | Step::PostcombatMain))),
            R::DuringCombat => Ok(step.is_some_and(|s| s.phase() == Phase::Combat)),
            R::DuringCombatBeforeBlockers => Ok(matches!(
                step,
                Some(Step::BeginningCombat | Step::DeclareAttackers)
            )),
            R::BeforeAttackersDeclared => Ok(matches!(
                step,
                Some(
                    Step::Untap
                        | Step::Upkeep
                        | Step::Draw
                        | Step::PrecombatMain
                        | Step::BeginningCombat
                )
            )),
            R::BeforeCombatDamage => Ok(matches!(
                step,
                Some(
                    Step::Untap
                        | Step::Upkeep
                        | Step::Draw
                        | Step::PrecombatMain
                        | Step::BeginningCombat
                        | Step::DeclareAttackers
                        | Step::DeclareBlockers
                )
            )),
            R::DuringCombatAfterBlockers => Ok(matches!(
                step,
                Some(Step::DeclareBlockers | Step::CombatDamage | Step::EndCombat)
            )),
            R::DuringDeclareAttackers => Ok(step == Some(Step::DeclareAttackers)),
            R::DuringDeclareBlockers => Ok(step == Some(Step::DeclareBlockers)),
            R::DuringDeclareAttackersIfAttacked => Ok(step == Some(Step::DeclareAttackers)
                && self.combat.as_ref().is_some_and(|combat| {
                    combat
                        .attackers()
                        .any(|a| a.defender() == caster && a.defending_planeswalker().is_none())
                })),
            R::DuringCombatOnOpponentsTurn => {
                Ok(!caster_is_active && step.is_some_and(|s| s.phase() == Phase::Combat))
            }
            R::DuringYourTurn => Ok(caster_is_active),
            R::DuringOpponentsTurn => Ok(!caster_is_active),
            R::DuringStep(expected) => Ok(step == Some(*expected)),
            R::DuringOwnStep(expected) => Ok(caster_is_active && step == Some(*expected)),
            R::DuringOpponentsStep(expected) => Ok(!caster_is_active && step == Some(*expected)),
            R::XNonZero => Ok(chosen_x.is_some_and(RulesInteger::is_positive)),
            R::XAtMost(bound) => {
                let evaluated = self.evaluated_characteristics()?;
                let ctx = crate::characteristics::WorldEvalCtx {
                    active_player: active,
                    step,
                    participants: self.window.participants(),
                    life: Some(&self.life),
                    combat: self.combat.as_ref(),
                    cards: self.window.cards(),
                    programs: &self.programs,
                    state: &self.characteristics,
                    objects: &evaluated.objects,
                    source,
                    controller: caster,
                    name_rules: &self.name_rules,
                    trigger_subject: None,
                    related_player: None,
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                let max_val = crate::characteristics::eval_world_value_expr(&ctx, bound);
                Ok(chosen_x.is_none_or(|x| *x <= max_val))
            }
            R::XEqualsAnyOpponentValue(expr) => {
                let x = chosen_x.cloned().unwrap_or_else(|| RulesInteger::from(0));
                let evaluated = self.evaluated_characteristics()?;
                let opponents = self.opponents_of(caster).unwrap_or_default();
                let mut matched = false;
                for seat in opponents {
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: active,
                        step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &evaluated.objects,
                        source,
                        controller: seat,
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    if crate::characteristics::eval_world_value_expr(&ctx, expr) == x {
                        matched = true;
                        break;
                    }
                }
                Ok(matched)
            }
            R::BeforeCombat => Ok(matches!(
                step,
                Some(Step::Untap | Step::Upkeep | Step::Draw | Step::PrecombatMain)
            ) && self.characteristics.combat_phases_this_turn == 0),
            R::AfterCombat => Ok(matches!(
                step,
                Some(Step::PostcombatMain | Step::End | Step::Cleanup)
            ) || (self.characteristics.combat_phases_this_turn > 0
                && step.is_some_and(|s| s.phase() != Phase::Combat))),
            R::NotDuringControllersFirstNTurns(max_turn) => {
                if !caster_is_active {
                    Ok(true)
                } else {
                    let turns = self
                        .characteristics
                        .turns_started_by_seat
                        .get(&caster)
                        .copied()
                        .unwrap_or(1);
                    Ok(turns > u32::from(*max_turn))
                }
            }
            R::Condition(cond) => {
                let evaluated = self.evaluated_characteristics()?;
                let ctx = crate::characteristics::WorldEvalCtx {
                    active_player: active,
                    step,
                    participants: self.window.participants(),
                    life: Some(&self.life),
                    combat: self.combat.as_ref(),
                    cards: self.window.cards(),
                    programs: &self.programs,
                    state: &self.characteristics,
                    objects: &evaluated.objects,
                    source,
                    controller: caster,
                    name_rules: &self.name_rules,
                    trigger_subject: None,
                    related_player: None,
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                Ok(crate::characteristics::eval_world_condition(&ctx, cond))
            }
            R::SpendOnlyManaFromTrait(_) => Ok(true),
            R::WhenAlternativeCast(inner) => {
                if via_alternative {
                    self.cast_timing_satisfied_with_x(
                        inner,
                        source,
                        caster,
                        turn,
                        chosen_x,
                        via_alternative,
                    )
                } else {
                    Ok(true)
                }
            }
            R::All(items) => {
                for item in items {
                    if !self.cast_timing_satisfied_with_x(
                        item,
                        source,
                        caster,
                        turn,
                        chosen_x,
                        via_alternative,
                    )? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            R::Any(items) => {
                for item in items {
                    if self.cast_timing_satisfied_with_x(
                        item,
                        source,
                        caster,
                        turn,
                        chosen_x,
                        via_alternative,
                    )? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
        }
    }

    pub(crate) fn pay_life_instead_of_mana_symbols_for(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
    ) -> BTreeMap<crate::mana::ManaType, u16> {
        let mut out: BTreeMap<crate::mana::ManaType, u16> = BTreeMap::new();
        for perm in evaluated.objects.values() {
            if perm.zone == ObjectZone::Battlefield && perm.controller == Some(player) {
                for rule in perm.active_battlefield_rules() {
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::PayLifeInsteadOfManaSymbol {
                                mana,
                                life,
                            },
                        ..
                    } = rule
                    {
                        out.entry(*mana)
                            .and_modify(|existing| *existing = (*existing).min(*life))
                            .or_insert(*life);
                    }
                }
            }
        }
        out
    }

    fn optional_pay_life_color_discounts_for(
        &self,
        evaluated: &EvaluatedCharacteristics,
        current_spell: &crate::characteristics::ObjectCharacteristics,
        actor: SeatId,
        selected: &BTreeSet<ObjectId>,
        unpaid: &mut ManaCost,
    ) -> PayLifeColorDiscounts {
        let mut spell_as_cast = current_spell.clone();
        spell_as_cast.controller = Some(actor);
        let excluded = BTreeSet::new();
        let mut out: BTreeMap<crate::mana::ManaType, Vec<u16>> = BTreeMap::new();
        let mut zero_reduction: Vec<(ObjectId, u16)> = Vec::new();
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield || perm.controller != Some(actor) {
                continue;
            }
            for rule in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CostModifier {
                    id,
                    modifier:
                        crate::characteristics::SpellCostModifier::OptionalPayLifeColorDiscount {
                            filter,
                            life,
                            color,
                            only_reduce_color,
                        },
                } = rule
                {
                    if *life == 0 {
                        continue;
                    }
                    if let Some(cond) = perm.printed_text.static_conditions.get(id) {
                        let wctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &evaluated.objects,
                            source: perm.object,
                            controller: actor,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        if !crate::characteristics::eval_world_condition_expr(&wctx, cond) {
                            continue;
                        }
                    }
                    if self.matches_object_filter(
                        **filter,
                        &spell_as_cast,
                        actor,
                        Some(perm.object),
                        &excluded,
                        evaluated,
                    ) {
                        let symbol_color = match color {
                            crate::mana::ManaType::White => {
                                Some(crate::characteristics::Color::White)
                            }
                            crate::mana::ManaType::Blue => {
                                Some(crate::characteristics::Color::Blue)
                            }
                            crate::mana::ManaType::Black => {
                                Some(crate::characteristics::Color::Black)
                            }
                            crate::mana::ManaType::Red => Some(crate::characteristics::Color::Red),
                            crate::mana::ManaType::Green => {
                                Some(crate::characteristics::Color::Green)
                            }
                            crate::mana::ManaType::Colourless => None,
                        };
                        if only_reduce_color.is_some_and(|c| symbol_color != Some(c)) {
                            zero_reduction.push((perm.object, u16::from(*life)));
                        } else if selected.contains(&perm.object) {
                            if let Some(required) = unpaid.required.get_mut(color)
                                && required.is_positive()
                            {
                                *required = required.minus(&1.into());
                                if !required.is_positive() {
                                    unpaid.required.remove(color);
                                }
                            }
                            zero_reduction.push((perm.object, u16::from(*life)));
                        } else {
                            out.entry(*color).or_default().push(u16::from(*life));
                        }
                    }
                }
            }
        }
        for costs in out.values_mut() {
            costs.sort_unstable();
        }
        (out, zero_reduction)
    }

    fn next_spell_keyword_for_cast(
        &self,
        active: &ActiveTemporaryRule,
        evaluated: &EvaluatedCharacteristics,
        spell: &crate::characteristics::ObjectCharacteristics,
        actor: SeatId,
    ) -> Option<KeywordAbility> {
        let crate::program::TemporaryRuleKind::NextSpellModifier {
            filter,
            keyword: Some(keyword),
            ..
        } = &active.rule
        else {
            return None;
        };
        (!active.consumed
            && active.resolved_players.contains(&actor)
            && filter.is_none_or(|f| {
                self.matches_object_filter(
                    f,
                    spell,
                    active.controller,
                    active.source_object,
                    &BTreeSet::new(),
                    evaluated,
                )
            }))
        .then_some(*keyword)
    }
    fn next_spell_cast_keyword_for_cast(
        &self,
        active: &ActiveTemporaryRule,
        evaluated: &EvaluatedCharacteristics,
        spell: &crate::characteristics::ObjectCharacteristics,
        actor: SeatId,
    ) -> Option<crate::program::NextSpellCastKeyword> {
        let crate::program::TemporaryRuleKind::NextSpellModifier {
            filter,
            cast_keyword: Some(keyword),
            ..
        } = &active.rule
        else {
            return None;
        };
        (!active.consumed
            && active.resolved_players.contains(&actor)
            && filter.is_none_or(|f| {
                self.matches_object_filter(
                    f,
                    spell,
                    active.controller,
                    active.source_object,
                    &BTreeSet::new(),
                    evaluated,
                )
            }))
        .then_some(*keyword)
    }
    pub fn spell_has_granted_keyword(
        &self,
        evaluated: &EvaluatedCharacteristics,
        spell: &crate::characteristics::ObjectCharacteristics,
        actor: SeatId,
        keyword: KeywordAbility,
    ) -> bool {
        self.spell_has_granted_keyword_in(evaluated, spell, actor, keyword, None)
    }

    /// Returns `true` when `actor` may cast `card` at instant speed due to flash keywords,
    /// static flash permissions (e.g. Leyline of Anticipation, Vedalken Orrery), or active
    /// temporary flash rules (CR 601.3 / CR 702.62a).
    pub(super) fn card_has_cast_flash_permission(
        &self,
        current: &EvaluatedCharacteristics,
        card: &crate::characteristics::ObjectCharacteristics,
        actor: SeatId,
    ) -> bool {
        if card.has_type(CardType::Instant) || card.has_keyword(KeywordAbility::Flash) {
            return true;
        }
        let Some(physical) = self.window.cards().get(card.object) else {
            return false;
        };
        let aura_or_equipment = self
            .copiable_program(card.object)
            .and_then(Program::permanent)
            .is_some_and(|p| {
                (card.has_type(CardType::Enchantment)
                    && matches!(
                        p.attachment,
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    ))
                    || (card.has_type(CardType::Artifact)
                        && matches!(
                            p.attachment,
                            Some(crate::attachment::AttachmentKind::Equipment)
                        ))
            });
        if self.spell_has_granted_keyword_in(
            current,
            card,
            actor,
            KeywordAbility::Flash,
            Some(aura_or_equipment),
        ) || self.flash_through_cleanup.contains(&actor)
        {
            return true;
        }
        let temp_flash = self.temporary_rules.iter().any(|active| {
            !active.consumed
                && active.resolved_players.contains(&actor)
                && matches!(
                    &active.rule,
                    crate::program::TemporaryRuleKind::FilteredFlash { filter, .. }
                        if self.matches_object_filter(
                            *filter,
                            card,
                            active.controller,
                            None,
                            &BTreeSet::new(),
                            current,
                        )
                )
        });
        if temp_flash {
            return true;
        }
        let static_flash = current.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.active_battlefield_rules().any(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission: crate::characteristics::CastPermissionRule::Flash {
                                any_player,
                                matching,
                            },
                            ..
                        } if (*any_player || perm.controller == Some(actor))
                            && self.spell_filter_matches_cast(
                                *matching,
                                card,
                                physical,
                                actor,
                                aura_or_equipment,
                                perm.entry_creature_type,
                                perm.controller,
                            )
                    )
                })
        });
        if static_flash {
            return true;
        }
        self.temporary_rules.iter().any(|active| {
            let Some(ab) = self.active_temporary_static(active, current) else {
                return false;
            };
            matches!(
                ab,
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::Flash {
                        any_player,
                        matching,
                    },
                    ..
                } if (*any_player || active.controller == actor)
                    && self.spell_filter_matches_cast(
                        *matching,
                        card,
                        physical,
                        actor,
                        aura_or_equipment,
                        None,
                        Some(active.controller),
                    )
            )
        }) || card
            .printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(&card.printed_text.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    crate::characteristics::StaticContinuousAbility::Restriction {
                        rule: crate::characteristics::StaticRestriction::FlashSacrificeAtCleanup,
                        ..
                    }
                )
            })
    }

    fn spell_has_granted_keyword_in(
        &self,
        evaluated: &EvaluatedCharacteristics,
        spell: &crate::characteristics::ObjectCharacteristics,
        actor: SeatId,
        keyword: KeywordAbility,
        aura_or_equipment_override: Option<bool>,
    ) -> bool {
        let Some(physical) = self.window.cards().get(spell.object) else {
            return false;
        };
        let aura_or_equipment = aura_or_equipment_override.unwrap_or_else(|| {
            self.copiable_program(spell.object)
                .and_then(Program::permanent)
                .is_some_and(|p| {
                    (spell.has_type(CardType::Enchantment)
                        && matches!(
                            p.attachment,
                            Some(crate::attachment::AttachmentKind::Aura(_))
                        ))
                        || (spell.has_type(CardType::Artifact)
                            && matches!(
                                p.attachment,
                                Some(crate::attachment::AttachmentKind::Equipment)
                            ))
                })
        });
        let rule_grants =
            |ability: &crate::characteristics::StaticContinuousAbility,
             rule_controller: Option<SeatId>,
             entry_type: Option<spellwake_contracts::creature_types::CreatureTypeId>| {
                matches!(
                    ability,
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission: crate::characteristics::CastPermissionRule::GrantSpellKeyword {
                            any_player,
                            matching,
                            keyword: granted,
                        },
                        ..
                    } if (*any_player || rule_controller == Some(actor))
                        && *granted == keyword
                        && self.spell_filter_matches_cast(
                            *matching,
                            spell,
                            physical,
                            actor,
                            aura_or_equipment,
                            entry_type,
                            rule_controller,
                        )
                )
            };
        let active_plane_ids: Vec<ObjectId> = self
            .planechase
            .as_ref()
            .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
            .unwrap_or_default();
        if evaluated.objects.values().any(|permanent| {
            let is_active_plane = permanent.zone == ObjectZone::Command
                && active_plane_ids.contains(&permanent.object);
            let rule_controller = if is_active_plane {
                Some(
                    permanent
                        .controller
                        .unwrap_or_else(|| self.window.active_player()),
                )
            } else {
                permanent.controller
            };
            if is_active_plane {
                permanent.has_active_plane_rule(|ability| {
                    rule_grants(ability, rule_controller, permanent.entry_creature_type)
                })
            } else {
                permanent.zone == ObjectZone::Battlefield
                    && permanent.has_battlefield_rule(|ability| {
                        rule_grants(ability, rule_controller, permanent.entry_creature_type)
                    })
            }
        }) {
            return true;
        }
        if evaluated
            .emblem_rules
            .iter()
            .any(|(seat, ability)| rule_grants(ability, Some(*seat), None))
        {
            return true;
        }
        self.temporary_rules.iter().any(|active| {
            self.next_spell_keyword_for_cast(active, evaluated, spell, actor) == Some(keyword)
                || self
                    .active_temporary_static(active, evaluated)
                    .is_some_and(|ability| rule_grants(ability, Some(active.controller), None))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn prohibit_casting_matches(
        &self,
        filter: crate::program::SpellFilter,
        spell: &crate::characteristics::ObjectCharacteristics,
        cast_program: Option<&Program>,
        physical: &GameObject,
        actor: SeatId,
        aura_or_equipment: bool,
        source_object: Option<ObjectId>,
        source_entry_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
        rule_controller: SeatId,
    ) -> bool {
        let zone_ok = match filter.cast_zone {
            crate::program::SpellCastZoneFilter::Any => true,
            crate::program::SpellCastZoneFilter::OwnLibrary => {
                physical.zone() == ObjectZone::Library(actor)
            }
            crate::program::SpellCastZoneFilter::Graveyard => {
                matches!(physical.zone(), ObjectZone::Graveyard(_))
            }
            crate::program::SpellCastZoneFilter::Exile => physical.zone() == ObjectZone::Exile,
            crate::program::SpellCastZoneFilter::Hand => {
                matches!(physical.zone(), ObjectZone::Hand(_))
            }
            crate::program::SpellCastZoneFilter::NotOwnersHand => {
                physical.zone() != ObjectZone::Hand(physical.owner())
            }
            crate::program::SpellCastZoneFilter::ZoneMask(mask) => {
                use crate::program::SpellCastZoneFilter as Z;
                match physical.zone() {
                    ObjectZone::Hand(_) => (mask & Z::ZONE_HAND) != 0,
                    ObjectZone::Graveyard(_) => (mask & Z::ZONE_GRAVEYARD) != 0,
                    ObjectZone::Exile => (mask & Z::ZONE_EXILE) != 0,
                    ObjectZone::Library(_) => (mask & Z::ZONE_LIBRARY) != 0,
                    ObjectZone::Command => (mask & Z::ZONE_COMMAND) != 0,
                    _ => false,
                }
            }
            crate::program::SpellCastZoneFilter::LinkedExile => {
                physical.zone() == ObjectZone::Exile
                    && source_object.is_some_and(|src| {
                        self.characteristics
                            .linked_exiles
                            .get(&src)
                            .is_some_and(|v| v.contains(&physical.id()))
                            || self
                                .characteristics
                                .imprinted_cards
                                .get(&src)
                                .is_some_and(|v| v.contains(&physical.id()))
                            || self
                                .characteristics
                                .ability_donors_in_exile
                                .get(&src)
                                .is_some_and(|v| v.contains(&physical.id()))
                    })
            }
        };
        if !zone_ok {
            return false;
        }
        if filter.special == crate::program::SpellSpecialFilter::SharesColorWithMostRecentSpell
            && !self
                .characteristics
                .most_recent_spell_colors
                .iter()
                .any(|c| spell.current_colors.contains(c))
        {
            return false;
        }
        let is_commander = spell.commander_owner.is_some()
            || self
                .window
                .cards()
                .get(spell.object)
                .and_then(GameObject::card_id)
                .is_some_and(|card| self.commanders.contains_key(&card));
        let clause_ok = |c: crate::program::ObjectClause| -> bool {
            let single = crate::program::SpellFilter {
                object: crate::program::ObjectFilter::Clause(c),
                ..filter
            };
            if !single.matches_characteristics(spell, aura_or_equipment, source_entry_type) {
                return false;
            }
            if !c.required_supertypes.matches_all(&spell.current_supertypes)
                || !c
                    .forbidden_supertypes
                    .matches_none(&spell.current_supertypes)
            {
                return false;
            }
            let mv_ok = match c.mana_value {
                crate::program::ManaValueFilter::Any => true,
                crate::program::ManaValueFilter::AtMost(max) => {
                    spell.defined.mana_value <= i64::from(max).into()
                }
                crate::program::ManaValueFilter::AtLeast(min) => {
                    spell.defined.mana_value >= i64::from(min).into()
                }
                crate::program::ManaValueFilter::Equal(exact) => {
                    spell.defined.mana_value == i64::from(exact).into()
                }
                crate::program::ManaValueFilter::Even => {
                    let v = &spell.defined.mana_value;
                    v.nonnegative_half_rounded_up() == v.nonnegative_half_rounded_down()
                }
                crate::program::ManaValueFilter::Odd => {
                    let v = &spell.defined.mana_value;
                    v.nonnegative_half_rounded_up() != v.nonnegative_half_rounded_down()
                }
                crate::program::ManaValueFilter::ExactGenericOnly { min, max } => {
                    cast_program.is_some_and(|p| p.has_exact_generic_mana_cost_in(min, max))
                }
                crate::program::ManaValueFilter::CompareAnchor { op, anchor } => {
                    let mv = &spell.defined.mana_value;
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: self.current_step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &evaluated.objects,
                        source: source_object.unwrap_or(ObjectId::SENTINEL),
                        controller: rule_controller,
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    let mut prospective_spell = spell.clone();
                    if prospective_spell.controller.is_none() {
                        prospective_spell.controller = Some(actor);
                    }
                    crate::characteristics::eval_dynamic_stat_anchor(
                        &ctx,
                        &prospective_spell,
                        anchor,
                    )
                    .is_some_and(|bound| op.evaluate(mv, &bound))
                }
                _ => true,
            };
            if !mv_ok {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::MANA_VALUE_EQUALS_CHOSEN_NUMBER)
            {
                let Some(chosen) =
                    source_object.and_then(|src| self.characteristics.entry_chosen_number(src))
                else {
                    return false;
                };
                if spell.defined.mana_value != RulesInteger::from(i64::from(chosen)) {
                    return false;
                }
            }
            if let Some(bound) = c.dynamic_stat_bound {
                let lhs = match bound.stat {
                    crate::program::FilterStatKind::ManaValue => {
                        Some(spell.defined.mana_value.clone())
                    }
                    crate::program::FilterStatKind::Power => spell
                        .power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.power.clone()),
                    crate::program::FilterStatKind::Toughness => spell
                        .power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.toughness.clone()),
                    _ => None,
                };
                if matches!(
                    bound.value,
                    crate::program::DynamicBoundValue::EntryChosenNumber(None)
                ) {
                    let Some(chosen) =
                        source_object.and_then(|src| self.characteristics.entry_chosen_number(src))
                    else {
                        return false;
                    };
                    let expected_rhs = RulesInteger::from(i64::from(chosen));
                    if !lhs.is_some_and(|val| bound.op.evaluate(&val, &expected_rhs)) {
                        return false;
                    }
                }
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::COMMANDER_ONLY)
                && !is_commander
            {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::NOT_COMMANDER)
                && is_commander
            {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR)
                && !source_object.is_some_and(|src| {
                    let mask = self.characteristics.entry_chosen_color_mask(src);
                    if !mask.is_empty() {
                        spell
                            .current_colors
                            .iter()
                            .any(|color| mask.contains(*color))
                    } else {
                        self.entry_color_choices
                            .get(&src)
                            .copied()
                            .and_then(|mana| match mana {
                                ManaType::White => Some(crate::characteristics::Color::White),
                                ManaType::Blue => Some(crate::characteristics::Color::Blue),
                                ManaType::Black => Some(crate::characteristics::Color::Black),
                                ManaType::Red => Some(crate::characteristics::Color::Red),
                                ManaType::Green => Some(crate::characteristics::Color::Green),
                                ManaType::Colourless => None,
                            })
                            .is_some_and(|color| spell.current_colors.contains(&color))
                    }
                })
            {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME)
                && !self.object_matches_chosen_name(&spell.current_names, source_object)
            {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_CARD_TYPE)
                && !self
                    .resolution_cursor()
                    .and_then(|cursor| cursor.results.chosen_card_type)
                    .or_else(|| source_object.and_then(|src| self.entry_chosen_card_type(src)))
                    .is_some_and(|kind| spell.has_type(kind))
            {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::SAME_NAME_AS_LINKED_EXILE)
                && !source_object.is_some_and(|src| {
                    [
                        self.characteristics.linked_exiles.get(&src),
                        self.characteristics.imprinted_cards.get(&src),
                        self.characteristics.ability_donors_in_exile.get(&src),
                    ]
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|&eid| evaluated.get(eid))
                    .any(|ex| {
                        ex.zone == ObjectZone::Exile
                            && self
                                .name_rules
                                .shares_name(&spell.current_names, &ex.current_names)
                    })
                })
            {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::SAME_NAME_AS_OWN_GRAVEYARD_CARD)
                && !evaluated.objects.values().any(|other| {
                    other.zone == ObjectZone::Graveyard(rule_controller)
                        && self
                            .name_rules
                            .shares_name(&spell.current_names, &other.current_names)
                })
            {
                return false;
            }
            if c.flags.contains(
                crate::program::ObjectFilterFlags::SAME_NAME_AS_OBJECT_CONTROLLER_GRAVEYARD_CARD,
            ) && !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Graveyard(actor)
                    && self
                        .name_rules
                        .shares_name(&spell.current_names, &other.current_names)
            }) {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::SAME_NAME_AS_ANY_NONTOKEN_PERMANENT)
                && !evaluated.objects.values().any(|other| {
                    other.zone == ObjectZone::Battlefield
                        && !other.is_token
                        && self
                            .name_rules
                            .shares_name(&spell.current_names, &other.current_names)
                })
            {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_PERMANENT)
                && !evaluated.objects.values().any(|other| {
                    other.zone == ObjectZone::Battlefield
                        && other.controller == Some(rule_controller)
                        && self
                            .name_rules
                            .shares_name(&spell.current_names, &other.current_names)
                })
            {
                return false;
            }
            if c.flags.contains(
                crate::program::ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_LEGENDARY_PERMANENT,
            ) && !evaluated.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(rule_controller)
                    && other
                        .current_supertypes
                        .contains(&crate::program::Supertype::Legendary)
                    && self
                        .name_rules
                        .shares_name(&spell.current_names, &other.current_names)
            }) {
                return false;
            }
            if let Some(rel_pred) = c.relation_predicate {
                use crate::program::RelationReference;
                let mut refs: Vec<&crate::characteristics::ObjectCharacteristics> = Vec::new();
                match rel_pred.reference {
                    RelationReference::ControllerTopLibraryCard => {
                        let lib = self.window.cards().library(rule_controller);
                        let top_id = match lib.first().copied() {
                            Some(id) if id == spell.object => lib.get(1).copied(),
                            other => other,
                        };
                        if let Some(top_id) = top_id
                            && let Some(o) = evaluated.get(top_id)
                        {
                            refs.push(o);
                        }
                    }
                    RelationReference::AnyTopLibraryCard => {
                        for &seat in self.window.participants() {
                            if !self.seats_within_range_of_influence(rule_controller, seat) {
                                continue;
                            }
                            let lib = self.window.cards().library(seat);
                            let top_id = match lib.first().copied() {
                                Some(id) if id == spell.object => lib.get(1).copied(),
                                other => other,
                            };
                            if let Some(top_id) = top_id
                                && let Some(o) = evaluated.get(top_id)
                            {
                                refs.push(o);
                            }
                        }
                    }
                    RelationReference::Source => {
                        if let Some(src) = source_object
                            && let Some(o) = evaluated.get(src)
                        {
                            refs.push(o);
                        }
                    }
                    RelationReference::ExiledWithSource => {
                        if let Some(src) = source_object {
                            for list in [
                                self.characteristics.imprinted_cards.get(&src),
                                self.characteristics.ability_donors_in_exile.get(&src),
                                self.characteristics.linked_exiles.get(&src),
                            ]
                            .into_iter()
                            .flatten()
                            {
                                for &eid in list {
                                    if let Some(o) = evaluated.get(eid)
                                        && o.zone == ObjectZone::Exile
                                    {
                                        refs.push(o);
                                    }
                                }
                            }
                        }
                    }
                    RelationReference::BattlefieldMatching {
                        card_type,
                        controller: ref_ctrl,
                        exclude_self,
                    } => {
                        for (oid, o) in &evaluated.objects {
                            if o.zone != ObjectZone::Battlefield
                                || (exclude_self && *oid == spell.object)
                            {
                                continue;
                            }
                            if !self.characteristics.object_within_roi(
                                self.window.participants(),
                                rule_controller,
                                o.object,
                                o.controller,
                                o.owner,
                            ) {
                                continue;
                            }
                            if let Some(ct) = card_type
                                && !o.current_types.contains(&ct)
                            {
                                continue;
                            }
                            let ctrl_ok = match ref_ctrl {
                                crate::program::ControllerFilter::Any => true,
                                crate::program::ControllerFilter::You => {
                                    o.controller == Some(rule_controller)
                                }
                                crate::program::ControllerFilter::Opponent => {
                                    o.controller.is_some_and(|c| {
                                        c != rule_controller
                                            && !crate::variants::are_teammates(
                                                &self.seat_teams,
                                                rule_controller,
                                                c,
                                            )
                                    })
                                }
                                _ => false,
                            };
                            if ctrl_ok {
                                refs.push(o);
                            }
                        }
                    }
                    RelationReference::GraveyardMatching {
                        card_type,
                        owner: ref_owner,
                    } => {
                        for o in evaluated.objects.values() {
                            let ObjectZone::Graveyard(gy_owner) = o.zone else {
                                continue;
                            };
                            if !self.characteristics.object_within_roi(
                                self.window.participants(),
                                rule_controller,
                                o.object,
                                o.controller,
                                o.owner,
                            ) {
                                continue;
                            }
                            if let Some(ct) = card_type
                                && !o.current_types.contains(&ct)
                            {
                                continue;
                            }
                            let owner_ok = match ref_owner {
                                crate::program::ControllerFilter::Any => true,
                                crate::program::ControllerFilter::You => {
                                    gy_owner == rule_controller
                                }
                                crate::program::ControllerFilter::Opponent => {
                                    self.characteristics.is_opponent_of(
                                        self.window.participants(),
                                        rule_controller,
                                        gy_owner,
                                    )
                                }
                                _ => false,
                            };
                            if owner_ok {
                                refs.push(o);
                            }
                        }
                    }
                    _ => {}
                }
                if !crate::characteristics::world_eval::eval_relation_predicate(
                    spell,
                    &refs,
                    rel_pred,
                    &self.name_rules,
                    rule_controller,
                    self.combat.as_ref(),
                    Some(&self.characteristics),
                ) {
                    return false;
                }
            }
            true
        };
        filter.object.any_clause(|&c| clause_ok(c))
    }

    pub(super) fn spell_filter_matches_chosen_name(
        &self,
        filter: crate::program::SpellFilter,
        spell: &crate::characteristics::ObjectCharacteristics,
        source_object: Option<ObjectId>,
    ) -> bool {
        filter.object.any_clause(|&c| {
            let needs_chosen_name = c
                .flags
                .contains(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME)
                || c.source_relation == crate::program::SourceRelation::MatchesNamedAgendaSlot;
            let single = crate::program::SpellFilter {
                object: crate::program::ObjectFilter::Clause(c),
                ..filter
            };
            single.matches_characteristics(spell, false, None)
                && (!needs_chosen_name
                    || self.object_matches_chosen_name(&spell.current_names, source_object))
        }) || !filter.object.any_clause(|&c| {
            c.flags
                .contains(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME)
                || c.source_relation == crate::program::SourceRelation::MatchesNamedAgendaSlot
        })
    }

    pub(super) fn zone_cast_max_mv_ok(
        &self,
        max_mv: Option<&crate::program::ValueExpr>,
        spell_view: Option<&crate::characteristics::ObjectCharacteristics>,
        actor: SeatId,
        source: ObjectId,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        let Some(bound) = max_mv else {
            return true;
        };
        let Some(sv) = spell_view else {
            return false;
        };
        let ctx = crate::characteristics::WorldEvalCtx {
            active_player: self.window.active_player(),
            step: self.current_step,
            participants: self.window.participants(),
            life: Some(&self.life),
            combat: self.combat.as_ref(),
            cards: self.window.cards(),
            programs: &self.programs,
            state: &self.characteristics,
            objects: &current.objects,
            source,
            controller: actor,
            name_rules: &self.name_rules,
            trigger_subject: None,
            related_player: None,
            defending_player: None,
            mana: Some(&self.mana),
        };
        let max_val = crate::characteristics::eval_world_value_expr(&ctx, bound);
        sv.defined.mana_value <= max_val
    }

    #[allow(clippy::too_many_arguments)]
    fn spell_filter_matches_cast(
        &self,
        filter: crate::program::SpellFilter,
        spell: &crate::characteristics::ObjectCharacteristics,
        physical: &GameObject,
        actor: SeatId,
        aura_or_equipment: bool,
        source_entry_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
        rule_controller: Option<SeatId>,
    ) -> bool {
        self.spell_filter_matches_cast_with_source(
            filter,
            spell,
            physical,
            actor,
            aura_or_equipment,
            source_entry_type,
            None,
            None,
            rule_controller,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spell_filter_matches_cast_with_source(
        &self,
        filter: crate::program::SpellFilter,
        spell: &crate::characteristics::ObjectCharacteristics,
        physical: &GameObject,
        actor: SeatId,
        aura_or_equipment: bool,
        source_entry_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
        rule_source: Option<ObjectId>,
        current: Option<&EvaluatedCharacteristics>,
        rule_controller: Option<SeatId>,
    ) -> bool {
        let zone_ok = match filter.cast_zone {
            crate::program::SpellCastZoneFilter::Any => true,
            crate::program::SpellCastZoneFilter::OwnLibrary => {
                physical.zone() == ObjectZone::Library(actor)
            }
            crate::program::SpellCastZoneFilter::Graveyard => {
                matches!(physical.zone(), ObjectZone::Graveyard(_))
            }
            crate::program::SpellCastZoneFilter::Exile => physical.zone() == ObjectZone::Exile,
            crate::program::SpellCastZoneFilter::Hand => {
                matches!(physical.zone(), ObjectZone::Hand(_))
            }
            crate::program::SpellCastZoneFilter::NotOwnersHand => {
                physical.zone() != ObjectZone::Hand(physical.owner())
            }
            crate::program::SpellCastZoneFilter::ZoneMask(mask) => {
                use crate::program::SpellCastZoneFilter as Z;
                match physical.zone() {
                    ObjectZone::Hand(_) => (mask & Z::ZONE_HAND) != 0,
                    ObjectZone::Graveyard(_) => (mask & Z::ZONE_GRAVEYARD) != 0,
                    ObjectZone::Exile => (mask & Z::ZONE_EXILE) != 0,
                    ObjectZone::Library(_) => (mask & Z::ZONE_LIBRARY) != 0,
                    ObjectZone::Command => (mask & Z::ZONE_COMMAND) != 0,
                    _ => false,
                }
            }
            crate::program::SpellCastZoneFilter::LinkedExile => false,
        };
        if !zone_ok {
            return false;
        }
        if filter.special == crate::program::SpellSpecialFilter::AboveExperience
            && !self
                .copiable_program(spell.object)
                .is_some_and(|p| p.mana_value() > self.experience_counters(actor))
        {
            return false;
        }
        if filter.special == crate::program::SpellSpecialFilter::SharesColorWithMostRecentSpell
            && !self
                .characteristics
                .most_recent_spell_colors
                .iter()
                .any(|c| spell.current_colors.contains(c))
        {
            return false;
        }
        let participants = self.window.participants();
        let ref_controller = rule_controller.unwrap_or(actor);
        let extra_clause_ok = |c: crate::program::ObjectClause| -> bool {
            let ctrl_ok = match c.controller {
                crate::program::ControllerFilter::Any => true,
                crate::program::ControllerFilter::You => actor == ref_controller,
                crate::program::ControllerFilter::Opponent => rule_controller
                    .is_some_and(|rc| self.characteristics.is_opponent_of(participants, rc, actor)),
                crate::program::ControllerFilter::NotYou => {
                    rule_controller.is_some_and(|rc| actor != rc)
                }
                crate::program::ControllerFilter::Player(seat) => actor == seat,
                crate::program::ControllerFilter::OpponentOf(Some(seat)) => self
                    .characteristics
                    .is_opponent_of(participants, seat, actor),
                crate::program::ControllerFilter::ActivePlayer => {
                    actor == self.window.active_player()
                }
                crate::program::ControllerFilter::OwnerYou => physical.owner() == ref_controller,
                crate::program::ControllerFilter::OwnerOpponent => self
                    .characteristics
                    .is_opponent_of(participants, ref_controller, physical.owner()),
                crate::program::ControllerFilter::YourTeam => crate::variants::are_teammates(
                    &self.characteristics.seat_teams,
                    ref_controller,
                    actor,
                ),
                crate::program::ControllerFilter::ChallengeDeck => {
                    self.characteristics.challenge_deck_seat == Some(actor)
                }
                crate::program::ControllerFilter::ChallengeHeroes => self
                    .characteristics
                    .challenge_deck_seat
                    .is_some_and(|cd| actor != cd),
                crate::program::ControllerFilter::DefendingPlayer
                | crate::program::ControllerFilter::RelatedPlayer
                | crate::program::ControllerFilter::TargetPlayer
                | crate::program::ControllerFilter::TargetOpponent
                | crate::program::ControllerFilter::FirstTargetController
                | crate::program::ControllerFilter::EnchantedPlayer
                | crate::program::ControllerFilter::OpponentOf(None)
                | crate::program::ControllerFilter::OtherOpponent
                | crate::program::ControllerFilter::PlayerToLeft
                | crate::program::ControllerFilter::PlayerToRight
                | crate::program::ControllerFilter::PlayerToLeftOfLoopPlayer
                | crate::program::ControllerFilter::PlayerToRightOfLoopPlayer
                | crate::program::ControllerFilter::NextPlayerInDirection(_)
                | crate::program::ControllerFilter::TargetPlayersTeam => false,
            };
            if !ctrl_ok {
                return false;
            }
            let owner_ok = match c.owner {
                crate::program::ControllerFilter::Any => true,
                crate::program::ControllerFilter::You
                | crate::program::ControllerFilter::OwnerYou => physical.owner() == ref_controller,
                crate::program::ControllerFilter::NotYou => physical.owner() != ref_controller,
                crate::program::ControllerFilter::Opponent
                | crate::program::ControllerFilter::OwnerOpponent => self
                    .characteristics
                    .is_opponent_of(participants, ref_controller, physical.owner()),
                crate::program::ControllerFilter::OpponentOf(Some(seat)) => self
                    .characteristics
                    .is_opponent_of(participants, seat, physical.owner()),
                crate::program::ControllerFilter::Player(seat) => physical.owner() == seat,
                crate::program::ControllerFilter::ActivePlayer => {
                    physical.owner() == self.window.active_player()
                }
                crate::program::ControllerFilter::YourTeam => crate::variants::are_teammates(
                    &self.characteristics.seat_teams,
                    ref_controller,
                    physical.owner(),
                ),
                crate::program::ControllerFilter::ChallengeDeck => {
                    self.characteristics.challenge_deck_seat == Some(physical.owner())
                }
                crate::program::ControllerFilter::ChallengeHeroes => self
                    .characteristics
                    .challenge_deck_seat
                    .is_some_and(|cd| physical.owner() != cd),
                crate::program::ControllerFilter::DefendingPlayer
                | crate::program::ControllerFilter::RelatedPlayer
                | crate::program::ControllerFilter::TargetPlayer
                | crate::program::ControllerFilter::TargetOpponent
                | crate::program::ControllerFilter::FirstTargetController
                | crate::program::ControllerFilter::EnchantedPlayer
                | crate::program::ControllerFilter::OpponentOf(None)
                | crate::program::ControllerFilter::OtherOpponent
                | crate::program::ControllerFilter::PlayerToLeft
                | crate::program::ControllerFilter::PlayerToRight
                | crate::program::ControllerFilter::PlayerToLeftOfLoopPlayer
                | crate::program::ControllerFilter::PlayerToRightOfLoopPlayer
                | crate::program::ControllerFilter::NextPlayerInDirection(_)
                | crate::program::ControllerFilter::TargetPlayersTeam => false,
            };
            if !owner_ok {
                return false;
            }
            if !c.required_supertypes.matches_all(&spell.current_supertypes)
                || !c
                    .forbidden_supertypes
                    .matches_none(&spell.current_supertypes)
            {
                return false;
            }
            let mv_ok = match c.mana_value {
                crate::program::ManaValueFilter::Any => true,
                crate::program::ManaValueFilter::AtMost(max) => self
                    .copiable_program(spell.object)
                    .is_some_and(|p| p.mana_value() <= i64::from(max).into()),
                crate::program::ManaValueFilter::AtLeast(min) => self
                    .copiable_program(spell.object)
                    .is_some_and(|p| p.mana_value() >= i64::from(min).into()),
                crate::program::ManaValueFilter::Equal(exact) => self
                    .copiable_program(spell.object)
                    .is_some_and(|p| p.mana_value() == i64::from(exact).into()),
                crate::program::ManaValueFilter::Even => {
                    self.copiable_program(spell.object).is_some_and(|p| {
                        let v = p.mana_value();
                        v.nonnegative_half_rounded_up() == v.nonnegative_half_rounded_down()
                    })
                }
                crate::program::ManaValueFilter::Odd => {
                    self.copiable_program(spell.object).is_some_and(|p| {
                        let v = p.mana_value();
                        v.nonnegative_half_rounded_up() != v.nonnegative_half_rounded_down()
                    })
                }
                crate::program::ManaValueFilter::ExactGenericOnly { min, max } => self
                    .copiable_program(spell.object)
                    .is_some_and(|p| p.has_exact_generic_mana_cost_in(min, max)),
                crate::program::ManaValueFilter::CompareAnchor { op, anchor } => {
                    let Some(mv) = self.copiable_program(spell.object).map(|p| p.mana_value())
                    else {
                        return false;
                    };
                    let evaluated_owned;
                    let objects = if let Some(ev) = current {
                        &ev.objects
                    } else if let Ok(ev) = self.evaluated_characteristics() {
                        evaluated_owned = ev;
                        &evaluated_owned.objects
                    } else {
                        return false;
                    };
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: self.current_step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects,
                        source: rule_source.unwrap_or(ObjectId::SENTINEL),
                        controller: rule_source
                            .and_then(|s| objects.get(&s))
                            .and_then(|o| o.controller)
                            .unwrap_or(actor),
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    let mut prospective_spell = spell.clone();
                    if prospective_spell.controller.is_none() {
                        prospective_spell.controller = Some(actor);
                    }
                    crate::characteristics::eval_dynamic_stat_anchor(
                        &ctx,
                        &prospective_spell,
                        anchor,
                    )
                    .is_some_and(|bound| op.evaluate(&mv, &bound))
                }
                _ => true,
            };
            if !mv_ok {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::MANA_VALUE_EQUALS_CHOSEN_NUMBER)
            {
                let Some(chosen) =
                    rule_source.and_then(|src| self.characteristics.entry_chosen_number(src))
                else {
                    return false;
                };
                if spell.defined.mana_value != RulesInteger::from(i64::from(chosen)) {
                    return false;
                }
            }
            if let Some(bound) = c.dynamic_stat_bound
                && matches!(
                    bound.value,
                    crate::program::DynamicBoundValue::EntryChosenNumber(None)
                )
            {
                let Some(chosen) =
                    rule_source.and_then(|src| self.characteristics.entry_chosen_number(src))
                else {
                    return false;
                };
                let lhs = match bound.stat {
                    crate::program::FilterStatKind::ManaValue => {
                        Some(spell.defined.mana_value.clone())
                    }
                    crate::program::FilterStatKind::Power => spell
                        .power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.power.clone()),
                    crate::program::FilterStatKind::Toughness => spell
                        .power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.toughness.clone()),
                    _ => None,
                };
                if !lhs.is_some_and(|val| {
                    bound
                        .op
                        .evaluate(&val, &RulesInteger::from(i64::from(chosen)))
                }) {
                    return false;
                }
            }
            true
        };
        let clause_ok = |c: crate::program::ObjectClause| -> bool {
            let single = crate::program::SpellFilter {
                object: crate::program::ObjectFilter::Clause(c),
                ..filter
            };
            single.matches_characteristics(spell, aura_or_equipment, source_entry_type)
                && extra_clause_ok(c)
        };
        let object_ok = filter.object.any_clause(|&c| clause_ok(c));
        if !object_ok {
            return false;
        }
        if let Some(ordinal) = filter.ordinal_this_turn
            && self
                .prior_matching_spells_cast_this_turn(actor, filter)
                .saturating_add(1)
                != ordinal.get()
        {
            return false;
        }
        true
    }

    fn prior_matching_spells_cast_this_turn(
        &self,
        actor: SeatId,
        filter: crate::program::SpellFilter,
    ) -> u32 {
        let total = u32::from(
            self.characteristics
                .spells_cast_this_turn
                .get(&actor)
                .copied()
                .unwrap_or(0),
        );
        if total == 0 {
            return 0;
        }
        if let Some(records) = self.characteristics.cast_spells_this_turn.get(&actor)
            && !records.is_empty()
        {
            let count = records
                .iter()
                .filter(|rec| Self::cast_turn_record_matches(filter, rec))
                .count();
            return u32::try_from(count).unwrap_or(u32::MAX);
        }
        let stripped = crate::program::SpellFilter {
            ordinal_this_turn: None,
            ..filter
        };
        if stripped == crate::program::SpellFilter::any() {
            return total;
        }
        if stripped == crate::program::SpellFilter::noncreature() {
            return u32::from(
                self.characteristics
                    .noncreature_spells_cast_this_turn
                    .get(&actor)
                    .copied()
                    .unwrap_or(0),
            );
        }
        if stripped == crate::program::SpellFilter::any().from_hand() {
            return u32::from(
                self.characteristics
                    .spells_cast_from_hand_this_turn
                    .get(&actor)
                    .copied()
                    .unwrap_or(0),
            );
        }
        if stripped.cast_zone == crate::program::SpellCastZoneFilter::Any
            && stripped.special == crate::program::SpellSpecialFilter::None
            && let crate::program::ObjectFilter::Clause(c) = stripped.object
            && !c.any_types.is_empty()
            && c.required_types.is_empty()
            && c.forbidden_types.is_empty()
            && c.required_supertypes.is_empty()
            && c.forbidden_supertypes.is_empty()
            && c.subtypes == crate::program::SubtypeFilter::Any
            && c.color == crate::program::ObjectColorFilter::Any
            && c.owner == crate::program::ControllerFilter::Any
            && c.mana_value == crate::program::ManaValueFilter::Any
            && c.power == crate::program::PowerFilter::Any
            && c.flags == crate::program::ObjectFilterFlags::EMPTY
        {
            let by_type = self.characteristics.cast_spell_types_this_turn.get(&actor);
            let mut sum: u32 = 0;
            for kind in [
                CardType::Battle,
                CardType::Planeswalker,
                CardType::Land,
                CardType::Artifact,
                CardType::Creature,
                CardType::Enchantment,
                CardType::Kindred,
                CardType::Instant,
                CardType::Sorcery,
            ] {
                if c.any_types.contains(kind)
                    && let Some(n) = by_type.and_then(|map| map.get(&kind))
                {
                    sum = sum.saturating_add(u32::from(*n));
                }
            }
            return sum.min(total);
        }
        0
    }

    fn cast_turn_record_matches(
        filter: crate::program::SpellFilter,
        rec: &crate::characteristics::CastSpellTurnRecord,
    ) -> bool {
        let zone_ok = match filter.cast_zone {
            crate::program::SpellCastZoneFilter::Any => true,
            crate::program::SpellCastZoneFilter::Hand => rec.from_hand,
            crate::program::SpellCastZoneFilter::Graveyard => rec.from_graveyard,
            crate::program::SpellCastZoneFilter::Exile => rec.from_exile,
            crate::program::SpellCastZoneFilter::NotOwnersHand => !rec.from_hand,
            crate::program::SpellCastZoneFilter::OwnLibrary => {
                !rec.from_hand && !rec.from_graveyard && !rec.from_exile
            }
            crate::program::SpellCastZoneFilter::ZoneMask(mask) => {
                use crate::program::SpellCastZoneFilter as Z;
                (rec.from_hand && (mask & Z::ZONE_HAND) != 0)
                    || (rec.from_graveyard && (mask & Z::ZONE_GRAVEYARD) != 0)
                    || (rec.from_exile && (mask & Z::ZONE_EXILE) != 0)
                    || (!rec.from_hand
                        && !rec.from_graveyard
                        && !rec.from_exile
                        && (mask & (Z::ZONE_LIBRARY | Z::ZONE_COMMAND)) != 0)
            }
            crate::program::SpellCastZoneFilter::LinkedExile => false,
        };
        if !zone_ok {
            return false;
        }
        let mut record_types = BTreeSet::new();
        for kind in [
            CardType::Battle,
            CardType::Planeswalker,
            CardType::Land,
            CardType::Artifact,
            CardType::Creature,
            CardType::Enchantment,
            CardType::Kindred,
            CardType::Instant,
            CardType::Sorcery,
        ] {
            if rec.types.contains(kind) {
                record_types.insert(kind);
            }
        }
        let mut record_colors = BTreeSet::new();
        for color in [
            crate::characteristics::Color::White,
            crate::characteristics::Color::Blue,
            crate::characteristics::Color::Black,
            crate::characteristics::Color::Red,
            crate::characteristics::Color::Green,
        ] {
            if rec.colors.contains(color) {
                record_colors.insert(color);
            }
        }
        let mut record_supertypes = BTreeSet::new();
        for st in [
            crate::program::Supertype::Basic,
            crate::program::Supertype::Legendary,
            crate::program::Supertype::Ongoing,
            crate::program::Supertype::Snow,
            crate::program::Supertype::World,
            crate::program::Supertype::Elite,
            crate::program::Supertype::Host,
            crate::program::Supertype::Poly,
        ] {
            let bit = crate::program::SupertypeMask::from_supertype(st);
            if rec.supertypes.union(bit) == rec.supertypes {
                record_supertypes.insert(st);
            }
        }
        let match_clause = |c: crate::program::ObjectClause| -> bool {
            if c.name_or_draft.is_some()
                || c.name_contains.is_some()
                || c.originally_printed_in_expansion.is_some()
                || c.mana_cost_payable_by_spent_x
                || c.name_rule.is_some()
                || c.creature_size.is_some()
                || c.required_counter_kind.is_some()
                || c.forbidden_counter_kind.is_some()
            {
                return false;
            }
            if !c.any_types.matches_any(&record_types)
                || !c.required_types.matches_all(&record_types)
                || !c.forbidden_types.matches_none(&record_types)
                || !c.required_supertypes.matches_all(&record_supertypes)
                || !c.forbidden_supertypes.matches_none(&record_supertypes)
                || !c.color.matches(&record_colors)
            {
                return false;
            }
            match c.subtypes {
                crate::program::SubtypeFilter::Any => {}
                crate::program::SubtypeFilter::Has(kind) => {
                    if !rec.subtypes.contains(&kind) {
                        return false;
                    }
                }
                crate::program::SubtypeFilter::Lacks(kind) => {
                    if rec.subtypes.contains(&kind) {
                        return false;
                    }
                }
                crate::program::SubtypeFilter::AnyOf(kinds) => {
                    if !kinds.iter().any(|k| rec.subtypes.contains(k)) {
                        return false;
                    }
                }
                crate::program::SubtypeFilter::NoneOf(kinds)
                    if kinds.iter().any(|k| rec.subtypes.contains(k)) =>
                {
                    return false;
                }
                crate::program::SubtypeFilter::AnyOfList(list) => {
                    if !list.iter().any(|item| match item {
                        crate::program::SingleSubtype::Creature(k) => rec.subtypes.contains(k),
                        _ => false,
                    }) {
                        return false;
                    }
                }
                crate::program::SubtypeFilter::AllOfList(list) => {
                    if !list.iter().all(|item| match item {
                        crate::program::SingleSubtype::Creature(k) => rec.subtypes.contains(k),
                        _ => false,
                    }) {
                        return false;
                    }
                }
                crate::program::SubtypeFilter::NoneOfList(list)
                    if !list.iter().all(|item| {
                        matches!(item, crate::program::SingleSubtype::Creature(k) if !rec.subtypes.contains(k))
                    }) =>
                {
                    return false;
                }
                _ => {}
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::HISTORIC)
                && !(rec.types.contains(CardType::Artifact)
                    || record_supertypes.contains(&crate::program::Supertype::Legendary))
            {
                return false;
            }
            true
        };
        filter.object.any_clause(|&c| match_clause(c))
    }

    /// Build the combined executable payload, target clauses, and bound targets for a fused split spell (CR 702.102).
    #[allow(clippy::too_many_arguments)] // Combines both halves of a fused split spell with full announcement context.
    fn compose_fused_spell(
        &self,
        program: &Program,
        split: &crate::program::SplitCard,
        target: &mut Option<TargetRef>,
        payment: &crate::mana::CastingPayment,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
        current_spell: &ObjectCharacteristics,
    ) -> Result<FusedSpellPlan, EffectError> {
        let (ProgramKind::Spell(left_spell), ProgramKind::Spell(right_spell)) =
            (&split.left.kind, &split.right.kind)
        else {
            return Err(EffectError::InconsistentProgram);
        };
        if !payment.modes.is_empty()
            || !payment.permanent_targets.is_empty()
            || left_spell.modes.is_some()
            || right_spell.modes.is_some()
            || left_spell.body.permanent_target_bounds().is_some()
            || right_spell.body.permanent_target_bounds().is_some()
            || left_spell.body.dependent_targets().is_some()
            || right_spell.body.dependent_targets().is_some()
        {
            return Err(EffectError::InvalidCastResource);
        }
        let half_target_spec = |body: &ExecutableBody| -> (bool, usize) {
            let fixed = body
                .instructions
                .iter()
                .filter(|op| matches!(op, Instruction::FixedTargetClause(_)))
                .count();
            if fixed > 0 {
                (true, fixed)
            } else if *body.target != BodyTarget::None {
                (false, 1)
            } else {
                (false, 0)
            }
        };
        let (left_has_fixed, left_count) = half_target_spec(&left_spell.body);
        let (right_has_fixed, right_count) = half_target_spec(&right_spell.body);
        let total_required = left_count + right_count;
        let chosen_targets: Vec<TargetRef> = match total_required {
            0 => {
                if target.is_some() || !payment.fixed_targets.is_empty() {
                    return Err(EffectError::UnexpectedTarget);
                }
                Vec::new()
            }
            1 => match (*target, payment.fixed_targets.as_slice()) {
                (Some(chosen), []) => vec![chosen],
                (None, [chosen]) => vec![*chosen],
                (None, []) => return Err(EffectError::TargetRequired),
                _ => return Err(EffectError::UnexpectedTarget),
            },
            _ => {
                if target.is_some() {
                    return Err(EffectError::UnexpectedTarget);
                }
                if payment.fixed_targets.len() < total_required {
                    return Err(EffectError::TargetRequired);
                }
                if payment.fixed_targets.len() > total_required {
                    return Err(EffectError::UnexpectedTarget);
                }
                payment.fixed_targets.clone()
            }
        };
        *target = None;

        let mut combined_instructions = Vec::new();
        let mut segments = Vec::new();
        let mut clauses = Vec::new();
        let mut targets = Vec::new();
        let mut splice_target_bodies = BTreeMap::new();
        let mut next_target_id: u32 = 0;
        let mut next_clause_id: u32 = 0;
        let mut cursor: usize = 0;

        for (half_body, has_fixed, count) in [
            (&left_spell.body, left_has_fixed, left_count),
            (&right_spell.body, right_has_fixed, right_count),
        ] {
            let half_targets = &chosen_targets[cursor..cursor + count];
            cursor += count;
            let base_offset = combined_instructions.len();
            if has_fixed {
                let expanded = self.expand_fused_fixed_clauses(
                    half_body,
                    half_targets,
                    base_offset,
                    next_target_id,
                    next_clause_id,
                    actor,
                    current,
                    current_spell,
                )?;
                let added = u32::try_from(expanded.targets.len())
                    .map_err(|_| EffectError::InvalidCastResource)?;
                next_target_id = next_target_id
                    .checked_add(added)
                    .ok_or(EffectError::InvalidCastResource)?;
                next_clause_id = next_clause_id
                    .checked_add(added)
                    .ok_or(EffectError::InvalidCastResource)?;
                for seg in &expanded.segments {
                    if let Some(clause) = &seg.clause {
                        clauses.push(clause.clone());
                    }
                }
                combined_instructions.extend(expanded.instructions);
                segments.extend(expanded.segments);
                targets.extend(expanded.targets);
            } else {
                let shift =
                    isize::try_from(base_offset).map_err(|_| EffectError::InconsistentProgram)?;
                for mut op in half_body.instructions.iter().cloned() {
                    if shift != 0 {
                        op.shift_jumps(shift, 0);
                    }
                    combined_instructions.push(op);
                }
                let end = combined_instructions.len();
                let mut bound_target = None;
                let mut half_clause = None;
                if count == 1 {
                    let chosen = half_targets[0];
                    if self.protected_target_in_window(
                        chosen,
                        &protection::ProtectionSource::from(current_spell).with_controller(actor),
                        current,
                    ) || !self.legal_body_target_in(half_body, chosen, actor, current)
                    {
                        return Err(EffectError::IllegalTarget);
                    }
                    let id = TargetId(next_target_id);
                    let clause_id = TargetClauseId(next_clause_id);
                    next_target_id = next_target_id
                        .checked_add(1)
                        .ok_or(EffectError::InvalidCastResource)?;
                    next_clause_id = next_clause_id
                        .checked_add(1)
                        .ok_or(EffectError::InvalidCastResource)?;
                    let clause = TargetClause {
                        id: clause_id,
                        minimum: 1,
                        maximum: 1,
                    };
                    clauses.push(clause.clone());
                    targets.push(TargetChoice {
                        id,
                        clause: clause_id,
                        target: chosen,
                    });
                    splice_target_bodies.insert(id, half_body.clone());
                    bound_target = Some((id, half_body.target.as_ref().clone()));
                    half_clause = Some(clause);
                }
                let mut segment =
                    modes::SelectedMode::splice(base_offset, end, bound_target.into_iter());
                segment.clause = half_clause;
                segments.push(segment);
            }
        }

        let mut payload = StackPayload::from_body(
            ExecutableBody::new(BodyTarget::None, combined_instructions),
            Some(CopiableSpellTraits::from_program(program)),
        );
        if let StackPayload::Instructions(p) = &mut payload {
            p.modes = segments;
            p.splice_target_bodies = splice_target_bodies;
        }
        Ok(FusedSpellPlan {
            payload,
            clauses,
            targets,
        })
    }

    #[allow(clippy::too_many_arguments)] // Rebases a fixed-target split half onto the combined instruction stream.
    fn expand_fused_fixed_clauses(
        &self,
        body: &ExecutableBody,
        choices: &[TargetRef],
        base_offset: usize,
        next_target_id: u32,
        next_clause_id: u32,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
        source: &ObjectCharacteristics,
    ) -> Result<FusedFixedExpansion, EffectError> {
        let fights = body.instructions.iter().any(|op| {
            matches!(
                op,
                Instruction::DealDamage(spec)
                    if matches!(
                        &spec.recipients,
                        crate::toolbox::DamageTargetQuery::Fight { first, second }
                            if **first == crate::toolbox::ObjectQuery::LinkedTarget { index: 0 }
                                && **second
                                    == crate::toolbox::ObjectQuery::LinkedTarget { index: 1 }
                    )
            )
        });
        if fights && matches!(choices, [first, second] if first == second) {
            return Err(EffectError::IllegalTarget);
        }
        let shared_action = fights
            || body.instructions.iter().any(|op| {
                matches!(
                    op,
                    Instruction::DealDamage(spec)
                        if matches!(
                            spec.recipients,
                            crate::toolbox::DamageTargetQuery::CreaturePowerToOther { .. }
                        )
                )
            });
        let mut mandatory_after = vec![0usize; body.instructions.len()];
        let mut optional_after = vec![0usize; body.instructions.len()];
        let mut mand = 0usize;
        let mut opt = 0usize;
        for (idx, op) in body.instructions.iter().enumerate().rev() {
            mandatory_after[idx] = mand;
            optional_after[idx] = opt;
            if let Instruction::FixedTargetClause(clause) = op {
                if clause.is_up_to_one_target() {
                    opt += 1;
                } else {
                    mand += 1;
                }
            }
        }
        let mut choices = choices.iter();
        let mut instructions = Vec::new();
        let mut segments = Vec::new();
        let mut targets = Vec::new();
        let mut old_to_new = Vec::with_capacity(body.instructions.len() + 1);
        let mut outer_indices = Vec::new();
        let mut first_target_controller: Option<SeatId> = None;
        let protection_source = protection::ProtectionSource::from(source).with_controller(actor);
        for (idx, op) in body.instructions.iter().enumerate() {
            old_to_new.push(base_offset + instructions.len());
            if let Instruction::FixedTargetClause(clause) = op {
                let mut bound_clause = (**clause).clone();
                *bound_clause.target = bound_clause.target.with_ability_source(source.object);
                if let BodyTarget::Object {
                    zone: crate::program::TargetZone::Battlefield,
                    filter,
                } = &mut *bound_clause.target
                    && filter.uses_first_target_controller()
                {
                    let seat = first_target_controller.ok_or(EffectError::IllegalTarget)?;
                    *filter = filter.bind_first_target_controller(seat);
                }
                let target = if clause.is_up_to_one_target() {
                    let rem = choices.as_slice();
                    if rem.len() <= mandatory_after[idx] {
                        continue;
                    }
                    let candidate = rem[0];
                    if self.protected_target_in_window(candidate, &protection_source, current)
                        || !self.legal_body_target_in(&bound_clause, candidate, actor, current)
                    {
                        if rem.len() <= mandatory_after[idx] + optional_after[idx] {
                            continue;
                        }
                        return Err(EffectError::IllegalTarget);
                    }
                    *choices.next().ok_or(EffectError::TargetRequired)?
                } else {
                    let target = *choices.next().ok_or(EffectError::TargetRequired)?;
                    if self.protected_target_in_window(target, &protection_source, current)
                        || !self.legal_body_target_in(&bound_clause, target, actor, current)
                    {
                        return Err(EffectError::IllegalTarget);
                    }
                    target
                };
                if first_target_controller.is_none() {
                    first_target_controller = match target {
                        TargetRef::Player(seat) => Some(seat),
                        TargetRef::Object(id) => {
                            current.get(id).and_then(|p| p.controller).or_else(|| {
                                self.window.cards().get(id).and_then(GameObject::controller)
                            })
                        }
                        _ => None,
                    };
                }
                let local_ord =
                    u32::try_from(targets.len()).map_err(|_| EffectError::InvalidCastResource)?;
                let id = TargetId(
                    next_target_id
                        .checked_add(local_ord)
                        .ok_or(EffectError::InvalidCastResource)?,
                );
                let clause_id = TargetClauseId(
                    next_clause_id
                        .checked_add(local_ord)
                        .ok_or(EffectError::InvalidCastResource)?,
                );
                targets.push(TargetChoice {
                    id,
                    clause: clause_id,
                    target,
                });
                let start = base_offset + instructions.len();
                if shared_action {
                    instructions.push(Instruction::Jump {
                        destination: start + 1,
                    });
                } else {
                    let shift =
                        isize::try_from(start).map_err(|_| EffectError::InconsistentProgram)?;
                    for mut cloned in bound_clause.instructions.iter().cloned() {
                        cloned.shift_jumps(shift, 0);
                        instructions.push(cloned);
                    }
                }
                let mut segment = modes::SelectedMode::splice(
                    start,
                    base_offset + instructions.len(),
                    std::iter::once((id, *bound_clause.target)),
                );
                segment.clause = Some(TargetClause {
                    id: clause_id,
                    minimum: 1,
                    maximum: 1,
                });
                segments.push(segment);
            } else {
                outer_indices.push(instructions.len());
                instructions.push(op.clone());
            }
        }
        old_to_new.push(base_offset + instructions.len());
        let remap = |dest: &mut usize| {
            if let Some(&mapped) = old_to_new.get(*dest) {
                *dest = mapped;
            }
        };
        for idx in outer_indices {
            match &mut instructions[idx] {
                Instruction::MutatePlayer(spec) => match &mut spec.op {
                    crate::toolbox::PlayerMutation::RandomEvent(
                        crate::toolbox::RandomEventOp::FlipCoins {
                            lose_destination: Some(destination),
                            ..
                        },
                    ) => remap(destination),
                    crate::toolbox::PlayerMutation::OfferSourceCounters {
                        placed_destination,
                        declined_destination,
                        ..
                    } => {
                        remap(placed_destination);
                        remap(declined_destination);
                    }
                    _ => {}
                },
                Instruction::BranchCondition { destination, .. }
                | Instruction::Jump { destination } => remap(destination),
                Instruction::PromptChoice(spec) => {
                    if let Some((_, paid_destination, declined_destination)) =
                        spec.as_mana_payment_mut()
                    {
                        remap(paid_destination);
                        remap(declined_destination);
                    }
                }
                _ => {}
            }
        }
        if choices.next().is_some() {
            return Err(EffectError::UnexpectedTarget);
        }
        Ok(FusedFixedExpansion {
            instructions,
            segments,
            targets,
        })
    }

    /// Count the number of distinct targets chosen for a spell being cast (CR 601.2f).
    fn cast_target_count(
        target: Option<TargetRef>,
        payment: &crate::mana::CastingPayment,
    ) -> usize {
        Self::cast_target_set(target, payment).len()
    }

    fn cast_target_set(
        target: Option<TargetRef>,
        payment: &crate::mana::CastingPayment,
    ) -> BTreeSet<TargetRef> {
        let mut distinct = BTreeSet::new();
        if let Some(t) = target {
            distinct.insert(t);
        }
        distinct.extend(payment.fixed_targets.iter().copied());
        distinct.extend(payment.permanent_targets.iter().copied());
        for slot in &payment.slot_targets {
            distinct.extend(slot.iter().copied());
        }
        for mode in &payment.modes {
            if let Some(t) = mode.target {
                distinct.insert(t);
            }
            distinct.extend(mode.targets.iter().copied());
        }
        for splice in &payment.splice {
            if let Some(t) = splice.target {
                distinct.insert(t);
            }
            distinct.extend(splice.extra_targets.iter().copied());
        }
        distinct
    }

    fn cast_targets_match_spell_target_shape(
        &self,
        target: Option<TargetRef>,
        payment: &crate::mana::CastingPayment,
        shape: crate::program::SpellTargetShape,
        source_perm: Option<&crate::characteristics::ObjectCharacteristics>,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        use crate::program::SpellTargetShape;
        if shape == SpellTargetShape::Any {
            return true;
        }
        let mut all_targets: Vec<TargetRef> = Vec::new();
        if let Some(t) = target {
            all_targets.push(t);
        }
        all_targets.extend(payment.fixed_targets.iter().copied());
        all_targets.extend(payment.permanent_targets.iter().copied());
        for slot in &payment.slot_targets {
            all_targets.extend(slot.iter().copied());
        }
        for mode in &payment.modes {
            if let Some(t) = mode.target {
                all_targets.push(t);
            }
            all_targets.extend(mode.targets.iter().copied());
        }
        for splice in &payment.splice {
            if let Some(t) = splice.target {
                all_targets.push(t);
            }
            all_targets.extend(splice.extra_targets.iter().copied());
        }
        let source_id = source_perm.map(|p| p.object);
        let source_ctrl = source_perm.and_then(|p| p.controller).unwrap_or(actor);
        let matches_obj_filter = |obj_filter: crate::program::SpellTargetObjectFilter,
                                  t: TargetRef|
         -> bool {
            let TargetRef::Object(id) = t else {
                return false;
            };
            let Some(obj) = current.get(id) else {
                return false;
            };
            let ef = obj_filter.to_object_filter();
            self.matches_object_filter(ef, obj, source_ctrl, source_id, &BTreeSet::new(), current)
        };
        let matches_player_rel = |rel: crate::program::PlayerRelation, seat: SeatId| -> bool {
            match rel {
                crate::program::PlayerRelation::Controller => seat == source_ctrl,
                crate::program::PlayerRelation::Opponent => self
                    .opponents_of(source_ctrl)
                    .is_ok_and(|opps| opps.contains(&seat)),
                crate::program::PlayerRelation::OtherPlayer => seat != source_ctrl,
                crate::program::PlayerRelation::AnyParticipant => true,
            }
        };
        let sole_distinct = all_targets
            .first()
            .copied()
            .filter(|&first| all_targets.iter().all(|&t| t == first));
        match shape {
            SpellTargetShape::Any => true,
            SpellTargetShape::SingleTarget => all_targets.len() == 1,
            SpellTargetShape::TargetingPlayer => all_targets
                .iter()
                .any(|t| matches!(t, TargetRef::Player(_))),
            SpellTargetShape::TargetingEnchantedPlayer => source_perm
                .and_then(|p| p.attached_to)
                .is_some_and(|attached| {
                    matches!(attached, TargetRef::Player(_)) && all_targets.contains(&attached)
                }),
            SpellTargetShape::TargetingOnlyPlayer => {
                matches!(sole_distinct, Some(TargetRef::Player(_)))
            }
            SpellTargetShape::TargetingPlayerRelation {
                player,
                single_target_only,
            } => {
                let matches_ref = |t: TargetRef| match t {
                    TargetRef::Player(seat) => matches_player_rel(player, seat),
                    _ => false,
                };
                if single_target_only {
                    sole_distinct.is_some_and(matches_ref)
                } else {
                    all_targets.iter().copied().any(matches_ref)
                }
            }
            SpellTargetShape::TargetingOnlySource => {
                !all_targets.is_empty()
                    && source_id
                        .is_some_and(|sid| all_targets.iter().all(|&t| t == TargetRef::Object(sid)))
            }
            SpellTargetShape::TargetingObject(obj_filter) => all_targets
                .iter()
                .any(|&t| matches_obj_filter(obj_filter, t)),
            SpellTargetShape::TargetingOnlyObject(obj_filter) => {
                sole_distinct.is_some_and(|t| matches_obj_filter(obj_filter, t))
            }
            SpellTargetShape::TargetingPlayerOrObject {
                player,
                object,
                single_target_only,
            } => {
                let matches_ref = |t: TargetRef| match t {
                    TargetRef::Player(seat) => matches_player_rel(player, seat),
                    TargetRef::Object(_) => matches_obj_filter(object, t),
                    TargetRef::Stack(_) => false,
                };
                if single_target_only {
                    sole_distinct.is_some_and(matches_ref)
                } else {
                    all_targets.iter().copied().any(matches_ref)
                }
            }
        }
    }

    fn cast_target_matches_filter(
        &self,
        target: Option<TargetRef>,
        payment: &crate::mana::CastingPayment,
        filter: crate::program::ObjectFilter,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        Self::cast_target_set(target, payment)
            .into_iter()
            .any(|t| self.matches_cast_target_filter(t, filter, actor, current))
    }

    /// Test one candidate for a conditional targeting cost or permission.
    /// Eligibility as a target and complete payment are checked separately.
    #[must_use]
    pub fn matches_cast_target_filter(
        &self,
        target: TargetRef,
        filter: crate::program::ObjectFilter,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        match target {
            TargetRef::Object(id) => current.get(id).is_some_and(|obj| {
                self.matches_object_filter(filter, obj, actor, None, &BTreeSet::new(), current)
            }),
            TargetRef::Stack(stack_id) => self
                .window
                .entries()
                .iter()
                .find(|e| e.id() == stack_id)
                .and_then(|e| match e.kind() {
                    StackKind::CardSpell(obj_id) => current.get(*obj_id),
                    _ => None,
                })
                .is_some_and(|obj| {
                    self.matches_object_filter(filter, obj, actor, None, &BTreeSet::new(), current)
                }),
            TargetRef::Player(_) => false,
        }
    }

    /// CR 601.3 / 101.2: Enforce static, temporary, zone, chosen-name, and global
    /// spell-casting prohibitions against the proposed spell face. Shared between
    /// `cast_in_context`, `immediate_cast_playable_face`, and `cast_offer_for_face`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_spell_cast_prohibitions(
        &self,
        spell: ObjectId,
        source: &GameObject,
        actor: SeatId,
        program: &Program,
        cast_program: Option<&Program>,
        current_spell: &crate::characteristics::ObjectCharacteristics,
        aura_or_equipment: bool,
        current: &EvaluatedCharacteristics,
        turn: Option<&crate::turn::TurnScheduler>,
    ) -> Result<(), EffectError> {
        if matches!(
            source.zone(),
            ObjectZone::Graveyard(_) | ObjectZone::Library(_)
        ) && Self::graveyard_and_library_restricted(current)
        {
            return Err(EffectError::CastingFromZoneProhibited);
        }
        self.validate_legendary_spell_characteristics(current_spell, actor, current)?;
        self.check_split_second(current)?;
        self.check_global_cast_restrictions(actor, current, turn)?;
        self.check_chosen_name_cast_restriction(current_spell, current)?;
        if self
            .window
            .cards()
            .get(spell)
            .is_some_and(|card| self.source_forbids_cast_by(spell, actor, card, program))
        {
            return Err(EffectError::OpponentActionProhibited);
        }
        if self.temporary_rules.iter().any(|active| {
            if let crate::program::TemporaryRuleKind::CastMaxMoreSpellsThisTurn { max_more, .. } =
                &active.rule
                && active.resolved_players.contains(&actor)
            {
                let baseline = active
                    .spell_cast_baselines
                    .get(&actor)
                    .copied()
                    .unwrap_or(0);
                let cast_now = self
                    .characteristics
                    .spells_cast_this_turn
                    .get(&actor)
                    .copied()
                    .unwrap_or(0);
                if cast_now >= baseline.saturating_add(u16::from(*max_more)) {
                    return true;
                }
            }
            if matches!(
                active.rule,
                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                    kind: crate::program::TempPlayerRestrictionKind::CantPlayFromHand,
                    ..
                }
            ) && active.resolved_players.contains(&actor)
                && matches!(
                    self.window.cards().get(spell).map(GameObject::zone),
                    Some(ObjectZone::Hand(_))
                )
            {
                return true;
            }
            if matches!(
                active.rule,
                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                    kind: crate::program::TempPlayerRestrictionKind::RevealedCardCantBePlayed,
                    ..
                }
            ) && active.resolved_players.contains(&actor)
                && active.resolved_objects.contains(&spell)
            {
                return true;
            }
            if let crate::program::TemporaryRuleKind::CantCastSpells { zone, filter, .. } =
                &active.rule
            {
                if !self.temporary_rule_applies_to_player(active, actor) {
                    return false;
                }
                if let Some(zone) = zone {
                    let src_zone = self.window.cards().get(spell).map(GameObject::zone);
                    let zone_matches = match (zone, src_zone) {
                        (
                            crate::program::SourceZoneFilter::Hand
                            | crate::program::SourceZoneFilter::TargetPlayerHand
                            | crate::program::SourceZoneFilter::OpponentHand,
                            Some(ObjectZone::Hand(_)),
                        ) => true,
                        (
                            crate::program::SourceZoneFilter::CommandZone,
                            Some(ObjectZone::Command),
                        ) => true,
                        (
                            crate::program::SourceZoneFilter::Graveyard,
                            Some(ObjectZone::Graveyard(s)),
                        ) => s == actor,
                        (
                            crate::program::SourceZoneFilter::OpponentGraveyard,
                            Some(ObjectZone::Graveyard(s)),
                        ) => self.characteristics.is_opponent_of(
                            self.window.participants(),
                            actor,
                            s,
                        ),
                        (
                            crate::program::SourceZoneFilter::TargetPlayerGraveyard,
                            Some(ObjectZone::Graveyard(s)),
                        ) => s != actor,
                        (
                            crate::program::SourceZoneFilter::AnyGraveyard,
                            Some(ObjectZone::Graveyard(_)),
                        ) => true,
                        (
                            crate::program::SourceZoneFilter::HandOrGraveyard,
                            Some(ObjectZone::Hand(_) | ObjectZone::Graveyard(_)),
                        ) => true,
                        (
                            crate::program::SourceZoneFilter::Exile
                            | crate::program::SourceZoneFilter::OpponentExile
                            | crate::program::SourceZoneFilter::LinkedExile,
                            Some(ObjectZone::Exile),
                        ) => true,
                        (
                            crate::program::SourceZoneFilter::YourLibrary,
                            Some(ObjectZone::Library(_)),
                        ) => true,
                        (
                            crate::program::SourceZoneFilter::Battlefield,
                            Some(ObjectZone::Battlefield),
                        ) => true,
                        _ => false,
                    };
                    if !zone_matches {
                        return false;
                    }
                }
                return match filter {
                    None => true,
                    Some(f) => self.matches_temp_rule_filter(active, *f, current_spell, current),
                };
            }
            let Some(crate::characteristics::StaticContinuousAbility::Restriction {
                rule:
                    crate::characteristics::StaticRestriction::ProhibitCasting {
                        player,
                        filter,
                        player_condition,
                    },
                ..
            }) = self.active_temporary_static(active, current)
            else {
                return false;
            };
            let player_matches = match player {
                crate::program::PlayerRelation::Controller => actor == active.controller,
                crate::program::PlayerRelation::Opponent => self
                    .opponents_of(active.controller)
                    .is_ok_and(|opps| opps.contains(&actor)),
                crate::program::PlayerRelation::OtherPlayer => actor != active.controller,
                crate::program::PlayerRelation::AnyParticipant => true,
            };
            let entry_type = active
                .source_object
                .and_then(|src| self.entry_creature_type_choices.get(&src).copied());
            let cond_matches = player_condition.as_deref().is_none_or(|cond| {
                let ctx = crate::characteristics::WorldEvalCtx {
                    active_player: self.window.active_player(),
                    step: self.current_step,
                    participants: self.window.participants(),
                    life: Some(&self.life),
                    combat: self.combat.as_ref(),
                    cards: self.window.cards(),
                    programs: &self.programs,
                    state: &self.characteristics,
                    objects: &current.objects,
                    source: active.source_object.unwrap_or(source.id()),
                    controller: active.controller,
                    name_rules: &self.name_rules,
                    trigger_subject: None,
                    related_player: Some(actor),
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                crate::characteristics::eval_world_condition(&ctx, cond)
            });
            player_matches
                && cond_matches
                && self.prohibit_casting_matches(
                    **filter,
                    current_spell,
                    cast_program,
                    source,
                    actor,
                    aura_or_equipment,
                    active.source_object,
                    entry_type,
                    current,
                    active.controller,
                )
        }) {
            return Err(EffectError::SpellCastLimitReached);
        }
        let active_plane_ids: Vec<ObjectId> = self
            .planechase
            .as_ref()
            .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
            .unwrap_or_default();
        if current.objects.values().any(|perm| {
            let is_active_plane =
                perm.zone == ObjectZone::Command && active_plane_ids.contains(&perm.object);
            if perm.zone != ObjectZone::Battlefield && !is_active_plane {
                return false;
            }
            let ctrl = if is_active_plane {
                perm.controller
                    .unwrap_or_else(|| self.window.active_player())
            } else {
                let Some(ctrl) = perm.controller else {
                    return false;
                };
                ctrl
            };
            let has_restriction = |pred: &dyn Fn(&crate::characteristics::StaticRestriction) -> bool| {
                if is_active_plane {
                    perm.has_active_plane_rule(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Restriction { rule, .. }
                                if pred(rule)
                        )
                    })
                } else {
                    Self::permanent_has_restriction(perm, pred)
                }
            };
            if source.zone() == ObjectZone::Hand(actor)
                && has_restriction(&|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticRestriction::CantPlayFromHand(rel)
                            if match rel {
                                crate::program::PlayerRelation::Controller => actor == ctrl,
                                crate::program::PlayerRelation::Opponent => self
                                    .opponents_of(ctrl)
                                    .is_ok_and(|opps| opps.contains(&actor)),
                                crate::program::PlayerRelation::OtherPlayer => actor != ctrl,
                                crate::program::PlayerRelation::AnyParticipant => true,
                            }
                    )
                })
            {
                return true;
            }
            if has_restriction(&|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::DefendingPlayerCantCastSpells
                )
            }) && self
                .combat
                .as_ref()
                .and_then(|c| c.attacker(perm.object))
                .is_some_and(|a| a.defender() == actor)
            {
                return true;
            }
            has_restriction(&|rule| {
                let crate::characteristics::StaticRestriction::ProhibitCasting {
                    player,
                    filter,
                    player_condition,
                } = rule
                else {
                    return false;
                };
                let player_matches = match player {
                    crate::program::PlayerRelation::Controller => actor == ctrl,
                    crate::program::PlayerRelation::Opponent => self
                        .opponents_of(ctrl)
                        .is_ok_and(|seats| seats.contains(&actor)),
                    crate::program::PlayerRelation::OtherPlayer => actor != ctrl,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                let cond_matches = player_condition.as_deref().is_none_or(|cond| {
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: self.current_step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &current.objects,
                        source: perm.object,
                        controller: ctrl,
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: Some(actor),
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    crate::characteristics::eval_world_condition(&ctx, cond)
                });
                player_matches
                    && cond_matches
                    && self.prohibit_casting_matches(
                        **filter,
                        current_spell,
                        cast_program,
                        source,
                        actor,
                        aura_or_equipment,
                        Some(perm.object),
                        perm.entry_creature_type,
                        current,
                        ctrl,
                    )
            })
        }) || current.emblem_rules.iter().any(|(ctrl, ability)| {
            let crate::characteristics::StaticContinuousAbility::Restriction {
                rule:
                    crate::characteristics::StaticRestriction::ProhibitCasting {
                        player,
                        filter,
                        player_condition,
                    },
                ..
            } = ability
            else {
                return false;
            };
            let player_matches = match player {
                crate::program::PlayerRelation::Controller => actor == *ctrl,
                crate::program::PlayerRelation::Opponent => self
                    .opponents_of(*ctrl)
                    .is_ok_and(|opps| opps.contains(&actor)),
                crate::program::PlayerRelation::OtherPlayer => actor != *ctrl,
                crate::program::PlayerRelation::AnyParticipant => true,
            };
            player_matches
                && player_condition.is_none()
                && self.prohibit_casting_matches(
                    **filter,
                    current_spell,
                    cast_program,
                    source,
                    actor,
                    aura_or_equipment,
                    None,
                    None,
                    current,
                    *ctrl,
                )
        }) {
            return Err(EffectError::SpellCastLimitReached);
        }
        Ok(())
    }

    /// Enforce global/opponent spell-casting restrictions (Grand Abolisher, Rule of Law,
    /// combat cast locks, Teferi sorcery-only timing) with CR 805/810 team & CR 801 RoI awareness.
    pub(super) fn check_global_cast_restrictions(
        &self,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
        turn: Option<&crate::turn::TurnScheduler>,
    ) -> Result<(), EffectError> {
        self.check_opponents_turn_restriction(actor, current, None)?;
        let actor_opponents = self.opponents_of(actor)?;
        if self.spells_cast_by_player.contains_key(&actor)
            && (current.objects.values().any(|object| {
                object.zone == ObjectZone::Battlefield
                    && ((object
                        .controller
                        .is_some_and(|ctrl| self.seats_within_range_of_influence(ctrl, actor))
                        && Self::permanent_has_restriction(object, |rule| {
                            matches!(
                                rule,
                                crate::characteristics::StaticRestriction::OneSpellPerTurn
                            )
                        }))
                        || (object.controller == Some(actor)
                            && Self::permanent_has_restriction(object, |rule| {
                                matches!(
                                    rule,
                                    crate::characteristics::StaticRestriction::ControllerOneSpellPerTurn
                                )
                            }))
                        || (object
                            .controller
                            .is_some_and(|ctrl| actor_opponents.contains(&ctrl))
                            && Self::permanent_has_restriction(object, |rule| {
                                matches!(
                                    rule,
                                    crate::characteristics::StaticRestriction::OpponentsOneSpellPerTurn
                                )
                            }))
                        || (object.attached_to == Some(TargetRef::Player(actor))
                            && object
                                .controller
                                .is_some_and(|ctrl| self.seats_within_range_of_influence(ctrl, actor))
                            && Self::permanent_has_restriction(object, |rule| {
                                matches!(
                                    rule,
                                    crate::characteristics::StaticRestriction::EnchantedPlayerCastLimit
                                )
                            })))
            }) || self.temporary_rules.iter().any(|active| {
                self.active_temporary_static(active, current)
                    .is_some_and(|ab| {
                        (self.seats_within_range_of_influence(active.controller, actor)
                            && matches!(
                                ab,
                                crate::characteristics::StaticContinuousAbility::Restriction {
                                    rule: crate::characteristics::StaticRestriction::OneSpellPerTurn,
                                    ..
                                }
                            ))
                            || (active.controller == actor
                                && matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::Restriction {
                                        rule: crate::characteristics::StaticRestriction::ControllerOneSpellPerTurn,
                                        ..
                                    }
                                ))
                            || (actor_opponents.contains(&active.controller)
                                && matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::Restriction {
                                        rule: crate::characteristics::StaticRestriction::OpponentsOneSpellPerTurn,
                                        ..
                                    }
                                ))
                    })
            }))
        {
            return Err(EffectError::SpellCastLimitReached);
        }
        let step_now = turn.map(|t| t.position().step).or(self.current_step);
        if step_now.is_some_and(|s| s.phase() == crate::turn::Phase::Combat)
            && (current.objects.values().any(|object| {
                object.zone == ObjectZone::Battlefield
                    && object
                        .controller
                        .is_some_and(|ctrl| actor_opponents.contains(&ctrl))
                    && Self::permanent_has_restriction(object, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::OpponentsCantCastDuringCombat
                        )
                    })
            }) || self.temporary_rules.iter().any(|active| {
                actor_opponents.contains(&active.controller)
                    && self
                        .active_temporary_static(active, current)
                        .is_some_and(|ab| {
                            matches!(
                                ab,
                                crate::characteristics::StaticContinuousAbility::Restriction {
                                    rule: crate::characteristics::StaticRestriction::OpponentsCantCastDuringCombat,
                                    ..
                                }
                            )
                        })
            }))
        {
            return Err(EffectError::OpponentActionProhibited);
        }
        let actor_has_sorcery_timing = (self.is_active_seat(actor) || self.window.is_active(actor))
            && self.window.entries().is_empty()
            && matches!(
                step_now,
                Some(crate::turn::Step::PrecombatMain | crate::turn::Step::PostcombatMain)
            );
        if !actor_has_sorcery_timing
            && (current.objects.values().any(|object| {
                object.zone == ObjectZone::Battlefield
                    && object
                        .controller
                        .is_some_and(|ctrl| actor_opponents.contains(&ctrl))
                    && Self::permanent_has_restriction(object, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::OpponentsSorceryOnly
                        )
                    })
            }) || self.temporary_rules.iter().any(|active| {
                actor_opponents.contains(&active.controller)
                    && self
                        .active_temporary_static(active, current)
                        .is_some_and(|ab| {
                            matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::Restriction {
                                rule:
                                    crate::characteristics::StaticRestriction::OpponentsSorceryOnly,
                                ..
                            }
                        )
                        })
            }))
        {
            return Err(EffectError::OpponentActionProhibited);
        }
        Ok(())
    }
}

fn scale_mana_cost(mana: &ManaCost, factor: &RulesInteger) -> ManaCost {
    let mut out = ManaCost {
        generic: mana.generic.times(factor),
        required: std::collections::BTreeMap::new(),
    };
    for (mana_type, qty) in &mana.required {
        let scaled = qty.times(factor);
        if scaled.is_positive() {
            out.required.insert(*mana_type, scaled);
        }
    }
    out
}

fn apply_mana_discount(cost: &mut ManaCost, mana: &ManaCost, colored_only: bool) {
    let mut generic_reduction = mana.generic.clone();
    for (mana_type, red_qty) in &mana.required {
        let mut rem = red_qty.clone();
        if let Some(req_qty) = cost.required.get_mut(mana_type) {
            let used = if *req_qty <= rem {
                req_qty.clone()
            } else {
                rem.clone()
            };
            *req_qty = req_qty.minus(&used);
            rem = rem.minus(&used);
            if !req_qty.is_positive() {
                cost.required.remove(mana_type);
            }
        }
        if !colored_only && rem.is_positive() {
            generic_reduction = generic_reduction.plus(&rem);
        }
    }
    if generic_reduction.is_positive() {
        cost.generic = cost.generic.minus(&generic_reduction).max(0.into());
    }
}

struct FusedSpellPlan {
    payload: StackPayload,
    clauses: Vec<TargetClause>,
    targets: Vec<TargetChoice>,
}

struct FusedFixedExpansion {
    instructions: Vec<Instruction>,
    segments: Vec<modes::SelectedMode>,
    targets: Vec<TargetChoice>,
}

/// Returns `true` when `cond` explicitly checks `SourceState(InZone(Command))`
/// (e.g. Eminence static abilities that function from the command zone).
fn condition_mentions_command_zone(cond: &crate::toolbox::ConditionExpr) -> bool {
    use crate::program::{SourceStateExpr, SourceZoneKind, ValueExpr};
    use crate::toolbox::ConditionExpr;
    let value_mentions_cmd = |v: &ValueExpr| {
        matches!(
            v,
            ValueExpr::SourceState(SourceStateExpr::InZone(SourceZoneKind::Command))
        )
    };
    match cond {
        ConditionExpr::Compare { left, right, .. } => {
            value_mentions_cmd(left) || value_mentions_cmd(right)
        }
        ConditionExpr::Resolution(res) => {
            value_mentions_cmd(&res.left) || value_mentions_cmd(&res.right)
        }
        ConditionExpr::And(parts) | ConditionExpr::Or(parts) => {
            parts.iter().any(condition_mentions_command_zone)
        }
        ConditionExpr::Not(inner) => condition_mentions_command_zone(inner),
        _ => false,
    }
}
