//! Actual calendar entry, ended-boundary resources and combat occurrence capture.
use super::*;
use crate::{
    effects::occurrence_flow::status_occurrences,
    occurrence::{EventCause, RulesOccurrence, StatusReason},
    turn::{Step, TurnStage},
};

/// Preserve the full rules count without allocating one entry per extra step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct AdditionalSteps(std::collections::VecDeque<StepRun>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct StepRun {
    next: Step,
    beginning: bool,
    remaining: RulesInteger,
}

impl AdditionalSteps {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(super) fn clear(&mut self) {
        self.0.clear()
    }
    pub(super) fn push_front(&mut self, step: Step) {
        self.0.push_front(StepRun {
            next: step,
            beginning: false,
            remaining: 1.into(),
        });
    }
    pub(super) fn push_repeated(&mut self, step: Step, beginning: bool, count: RulesInteger) {
        if !count.is_positive() {
            return;
        }
        self.0.push_back(StepRun {
            next: if beginning { Step::Untap } else { step },
            beginning,
            remaining: if beginning {
                count.times(&3.into())
            } else {
                count
            },
        });
    }
    // The auxiliary count is a machine-sized diagnostic only. Scheduling uses
    // the arbitrary-precision value above.
    pub(super) fn display_count(&self) -> usize {
        self.0.iter().fold(0usize, |n, r| {
            n.saturating_add(r.remaining.to_usize().unwrap_or(usize::MAX))
        })
    }
    fn pop_front(&mut self) -> Option<Step> {
        let run = self.0.front_mut()?;
        let next = run.next;
        run.remaining = run.remaining.minus(&1.into());
        if !run.remaining.is_positive() {
            self.0.pop_front();
        } else if run.beginning {
            run.next = match next {
                Step::Untap => Step::Upkeep,
                Step::Upkeep => Step::Draw,
                Step::Draw => Step::Untap,
                _ => unreachable!(),
            };
        }
        Some(next)
    }
}

#[test]
fn additional_steps_preserve_large_counts_beginnings_and_preemption() {
    let mut steps = AdditionalSteps::default();
    steps.push_repeated(Step::Draw, false, 0.into());
    assert!(steps.is_empty());
    steps.push_repeated(Step::Draw, false, 65.into());
    steps.push_repeated(Step::Untap, true, 257.into());
    steps.push_front(Step::PrecombatMain);
    assert_eq!(steps.display_count(), 65 + 257 * 3 + 1);
    assert_eq!(steps.pop_front(), Some(Step::PrecombatMain));
    for _ in 0..65 {
        assert_eq!(steps.pop_front(), Some(Step::Draw));
    }
    for _ in 0..257 {
        for expected in [Step::Untap, Step::Upkeep, Step::Draw] {
            assert_eq!(steps.pop_front(), Some(expected));
        }
    }
    assert!(steps.is_empty());
    let huge = RulesInteger::from_usize(usize::MAX).plus(&1.into());
    steps.push_repeated(Step::Upkeep, false, huge);
    assert_eq!(steps.0.len(), 1);
    assert_eq!(steps.pop_front(), Some(Step::Upkeep));
    assert_eq!(
        steps.0.front().unwrap().remaining,
        RulesInteger::from_usize(usize::MAX)
    );
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ManaConversionContinuation {
    StepTransition {
        next_turn: crate::turn::TurnScheduler,
        preselected_active: Option<SeatId>,
    },
    EmptyManaPool,
}

/// Pending CR 616.1 choice when a player controls multiple distinct `ConvertUnspentMana`
/// replacement effects (e.g. Kruphix, God of Horizons and Omnath, Locus of All) as unspent mana
/// would be lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingManaConversion {
    pub(super) continuation: ManaConversionContinuation,
    /// Remaining `(seat, distinct_targets)` prompts in APNAP/effect order; index 0 is active.
    pub(super) queue: Vec<(SeatId, Vec<ManaType>)>,
    pub(super) chosen: BTreeMap<SeatId, ManaType>,
}

fn mana_conversion_option_label(target: ManaType) -> String {
    match target {
        ManaType::White => "Convert unspent mana to white".to_owned(),
        ManaType::Blue => "Convert unspent mana to blue".to_owned(),
        ManaType::Black => "Convert unspent mana to black".to_owned(),
        ManaType::Red => "Convert unspent mana to red".to_owned(),
        ManaType::Green => "Convert unspent mana to green".to_owned(),
        ManaType::Colourless => "Convert unspent mana to colorless".to_owned(),
    }
}

