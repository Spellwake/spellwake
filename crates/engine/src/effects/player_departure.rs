//! CR 800.4a cleanup at the cut where a multiplayer loss takes effect.
use super::*;
use crate::occurrence::{EventCause, PlayerLossReason, RulesOccurrence, ZoneReason};

impl EffectWindow {
    pub(crate) fn concede_with_continuation(
        &mut self,
        before_departure: &Self,
        player: SeatId,
        issued: Option<&EffectDecision>,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if self.has_pending_cost_or_linked()
            || self.has_deferred_payment()
            || self.draw_replacement.is_some()
            || !self.state_based_losses.is_empty()
        {
            return Err(EffectError::WrongPhase);
        }
        let admitted = match (&self.pending_work, self.window.phase()) {
            (
                None,
                WindowPhase::Opening
                | WindowPhase::Priority(PriorityPhase::Ready { .. })
                | WindowPhase::StepEnded,
            ) => true,
            (Some(PendingWork::Checks(_)), _) => self.check_departure_admitted(issued, turn)?,
            (Some(PendingWork::Combat(_)), WindowPhase::TurnWork) => {
                self.combat_declaration_departure_admitted(issued)
            }
            (Some(PendingWork::Damage(_)), _) => self.damage_departure_admitted(issued)?,
            (Some(PendingWork::LibraryTop(_)), WindowPhase::Resolving(_)) => {
                self.library_departure_admitted(issued)?
            }
            (Some(PendingWork::ResolutionSelection(_)), WindowPhase::Resolving(_)) => {
                self.hand_selection_departure_admitted(issued)
            }
            (Some(PendingWork::ManaColor(work)), _) => {
                matches!(&work.parent, ManaParent::Priority | ManaParent::Payment(_))
            }
            (
                Some(
                    PendingWork::Resolution(_)
                    | PendingWork::OptionalEffect(_)
                    | PendingWork::ResolutionPayment(_),
                ),
                WindowPhase::Resolving(_),
            ) => issued.is_some(),
            _ => false,
        };
        if !admitted {
            return Err(EffectError::WrongPhase);
        }
        self.revision = self.next_revision(self.revision)?;
        let before = self.rules_snapshot(turn)?;
        self.emit_from(
            EventCause::PlayerDeparture,
            &before,
            turn,
            append,
            |_, _, _| {
                Ok(vec![RulesOccurrence::PlayerLost {
                    player,
                    reasons: [PlayerLossReason::Conceded].into(),
                }])
            },
        )?;
        self.apply_player_departures(&[player].into(), turn, append)?;
        if matches!(self.pending_work, Some(PendingWork::Checks(_))) {
            self.refresh_checks_after_departure(before_departure, turn, append)?;
        } else if matches!(self.pending_work, Some(PendingWork::LibraryTop(_))) {
            self.refresh_library_top_after_departure()?;
        } else if matches!(self.pending_work, Some(PendingWork::ResolutionSelection(_))) {
            self.refresh_hand_selection_after_departure()?;
        } else if matches!(self.pending_work, Some(PendingWork::Damage(_))) {
            self.refresh_damage_after_departure()?;
        }
        self.refresh_resolution_choices_after_departure(append)?;
        Ok(())
    }

    /// Resume the preserved executor owner before the root looks for a fresh priority action.
    pub(crate) fn progress_departure_continuation(
        &self,
        turn: Option<&TurnScheduler>,
    ) -> Result<Option<RuleProgress>, EffectError> {
        let checks = CheckJournal::default();
        let append = RulesJournal::default();
        match &self.pending_work {
            Some(PendingWork::Checks(_)) => {
                self.clone().progress_checks(checks, append, turn).map(Some)
            }
            Some(PendingWork::Combat(_)) => self
                .clone()
                .progress_combat_declaration_after_departure(turn.ok_or(EffectError::WrongPhase)?)
                .map(Some),
            Some(
                PendingWork::Resolution(_)
                | PendingWork::ManaColor(_)
                | PendingWork::LibraryTop(_)
                | PendingWork::ResolutionSelection(_)
                | PendingWork::Damage(_),
            ) => self
                .clone()
                .progress_rules(
                    DamageJournal::default(),
                    Vec::new(),
                    Vec::new(),
                    DrawJournal::default(),
                    append,
                )
                .map(Some),
            _ => Ok(None),
        }
    }

