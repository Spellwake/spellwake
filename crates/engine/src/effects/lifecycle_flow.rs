//! Actual calendar entry, ended-boundary resources and combat occurrence capture.
use super::*;
use crate::{
    effects::occurrence_flow::status_occurrences,
    occurrence::{EventCause, RulesOccurrence, StatusReason},
    turn::{Step, TurnStage},
};

impl EffectWindow {
    fn lifecycle_player_relation_matches(
        &self,
        rel: crate::program::PlayerRelation,
        rule_ctrl: SeatId,
        candidate: SeatId,
    ) -> Result<bool, EffectError> {
        Ok(match rel {
            crate::program::PlayerRelation::Controller => candidate == rule_ctrl,
            crate::program::PlayerRelation::Opponent => self
                .combat_rules
                .opponents(self.window.participants(), rule_ctrl)?
                .contains(&candidate),
            crate::program::PlayerRelation::AnyParticipant => true,
        })
    }

    pub(super) fn retained_mana_types(
        &self,
        current: &EvaluatedCharacteristics,
    ) -> BTreeSet<(SeatId, ManaType)> {
        let mut retained = BTreeSet::new();
        let insert_mask = |retained: &mut BTreeSet<(SeatId, ManaType)>,
                           ctrl: SeatId,
                           colors: crate::program::ColorMask,
                           include_colorless: bool,
                           players: crate::program::PlayerRelation| {
            let matching_seats: Vec<SeatId> = match players {
                crate::program::PlayerRelation::Controller => vec![ctrl],
                crate::program::PlayerRelation::AnyParticipant => {
                    self.window.participants().to_vec()
                }
                crate::program::PlayerRelation::Opponent => self
                    .window
                    .participants()
                    .iter()
                    .copied()
                    .filter(|&seat| seat != ctrl)
                    .collect(),
            };
            let all_types = colors.is_empty() && include_colorless;
            for seat in matching_seats {
                if all_types {
                    for mt in [
                        ManaType::White,
                        ManaType::Blue,
                        ManaType::Black,
                        ManaType::Red,
                        ManaType::Green,
                        ManaType::Colourless,
                    ] {
                        retained.insert((seat, mt));
                    }
                } else {
                    for (c, mt) in [
                        (crate::characteristics::Color::White, ManaType::White),
                        (crate::characteristics::Color::Blue, ManaType::Blue),
                        (crate::characteristics::Color::Black, ManaType::Black),
                        (crate::characteristics::Color::Red, ManaType::Red),
                        (crate::characteristics::Color::Green, ManaType::Green),
                    ] {
                        if colors.contains(c) {
                            retained.insert((seat, mt));
                        }
                    }
                    if include_colorless {
                        retained.insert((seat, ManaType::Colourless));
                    }
                }
            }
        };
        for active in &self.temporary_rules {
            if let Some(ability) = self.active_temporary_static(active, current)
                && let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::UnspentMana(
                            crate::characteristics::UnspentManaPolicy::Retain {
                                colors,
                                include_colorless,
                                players,
                            },
                        ),
                    ..
                } = ability
            {
                insert_mask(
                    &mut retained,
                    active.controller,
                    *colors,
                    *include_colorless,
                    *players,
                );
            }
        }
        for object in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(player) = object.controller else {
                continue;
            };
            for ability in object.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::UnspentMana(
                            crate::characteristics::UnspentManaPolicy::Retain {
                                colors,
                                include_colorless,
                                players,
                            },
                        ),
                    ..
                } = ability
                {
                    insert_mask(&mut retained, player, *colors, *include_colorless, *players);
                }
            }
        }
        retained
    }

    pub(super) fn converted_unspent_mana_types(
        &self,
        current: &EvaluatedCharacteristics,
    ) -> BTreeMap<SeatId, ManaType> {
        let mut converted = BTreeMap::new();
        for active in &self.temporary_rules {
            if let Some(ability) = self.active_temporary_static(active, current)
                && let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::UnspentMana(
                            crate::characteristics::UnspentManaPolicy::Convert(target),
                        ),
                    ..
                } = ability
            {
                converted.insert(active.controller, *target);
            }
        }
        for object in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(player) = object.controller else {
                continue;
            };
            for ability in object.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::UnspentMana(
                            crate::characteristics::UnspentManaPolicy::Convert(target),
                        ),
                    ..
                } = ability
                {
                    converted.insert(player, *target);
                }
            }
        }
        converted
    }

    pub(super) fn has_gain_life_from_radiation(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
    ) -> bool {
        let is_rad_gain = |ability: &crate::characteristics::StaticContinuousAbility| {
            matches!(
                ability,
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::GainLifeFromRadiation,
                    ..
                }
            )
        };
        if current.controlled_rules(player, is_rad_gain) > 0 {
            return true;
        }
        if current
            .emblem_rules
            .iter()
            .any(|(seat, ability)| *seat == player && is_rad_gain(ability))
        {
            return true;
        }
        self.temporary_rules.iter().any(|active| {
            active.controller == player
                && self
                    .active_temporary_static(active, current)
                    .is_some_and(is_rad_gain)
        })
    }

    pub(super) fn unspent_mana_life_loss_count(&self, current: &EvaluatedCharacteristics) -> u32 {
        let mut count: u32 = 0;
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::UnspentMana(
                        crate::characteristics::UnspentManaPolicy::LoseLife,
                    ),
                ..
            }) = self.active_temporary_static(active, current)
            {
                count = count.saturating_add(1);
            }
        }
        for object in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            for ability in object.active_battlefield_rules() {
                if matches!(
                    ability,
                    crate::characteristics::StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::UnspentMana(
                            crate::characteristics::UnspentManaPolicy::LoseLife,
                        ),
                        ..
                    }
                ) {
                    count = count.saturating_add(1);
                }
            }
        }
        count
    }

    /// Whether active battlefield or temporary rules (not one-shot step skips) cause `active` to skip `step`.
    pub(crate) fn has_static_skip_step(
        &self,
        active: SeatId,
        step: Step,
    ) -> Result<bool, EffectError> {
        let check_ability = |ability: &crate::characteristics::StaticContinuousAbility,
                             rule_ctrl: SeatId|
         -> Result<bool, EffectError> {
            match ability {
                crate::characteristics::StaticContinuousAbility::Restriction {
                    rule:
                        crate::characteristics::StaticRestriction::SkipStep {
                            player,
                            step: skipped,
                        },
                    ..
                } if *skipped == step => {
                    self.lifecycle_player_relation_matches(*player, rule_ctrl, active)
                }
                crate::characteristics::StaticContinuousAbility::DrawRule {
                    rule: crate::characteristics::StaticDrawRule::SkipControllerDrawStep,
                    ..
                } if step == Step::Draw => Ok(rule_ctrl == active),
                crate::characteristics::StaticContinuousAbility::EventReplacement {
                    event:
                        crate::characteristics::ReplaceableEvent::BeginStep {
                            player,
                            step: skipped,
                        },
                    ..
                } if *skipped == step => Ok(match player {
                    crate::program::AffectedPlayers::One(
                        crate::program::ResolvingPlayer::Controller,
                    ) => rule_ctrl == active,
                    crate::program::AffectedPlayers::EachOpponent => rule_ctrl != active,
                    crate::program::AffectedPlayers::EachPlayer => true,
                    _ => false,
                }),
                _ => Ok(false),
            }
        };
        let evaluated = self.evaluated_characteristics()?;
        for entry in &self.temporary_rules {
            if let Some(ability) = self.active_temporary_static(entry, &evaluated)
                && check_ability(ability, entry.controller)?
            {
                return Ok(true);
            }
        }
        for object in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(rule_ctrl) = object.controller else {
                continue;
            };
            for ability in object.active_battlefield_rules() {
                if check_ability(ability, rule_ctrl)? {
                    return Ok(true);
                }
            }
            for rule in &object.granted_restrictions {
                if let crate::characteristics::StaticRestriction::SkipStep {
                    player,
                    step: skipped,
                } = rule
                    && *skipped == step
                    && self.lifecycle_player_relation_matches(*player, rule_ctrl, active)?
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Whether active static rules or a pending one-shot skip effect causes `active` to skip `step`.
    /// CR 504.1: Collects additional players who draw a card during the active player's draw step
    /// due to active `StaticUntapRule::DrawDuringOtherPlayersDrawStep` rules on battlefield
    /// permanents, emblems, or temporary rules (e.g. Teferi, Who Slows the Sunset emblem).
    pub(crate) fn extra_draw_step_drawers(
        &self,
    ) -> Result<std::collections::VecDeque<SeatId>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let active = self.window.active_player();
        let apnap: Vec<SeatId> = self.window.apnap_players()?.collect();
        let mut counts: BTreeMap<SeatId, usize> = BTreeMap::new();
        let mut process_rule =
            |rule_ctrl: SeatId, ability: &crate::characteristics::StaticContinuousAbility| {
                let crate::characteristics::StaticContinuousAbility::UntapRule {
                    rule:
                        crate::characteristics::StaticUntapRule::DrawDuringOtherPlayersDrawStep {
                            player,
                            opponents_only,
                        },
                    ..
                } = ability
                else {
                    return;
                };
                if active == rule_ctrl {
                    return;
                }
                let _ = opponents_only;
                for &seat in &apnap {
                    let matches_seat = match player {
                        crate::program::PlayerRelation::Controller => seat == rule_ctrl,
                        crate::program::PlayerRelation::Opponent => seat != rule_ctrl,
                        crate::program::PlayerRelation::AnyParticipant => true,
                    };
                    if matches_seat {
                        *counts.entry(seat).or_insert(0) += 1;
                    }
                }
            };
        for obj in evaluated.objects.values() {
            if obj.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(ctrl) = obj.controller else {
                continue;
            };
            for ability in obj.active_battlefield_rules() {
                process_rule(ctrl, ability);
            }
        }
        for (ctrl, ability) in &evaluated.emblem_rules {
            process_rule(*ctrl, ability);
        }
        for tr in &self.temporary_rules {
            if let Some(ability) = self.active_temporary_static(tr, &evaluated) {
                process_rule(tr.controller, ability);
            }
        }
        let mut queue = std::collections::VecDeque::new();
        for seat in apnap {
            if let Some(&n) = counts.get(&seat) {
                for _ in 0..n {
                    queue.push_back(seat);
                }
            }
        }
        Ok(queue)
    }

    pub(crate) fn should_skip_step(&self, active: SeatId, step: Step) -> Result<bool, EffectError> {
        if self.has_static_skip_step(active, step)? {
            return Ok(true);
        }
        if self
            .skip_steps_remaining
            .get(&(active, step))
            .copied()
            .unwrap_or(0)
            > 0
        {
            return Ok(true);
        }
        Ok(self.timed_skip_steps.iter().any(|entry| {
            entry.player == active
                && entry.step == step
                && self.current_turn_number >= entry.min_turn
        }))
    }

    /// Consume one pending one-shot skip for `(active, step)` if no static rule is already skipping it (CR 614.10),
    /// and execute any active `ReplaceableEvent::BeginStep` replacement body (e.g. Fasting).
    pub(crate) fn consume_skipped_step(
        &mut self,
        active: SeatId,
        step: Step,
    ) -> Result<bool, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut step_replacements: Vec<super::event_replacement::EventBodyReplacement> = Vec::new();
        for object in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(rule_ctrl) = object.controller else {
                continue;
            };
            for ability in object.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::EventReplacement {
                    id,
                    event:
                        crate::characteristics::ReplaceableEvent::BeginStep {
                            player,
                            step: skipped,
                        },
                    action:
                        crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                            optional,
                            body,
                        },
                    ..
                } = ability
                    && *skipped == step
                {
                    let matches_player = match player {
                        crate::program::AffectedPlayers::One(
                            crate::program::ResolvingPlayer::Controller,
                        ) => rule_ctrl == active,
                        crate::program::AffectedPlayers::EachOpponent => rule_ctrl != active,
                        crate::program::AffectedPlayers::EachPlayer => true,
                        _ => false,
                    };
                    if matches_player {
                        step_replacements.push(super::event_replacement::EventBodyReplacement {
                            source: Some(object.object),
                            ability: *id,
                            controller: rule_ctrl,
                            affected_player: active,
                            optional: *optional,
                            body: (**body).clone(),
                        });
                    }
                }
            }
        }
        if !step_replacements.is_empty() {
            let mut append = RulesJournal::default();
            for rep in &step_replacements {
                self.execute_inline_replacement_body(
                    rep,
                    EventCause::StepBegan {
                        position: crate::turn::TurnPosition {
                            number: self.current_turn_number,
                            step,
                            cleanup_iteration: 0,
                            additional_damage: false,
                        },
                    },
                    &mut append,
                )?;
            }
            return Ok(false);
        }
        if self.has_static_skip_step(active, step)? {
            return Ok(false);
        }
        if let Some(remaining) = self.skip_steps_remaining.get_mut(&(active, step))
            && *remaining > 0
        {
            *remaining -= 1;
            if *remaining == 0 {
                self.skip_steps_remaining.remove(&(active, step));
            }
            return Ok(true);
        }
        if let Some(pos) = self.timed_skip_steps.iter().position(|entry| {
            entry.player == active
                && entry.step == step
                && self.current_turn_number >= entry.min_turn
        }) {
            if self.timed_skip_steps[pos].one_shot {
                self.timed_skip_steps.remove(pos);
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// Net signed delta applied to `player`'s maximum hand size from all active
    /// `StaticModifierRule::ModifyMaxHandSize` rules (CR 402.2).
    ///
    /// # Errors
    /// Propagates characteristic or opponent-relation evaluation failures.
    pub fn max_hand_size_delta(&self, player: SeatId) -> Result<i32, EffectError> {
        let mut total = 0i32;
        let evaluated = self.evaluated_characteristics()?;
        for entry in &self.temporary_rules {
            if let Some(ability) = self.active_temporary_static(entry, &evaluated)
                && let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ModifyMaxHandSize {
                            player: rel,
                            delta,
                        },
                    ..
                } = ability
                && self.lifecycle_player_relation_matches(*rel, entry.controller, player)?
            {
                total = total.saturating_add(i32::from(*delta));
            }
        }
        for object in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(rule_ctrl) = object.controller else {
                continue;
            };
            for ability in object.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ModifyMaxHandSize {
                            player: rel,
                            delta,
                        },
                    ..
                } = ability
                    && self.lifecycle_player_relation_matches(*rel, rule_ctrl, player)?
                {
                    total = total.saturating_add(i32::from(*delta));
                }
            }
        }
        Ok(total)
    }

    pub(crate) fn take_additional_step(
        &mut self,
        current: crate::turn::Step,
        planned_next: crate::turn::Step,
    ) -> Option<crate::turn::Step> {
        if !self.additional_steps.is_empty() {
            if self.additional_step_after_phase && current.phase() == planned_next.phase() {
                return None;
            }
            self.additional_step_after_phase = false;
            if self.additional_step_resume.is_none() {
                self.additional_step_resume = Some(planned_next);
            }
            return self.additional_steps.pop_front();
        }
        self.additional_step_resume.take()
    }

    pub(crate) fn activate_turn_control_for_turn(&mut self, active: SeatId) {
        self.active_turn_controller = None;
        if let Some(pos) = self
            .pending_turn_controls
            .iter()
            .rposition(|(controlled, _, scope)| {
                *controlled == active && *scope == crate::toolbox::TurnControlScope::NextTurn
            })
        {
            let entry = self.pending_turn_controls.remove(pos);
            self.active_turn_controller = Some(entry);
        }
    }

    pub(crate) fn update_turn_control_for_phase(
        &mut self,
        active: SeatId,
        prev_phase: crate::turn::Phase,
        next_phase: crate::turn::Phase,
    ) {
        if prev_phase == crate::turn::Phase::Combat
            && next_phase != crate::turn::Phase::Combat
            && matches!(
                self.active_turn_controller,
                Some((_, _, crate::toolbox::TurnControlScope::NextCombatPhase))
            )
        {
            self.active_turn_controller = None;
        }
        if prev_phase != crate::turn::Phase::Combat
            && next_phase == crate::turn::Phase::Combat
            && let Some(pos) =
                self.pending_turn_controls
                    .iter()
                    .rposition(|(controlled, _, scope)| {
                        *controlled == active
                            && *scope == crate::toolbox::TurnControlScope::NextCombatPhase
                    })
        {
            let entry = self.pending_turn_controls.remove(pos);
            self.active_turn_controller = Some(entry);
        }
    }

    /// Returns the effective decision-making controller for `seat` (CR 718).
    #[must_use]
    pub fn effective_controller_of(&self, seat: SeatId) -> SeatId {
        if let Some(resolving) = self.window.resolving()
            && let Some((_, controller, _)) =
                self.resolution_player_controls
                    .iter()
                    .rev()
                    .find(|(controlled, _, entry_id)| {
                        *controlled == seat && *entry_id == resolving.id()
                    })
        {
            return *controller;
        }
        match self.active_turn_controller {
            Some((controlled, controller, _)) if controlled == seat => controller,
            _ => seat,
        }
    }

    pub(crate) fn take_additional_combat(&mut self, step: crate::turn::Step) -> bool {
        if step == crate::turn::Step::EndCombat && self.additional_combats_no_main > 0 {
            self.additional_combats_no_main -= 1;
            return true;
        }
        if step == crate::turn::Step::PostcombatMain && self.additional_combats > 0 {
            self.additional_combats -= 1;
            return true;
        }
        if step == crate::turn::Step::PostcombatMain && self.additional_combats_no_main > 0 {
            self.additional_combats_no_main -= 1;
            return true;
        }
        false
    }

    fn consume_skip_turn(&mut self, seat: SeatId) -> bool {
        if let Some(remaining) = self.skip_turns_remaining.get_mut(&seat)
            && *remaining > 0
        {
            *remaining -= 1;
            if *remaining == 0 {
                self.skip_turns_remaining.remove(&seat);
            }
            return true;
        }
        false
    }

    /// Advance ordinary turn-order pointer after a `BeginTurn` replacement skips `skipped_active`'s turn.
    /// Extra turns already set `resume_turn_order_at` when popped, so only ordinary turns advance it.
    pub(crate) fn advance_turn_order_after_skip(
        &mut self,
        skipped_active: SeatId,
    ) -> Result<(), EffectError> {
        if self.resume_turn_order_at.is_none() {
            let next_ordinary = self
                .window
                .original_turn_order_from(skipped_active)?
                .nth(1)
                .ok_or(EffectError::WrongPhase)?;
            self.resume_turn_order_at = Some(next_ordinary);
        }
        Ok(())
    }

    /// Choose the next actual turn and remember departed seats passed along the way.
    /// Most recently created extra turns precede ordinary rotation (CR 500.7).
    /// Skipped turns for living players (CR 614.10 / CR 614.10a) are consumed without
    /// entering `skipped_turns`, so "until your next turn" effects and phasing do not trigger.
    pub(crate) fn take_next_active_player(&mut self) -> Result<SeatId, EffectError> {
        let table = self.window.participants().to_vec();
        if table.is_empty() {
            return Err(EffectError::WrongPhase);
        }
        let current = self.window.active_player();
        let ordinary = match self.resume_turn_order_at {
            Some(resume) => resume,
            None => self
                .window
                .original_turn_order_from(current)?
                .nth(1)
                .ok_or(EffectError::WrongPhase)?,
        };
        self.skipped_turns.clear();
        while let Some(extra) = self.extra_turns.pop() {
            if !table.contains(&extra) {
                self.skipped_turns.insert(extra);
                continue;
            }
            if self.consume_skip_turn(extra) {
                continue;
            }
            self.resume_turn_order_at = Some(ordinary);
            return Ok(extra);
        }
        self.resume_turn_order_at = None;
        let cycle: Vec<SeatId> = self.window.original_turn_order_from(ordinary)?.collect();
        if cycle.is_empty() {
            return Err(EffectError::WrongPhase);
        }
        loop {
            for &seat in &cycle {
                if !table.contains(&seat) {
                    self.skipped_turns.insert(seat);
                    continue;
                }
                if self.consume_skip_turn(seat) {
                    continue;
                }
                return Ok(seat);
            }
        }
    }

    /// Adopt one actual scheduler result. Publication does not add owner revisions.
    /// Prepared construction deliberately uses raw enter_turn_step instead.
    pub(crate) fn enter_calendar(
        &self,
        expected: u64,
        previous: Option<&TurnScheduler>,
        next_turn: &TurnScheduler,
        active: SeatId,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        if expected != self.revision {
            return Err(StackWindowError::StaleRevision.into());
        }
        if previous.is_none() && self.window.phase() != WindowPhase::Opening {
            return Err(EffectError::WrongPhase);
        }
        let position = next_turn.position();
        let entered = previous.is_none_or(|turn| {
            turn.position() != position || turn.step_ordinal() != next_turn.step_ordinal()
        });
        let starts_turn = previous.is_none_or(|turn| turn.position().number != position.number);
        let mut next = self.clone();
        let mut append = RulesJournal::default();
        if entered {
            if let Some(ended) = previous
                && ended.position().step == Step::End
            {
                let ended_active = self.window.active_player();
                let mut updated_permissions = Vec::new();
                for mut grant in std::mem::take(&mut next.card_play_permissions) {
                    match grant.duration {
                        super::CardPlayDuration::UntilEndOfNextEndStep(owner)
                            if owner == ended_active => {}
                        super::CardPlayDuration::UntilEndOfNextEndStepSkipCurrent(owner)
                            if owner == ended_active =>
                        {
                            grant.duration = super::CardPlayDuration::UntilEndOfNextEndStep(owner);
                            updated_permissions.push(grant);
                        }
                        _ => {
                            updated_permissions.push(grant);
                        }
                    }
                }
                next.card_play_permissions = updated_permissions;
            }
            if position.step == Step::End {
                next.characteristics.expire_at_end_step_start(active);
                next.temporary_rules
                    .retain(|rule| !rule.duration.expires_at_end_step_start(active));
                next.card_play_permissions.retain(|grant| {
                    !matches!(
                        grant.duration,
                        super::CardPlayDuration::UntilNextEndStep(owner) if owner == active
                    )
                });
            }
            if position.step == Step::Upkeep {
                next.characteristics.expire_at_upkeep_start(active);
                next.temporary_rules
                    .retain(|rule| !rule.duration.expires_at_upkeep_start(active));
                next.card_play_permissions.retain(|grant| {
                    !matches!(
                        grant.duration,
                        super::CardPlayDuration::UntilNextUpkeep(owner) if owner == active
                    )
                });
            }
            if position.step == Step::Draw {
                let turn_no = next.current_turn_number;
                next.characteristics.expire_at_upkeep_end(active, turn_no);
                next.temporary_rules
                    .retain(|rule| !rule.duration.expires_at_upkeep_end(active, turn_no));
            }
        }
        if let Some(ended) = previous.filter(|_| entered && !self.mana.is_empty()) {
            let before = self.rules_snapshot(Some(ended))?;
            let retained = self.retained_mana_types(&before.view().evaluated);
            let converted = self.converted_unspent_mana_types(&before.view().evaluated);
            let burn_multiplier = self.unspent_mana_life_loss_count(&before.view().evaluated);
            let cant_lose_life = if burn_multiplier > 0 {
                let mut set = self.life_loss_prohibitions();
                set.extend(self.life_total_cant_change_players(&before.view().evaluated));
                set
            } else {
                BTreeSet::new()
            };
            if ended.position().step == crate::turn::Step::EndCombat {
                next.floating_mana.end_combat_effects();
            }
            next.expire_step_mana_with_conversion(&retained, &converted);
            let mut values = Vec::new();
            let mut burn_losses = BTreeMap::new();
            for player in self.window.apnap_players()? {
                if converted.contains_key(&player) {
                    continue;
                }
                let mut expired = BTreeMap::new();
                let mut remaining = BTreeMap::new();
                for kind in ManaType::ALL {
                    let kept = next.mana(player, kind);
                    let lost = self.mana(player, kind).minus(&kept);
                    if kept.is_positive() {
                        remaining.insert(kind, kept);
                    }
                    if lost.is_positive() {
                        expired.insert(kind, lost);
                    }
                }
                if expired.is_empty() {
                    continue;
                }
                if burn_multiplier > 0 && !cant_lose_life.contains(&player) {
                    let total_lost = expired
                        .values()
                        .fold(RulesInteger::from(0), |acc, amt| acc.plus(amt));
                    if total_lost.is_positive() {
                        let loss =
                            total_lost.times(&RulesInteger::from(i64::from(burn_multiplier)));
                        burn_losses.insert(player, crate::life::LifeAdjustment::Lose(loss));
                    }
                }
                values.push(if remaining.is_empty() {
                    RulesOccurrence::ManaPoolEmptied {
                        player,
                        previous: expired,
                    }
                } else {
                    RulesOccurrence::ManaExpired {
                        player,
                        expired,
                        remaining,
                    }
                });
            }
            if !burn_losses.is_empty() {
                let changed = next
                    .life
                    .apply_adjustments(&burn_losses)
                    .map_err(|_| EffectError::InconsistentProgram)?;
                values.extend(changed.into_iter().map(RulesOccurrence::LifeChanged));
            }
            if !values.is_empty() {
                next.emit_from(
                    EventCause::ManaPoolsEmptied {
                        ended: ended.position(),
                    },
                    &before,
                    Some(ended),
                    &mut append,
                    |_, _, _| Ok(values),
                )?;
            }
        }
        let (state, (), records) = next
            .enter_turn_step(
                next.revision(),
                active,
                next_turn.stage() == TurnStage::Priority,
                false,
            )?
            .into_parts();
        next = state;
        next.set_calendar_position(position);
        append.append(records);
        if starts_turn {
            if !next.skipped_turns.is_empty() {
                let before = next.rules_snapshot(Some(next_turn))?;
                let expired_effects = next
                    .characteristics
                    .expire_at_skipped_turns(&next.skipped_turns);
                let players = next.skipped_turns.clone();
                next.emit_from(
                    EventCause::TurnOrderAdvanced { position },
                    &before,
                    Some(next_turn),
                    &mut append,
                    |_, _, _| {
                        Ok(vec![RulesOccurrence::TurnsSkipped {
                            players,
                            expired_effects,
                        }])
                    },
                )?;
            }
            next.must_block_this_turn.clear();
            next.must_be_blocked_this_turn.clear();
            if let Some(cards) = next.recent_graveyard_cards.as_mut() {
                cards.clear();
            }
            next.combat_damaged_players_by_source.clear();
            next.activated_this_turn.clear();
            next.ability_resolutions_this_turn.clear();
            next.chosen_modal_modes_turn.clear();
            next.source_cast_uses.clear();
            next.source_cast_type_uses.clear();
            next.characteristics
                .expire_at_turn_start(active, position.number);
            next.temporary_rules
                .retain(|rule| !rule.duration.expires_at_turn_start(active, position.number));
            next.triggers
                .expire_delayed_event_triggers_at_turn_start(active, position.number);
            next.timed_skip_steps
                .retain(|rule| !rule.duration.expires_at_turn_start(active, position.number));
            next.timed_goads
                .retain(|tg| !tg.duration.expires_at_turn_start(active, position.number));
            next.forced_attack_targets
                .retain(|rule| !rule.duration.expires_at_turn_start(active, position.number));
            let mut promoted_permissions = Vec::new();
            for mut grant in std::mem::take(&mut next.card_play_permissions) {
                if let super::CardPlayDuration::DuringNextTurnWaiting(owner) = grant.duration
                    && owner == active
                {
                    grant.duration = super::CardPlayDuration::DuringNextTurnActive(owner);
                }
                promoted_permissions.push(grant);
            }
            next.card_play_permissions = promoted_permissions;
            next.permanent_goaded.retain(|id, players| {
                !players.is_empty()
                    && next.window.cards().get(*id).is_some_and(|c| {
                        c.zone() == crate::object_identity::ObjectZone::Battlefield
                    })
            });
            next.goaded.retain(|id, players| {
                let permanent = next.permanent_goaded.get(id);
                players.retain(|player| {
                    permanent.is_some_and(|perm| perm.contains(player))
                        || (*player != active && !next.skipped_turns.contains(player))
                });
                !players.is_empty()
                    && next.window.cards().get(*id).is_some_and(|c| {
                        c.zone() == crate::object_identity::ObjectZone::Battlefield
                    })
            });
            next.timed_goads.retain(|tg| {
                next.window
                    .cards()
                    .get(tg.object)
                    .is_some_and(|c| c.zone() == crate::object_identity::ObjectZone::Battlefield)
            });
            next.characteristics.goaded_objects = next
                .goaded
                .keys()
                .chain(next.permanent_goaded.keys())
                .copied()
                .chain(
                    next.timed_goads
                        .iter()
                        .filter(|tg| next.is_timed_goad_active(tg))
                        .map(|tg| tg.object),
                )
                .collect();
            let casts = std::mem::take(&mut next.spells_cast_by_player);
            next.previous_active_spells = previous.map(|_| {
                casts
                    .get(&self.window.active_player())
                    .copied()
                    .unwrap_or_default()
            });
            next.previous_turn_casts = previous.and_then(|_| {
                use crate::program::PreviousTurnCastCondition::*;
                if casts.is_empty() {
                    Some(NoSpells)
                } else if casts.values().any(|count| *count >= 2) {
                    Some(OnePlayerCastAtLeastTwo)
                } else {
                    None
                }
            });
            next.turn_start_incarnation = next.window.cards().next_incarnation();
            next.enter_speed_turn(position.number, active);
            if let Some(damage) = &mut next.damage_to_players_this_turn {
                damage.clear();
            }
            if let Some(history) = &mut next.cast_history {
                *history = CastTurnHistory::default();
            }
            let prev_life_lost = if previous.is_some() {
                next.characteristics.life_lost_this_turn.clone()
            } else {
                BTreeMap::new()
            };
            let prev_spells_cast: BTreeMap<SeatId, RulesInteger> = if previous.is_some() {
                next.characteristics
                    .cast_spells_this_turn
                    .iter()
                    .map(|(&seat, recs)| (seat, RulesInteger::from_usize(recs.len())))
                    .collect()
            } else {
                BTreeMap::new()
            };
            next = next.record_turn_start(next.revision())?;
            next.characteristics.life_lost_last_turn = prev_life_lost;
            next.characteristics.spells_cast_last_turn = prev_spells_cast;
            next.characteristics.cast_spells_this_turn.clear();
            next.characteristics
                .activated_graveyard_ability_this_turn
                .clear();
            next.characteristics.cards_exiled_this_turn = 0;
            next.characteristics
                .cards_put_into_graveyard_this_turn
                .clear();
            next.characteristics.sacrificed_this_turn.clear();
            next.characteristics.damage_dealt_this_turn_by.clear();
            next.characteristics
                .damage_dealt_to_opponents_this_turn
                .clear();
            next.characteristics
                .objects_that_dealt_damage_this_turn
                .clear();
            next.characteristics.turn_damage_records.clear();
            next.characteristics
                .damage_dealt_to_players_this_turn
                .clear();
            next.characteristics
                .combat_damage_dealt_to_player_this_turn
                .clear();
            next.characteristics
                .excess_damage_received_this_turn
                .clear();
            next.characteristics
                .excess_damage_received_by_controller_this_turn
                .clear();
        }
        if entered {
            next.characteristics.players_attacked_this_step.clear();
            // The new active/window and actual control-history stamp already exist.
            let before = next.rules_snapshot(Some(next_turn))?;
            next.characteristics
                .record_step_begun_this_turn(position.step);
            if position.step == Step::BeginningCombat {
                next.characteristics.combat_phases_this_turn = next
                    .characteristics
                    .combat_phases_this_turn
                    .saturating_add(1);
                let prev = next
                    .characteristics
                    .current_combat_attacked_players
                    .remove(&active)
                    .unwrap_or_default();
                next.characteristics
                    .last_combat_attacked_players
                    .insert(active, prev);
            }
            if position.step == Step::PrecombatMain {
                let current = next.evaluated_characteristics()?;
                for (&id, permanent) in &current.objects {
                    if permanent.zone == ObjectZone::Battlefield
                        && permanent.controller == Some(active)
                        && permanent.final_saga_chapter().is_some()
                    {
                        let count = next
                            .characteristics
                            .lore
                            .entry(id)
                            .or_insert_with(|| 0.into());
                        *count = count.plus(&1.into());
                    }
                }
                // CR 725.1: At the beginning of each player's precombat main phase, if that player
                // has one or more rad counters, that player mills that many cards. For each
                // nonland card milled this way, that player loses 1 life (or gains 1 life if
                // GainLifeFromRadiation applies) and removes one rad counter from themselves.
                let rad_count = next.player_counters_of_kind(active, CounterKind::Rad);
                if rad_count.is_positive() {
                    let mill_n = rad_count
                        .to_usize()
                        .unwrap_or(usize::MAX)
                        .min(next.window.cards().library(active).len());
                    let milled_ids: Vec<ObjectId> =
                        next.window.cards().library(active)[..mill_n].to_vec();
                    let mut nonland_milled: usize = 0;
                    for id in milled_ids {
                        let is_land = next
                            .window
                            .cards()
                            .get(id)
                            .and_then(|c| c.base_program(&next.programs))
                            .is_some_and(|p| p.card_types.contains(&CardType::Land));
                        if next
                            .inline_move_object(
                                id,
                                ObjectDestination::Graveyard,
                                crate::occurrence::ZoneReason::Mill { player: active },
                                EventCause::StepBegan { position },
                                &mut append,
                            )?
                            .is_some()
                            && !is_land
                        {
                            nonland_milled = nonland_milled.saturating_add(1);
                        }
                    }
                    if nonland_milled > 0 {
                        let delta = RulesInteger::from(nonland_milled as i64);
                        let remaining = rad_count.minus(&delta);
                        let row = next
                            .characteristics
                            .player_counters
                            .entry(CounterKind::Rad)
                            .or_default();
                        if remaining.is_positive() {
                            row.insert(active, remaining);
                        } else {
                            row.remove(&active);
                        }
                        let post_mill = next.evaluated_characteristics()?;
                        let gain_instead = next.has_gain_life_from_radiation(&post_mill, active);
                        let cant_change = next.life_total_cant_change_players(&post_mill);
                        let life_adj = if gain_instead {
                            let cant_gain = next.life_gain_prohibitions(&post_mill)?;
                            (!cant_gain.contains(&active) && !cant_change.contains(&active))
                                .then_some(crate::life::LifeAdjustment::Gain(delta))
                        } else {
                            let cant_lose = next.life_loss_prohibitions();
                            (!cant_lose.contains(&active) && !cant_change.contains(&active))
                                .then_some(crate::life::LifeAdjustment::Lose(delta))
                        };
                        if let Some(adj) = life_adj {
                            let before_life = next.rules_snapshot(Some(next_turn))?;
                            let changed = next
                                .life
                                .apply_adjustments(&BTreeMap::from([(active, adj)]))
                                .map_err(|_| EffectError::InconsistentProgram)?;
                            if !changed.is_empty() {
                                let life_occs: Vec<RulesOccurrence> = changed
                                    .into_iter()
                                    .map(RulesOccurrence::LifeChanged)
                                    .collect();
                                next.emit_from(
                                    EventCause::StepBegan { position },
                                    &before_life,
                                    Some(next_turn),
                                    &mut append,
                                    |_, _, _| Ok(life_occs.clone()),
                                )?;
                            }
                        }
                    }
                }
            }
            if position.step == Step::PrecombatMain {
                next.perform_roll_to_visit_attractions(
                    active,
                    None,
                    EventCause::StepBegan { position },
                    Some(next_turn),
                    &mut append,
                )?;
            }
            next.emit_from(
                EventCause::StepBegan { position },
                &before,
                Some(next_turn),
                &mut append,
                |_, _, _| Ok(vec![RulesOccurrence::StepBegan { position, active }]),
            )?;
            if position.step == Step::Upkeep
                && let Some(cuts) = &mut next.characteristics.upkeep_cuts
            {
                cuts.insert(active, next.window.cards().control_cut());
            }
        }
        Ok(RulesTransition::new(next, (), append))
    }

    /// End the actual old combat phase before pool loss or the next step entry.
    pub(crate) fn finish_combat_on_turn(
        &self,
        expected: u64,
        turn: &TurnScheduler,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        if expected != self.revision {
            return Err(StackWindowError::StaleRevision.into());
        }
        if turn.position().step.phase() != crate::turn::Phase::Combat
            || self.window.phase() != WindowPhase::StepEnded
            || self.pending_work.is_some()
        {
            return Err(EffectError::WrongPhase);
        }
        if !self.state_based_losses.is_empty() {
            return Err(EffectError::PlayerLossPending);
        }
        let before = self.rules_snapshot(Some(turn))?;
        let previous = self.combat.clone();
        let mut append = RulesJournal::default();
        let mut next = if previous.is_some() {
            let (state, (), records) = self.finish_combat(expected)?.into_parts();
            append.append(records);
            state
        } else {
            // The old root skipped the physical clear when no context existed.
            self.clone()
        };
        next.characteristics.expire_at_end_of_combat();
        next.temporary_rules
            .retain(|rule| !rule.duration.expires_at_end_of_combat());
        next.triggers
            .expire_delayed_event_triggers_at_end_of_combat();
        next.emit_from(
            EventCause::CombatEnded {
                position: turn.position(),
            },
            &before,
            Some(turn),
            &mut append,
            |_, _, _| Ok(vec![RulesOccurrence::CombatEnded { previous }]),
        )?;
        Ok(RulesTransition::new(next, (), append))
    }

    /// Direct physical-owner unit convenience, without a root calendar context.
    #[cfg(test)]
    pub(crate) fn untap_turn(
        &self,
        expected: u64,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let (state, _, journal) = self.untap_with_context(expected, None)?.into_parts();
        Ok(RulesTransition::new(state, (), journal))
    }
    #[cfg(test)]
    pub(crate) fn untap_on_turn(
        &self,
        expected: u64,
        turn: &TurnScheduler,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        if turn.position().step != Step::Untap || turn.stage() != TurnStage::Work(TurnWork::Untap) {
            return Err(EffectError::WrongPhase);
        }
        let (state, _, journal) = self.untap_with_context(expected, Some(turn))?.into_parts();
        Ok(RulesTransition::new(state, (), journal))
    }
    pub(crate) fn untap_on_turn_with_choice(
        &self,
        expected: u64,
        turn: &TurnScheduler,
    ) -> Result<RulesTransition<Self, Option<UntapKeepTappedFrame>>, EffectError> {
        if turn.position().step != Step::Untap || turn.stage() != TurnStage::Work(TurnWork::Untap) {
            return Err(EffectError::WrongPhase);
        }
        self.untap_with_context(expected, Some(turn))
    }
    pub(crate) fn choose_untap_keep_tapped(
        &mut self,
        frame: &UntapKeepTappedFrame,
        objects: Vec<ObjectId>,
    ) -> Result<(), EffectError> {
        if frame.revision != self.revision || frame.chooser != self.window.active_player() {
            return Err(EffectError::WrongDecisionKind);
        }
        let chosen: BTreeSet<ObjectId> = objects.iter().copied().collect();
        if chosen.len() != objects.len() || !chosen.iter().all(|id| frame.objects.contains(id)) {
            return Err(EffectError::IllegalTarget);
        }
        for (candidates, max_untap) in &frame.untap_caps {
            let untapping = candidates.iter().filter(|id| !chosen.contains(id)).count();
            if untapping > *max_untap {
                return Err(EffectError::IllegalTarget);
            }
        }
        let untapping: Vec<ObjectId> = frame
            .objects
            .iter()
            .copied()
            .filter(|id| !chosen.contains(id))
            .collect();
        // CR 502.3 / Storage Matrix + Winter Orb / Static Orb:
        // Find a valid assignment of one allowed type subset per OnlyUntapChosenType rule such that:
        // (1) every untapping permanent belongs to the chosen subset of every active type rule, and
        // (2) no non-optional kept permanent could legally untap under that assignment and untap caps.
        fn valid_type_assignment(
            idx: usize,
            rules: &[Vec<Vec<ObjectId>>],
            picked: &mut Vec<usize>,
            untapping: &[ObjectId],
            chosen: &BTreeSet<ObjectId>,
            frame: &UntapKeepTappedFrame,
        ) -> bool {
            if idx == rules.len() {
                for &kept in chosen {
                    if frame.optional_objects.contains(&kept) {
                        continue;
                    }
                    let allowed_by_types = rules
                        .iter()
                        .enumerate()
                        .all(|(r_i, subsets)| subsets[picked[r_i]].contains(&kept));
                    if !allowed_by_types {
                        continue;
                    }
                    let allowed_by_caps = frame.untap_caps.iter().all(|(candidates, max_untap)| {
                        if !candidates.contains(&kept) {
                            return true;
                        }
                        let untap_count =
                            candidates.iter().filter(|id| !chosen.contains(id)).count();
                        untap_count < *max_untap
                    });
                    if allowed_by_caps {
                        return false;
                    }
                }
                return true;
            }
            for (opt_i, subset) in rules[idx].iter().enumerate() {
                if untapping.iter().all(|id| subset.contains(id)) {
                    picked.push(opt_i);
                    if valid_type_assignment(idx + 1, rules, picked, untapping, chosen, frame) {
                        return true;
                    }
                    picked.pop();
                }
            }
            false
        }
        if !valid_type_assignment(
            0,
            &frame.untap_type_choices,
            &mut Vec::new(),
            &untapping,
            &chosen,
            frame,
        ) {
            return Err(EffectError::IllegalTarget);
        }
        self.untap_keep_tapped = Some(chosen);
        Ok(())
    }
    fn untap_with_context(
        &self,
        expected: u64,
        turn: Option<&TurnScheduler>,
    ) -> Result<RulesTransition<Self, Option<UntapKeepTappedFrame>>, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        if !self.state_based_losses.is_empty() {
            return Err(EffectError::PlayerLossPending);
        }
        let mut next = self.clone();
        next.revision = revision;
        let mut append = RulesJournal::default();
        let active = next.window.active_player();
        if next.should_skip_step(active, Step::Untap)? {
            next.consume_skipped_step(active, Step::Untap)?;
            return Ok(RulesTransition::new(next, None, append));
        }
        if !next.untap_preface_done {
            let before_phasing = next.rules_snapshot(turn)?;
            let roots = before_phasing
                .view()
                .evaluated
                .objects
                .values()
                .filter(|object| {
                    object.zone == ObjectZone::Battlefield
                        && object.controller == Some(active)
                        && object.has_keyword(KeywordAbility::Phasing)
                        && !object.cant_phase_out
                })
                .map(|object| object.object)
                .collect::<Vec<_>>();
            let mut locked_phased: BTreeSet<ObjectId> = next
                .phased_out_until_source_leaves
                .values()
                .flat_map(|entries| entries.iter().map(|(id, _)| *id))
                .chain(
                    next.phased_out_until_visit_roll
                        .iter()
                        .map(|(id, _, _)| *id),
                )
                .collect();
            for active in &next.temporary_rules {
                if !active.consumed
                    && matches!(
                        active.rule,
                        crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                            kind: crate::program::TempPlayerRestrictionKind::CantPhaseIn,
                            ..
                        }
                    )
                {
                    locked_phased.extend(active.resolved_objects.iter().copied());
                }
            }
            let allow_phase_in = !before_phasing
                .view()
                .evaluated
                .objects
                .values()
                .any(|perm| {
                    perm.has_battlefield_rule(|ab| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::UntapRule {
                                rule: crate::characteristics::StaticUntapRule::PermanentsCannotPhaseIn,
                                ..
                            }
                        )
                    })
                });
            let (departed, returned) = next.window.phase_at_untap(
                &roots,
                &std::mem::take(&mut next.skipped_turns),
                &locked_phased,
                &next.characteristics.attachments,
                allow_phase_in,
            )?;
            let changes = [(true, departed), (false, returned)]
                .into_iter()
                .filter(|(_, objects)| !objects.is_empty())
                .map(|(out, objects)| RulesOccurrence::Phased { objects, out })
                .collect::<Vec<_>>();
            if !changes.is_empty() {
                next.emit_from(
                    EventCause::UntapTurn { active },
                    &before_phasing,
                    turn,
                    &mut append,
                    |_, _, _| Ok(changes),
                )?;
            }

            let previous = next.day_night();
            if let Some(count) = next.previous_active_spells.take()
                && turn.is_some()
                && let Some(clock) = previous.untap(count)
            {
                let before = next.rules_snapshot(turn)?;
                let (_, faces) =
                    next.reconcile_day_night(Some(clock), &next.evaluated_characteristics()?)?;
                next.transform_orders.clear();
                next.emit_from(
                    EventCause::UntapTurn {
                        active: next.window.active_player(),
                    },
                    &before,
                    turn,
                    &mut append,
                    |old, new, _| Self::day_change_occurrences(previous, clock, &faces, old, new),
                )?;
            }
            next.untap_preface_done = true;
        }
        let before = next.rules_snapshot(turn)?;
        let evaluated = next.evaluated_characteristics()?;
        let mut excluded = BTreeSet::new();
        for source in evaluated.objects.values() {
            if source.zone == ObjectZone::Battlefield
                && source.controller == Some(active)
                && (source.cannot_be_untapped || source.doesnt_untap_during_untap_step)
            {
                excluded.insert(source.object);
            }
            if source.controller == Some(active)
                && source.has_battlefield_rule(|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::UntapRule {
                            rule: crate::characteristics::StaticUntapRule::SourceSkipsUntap,
                            ..
                        }
                    )
                })
            {
                excluded.insert(source.object);
            }
            let always = source.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::UntapRule {
                        rule: crate::characteristics::StaticUntapRule::EnchantedCreatureSkipsUntap,
                        ..
                    }
                )
            });
            if !always && !source.has_battlefield_rule(|rule| matches!(
                rule, crate::characteristics::StaticContinuousAbility::UntapRule { rule: crate::characteristics::StaticUntapRule::EnchantedCreatureUntapsOnlyForMonarch, .. }
            )) {
                continue;
            }
            let Some(TargetRef::Object(host)) = source.attached_to else {
                continue;
            };
            if evaluated.get(host).is_some_and(|object| {
                object.zone == ObjectZone::Battlefield
                    && object.is_creature()
                    && object.controller == Some(next.window.active_player())
                    && (always || object.controller != next.characteristics.monarch)
            }) {
                excluded.insert(host);
            }
        }
        excluded.extend(
            next.untap_locks
                .iter()
                .filter_map(|&(target, source, epoch)| {
                    (evaluated
                        .get(target)
                        .is_some_and(|card| card.controller == Some(active))
                        && next
                            .window
                            .cards()
                            .get(source)
                            .is_some_and(|card| card.control_epoch() == Some(epoch)))
                    .then_some(target)
                }),
        );
        // Apply UntapCap rules (Static Orb, Winter Orb, Smoke, Imi Statue, Dovin Baan) from
        // battlefield permanents, emblems, and active temporary statics.
        // Apply cap == 0 unconditionally so those permanents stay excluded even after a prior
        // UntapKeepTapped choice prompt returns to untap_with_context.
        let cap_rules: Vec<(
            ObjectId,
            SeatId,
            crate::program::PlayerRelation,
            u8,
            crate::program::ObjectFilter,
        )> = evaluated
            .objects
            .values()
            .filter(|source| source.zone == ObjectZone::Battlefield)
            .filter_map(|source| {
                let ctrl = source.controller?;
                Some(
                    source
                        .active_battlefield_rules()
                        .filter_map(move |ability| {
                            if let crate::characteristics::StaticContinuousAbility::UntapRule {
                                rule:
                                    crate::characteristics::StaticUntapRule::UntapCap {
                                        player,
                                        max,
                                        filter,
                                    },
                                ..
                            } = ability
                            {
                                Some((source.object, ctrl, *player, *max, **filter))
                            } else {
                                None
                            }
                        }),
                )
            })
            .flatten()
            .chain(evaluated.emblem_rules.iter().filter_map(|(seat, ability)| {
                if let crate::characteristics::StaticContinuousAbility::UntapRule {
                    rule:
                        crate::characteristics::StaticUntapRule::UntapCap {
                            player,
                            max,
                            filter,
                        },
                    ..
                } = ability
                {
                    Some((ObjectId::SENTINEL, *seat, *player, *max, **filter))
                } else {
                    None
                }
            }))
            .chain(next.temporary_rules.iter().filter_map(|temp| {
                let ability = next.active_temporary_static(temp, &evaluated)?;
                if let crate::characteristics::StaticContinuousAbility::UntapRule {
                    rule:
                        crate::characteristics::StaticUntapRule::UntapCap {
                            player,
                            max,
                            filter,
                        },
                    ..
                } = ability
                {
                    Some((ObjectId::SENTINEL, temp.controller, *player, *max, **filter))
                } else {
                    None
                }
            }))
            .collect();
        let mut nonzero_caps: Vec<(u8, crate::program::ObjectFilter)> = Vec::new();
        for (_src_id, src_ctrl, player_rel, max, filter) in cap_rules {
            let player_ok = match player_rel {
                crate::program::PlayerRelation::Controller => src_ctrl == active,
                crate::program::PlayerRelation::Opponent => src_ctrl != active,
                crate::program::PlayerRelation::AnyParticipant => true,
            };
            if !player_ok {
                continue;
            }
            if max == 0 {
                let empty_excluded = BTreeSet::new();
                for cand in evaluated.objects.values() {
                    if cand.zone == ObjectZone::Battlefield
                        && cand.controller == Some(active)
                        && !excluded.contains(&cand.object)
                        && !next.skip_next_controller_untap.contains(&cand.object)
                        && next
                            .window
                            .cards()
                            .get(cand.object)
                            .and_then(GameObject::tapped)
                            == Some(true)
                        && filter.matches_static_characteristics(cand, &empty_excluded, || {
                            Some(cand.defined.mana_value.clone())
                        })
                    {
                        excluded.insert(cand.object);
                    }
                }
            } else {
                nonzero_caps.push((max, filter));
            }
        }
        // Collect OnlyUntapChosenType rules (CR 502.3, e.g. Storage Matrix).
        let type_choice_rules: Vec<(SeatId, crate::program::PlayerRelation, Vec<CardType>)> =
            evaluated
                .objects
                .values()
                .filter(|source| source.zone == ObjectZone::Battlefield)
                .filter_map(|source| {
                    let ctrl = source.controller?;
                    Some(
                        source
                            .active_battlefield_rules()
                            .filter_map(move |ability| {
                                if let crate::characteristics::StaticContinuousAbility::UntapRule {
                            rule:
                                crate::characteristics::StaticUntapRule::OnlyUntapChosenType {
                                    player,
                                    allowed_types,
                                },
                            ..
                        } = ability
                        {
                            Some((ctrl, *player, allowed_types.clone()))
                        } else {
                            None
                        }
                            }),
                    )
                })
                .flatten()
                .chain(evaluated.emblem_rules.iter().filter_map(|(seat, ability)| {
                    if let crate::characteristics::StaticContinuousAbility::UntapRule {
                        rule:
                            crate::characteristics::StaticUntapRule::OnlyUntapChosenType {
                                player,
                                allowed_types,
                            },
                        ..
                    } = ability
                    {
                        Some((*seat, *player, allowed_types.clone()))
                    } else {
                        None
                    }
                }))
                .chain(next.temporary_rules.iter().filter_map(|temp| {
                    let ability = next.active_temporary_static(temp, &evaluated)?;
                    if let crate::characteristics::StaticContinuousAbility::UntapRule {
                        rule:
                            crate::characteristics::StaticUntapRule::OnlyUntapChosenType {
                                player,
                                allowed_types,
                            },
                        ..
                    } = ability
                    {
                        Some((temp.controller, *player, allowed_types.clone()))
                    } else {
                        None
                    }
                }))
                .filter(|(src_ctrl, player_rel, _)| match player_rel {
                    crate::program::PlayerRelation::Controller => *src_ctrl == active,
                    crate::program::PlayerRelation::Opponent => *src_ctrl != active,
                    crate::program::PlayerRelation::AnyParticipant => true,
                })
                .collect();
        // Permanents that match NONE of the allowed types for an active OnlyUntapChosenType rule
        // can never untap this step regardless of which type is chosen.
        for (_, _, allowed_types) in &type_choice_rules {
            for cand in evaluated.objects.values() {
                if cand.zone == ObjectZone::Battlefield
                    && cand.controller == Some(active)
                    && !excluded.contains(&cand.object)
                    && !next.skip_next_controller_untap.contains(&cand.object)
                    && next
                        .window
                        .cards()
                        .get(cand.object)
                        .and_then(GameObject::tapped)
                        == Some(true)
                    && !allowed_types.iter().any(|ct| cand.has_type(*ct))
                {
                    excluded.insert(cand.object);
                }
            }
        }
        // Check CR 502.3 "you may choose not to untap", positive UntapCap rules, and
        // OnlyUntapChosenType rules before consuming skip_next_controller_untap or stun counters.
        if turn.is_some() && next.untap_keep_tapped.is_none() {
            let truly_optional: BTreeSet<ObjectId> = evaluated
                .objects
                .values()
                .filter(|source| {
                    source.zone == ObjectZone::Battlefield
                        && source.controller == Some(active)
                        && !excluded.contains(&source.object)
                        && !next.skip_next_controller_untap.contains(&source.object)
                        && next
                            .window
                            .cards()
                            .get(source.object)
                            .and_then(GameObject::tapped)
                            == Some(true)
                        && source.has_battlefield_rule(|rule| {
                            matches!(
                                rule,
                                crate::characteristics::StaticContinuousAbility::UntapRule {
                                    rule: crate::characteristics::StaticUntapRule::MayChooseNotToUntapSource,
                                    ..
                                }
                            )
                        })
                })
                .map(|source| source.object)
                .collect();
            let mut optional_keep_tapped = truly_optional.clone();
            let mut untap_caps: Vec<(Vec<ObjectId>, usize)> = Vec::new();
            for (max, filter) in nonzero_caps {
                let empty_excluded = BTreeSet::new();
                let mut matching: Vec<ObjectId> = evaluated
                    .objects
                    .values()
                    .filter(|cand| {
                        cand.zone == ObjectZone::Battlefield
                            && cand.controller == Some(active)
                            && !excluded.contains(&cand.object)
                            && !next.skip_next_controller_untap.contains(&cand.object)
                            && next
                                .window
                                .cards()
                                .get(cand.object)
                                .and_then(GameObject::tapped)
                                == Some(true)
                            && filter.matches_static_characteristics(cand, &empty_excluded, || {
                                Some(cand.defined.mana_value.clone())
                            })
                    })
                    .map(|cand| cand.object)
                    .collect();
                matching.sort();
                let cap = usize::from(max);
                if matching.len() > cap {
                    optional_keep_tapped.extend(matching.iter().copied());
                    untap_caps.push((matching, cap));
                }
            }
            let mut untap_type_choices: Vec<Vec<Vec<ObjectId>>> = Vec::new();
            for (_, _, allowed_types) in &type_choice_rules {
                let mut eligible: Vec<&crate::characteristics::ObjectCharacteristics> = evaluated
                    .objects
                    .values()
                    .filter(|cand| {
                        cand.zone == ObjectZone::Battlefield
                            && cand.controller == Some(active)
                            && !excluded.contains(&cand.object)
                            && !next.skip_next_controller_untap.contains(&cand.object)
                            && next
                                .window
                                .cards()
                                .get(cand.object)
                                .and_then(GameObject::tapped)
                                == Some(true)
                    })
                    .collect();
                eligible.sort_by_key(|c| c.object);
                if !eligible.is_empty() {
                    let mut subsets: Vec<Vec<ObjectId>> = Vec::with_capacity(allowed_types.len());
                    for ct in allowed_types {
                        let subset: Vec<ObjectId> = eligible
                            .iter()
                            .filter(|c| c.has_type(*ct))
                            .map(|c| c.object)
                            .collect();
                        subsets.push(subset);
                    }
                    optional_keep_tapped.extend(eligible.iter().map(|c| c.object));
                    untap_type_choices.push(subsets);
                }
            }
            if !optional_keep_tapped.is_empty() {
                let frame = UntapKeepTappedFrame {
                    revision: next.revision,
                    chooser: active,
                    objects: optional_keep_tapped.into_iter().collect(),
                    optional_objects: truly_optional,
                    untap_caps,
                    untap_type_choices,
                };
                return Ok(RulesTransition::new(next, Some(frame), append));
            }
        }
        if let Some(chosen_keep) = next.untap_keep_tapped.take() {
            excluded.extend(chosen_keep);
        }
        next.untap_preface_done = false;
        next.skip_next_controller_untap.retain(|id| {
            let Some(card) = next
                .window
                .cards()
                .get(*id)
                .filter(|card| card.zone() == ObjectZone::Battlefield)
            else {
                return false;
            };
            if card.controller() == Some(active) {
                excluded.insert(*id);
                false
            } else {
                true
            }
        });
        let mut additional: BTreeSet<ObjectId> = evaluated.objects.values()
            .filter(|source| source.controller.is_some_and(|controller| controller != active)
                && source.has_battlefield_rule(|ability| {
                    matches!(ability, crate::characteristics::StaticContinuousAbility::UntapRule { rule: crate::characteristics::StaticUntapRule::UntapDuringOtherPlayersUntap, .. })
                }))
            .map(|source| source.object)
            .collect();
        for source in evaluated.objects.values() {
            let Some(source_controller) = source.controller else {
                continue;
            };
            if source_controller == active || source.zone != ObjectZone::Battlefield {
                continue;
            }
            for ability in source.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::UntapRule {
                    rule:
                        crate::characteristics::StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(
                            selector,
                        ),
                    ..
                } = ability
                {
                    for candidate in evaluated.objects.values() {
                        if candidate.zone == ObjectZone::Battlefield
                            && crate::characteristics::selector_matches_permanent(
                                next.window.cards(),
                                &evaluated,
                                source.object,
                                source_controller,
                                selector,
                                candidate.object,
                                &next.name_rules,
                            )
                        {
                            additional.insert(candidate.object);
                        }
                    }
                }
            }
        }
        for (source_controller, ability) in
            evaluated.emblem_rules.iter().map(|(s, a)| (*s, a)).chain(
                next.temporary_rules.iter().filter_map(|tr| {
                    let ab = next.active_temporary_static(tr, &evaluated)?;
                    Some((tr.controller, ab))
                }),
            )
        {
            if source_controller == active {
                continue;
            }
            if let crate::characteristics::StaticContinuousAbility::UntapRule {
                rule:
                    crate::characteristics::StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(
                        selector,
                    ),
                ..
            } = ability
            {
                for candidate in evaluated.objects.values() {
                    if candidate.zone == ObjectZone::Battlefield
                        && crate::characteristics::selector_matches_permanent(
                            next.window.cards(),
                            &evaluated,
                            ObjectId::SENTINEL,
                            source_controller,
                            selector,
                            candidate.object,
                            &next.name_rules,
                        )
                    {
                        additional.insert(candidate.object);
                    }
                }
            }
        }
        // CR 614.1a / 502.3: Active `ReplaceableEvent::Untap` + `RemoveAllCountersInstead(kind)`
        // replacements (e.g. Freyalise's Winds).
        let mut untap_replacement_occurrences = Vec::new();
        {
            let excluded_subtypes = BTreeSet::new();
            struct UntapCounterRule {
                src: Option<ObjectId>,
                rule_ctrl: SeatId,
                filter: crate::program::ObjectFilter,
                during_ctrl_step: bool,
                cond: Option<crate::toolbox::ConditionExpr>,
                kind: CounterKind,
            }
            let mut active_untap_counter_rules: Vec<UntapCounterRule> = Vec::new();
            for perm in evaluated
                .objects
                .values()
                .filter(|p| p.zone == ObjectZone::Battlefield)
            {
                if let Some(ctrl) = perm.controller {
                    for ab in perm.active_battlefield_rules() {
                        if let crate::characteristics::StaticContinuousAbility::EventReplacement {
                            event:
                                crate::characteristics::ReplaceableEvent::Untap {
                                    filter,
                                    during_controllers_untap_step,
                                },
                            condition,
                            action:
                                crate::characteristics::StaticReplacementAction::RemoveAllCountersInstead(
                                    kind,
                                ),
                            ..
                        } = ab
                        {
                            active_untap_counter_rules.push(UntapCounterRule {
                                src: Some(perm.object),
                                rule_ctrl: ctrl,
                                filter: *filter,
                                during_ctrl_step: *during_controllers_untap_step,
                                cond: condition.as_deref().cloned(),
                                kind: *kind,
                            });
                        }
                    }
                }
            }
            for active_rule in &next.temporary_rules {
                if let Some(crate::characteristics::StaticContinuousAbility::EventReplacement {
                    event:
                        crate::characteristics::ReplaceableEvent::Untap {
                            filter,
                            during_controllers_untap_step,
                        },
                    condition,
                    action:
                        crate::characteristics::StaticReplacementAction::RemoveAllCountersInstead(kind),
                    ..
                }) = next.active_temporary_static(active_rule, &evaluated)
                {
                    active_untap_counter_rules.push(UntapCounterRule {
                        src: active_rule.source_object,
                        rule_ctrl: active_rule.controller,
                        filter: *filter,
                        during_ctrl_step: *during_controllers_untap_step,
                        cond: condition.as_deref().cloned(),
                        kind: *kind,
                    });
                }
            }
            if !active_untap_counter_rules.is_empty() {
                let tapped_candidates: Vec<(ObjectId, SeatId)> = next
                    .window
                    .cards()
                    .iter()
                    .filter_map(|object| {
                        let ctrl = object.controller()?;
                        if (ctrl == active || additional.contains(&object.id()))
                            && object.tapped() == Some(true)
                            && !excluded.contains(&object.id())
                        {
                            Some((object.id(), ctrl))
                        } else {
                            None
                        }
                    })
                    .collect();
                for (id, obj_ctrl) in tapped_candidates {
                    let Some(perm_view) = evaluated.get(id) else {
                        continue;
                    };
                    let mut matched_kind: Option<CounterKind> = None;
                    for rule in &active_untap_counter_rules {
                        if rule.during_ctrl_step && obj_ctrl != active {
                            continue;
                        }
                        if !next.counters_of_kind(id, rule.kind).is_positive() {
                            continue;
                        }
                        if !next.matches_object_filter(
                            rule.filter,
                            perm_view,
                            rule.rule_ctrl,
                            rule.src,
                            &excluded_subtypes,
                            &evaluated,
                        ) {
                            continue;
                        }
                        let cond_ok = rule.cond.as_ref().is_none_or(|c| {
                            next.eval_static_source_condition_at(
                                &evaluated,
                                c,
                                rule.src,
                                rule.rule_ctrl,
                                Some(obj_ctrl),
                            )
                        });
                        if cond_ok {
                            matched_kind = Some(rule.kind);
                            break;
                        }
                    }
                    if let Some(kind) = matched_kind {
                        excluded.insert(id);
                        if !next.permanent_counter_removal_prevented(
                            &before.view().evaluated,
                            id,
                            kind,
                        ) && let Some(occ) = next.remove_all_counters_of_kind(id, kind)
                        {
                            untap_replacement_occurrences.push(occ);
                        }
                    }
                }
            }
        }
        // CR 122.1d: If a permanent with a stun counter on it would become untapped,
        // instead remove a stun counter from it.
        let mut stun_occurrences = Vec::new();
        let stun_candidates: Vec<ObjectId> = next
            .window
            .cards()
            .iter()
            .filter(|object| {
                (object.controller() == Some(active) || additional.contains(&object.id()))
                    && object.tapped() == Some(true)
                    && !excluded.contains(&object.id())
                    && next
                        .counters_of_kind(object.id(), CounterKind::Stun)
                        .is_positive()
            })
            .map(GameObject::id)
            .collect();
        for id in stun_candidates {
            excluded.insert(id);
            if next.permanent_counter_removal_prevented(
                &before.view().evaluated,
                id,
                CounterKind::Stun,
            ) {
                continue;
            }
            let prev = next.counters_of_kind(id, CounterKind::Stun);
            let after = prev.minus(&1.into());
            if let Some(map) = next
                .characteristics
                .named_permanent_counters_mut(CounterKind::Stun)
            {
                if after.is_positive() {
                    map.insert(id, after.clone());
                } else {
                    map.remove(&id);
                }
            }
            stun_occurrences.push(RulesOccurrence::PermanentCounterChanged {
                object: id,
                kind: CounterKind::Stun,
                before: prev,
                after,
            });
        }
        let (window, changes) = next.window.untap_active_with_changes(
            next.window.revision(),
            &excluded,
            &additional,
        )?;
        next.window = window;
        if !changes.is_empty()
            || !stun_occurrences.is_empty()
            || !untap_replacement_occurrences.is_empty()
        {
            let mut occurrences = status_occurrences(changes, StatusReason::UntapTurn);
            occurrences.extend(untap_replacement_occurrences);
            occurrences.extend(stun_occurrences);
            next.emit_from(
                EventCause::UntapTurn {
                    active: self.window.active_player(),
                },
                &before,
                turn,
                &mut append,
                |_, _, _| Ok(occurrences),
            )?;
        }
        Ok(RulesTransition::new(next, None, append))
    }

    /// Remove all counters of `kind` from `object`, returning a `PermanentCounterChanged`
    /// occurrence if at least one counter was removed.
    pub(super) fn remove_all_counters_of_kind(
        &mut self,
        object: ObjectId,
        kind: CounterKind,
    ) -> Option<RulesOccurrence> {
        let prev = self.counters_of_kind(object, kind);
        if !prev.is_positive() {
            return None;
        }
        match kind {
            CounterKind::PlusOne => {
                self.characteristics.clear_pt_counters(object, true);
            }
            CounterKind::MinusOne => {
                self.characteristics.clear_pt_counters(object, false);
            }
            _ => {
                if let Some(map) = self.characteristics.named_permanent_counters_mut(kind) {
                    map.remove(&object);
                }
            }
        }
        Some(RulesOccurrence::PermanentCounterChanged {
            object,
            kind,
            before: prev,
            after: 0.into(),
        })
    }

    /// CR 122.1d: Untap selected battlefield permanents, replacing each untap of a permanent
    /// with a stun counter by removing one stun counter instead.
    pub(super) fn untap_for_effect_with_stun(
        &mut self,
        entry: StackEntryId,
        objects: &[ObjectId],
    ) -> Result<Vec<RulesOccurrence>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut untapping = Vec::with_capacity(objects.len());
        let mut stun_occurrences = Vec::new();
        for &id in objects {
            if evaluated.get(id).is_some_and(|obj| obj.cannot_be_untapped) {
                continue;
            }
            if self.window.cards().get(id).and_then(GameObject::tapped) == Some(true)
                && self.counters_of_kind(id, CounterKind::Stun).is_positive()
            {
                if self.permanent_counter_removal_prevented(&evaluated, id, CounterKind::Stun) {
                    continue;
                }
                let prev = self.counters_of_kind(id, CounterKind::Stun);
                let after = prev.minus(&1.into());
                if let Some(map) = self
                    .characteristics
                    .named_permanent_counters_mut(CounterKind::Stun)
                {
                    if after.is_positive() {
                        map.insert(id, after.clone());
                    } else {
                        map.remove(&id);
                    }
                }
                stun_occurrences.push(RulesOccurrence::PermanentCounterChanged {
                    object: id,
                    kind: CounterKind::Stun,
                    before: prev,
                    after,
                });
            } else {
                untapping.push(id);
            }
        }
        let mut occurrences = if untapping.is_empty() {
            Vec::new()
        } else {
            let (window, changes) = self.window.untap_for_effect(entry, &untapping)?;
            self.window = window;
            status_occurrences(changes, StatusReason::Effect)
        };
        occurrences.extend(stun_occurrences);
        Ok(occurrences)
    }
}