impl EffectWindow {
    fn lifecycle_player_relation_matches(
        &self,
        rel: crate::program::PlayerRelation,
        rule_ctrl: SeatId,
        candidate: SeatId,
    ) -> Result<bool, EffectError> {
        Ok(match rel {
            crate::program::PlayerRelation::Controller => candidate == rule_ctrl,
            crate::program::PlayerRelation::Opponent => {
                self.opponents_of(rule_ctrl)?.contains(&candidate)
            }
            crate::program::PlayerRelation::OtherPlayer => candidate != rule_ctrl,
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
                crate::program::PlayerRelation::Opponent => {
                    self.opponents_of(ctrl).unwrap_or_default()
                }
                crate::program::PlayerRelation::OtherPlayer => self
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
                        crate::characteristics::StaticModifierRule::RetainMana {
                            colors,
                            include_colorless,
                            players,
                        },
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
        for object in current.objects.values().filter(|p| {
            p.zone == ObjectZone::Battlefield
                && self.window.cards().phased_out_under(p.object).is_none()
        }) {
            let Some(player) = object.controller else {
                continue;
            };
            for ability in object.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::RetainMana {
                            colors,
                            include_colorless,
                            players,
                        },
                    ..
                } = ability
                {
                    insert_mask(&mut retained, player, *colors, *include_colorless, *players);
                }
            }
        }
        for (player, ability) in &current.emblem_rules {
            if let crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::RetainMana {
                        colors,
                        include_colorless,
                        players,
                    },
                ..
            } = ability
            {
                insert_mask(
                    &mut retained,
                    *player,
                    *colors,
                    *include_colorless,
                    *players,
                );
            }
        }
        retained
    }

    pub(super) fn converted_unspent_mana_options(
        &self,
        current: &EvaluatedCharacteristics,
    ) -> BTreeMap<SeatId, Vec<ManaType>> {
        let mut by_seat: BTreeMap<SeatId, BTreeSet<ManaType>> = BTreeMap::new();
        for active in &self.temporary_rules {
            if let Some(ability) = self.active_temporary_static(active, current)
                && let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::ConvertUnspentMana(target),
                    ..
                } = ability
            {
                by_seat
                    .entry(active.controller)
                    .or_default()
                    .insert(*target);
            }
        }
        for object in current.objects.values().filter(|p| {
            p.zone == ObjectZone::Battlefield
                && self.window.cards().phased_out_under(p.object).is_none()
        }) {
            let Some(player) = object.controller else {
                continue;
            };
            for ability in object.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::ConvertUnspentMana(target),
                    ..
                } = ability
                {
                    by_seat.entry(player).or_default().insert(*target);
                }
            }
        }
        for (player, ability) in &current.emblem_rules {
            if let crate::characteristics::StaticContinuousAbility::Modifier {
                rule: crate::characteristics::StaticModifierRule::ConvertUnspentMana(target),
                ..
            } = ability
            {
                by_seat.entry(*player).or_default().insert(*target);
            }
        }
        by_seat
            .into_iter()
            .map(|(seat, targets)| (seat, targets.into_iter().collect()))
            .collect()
    }

    pub(super) fn has_unspent_mana_burn(&self, current: &EvaluatedCharacteristics) -> bool {
        let is_burn = |ability: &crate::characteristics::StaticContinuousAbility| {
            matches!(
                ability,
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::UnspentManaLossCausesLifeLoss,
                    ..
                }
            )
        };
        if self.temporary_rules.iter().any(|active| {
            self.active_temporary_static(active, current)
                .is_some_and(is_burn)
        }) {
            return true;
        }
        if current.objects.values().any(|p| {
            p.zone == ObjectZone::Battlefield
                && self.window.cards().phased_out_under(p.object).is_none()
                && p.has_battlefield_rule(is_burn)
        }) {
            return true;
        }
        current
            .emblem_rules
            .iter()
            .any(|(_, ability)| is_burn(ability))
    }

    pub(super) fn has_any_unspent_mana(&self) -> bool {
        !self.mana.is_empty()
            || !self.floating_mana.half_mana.is_empty()
            || !self.floating_mana.infinite_colorless.is_empty()
    }

    pub(super) fn seat_has_any_unspent_mana(&self, seat: SeatId) -> bool {
        self.mana
            .iter()
            .any(|(&(p, _), amt)| p == seat && amt.is_positive())
            || self
                .floating_mana
                .half_mana
                .iter()
                .any(|(&(p, _), amt)| p == seat && amt.is_positive())
            || self.floating_mana.infinite_colorless.contains(&seat)
    }

    fn seat_has_convertible_step_mana(
        &self,
        seat: SeatId,
        ended_step: Step,
        retained: &BTreeSet<(SeatId, ManaType)>,
    ) -> bool {
        let mut retained_lots: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
        for (_, lot) in self.floating_mana_lots() {
            if lot.player != seat {
                continue;
            }
            let survives = matches!(lot.effect, crate::mana::ManaSpendEffect::RetainUntilCleanup)
                || (ended_step != Step::EndCombat
                    && matches!(
                        lot.effect,
                        crate::mana::ManaSpendEffect::RetainUntilEndOfCombat
                    ));
            if survives {
                let entry = retained_lots
                    .entry(lot.mana_type)
                    .or_insert_with(|| RulesInteger::from(0));
                *entry = entry.plus(&lot.remaining);
            }
        }
        for (&(p, kind), amount) in &self.mana {
            if p != seat || !amount.is_positive() || retained.contains(&(seat, kind)) {
                continue;
            }
            let keep = retained_lots
                .get(&kind)
                .cloned()
                .unwrap_or_else(|| RulesInteger::from(0));
            if amount.minus(&keep).is_positive() {
                return true;
            }
        }
        for (&(p, kind), amount) in &self.floating_mana.half_mana {
            if p == seat && amount.is_positive() && !retained.contains(&(seat, kind)) {
                return true;
            }
        }
        self.floating_mana.infinite_colorless.contains(&seat)
            && !retained.contains(&(seat, ManaType::Colourless))
    }

    pub(crate) fn maybe_suspend_step_mana_conversion(
        &mut self,
        previous_turn: &TurnScheduler,
        next_turn: &TurnScheduler,
        preselected_active: Option<SeatId>,
    ) -> Result<bool, EffectError> {
        if !self.has_any_unspent_mana() || self.resolved_step_mana_conversions.is_some() {
            return Ok(false);
        }
        let current = self.evaluated_characteristics()?;
        let retained = self.retained_mana_types(&current);
        let options = self.converted_unspent_mana_options(&current);
        let ended_step = previous_turn.position().step;
        let mut queue = Vec::new();
        for seat in self.window.apnap_players()? {
            if let Some(targets) = options.get(&seat)
                && targets.len() >= 2
                && self.seat_has_convertible_step_mana(seat, ended_step, &retained)
            {
                queue.push((seat, targets.clone()));
            }
        }
        if queue.is_empty() {
            return Ok(false);
        }
        self.pending_mana_conversion = Some(Box::new(PendingManaConversion {
            continuation: ManaConversionContinuation::StepTransition {
                next_turn: next_turn.clone(),
                preselected_active,
            },
            queue,
            chosen: BTreeMap::new(),
        }));
        Ok(true)
    }

    pub(crate) fn has_pending_mana_conversion(&self) -> bool {
        self.pending_mana_conversion.is_some()
    }

    pub(super) fn pending_mana_conversion_decision(&self) -> Option<EffectDecision> {
        let work = self.pending_mana_conversion.as_ref()?;
        let (chooser, targets) = work.queue.first()?;
        let (entry, instruction) = self
            .resolution_cursor()
            .map(|c| (c.entry, c.instruction))
            .or_else(|| self.window.resolving().map(|e| (e.id(), 0)))
            .unwrap_or((StackEntryId::entry_replacement_creator(), 0));
        Some(EffectDecision::PromptChoice(
            crate::toolbox::PromptChoiceFrame {
                revision: self.revision,
                entry,
                instruction,
                chooser: *chooser,
                category: crate::toolbox::ChoiceCategory::Generic,
                domain: crate::toolbox::ResolvedPromptDomain::Options {
                    labels: targets
                        .iter()
                        .copied()
                        .map(mana_conversion_option_label)
                        .collect(),
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                },
            },
        ))
    }

    pub(super) fn resume_mana_conversion(
        &self,
        expected: u64,
        frame: &crate::toolbox::PromptChoiceFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_mana_conversion_decision().as_ref()
            != Some(&EffectDecision::PromptChoice(frame.clone()))
        {
            return Err(EffectError::WrongResolutionFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::PromptChoice(crate::toolbox::PromptChoiceReply::Options(indices)) =
            reply
        else {
            return Err(EffectError::WrongDecisionKind);
        };
        if indices.len() != 1 {
            return Err(EffectError::InvalidSelectionCount);
        }
        let chosen_idx = usize::from(indices[0]);
        let mut next = self.clone();
        next.revision = revision;
        let Some(mut work) = next.pending_mana_conversion.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        if work.queue.is_empty() {
            return Err(EffectError::WrongResolutionFrame);
        }
        let (seat, targets) = work.queue.remove(0);
        let Some(&chosen_mana) = targets.get(chosen_idx) else {
            return Err(EffectError::SelectionOutsideDomain);
        };
        work.chosen.insert(seat, chosen_mana);
        if !work.queue.is_empty() {
            next.pending_mana_conversion = Some(work);
            let next_frame = next
                .pending_mana_conversion_decision()
                .ok_or(EffectError::WrongResolutionFrame)?;
            return Ok(RuleProgress::new(
                next,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    draws: DrawJournal::default(),
                    frame: next_frame,
                    journal: DamageJournal::default(),
                    declarations: Vec::new(),
                    assignments: Vec::new(),
                },
                RulesJournal::default(),
            ));
        }
        match work.continuation {
            ManaConversionContinuation::StepTransition {
                next_turn,
                preselected_active,
            } => {
                next.resolved_step_mana_conversions = Some(work.chosen);
                next.deferred_turn_schedule = Some((next_turn, preselected_active));
                Ok(RuleProgress::new(
                    next,
                    RuleResult::Complete {
                        checks: CheckJournal::default(),
                        draws: DrawJournal::default(),
                        completion: RuleCompletion::Resolution,
                        journal: DamageJournal::default(),
                        declarations: Vec::new(),
                        assignments: Vec::new(),
                        permanent_entry: None,
                    },
                    RulesJournal::default(),
                ))
            }
            ManaConversionContinuation::EmptyManaPool => {
                next.resolved_empty_mana_conversions.extend(work.chosen);
                next.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )
            }
        }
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
                    crate::program::AffectedPlayers::YourTeam => {
                        crate::variants::are_teammates(&self.seat_teams, rule_ctrl, active)
                    }
                    crate::program::AffectedPlayers::StonedPlayers => self.is_player_stoned(active),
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
                    let matches_player = self.affected_players_matches(
                        player,
                        rule_ctrl,
                        Some(object.object),
                        active,
                    );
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
                            last_strike_damage: false,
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
        self.resolution_player_controls
            .retain(|(eid, _, _)| self.window.entries().iter().any(|e| e.id() == *eid));
        self.characteristics
            .pending_turn_face_up_before_events
            .retain(|eid, _| {
                self.window.entries().iter().any(|e| e.id() == *eid)
                    || self.window.resolving().is_some_and(|r| r.id() == *eid)
            });
        let mut matched_controls: Vec<(SeatId, SeatId, crate::toolbox::TurnControlScope, bool)> =
            Vec::new();
        let mut remaining_controls = Vec::with_capacity(self.pending_turn_controls.len());
        for entry in self.pending_turn_controls.drain(..) {
            if entry.0 == active && entry.2 == crate::toolbox::TurnControlScope::NextTurn {
                matched_controls.push(entry);
            } else {
                remaining_controls.push(entry);
            }
        }
        self.pending_turn_controls = remaining_controls;
        if let Some(&(controlled, controller, scope, _)) = matched_controls.last() {
            self.active_turn_controller = Some((controlled, controller, scope));
            let extra_turns_to_add = matched_controls
                .iter()
                .filter(|(_, _, _, extra)| *extra)
                .count();
            if extra_turns_to_add > 0 {
                let skip_extra_turn =
                    self.evaluated_characteristics()
                        .ok()
                        .is_some_and(|current| {
                            current.objects.values().any(|perm| {
                                let Some(ctrl) = perm.controller else {
                                    return false;
                                };
                                perm.zone == ObjectZone::Battlefield
                                    && perm.has_battlefield_rule(|ab| {
                                        matches!(
                                            ab,
                                            crate::characteristics::StaticContinuousAbility::EventReplacement {
                                                event: crate::characteristics::ReplaceableEvent::ExtraTurn {
                                                    player: rel
                                                },
                                                action: crate::characteristics::StaticReplacementAction::Skip,
                                                ..
                                            } if match rel {
                                                crate::program::AffectedPlayers::One(
                                                    crate::program::ResolvingPlayer::Controller,
                                                ) => active == ctrl,
                                                crate::program::AffectedPlayers::EachOtherPlayer => {
                                                    active != ctrl
                                                }
                                                crate::program::AffectedPlayers::EachOpponent => {
                                                    !crate::variants::are_teammates(
                                                        &self.seat_teams,
                                                        ctrl,
                                                        active,
                                                    )
                                                }
                                                crate::program::AffectedPlayers::YourTeam => {
                                                    crate::variants::are_teammates(
                                                        &self.seat_teams,
                                                        ctrl,
                                                        active,
                                                    )
                                                }
                                                crate::program::AffectedPlayers::StonedPlayers => {
                                                    self.is_player_stoned(active)
                                                }
                                                crate::program::AffectedPlayers::OpponentsOf(_)
                                                | crate::program::AffectedPlayers::EachPlayerExcept(_)
                                                | crate::program::AffectedPlayers::EachPlayer
                                                | crate::program::AffectedPlayers::One(_)
                                                | crate::program::AffectedPlayers::BoundSlot(_) => {
                                                    true
                                                }
                                            }
                                        )
                                    })
                            })
                        });
                if !skip_extra_turn {
                    for _ in 0..extra_turns_to_add {
                        self.extra_turns.push(crate::effects::QueuedExtraTurn {
                            seat: active,
                            schemes_cant_be_set_in_motion: false,
                        });
                    }
                }
            }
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
                    .rposition(|(controlled, _, scope, _)| {
                        *controlled == active
                            && *scope == crate::toolbox::TurnControlScope::NextCombatPhase
                    })
        {
            let (controlled, controller, scope, _) = self.pending_turn_controls.remove(pos);
            self.active_turn_controller = Some((controlled, controller, scope));
        }
    }

    /// Returns the effective decision-making controller for `seat` (CR 718).
    #[must_use]
    pub fn effective_controller_of(&self, seat: SeatId) -> SeatId {
        if let Some(resolving) = self.window.resolving() {
            let resolving_id = resolving.id();
            if let Some((_, _, controller)) = self
                .resolution_player_controls
                .iter()
                .rev()
                .find(|(eid, controlled, _)| *eid == resolving_id && *controlled == seat)
            {
                return *controller;
            }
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
            if self.table_variant.uses_shared_team_turns() && !self.seat_teams.is_empty() {
                let reverse_order = self.has_static_modifier(|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticModifierRule::ReverseTurnOrder
                    )
                });
                let table = self.window.participants();
                let order_all: Vec<SeatId> = self
                    .window
                    .original_turn_order_from(skipped_active)?
                    .collect();
                let mut team_order: Vec<crate::variants::TeamId> = Vec::new();
                for seat in &order_all {
                    if let Some(&team) = self.seat_teams.get(seat)
                        && !team_order.contains(&team)
                    {
                        team_order.push(team);
                    }
                }
                if team_order.is_empty() {
                    return Err(EffectError::WrongPhase);
                }
                let next_team = if reverse_order {
                    *team_order.last().ok_or(EffectError::WrongPhase)?
                } else if team_order.len() > 1 {
                    team_order[1]
                } else {
                    team_order[0]
                };
                let next_ordinary = self
                    .window
                    .original_participants()
                    .iter()
                    .copied()
                    .find(|s| self.seat_teams.get(s) == Some(&next_team) && table.contains(s))
                    .or_else(|| {
                        self.window
                            .original_participants()
                            .iter()
                            .copied()
                            .find(|s| self.seat_teams.get(s) == Some(&next_team))
                    })
                    .ok_or(EffectError::WrongPhase)?;
                self.resume_turn_order_at = Some(next_ordinary);
            } else {
                let next_ordinary = self
                    .window
                    .original_turn_order_from(skipped_active)?
                    .nth(1)
                    .ok_or(EffectError::WrongPhase)?;
                self.resume_turn_order_at = Some(next_ordinary);
            }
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
        let reverse_order = self.has_static_modifier(|rule| {
            matches!(
                rule,
                crate::characteristics::StaticModifierRule::ReverseTurnOrder
            )
        });
        let shared_teams =
            self.table_variant.uses_shared_team_turns() && !self.seat_teams.is_empty();
        if shared_teams {
            let order_all: Vec<SeatId> = self.window.original_turn_order_from(current)?.collect();
            let mut team_order: Vec<crate::variants::TeamId> = Vec::new();
            for seat in &order_all {
                if let Some(&team) = self.seat_teams.get(seat)
                    && !team_order.contains(&team)
                {
                    team_order.push(team);
                }
            }
            if team_order.is_empty() {
                return Err(EffectError::WrongPhase);
            }
            let lead_of_team = |team: crate::variants::TeamId| -> Option<SeatId> {
                self.window
                    .original_participants()
                    .iter()
                    .copied()
                    .find(|s| self.seat_teams.get(s) == Some(&team) && table.contains(s))
                    .or_else(|| {
                        self.window
                            .original_participants()
                            .iter()
                            .copied()
                            .find(|s| self.seat_teams.get(s) == Some(&team))
                    })
            };
            let ordinary = match self.resume_turn_order_at {
                Some(resume) => resume,
                None => {
                    let next_team = if reverse_order {
                        *team_order.last().ok_or(EffectError::WrongPhase)?
                    } else if team_order.len() > 1 {
                        team_order[1]
                    } else {
                        team_order[0]
                    };
                    lead_of_team(next_team).ok_or(EffectError::WrongPhase)?
                }
            };
            self.skipped_turns.clear();
            self.schemes_cant_be_set_in_motion_this_turn = false;
            while let Some(extra) = self.extra_turns.pop() {
                let extra_team_seats = self.team_seats_for(extra.seat);
                let living_extra: Vec<SeatId> = extra_team_seats
                    .iter()
                    .copied()
                    .filter(|s| table.contains(s))
                    .collect();
                if living_extra.is_empty() {
                    self.skipped_turns.extend(extra_team_seats);
                    continue;
                }
                // CR 805.8 + CR 614.10a: If any teammate skips a turn, the whole team skips that
                // turn, without inserting living seats into `skipped_turns` (which is reserved for
                // departed players' duration/phasing advancement).
                if living_extra.iter().any(|&s| self.consume_skip_turn(s)) {
                    continue;
                }
                self.resume_turn_order_at = Some(ordinary);
                self.schemes_cant_be_set_in_motion_this_turn = extra.schemes_cant_be_set_in_motion;
                for &seat in &living_extra {
                    let count = self
                        .characteristics
                        .extra_turns_begun_this_game
                        .entry(seat)
                        .or_insert(0);
                    *count = count.saturating_add(1);
                }
                let lead = if table.contains(&extra.seat) {
                    extra.seat
                } else {
                    living_extra[0]
                };
                return Ok(lead);
            }
            self.resume_turn_order_at = None;
            let ord_team = *self
                .seat_teams
                .get(&ordinary)
                .ok_or(EffectError::WrongPhase)?;
            let start_idx = team_order.iter().position(|&t| t == ord_team).unwrap_or(0);
            let mut team_cycle: Vec<crate::variants::TeamId> = team_order
                .iter()
                .cycle()
                .skip(start_idx)
                .take(team_order.len())
                .copied()
                .collect();
            if reverse_order && team_cycle.len() > 1 {
                team_cycle[1..].reverse();
            }
            loop {
                for &team in &team_cycle {
                    let members: Vec<SeatId> = self
                        .window
                        .original_participants()
                        .iter()
                        .copied()
                        .filter(|s| self.seat_teams.get(s) == Some(&team))
                        .collect();
                    let living: Vec<SeatId> = members
                        .iter()
                        .copied()
                        .filter(|s| table.contains(s))
                        .collect();
                    if living.is_empty() {
                        self.skipped_turns.extend(members);
                        continue;
                    }
                    if living.iter().any(|&s| self.consume_skip_turn(s)) {
                        continue;
                    }
                    return Ok(living[0]);
                }
            }
        }
        let ordinary = match self.resume_turn_order_at {
            Some(resume) => resume,
            None => {
                let mut order = self
                    .window
                    .original_turn_order_from(current)?
                    .filter(|&seat| {
                        self.archenemy.is_none()
                            || (table.contains(&seat)
                                && self.seat_teams.get(&seat) != self.seat_teams.get(&current))
                    });
                if self.archenemy.is_some() {
                    order.next().ok_or(EffectError::WrongPhase)?
                } else if reverse_order {
                    order.last().ok_or(EffectError::WrongPhase)?
                } else {
                    order.nth(1).ok_or(EffectError::WrongPhase)?
                }
            }
        };
        self.skipped_turns.clear();
        self.schemes_cant_be_set_in_motion_this_turn = false;
        while let Some(extra) = self.extra_turns.pop() {
            if !table.contains(&extra.seat) {
                self.skipped_turns.insert(extra.seat);
                continue;
            }
            if self.consume_skip_turn(extra.seat) {
                continue;
            }
            self.resume_turn_order_at = Some(ordinary);
            self.schemes_cant_be_set_in_motion_this_turn = extra.schemes_cant_be_set_in_motion;
            let count = self
                .characteristics
                .extra_turns_begun_this_game
                .entry(extra.seat)
                .or_insert(0);
            *count = count.saturating_add(1);
            return Ok(extra.seat);
        }
        self.resume_turn_order_at = None;
        let mut cycle: Vec<SeatId> = self.window.original_turn_order_from(ordinary)?.collect();
        if reverse_order && cycle.len() > 1 {
            cycle[1..].reverse();
        }
        if self.archenemy.is_some() {
            // One calendar anchor per surviving team, including skipped turns.
            let mut visited = BTreeSet::new();
            cycle.retain(|seat| table.contains(seat) && visited.insert(self.seat_teams.get(seat)));
        }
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
            let ended_active_team = self.team_seats_for(self.window.active_player());
            let active_team_all = next.team_seats_for(active);
            if let Some(ended) = previous
                && ended.position().step == Step::End
            {
                let mut updated_permissions = Vec::new();
                for mut grant in std::mem::take(&mut next.card_play_permissions) {
                    match grant.duration {
                        super::CardPlayDuration::UntilEndOfNextEndStep(owner)
                            if ended_active_team.contains(&owner) => {}
                        super::CardPlayDuration::UntilEndOfNextEndStepSkipCurrent(owner)
                            if ended_active_team.contains(&owner) =>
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
                for &seat in &active_team_all {
                    next.characteristics.expire_at_end_step_start(seat);
                    next.temporary_rules
                        .retain(|rule| !rule.duration.expires_at_end_step_start(seat));
                }
                next.sync_stoned_players();
                next.card_play_permissions.retain(|grant| {
                    !matches!(
                        grant.duration,
                        super::CardPlayDuration::UntilNextEndStep(owner)
                            if active_team_all.contains(&owner)
                    )
                });
            }
            if position.step == Step::Upkeep {
                for &seat in &active_team_all {
                    next.characteristics.expire_at_upkeep_start(seat);
                    next.temporary_rules
                        .retain(|rule| !rule.duration.expires_at_upkeep_start(seat));
                }
                next.sync_stoned_players();
                next.card_play_permissions.retain(|grant| {
                    !matches!(
                        grant.duration,
                        super::CardPlayDuration::UntilNextUpkeep(owner)
                            if active_team_all.contains(&owner)
                    )
                });
            }
            if position.step == Step::Draw {
                let turn_no = next.current_turn_number;
                for &seat in &active_team_all {
                    next.characteristics.expire_at_upkeep_end(seat, turn_no);
                    next.temporary_rules
                        .retain(|rule| !rule.duration.expires_at_upkeep_end(seat, turn_no));
                }
                next.sync_stoned_players();
            }
        }
        let chosen_step_conversions = next
            .resolved_step_mana_conversions
            .take()
            .unwrap_or_default();
        if let Some(ended) = previous.filter(|_| entered && self.has_any_unspent_mana()) {
            let before = self.rules_snapshot(Some(ended))?;
            let retained = self.retained_mana_types(&before.view().evaluated);
            let conversion_options = self.converted_unspent_mana_options(&before.view().evaluated);
            let converted: BTreeMap<SeatId, ManaType> = conversion_options
                .into_iter()
                .filter_map(|(seat, opts)| {
                    let chosen = chosen_step_conversions
                        .get(&seat)
                        .copied()
                        .filter(|mt| opts.contains(mt))
                        .or_else(|| opts.first().copied())?;
                    Some((seat, chosen))
                })
                .collect();
            if ended.position().step == crate::turn::Step::EndCombat {
                next.floating_mana.end_combat_effects();
            }
            next.expire_step_mana_with_conversion(&retained, &converted);
            let mut values = Vec::new();
            let mut mana_burn_losses: BTreeMap<SeatId, crate::life::LifeAdjustment> =
                BTreeMap::new();
            let mana_loss_burns = self.has_unspent_mana_burn(&before.view().evaluated);
            for player in self.window.apnap_players()? {
                if converted.contains_key(&player) {
                    continue;
                }
                let mut expired = BTreeMap::new();
                let mut remaining = BTreeMap::new();
                let mut total_lost = RulesInteger::from(0);
                for kind in ManaType::ALL {
                    let kept = next.mana(player, kind);
                    let lost = self.mana(player, kind).minus(&kept);
                    if kept.is_positive() {
                        remaining.insert(kind, kept);
                    }
                    if lost.is_positive() {
                        total_lost = total_lost.plus(&lost);
                        expired.insert(kind, lost);
                    }
                }
                if expired.is_empty() {
                    continue;
                }
                if mana_loss_burns && total_lost.is_positive() {
                    mana_burn_losses.insert(player, crate::life::LifeAdjustment::Lose(total_lost));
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
            if !mana_burn_losses.is_empty() {
                let burn_before = next.rules_snapshot(Some(ended))?;
                let _ = next.restrict_life_gains(
                    &burn_before.view().evaluated,
                    &mut mana_burn_losses,
                    &BTreeSet::new(),
                    None,
                )?;
                if !mana_burn_losses.is_empty() {
                    let changes = next
                        .life
                        .apply_adjustments(&mana_burn_losses)
                        .map_err(|_| EffectError::InconsistentProgram)?;
                    if !changes.is_empty() {
                        next.emit_from(
                            EventCause::ManaPoolsEmptied {
                                ended: ended.position(),
                            },
                            &burn_before,
                            Some(ended),
                            &mut append,
                            |_, _, _| {
                                Ok(changes
                                    .into_iter()
                                    .map(RulesOccurrence::LifeChanged)
                                    .collect())
                            },
                        )?;
                    }
                }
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
            next.chosen_activated_modal_modes_turn.clear();
            next.source_cast_uses.clear();
            next.source_cast_type_uses.clear();
            let active_team_all = next.team_seats_for(active);
            for &seat in &active_team_all {
                next.characteristics
                    .expire_at_turn_start(seat, position.number);
            }
            // Commander Bounty (`Wanted!`): escalate reward level if unclaimed last turn,
            // and snapshot turn-start bounty target seats (most life, most hand, left/right).
            if position.number > 1 {
                if next.characteristics.bounty_claimed_this_turn {
                    next.characteristics.bounty_claimed_this_turn = false;
                } else {
                    next.characteristics.bounty_reward_level =
                        (next.characteristics.bounty_reward_level.clamp(1, 4) + 1).min(4);
                }
            }
            {
                let participants = next.window.participants().to_vec();
                next.characteristics.turn_start_most_life_seats.clear();
                if let Some(max_life) = participants
                    .iter()
                    .filter_map(|&p| next.life.get(p))
                    .max()
                    .cloned()
                {
                    for &p in &participants {
                        if next.life.get(p) == Some(&max_life) {
                            next.characteristics.turn_start_most_life_seats.insert(p);
                        }
                    }
                }
                next.characteristics.turn_start_most_hand_seats.clear();
                let hand_count = |seat: SeatId| {
                    next.window
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == crate::object_identity::ObjectZone::Hand(seat))
                        .count()
                };
                if let Some(max_hand) = participants.iter().map(|&p| hand_count(p)).max() {
                    for &p in &participants {
                        if hand_count(p) == max_hand {
                            next.characteristics.turn_start_most_hand_seats.insert(p);
                        }
                    }
                }
                next.characteristics.turn_start_left_opponent.clear();
                next.characteristics.turn_start_right_opponent.clear();
                let len = participants.len();
                for (idx, &p) in participants.iter().enumerate() {
                    if let Some(left) = (1..len).find_map(|off| {
                        let cand = participants[(idx + off) % len];
                        next.characteristics
                            .is_opponent_of(&participants, p, cand)
                            .then_some(cand)
                    }) {
                        next.characteristics
                            .turn_start_left_opponent
                            .insert(p, left);
                    }
                    if let Some(right) = (1..len).find_map(|off| {
                        let cand = participants[(idx + len - off) % len];
                        next.characteristics
                            .is_opponent_of(&participants, p, cand)
                            .then_some(cand)
                    }) {
                        next.characteristics
                            .turn_start_right_opponent
                            .insert(p, right);
                    }
                }
            }
            for &seat in &active_team_all {
                next.temporary_rules
                    .retain(|rule| !rule.duration.expires_at_turn_start(seat, position.number));
                next.triggers
                    .expire_delayed_event_triggers_at_turn_start(seat, position.number);
                next.timed_skip_steps
                    .retain(|rule| !rule.duration.expires_at_turn_start(seat, position.number));
                next.timed_goads
                    .retain(|tg| !tg.duration.expires_at_turn_start(seat, position.number));
                next.forced_attack_targets
                    .retain(|rule| !rule.duration.expires_at_turn_start(seat, position.number));
            }
            next.sync_stoned_players();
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
                        || (!active_team_all.contains(player)
                            && !next.skipped_turns.contains(player))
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
            let ended_active_team = self.team_seats_for(self.window.active_player());
            next.previous_active_spells = previous.map(|_| {
                // CR 730.2 / CR 810.7: Day->Night if no active teammate cast a spell;
                // Night->Day if any single active teammate cast at least two spells.
                ended_active_team
                    .iter()
                    .map(|s| casts.get(s).copied().unwrap_or(0))
                    .max()
                    .unwrap_or(0)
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
            for &seat in &active_team_all {
                next.enter_speed_turn(position.number, seat);
            }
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
            let prev_cards_drawn = if previous.is_some() {
                next.characteristics.cards_drawn_this_turn_counts.clone()
            } else {
                BTreeMap::new()
            };
            next = next.record_turn_start(next.revision())?;
            next.characteristics.life_lost_last_turn = prev_life_lost;
            next.characteristics.spells_cast_last_turn = prev_spells_cast;
            next.characteristics.cards_drawn_last_turn = prev_cards_drawn;
            next.characteristics.planeswalked_to_this_turn.clear();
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
            next.characteristics.turn_ability_die_totals.clear();
            next.characteristics.way_behind_this_turn.clear();
            next.characteristics.players_afraid_of_this_turn.clear();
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
            if let Some(pc) = next.planechase.as_mut() {
                pc.begin_new_turn();
            }
        }
        if entered {
            next.characteristics.players_attacked_this_step.clear();
            // The new active/window and actual control-history stamp already exist.
            // Reveal the shared opening plane after pregame actions. Its entry triggers
            // wait with other opening triggers for the first priority checkpoint.
            if previous.is_none()
                && let Some(plane) = next
                    .planechase
                    .as_ref()
                    .and_then(|pc| pc.active_plane())
                    .map(|card| card.object_id)
            {
                let opening = next.rules_snapshot(Some(next_turn))?;
                next.emit_from(
                    EventCause::StepBegan { position },
                    &opening,
                    Some(next_turn),
                    &mut append,
                    |_, _, _| {
                        Ok(vec![RulesOccurrence::PlanarEvent {
                            event: crate::program::PlanarTriggerEvent::PlaneswalkToSelf,
                            plane,
                            player: active,
                        }])
                    },
                )?;
            }
            let before = next.rules_snapshot(Some(next_turn))?;
            next.characteristics
                .record_step_begun_this_turn(position.step);
            if position.step == Step::BeginningCombat {
                next.characteristics.finish_current_combat();
                next.characteristics.current_combat_owner = Some(active);
                next.characteristics.combat_phases_this_turn = next
                    .characteristics
                    .combat_phases_this_turn
                    .saturating_add(1);
                next.characteristics.current_combat_aggressive_only =
                    std::mem::take(&mut next.characteristics.aggressive_only_next_combat);
            }
            if position.step == Step::EndCombat {
                next.characteristics.finish_current_combat();
                next.characteristics.current_combat_aggressive_only = false;
                if next.characteristics.combat_phases_this_turn == 1 {
                    let current = next.evaluated_characteristics()?;
                    let has_aggressive = current.objects.values().any(|p| {
                        p.zone == ObjectZone::Battlefield
                            && p.controller.is_some_and(|c| next.is_active_seat(c))
                            && p.is_creature()
                            && p.has_keyword(KeywordAbility::Aggressive)
                    });
                    if has_aggressive {
                        next.additional_combats_no_main =
                            next.additional_combats_no_main.saturating_add(1);
                        next.characteristics.aggressive_only_next_combat = true;
                    }
                }
            }
            if position.step == Step::PrecombatMain {
                let current = next.evaluated_characteristics()?;
                for (&id, permanent) in &current.objects {
                    if permanent.zone == ObjectZone::Battlefield
                        && permanent.controller.is_some_and(|c| next.is_active_seat(c))
                        && permanent.final_saga_chapter().is_some()
                        && !permanent.has_keyword(KeywordAbility::BedtimeStory)
                    {
                        let added = next.apply_tba_counter_modifiers(
                            &current,
                            id,
                            CounterKind::Lore,
                            1.into(),
                        );
                        if added.is_positive() {
                            let count = next
                                .characteristics
                                .lore
                                .entry(id)
                                .or_insert_with(|| 0.into());
                            *count = count.plus(&added);
                        }
                    }
                }
            }
            if position.step == Step::End {
                let current = next.evaluated_characteristics()?;
                for (&id, permanent) in &current.objects {
                    if permanent.zone == ObjectZone::Battlefield
                        && permanent.controller.is_some_and(|c| next.is_active_seat(c))
                        && permanent.final_saga_chapter().is_some()
                        && permanent.has_keyword(KeywordAbility::BedtimeStory)
                    {
                        let added = next.apply_tba_counter_modifiers(
                            &current,
                            id,
                            CounterKind::Lore,
                            1.into(),
                        );
                        if added.is_positive() {
                            let count = next
                                .characteristics
                                .lore
                                .entry(id)
                                .or_insert_with(|| 0.into());
                            *count = count.plus(&added);
                        }
                    }
                }
            }
            if position.step == Step::Untap
                || next.characteristics.ext.turn_start_snapshot_turn != Some(position.number)
            {
                next.characteristics.ext.turn_start_snapshot_turn = Some(position.number);
                next.characteristics.ext.turn_start_card_zones = next
                    .window
                    .cards()
                    .iter()
                    .filter_map(|c| c.card_id().map(|cid| (cid, c.zone())))
                    .collect();
                next.characteristics.ext.turn_start_life = next
                    .window
                    .participants()
                    .iter()
                    .filter_map(|&seat| next.life.get(seat).map(|l| (seat, l.clone())))
                    .collect();
            }
            let step_active = next.characteristics.effective_step_player(
                position.step,
                active,
                next.window.cards(),
            );
            next.emit_from(
                EventCause::StepBegan { position },
                &before,
                Some(next_turn),
                &mut append,
                |_, _, _| {
                    Ok(vec![RulesOccurrence::StepBegan {
                        position,
                        active: step_active,
                    }])
                },
            )?;
            // CR 904.8: At the beginning of the archenemy's precombat main phase, the archenemy
            // sets the top card of their scheme deck in motion as a turn-based action.
            if position.step == Step::PrecombatMain
                && next
                    .archenemy
                    .as_ref()
                    .is_some_and(|ae| ae.archenemy() == active)
                && next.can_set_scheme_in_motion()?
            {
                let count = next.consume_next_set_scheme_in_motion_count(active);
                for _ in 0..count {
                    let scheme_before = next.rules_snapshot(Some(next_turn))?;
                    if let Some(Ok((scheme, occ))) = next
                        .archenemy
                        .as_mut()
                        .map(crate::variants::ArchenemyState::set_top_scheme_in_motion)
                    {
                        let choice_rule = next
                            .copiable_program(scheme.object_id)
                            .and_then(Program::permanent)
                            .and_then(|perm| perm.entry_tap)
                            .filter(|rule| {
                                matches!(
                                    rule,
                                    crate::land::EntryTap::ChooseOpponent
                                        | crate::land::EntryTap::ChoosePlayer
                                )
                            });
                        let has_legal_choice = match choice_rule {
                            Some(crate::land::EntryTap::ChooseOpponent) => {
                                !next.opponents_of(active)?.is_empty()
                            }
                            Some(crate::land::EntryTap::ChoosePlayer) => {
                                !next.window.participants().is_empty()
                            }
                            _ => false,
                        };
                        if let Some(rule) = choice_rule.filter(|_| has_legal_choice) {
                            next.pending_scheme_choices.push_back(PendingSchemeChoice {
                                object: scheme.object_id,
                                chooser: active,
                                rule,
                                ongoing: scheme.ongoing,
                                position,
                            });
                        } else {
                            if scheme.ongoing {
                                next.characteristics.activate_scheme(scheme.object_id);
                            }
                            next.emit_from(
                                EventCause::StepBegan { position },
                                &scheme_before,
                                Some(next_turn),
                                &mut append,
                                |_, _, _| Ok(vec![occ.clone()]),
                            )?;
                        }
                    } else {
                        break;
                    }
                }
            }
            // CR 725.1: At the beginning of each player's precombat main phase, if that player
            // has one or more rad counters, that player mills that many cards. For each nonland
            // card milled this way, that player loses 1 life (or gains 1 life if they control a
            // permanent with `StaticModifierRule::GainLifeFromRadiation`, e.g. Strong, the
            // Brutish Thespian) and removes one rad counter from themselves.
            if position.step == Step::PrecombatMain {
                for rad_seat in next.active_team_seats() {
                    let rad_before =
                        next.player_counters_of_kind(rad_seat, crate::effects::CounterKind::Rad);
                    if rad_before.is_positive() {
                        let rad_count = rad_before.to_usize().unwrap_or(usize::MAX);
                        let mill_before = next.rules_snapshot(Some(next_turn))?;
                        let (moved_window, movements) = next.window.record_radiation_mill_moves(
                            next.window.revision(),
                            rad_seat,
                            rad_count,
                        )?;
                        next.window = moved_window;
                        if !movements.is_empty() {
                            let nonland_milled = movements
                                .iter()
                                .filter(|m| {
                                    mill_before.view().evaluated.get(m.before.id()).is_some_and(
                                        |obj| !obj.has_type(crate::program::CardType::Land),
                                    )
                                })
                                .count();
                            next.emit_from(
                                EventCause::StepBegan { position },
                                &mill_before,
                                Some(next_turn),
                                &mut append,
                                |prev, now, controllers| {
                                    movements
                                        .iter()
                                        .map(|m| {
                                            occurrence_flow::zone_occurrence_at(
                                                prev,
                                                now,
                                                m,
                                                crate::occurrence::ZoneReason::Mill {
                                                    player: rad_seat,
                                                },
                                                controllers,
                                            )
                                        })
                                        .collect()
                                },
                            )?;
                            if nonland_milled > 0 {
                                let delta = RulesInteger::from_usize(nonland_milled);
                                let rad_after = rad_before.minus(&delta).max(0.into());
                                let rad_snap = next.rules_snapshot(Some(next_turn))?;
                                next.characteristics
                                    .player_counters
                                    .entry(crate::effects::CounterKind::Rad)
                                    .or_default()
                                    .insert(rad_seat, rad_after.clone());
                                next.emit_from(
                                    EventCause::StepBegan { position },
                                    &rad_snap,
                                    Some(next_turn),
                                    &mut append,
                                    |_, _, _| {
                                        Ok(vec![RulesOccurrence::PlayerCounterChanged {
                                            player: rad_seat,
                                            kind: crate::effects::CounterKind::Rad,
                                            before: rad_before.clone(),
                                            after: rad_after.clone(),
                                        }])
                                    },
                                )?;
                                let life_snap = next.rules_snapshot(Some(next_turn))?;
                                let gains_life =
                                life_snap.view().evaluated.objects.values().any(|p| {
                                    p.zone == ObjectZone::Battlefield
                                        && p.controller == Some(rad_seat)
                                        && p.has_battlefield_rule(|rule| {
                                            matches!(
                                                rule,
                                                crate::characteristics::StaticContinuousAbility::Modifier {
                                                    rule: crate::characteristics::StaticModifierRule::GainLifeFromRadiation,
                                                    ..
                                                }
                                            )
                                        })
                                });
                                let mut adjustments = BTreeMap::new();
                                adjustments.insert(
                                    rad_seat,
                                    if gains_life {
                                        crate::life::LifeAdjustment::Gain(delta)
                                    } else {
                                        crate::life::LifeAdjustment::Lose(delta)
                                    },
                                );
                                let _ = next.restrict_life_gains(
                                    &life_snap.view().evaluated,
                                    &mut adjustments,
                                    &BTreeSet::new(),
                                    None,
                                )?;
                                if !adjustments.is_empty() {
                                    let changes = next
                                        .life
                                        .apply_adjustments(&adjustments)
                                        .map_err(|_| EffectError::InconsistentProgram)?;
                                    if !changes.is_empty() {
                                        next.emit_from(
                                            EventCause::StepBegan { position },
                                            &life_snap,
                                            Some(next_turn),
                                            &mut append,
                                            |_, _, _| {
                                                Ok(changes
                                                    .into_iter()
                                                    .map(RulesOccurrence::LifeChanged)
                                                    .collect())
                                            },
                                        )?;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if position.step == Step::Upkeep {
                // Prune sprocket assignments for Contraptions that have left the battlefield.
                let battlefield_ids: BTreeSet<ObjectId> = next
                    .window
                    .cards()
                    .iter()
                    .filter(|c| c.zone() == ObjectZone::Battlefield)
                    .map(GameObject::id)
                    .collect();
                next.contraption_sprockets
                    .retain(|id, _| battlefield_ids.contains(id));
                // CR 701.39 / Unstable upkeep turn-based action: if the active player controls any
                // Contraption, advance their CRANK! counter 1 -> 2 -> 3 -> 1 and crank each
                // Contraption they control on that sprocket.
                let evaluated_upkeep = next.evaluated_characteristics()?;
                for crank_seat in next.active_team_seats() {
                    let controlled_contraptions: Vec<ObjectId> =
                        next.window
                            .cards()
                            .iter()
                            .filter(|obj| {
                                obj.zone() == ObjectZone::Battlefield
                                    && next.window.cards().phased_out_under(obj.id()).is_none()
                                    && evaluated_upkeep.get(obj.id()).is_some_and(|ev| {
                                        ev.controller == Some(crank_seat)
                                            && ev.defined.artifact_subtypes.contains(
                                                &crate::program::ArtifactSubtype::Contraption,
                                            )
                                    })
                            })
                            .map(GameObject::id)
                            .collect();
                    if !controlled_contraptions.is_empty() {
                        let next_sprocket =
                            (next.crank_counters.get(&crank_seat).copied().unwrap_or(0) % 3) + 1;
                        next.crank_counters.insert(crank_seat, next_sprocket);
                        let mut cranked: Vec<ObjectId> = Vec::new();
                        for obj_id in controlled_contraptions {
                            let sprocket = *next.contraption_sprockets.entry(obj_id).or_insert(1);
                            if sprocket == next_sprocket {
                                cranked.push(obj_id);
                            }
                        }
                        if !cranked.is_empty() {
                            let crank_before = next.rules_snapshot(Some(next_turn))?;
                            let mut occs = Vec::with_capacity(cranked.len() + 1);
                            for obj_id in cranked {
                                occs.push(RulesOccurrence::ContraptionCranked {
                                    player: crank_seat,
                                    contraption: obj_id,
                                });
                            }
                            occs.push(RulesOccurrence::KeywordActionPerformed {
                            player: crank_seat,
                            action:
                                crate::program::PlayerTriggerAction::CrankedOneOrMoreContraptions,
                        });
                            next.emit_from(
                                EventCause::StepBegan { position },
                                &crank_before,
                                Some(next_turn),
                                &mut append,
                                |_, _, _| Ok(occs.clone()),
                            )?;
                        }
                    }
                }
            }
            if position.step == Step::Upkeep {
                let cut = next.window.cards().control_cut();
                let active_seats = next.active_team_seats();
                if let Some(cuts) = &mut next.characteristics.upkeep_cuts {
                    for seat in active_seats {
                        cuts.insert(seat, cut);
                    }
                }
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
        next.sync_stoned_players();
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
        if frame.revision != self.revision || !self.is_active_seat(frame.chooser) {
            return Err(EffectError::WrongDecisionKind);
        }
        if !frame.is_valid_keep_tapped(&objects) {
            return Err(EffectError::IllegalTarget);
        }
        self.untap_keep_tapped
            .insert(frame.chooser, objects.into_iter().collect());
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
        let active_team = next.active_team_seats();
        if !next.untap_preface_done {
            // CR 805.8: If an effect causes a player to skip a step, that effect applies to
            // that player's team instead in a shared-team-turns game.
            let mut skip_untap = false;
            for &seat in &active_team {
                if next.should_skip_step(seat, Step::Untap)? {
                    skip_untap = true;
                }
            }
            if skip_untap {
                // CR 805.8 + CR 614.10a: Consume only ONE pending skip effect for the skipped
                // untap step so independent skip effects on teammates are preserved.
                for &seat in &active_team {
                    if next.should_skip_step(seat, Step::Untap)? {
                        next.consume_skipped_step(seat, Step::Untap)?;
                        break;
                    }
                }
                next.untap_keep_tapped.clear();
                return Ok(RulesTransition::new(next, None, append));
            }
            let untapping_team = active_team.clone();
            let before_phasing = next.rules_snapshot(turn)?;
            let roots = before_phasing
                .view()
                .evaluated
                .objects
                .values()
                .filter(|object| {
                    object.zone == ObjectZone::Battlefield
                        && object
                            .controller
                            .is_some_and(|c| untapping_team.contains(&c))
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
                    next.phased_out_until_attraction_roll
                        .iter()
                        .map(|(id, _, _)| *id),
                )
                .chain(next.phased_out_until_planeswalk.iter().copied())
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
                && source.controller.is_some_and(|c| active_team.contains(&c))
                && (source.cannot_be_untapped || source.doesnt_untap_during_untap_step)
            {
                excluded.insert(source.object);
            }
            if source.controller.is_some_and(|c| active_team.contains(&c))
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
            let always_permanent = source.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::UntapRule {
                        rule: crate::characteristics::StaticUntapRule::EnchantedPermanentSkipsUntap,
                        ..
                    }
                )
            });
            let always_creature = source.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::UntapRule {
                        rule: crate::characteristics::StaticUntapRule::EnchantedCreatureSkipsUntap,
                        ..
                    }
                )
            });
            if !always_permanent && !always_creature && !source.has_battlefield_rule(|rule| matches!(
                rule, crate::characteristics::StaticContinuousAbility::UntapRule { rule: crate::characteristics::StaticUntapRule::EnchantedCreatureUntapsOnlyForMonarch, .. }
            )) {
                continue;
            }
            let Some(TargetRef::Object(host)) = source.attached_to else {
                continue;
            };
            if evaluated.get(host).is_some_and(|object| {
                object.zone == ObjectZone::Battlefield
                    && object.controller.is_some_and(|c| active_team.contains(&c))
                    && (always_permanent
                        || (object.is_creature()
                            && (always_creature
                                || object.controller != next.characteristics.monarch)))
            }) {
                excluded.insert(host);
            }
        }
        excluded.extend(
            next.untap_locks
                .iter()
                .filter_map(|&(target, source, epoch)| {
                    (evaluated.get(target).is_some_and(|card| {
                        card.controller.is_some_and(|c| active_team.contains(&c))
                    }) && next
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
        let mut nonzero_caps_by_seat: BTreeMap<SeatId, Vec<(u8, crate::program::ObjectFilter)>> =
            BTreeMap::new();
        for &seat in &active_team {
            for &(_src_id, src_ctrl, player_rel, max, filter) in &cap_rules {
                let player_ok = match player_rel {
                    crate::program::PlayerRelation::Controller => src_ctrl == seat,
                    crate::program::PlayerRelation::Opponent => next
                        .characteristics
                        .is_opponent_of(next.window.participants(), src_ctrl, seat),
                    crate::program::PlayerRelation::OtherPlayer => src_ctrl != seat,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                if !player_ok {
                    continue;
                }
                if max == 0 {
                    let empty_excluded = BTreeSet::new();
                    for cand in evaluated.objects.values() {
                        if cand.zone == ObjectZone::Battlefield
                            && cand.controller == Some(seat)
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
                    nonzero_caps_by_seat
                        .entry(seat)
                        .or_default()
                        .push((max, filter));
                }
            }
        }
        let mut only_untap_type_rules_by_seat: BTreeMap<SeatId, Vec<BTreeSet<CardType>>> =
            BTreeMap::new();
        for &seat in &active_team {
            for perm in evaluated
                .objects
                .values()
                .filter(|p| p.zone == ObjectZone::Battlefield)
            {
                let Some(src_ctrl) = perm.controller else {
                    continue;
                };
                for ability in perm.active_battlefield_rules() {
                    let crate::characteristics::StaticContinuousAbility::UntapRule {
                        rule:
                            crate::characteristics::StaticUntapRule::OnlyUntapChosenType {
                                player: player_rel,
                                types,
                            },
                        ..
                    } = ability
                    else {
                        continue;
                    };
                    let player_ok = match player_rel {
                        crate::program::PlayerRelation::Controller => src_ctrl == seat,
                        crate::program::PlayerRelation::Opponent => next
                            .characteristics
                            .is_opponent_of(next.window.participants(), src_ctrl, seat),
                        crate::program::PlayerRelation::OtherPlayer => src_ctrl != seat,
                        crate::program::PlayerRelation::AnyParticipant => true,
                    };
                    if !player_ok {
                        continue;
                    }
                    for cand in evaluated.objects.values() {
                        if cand.zone == ObjectZone::Battlefield
                            && cand.controller == Some(seat)
                            && !excluded.contains(&cand.object)
                            && !next.skip_next_controller_untap.contains(&cand.object)
                            && next
                                .window
                                .cards()
                                .get(cand.object)
                                .and_then(GameObject::tapped)
                                == Some(true)
                            && !types.iter().any(|t| cand.has_type(*t))
                        {
                            // Permanents with none of the choosable types cannot untap this step.
                            excluded.insert(cand.object);
                        }
                    }
                    only_untap_type_rules_by_seat
                        .entry(seat)
                        .or_default()
                        .push(types.clone());
                }
            }
        }
        // Check CR 502.3 "you may choose not to untap" and positive UntapCap rules
        // per active teammate before consuming skip_next_controller_untap or stun counters.
        if turn.is_some() {
            for &seat in &active_team {
                if next.untap_keep_tapped.contains_key(&seat) {
                    continue;
                }
                let truly_optional: BTreeSet<ObjectId> = evaluated
                    .objects
                    .values()
                    .filter(|source| {
                        source.zone == ObjectZone::Battlefield
                            && source.controller == Some(seat)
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
                let mut untap_type_choices: Vec<(Vec<ObjectId>, Vec<Vec<ObjectId>>)> = Vec::new();
                if let Some(only_untap_type_rules) = only_untap_type_rules_by_seat.get(&seat) {
                    for types in only_untap_type_rules {
                        let mut governed: Vec<ObjectId> = evaluated
                            .objects
                            .values()
                            .filter(|cand| {
                                cand.zone == ObjectZone::Battlefield
                                    && cand.controller == Some(seat)
                                    && !excluded.contains(&cand.object)
                                    && !next.skip_next_controller_untap.contains(&cand.object)
                                    && next
                                        .window
                                        .cards()
                                        .get(cand.object)
                                        .and_then(GameObject::tapped)
                                        == Some(true)
                                    && types.iter().any(|t| cand.has_type(*t))
                            })
                            .map(|cand| cand.object)
                            .collect();
                        governed.sort();
                        if !governed.is_empty() {
                            let groups: Vec<Vec<ObjectId>> = types
                                .iter()
                                .map(|t| {
                                    governed
                                        .iter()
                                        .copied()
                                        .filter(|id| {
                                            evaluated.get(*id).is_some_and(|c| c.has_type(*t))
                                        })
                                        .collect()
                                })
                                .collect();
                            optional_keep_tapped.extend(governed.iter().copied());
                            untap_type_choices.push((governed, groups));
                        }
                    }
                }
                if let Some(nonzero_caps) = nonzero_caps_by_seat.get(&seat) {
                    for &(max, filter) in nonzero_caps {
                        let empty_excluded = BTreeSet::new();
                        let mut matching: Vec<ObjectId> = evaluated
                            .objects
                            .values()
                            .filter(|cand| {
                                cand.zone == ObjectZone::Battlefield
                                    && cand.controller == Some(seat)
                                    && !excluded.contains(&cand.object)
                                    && !next.skip_next_controller_untap.contains(&cand.object)
                                    && next
                                        .window
                                        .cards()
                                        .get(cand.object)
                                        .and_then(GameObject::tapped)
                                        == Some(true)
                                    && filter.matches_static_characteristics(
                                        cand,
                                        &empty_excluded,
                                        || Some(cand.defined.mana_value.clone()),
                                    )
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
                }
                if !optional_keep_tapped.is_empty() {
                    let frame = UntapKeepTappedFrame {
                        revision: next.revision,
                        chooser: seat,
                        objects: optional_keep_tapped.into_iter().collect(),
                        optional_objects: truly_optional,
                        untap_caps,
                        untap_type_choices,
                    };
                    return Ok(RulesTransition::new(next, Some(frame), append));
                }
                next.untap_keep_tapped.insert(seat, BTreeSet::new());
            }
        }
        for chosen_keep in std::mem::take(&mut next.untap_keep_tapped).into_values() {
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
            if card.controller().is_some_and(|c| active_team.contains(&c)) {
                excluded.insert(*id);
                false
            } else {
                true
            }
        });
        let mut additional: BTreeSet<ObjectId> = evaluated.objects.values()
            .filter(|source| source.controller.is_some_and(|controller| !active_team.contains(&controller))
                && source.has_battlefield_rule(|ability| {
                    matches!(ability, crate::characteristics::StaticContinuousAbility::UntapRule { rule: crate::characteristics::StaticUntapRule::UntapDuringOtherPlayersUntap, .. })
                }))
            .map(|source| source.object)
            .collect();
        for source in evaluated.objects.values() {
            let is_active_plane = source.zone == ObjectZone::Command
                && !source.is_face_down
                && next
                    .planechase
                    .as_ref()
                    .is_some_and(|pc| pc.is_active_plane(source.object));
            let on_battlefield = source.zone == ObjectZone::Battlefield;
            if !on_battlefield && !is_active_plane {
                continue;
            }
            // CR 311.2 / 901.6: The active player is the planar controller of the face-up plane.
            let source_controller = if is_active_plane {
                active
            } else {
                let Some(ctrl) = source.controller else {
                    continue;
                };
                ctrl
            };
            let abilities: Vec<&crate::characteristics::StaticContinuousAbility> = if on_battlefield
            {
                source.active_battlefield_rules().collect()
            } else {
                source
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&source.printed_text.additional_battlefield_abilities)
                    .collect()
            };
            for ability in abilities {
                match ability {
                    crate::characteristics::StaticContinuousAbility::UntapRule {
                        rule:
                            crate::characteristics::StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(
                                selector,
                            ),
                        ..
                    } if on_battlefield
                        && source.controller.is_some_and(|c| !active_team.contains(&c)) => {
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
                    crate::characteristics::StaticContinuousAbility::UntapRule {
                        rule:
                            crate::characteristics::StaticUntapRule::UntapMatchingDuringEachPlayersUntap(
                                selector,
                            ),
                        ..
                    } => {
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
                    _ => {}
                }
            }
        }
        for temp in &next.temporary_rules {
            let Some(ability) = next.active_temporary_static(temp, &evaluated) else {
                continue;
            };
            let untap_selector = match ability {
                crate::characteristics::StaticContinuousAbility::UntapRule {
                    rule:
                        crate::characteristics::StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(
                            selector,
                        ),
                    ..
                } if !active_team.contains(&temp.controller) => Some(selector),
                crate::characteristics::StaticContinuousAbility::UntapRule {
                    rule:
                        crate::characteristics::StaticUntapRule::UntapMatchingDuringEachPlayersUntap(
                            selector,
                        ),
                    ..
                } => Some(selector),
                _ => None,
            };
            if let Some(selector) = untap_selector {
                for candidate in evaluated.objects.values() {
                    if candidate.zone == ObjectZone::Battlefield
                        && !candidate.phased_out
                        && crate::characteristics::selector_matches_permanent(
                            next.window.cards(),
                            &evaluated,
                            temp.source_object.unwrap_or(ObjectId::SENTINEL),
                            temp.controller,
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
        for (seat, ability) in &evaluated.emblem_rules {
            let untap_selector = match ability {
                crate::characteristics::StaticContinuousAbility::UntapRule {
                    rule:
                        crate::characteristics::StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(
                            selector,
                        ),
                    ..
                } if !active_team.contains(seat) => Some(selector),
                crate::characteristics::StaticContinuousAbility::UntapRule {
                    rule:
                        crate::characteristics::StaticUntapRule::UntapMatchingDuringEachPlayersUntap(
                            selector,
                        ),
                    ..
                } => Some(selector),
                _ => None,
            };
            if let Some(selector) = untap_selector {
                for candidate in evaluated.objects.values() {
                    if candidate.zone == ObjectZone::Battlefield
                        && !candidate.phased_out
                        && crate::characteristics::selector_matches_permanent(
                            next.window.cards(),
                            &evaluated,
                            ObjectId::SENTINEL,
                            *seat,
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
        // (e.g. Freyalise's Winds) or `PutCountersInstead { kind, count }` (e.g. Edge of Malacol).
        let mut untap_replacement_occurrences = Vec::new();
        {
            let excluded_subtypes = BTreeSet::new();
            #[derive(Clone, Copy)]
            enum UntapCounterAction {
                RemoveAll(CounterKind),
                Put {
                    kind: CounterKind,
                    count: std::num::NonZeroU8,
                },
            }
            struct UntapCounterRule {
                src: Option<ObjectId>,
                rule_ctrl: SeatId,
                filter: crate::program::ObjectFilter,
                during_ctrl_step: bool,
                cond: Option<crate::toolbox::ConditionExpr>,
                action: UntapCounterAction,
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
                            action,
                            ..
                        } = ab
                        {
                            let mapped = match action {
                                crate::characteristics::StaticReplacementAction::RemoveAllCountersInstead(kind) => {
                                    Some(UntapCounterAction::RemoveAll(*kind))
                                }
                                crate::characteristics::StaticReplacementAction::PutCountersInstead { kind, count } => {
                                    Some(UntapCounterAction::Put { kind: *kind, count: *count })
                                }
                                _ => None,
                            };
                            if let Some(action) = mapped {
                                active_untap_counter_rules.push(UntapCounterRule {
                                    src: Some(perm.object),
                                    rule_ctrl: ctrl,
                                    filter: *filter,
                                    during_ctrl_step: *during_controllers_untap_step,
                                    cond: condition.as_deref().cloned(),
                                    action,
                                });
                            }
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
                    action,
                    ..
                }) = next.active_temporary_static(active_rule, &evaluated)
                {
                    let mapped = match action {
                        crate::characteristics::StaticReplacementAction::RemoveAllCountersInstead(kind) => {
                            Some(UntapCounterAction::RemoveAll(*kind))
                        }
                        crate::characteristics::StaticReplacementAction::PutCountersInstead { kind, count } => {
                            Some(UntapCounterAction::Put { kind: *kind, count: *count })
                        }
                        _ => None,
                    };
                    if let Some(action) = mapped {
                        active_untap_counter_rules.push(UntapCounterRule {
                            src: active_rule.source_object,
                            rule_ctrl: active_rule.controller,
                            filter: *filter,
                            during_ctrl_step: *during_controllers_untap_step,
                            cond: condition.as_deref().cloned(),
                            action,
                        });
                    }
                }
            }
            if !active_untap_counter_rules.is_empty() {
                let tapped_candidates: Vec<(ObjectId, SeatId)> = next
                    .window
                    .cards()
                    .iter()
                    .filter_map(|object| {
                        let ctrl = object.controller()?;
                        if (active_team.contains(&ctrl) || additional.contains(&object.id()))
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
                    let mut matched_action: Option<UntapCounterAction> = None;
                    for rule in &active_untap_counter_rules {
                        if rule.during_ctrl_step && !active_team.contains(&obj_ctrl) {
                            continue;
                        }
                        if let UntapCounterAction::RemoveAll(kind) = rule.action
                            && !next.counters_of_kind(id, kind).is_positive()
                        {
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
                            matched_action = Some(rule.action);
                            break;
                        }
                    }
                    if let Some(action) = matched_action {
                        excluded.insert(id);
                        match action {
                            UntapCounterAction::RemoveAll(kind) => {
                                if !next.permanent_counter_removal_prevented(
                                    &before.view().evaluated,
                                    id,
                                    kind,
                                ) && let Some(occ) = next.remove_all_counters_of_kind(id, kind)
                                {
                                    untap_replacement_occurrences.push(occ);
                                }
                            }
                            UntapCounterAction::Put { kind, count } => {
                                next.place_divided_counters(
                                    kind,
                                    vec![(id, RulesInteger::from(i64::from(count.get())))],
                                    EventCause::UntapTurn { active },
                                    &mut append,
                                )?;
                            }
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
                (object
                    .controller()
                    .is_some_and(|c| active_team.contains(&c))
                    || additional.contains(&object.id()))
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
        } else if self.window.resolving().is_some_and(|r| r.id() == entry) {
            let (window, changes) = self.window.untap_for_effect(entry, &untapping)?;
            self.window = window;
            status_occurrences(changes, StatusReason::Effect)
        } else {
            let (window, changes) = self.window.untap_for_cast_cost(entry, &untapping)?;
            self.window = window;
            status_occurrences(changes, StatusReason::ActivatedAbilityCost)
        };
        occurrences.extend(stun_occurrences);
        Ok(occurrences)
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
