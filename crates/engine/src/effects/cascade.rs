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
impl EffectWindow {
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )?,
                entropy,
            ));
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )?,
                entropy,
            ));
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
                return Ok((
                    self.progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        RulesJournal::default(),
                    )?,
                    next_tape,
                ));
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    append,
                )?,
                entropy,
            ));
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
                return Ok((
                    self.progress_rules(
                        DamageJournal::default(),
                        vec![],
                        vec![],
                        DrawJournal::default(),
                        RulesJournal::default(),
                    )?,
                    next_tape,
                ));
            }
            let raw_n = self.resolve_value_expr(controller, &count)?;
            let n = if raw_n.is_positive() {
                raw_n.to_usize().unwrap_or(1).min(64)
            } else {
                0
            };
            let (extra_ignore_lowest, extra_ignore_highest, extra_ignore_chosen, extra_sum_dice) =
                if n > 0 {
                    let current = self.evaluated_characteristics()?;
                    let (il, ih, ic) = self.count_roll_dice_replacements(&current, player, false);
                    let es =
                        self.consume_roll_multiple_dice_take_total(&current, player, sides.get());
                    (il, ih, ic, es)
                } else {
                    (0, 0, 0, 0)
                };
            let base_kept = n.saturating_add(extra_sum_dice);
            let total_rolls = base_kept
                .saturating_add(extra_ignore_lowest)
                .saturating_add(extra_ignore_highest)
                .saturating_add(extra_ignore_chosen)
                .min(64);
            let delta = self.die_roll_result_delta(player);
            let mut entropy = tape.clone();
            let mut rolls = Vec::with_capacity(total_rolls);
            for _ in 0..total_rolls {
                let (idx, next) = entropy.uniform_index(side_count)?;
                entropy = next;
                let raw = u16::try_from(idx + 1).unwrap_or(sides.get());
                rolls.push(Self::apply_die_roll_delta(raw, delta));
            }
            // CR 706.6: Each active "roll that many dice plus one and ignore the lowest/highest roll"
            // replacement drops one roll before results are used or triggers fire.
            for _ in 0..extra_ignore_lowest {
                if rolls.len() <= base_kept {
                    break;
                }
                if let Some((min_idx, _)) = rolls.iter().enumerate().min_by_key(|&(_, &v)| v) {
                    rolls.remove(min_idx);
                }
            }
            for _ in 0..extra_ignore_highest {
                if rolls.len() <= base_kept {
                    break;
                }
                if let Some((max_idx, _)) = rolls.iter().enumerate().max_by_key(|&(_, &v)| v) {
                    rolls.remove(max_idx);
                }
            }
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    append,
                )?,
                entropy,
            ));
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )?,
                entropy,
            ));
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
            let count = if raw_count.is_positive() {
                raw_count.to_usize().unwrap_or(0)
            } else {
                0
            };
            let total_draws = seats.len().saturating_mul(count);
            let mut entropy = tape.clone();
            let mut indices = Vec::with_capacity(total_draws);
            if !conjure.card_names.is_empty() {
                for _ in 0..total_draws {
                    let (idx, next) = entropy.uniform_index(conjure.card_names.len())?;
                    entropy = next;
                    indices.push(idx);
                }
            }
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.random_conjure_indices = indices;
                cur.results.random_conjure_ready = true;
            }
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )?,
                entropy,
            ));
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
            let mut wins: usize = 0;
            let mut losses: usize = 0;
            let mut last_won_override: Option<bool> = None;
            let mut last_flip_outcome: Option<bool> = None;
            let mut occs = Vec::new();
            let flip_one = |entropy: &mut EntropyTape,
                            forced: bool|
             -> Result<bool, crate::shuffle::EntropyError> {
                if forced {
                    return Ok(true);
                }
                let coins = 1usize << thumb_count.min(4);
                let mut any_won = false;
                for _ in 0..coins {
                    let (won, next) = entropy.flip_coin()?;
                    *entropy = next;
                    if won {
                        any_won = true;
                    }
                }
                Ok(any_won)
            };
            match mode {
                crate::program::CoinFlipMode::Single => {
                    let won = flip_one(&mut entropy, force_win)?;
                    if won {
                        wins = 1;
                    } else {
                        losses = 1;
                    }
                    last_flip_outcome = Some(won);
                    occs.push(RulesOccurrence::CoinFlipped { player, won });
                }
                crate::program::CoinFlipMode::Count(ref expr) => {
                    let raw_n = self.resolve_value_expr(controller, expr)?;
                    let n = if raw_n.is_positive() {
                        raw_n.to_usize().unwrap_or(1).min(256)
                    } else {
                        0
                    };
                    for _ in 0..n {
                        let won = flip_one(&mut entropy, force_win)?;
                        if won {
                            wins += 1;
                        } else {
                            losses += 1;
                        }
                        last_flip_outcome = Some(won);
                        occs.push(RulesOccurrence::CoinFlipped { player, won });
                    }
                }
                crate::program::CoinFlipMode::UntilLose => {
                    for idx in 0..256 {
                        if idx > 0 {
                            force_win = self.count_coin_flip_replacements(&evaluated, player).1;
                        }
                        let won = flip_one(&mut entropy, force_win)?;
                        *self
                            .characteristics
                            .coin_flips_this_turn
                            .entry(player)
                            .or_insert(0) += 1;
                        last_flip_outcome = Some(won);
                        occs.push(RulesOccurrence::CoinFlipped { player, won });
                        if won {
                            wins += 1;
                        } else {
                            losses += 1;
                            break;
                        }
                    }
                }
                crate::program::CoinFlipMode::AccumulateSingle => {
                    let won = flip_one(&mut entropy, force_win)?;
                    let prev_wins = self
                        .resolution_cursor()
                        .and_then(|c| c.results.last_coin_flips_won.as_ref())
                        .and_then(|v| v.to_usize())
                        .unwrap_or(0);
                    let prev_losses = self
                        .resolution_cursor()
                        .and_then(|c| c.results.last_coin_flips_lost.as_ref())
                        .and_then(|v| v.to_usize())
                        .unwrap_or(0);
                    wins = if won { prev_wins + 1 } else { prev_wins };
                    losses = if won { prev_losses } else { prev_losses + 1 };
                    last_won_override = Some(won);
                    last_flip_outcome = Some(won);
                    occs.push(RulesOccurrence::CoinFlipped { player, won });
                }
            }
            if !occs.is_empty() && !matches!(mode, crate::program::CoinFlipMode::UntilLose) {
                *self
                    .characteristics
                    .coin_flips_this_turn
                    .entry(player)
                    .or_insert(0) += 1;
            }
            if !occs.is_empty() {
                occs.push(RulesOccurrence::KeywordActionPerformed {
                    player,
                    action: crate::program::PlayerTriggerAction::FlippedOneOrMoreCoins,
                });
            }
            let cause = EventCause::Instruction {
                entry: cursor.entry,
                instruction: cursor.instruction,
            };
            let before = self.rules_snapshot(None)?;
            let mut append = RulesJournal::default();
            if !occs.is_empty() {
                self.emit_from(cause, &before, None, &mut append, |_, _, _| Ok(occs))?;
            }
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.last_coin_flips_won = Some(RulesInteger::from_usize(wins));
                cur.results.last_coin_flips_lost = Some(RulesInteger::from_usize(losses));
                cur.results.last_coin_flip_won = Some(last_won_override.unwrap_or(wins > 0));
                if let Some(outcome) = last_flip_outcome {
                    cur.results.last_coin_flip_by_player.insert(player, outcome);
                }
                cur.results.coin_flip_ready = true;
            }
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    append,
                )?,
                entropy,
            ));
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )?,
                entropy,
            ));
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )?,
                entropy,
            ));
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )?,
                entropy,
            ));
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
            return Ok((
                self.progress_rules(
                    DamageJournal::default(),
                    vec![],
                    vec![],
                    DrawJournal::default(),
                    RulesJournal::default(),
                )?,
                entropy,
            ));
        }
        let ids = self.cascade_remaining(work.cursor.entry)?;
        let (order, entropy) = tape.shuffled(ids)?;
        let cursor = work.cursor;
        self.pending_work = Some(PendingWork::Resolution(cursor.clone()));
        let mut append = RulesJournal::default();
        self.return_cascade_cards(&cursor, &order, &mut append)?;
        Ok((
            self.progress_rules(
                DamageJournal::default(),
                vec![],
                vec![],
                DrawJournal::default(),
                append,
            )?,
            entropy,
        ))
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
