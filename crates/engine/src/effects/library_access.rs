//! Continuous visibility and play permissions for the controller's actual library top.
use super::*;
use crate::characteristics::LibraryTopPermission;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LibraryTopAccess {
    pub visible: bool,
    pub playable: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct StaticExileCastGrant {
    pub(super) allowed: bool,
    pub(super) free: bool,
    pub(super) any_color: bool,
    pub(super) any_type: bool,
    pub(super) consumed_once: Option<(ObjectId, crate::characteristics::StaticAbilityId)>,
}

pub(super) type LandPlayExtGrant = (
    bool,
    Option<(ObjectId, crate::characteristics::StaticAbilityId, bool)>,
);

impl EffectWindow {
    fn filter_allows_land_type(filter: crate::program::ObjectFilter) -> bool {
        let clause_allows_land = |c: crate::program::ObjectClause| {
            !c.forbidden_types.contains(CardType::Land)
                && (c.any_types.is_empty() || c.any_types.contains(CardType::Land))
                && (c.required_types.is_empty()
                    || c.required_types == crate::program::CardTypeMask::LAND)
        };
        filter.any_clause(|&c| clause_allows_land(c))
    }

    fn card_or_modal_back_is_land(
        &self,
        card: &crate::characteristics::ObjectCharacteristics,
    ) -> bool {
        card.has_type(CardType::Land)
            || self
                .copiable_program(card.object)
                .and_then(|p| p.modal_back.as_deref())
                .is_some_and(|back| back.has_type(CardType::Land))
    }

    fn matches_zone_play_filter(
        &self,
        lands_allowed: bool,
        filter: crate::program::ObjectFilter,
        card: &crate::characteristics::ObjectCharacteristics,
        controller: SeatId,
        source: Option<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let excluded = BTreeSet::new();
        if self.card_or_modal_back_is_land(card) {
            lands_allowed
                && (!Self::filter_allows_land_type(filter)
                    || card.has_type(CardType::Land)
                        && self.matches_object_filter(
                            filter, card, controller, source, &excluded, evaluated,
                        )
                    || !card.has_type(CardType::Land))
        } else {
            self.matches_object_filter(filter, card, controller, source, &excluded, evaluated)
        }
    }

    fn matches_library_top_permission(
        &self,
        matching: LibraryTopPermission,
        card: &crate::characteristics::ObjectCharacteristics,
        entry_creature_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
    ) -> bool {
        match matching {
            LibraryTopPermission::All => true,
            LibraryTopPermission::Land => self.card_or_modal_back_is_land(card),
            LibraryTopPermission::Creature => card.is_creature(),
            LibraryTopPermission::Artifact => card.has_type(CardType::Artifact),
            LibraryTopPermission::Nonland => !card.has_type(CardType::Land),
            LibraryTopPermission::InstantOrSorcery => {
                card.has_type(CardType::Instant) || card.has_type(CardType::Sorcery)
            }
            LibraryTopPermission::ArtifactOrColorlessSpell => {
                !card.has_type(CardType::Land)
                    && (card.has_type(CardType::Artifact) || card.current_colors.is_empty())
            }
            LibraryTopPermission::CreatureOfSourceEntryType => {
                card.is_creature()
                    && entry_creature_type
                        .is_some_and(|kind| card.current_creature_subtypes.contains(&kind))
            }
        }
    }

    pub(super) fn is_linked_exile_of(&self, source: ObjectId, card: ObjectId) -> bool {
        self.characteristics
            .linked_exiles
            .get(&source)
            .is_some_and(|list| list.contains(&card))
            || self
                .independent_exile_links
                .iter()
                .any(|((src, _), list)| *src == source && list.contains(&card))
            || self
                .characteristics
                .imprinted_cards
                .get(&source)
                .is_some_and(|list| list.contains(&card))
    }

    pub(super) fn is_linked_exile_of_for_player(
        &self,
        source: ObjectId,
        card: ObjectId,
        actor: SeatId,
    ) -> bool {
        self.is_linked_exile_of(source, card)
            && self
                .characteristics
                .linked_exile_actors
                .get(&card)
                .is_none_or(|&exiler| exiler == actor)
    }

    /// Evaluate live library-top permissions against the current characteristic cut.
    /// Only the exact current top card can be disclosed or played.
    pub fn library_top_access(
        &self,
        evaluated: &EvaluatedCharacteristics,
        owner: SeatId,
        viewer: SeatId,
    ) -> LibraryTopAccess {
        let mut access = LibraryTopAccess::default();
        let Some(&id) = self.window.cards().library(owner).first() else {
            return access;
        };
        // CR 401.5. A changed top stays hidden during a suspended announcement.
        let frozen = self
            .deferred_cast
            .as_ref()
            .map(|cast| &cast.library_tops)
            .or_else(|| {
                self.deferred_mana_cast
                    .as_ref()
                    .map(|cast| &cast.prepared.library_tops)
            });
        if frozen.is_some_and(|before| before.get(&owner) != Some(&id)) {
            return access;
        }
        let Some(card) = evaluated.get(id) else {
            return access;
        };
        access.visible = self.currently_revealed_look_top(id);
        if let Some(PendingWork::OptionalEffect(work)) = &self.pending_work
            && work.cast.as_ref().is_some_and(|offer| {
                offer.ability == ExileCastAbility::RevealedLibrary && offer.spell == id
            })
        {
            access.visible = true;
        }
        let apply_ability = |access: &mut LibraryTopAccess,
                             ability: &crate::characteristics::StaticContinuousAbility,
                             ctrl: Option<SeatId>,
                             source_id: Option<ObjectId>,
                             entry_type: Option<
            spellwake_contracts::creature_types::CreatureTypeId,
        >| {
            match ability {
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::AllPlayersRevealLibraryTop,
                    ..
                } => access.visible = true,
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::PlayWithTopOnForeheadRevealedToOthers,
                    ..
                } => access.visible |= viewer != owner,
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::SeeLibraryTop { public },
                    ..
                } if ctrl == Some(owner) => {
                    access.visible |= *public || viewer == owner;
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::PlayLibraryTop(matching),
                    ..
                } if ctrl == Some(owner) && viewer == owner => {
                    access.playable |=
                        self.matches_library_top_permission(*matching, card, entry_type);
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::PlayLibraryTopMatching {
                            lands_allowed,
                            filter,
                        },
                    ..
                } if ctrl == Some(owner) && viewer == owner => {
                    access.playable |= self.matches_zone_play_filter(
                        *lands_allowed,
                        **filter,
                        card,
                        owner,
                        source_id,
                        evaluated,
                    );
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    id: ability_id,
                    permission:
                        crate::characteristics::CastPermissionRule::PlayLibraryTopFiltered {
                            lands_allowed,
                            filter,
                            once_each_turn,
                            own_turn_only,
                        },
                } if ctrl == Some(owner)
                    && viewer == owner
                    && (!*own_turn_only || self.is_active_seat(owner)) =>
                {
                    access.visible = true;
                    let used = *once_each_turn
                        && source_id
                            .is_some_and(|src| self.source_cast_uses.contains(&(src, *ability_id)));
                    if !used {
                        access.playable |= self.matches_zone_play_filter(
                            *lands_allowed,
                            **filter,
                            card,
                            owner,
                            source_id,
                            evaluated,
                        );
                    }
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    id: ability_id,
                    permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                } if ((spec.any_zone_owner && (spec.any_player || ctrl == Some(viewer)))
                    || (!spec.bound_zone_owner && ctrl == Some(owner) && viewer == owner))
                    && !spec.plot_from_zone
                    && !spec.grant_plot_equal_to_mana_cost
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::LibraryTop)
                    && (!spec.own_turn_only || self.is_active_seat(viewer))
                    && (!spec.linked_to_source
                        || source_id
                            .is_some_and(|src| self.is_linked_exile_of(src, card.object)))
                    && (!spec.exiled_this_turn
                        || (card.zone == ObjectZone::Exile
                            && card.object >= self.turn_start_incarnation)) =>
                {
                    access.visible = true;
                    let used = spec.once_each_turn
                        && source_id
                            .is_some_and(|src| self.source_cast_uses.contains(&(src, *ability_id)));
                    if !used
                        && self.zone_cast_max_mv_ok(
                            spec.max_mv.as_deref(),
                            Some(card),
                            viewer,
                            source_id.unwrap_or(ObjectId::SENTINEL),
                            evaluated,
                        )
                    {
                        access.playable |= self.matches_zone_play_filter(
                            spec.lands_allowed,
                            *spec.filter,
                            card,
                            viewer,
                            source_id,
                            evaluated,
                        );
                    }
                }
                _ => {}
            }
        };
        for source in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            for ability in source
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
            {
                if source.abilities.continuous != Some(ability.id())
                    && !source
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id())
                {
                    continue;
                }
                apply_ability(
                    &mut access,
                    ability,
                    source.controller,
                    Some(source.object),
                    source.entry_creature_type,
                );
            }
        }
        for (seat, ability) in &evaluated.emblem_rules {
            apply_ability(&mut access, ability, Some(*seat), None, None);
        }
        for active in &self.temporary_rules {
            if let Some(ability) = self.active_temporary_static(active, evaluated) {
                if let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    ..
                } = ability
                    && spec.bound_zone_owner
                    && active.controller == viewer
                    && active.resolved_players.contains(&owner)
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::LibraryTop)
                {
                    access.visible = true;
                    if self.zone_cast_max_mv_ok(
                        spec.max_mv.as_deref(),
                        Some(card),
                        viewer,
                        active.source_object.unwrap_or(ObjectId::SENTINEL),
                        evaluated,
                    ) {
                        access.playable |= self.matches_zone_play_filter(
                            spec.lands_allowed,
                            *spec.filter,
                            card,
                            viewer,
                            active.source_object,
                            evaluated,
                        );
                    }
                } else {
                    apply_ability(
                        &mut access,
                        ability,
                        Some(active.controller),
                        active.source_object,
                        None,
                    );
                }
            }
        }
        access
    }

    pub(super) fn library_top_once_permission(
        &self,
        evaluated: &EvaluatedCharacteristics,
        id: ObjectId,
        actor: SeatId,
    ) -> Option<(ObjectId, crate::characteristics::StaticAbilityId)> {
        let ObjectZone::Library(lib_owner) = self.window.cards().get(id)?.zone() else {
            return None;
        };
        if self.window.cards().library(lib_owner).first() != Some(&id) {
            return None;
        }
        let own_library = lib_owner == actor;
        let card = evaluated.get(id)?;
        let mut once_candidate = None;
        for source in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let source_controlled = source.controller == Some(actor);
            for ability in source
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
            {
                if source.abilities.continuous != Some(ability.id())
                    && !source
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id())
                {
                    continue;
                }
                match ability {
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            crate::characteristics::CastPermissionRule::PlayLibraryTop(matching),
                        ..
                    } if source_controlled
                        && own_library
                        && self.matches_library_top_permission(
                            *matching,
                            card,
                            source.entry_creature_type,
                        ) =>
                    {
                        return None;
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            crate::characteristics::CastPermissionRule::PlayLibraryTopMatching {
                                lands_allowed,
                                filter,
                            },
                        ..
                    } if source_controlled
                        && own_library
                        && self.matches_zone_play_filter(
                            *lands_allowed,
                            **filter,
                            card,
                            actor,
                            Some(source.object),
                            evaluated,
                        ) =>
                    {
                        return None;
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id: ability_id,
                        permission:
                            crate::characteristics::CastPermissionRule::PlayLibraryTopFiltered {
                                lands_allowed,
                                filter,
                                once_each_turn,
                                own_turn_only,
                            },
                    } if source_controlled
                        && own_library
                        && (!*own_turn_only
                            || self.is_active_seat(actor)
                            || self.window.is_active(actor))
                        && self.matches_zone_play_filter(
                            *lands_allowed,
                            **filter,
                            card,
                            actor,
                            Some(source.object),
                            evaluated,
                        ) =>
                    {
                        if !*once_each_turn {
                            return None;
                        }
                        if once_candidate.is_none()
                            && !self
                                .source_cast_uses
                                .contains(&(source.object, *ability_id))
                        {
                            once_candidate = Some((source.object, *ability_id));
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id: ability_id,
                        permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    } if ((spec.any_zone_owner && (spec.any_player || source_controlled))
                        || (!spec.bound_zone_owner && source_controlled && own_library))
                        && !spec.plot_from_zone
                        && !spec.grant_plot_equal_to_mana_cost
                        && spec
                            .zones
                            .contains(&crate::characteristics::CastPermissionZone::LibraryTop)
                        && (!spec.own_turn_only
                            || self.is_active_seat(actor)
                            || self.window.is_active(actor))
                        && (!spec.linked_to_source
                            || self.is_linked_exile_of(source.object, card.object))
                        && (!spec.exiled_this_turn
                            || (card.zone == ObjectZone::Exile
                                && card.object >= self.turn_start_incarnation))
                        && self.zone_cast_max_mv_ok(
                            spec.max_mv.as_deref(),
                            Some(card),
                            actor,
                            source.object,
                            evaluated,
                        )
                        && self.matches_zone_play_filter(
                            spec.lands_allowed,
                            *spec.filter,
                            card,
                            actor,
                            Some(source.object),
                            evaluated,
                        ) =>
                    {
                        if !spec.once_each_turn {
                            return None;
                        }
                        if once_candidate.is_none()
                            && !self
                                .source_cast_uses
                                .contains(&(source.object, *ability_id))
                        {
                            once_candidate = Some((source.object, *ability_id));
                        }
                    }
                    _ => {}
                }
            }
        }
        for (seat, ability) in &evaluated.emblem_rules {
            let emblem_controlled = *seat == actor;
            match ability {
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::PlayLibraryTop(matching),
                    ..
                } if emblem_controlled
                    && own_library
                    && self.matches_library_top_permission(*matching, card, None) =>
                {
                    return None;
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::PlayLibraryTopMatching {
                            lands_allowed,
                            filter,
                        },
                    ..
                } if emblem_controlled
                    && own_library
                    && self.matches_zone_play_filter(
                        *lands_allowed,
                        **filter,
                        card,
                        actor,
                        None,
                        evaluated,
                    ) =>
                {
                    return None;
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::PlayLibraryTopFiltered {
                            lands_allowed,
                            filter,
                            once_each_turn: false,
                            own_turn_only,
                        },
                    ..
                } if emblem_controlled
                    && own_library
                    && (!*own_turn_only
                        || self.is_active_seat(actor)
                        || self.window.is_active(actor))
                    && self.matches_zone_play_filter(
                        *lands_allowed,
                        **filter,
                        card,
                        actor,
                        None,
                        evaluated,
                    ) =>
                {
                    return None;
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    ..
                } if ((spec.any_zone_owner && (spec.any_player || emblem_controlled))
                    || (!spec.bound_zone_owner && emblem_controlled && own_library))
                    && !spec.once_each_turn
                    && !spec.plot_from_zone
                    && !spec.grant_plot_equal_to_mana_cost
                    && !spec.linked_to_source
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::LibraryTop)
                    && (!spec.own_turn_only
                        || self.is_active_seat(actor)
                        || self.window.is_active(actor))
                    && (!spec.exiled_this_turn
                        || (card.zone == ObjectZone::Exile
                            && card.object >= self.turn_start_incarnation))
                    && self.zone_cast_max_mv_ok(
                        spec.max_mv.as_deref(),
                        Some(card),
                        actor,
                        ObjectId::SENTINEL,
                        evaluated,
                    )
                    && self.matches_zone_play_filter(
                        spec.lands_allowed,
                        *spec.filter,
                        card,
                        actor,
                        None,
                        evaluated,
                    ) =>
                {
                    return None;
                }
                _ => {}
            }
        }
        for active in &self.temporary_rules {
            let temp_controlled = active.controller == actor;
            let Some(ability) = self.active_temporary_static(active, evaluated) else {
                continue;
            };
            match ability {
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::PlayLibraryTop(matching),
                    ..
                } if temp_controlled
                    && own_library
                    && self.matches_library_top_permission(*matching, card, None) =>
                {
                    return None;
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::PlayLibraryTopMatching {
                            lands_allowed,
                            filter,
                        },
                    ..
                } if temp_controlled
                    && own_library
                    && self.matches_zone_play_filter(
                        *lands_allowed,
                        **filter,
                        card,
                        actor,
                        active.source_object,
                        evaluated,
                    ) =>
                {
                    return None;
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::PlayLibraryTopFiltered {
                            lands_allowed,
                            filter,
                            once_each_turn: false,
                            own_turn_only,
                        },
                    ..
                } if temp_controlled
                    && own_library
                    && (!*own_turn_only
                        || self.is_active_seat(actor)
                        || self.window.is_active(actor))
                    && self.matches_zone_play_filter(
                        *lands_allowed,
                        **filter,
                        card,
                        actor,
                        active.source_object,
                        evaluated,
                    ) =>
                {
                    return None;
                }
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    ..
                } if ((spec.any_zone_owner && (spec.any_player || temp_controlled))
                    || (spec.bound_zone_owner
                        && temp_controlled
                        && active.resolved_players.contains(&lib_owner))
                    || (!spec.bound_zone_owner && temp_controlled && own_library))
                    && !spec.once_each_turn
                    && !spec.plot_from_zone
                    && !spec.grant_plot_equal_to_mana_cost
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::LibraryTop)
                    && (!spec.own_turn_only
                        || self.is_active_seat(actor)
                        || self.window.is_active(actor))
                    && (!spec.linked_to_source
                        || active
                            .source_object
                            .is_some_and(|src| self.is_linked_exile_of(src, card.object)))
                    && (!spec.exiled_this_turn
                        || (card.zone == ObjectZone::Exile
                            && card.object >= self.turn_start_incarnation))
                    && self.zone_cast_max_mv_ok(
                        spec.max_mv.as_deref(),
                        Some(card),
                        actor,
                        active.source_object.unwrap_or(ObjectId::SENTINEL),
                        evaluated,
                    )
                    && self.matches_zone_play_filter(
                        spec.lands_allowed,
                        *spec.filter,
                        card,
                        actor,
                        active.source_object,
                        evaluated,
                    ) =>
                {
                    return None;
                }
                _ => {}
            }
        }
        once_candidate
    }

    /// True if `owner`'s hand is continuously revealed to `viewer` under an active static effect
    /// (for example Telepathy, Revelation, Wandering Eye).
    pub fn hand_revealed_to(
        &self,
        evaluated: &EvaluatedCharacteristics,
        owner: SeatId,
        viewer: SeatId,
    ) -> bool {
        if owner == viewer {
            return true;
        }
        if self.temporary_rules.iter().any(|active| {
            !active.consumed
                && matches!(
                    active.rule,
                    crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                        kind: crate::program::TempPlayerRestrictionKind::PlaysWithHandRevealed,
                        ..
                    }
                )
                && active.resolved_players.contains(&owner)
        }) {
            return true;
        }
        evaluated.objects.values().any(|source| {
            source.zone == ObjectZone::Battlefield
                && source.has_battlefield_rule(|rule| match rule {
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            crate::characteristics::CastPermissionRule::RevealHands { scope },
                        ..
                    } => match scope {
                        crate::program::PlayerRelation::AnyParticipant => true,
                        crate::program::PlayerRelation::Opponent => {
                            source.controller.is_some_and(|ctrl| {
                                self.opponents_of(ctrl)
                                    .is_ok_and(|opps| opps.contains(&owner))
                            })
                        }
                        crate::program::PlayerRelation::OtherPlayer => {
                            source.controller.is_some_and(|ctrl| ctrl != owner)
                        }
                        crate::program::PlayerRelation::Controller => {
                            source.controller == Some(owner)
                        }
                    },
                    _ => false,
                })
        })
    }

    pub(super) fn library_play_permitted(
        &self,
        id: ObjectId,
        actor: SeatId,
    ) -> Result<bool, EffectError> {
        let Some(ObjectZone::Library(lib_owner)) =
            self.window.cards().get(id).map(GameObject::zone)
        else {
            return Ok(false);
        };
        if self.window.cards().library(lib_owner).first() != Some(&id) {
            return Ok(false);
        }
        Ok(self
            .library_top_access(&self.evaluated_characteristics()?, lib_owner, actor)
            .playable)
    }

    /// Verify graveyard turn-history predicates on a [`ZoneCastPermissionSpec`] (`from_library_this_turn`,
    /// `milled_this_turn`, `put_into_gy_this_turn_non_bf`).
    pub(super) fn zone_cast_gy_history_ok(
        &self,
        spec: &crate::characteristics::ZoneCastPermissionSpec,
        object: ObjectId,
    ) -> bool {
        (!spec.from_library_this_turn
            || self
                .characteristics
                .put_into_gy_from_library_this_turn
                .contains(&object))
            && (!spec.milled_this_turn || self.characteristics.milled_this_turn.contains(&object))
            && (!spec.put_into_gy_this_turn_non_bf
                || (self.characteristics.put_into_gy_this_turn.contains(&object)
                    && !self.characteristics.died_this_turn.contains(&object)))
    }

    /// Check `CastPermissionRule::ZoneCastExt` land play permissions across all supported zones
    /// (`Hand`, `Graveyard`, `Exile`, `LibraryTop`, `Command`).
    /// Returns `(allowed, consumed_once)` where `consumed_once` is set when only a `once_each_turn`
    /// battlefield permission allowed the land play.
    pub(super) fn zone_cast_ext_land_play_grant(
        &self,
        id: ObjectId,
        actor: SeatId,
    ) -> Result<LandPlayExtGrant, EffectError> {
        let Some(card) = self.window.cards().get(id) else {
            return Ok((false, None));
        };
        let evaluated = self.evaluated_characteristics()?;
        let Some(view) = evaluated.get(id).filter(|v| v.has_type(CardType::Land)) else {
            return Ok((false, None));
        };
        let is_library_top = matches!(
            card.zone(),
            ObjectZone::Library(owner) if self.window.cards().library(owner).first() == Some(&id)
        );
        let mut unlimited = false;
        let mut once_candidate: Option<(ObjectId, crate::characteristics::StaticAbilityId, bool)> =
            None;
        let mut consider = |rule: &crate::characteristics::StaticContinuousAbility,
                            rule_ctrl: SeatId,
                            rule_source: Option<ObjectId>| {
            let crate::characteristics::StaticContinuousAbility::CastPermission {
                id: ability_id,
                permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
            } = rule
            else {
                return;
            };
            if !spec.lands_allowed
                || spec.plot_from_zone
                || spec.grant_plot_equal_to_mana_cost
                || (!spec.any_player && rule_ctrl != actor)
            {
                return;
            }
            let zone_ok = spec.zones.iter().any(|z| match z {
                crate::characteristics::CastPermissionZone::Hand => {
                    card.zone() == ObjectZone::Hand(actor)
                }
                crate::characteristics::CastPermissionZone::Graveyard => {
                    matches!(card.zone(), ObjectZone::Graveyard(_))
                        && (spec.any_zone_owner
                            || self.in_own_or_shared_graveyard(card.zone(), actor))
                        && self.zone_cast_gy_history_ok(spec, id)
                }
                crate::characteristics::CastPermissionZone::Exile => {
                    card.zone() == ObjectZone::Exile
                }
                crate::characteristics::CastPermissionZone::LibraryTop => {
                    is_library_top
                        && (spec.any_zone_owner || card.zone() == ObjectZone::Library(actor))
                }
                crate::characteristics::CastPermissionZone::Command => {
                    card.zone() == ObjectZone::Command
                }
                crate::characteristics::CastPermissionZone::OutsideTheGame => {
                    matches!(card.zone(), ObjectZone::OutsideTheGame(_))
                        && spec.supports_outside_the_game_modifiers()
                }
            });
            if !zone_ok {
                return;
            }
            if spec.own_turn_only && !(self.is_active_seat(actor) || self.window.is_active(actor)) {
                return;
            }
            if !self.zone_cast_max_mv_ok(
                spec.max_mv.as_deref(),
                Some(view),
                actor,
                rule_source.unwrap_or(ObjectId::SENTINEL),
                &evaluated,
            ) {
                return;
            }
            if spec.once_each_turn
                && let Some(src_obj) = rule_source
                && self.source_cast_uses.contains(&(src_obj, *ability_id))
            {
                return;
            }
            if spec.per_permanent_type_each_turn
                && let Some(src_obj) = rule_source
                && self
                    .source_cast_type_uses
                    .get(&(src_obj, *ability_id))
                    .is_some_and(|used| used.contains(&CardType::Land))
            {
                return;
            }
            if spec.linked_to_source
                && !rule_source
                    .is_some_and(|src_obj| self.is_linked_exile_of_for_player(src_obj, id, actor))
            {
                return;
            }
            if spec.exiled_this_turn
                && (card.zone() != ObjectZone::Exile || id < self.turn_start_incarnation)
            {
                return;
            }
            if !self.matches_zone_play_filter(
                true,
                *spec.filter,
                view,
                if spec.any_player { actor } else { rule_ctrl },
                rule_source,
                &evaluated,
            ) {
                return;
            }
            if spec.per_permanent_type_each_turn {
                if let Some(src_obj) = rule_source
                    && once_candidate.is_none()
                {
                    once_candidate = Some((src_obj, *ability_id, true));
                }
            } else if spec.once_each_turn {
                if let Some(src_obj) = rule_source
                    && once_candidate.is_none()
                {
                    once_candidate = Some((src_obj, *ability_id, false));
                }
            } else {
                unlimited = true;
            }
        };
        for active in &self.temporary_rules {
            if active.consumed {
                continue;
            }
            if let crate::program::TemporaryRuleKind::ZoneCastPermission {
                zone,
                filter,
                cast_only: false,
                once: false,
                ..
            } = &active.rule
                && active.resolved_players.contains(&actor)
            {
                let zone_ok = match zone {
                    crate::program::SourceZoneFilter::TargetPlayerHand => matches!(active.target,
                        Some(TargetRef::Player(seat)) if card.zone() == ObjectZone::Hand(seat)
                    ),
                    crate::program::SourceZoneFilter::OpponentHand => {
                        matches!(card.zone(), ObjectZone::Hand(owner) if self.characteristics.is_opponent_of(self.window.participants(), actor, owner))
                    }
                    _ => false,
                };
                if zone_ok
                    && filter.is_none_or(|f| {
                        self.matches_zone_play_filter(
                            true,
                            f,
                            view,
                            active.controller,
                            active.source_object,
                            &evaluated,
                        )
                    })
                {
                    return Ok((true, None));
                }
            }
            if active.controller != actor {
                continue;
            }
            if let Some(ability) = self.active_temporary_static(active, &evaluated) {
                consider(ability, active.controller, active.source_object);
            }
        }
        for (seat, ability) in &evaluated.emblem_rules {
            consider(ability, *seat, None);
        }
        for source in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield && p.controller == Some(actor))
        {
            for ability in source
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
            {
                if source.abilities.continuous != Some(ability.id())
                    && !source
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id())
                {
                    continue;
                }
                consider(ability, actor, Some(source.object));
            }
        }
        let allowed = unlimited || once_candidate.is_some();
        let consumed_once = (!unlimited).then_some(once_candidate).flatten();
        Ok((allowed, consumed_once))
    }

    pub(super) fn exile_land_play_permitted(
        &self,
        id: ObjectId,
        actor: SeatId,
    ) -> Result<bool, EffectError> {
        let Some(card) = self.window.cards().get(id) else {
            return Ok(false);
        };
        if card.zone() != ObjectZone::Exile {
            return Ok(false);
        }
        if self.zone_cast_ext_land_play_grant(id, actor)?.0 {
            return Ok(true);
        }
        let evaluated = self.evaluated_characteristics()?;
        let Some(view) = evaluated.get(id).filter(|view| {
            view.has_type(CardType::Land)
                || self
                    .copiable_program(id)
                    .and_then(|p| p.modal_back.as_deref())
                    .is_some_and(|back| back.has_type(CardType::Land))
        }) else {
            return Ok(false);
        };
        if self.temporary_rules.iter().any(|active| {
            if active.consumed {
                return false;
            }
            if let crate::program::TemporaryRuleKind::ZoneCastPermission {
                zone,
                filter,
                cast_only: false,
                ..
            } = &active.rule
                && active.resolved_players.contains(&actor)
            {
                let zone_ok = match zone {
                    crate::program::SourceZoneFilter::Exile => true,
                    crate::program::SourceZoneFilter::OpponentExile => self
                        .characteristics
                        .is_opponent_of(self.window.participants(), actor, card.owner()),
                    crate::program::SourceZoneFilter::LinkedExile => active
                        .source_object
                        .is_some_and(|src| self.is_linked_exile_of(src, id)),
                    _ => false,
                };
                return zone_ok
                    && filter.is_none_or(|f| {
                        self.matches_zone_play_filter(
                            true,
                            f,
                            view,
                            active.controller,
                            active.source_object,
                            &evaluated,
                        )
                    });
            }
            active.controller == actor
                && self
                    .active_temporary_static(active, &evaluated)
                    .is_some_and(|ability| match ability {
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::ExileMatchingExt {
                                    filter,
                                    linked_to_source,
                                    lands_allowed: true,
                                    own_turn_only,
                                    ..
                                },
                            ..
                        } => {
                            (!*own_turn_only
                                || self.is_active_seat(actor)
                                || self.window.is_active(actor))
                                && (!*linked_to_source
                                    || active
                                        .source_object
                                        .is_some_and(|src| self.is_linked_exile_of(src, id)))
                                && self.matches_zone_play_filter(
                                    true,
                                    **filter,
                                    view,
                                    actor,
                                    active.source_object,
                                    &evaluated,
                                )
                        }
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                            ..
                        } => {
                            spec.lands_allowed
                                && spec
                                    .zones
                                    .contains(&crate::characteristics::CastPermissionZone::Exile)
                                && (!spec.own_turn_only
                                    || self.is_active_seat(actor)
                                    || self.window.is_active(actor))
                                && (!spec.exiled_this_turn || id >= self.turn_start_incarnation)
                                && (!spec.linked_to_source
                                    || active
                                        .source_object
                                        .is_some_and(|src| self.is_linked_exile_of(src, id)))
                                && spec
                                    .exiled_with_source_named
                                    .as_deref()
                                    .is_none_or(|name| self.was_exiled_by_source_named(id, name))
                                && self.zone_cast_max_mv_ok(
                                    spec.max_mv.as_deref(),
                                    Some(view),
                                    actor,
                                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                                    &evaluated,
                                )
                                && self.matches_zone_play_filter(
                                    true,
                                    *spec.filter,
                                    view,
                                    actor,
                                    active.source_object,
                                    &evaluated,
                                )
                        }
                        _ => false,
                    })
        }) {
            return Ok(true);
        }
        if evaluated.emblem_rules.iter().any(|(seat, ability)| {
            *seat == actor
                && match ability {
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            crate::characteristics::CastPermissionRule::ExileMatchingExt {
                                filter,
                                linked_to_source: false,
                                lands_allowed: true,
                                own_turn_only,
                                ..
                            },
                        ..
                    } => {
                        (!*own_turn_only
                            || self.is_active_seat(actor)
                            || self.window.is_active(actor))
                            && self.matches_zone_play_filter(
                                true, **filter, view, actor, None, &evaluated,
                            )
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                        ..
                    } => {
                        spec.lands_allowed
                            && !spec.linked_to_source
                            && spec
                                .zones
                                .contains(&crate::characteristics::CastPermissionZone::Exile)
                            && (!spec.own_turn_only
                                || self.is_active_seat(actor)
                                || self.window.is_active(actor))
                            && (!spec.exiled_this_turn || id >= self.turn_start_incarnation)
                            && spec
                                .exiled_with_source_named
                                .as_deref()
                                .is_none_or(|name| self.was_exiled_by_source_named(id, name))
                            && self.zone_cast_max_mv_ok(
                                spec.max_mv.as_deref(),
                                Some(view),
                                actor,
                                ObjectId::SENTINEL,
                                &evaluated,
                            )
                            && self.matches_zone_play_filter(
                                true,
                                *spec.filter,
                                view,
                                actor,
                                None,
                                &evaluated,
                            )
                    }
                    _ => false,
                }
        }) {
            return Ok(true);
        }
        Ok(evaluated.objects.values().any(|source| {
            source.zone == ObjectZone::Battlefield
                && source.has_battlefield_rule(|rule| match rule {
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id: ability_id,
                        permission:
                            crate::characteristics::CastPermissionRule::ExileMatchingExt {
                                filter,
                                linked_to_source,
                                lands_allowed: true,
                                once_each_turn,
                                own_turn_only,
                                ..
                            },
                    } => {
                        source.controller == Some(actor)
                            && (!*own_turn_only
                                || self.is_active_seat(actor)
                                || self.window.is_active(actor))
                            && (!*once_each_turn
                                || !self
                                    .source_cast_uses
                                    .contains(&(source.object, *ability_id)))
                            && (!*linked_to_source || self.is_linked_exile_of(source.object, id))
                            && self.matches_zone_play_filter(
                                true,
                                **filter,
                                view,
                                actor,
                                Some(source.object),
                                &evaluated,
                            )
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id: ability_id,
                        permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    } => {
                        (source.controller == Some(actor) || spec.any_player)
                            && spec.lands_allowed
                            && spec
                                .zones
                                .contains(&crate::characteristics::CastPermissionZone::Exile)
                            && (!spec.own_turn_only
                                || self.is_active_seat(actor)
                                || self.window.is_active(actor))
                            && (!spec.once_each_turn
                                || !self
                                    .source_cast_uses
                                    .contains(&(source.object, *ability_id)))
                            && (!spec.exiled_this_turn || id >= self.turn_start_incarnation)
                            && (!spec.linked_to_source
                                || self.is_linked_exile_of_for_player(source.object, id, actor))
                            && spec
                                .exiled_with_source_named
                                .as_deref()
                                .is_none_or(|name| self.was_exiled_by_source_named(id, name))
                            && self.zone_cast_max_mv_ok(
                                spec.max_mv.as_deref(),
                                Some(view),
                                actor,
                                source.object,
                                &evaluated,
                            )
                            && self.matches_zone_play_filter(
                                true,
                                *spec.filter,
                                view,
                                actor,
                                Some(source.object),
                                &evaluated,
                            )
                    }
                    _ => false,
                })
        }))
    }

    pub(super) fn static_exile_cast_grant(
        &self,
        spell: ObjectId,
        actor: SeatId,
        current: &EvaluatedCharacteristics,
    ) -> StaticExileCastGrant {
        if !self
            .window
            .cards()
            .get(spell)
            .is_some_and(|card| card.zone() == ObjectZone::Exile)
        {
            return StaticExileCastGrant::default();
        }
        let Some(spell_view) = current.get(spell) else {
            return StaticExileCastGrant::default();
        };
        let mut unlimited_allowed = false;
        let mut unlimited_free = false;
        let mut unlimited_any_color = false;
        let mut unlimited_any_type = false;
        let mut once_candidate: Option<(
            ObjectId,
            crate::characteristics::StaticAbilityId,
            bool,
            bool,
            bool,
        )> = None;
        let excluded = BTreeSet::new();
        for permanent in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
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
                let matched = match ab {
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id,
                        permission:
                            crate::characteristics::CastPermissionRule::ExileMatching {
                                filter,
                                linked_to_source,
                                free,
                                any_color,
                            },
                    } if controlled_by_actor => Some((
                        *id,
                        **filter,
                        *linked_to_source,
                        *free,
                        *any_color,
                        false,
                        false,
                        false,
                        false,
                        None,
                        None,
                    )),
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id,
                        permission:
                            crate::characteristics::CastPermissionRule::ExileMatchingExt {
                                filter,
                                linked_to_source,
                                free,
                                any_color,
                                once_each_turn,
                                own_turn_only,
                                ..
                            },
                    } if controlled_by_actor => Some((
                        *id,
                        **filter,
                        *linked_to_source,
                        *free,
                        *any_color,
                        false,
                        *once_each_turn,
                        *own_turn_only,
                        false,
                        None,
                        None,
                    )),
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id,
                        permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    } if (controlled_by_actor || spec.any_player)
                        && spec
                            .zones
                            .contains(&crate::characteristics::CastPermissionZone::Exile) =>
                    {
                        Some((
                            *id,
                            *spec.filter,
                            spec.linked_to_source,
                            spec.without_paying_mana_cost,
                            spec.spend_mana_as_any_color,
                            spec.any_type,
                            spec.once_each_turn,
                            spec.own_turn_only,
                            spec.exiled_this_turn,
                            spec.max_mv.as_deref(),
                            spec.exiled_with_source_named.as_deref(),
                        ))
                    }
                    _ => None,
                };
                let Some((
                    ability_id,
                    filter,
                    linked_to_source,
                    free,
                    any_color,
                    any_type,
                    once_each_turn,
                    own_turn_only,
                    exiled_this_turn,
                    max_mv,
                    exiled_with_source_named,
                )) = matched
                else {
                    continue;
                };
                if own_turn_only && !(self.is_active_seat(actor) || self.window.is_active(actor)) {
                    continue;
                }
                if linked_to_source
                    && !self.is_linked_exile_of_for_player(permanent.object, spell, actor)
                {
                    continue;
                }
                if let Some(name) = exiled_with_source_named
                    && !self.was_exiled_by_source_named(spell, name)
                {
                    continue;
                }
                if exiled_this_turn && spell < self.turn_start_incarnation {
                    continue;
                }
                if !self.zone_cast_max_mv_ok(
                    max_mv,
                    Some(spell_view),
                    actor,
                    permanent.object,
                    current,
                ) {
                    continue;
                }
                if !self.matches_object_filter(
                    filter,
                    spell_view,
                    actor,
                    Some(permanent.object),
                    &excluded,
                    current,
                ) {
                    continue;
                }
                if once_each_turn {
                    if !self
                        .source_cast_uses
                        .contains(&(permanent.object, ability_id))
                        && once_candidate.is_none()
                    {
                        once_candidate =
                            Some((permanent.object, ability_id, free, any_color, any_type));
                    }
                } else {
                    unlimited_allowed = true;
                    unlimited_free |= free;
                    unlimited_any_color |= any_color;
                    unlimited_any_type |= any_type;
                }
            }
        }
        for (seat, ab) in &current.emblem_rules {
            if *seat != actor {
                continue;
            }
            let matched = match ab {
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::ExileMatching {
                            filter,
                            linked_to_source: false,
                            free,
                            any_color,
                        },
                    ..
                } => Some((**filter, *free, *any_color, false, false, false, None, None)),
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::ExileMatchingExt {
                            filter,
                            linked_to_source: false,
                            free,
                            any_color,
                            own_turn_only,
                            ..
                        },
                    ..
                } => Some((
                    **filter,
                    *free,
                    *any_color,
                    false,
                    *own_turn_only,
                    false,
                    None,
                    None,
                )),
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    ..
                } if !spec.linked_to_source
                    && spec
                        .zones
                        .contains(&crate::characteristics::CastPermissionZone::Exile) =>
                {
                    Some((
                        *spec.filter,
                        spec.without_paying_mana_cost,
                        spec.spend_mana_as_any_color,
                        spec.any_type,
                        spec.own_turn_only,
                        spec.exiled_this_turn,
                        spec.max_mv.as_deref(),
                        spec.exiled_with_source_named.as_deref(),
                    ))
                }
                _ => None,
            };
            if let Some((
                filter,
                free,
                any_color,
                any_type,
                own_turn_only,
                exiled_this_turn,
                max_mv,
                exiled_with_source_named,
            )) = matched
                && (!own_turn_only || self.is_active_seat(actor) || self.window.is_active(actor))
                && (!exiled_this_turn || spell >= self.turn_start_incarnation)
                && exiled_with_source_named
                    .is_none_or(|name| self.was_exiled_by_source_named(spell, name))
                && self.zone_cast_max_mv_ok(
                    max_mv,
                    Some(spell_view),
                    actor,
                    ObjectId::SENTINEL,
                    current,
                )
                && self.matches_object_filter(filter, spell_view, actor, None, &excluded, current)
            {
                unlimited_allowed = true;
                unlimited_free |= free;
                unlimited_any_color |= any_color;
                unlimited_any_type |= any_type;
            }
        }
        for active in &self.temporary_rules {
            if active.controller != actor {
                continue;
            }
            let Some(ab) = self.active_temporary_static(active, current) else {
                continue;
            };
            let matched = match ab {
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::ExileMatching {
                            filter,
                            linked_to_source,
                            free,
                            any_color,
                        },
                    ..
                } => Some((
                    **filter,
                    *linked_to_source,
                    *free,
                    *any_color,
                    false,
                    false,
                    false,
                    None,
                    None,
                )),
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::ExileMatchingExt {
                            filter,
                            linked_to_source,
                            free,
                            any_color,
                            own_turn_only,
                            ..
                        },
                    ..
                } => Some((
                    **filter,
                    *linked_to_source,
                    *free,
                    *any_color,
                    false,
                    *own_turn_only,
                    false,
                    None,
                    None,
                )),
                crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission: crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                    ..
                } if spec
                    .zones
                    .contains(&crate::characteristics::CastPermissionZone::Exile) =>
                {
                    Some((
                        *spec.filter,
                        spec.linked_to_source,
                        spec.without_paying_mana_cost,
                        spec.spend_mana_as_any_color,
                        spec.any_type,
                        spec.own_turn_only,
                        spec.exiled_this_turn,
                        spec.max_mv.as_deref(),
                        spec.exiled_with_source_named.as_deref(),
                    ))
                }
                _ => None,
            };
            if let Some((
                filter,
                linked_to_source,
                free,
                any_color,
                any_type,
                own_turn_only,
                exiled_this_turn,
                max_mv,
                exiled_with_source_named,
            )) = matched
                && (!own_turn_only || self.is_active_seat(actor) || self.window.is_active(actor))
                && (!exiled_this_turn || spell >= self.turn_start_incarnation)
                && (!linked_to_source
                    || active
                        .source_object
                        .is_some_and(|src| self.is_linked_exile_of(src, spell)))
                && exiled_with_source_named
                    .is_none_or(|name| self.was_exiled_by_source_named(spell, name))
                && self.zone_cast_max_mv_ok(
                    max_mv,
                    Some(spell_view),
                    actor,
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    current,
                )
                && self.matches_object_filter(
                    filter,
                    spell_view,
                    actor,
                    active.source_object,
                    &excluded,
                    current,
                )
            {
                unlimited_allowed = true;
                unlimited_free |= free;
                unlimited_any_color |= any_color;
                unlimited_any_type |= any_type;
            }
        }
        let allowed = unlimited_allowed || once_candidate.is_some();
        let free = unlimited_free || (!unlimited_allowed && once_candidate.is_some_and(|c| c.2));
        let any_color =
            unlimited_any_color || (!unlimited_allowed && once_candidate.is_some_and(|c| c.3));
        let any_type =
            unlimited_any_type || (!unlimited_allowed && once_candidate.is_some_and(|c| c.4));
        let consumed_once = once_candidate
            .and_then(|(src, ab_id, _, _, _)| (!unlimited_allowed).then_some((src, ab_id)));
        StaticExileCastGrant {
            allowed,
            free,
            any_color,
            any_type,
            consumed_once,
        }
    }

    pub(crate) fn record_exiled_by_source_name(
        &mut self,
        exiled_id: ObjectId,
        source_id: Option<ObjectId>,
        entry_id: Option<StackEntryId>,
    ) {
        let evaluated = self.evaluated_characteristics().ok();
        let names: Vec<String> = source_id
            .and_then(|src| {
                evaluated
                    .as_ref()
                    .and_then(|ev| ev.get(src))
                    .map(|o| {
                        o.current_names
                            .iter()
                            .map(|n| n.as_str().to_owned())
                            .collect::<Vec<_>>()
                    })
                    .filter(|v| !v.is_empty())
                    .or_else(|| {
                        self.copiable_program(src)
                            .map(|p| p.names.iter().map(|n| n.as_str().to_owned()).collect())
                    })
            })
            .filter(|v| !v.is_empty())
            .or_else(|| {
                entry_id.and_then(|eid| match self.payloads.get(&eid) {
                    Some(StackPayload::Instructions(payload)) => {
                        payload.source_lki.as_ref().map(|lki| {
                            lki.current_names
                                .iter()
                                .map(|n| n.as_str().to_owned())
                                .collect()
                        })
                    }
                    _ => None,
                })
            })
            .unwrap_or_default();
        if !names.is_empty() {
            let entry = self
                .characteristics
                .exiled_by_source_names
                .entry(exiled_id)
                .or_default();
            for name in names {
                if !entry
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&name))
                {
                    entry.push(name);
                }
            }
        }
    }

    pub(crate) fn was_exiled_by_source_named(&self, exiled_id: ObjectId, expected: &str) -> bool {
        self.characteristics
            .exiled_by_source_names
            .get(&exiled_id)
            .is_some_and(|names| names.iter().any(|n| n.eq_ignore_ascii_case(expected)))
    }

    pub(super) fn graveyard_land_play_permitted(
        &self,
        id: ObjectId,
        actor: SeatId,
    ) -> Result<bool, EffectError> {
        let Some(card) = self.window.cards().get(id) else {
            return Ok(false);
        };
        if card.zone() == ObjectZone::Exile {
            return self.exile_land_play_permitted(id, actor);
        }
        if self.zone_cast_ext_land_play_grant(id, actor)?.0 {
            return Ok(true);
        }
        if !self.in_own_or_shared_graveyard(card.zone(), actor) {
            return Ok(false);
        }
        let evaluated = self.evaluated_characteristics()?;
        let Some(view) = evaluated.get(id).filter(|view| {
            view.has_type(CardType::Land)
                || self
                    .copiable_program(id)
                    .and_then(|p| p.modal_back.as_deref())
                    .is_some_and(|back| back.has_type(CardType::Land))
        }) else {
            return Ok(false);
        };
        if self.card_play_permissions.iter().any(|grant| {
            self.card_play_permission_active(grant)
                && grant.zone == super::CardPlayZone::Graveyard
                && grant.object == id
                && grant.player == actor
                && !grant.cast_only
        }) {
            return Ok(true);
        }
        if matches!(
            view.printed_text.conditional_cost,
            Some(crate::program::ConditionalCastCost::Mayhem(_))
        ) && self
            .cast_history
            .as_ref()
            .and_then(|history| history.discarded.get(&id))
            .copied()
            == Some(actor)
        {
            return Ok(true);
        }
        if self.temporary_rules.iter().any(|active| {
            if active.consumed {
                return false;
            }
            if let crate::program::TemporaryRuleKind::ZoneCastPermission {
                zone:
                    crate::program::SourceZoneFilter::Graveyard
                    | crate::program::SourceZoneFilter::AnyGraveyard,
                cast_only: false,
                filter,
                ..
            } = &active.rule
                && active.resolved_players.contains(&actor)
            {
                return filter.is_none_or(|f| {
                    self.matches_object_filter(
                        f,
                        view,
                        active.controller,
                        None,
                        &BTreeSet::new(),
                        &evaluated,
                    )
                });
            }
            active.controller == actor
                && self
                    .active_temporary_static(active, &evaluated)
                    .is_some_and(|ability| match ability {
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::GraveyardLandPlay,
                            ..
                        } => true,
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::GraveyardMatching {
                                    lands_allowed: true,
                                    filter,
                                    ..
                                },
                            ..
                        } => self.matches_zone_play_filter(
                            true,
                            **filter,
                            view,
                            actor,
                            active.source_object,
                            &evaluated,
                        ),
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::GraveyardMatchingOwnTurn {
                                    lands_allowed: true,
                                    filter,
                                    ..
                                },
                            ..
                        } => {
                            (self.is_active_seat(actor) || self.window.is_active(actor))
                                && self.matches_zone_play_filter(
                                    true,
                                    **filter,
                                    view,
                                    actor,
                                    active.source_object,
                                    &evaluated,
                                )
                        }
                        _ => false,
                    })
        }) {
            return Ok(true);
        }
        if evaluated.emblem_rules.iter().any(|(seat, ability)| {
            *seat == actor
                && match ability {
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission: crate::characteristics::CastPermissionRule::GraveyardLandPlay,
                        ..
                    } => true,
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            crate::characteristics::CastPermissionRule::GraveyardMatching {
                                lands_allowed: true,
                                filter,
                                ..
                            },
                        ..
                    } => {
                        self.matches_zone_play_filter(true, **filter, view, actor, None, &evaluated)
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            crate::characteristics::CastPermissionRule::GraveyardMatchingOwnTurn {
                                lands_allowed: true,
                                filter,
                                ..
                            },
                        ..
                    } => {
                        (self.is_active_seat(actor) || self.window.is_active(actor))
                            && self.matches_zone_play_filter(
                                true, **filter, view, actor, None, &evaluated,
                            )
                    }
                    _ => false,
                }
        }) {
            return Ok(true);
        }
        Ok(evaluated.objects.values().any(|source| {
            source.zone == ObjectZone::Battlefield
                && source.controller == Some(actor)
                && source.has_battlefield_rule(|rule| match rule {
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        permission: crate::characteristics::CastPermissionRule::GraveyardLandPlay,
                        ..
                    } => true,
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id: ability_id,
                        permission:
                            crate::characteristics::CastPermissionRule::GraveyardMatching {
                                lands_allowed: true,
                                filter,
                                once_each_turn,
                            },
                    } => {
                        (!*once_each_turn
                            || !self
                                .source_cast_uses
                                .contains(&(source.object, *ability_id)))
                            && self.matches_zone_play_filter(
                                true,
                                **filter,
                                view,
                                actor,
                                Some(source.object),
                                &evaluated,
                            )
                    }
                    crate::characteristics::StaticContinuousAbility::CastPermission {
                        id: ability_id,
                        permission:
                            crate::characteristics::CastPermissionRule::GraveyardMatchingOwnTurn {
                                lands_allowed: true,
                                filter,
                                once_each_turn,
                            },
                    } => {
                        (self.is_active_seat(actor) || self.window.is_active(actor))
                            && (!*once_each_turn
                                || !self
                                    .source_cast_uses
                                    .contains(&(source.object, *ability_id)))
                            && self.matches_zone_play_filter(
                                true,
                                **filter,
                                view,
                                actor,
                                Some(source.object),
                                &evaluated,
                            )
                    }
                    _ => false,
                })
        }))
    }
}