    /// Apply one simultaneous departure with at least two surviving participants.
    /// The enclosing transaction has already emitted the losses while the table was intact.
    pub(crate) fn apply_player_departures(
        &mut self,
        players: &BTreeSet<SeatId>,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if let Some(kingdoms) = self.kingdoms.as_mut() {
            kingdoms.reveal_departures(players);
        }
        let before = self.rules_snapshot(turn)?;
        let departed_permanents = self
            .window
            .cards()
            .iter()
            .filter(|object| {
                object.zone() == ObjectZone::Battlefield && players.contains(&object.owner())
            })
            .map(|object| object.id())
            .collect::<Vec<_>>();
        let reveals = self
            .window
            .cards()
            .physical_objects()
            .filter(|object| {
                players.contains(&object.owner())
                    && ((object.face_down().is_some()
                        && matches!(object.zone(), ObjectZone::Battlefield | ObjectZone::Stack))
                        || self.foretold_on(object.id()).is_some())
            })
            .cloned()
            .collect::<Vec<_>>();
        self.window
            .remove_departed_owners(players, self.planechase.as_ref())?;
        let spell_control = self.window.end_departed_spell_control(players)?;
        self.characteristics
            .emblems
            .retain(|_, emblem| !players.contains(&emblem.controller));
        self.characteristics.expire_departed_player_control(players);

        let survivors = self
            .window
            .participants()
            .iter()
            .copied()
            .filter(|seat| !players.contains(seat))
            .collect::<Vec<_>>();
        let mut ended_control_effects = Vec::new();
        let evaluated = loop {
            let evaluated = self.evaluate_for_participants(&survivors)?;
            let expired = self
                .characteristics
                .expire_source_control(self.window.cards(), &evaluated);
            if expired.is_empty() {
                break evaluated;
            }
            ended_control_effects.extend(expired);
        };
        let mut exile = evaluated
            .objects
            .values()
            .filter(|object| {
                let can_exile = object.zone == ObjectZone::Battlefield
                    || (object.zone == ObjectZone::Stack
                        && self
                            .window
                            .cards()
                            .get(object.object)
                            .is_some_and(|card| card.card_id().is_some()));
                can_exile
                    && object
                        .controller
                        .is_some_and(|seat| players.contains(&seat))
            })
            .map(|object| (object.object, ObjectDestination::Exile))
            .collect::<Vec<_>>();
        // CR 800.4a + CR 702.26b: Phased-out permanents are omitted from `evaluated.objects`
        // while phased out, yet any phased-out permanent still controlled by a departing player
        // after their control effects end must be exiled (clearing its phased-out status).
        let mut phased_exile_ids = Vec::new();
        let mut surviving_phased_under_departed: Vec<(ObjectId, SeatId)> = Vec::new();
        for card in self.window.cards().physical_objects() {
            if card.zone() == ObjectZone::Battlefield
                && let Some(phased_seat) = self.window.cards().phased_out_under(card.id())
                && !exile.iter().any(|(id, _)| *id == card.id())
            {
                let effective_ctrl = card
                    .default_controller()
                    .map(|default_ctrl| {
                        self.characteristics
                            .resolved_controller_for_phased_out(card.id(), default_ctrl)
                    })
                    .or_else(|| card.controller());
                if effective_ctrl.is_some_and(|seat| players.contains(&seat)) {
                    phased_exile_ids.push(card.id());
                    exile.push((card.id(), ObjectDestination::Exile));
                } else if players.contains(&phased_seat)
                    && let Some(surviving_ctrl) = effective_ctrl
                {
                    surviving_phased_under_departed.push((card.id(), surviving_ctrl));
                }
            }
        }
        // CR 702.26g vs CR 702.26n: Directly phased-out permanents controlled by a surviving
        // player remain phased out until the departing player's next turn slot (CR 702.26n).
        // Only indirectly phased-out attachments whose phased-out host is being exiled right now
        // are reassigned to phase in on their surviving controller's next untap step (CR 702.26g).
        let surviving_phased_reassign: BTreeMap<ObjectId, SeatId> = surviving_phased_under_departed
            .into_iter()
            .filter(|(att_id, _)| {
                matches!(
                    self.characteristics.attachments.get(att_id),
                    Some(crate::targets::TargetRef::Object(host_id))
                        if phased_exile_ids.contains(host_id)
                )
            })
            .collect();
        if !phased_exile_ids.is_empty() {
            self.window.phase_in(&phased_exile_ids)?;
        }
        if !surviving_phased_reassign.is_empty() {
            self.window
                .reassign_phased_out_under(&surviving_phased_reassign)?;
        }
        let phased_exile_set: BTreeSet<ObjectId> = phased_exile_ids.into_iter().collect();
        let exile = self.window.remove_departed_players(players, &exile)?;
        self.prune_payloads();

        let old_monarch = self.characteristics.monarch;
        if old_monarch.is_some_and(|player| players.contains(&player)) {
            let active = self.window.active_player();
            self.characteristics.monarch = Some(match self.window.active_participant() {
                Some(player) => player,
                None => self.window.next_participant_after(active)?,
            });
        }
        let monarch = self.characteristics.monarch;
        self.emit_from(
            EventCause::PlayerDeparture,
            &before,
            turn,
            append,
            |previous, current, controllers| {
                let mut occurrences = reveals
                    .into_iter()
                    .map(|object| RulesOccurrence::FaceDownRevealed { object })
                    .collect::<Vec<_>>();
                for object in departed_permanents {
                    let before = previous
                        .appearance(object)
                        .ok_or(EffectError::InconsistentProgram)?;
                    occurrences.push(RulesOccurrence::PermanentLeftGame {
                        before: Box::new(before),
                    });
                }
                if !ended_control_effects.is_empty() {
                    occurrences.push(RulesOccurrence::SourceControlEffectsEnded {
                        effects: ended_control_effects,
                    });
                }
                occurrences.extend(spell_control.into_iter().map(|(entry, before, after)| {
                    RulesOccurrence::SpellControllerChanged {
                        entry,
                        before,
                        after,
                    }
                }));
                for change in &exile {
                    if phased_exile_set.contains(&change.before.id()) {
                        continue;
                    }
                    occurrences.push(zone_occurrence_at(
                        previous,
                        current,
                        change,
                        ZoneReason::PlayerDeparture,
                        controllers,
                    )?);
                }
                if old_monarch != monarch {
                    occurrences.push(RulesOccurrence::MonarchChanged {
                        before: old_monarch,
                        after: monarch,
                    });
                }
                Ok(occurrences)
            },
        )?;
        self.triggers.retain_waiting_for(self.window.participants());
        Ok(())
    }

