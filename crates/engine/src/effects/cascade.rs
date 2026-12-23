//! Cascade retains the exact cards it exiled, including the spell's captured mana value.
use super::*;
use crate::occurrence::{EventCause, RulesOccurrence, TriggerRelated, ZoneReason};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CascadeBatch {
    pub(super) limit: RulesInteger,
    pub(super) candidate: Option<ObjectId>,
    exiled: Vec<ObjectId>,
    pub(super) as_you_cascade_done: usize,
}

impl CascadeBatch {
    fn qualifies_card(&self, program: &Program) -> bool {
        !program.has_type(CardType::Land) && below_cascade_limit(&program.mana_value(), &self.limit)
    }
    pub(super) fn allows_result(&self, selected: ObjectId, result: &RulesInteger) -> bool {
        self.candidate == Some(selected) && below_cascade_limit(result, &self.limit)
    }
}
// A roll creates a separate journal occurrence for every result. Refuse
// excessive materialization before drawing or reserving, returning a typed
// resource failure to the host with the whole action still uncommitted.
pub(super) enum RandomBatchKind {
    Roll,
    Conjure,
}
pub(super) fn check_random_batch(
    kind: RandomBatchKind,
    count: usize,
) -> Result<(), crate::shuffle::EntropyError> {
    // Portable charges avoid changing the acceptance boundary across ABIs.
    // A conjure also materializes a card program and a new game object.
    const MAX_BATCH_CHARGE: usize = 64 * 1024 * 1024;
    let charge = match kind {
        RandomBatchKind::Roll => 8 * 1024,
        RandomBatchKind::Conjure => 64 * 1024,
    };
    if count > MAX_BATCH_CHARGE / charge {
        return Err(crate::shuffle::EntropyError::Capacity);
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct CoinBatch {
    pub(super) kept: Vec<bool>,
    pub(super) pending: std::collections::VecDeque<usize>,
}
impl CoinBatch {
    fn push(&mut self, result: Option<bool>) {
        if result.is_none() {
            self.pending.push_back(self.kept.len());
        }
        self.kept.push(result.unwrap_or(false));
    }
}

pub(super) struct DieRollPlan {
    sides: std::num::NonZeroU16,
    count: usize,
    ignore_lowest: usize,
    ignore_highest: usize,
    pub(super) ignore_chosen: usize,
    pub(super) sum_extra: usize,
    delta: i32,
}

impl DieRollPlan {
    /// Apply the same extra dice, modifiers and ignored roll order to both
    /// stack and replacement rolls, drawing from the caller's entropy cut.
    pub(super) fn roll(
        &self,
        tape: &EntropyTape,
    ) -> Result<(Vec<u16>, EntropyTape), crate::shuffle::EntropyError> {
        use crate::shuffle::EntropyError;
        let total = [
            self.ignore_lowest,
            self.ignore_highest,
            self.ignore_chosen,
            self.sum_extra,
        ]
        .into_iter()
        .try_fold(self.count, usize::checked_add)
        .ok_or(EntropyError::Capacity)?;
        check_random_batch(RandomBatchKind::Roll, total)?;
        let (indices, entropy) = tape.uniform_indices(usize::from(self.sides.get()), total)?;
        let mut rolls = indices
            .into_iter()
            .map(|idx| {
                let raw = u16::try_from(idx + 1).map_err(|_| EntropyError::InvalidBound)?;
                Ok(EffectWindow::apply_die_roll_delta(raw, self.delta))
            })
            .collect::<Result<Vec<_>, EntropyError>>()?;
        if self.ignore_lowest + self.ignore_highest > 0 {
            // Equal rolls retain their original order. Lowest removes the first
            // tie and highest removes the last tie.
            let mut order = (0..rolls.len()).collect::<Vec<_>>();
            order.sort_unstable_by_key(|i| (rolls[*i], *i));
            let mut keep = vec![true; rolls.len()];
            for &idx in order
                .iter()
                .take(self.ignore_lowest)
                .chain(order.iter().rev().take(self.ignore_highest))
            {
                keep[idx] = false;
            }
            let mut index = 0;
            rolls.retain(|_| {
                index += 1;
                keep[index - 1]
            });
        }
        Ok((rolls, entropy))
    }
}
impl EffectWindow {
    pub(super) fn die_roll_plan(
        &mut self,
        player: SeatId,
        sides: std::num::NonZeroU16,
        count: &RulesInteger,
    ) -> Result<DieRollPlan, EffectError> {
        let count = if count.is_positive() {
            count
                .to_usize()
                .ok_or(EffectError::ReplacementWorkExceeded)?
        } else {
            0
        };
        let (ignore_lowest, ignore_highest, ignore_chosen, sum_extra) = if count > 0 {
            let current = self.evaluated_characteristics()?;
            let (low, high, chosen) = self.count_roll_dice_replacements(&current, player, false);
            let extra = self.consume_roll_multiple_dice_take_total(&current, player, sides.get());
            (low, high, chosen, extra)
        } else {
            (0, 0, 0, 0)
        };
        Ok(DieRollPlan {
            sides,
            count,
            ignore_lowest,
            ignore_highest,
            ignore_chosen,
            sum_extra,
            delta: self.die_roll_result_delta(player),
        })
    }
    /// Return the CR 202.3e mana value of a spell object currently on the stack,
    /// including chosen X values and face-down/transformed adjustments.
    pub fn stack_spell_mana_value(&self, object: ObjectId) -> Result<RulesInteger, EffectError> {
        let card = self
            .window
            .cards()
            .get(object)
            .filter(|c| c.zone() == ObjectZone::Stack)
            .ok_or(EffectError::InconsistentProgram)?;
        Ok(if card.face_down().is_some() {
            0.into()
        } else {
            let program = self
                .copiable_program(object)
                .ok_or(EffectError::InconsistentProgram)?;
            let fixed = if card.transformed()
                && card
                    .front_program(&self.programs)
                    .is_some_and(|front| front.modal_back.is_none())
            {
                card.front_program(&self.programs)
                    .map(Program::mana_value)
                    .ok_or(EffectError::InconsistentProgram)?
            } else {
                program.mana_value()
            };
            if program.x_mana_symbols == 0 {
                return Ok(fixed);
            }
            let entry = self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .chain(self.window.checking_targets())
                .find(|entry| self.window.spell_object(entry) == Some(object))
                .ok_or(EffectError::InconsistentProgram)?;
            entry.chosen_x().map_or(fixed.clone(), |x| {
                fixed.plus(&x.times(&i64::from(program.x_mana_symbols).into()))
            })
        })
    }
    fn instruction_uses_random(op: &Instruction) -> bool {
        if let Instruction::ZoneOp(spec) = op {
            return spec.shuffle_library.is_some()
                || matches!(spec.selection, crate::toolbox::ZoneSelection::Random { .. })
                || matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Library {
                        position: crate::toolbox::LibraryOrderPos::ShuffleInto
                            | crate::toolbox::LibraryOrderPos::BottomRandom
                    }
                );
        }
        if let Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } = op
        {
            return body.instructions.iter().any(Self::instruction_uses_random);
        }

        match op {
            Instruction::StackOp(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::StackOpKind::Cascade
                        | crate::toolbox::StackOpKind::CascadeBottom
                        | crate::toolbox::StackOpKind::Discover { .. }
                ) =>
            {
                true
            }
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                        | crate::toolbox::PlayerMutation::ChooseRandomCardName { .. }
                        | crate::toolbox::PlayerMutation::KeywordAction(
                            crate::toolbox::PlayerKeywordAction::RollToVisitAttractions
                        )
                        | crate::toolbox::PlayerMutation::RandomEvent(
                            crate::toolbox::RandomEventOp::RollDie { .. }
                                | crate::toolbox::RandomEventOp::BreakDieRollTies { .. }
                                | crate::toolbox::RandomEventOp::RollDieAndStore { .. }
                                | crate::toolbox::RandomEventOp::RerollStoredResults { .. }
                                | crate::toolbox::RandomEventOp::FlipCoins { .. }
                                | crate::toolbox::RandomEventOp::PutRandomMissingCounter { .. }
                        )
                ) || matches!(
                    &spec.op,
                    crate::toolbox::PlayerMutation::ConjureCards(conjure) if conjure.random
                ) =>
            {
                true
            }
            Instruction::SearchLibrary { .. } => true,
            Instruction::RepeatLoop(spec) => spec
                .body
                .instructions
                .iter()
                .any(Self::instruction_uses_random),
            Instruction::EmitReflexiveTrigger { body }
            | Instruction::FixedTargetClause(body)
            | Instruction::ForEach { body, .. }
            | Instruction::ForEachPlayerQuery { body, .. } => {
                body.instructions.iter().any(Self::instruction_uses_random)
            }
            Instruction::PromptChoice(spec) => matches!(
                spec.domain,
                crate::toolbox::PromptDomain::Players { random: true, .. }
                    | crate::toolbox::PromptDomain::RandomOption { .. }
                    | crate::toolbox::PromptDomain::RandomNumber { .. }
            ),
            _ => false,
        }
    }

    pub(crate) fn has_stacked_random_operation(&self) -> bool {
        self.payloads
            .values()
            .filter_map(StackPayload::instructions)
            .any(|body| body.iter().any(Self::instruction_uses_random))
    }

    pub(super) fn cascade_batch(&self, entry: StackEntryId) -> Option<&CascadeBatch> {
        let StackPayload::Instructions(payload) = self.payloads.get(&entry)? else {
            return None;
        };
        payload.cascade.as_ref()
    }
    fn set_cascade(
        &mut self,
        entry: StackEntryId,
        batch: Option<CascadeBatch>,
    ) -> Result<(), EffectError> {
        let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry) else {
            return Err(EffectError::InconsistentProgram);
        };
        payload.cascade = batch;
        Ok(())
    }
    /// CR 702.85a examines individual exiled objects in top-to-bottom order.
    pub(super) fn exile_for_cascade(
        &mut self,
        cursor: &ResolutionCursor,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let binding = self
            .execution_bindings(cursor.entry)
            .and_then(|b| b.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        let [member] = binding.causes.members() else {
            return Err(EffectError::InconsistentProgram);
        };
        let TriggerRelated::SpellCast(cast) = &member.related else {
            return Err(EffectError::InconsistentProgram);
        };
        let source = cast.spell().object.id();
        let limit = if self
            .window
            .cards()
            .get(source)
            .is_some_and(|o| o.zone() == ObjectZone::Stack)
        {
            self.stack_spell_mana_value(source)?
        } else {
            cast.mana_value().clone()
        };
        let mut batch = CascadeBatch {
            limit,
            candidate: None,
            exiled: Vec::new(),
            as_you_cascade_done: 0,
        };
        let actor = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?
            .controller();
        while let Some(&top) = self.window.cards().library(actor).first() {
            let before = self.rules_snapshot(None)?;
            let (window, exit) = self.window.resolution_move_with_exit(
                self.window.revision(),
                top,
                ObjectDestination::Exile,
            )?;
            let crate::stack_window::StackExit::Object(movement) = exit else {
                return Err(EffectError::InconsistentProgram);
            };
            self.window = window;
            let object = movement.after.id();
            let program = self
                .copiable_program(object)
                .ok_or(EffectError::InconsistentProgram)?;
            let eligible = batch.qualifies_card(program);
            self.emit_from(
                EventCause::Instruction {
                    entry: cursor.entry,
                    instruction: cursor.instruction,
                },
                &before,
                None,
                append,
                |prev, now, controllers| {
                    Ok(vec![occurrence_flow::zone_occurrence_at(
                        prev,
                        now,
                        &movement,
                        ZoneReason::CascadeExile,
                        controllers,
                    )?])
                },
            )?;
            batch.exiled.push(object);
            if eligible {
                batch.candidate = Some(object);
                break;
            }
        }
        self.set_cascade(cursor.entry, Some(batch))
    }
    pub(super) fn next_as_you_cascade_body(
        &mut self,
        entry: StackEntryId,
        actor: SeatId,
    ) -> Result<Option<Vec<Instruction>>, EffectError> {
        let done = self
            .cascade_batch(entry)
            .ok_or(EffectError::InconsistentProgram)?
            .as_you_cascade_done;
        let eval = self.evaluated_characteristics()?;
        let mut bodies: Vec<Vec<Instruction>> = Vec::new();
        for perm in eval.objects.values() {
            if perm.zone != ObjectZone::Battlefield || perm.controller != Some(actor) {
                continue;
            }
            for ability in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::AsYouCascade {
                    body, ..
                } = ability
                {
                    bodies.push(body.instructions.clone());
                }
            }
        }
        let Some(next_ops) = bodies.into_iter().nth(done) else {
            return Ok(None);
        };
        if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
            && let Some(batch) = payload.cascade.as_mut()
        {
            batch.as_you_cascade_done = done.saturating_add(1);
        }
        Ok(Some(next_ops))
    }
    pub(super) fn cascade_remaining(
        &self,
        entry: StackEntryId,
    ) -> Result<Vec<ObjectId>, EffectError> {
        Ok(self
            .cascade_batch(entry)
            .ok_or(EffectError::InconsistentProgram)?
            .exiled
            .iter()
            .copied()
            .filter(|id| {
                self.window
                    .cards()
                    .get(*id)
                    .is_some_and(|obj| obj.zone() == ObjectZone::Exile)
            })
            .collect())
    }
    pub(super) fn return_cascade_cards(
        &mut self,
        cursor: &ResolutionCursor,
        ordered: &[ObjectId],
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if !ordered.is_empty() {
            let before = self.rules_snapshot(None)?;
            let mut movements = Vec::with_capacity(ordered.len());
            for &id in ordered {
                let (window, exit) = self.window.resolution_move_with_exit(
                    self.window.revision(),
                    id,
                    ObjectDestination::LibraryBottom,
                )?;
                let crate::stack_window::StackExit::Object(movement) = exit else {
                    return Err(EffectError::InconsistentProgram);
                };
                self.window = window;
                movements.push(movement);
            }
            self.emit_from(
                EventCause::Instruction {
                    entry: cursor.entry,
                    instruction: cursor.instruction,
                },
                &before,
                None,
                append,
                |prev, now, controllers| {
                    movements
                        .iter()
                        .map(|m| {
                            occurrence_flow::zone_occurrence_at(
                                prev,
                                now,
                                m,
                                ZoneReason::CascadeBottom,
                                controllers,
                            )
                        })
                        .collect::<Result<Vec<RulesOccurrence>, _>>()
                },
            )?;
        }
        self.set_cascade(cursor.entry, None)?;
        self.advance_instruction()
    }
    pub(super) fn random_move_candidates(
        &self,
        instruction: &Instruction,
    ) -> Result<Vec<ObjectId>, EffectError> {
        use crate::program::ResolvingPlayer;
        match instruction {
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                ) =>
            {
                let player = self.resolving_player(ResolvingPlayer::TargetPlayer)?;
                Ok(self
                    .evaluated_characteristics()?
                    .objects
                    .values()
                    .filter(|permanent| {
                        permanent.zone == ObjectZone::Battlefield
                            && permanent.controller == Some(player)
                    })
                    .map(|permanent| permanent.object)
                    .collect())
            }
            _ => Err(EffectError::InconsistentProgram),
        }
    }

    /// A host-owned random-order continuation. It is never published as a player decision.
    pub(crate) fn random_resolution_pending(&self) -> bool {
        let Some(PendingWork::OptionalEffect(work)) = &self.pending_work else {
            return false;
        };
        if work
            .cursor
            .revealed_piles
            .as_ref()
            .is_some_and(|piles| piles.pending_random_bottom.is_some())
            || work
                .cursor
                .results
                .discover_state
                .as_ref()
                .is_some_and(|d| d.awaiting_random_bottom)
        {
            return true;
        }
        match self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|body| body.get(work.cursor.instruction))
        {
            Some(Instruction::StackOp(spec)) => {
                matches!(spec.op, crate::toolbox::StackOpKind::CascadeBottom)
            }
            Some(Instruction::MutatePlayer(spec)) => {
                matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                        | crate::toolbox::PlayerMutation::ChooseRandomCardName { .. }
                        | crate::toolbox::PlayerMutation::KeywordAction(
                            crate::toolbox::PlayerKeywordAction::RollToVisitAttractions
                        )
                        | crate::toolbox::PlayerMutation::RandomEvent(
                            crate::toolbox::RandomEventOp::RollDie { .. }
                                | crate::toolbox::RandomEventOp::BreakDieRollTies { .. }
                                | crate::toolbox::RandomEventOp::RollDieAndStore { .. }
                                | crate::toolbox::RandomEventOp::RerollStoredResults { .. }
                                | crate::toolbox::RandomEventOp::FlipCoins { .. }
                                | crate::toolbox::RandomEventOp::PutRandomMissingCounter { .. }
                        )
                ) || matches!(
                    &spec.op,
                    crate::toolbox::PlayerMutation::ConjureCards(conjure) if conjure.random
                )
            }
            Some(Instruction::PromptChoice(spec)) => matches!(
                spec.domain,
                crate::toolbox::PromptDomain::Players { random: true, .. }
                    | crate::toolbox::PromptDomain::RandomOption { .. }
                    | crate::toolbox::PromptDomain::RandomNumber { .. }
            ),
            _ => false,
        }
    }
    // A random instruction can immediately trigger a replacement that also
    // needs random input. Hand that executor the exact post-draw tape.
    fn continue_after_random(
        mut self,
        entropy: EntropyTape,
        append: RulesJournal,
    ) -> Result<(RuleProgress, EntropyTape), crate::game::GameError> {
        self.set_cost_entropy(Some(entropy.clone()));
        let progress = self.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            append,
        )?;
        Ok((progress, entropy))
    }
    pub(crate) fn finish_random_resolution(
        mut self,
        tape: &EntropyTape,
    ) -> Result<(RuleProgress, EntropyTape), crate::game::GameError> {
        if !self.random_resolution_pending() {
            return Err(EffectError::WrongResolutionFrame.into());
        }
        let Some(PendingWork::OptionalEffect(mut work)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame.into());
        };
        if let Some(piles) = work.cursor.revealed_piles.as_mut()
            && let Some(remainder) = piles.pending_random_bottom.take()
        {
            let (order, entropy) = tape.shuffled(remainder)?;
            piles.bottom_order = Some(order);
            self.pending_work = Some(PendingWork::Resolution(work.cursor));
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if work
            .cursor
            .results
            .discover_state
            .as_ref()
            .is_some_and(|d| d.awaiting_random_bottom)
        {
            let remaining: Vec<ObjectId> = work
                .cursor
                .results
                .discover_state
                .as_ref()
                .map(|d| {
                    d.exiled
                        .iter()
                        .copied()
                        .filter(|id| {
                            self.window
                                .cards()
                                .get(*id)
                                .is_some_and(|o| o.zone() == ObjectZone::Exile)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let (order, entropy) = tape.shuffled(remaining)?;
            if let Some(d) = work.cursor.results.discover_state.as_mut() {
                d.awaiting_random_bottom = false;
                d.bottom_order = Some(order);
            }
            self.pending_work = Some(PendingWork::Resolution(work.cursor));
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if let Some(Instruction::MutatePlayer(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && let crate::toolbox::PlayerMutation::RandomEvent(
                crate::toolbox::RandomEventOp::RerollStoredResults { ref target },
            ) = spec.op
        {
            let cursor = work.cursor;
            let entry = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?
                .clone();
            self.pending_work = Some(PendingWork::Resolution(cursor.clone()));
            let targets =
                self.eval_object_query_at(entry.controller(), Some(&entry), target, Some(&cursor))?;
            let indices: Vec<u8> = match cursor.pending_prompt_reply.as_ref() {
                Some(crate::toolbox::PromptChoiceReply::Options(chosen)) => chosen.clone(),
                _ => Vec::new(),
            };
            let mut entropy = tape.clone();
            if let Some(reroll_idx) = cursor.results.die_roll_reroll_index {
                let stored_sides = targets
                    .first()
                    .and_then(|&obj_id| {
                        let stored = self.characteristics.stored_die_results(obj_id);
                        indices
                            .get(reroll_idx)
                            .and_then(|&s_idx| stored.get(usize::from(s_idx)))
                            .map(|&(s, _)| s.max(1))
                    })
                    .unwrap_or(6u16);
                let (rolled, next_tape) = entropy.uniform_index(usize::from(stored_sides))?;
                let raw_value = u16::try_from(rolled + 1).unwrap_or(stored_sides);
                let delta = self.die_roll_result_delta(work.chooser);
                let value = Self::apply_die_roll_delta(raw_value, delta);
                if let Some(cur) = self.resolution_cursor_mut() {
                    if let Some(slot) = cur.results.last_die_rolls.get_mut(reroll_idx) {
                        *slot = value;
                    }
                    cur.results.die_roll_reroll_index = None;
                    cur.results.die_roll_ready = true;
                    cur.results
                        .die_roll_mod_done
                        .retain(|&(_, done_idx)| done_idx != reroll_idx);
                    cur.results
                        .die_roll_reroll_done
                        .retain(|&(_, _, done_idx)| done_idx != reroll_idx);
                }
                return self.continue_after_random(next_tape, RulesJournal::default());
            }
            let delta = self.die_roll_result_delta(work.chooser);
            let mut rolls = Vec::with_capacity(indices.len());
            if let Some(&obj_id) = targets.first() {
                let stored = self.characteristics.stored_die_results(obj_id).to_vec();
                for idx in indices {
                    let sides = stored
                        .get(usize::from(idx))
                        .map_or(6u16, |&(s, _)| s.max(1));
                    let (rolled, next) = entropy.uniform_index(usize::from(sides))?;
                    entropy = next;
                    let raw = u16::try_from(rolled + 1).unwrap_or(sides);
                    rolls.push(Self::apply_die_roll_delta(raw, delta));
                }
            }
            let append = RulesJournal::default();
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.last_die_rolls = rolls;
                cur.results.die_roll_ready = true;
                cur.results.die_roll_ignore_chosen = 0;
                cur.results.die_roll_reroll_index = None;
                cur.results.die_roll_sum_extra = 0;
                cur.results.die_roll_mod_done.clear();
                cur.results.die_roll_reroll_done.clear();
            }
            return self.continue_after_random(entropy, append);
        }
        if let Some(Instruction::MutatePlayer(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && let Some((sides, count)) = match spec.op {
                crate::toolbox::PlayerMutation::RandomEvent(
                    crate::toolbox::RandomEventOp::RollDie { sides, count, .. }
                    | crate::toolbox::RandomEventOp::RollDieAndStore { sides, count, .. },
                ) => Some((sides, count)),
                crate::toolbox::PlayerMutation::RandomEvent(
                    crate::toolbox::RandomEventOp::BreakDieRollTies { sides, .. },
                ) => Some((sides, crate::program::ValueExpr::literal(1))),
                crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::RollToVisitAttractions,
                ) => Some((
                    std::num::NonZeroU16::new(6).expect("6 is non-zero"),
                    crate::program::ValueExpr::literal(1),
                )),
                _ => None,
            }
        {
            let player = work.chooser;
            let cursor = work.cursor;
            let controller = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?
                .controller();
            self.pending_work = Some(PendingWork::Resolution(cursor.clone()));
            let side_count = usize::from(sides.get());
            if let Some(reroll_idx) = cursor.results.die_roll_reroll_index {
                let (idx, next_tape) = tape.clone().uniform_index(side_count)?;
                let raw_value = u16::try_from(idx + 1).unwrap_or(sides.get());
                let delta = self.die_roll_result_delta(player);
                let value = Self::apply_die_roll_delta(raw_value, delta);
                if let Some(cur) = self.resolution_cursor_mut() {
                    if let Some(slot) = cur.results.last_die_rolls.get_mut(reroll_idx) {
                        *slot = value;
                    }
                    cur.results.die_roll_reroll_index = None;
                    cur.results.die_roll_ready = true;
                    cur.results
                        .die_roll_mod_done
                        .retain(|&(_, done_idx)| done_idx != reroll_idx);
                    cur.results
                        .die_roll_reroll_done
                        .retain(|&(_, _, done_idx)| done_idx != reroll_idx);
                }
                return self.continue_after_random(next_tape, RulesJournal::default());
            }
            let raw_n = self.resolve_value_expr(controller, &count)?;
            let plan = self.die_roll_plan(player, sides, &raw_n)?;
            let (rolls, entropy) = plan.roll(tape)?;
            let extra_ignore_chosen = plan.ignore_chosen;
            let extra_sum_dice = plan.sum_extra;
            let append = RulesJournal::default();
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.last_die_rolls = rolls;
                cur.results.die_roll_ready = true;
                cur.results.die_roll_ignore_chosen = extra_ignore_chosen;
                cur.results.die_roll_reroll_index = None;
                cur.results.die_roll_sum_extra = extra_sum_dice;
                cur.results.die_roll_mod_done.clear();
                cur.results.die_roll_reroll_done.clear();
            }
            return self.continue_after_random(entropy, append);
        }
        if let Some(Instruction::MutatePlayer(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && let crate::toolbox::PlayerMutation::RandomEvent(
                crate::toolbox::RandomEventOp::PutRandomMissingCounter { subject, kinds },
            ) = spec.op
        {
            let cursor = work.cursor;
            let entry = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?
                .clone();
            self.pending_work = Some(PendingWork::Resolution(cursor.clone()));
            let objects = self.eval_object_query_at(
                entry.controller(),
                Some(&entry),
                &subject,
                Some(&cursor),
            )?;
            let mut entropy = tape.clone();
            let chosen_kind = if let Some(&obj) = objects.first() {
                let eligible: Vec<CounterKind> = kinds
                    .iter()
                    .copied()
                    .filter(|&k| !self.counters_of_kind(obj, k).is_positive())
                    .collect();
                if eligible.is_empty() {
                    None
                } else {
                    let (idx, next) = entropy.uniform_index(eligible.len())?;
                    entropy = next;
                    Some(eligible[idx])
                }
            } else {
                None
            };
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.random_counter_kind = chosen_kind;
                cur.results.random_counter_ready = true;
            }
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if let Some(Instruction::MutatePlayer(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            && let crate::toolbox::PlayerMutation::ChooseRandomCardName {
                nonland_only,
                bind_to,
            } = spec.op
        {
            // A player's deck is private and cannot define a random name pool.
            let names = self
                .card_name_vocabulary
                .as_ref()
                .ok_or(EffectError::InconsistentProgram)?
                .prompt_names(nonland_only);
            if names.is_empty() {
                return Err(EffectError::InconsistentProgram.into());
            }
            let (index, entropy) = tape.uniform_index(names.len())?;
            work.cursor.env.bind(
                bind_to,
                crate::toolbox::ExecValue::CardName(names[index].as_str().to_owned()),
            );
            self.pending_work = Some(PendingWork::Resolution(work.cursor));
            self.advance_instruction()?;
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if let Some(Instruction::MutatePlayer(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && let crate::toolbox::PlayerMutation::ConjureCards(conjure) = spec.op
            && conjure.random
        {
            let cursor = work.cursor.clone();
            let entry = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?
                .clone();
            self.pending_work = Some(PendingWork::Resolution(cursor.clone()));
            let seats = self.eval_player_selector_at(
                entry.controller(),
                Some(&entry),
                &spec.players,
                Some(&cursor),
            )?;
            let raw_count = self.resolve_value_expr(entry.controller(), &conjure.count)?;
            let total_draws =
                if raw_count.is_positive() && !seats.is_empty() && !conjure.card_names.is_empty() {
                    raw_count
                        .to_usize()
                        .and_then(|n| n.checked_mul(seats.len()))
                        .ok_or(crate::shuffle::EntropyError::Capacity)?
                } else {
                    0
                };
            check_random_batch(RandomBatchKind::Conjure, total_draws)?;
            let (indices, entropy) = tape.uniform_indices(conjure.card_names.len(), total_draws)?;
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.random_conjure_indices = indices;
                cur.results.random_conjure_ready = true;
            }
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if let Some(Instruction::MutatePlayer(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && let crate::toolbox::PlayerMutation::RandomEvent(
                crate::toolbox::RandomEventOp::FlipCoins { mode, .. },
            ) = spec.op
        {
            let player = work.chooser;
            let cursor = work.cursor;
            let controller = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?
                .controller();
            self.pending_work = Some(PendingWork::Resolution(cursor.clone()));
            let evaluated = self.evaluated_characteristics()?;
            let (thumb_count, mut force_win) =
                self.count_coin_flip_replacements(&evaluated, player);
            let mut entropy = tape.clone();
            let mut flips = cursor.results.pending_flips.unwrap_or_default();
            use crate::program::CoinFlipMode;
            match mode {
                CoinFlipMode::UntilLose => {
                    loop {
                        check_random_batch(RandomBatchKind::Roll, flips.kept.len() + 1)?;
                        let outcome = if force_win {
                            Some(true)
                        } else {
                            entropy.coin_group(thumb_count)?
                        };
                        flips.push(outcome);
                        let events = self
                            .characteristics
                            .coin_flips_this_turn
                            .entry(player)
                            .or_default();
                        *events = events.saturating_add(1);
                        if outcome != Some(true) {
                            break;
                        }
                        if force_win {
                            force_win = self.count_coin_flip_replacements(&evaluated, player).1;
                            // A persistent mandatory win cannot reach a losing flip.
                            if force_win {
                                return Err(EffectError::ReplacementWorkExceeded.into());
                            }
                        }
                    }
                }
                CoinFlipMode::Single | CoinFlipMode::AccumulateSingle | CoinFlipMode::Count(_) => {
                    let count = if let CoinFlipMode::Count(expr) = &mode {
                        let n = self.resolve_value_expr(controller, expr)?;
                        if n.is_positive() {
                            n.to_usize().ok_or(crate::shuffle::EntropyError::Capacity)?
                        } else {
                            0
                        }
                    } else {
                        1
                    };
                    check_random_batch(RandomBatchKind::Roll, count)?;
                    for _ in 0..count {
                        flips.push(if force_win {
                            Some(true)
                        } else {
                            entropy.coin_group(thumb_count)?
                        });
                    }
                    if count > 0 {
                        let events = self
                            .characteristics
                            .coin_flips_this_turn
                            .entry(player)
                            .or_default();
                        *events = events.saturating_add(1);
                    }
                }
            }
            self.resolution_cursor_mut()
                .ok_or(EffectError::WrongResolutionFrame)?
                .results
                .pending_flips = Some(flips);
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if let Some(Instruction::PromptChoice(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && let crate::toolbox::PromptDomain::Players {
                selector,
                random: true,
                ..
            } = &spec.domain
        {
            let cursor = work.cursor;
            let entry = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?;
            let seats = self.eval_player_selector_at(
                entry.controller(),
                Some(entry),
                selector,
                Some(&cursor),
            )?;
            self.pending_work = Some(PendingWork::Resolution(cursor));
            let (chosen_seat, entropy) = if seats.is_empty() {
                (None, tape.clone())
            } else {
                let (idx, entropy) = tape.uniform_index(seats.len())?;
                (seats.get(idx).copied(), entropy)
            };
            if let Some(cur) = self.resolution_cursor_mut() {
                if let Some(seat) = chosen_seat {
                    cur.chosen_opponent = Some(seat);
                }
                cur.results.random_player_ready = true;
            }
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if let Some(Instruction::PromptChoice(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && let crate::toolbox::PromptDomain::RandomNumber { values } = &spec.domain
        {
            let cursor = work.cursor;
            self.pending_work = Some(PendingWork::Resolution(cursor));
            let (chosen_num, entropy) = if values.is_empty() {
                (None, tape.clone())
            } else {
                let (idx, entropy) = tape.uniform_index(values.len())?;
                (values.get(idx).copied(), entropy)
            };
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.chosen_number = chosen_num.map(|v| RulesInteger::from(i64::from(v)));
                cur.results.random_option_ready = true;
            }
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if let Some(Instruction::PromptChoice(spec)) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && let crate::toolbox::PromptDomain::RandomOption { labels } = &spec.domain
        {
            let cursor = work.cursor;
            self.pending_work = Some(PendingWork::Resolution(cursor));
            let (chosen_idx, entropy) = if labels.is_empty() {
                (None, tape.clone())
            } else {
                let (idx, entropy) = tape.uniform_index(labels.len())?;
                (u8::try_from(idx).ok(), entropy)
            };
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.chosen_option_index = chosen_idx;
                cur.results.random_option_ready = true;
            }
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        if let Some(instruction) = self
            .payloads
            .get(&work.cursor.entry)
            .and_then(StackPayload::instructions)
            .and_then(|ops| ops.get(work.cursor.instruction))
            .cloned()
            && matches!(
                &instruction,
                Instruction::MutatePlayer(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                    )
            )
        {
            self.pending_work = Some(PendingWork::Resolution(work.cursor));
            let candidates = self.random_move_candidates(&instruction)?;
            let (index, entropy) = tape.uniform_index(candidates.len())?;
            self.resolution_cursor_mut()
                .ok_or(EffectError::WrongResolutionFrame)?
                .random_selection = Some(candidates[index]);
            return self.continue_after_random(entropy, RulesJournal::default());
        }
        let ids = self.cascade_remaining(work.cursor.entry)?;
        let (order, entropy) = tape.shuffled(ids)?;
        let cursor = work.cursor;
        self.pending_work = Some(PendingWork::Resolution(cursor.clone()));
        let mut append = RulesJournal::default();
        self.return_cascade_cards(&cursor, &order, &mut append)?;
        self.continue_after_random(entropy, append)
    }
}

fn below_cascade_limit(value: &RulesInteger, limit: &RulesInteger) -> bool {
    value < limit
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_exiled_front_face_and_chosen_spell_must_each_be_below_the_original_value() {
        // The current engine admits only a single represented face. The second check also
        // rules out a more expensive result when a future alternate-face cast is offered.
        let lower = 2.into();
        let limit = 4.into();
        let higher = 7.into();
        assert!(below_cascade_limit(&lower, &limit));
        assert!(!below_cascade_limit(&higher, &limit));
        assert!(!below_cascade_limit(&limit, &limit));
    }
}

#[test]
fn random_batches_reject_unrepresentable_work_without_spending_entropy() {
    use crate::shuffle::EntropyError;
    let mut tape = EntropyTape::new(vec![3]);
    tape.bind_reserve(77, [9; 32]).unwrap();
    let roll = |count| {
        DieRollPlan {
            sides: std::num::NonZeroU16::new(6).unwrap(),
            count,
            ignore_highest: 0,
            ignore_lowest: 0,
            ignore_chosen: 0,
            sum_extra: 0,
            delta: 0,
        }
        .roll(&tape)
    };
    assert!(check_random_batch(RandomBatchKind::Roll, 8192).is_ok());
    assert_eq!(
        check_random_batch(RandomBatchKind::Roll, 8193),
        Err(EntropyError::Capacity)
    );
    assert!(check_random_batch(RandomBatchKind::Conjure, 1024).is_ok());
    assert_eq!(
        check_random_batch(RandomBatchKind::Conjure, 1025),
        Err(EntropyError::Capacity)
    );
    assert_eq!(roll(usize::MAX), Err(EntropyError::Capacity));
    assert_eq!(roll(1_000_000), Err(EntropyError::Capacity));
    assert_eq!(tape.position(), 0);
    let (rolls, after) = roll(257).unwrap();
    assert_eq!(rolls.len(), 257);
    assert_eq!(rolls[0], 4);
    assert_eq!(after.position(), 257);
}