impl EffectWindow {
    /// CR 701.49 / CR 505.5: Roll a six-sided die to visit Attractions controlled by `player`.
    /// When `forced_result` is `Some(1..=6)`, uses that result; otherwise rolls deterministically.
    /// Emits `DieRolled`, `AttractionEvent(RolledToVisit)`, and `AttractionEvent(Visited)` for
    /// each controlled Attraction whose lit lights include the roll result.
    pub(crate) fn perform_roll_to_visit_attractions(
        &mut self,
        player: SeatId,
        forced_result: Option<u8>,
        cause: EventCause,
        next_turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<Option<u8>, EffectError> {
        let current = self.evaluated_characteristics()?;
        let mut controlled_attractions: Vec<(ObjectId, u8)> = current
            .objects
            .iter()
            .filter_map(|(&id, obj)| {
                if obj.zone == ObjectZone::Battlefield
                    && obj.controller == Some(player)
                    && obj
                        .defined
                        .artifact_subtypes
                        .contains(&crate::program::ArtifactSubtype::Attraction)
                {
                    let lights = self
                        .window
                        .cards()
                        .get(id)
                        .and_then(|c| c.card_id())
                        .and_then(|cid| self.programs.get(&cid))
                        .map_or(0, |prog| prog.attraction_lights);
                    Some((id, lights))
                } else {
                    None
                }
            })
            .collect();
        if controlled_attractions.is_empty() && forced_result.is_none() {
            return Ok(None);
        }
        controlled_attractions.sort_by_key(|&(id, _)| id);
        let result = forced_result.map(|r| r.clamp(1, 6)).unwrap_or_else(|| {
            let seed = self
                .current_turn_number
                .wrapping_mul(31)
                .wrapping_add(self.window.revision())
                .wrapping_add(controlled_attractions.len() as u64);
            ((seed % 6) as u8) + 1
        });
        let visited_ids: Vec<ObjectId> = controlled_attractions
            .into_iter()
            .filter(|&(_, lights)| (lights & (1u8 << result)) != 0)
            .map(|(id, _)| id)
            .collect();
        if !visited_ids.is_empty() {
            let delta = RulesInteger::from_usize(visited_ids.len());
            self.state_tracks.add_int(
                crate::toolbox::StateTrackKey::Player(
                    player,
                    "visited_attractions_this_turn".to_owned(),
                ),
                &delta,
            );
            self.characteristics.add_player_state_track_int(
                player,
                "visited_attractions_this_turn".to_owned(),
                &delta,
            );
        }
        let before = self.rules_snapshot(next_turn)?;
        self.emit_from(cause.clone(), &before, next_turn, append, |_, _, _| {
            let mut occs = Vec::with_capacity(2 + visited_ids.len());
            occs.push(RulesOccurrence::DieRolled {
                player,
                sides: 6,
                result: u16::from(result),
            });
            occs.push(RulesOccurrence::AttractionEvent {
                player,
                attraction: None,
                kind: crate::occurrence::AttractionEventKind::RolledToVisit { result },
            });
            for &attr_id in &visited_ids {
                occs.push(RulesOccurrence::AttractionEvent {
                    player,
                    attraction: Some(attr_id),
                    kind: crate::occurrence::AttractionEventKind::Visited,
                });
            }
            Ok(occs)
        })?;
        let mut to_phase_in = Vec::new();
        let mut remaining_holds = Vec::with_capacity(self.phased_out_until_visit_roll.len());
        for (obj_id, roller, max_roll) in std::mem::take(&mut self.phased_out_until_visit_roll) {
            if roller == player && result <= max_roll {
                to_phase_in.push(obj_id);
            } else {
                remaining_holds.push((obj_id, roller, max_roll));
            }
        }
        self.phased_out_until_visit_roll = remaining_holds;
        if !to_phase_in.is_empty() {
            let still_locked: BTreeSet<ObjectId> = self
                .phased_out_until_source_leaves
                .values()
                .flat_map(|entries| entries.iter().map(|(id, _)| *id))
                .chain(
                    self.phased_out_until_visit_roll
                        .iter()
                        .map(|(id, _, _)| *id),
                )
                .collect();
            to_phase_in.retain(|id| !still_locked.contains(id));
            if !to_phase_in.is_empty() {
                let before_phase = self.rules_snapshot(next_turn)?;
                let returned = self.window.phase_in(&to_phase_in)?;
                if !returned.is_empty() {
                    self.emit_from(cause, &before_phase, next_turn, append, |_, _, _| {
                        Ok(vec![RulesOccurrence::Phased {
                            objects: returned,
                            out: false,
                        }])
                    })?;
                }
            }
        }
        Ok(Some(result))
    }

    /// Roll to visit Attractions for `player` (CR 701.49 / CR 505.5), returning the roll result.
    pub(crate) fn roll_to_visit_attractions_now(
        &mut self,
        player: SeatId,
        forced_result: Option<u8>,
        position: crate::turn::TurnPosition,
    ) -> Result<u8, EffectError> {
        let mut append = RulesJournal::default();
        let cause = EventCause::StepBegan { position };
        let res = self
            .perform_roll_to_visit_attractions(player, forced_result, cause, None, &mut append)?
            .unwrap_or(1);
        Ok(res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        mana::FloatingMana,
        occurrence::{RulesRecord, TriggerError},
        turn::TurnStart,
    };

    fn completed_cleanup(positive: bool) -> (EffectWindow, TurnScheduler, TurnScheduler) {
        let a = SeatId(0);
        let b = SeatId(1);
        let c = SeatId(2);
        let old = TurnScheduler::new(
            TurnStart {
                number: 1,
                step: Step::Cleanup,
            },
            false,
        )
        .unwrap();
        let amount = if positive { 2 } else { 0 };
        let state = EffectWindow::new(GameSeed::with_uniform_life(
            vec![b, c, a],
            c,
            vec![],
            vec![],
            vec![
                FloatingMana {
                    player: b,
                    mana_type: ManaType::White,
                    amount: amount.into(),
                },
                FloatingMana {
                    player: c,
                    mana_type: ManaType::Green,
                    amount: amount.into(),
                },
                FloatingMana {
                    player: a,
                    mana_type: ManaType::Colourless,
                    amount: 0.into(),
                },
            ],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary(),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        ))
        .unwrap();
        // Disclosed prepared calendar resource unit, then actual cleanup/check completion.
        let state = state
            .enter_turn_step(state.revision(), c, false, false)
            .unwrap()
            .into_state();
        let (
            state,
            RuleResult::Complete {
                completion: RuleCompletion::Checks(completed),
                ..
            },
            _,
        ) = state
            .begin_cleanup(state.revision(), &old)
            .unwrap()
            .into_parts()
        else {
            panic!()
        };
        let next = old
            .complete_work(WorkCompleted::Cleanup {
                priority_required: completed.performed() || completed.waiting_triggers(),
            })
            .unwrap();
        (state, old, next)
    }

    #[test]
    fn zero_only_pool_clear_is_bookkeeping_and_allocates_only_the_real_step_event() {
        let (state, old, next) = completed_cleanup(false);
        let clocks = (
            state.revision(),
            state.window.revision(),
            state.window.cards().revision(),
        );
        let (state, (), append) = state
            .enter_calendar(state.revision(), Some(&old), &next, SeatId(0))
            .unwrap()
            .into_parts();
        assert!(state.mana.is_empty());
        assert_eq!(state.revision(), clocks.0 + 2);
        assert_eq!(state.window.revision(), clocks.1 + 2);
        assert_eq!(state.window.cards().revision(), clocks.2 + 1);
        let [RulesRecord::Event(event)] = append.records.as_slice() else {
            panic!()
        };
        assert!(
            matches!(event.cause, EventCause::StepBegan { position } if position.step == Step::Untap)
        );
        assert_eq!(event.occurrences.len(), 1);
    }

    #[test]
    fn late_step_identity_failure_discards_the_prior_tentative_whole_pool_clear() {
        let (mut state, old, next) = completed_cleanup(true);
        state.triggers.set_test_next_event(u64::MAX - 1);
        let saved = state.clone();
        assert_eq!(
            state.enter_calendar(state.revision(), Some(&old), &next, SeatId(0)),
            Err(EffectError::Trigger(TriggerError::EventIdentityExhausted))
        );
        assert_eq!(state, saved);
        assert_eq!(state.window.active_player(), SeatId(2));
        assert_eq!(state.mana(SeatId(1), ManaType::White), 2.into());
        assert_eq!(state.mana(SeatId(2), ManaType::Green), 2.into());
    }
}
