//! Opening orchestration below the single GameState input/candidate owner.
use super::*;
#[cfg(test)]
use crate::combat::CombatRules;

impl GameState {
    pub(super) fn opening_order(&self) -> Result<Vec<SeatId>, GameError> {
        let order = self.execution.window().participants();
        let start = order
            .iter()
            .position(|p| *p == self.execution.window().active_player())
            .ok_or(GameError::UnexpectedKernelPhase)?;
        Ok(order
            .iter()
            .cycle()
            .skip(start)
            .take(order.len())
            .copied()
            .collect())
    }
    fn opening_hand(&self, player: SeatId) -> Vec<ObjectId> {
        self.execution
            .window()
            .cards()
            .iter()
            .filter(|object| object.zone() == ObjectZone::Hand(player))
            .map(|object| object.id())
            .collect()
    }
    pub(super) fn shuffle_opening(
        &mut self,
        player: SeatId,
        phase: OpeningShufflePhase,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        let entropy = self.random.as_ref().ok_or(OpeningError::NotOpening)?;
        let transition = self.execution.opening_shuffle_with_phase(
            self.execution.revision(),
            player,
            entropy,
            phase,
        )?;
        let (entropy, record) = self.accept_execution(transition, facts);
        self.random = Some(entropy);
        facts.shuffle_journal.push(record);
        Ok(())
    }
    pub(super) fn draw_opening(
        &mut self,
        player: SeatId,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        let transition = self
            .execution
            .draw_cards(self.execution.revision(), player, 7.into())?;
        let draws = self.accept_execution(transition, facts);
        facts.draw_journal.append(draws);
        Ok(())
    }
    fn opening_pregame_eligible(&self, player: SeatId) -> Vec<ObjectId> {
        let starting_player = self.execution.window().active_player();
        self.opening_hand(player)
            .into_iter()
            .filter(|&id| {
                self.execution
                    .copiable_program(id)
                    .is_some_and(|p| match &p.opening_hand_action {
                        crate::program::OpeningHandAction::None => false,
                        crate::program::OpeningHandAction::PutOntoBattlefield
                        | crate::program::OpeningHandAction::RevealAndExecute(_) => true,
                        crate::program::OpeningHandAction::PutOntoBattlefieldConditional {
                            require_not_starting_player,
                            ..
                        } => {
                            !require_not_starting_player
                                || !self.execution.is_on_starting_side(player, starting_player)
                        }
                    })
            })
            .collect()
    }
    fn opening_decision(&self) -> Result<OpeningDecision, GameError> {
        let opening = self.opening.as_ref().ok_or(OpeningError::NotOpening)?;
        match &opening.stage {
            OpeningStage::Companion { cursor } => {
                let player = *self
                    .opening_order()?
                    .get(*cursor)
                    .ok_or(OpeningError::WrongStage)?;
                Ok(OpeningDecision::Companion {
                    player,
                    eligible: self.execution.opening_companions(player),
                })
            }
            OpeningStage::Declare { cursor, .. } => {
                let player = *self
                    .opening_order()?
                    .get(*cursor)
                    .ok_or(OpeningError::WrongStage)?;
                Ok(OpeningDecision::Declare {
                    player,
                    taken: opening.mulligans_taken(player),
                    can_mulligan: opening.can_mulligan(player),
                })
            }
            OpeningStage::Bottom { cohort, cursor, .. } => {
                let player = *cohort.get(*cursor).ok_or(OpeningError::WrongStage)?;
                Ok(OpeningDecision::Bottom {
                    player,
                    count: opening.charged(player),
                    hand: self.opening_hand(player),
                })
            }
            OpeningStage::PregameBattlefield { cursor, .. } => {
                let player = *self
                    .opening_order()?
                    .get(*cursor)
                    .ok_or(OpeningError::WrongStage)?;
                Ok(OpeningDecision::PregameBattlefield {
                    player,
                    eligible: self.opening_pregame_eligible(player),
                })
            }
            OpeningStage::PregameExile { player, count, .. } => Ok(OpeningDecision::PregameExile {
                player: *player,
                count: *count,
                hand: self.opening_hand(*player),
            }),
            _ => Err(OpeningError::WrongStage.into()),
        }
    }
    pub(super) fn reply_opening(
        &mut self,
        frame: &OpeningDecision,
        reply: DecisionReply,
        facts: &mut TransitionFacts,
    ) -> Result<(), GameError> {
        if &self.opening_decision()? != frame {
            return Err(OpeningError::WrongStage.into());
        }
        match (frame, reply) {
            (
                OpeningDecision::Companion { player, eligible },
                DecisionReply::OpeningBattlefield(cards),
            ) => {
                match cards.as_slice() {
                    [] => {}
                    [card] if eligible.contains(card) => {
                        let transition = self.execution.reveal_companion(
                            self.execution.revision(),
                            *player,
                            *card,
                        )?;
                        self.accept_execution(transition, facts);
                    }
                    _ => return Err(OpeningError::WrongReply.into()),
                }
                self.execution.close_companion_choice(*player);
                let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                let OpeningStage::Companion { cursor } = &mut opening.stage else {
                    return Err(OpeningError::WrongStage.into());
                };
                *cursor += 1;
            }
            (
                OpeningDecision::Declare {
                    player,
                    can_mulligan,
                    ..
                },
                DecisionReply::Mulligan(choice),
            ) => {
                if matches!(
                    choice,
                    MulliganChoice::Mulligan | MulliganChoice::ExileHandAndDraw
                ) && !can_mulligan
                {
                    return Err(OpeningError::IllegalMulligan.into());
                }
                if choice == MulliganChoice::ExileHandAndDraw {
                    let has_powder = self.opening_hand(*player).into_iter().any(|id| {
                        self.execution
                            .copiable_program(id)
                            .is_some_and(|p| p.mulligan_exile_hand_draw)
                    });
                    if !has_powder {
                        return Err(OpeningError::IllegalMulligan.into());
                    }
                    let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                    if let OpeningStage::Declare { cursor, requested } =
                        std::mem::replace(&mut opening.stage, OpeningStage::Complete)
                    {
                        opening.stage = OpeningStage::ExileHandDraw {
                            player: *player,
                            cursor,
                            requested,
                        };
                    } else {
                        return Err(OpeningError::WrongStage.into());
                    }
                } else {
                    let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                    if let OpeningStage::Declare { cursor, requested } = &mut opening.stage {
                        if choice == MulliganChoice::Mulligan {
                            requested.push(*player);
                        } else {
                            opening.kept.insert(*player);
                        }
                        *cursor += 1;
                    } else {
                        return Err(OpeningError::WrongStage.into());
                    }
                }
            }
            (
                OpeningDecision::Bottom {
                    player,
                    count,
                    hand,
                },
                DecisionReply::Bottom(selected),
            ) => {
                let chosen: BTreeSet<_> = selected.iter().copied().collect();
                if selected.len() != *count
                    || chosen.len() != selected.len()
                    || !chosen.iter().all(|id| hand.contains(id))
                {
                    return Err(OpeningError::InvalidBottom.into());
                }
                let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                if let OpeningStage::Bottom {
                    cursor,
                    selected: staged,
                    ..
                } = &mut opening.stage
                {
                    staged.insert(*player, selected);
                    *cursor += 1;
                } else {
                    return Err(OpeningError::WrongStage.into());
                }
            }
            (
                OpeningDecision::PregameBattlefield { player, eligible },
                DecisionReply::OpeningBattlefield(selected),
            ) => {
                let chosen: BTreeSet<_> = selected.iter().copied().collect();
                if chosen.len() != selected.len() || !chosen.iter().all(|id| eligible.contains(id))
                {
                    return Err(OpeningError::InvalidBottom.into());
                }
                let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                if let OpeningStage::PregameBattlefield { pending, .. } = &mut opening.stage {
                    *pending = Some((*player, selected));
                } else {
                    return Err(OpeningError::WrongStage.into());
                }
            }
            (
                OpeningDecision::PregameExile { count, hand, .. },
                DecisionReply::OpeningBattlefield(selected),
            ) => {
                let chosen: BTreeSet<_> = selected.iter().copied().collect();
                if selected.len() != *count
                    || chosen.len() != selected.len()
                    || !chosen.iter().all(|id| hand.contains(id))
                {
                    return Err(OpeningError::InvalidBottom.into());
                }
                let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                if let OpeningStage::PregameExile { pending, .. } = &mut opening.stage {
                    *pending = Some(selected);
                } else {
                    return Err(OpeningError::WrongStage.into());
                }
            }
            _ => return Err(OpeningError::WrongReply.into()),
        }
        Ok(())
    }
    pub(super) fn drive_opening(&mut self, facts: &mut TransitionFacts) -> Result<(), GameError> {
        loop {
            let stage = self
                .opening
                .as_ref()
                .ok_or(OpeningError::NotOpening)?
                .stage
                .clone();
            match stage {
                OpeningStage::Companion { cursor } => {
                    let order = self.opening_order()?;
                    if let Some((index, _)) = order
                        .iter()
                        .enumerate()
                        .skip(cursor)
                        .find(|(_, seat)| !self.execution.opening_companions(**seat).is_empty())
                    {
                        self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                            OpeningStage::Companion { cursor: index };
                        self.bind_decision(RuleFrame::Opening(self.opening_decision()?))?;
                        return Ok(());
                    }
                    self.execution.close_initial_companion_choices();
                    for &player in &order {
                        self.shuffle_opening(player, OpeningShufflePhase::Initial, facts)?;
                    }
                    for player in order {
                        self.draw_opening(player, facts)?;
                    }
                    self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                        OpeningStage::Declare {
                            cursor: 0,
                            requested: vec![],
                        };
                }
                OpeningStage::Declare { cursor, requested } => {
                    let order = self.opening_order()?;
                    if let Some(&player) = order.get(cursor) {
                        let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                        if opening.kept(player) || !opening.can_mulligan(player) {
                            opening.kept.insert(player);
                            opening.stage = OpeningStage::Declare {
                                cursor: cursor + 1,
                                requested,
                            };
                            continue;
                        }
                        self.bind_decision(RuleFrame::Opening(self.opening_decision()?))?;
                        return Ok(());
                    }
                    if requested.is_empty() {
                        let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                        let cohort: Vec<SeatId> = order
                            .into_iter()
                            .filter(|&player| opening.charged(player) > 0)
                            .collect();
                        opening.stage = if cohort.is_empty() {
                            OpeningStage::PregameBattlefield {
                                cursor: 0,
                                pending: None,
                            }
                        } else {
                            OpeningStage::Bottom {
                                cohort,
                                cursor: 0,
                                selected: BTreeMap::new(),
                            }
                        };
                        continue;
                    }
                    // Bracket the complete simultaneous return cohort with actual receipts.
                    let selected = requested
                        .iter()
                        .map(|player| (*player, self.opening_hand(*player)))
                        .collect::<Vec<_>>();
                    let transition = self.execution.opening_move_cohort(
                        self.execution.revision(),
                        OpeningMovePhase::ReturnForMulligan,
                        &requested,
                        &selected,
                    )?;
                    self.accept_execution(transition, facts);
                    for &player in &requested {
                        self.shuffle_opening(player, OpeningShufflePhase::Mulligan, facts)?;
                    }
                    for &player in &requested {
                        self.draw_opening(player, facts)?;
                    }
                    let opening = self.opening.as_mut().ok_or(OpeningError::NotOpening)?;
                    for &player in &requested {
                        let count = opening
                            .mulligans_taken(player)
                            .checked_add(1)
                            .ok_or(OpeningError::IllegalMulligan)?;
                        opening.taken.insert(player, count);
                    }
                    // Standard London mulligan (CR 103.5): players decide Keep vs Mulligan
                    // on their newly drawn 7-card hand before putting charged cards on bottom.
                    opening.stage = OpeningStage::Declare {
                        cursor: 0,
                        requested: vec![],
                    };
                }
                OpeningStage::ExileHandDraw {
                    player,
                    cursor,
                    requested,
                } => {
                    let hand = self.opening_hand(player);
                    let draw_count = hand.len();
                    if !hand.is_empty() {
                        let transition = self.execution.opening_exile_from_hand(
                            self.execution.revision(),
                            player,
                            &hand,
                        )?;
                        self.accept_execution(transition, facts);
                    }
                    if draw_count > 0 {
                        let transition = self.execution.draw_cards(
                            self.execution.revision(),
                            player,
                            i64::try_from(draw_count).unwrap_or(i64::MAX).into(),
                        )?;
                        let draws = self.accept_execution(transition, facts);
                        facts.draw_journal.append(draws);
                    }
                    self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                        OpeningStage::Declare { cursor, requested };
                }
                OpeningStage::Bottom {
                    cohort,
                    cursor,
                    selected,
                } => {
                    if let Some(&player) = cohort.get(cursor) {
                        if self
                            .opening
                            .as_ref()
                            .ok_or(OpeningError::NotOpening)?
                            .charged(player)
                            == 0
                        {
                            self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                                OpeningStage::Bottom {
                                    cohort,
                                    cursor: cursor + 1,
                                    selected,
                                };
                            continue;
                        }
                        self.bind_decision(RuleFrame::Opening(self.opening_decision()?))?;
                        return Ok(());
                    }
                    let mut rows = Vec::new();
                    for &player in &cohort {
                        let charge = self
                            .opening
                            .as_ref()
                            .ok_or(OpeningError::NotOpening)?
                            .charged(player);
                        if charge > 0 {
                            rows.push((
                                player,
                                selected
                                    .get(&player)
                                    .ok_or(OpeningError::InvalidBottom)?
                                    .clone(),
                            ));
                        }
                    }
                    if !rows.is_empty() {
                        let transition = self.execution.opening_move_cohort(
                            self.execution.revision(),
                            OpeningMovePhase::ChargedBottom,
                            &cohort,
                            &rows,
                        )?;
                        self.accept_execution(transition, facts);
                    }
                    self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                        OpeningStage::PregameBattlefield {
                            cursor: 0,
                            pending: None,
                        };
                }
                OpeningStage::PregameBattlefield { cursor, pending } => {
                    if let Some((player, selected)) = pending {
                        let mut exile_count: usize = 0;
                        if !selected.is_empty() {
                            let mut to_battlefield = Vec::new();
                            let mut to_reveal = Vec::new();
                            for id in selected {
                                match self
                                    .execution
                                    .copiable_program(id)
                                    .map(|p| &p.opening_hand_action)
                                {
                                    Some(crate::program::OpeningHandAction::PutOntoBattlefield) => {
                                        to_battlefield.push(id);
                                    }
                                    Some(
                                        crate::program::OpeningHandAction::PutOntoBattlefieldConditional {
                                            exile_from_hand,
                                            ..
                                        },
                                    ) => {
                                        to_battlefield.push(id);
                                        exile_count =
                                            exile_count.saturating_add(usize::from(*exile_from_hand));
                                    }
                                    Some(crate::program::OpeningHandAction::RevealAndExecute(
                                        _,
                                    )) => {
                                        to_reveal.push(id);
                                    }
                                    _ => {}
                                }
                            }
                            if !to_battlefield.is_empty() {
                                let transition = self.execution.opening_enter_battlefield(
                                    self.execution.revision(),
                                    player,
                                    &to_battlefield,
                                )?;
                                self.accept_execution(transition, facts);
                            }
                            if !to_reveal.is_empty() {
                                let transition = self.execution.opening_reveal_schedule(
                                    self.execution.revision(),
                                    player,
                                    &to_reveal,
                                )?;
                                self.accept_execution(transition, facts);
                            }
                        }
                        let required_exile = exile_count.min(self.opening_hand(player).len());
                        if required_exile > 0 {
                            self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                                OpeningStage::PregameExile {
                                    cursor,
                                    player,
                                    count: required_exile,
                                    pending: None,
                                };
                        } else {
                            self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                                OpeningStage::PregameBattlefield {
                                    cursor: cursor + 1,
                                    pending: None,
                                };
                        }
                        continue;
                    }
                    let order = self.opening_order()?;
                    let Some(&player) = order.get(cursor) else {
                        self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                            OpeningStage::Complete;
                        continue;
                    };
                    if self.opening_pregame_eligible(player).is_empty() {
                        self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                            OpeningStage::PregameBattlefield {
                                cursor: cursor + 1,
                                pending: None,
                            };
                        continue;
                    }
                    self.bind_decision(RuleFrame::Opening(self.opening_decision()?))?;
                    return Ok(());
                }
                OpeningStage::PregameExile {
                    cursor,
                    player,
                    pending,
                    ..
                } => {
                    if let Some(selected) = pending {
                        if !selected.is_empty() {
                            let transition = self.execution.opening_exile_from_hand(
                                self.execution.revision(),
                                player,
                                &selected,
                            )?;
                            self.accept_execution(transition, facts);
                        }
                        self.opening.as_mut().ok_or(OpeningError::NotOpening)?.stage =
                            OpeningStage::PregameBattlefield {
                                cursor: cursor + 1,
                                pending: None,
                            };
                        continue;
                    }
                    self.bind_decision(RuleFrame::Opening(self.opening_decision()?))?;
                    return Ok(());
                }
                OpeningStage::Complete => {
                    if self.turn.is_some() {
                        return Err(OpeningError::WrongStage.into());
                    }
                    let schedule = TurnScheduler::new(
                        TurnStart::default(),
                        self.execution.window().original_participants().len() == 2
                            || (self.execution.table_variant().uses_shared_team_turns()
                                && self.execution.table_variant()
                                    != crate::variants::TableVariant::Archenemy),
                    )?;
                    let active = self.execution.window().active_player();
                    let transition = self.execution.enter_calendar(
                        self.execution.revision(),
                        None,
                        &schedule,
                        active,
                    )?;
                    self.accept_execution(transition, facts);
                    facts.turn_transitions.push(TurnTransition {
                        from: None,
                        to: schedule.position(),
                        active_before: active,
                        active_after: active,
                    });
                    self.turn = Some(schedule);
                    return Ok(());
                }
            }
        }
    }
    /// Host-only native entropy append. A future authenticated host must serialize
    /// acceptance; no player command, entropy source guarantee or wire API exists.
    pub fn supply_entropy(
        &self,
        basis: &GameBasis,
        words: Vec<u64>,
    ) -> Result<NativeCandidate, GameError> {
        self.validate_basis(basis)?;
        if self.outcome().is_some() {
            return Err(GameError::GameEnded);
        }
        if !self.execution.state_based_losses().is_empty() {
            return Err(GameError::PlayerEliminationRequired);
        }
        let revision = self
            .basis
            .revision
            .checked_add(1)
            .ok_or(GameError::RevisionExhausted)?;
        let empty = EntropyTape::new(vec![]);
        let searching = matches!(self.pending.as_ref().map(|p| &p.frame), Some(RuleFrame::LibraryTop(frame)) if frame.kind() == crate::effects::LibraryChoiceKind::Search);
        let random = self
            .random
            .as_ref()
            .or((searching || self.execution.has_stacked_random_operation()).then_some(&empty))
            .ok_or(OpeningError::NotOpening)?
            .appended(words)?;
        let mut next = self.clone();
        next.cascade_reveals.clear();
        next.random = Some(random);
        next.basis.revision = revision;
        if let Some(pending) = &self.pending {
            next.bind_decision(pending.frame.clone())?;
        }
        next.finalize_checked_losses();
        Ok(NativeCandidate {
            base: CandidateBase::Advance(self.basis.clone()),
            next,
            facts: TransitionFacts::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        effects::Program,
        object_identity::{CardId, ObjectDestination},
    };
    fn fixture(words: usize) -> GameState {
        let mut cards = vec![];
        for player in [SeatId(0), SeatId(1)] {
            for index in 0..12 {
                cards.push(SeedCard {
                    card: CardId(u64::from(player.0) * 100 + index + 1),
                    owner: player,
                    destination: ObjectDestination::LibraryBottom,
                    program: Program::creature(
                        None,
                        1.into(),
                        1.into(),
                        std::collections::BTreeSet::new(),
                    ),
                });
            }
        }
        GameState::initialize_opening(
            GameId(1200),
            GameContext::new(
                "r".into(),
                "cr".into(),
                "c".into(),
                "p".into(),
                "opening".into(),
                crate::test_support::creature_types::synthetic_vocabulary_for_rules("cr").id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            OpeningSetup {
                seed: GameSeed::with_uniform_life(
                    vec![SeatId(0), SeatId(1)],
                    SeatId(0),
                    cards,
                    vec![],
                    vec![],
                    20.into(),
                    CombatRules::UnrestrictedFreeForAll,
                    crate::test_support::creature_types::synthetic_vocabulary_for_rules("cr"),
                    std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
                ),
                entropy: EntropyTape::new(vec![0; words]),
            },
        )
        .unwrap()
        .into_state()
    }
    fn input(state: &GameState, choice: DecisionReply) -> GameInput {
        let decision = state.pending_decision().unwrap();
        GameInput {
            basis: state.basis().clone(),
            actor: decision.chooser(),
            command: GameCommand::Reply {
                decision: decision.id(),
                choice,
            },
        }
    }
    fn reply(state: &GameState, choice: DecisionReply) -> GameState {
        state.advance(input(state, choice)).unwrap().into_state()
    }
    #[test]
    fn failed_last_declaration_keeps_prior_vote_and_all_accepted_physical_state() {
        for fault in 0..7 {
            let initial = fixture(if fault == 0 { 22 } else { 1000 });
            let mut state = reply(&initial, DecisionReply::Mulligan(MulliganChoice::Mulligan));
            match fault {
                0 => {}
                1 => state
                    .execution
                    .set_test_object_allocator(u64::MAX - 8, true),
                2 => state
                    .execution
                    .set_test_object_allocator(u64::MAX - 8, false),
                3 => state.execution.set_test_window_revision(u64::MAX - 2),
                4 => state.execution.set_test_revision(u64::MAX - 2),
                5 => state.next_decision = u64::MAX,
                _ => state.basis.revision = u64::MAX,
            }
            let before = state.clone();
            assert!(
                state
                    .advance(input(&state, DecisionReply::Mulligan(MulliganChoice::Keep)))
                    .is_err()
            );
            assert_eq!(state, before);
            assert_eq!(state.opening().unwrap().mulligans_taken(SeatId(0)), 0);
            assert_eq!(state.opening_hand(SeatId(0)).len(), 7);
        }
    }
    #[test]
    fn failed_last_bottom_preserves_earlier_staged_choice_and_both_seven_card_hands() {
        for token_fault in [false, true] {
            let mut state = fixture(1000);
            for _ in 0..2 {
                state = reply(&state, DecisionReply::Mulligan(MulliganChoice::Mulligan));
            }
            for _ in 0..2 {
                state = reply(&state, DecisionReply::Mulligan(MulliganChoice::Keep));
            }
            let a = state.opening_hand(SeatId(0))[0];
            state = reply(&state, DecisionReply::Bottom(vec![a]));
            let b = state.opening_hand(SeatId(1))[0];
            if token_fault {
                state.basis.revision = u64::MAX;
            } else {
                state
                    .execution
                    .set_test_object_allocator(u64::MAX - 1, true);
            }
            let before = state.clone();
            assert!(
                state
                    .advance(input(&state, DecisionReply::Bottom(vec![b])))
                    .is_err()
            );
            assert_eq!(state, before);
            assert_eq!(state.opening_hand(SeatId(0)).len(), 7);
            assert_eq!(state.opening_hand(SeatId(1)).len(), 7);
        }
    }
    #[test]
    fn entropy_supply_failure_does_not_append_or_replace_the_current_decision() {
        let mut state = fixture(22);
        state.next_decision = u64::MAX;
        let before = state.clone();
        assert_eq!(
            state.supply_entropy(state.basis(), vec![42]),
            Err(GameError::DecisionIdentityExhausted)
        );
        assert_eq!(state, before);
    }

    fn two_hg_fixture() -> GameState {
        let seats = vec![SeatId(0), SeatId(1), SeatId(2), SeatId(3)];
        let mut cards = vec![];
        for &player in &seats {
            for index in 0..15 {
                cards.push(SeedCard {
                    card: CardId(u64::from(player.0) * 100 + index + 1),
                    owner: player,
                    destination: ObjectDestination::LibraryBottom,
                    program: Program::creature(
                        None,
                        1.into(),
                        1.into(),
                        std::collections::BTreeSet::new(),
                    ),
                });
            }
        }
        let mut seed = GameSeed::with_uniform_life(
            seats,
            SeatId(0),
            cards,
            vec![],
            vec![],
            crate::variants::TWO_HEADED_GIANT_STARTING_LIFE.into(),
            CombatRules::UnrestrictedFreeForAll,
            crate::test_support::creature_types::synthetic_vocabulary_for_rules("cr"),
            std::sync::Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        );
        seed.table_variant = crate::variants::TableVariant::TwoHeadedGiant;
        seed.seat_teams = std::collections::BTreeMap::from([
            (SeatId(0), crate::variants::TeamId(0)),
            (SeatId(1), crate::variants::TeamId(0)),
            (SeatId(2), crate::variants::TeamId(1)),
            (SeatId(3), crate::variants::TeamId(1)),
        ]);
        GameState::initialize_opening(
            GameId(1201),
            GameContext::new(
                "r".into(),
                "cr".into(),
                "c".into(),
                "p".into(),
                "two_headed_giant".into(),
                crate::test_support::creature_types::synthetic_vocabulary_for_rules("cr").id(),
                spellwake_contracts::names::NameRules::literal_names().id(),
            )
            .unwrap(),
            OpeningSetup {
                seed,
                entropy: EntropyTape::new(vec![0; 1024]),
            },
        )
        .unwrap()
        .into_state()
    }

    #[test]
    fn two_headed_giant_concession_eliminates_entire_team_and_ends_game() {
        let mut state = two_hg_fixture();
        // Everyone keeps opening 7 (with 30 shared life per team).
        for _ in 0..4 {
            state = reply(&state, DecisionReply::Mulligan(MulliganChoice::Keep));
        }
        assert_eq!(state.execution().life_total(SeatId(0)), Some(&30.into()));
        assert_eq!(state.execution().life_total(SeatId(2)), Some(&30.into()));
        // CR 810.8a / 810.8b: Seat 0 conceding causes Team 0 (Seats 0 and 1) to lose immediately.
        let concluded = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor: SeatId(0),
                command: GameCommand::Concede,
            })
            .unwrap()
            .into_state();
        let conclusion = concluded.conclusion().expect("2HG team concede ends game");
        assert_eq!(
            conclusion.outcome(),
            crate::draw::GameOutcome::Winner(SeatId(2))
        );
        let losers: std::collections::BTreeSet<SeatId> = conclusion.losing_players().collect();
        assert_eq!(
            losers,
            std::collections::BTreeSet::from([SeatId(0), SeatId(1)])
        );
    }

    #[test]
    fn two_headed_giant_starting_team_skips_first_draw_and_opposing_team_draws() {
        let mut state = two_hg_fixture();
        for _ in 0..4 {
            state = reply(&state, DecisionReply::Mulligan(MulliganChoice::Keep));
        }
        // Advance through Turn 1 (Seat 0), Turn 2 (Seat 1), Turn 3 (Seat 2), Turn 4 (Seat 3)
        // by passing priority (and discarding to hand size 7 during cleanup if needed).
        let mut seen_main_hands: std::collections::BTreeMap<SeatId, usize> =
            std::collections::BTreeMap::new();
        let priority_holder = |s: &GameState| -> SeatId {
            match s.execution().window().phase() {
                crate::stack_window::WindowPhase::Priority(
                    crate::priority::PriorityPhase::Ready { holder },
                ) => holder,
                other => panic!("expected priority ready, got {other:?}"),
            }
        };
        for _ in 0..400 {
            if seen_main_hands.len() == 4 {
                break;
            }
            if let Some(pos) = state.turn.as_ref().map(|t| t.position())
                && pos.step == crate::turn::Step::PrecombatMain
            {
                for seat in state.execution().active_team_seats() {
                    seen_main_hands
                        .entry(seat)
                        .or_insert_with(|| state.opening_hand(seat).len());
                }
            }
            if let Some(decision) = state.pending_decision() {
                let chooser = decision.chooser();
                let choice = match decision.frame() {
                    RuleFrame::Checks(crate::checks::CheckDecision::CleanupDiscard(frame)) => {
                        DecisionReply::Discard(vec![frame.domain()[0]])
                    }
                    _ => panic!(
                        "unexpected decision during pass-through: {:?}",
                        decision.frame()
                    ),
                };
                state = state
                    .advance(GameInput {
                        basis: state.basis().clone(),
                        actor: chooser,
                        command: GameCommand::Reply {
                            decision: decision.id(),
                            choice,
                        },
                    })
                    .unwrap()
                    .into_state();
            } else {
                let holder = priority_holder(&state);
                state = state
                    .advance(GameInput {
                        basis: state.basis().clone(),
                        actor: holder,
                        command: GameCommand::Pass,
                    })
                    .unwrap()
                    .into_state();
            }
        }
        // CR 103.8b: Starting team (Seats 0 and 1) both skip their Turn 1 draw (7 cards).
        assert_eq!(seen_main_hands.get(&SeatId(0)), Some(&7));
        assert_eq!(seen_main_hands.get(&SeatId(1)), Some(&7));
        // Opposing team (Seats 2 and 3) both draw on their first turn (8 cards).
        assert_eq!(seen_main_hands.get(&SeatId(2)), Some(&8));
        assert_eq!(seen_main_hands.get(&SeatId(3)), Some(&8));
    }

    #[test]
    fn two_headed_giant_shared_poison_threshold_is_fifteen() {
        let mut state = two_hg_fixture();
        for _ in 0..4 {
            state = reply(&state, DecisionReply::Mulligan(MulliganChoice::Keep));
        }
        let priority_holder = |s: &GameState| -> SeatId {
            match s.execution().window().phase() {
                crate::stack_window::WindowPhase::Priority(
                    crate::priority::PriorityPhase::Ready { holder },
                ) => holder,
                other => panic!("expected priority ready, got {other:?}"),
            }
        };
        // CR 810.10: Giving 10 poison counters to Seat 0 synchronizes to Seat 1,
        // and CR 810.8d threshold is 15 (so 10 is NOT lethal in 2HG).
        state.execution.set_poison_counters(SeatId(0), 10.into());
        assert_eq!(state.execution().poison_counters(SeatId(0)), 10.into());
        assert_eq!(state.execution().poison_counters(SeatId(1)), 10.into());
        let holder = priority_holder(&state);
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
        assert!(state.conclusion().is_none(), "10 poison must not end 2HG");
        // Reaching 15 shared poison counters triggers SBA team loss!
        state.execution.set_poison_counters(SeatId(1), 15.into());
        assert_eq!(state.execution().poison_counters(SeatId(0)), 15.into());
        let holder = priority_holder(&state);
        let after = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
        let conclusion = after.conclusion().expect("15 poison must end 2HG");
        assert_eq!(
            conclusion.outcome(),
            crate::draw::GameOutcome::Winner(SeatId(2))
        );
        let losers: std::collections::BTreeSet<SeatId> = conclusion.losing_players().collect();
        assert_eq!(
            losers,
            std::collections::BTreeSet::from([SeatId(0), SeatId(1)])
        );
    }
}