    /// Record an effect stating `winner` wins the game.
    ///
    /// Under limited Range of Influence (CR 104.3h / CR 801.14), if any active opponent is outside
    /// `winner`'s range of influence, all active opponents within `winner`'s range of influence
    /// lose the game instead and the game continues (`Ok(false)`). Otherwise records the
    /// game-ending effect win (`Ok(true)`).
    /// Record a spell or ability effect stating `winner` wins the game.
    ///
    /// Under CR 801.14 (limited Range of Influence), an effect stating that a player wins the game
    /// causes all of that player's opponents within their range of influence to lose the game
    /// instead — honoring teammate membership (including Emperor), `player_cannot_lose`, loss
    /// replacements, and `PlayerLost` publication. Returns `Ok(true)` if the game now ends as a
    /// win for `winner`, or `Ok(false)` if at least one opponent remains in the game and
    /// resolution/play continues.
    pub(crate) fn record_effect_win(
        &mut self,
        winner: SeatId,
        source: ObjectId,
        cause: EventCause,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        if self.range_of_influence().is_some() {
            let is_opponent = |seat_teams: &BTreeMap<SeatId, crate::variants::TeamId>,
                               player: SeatId| {
                if !seat_teams.is_empty() {
                    !crate::variants::are_teammates(seat_teams, player, winner)
                } else {
                    player != winner
                }
            };
            let in_range_opponents: Vec<SeatId> = self
                .window
                .participants()
                .iter()
                .copied()
                .filter(|&player| {
                    is_opponent(self.seat_teams(), player)
                        && self.seats_within_range_of_influence(winner, player)
                })
                .collect();
            let evaluated = self.evaluated_characteristics()?;
            let mut losing = BTreeSet::new();
            for seat in in_range_opponents {
                if self.window.participants().contains(&seat)
                    && !self.player_cannot_lose(&evaluated, seat, false)?
                    && !self.try_replace_player_loss(&evaluated, seat, cause.clone(), append)?
                {
                    losing.insert(seat);
                }
            }
            if !losing.is_empty() {
                let before = self.rules_snapshot(turn)?;
                let mut loss_occs = Vec::with_capacity(losing.len());
                for &seat in &losing {
                    loss_occs.push(RulesOccurrence::PlayerLost {
                        player: seat,
                        reasons: [PlayerLossReason::Effect].into(),
                    });
                }
                self.emit_from(cause, &before, turn, append, |_, _, _| Ok(loss_occs))?;
                self.apply_player_departures(&losing, turn, append)?;
                self.state_based_losses
                    .retain(|seat| !losing.contains(seat));
            }
            let any_opponent_remains = self
                .window
                .participants()
                .iter()
                .copied()
                .any(|player| is_opponent(self.seat_teams(), player));
            if any_opponent_remains {
                return Ok(false);
            }
            self.won_by_effect = Some((winner, source));
            return Ok(true);
        }
        self.won_by_effect = Some((winner, source));
        Ok(true)
    }
}
