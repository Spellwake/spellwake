//! Iterative resolution and combat-origin damage driver, split into stack-isolated phases.
use super::*;

pub(super) struct RuleStepContext<'a> {
    pub(super) journal: &'a mut DamageJournal,
    pub(super) draws: &'a mut DrawJournal,
    pub(super) append: &'a mut RulesJournal,
}

// Pending(EffectDecision) holds decision frames while Next(Instruction) shrinks during Toolbox convergence.
#[allow(clippy::large_enum_variant)]
pub(super) enum StepOutcome {
    Continue,
    ProgressLookTop,
    Pending(EffectDecision),
    Complete(RuleCompletion),
    Next(Instruction),
}

impl EffectWindow {
    /// One iterative driver serves resolution and combat-origin damage. Returning
    /// from one damage instruction never recursively completes the whole program.
    #[inline(never)]
    pub(super) fn progress_rules(
        mut self,
        mut journal: DamageJournal,
        declarations: Vec<CombatDeclarationRecord>,
        assignments: Vec<CombatAssignmentRecord>,
        mut draws: DrawJournal,
        mut append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        loop {
            self.settle_departed_payer(&mut append)?;
            self.prune_stale_attached_choices();
            self.record_way_behind_players();
            if let Some(frame) = self.pending_scheme_choice_decision()? {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::EntryChoice(frame),
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            if let Some(frame) = self.pending_attached_choice_decision()? {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::EntryChoice(frame),
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            if let Some(frame) = self
                .pending_mana_conversion_decision()
                .or_else(|| self.pending_turn_replacement_decision())
                .or_else(|| self.pending_life_replacement_decision())
                .or_else(|| self.pending_token_replacement_decision())
                .or_else(|| self.pending_entering_attacker_decision())
            {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame,
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            if self.random_resolution_pending() {
                let frame = self
                    .pending_resolution_decision()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame,
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            if let Some(frame) = self.pending_mana_color().cloned() {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::ManaColor(frame),
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            if matches!(self.pending_work, Some(PendingWork::ManaSacrifice(_)))
                && self.linked_return_work.is_some()
            {
                self.finish_linked_return_if_ready(&mut append)?;
                if let Some(frame) = self.linked_return_decision()? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                if self.linked_return_work.is_some() {
                    return Err(EffectError::InconsistentProgram);
                }
            }
            if matches!(self.pending_work, Some(PendingWork::ManaSacrifice(_)))
                && self.linked_return_work.is_none()
            {
                match self.advance_sacrifice_mana(&mut append)? {
                    ManaActivationResult::Pending { frame } => {
                        return Ok(RuleProgress::new(
                            self,
                            RuleResult::Pending {
                                checks: CheckJournal::default(),
                                frame: EffectDecision::ManaColor(frame),
                                journal,
                                declarations,
                                assignments,
                                draws,
                            },
                            append,
                        ));
                    }
                    ManaActivationResult::PendingRule { frame } => {
                        return Ok(RuleProgress::new(
                            self,
                            RuleResult::Pending {
                                checks: CheckJournal::default(),
                                frame,
                                journal,
                                declarations,
                                assignments,
                                draws,
                            },
                            append,
                        ));
                    }
                    ManaActivationResult::Complete { .. } => {
                        return self.finish_mana_continuation(
                            journal,
                            declarations,
                            assignments,
                            draws,
                            append,
                        );
                    }
                }
            }
            if let Some(frame) = self.linked_return_decision()? {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame,
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            if matches!(self.pending_work, Some(PendingWork::GraveyardShuffle(_))) {
                if let Some(frame) = self.progress_graveyard_shuffle()? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                continue;
            }
            if matches!(self.pending_work, Some(PendingWork::GraveyardExile(_))) {
                if let Some(frame) = self.progress_graveyard_exile(&mut append)? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                continue;
            }
            if matches!(self.pending_work, Some(PendingWork::SearchEntry(_))) {
                if let Some(frame) = self.progress_search_entry(&mut append)? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                continue;
            }
            if matches!(self.pending_work, Some(PendingWork::BattlefieldEntry(_))) {
                if let Some(frame) = self.progress_battlefield_entry(&mut append)? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                continue;
            }
            if matches!(self.pending_work, Some(PendingWork::LibraryTop(_))) {
                if let Some(frame) = self.progress_library_top(&mut append)? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                continue;
            }
            if matches!(self.pending_work, Some(PendingWork::ResolutionSelection(_))) {
                if let Some(frame) = self.progress_resolution_selection(&mut append)? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                continue;
            }
            if matches!(self.pending_work, Some(PendingWork::TokenEntry(_))) {
                if let Some(frame) = self.progress_token_entries(&mut append)? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                continue;
            }
            if matches!(self.pending_work, Some(PendingWork::AsEntersBody(_))) {
                let Some(PendingWork::AsEntersBody(work)) = self.pending_work.take() else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                return self.progress_as_enters_body_work(*work, append);
            }
            if matches!(self.pending_work, Some(PendingWork::ResolutionExit(_))) {
                let Some(PendingWork::ResolutionExit(work)) = self.pending_work.take() else {
                    return Err(EffectError::WrongResolutionFrame);
                };
                if let Some(frame) = self.finish_or_suspend_resolution_exit(*work, &mut append)? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Complete {
                        checks: CheckJournal::default(),
                        completion: RuleCompletion::Resolution,
                        journal,
                        declarations,
                        assignments,
                        permanent_entry: None,
                        draws,
                    },
                    append,
                ));
            }
            if matches!(self.pending_work, Some(PendingWork::Damage(_))) {
                match self.progress_damage(&mut journal, &mut append)? {
                    DamageProgressStep::Pending(frame) => {
                        return Ok(RuleProgress::new(
                            self,
                            RuleResult::Pending {
                                checks: CheckJournal::default(),
                                frame: frame.into_frame(),
                                journal,
                                declarations,
                                assignments,
                                draws,
                            },
                            append,
                        ));
                    }
                    DamageProgressStep::NextBatch => continue,
                    DamageProgressStep::ResolutionContinued => {
                        #[cfg(test)]
                        characteristic_observations::damage_instruction_completed(&self);
                        continue;
                    }
                    DamageProgressStep::ManaComplete => {
                        return self.finish_mana_continuation(
                            journal,
                            declarations,
                            assignments,
                            draws,
                            append,
                        );
                    }
                    DamageProgressStep::ManaChoice(frame) => {
                        return Ok(RuleProgress::new(
                            self,
                            RuleResult::Pending {
                                checks: CheckJournal::default(),
                                frame: EffectDecision::ManaColor(frame),
                                journal,
                                declarations,
                                assignments,
                                draws,
                            },
                            append,
                        ));
                    }
                    DamageProgressStep::CombatComplete { completion } => {
                        return Ok(RuleProgress::new(
                            self,
                            RuleResult::Complete {
                                checks: CheckJournal::default(),
                                completion: RuleCompletion::TurnWork(completion),
                                journal,
                                declarations,
                                assignments,
                                permanent_entry: None,
                                draws,
                            },
                            append,
                        ));
                    }
                }
            }
            let entry = self
                .window
                .resolving()
                .ok_or(EffectError::WrongPhase)?
                .clone();
            let cursor = self
                .resolution_cursor()
                .ok_or(EffectError::WrongResolutionFrame)?;
            if cursor.entry != entry.id() {
                return Err(EffectError::WrongResolutionFrame);
            }
            let index = cursor.instruction;
            let program = self
                .payloads
                .get(&entry.id())
                .and_then(StackPayload::instructions)
                .ok_or(EffectError::InconsistentProgram)?;
            let instruction_count = program.len();
            if index == instruction_count {
                if let Some(frame) = self.begin_rebound_buyback_choice(&entry)? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                let shuffle_transformed_card = match (self.payloads.get(&entry.id()), entry.kind())
                {
                    (Some(StackPayload::Instructions(payload)), StackKind::CardSpell(obj_id))
                        if payload.shuffle_transformed_on_resolve =>
                    {
                        self.window
                            .cards()
                            .get(*obj_id)
                            .and_then(|o| o.card_id().map(|cid| (o.owner(), cid)))
                    }
                    _ => None,
                };
                if let Some(frame) = self.begin_or_complete_resolution_exit(
                    &entry,
                    crate::occurrence::EntryCompletion::Resolved,
                    shuffle_transformed_card,
                    &mut append,
                )? {
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame,
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Complete {
                        checks: CheckJournal::default(),
                        completion: RuleCompletion::Resolution,
                        journal,
                        declarations,
                        assignments,
                        permanent_entry: None,
                        draws,
                    },
                    append,
                ));
            }
            let instruction = program
                .get(index)
                .ok_or(EffectError::InconsistentProgram)?
                .clone();
            let next_instruction = program.get(index + 1).cloned();
            if let Some(frame) = cursor.pending_active_player_choice.clone() {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::PromptChoice(frame),
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            if cursor.chosen_active_player.is_none()
                && cursor.pending_active_player_choice.is_none()
                && self.table_variant.uses_shared_team_turns()
                && (Self::instruction_references_active_player(&instruction)
                    || (matches!(instruction, Instruction::OptionalSequence { .. })
                        && next_instruction
                            .as_ref()
                            .is_some_and(Self::instruction_references_active_player)))
                && self.window.participants().contains(&entry.controller())
            {
                // CR 805.9: If an effect refers to the "active player", the controller of that
                // effect chooses one of the players on the active team as the active player.
                let eligible = self.active_team_seats();
                if eligible.len() >= 2 {
                    let frame = crate::toolbox::PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: entry.controller(),
                        category: crate::toolbox::ChoiceCategory::Generic,
                        domain: crate::toolbox::ResolvedPromptDomain::Players {
                            candidates: eligible,
                            min: 1,
                            max: 1,
                        },
                    };
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.pending_active_player_choice = Some(frame.clone());
                    }
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame: EffectDecision::PromptChoice(frame),
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
            }
            if let Some(frame) = cursor.pending_defending_player_choice.clone() {
                return Ok(RuleProgress::new(
                    self,
                    RuleResult::Pending {
                        checks: CheckJournal::default(),
                        frame: EffectDecision::PromptChoice(frame),
                        journal,
                        declarations,
                        assignments,
                        draws,
                    },
                    append,
                ));
            }
            if cursor.chosen_defending_player.is_none()
                && cursor.pending_defending_player_choice.is_none()
                && (Self::instruction_references_defending_player(&instruction)
                    || (matches!(instruction, Instruction::OptionalSequence { .. })
                        && next_instruction
                            .as_ref()
                            .is_some_and(Self::instruction_references_defending_player)))
                && self.window.participants().contains(&entry.controller())
            {
                let eligible = self.eligible_defending_players_for_entry(&entry);
                if eligible.len() >= 2 {
                    let frame = crate::toolbox::PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: entry.controller(),
                        category: crate::toolbox::ChoiceCategory::Generic,
                        domain: crate::toolbox::ResolvedPromptDomain::Players {
                            candidates: eligible,
                            min: 1,
                            max: 1,
                        },
                    };
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.pending_defending_player_choice = Some(frame.clone());
                    }
                    return Ok(RuleProgress::new(
                        self,
                        RuleResult::Pending {
                            checks: CheckJournal::default(),
                            frame: EffectDecision::PromptChoice(frame),
                            journal,
                            declarations,
                            assignments,
                            draws,
                        },
                        append,
                    ));
                }
            }
            if index > 0
                && self
                    .resolution_cursor()
                    .is_some_and(|cursor| cursor.pending_prompt_reply.is_none())
                && let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry.id())
                && !payload.slot_clauses.is_empty()
                && let Some(mode) = self.instruction_mode(entry.id(), index)
                && mode.start == index
                && (!mode.multi_target_clauses.is_empty() || !mode.multi_target_slots.is_empty())
            {
                let current = self.evaluated_characteristics()?;
                let assessment = self.window.target_assessment();
                let mut refreshed = self
                    .resolution_cursor()
                    .map(|cursor| cursor.env.clone())
                    .unwrap_or_default();
                self.bind_multi_target_mode_env(
                    &entry,
                    payload,
                    mode,
                    assessment,
                    &current,
                    &mut refreshed,
                );
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.env = refreshed;
                }
            }
            if self.mode_target_illegal(entry.id(), index) && instruction.uses_mode_target() {
                self.advance_instruction()?;
                continue;
            }
            if entry.targets().targets().is_empty()
                && self
                    .payloads
                    .get(&entry.id())
                    .and_then(StackPayload::body)
                    .is_some_and(ExecutableBody::is_up_to_one_target)
                && instruction.uses_mode_target()
                && !matches!(instruction, Instruction::BranchCondition { .. })
            {
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = false;
                }
                self.advance_instruction()?;
                continue;
            }
            let mut ctx = RuleStepContext {
                journal: &mut journal,
                draws: &mut draws,
                append: &mut append,
            };
            macro_rules! run_phase {
                ($step:expr) => {
                    match $step? {
                        StepOutcome::Continue => continue,
                        StepOutcome::ProgressLookTop => {
                            return self.progress_look_top(
                                journal,
                                declarations,
                                assignments,
                                draws,
                                append,
                            );
                        }
                        StepOutcome::Pending(frame) => {
                            return Ok(RuleProgress::new(
                                self,
                                RuleResult::Pending {
                                    checks: CheckJournal::default(),
                                    frame,
                                    journal,
                                    declarations,
                                    assignments,
                                    draws,
                                },
                                append,
                            ));
                        }
                        StepOutcome::Complete(completion) => {
                            return Ok(RuleProgress::new(
                                self,
                                RuleResult::Complete {
                                    checks: CheckJournal::default(),
                                    completion,
                                    journal,
                                    declarations,
                                    assignments,
                                    permanent_entry: None,
                                    draws,
                                },
                                append,
                            ));
                        }
                        StepOutcome::Next(next) => next,
                    }
                };
            }
            let instruction = run_phase!(self.progress_phase_1(
                &mut ctx,
                &entry,
                index,
                instruction_count,
                next_instruction.as_ref(),
                instruction,
            ));
            let instruction =
                run_phase!(self.progress_phase_2(&mut ctx, &entry, index, instruction));
            let instruction =
                run_phase!(self.progress_phase_3(&mut ctx, &entry, index, instruction));
            let instruction =
                run_phase!(self.progress_phase_4(&mut ctx, &entry, index, instruction));
            let instruction =
                run_phase!(self.progress_phase_5(&mut ctx, &entry, index, instruction));
            let instruction =
                run_phase!(self.progress_phase_6(&mut ctx, &entry, index, instruction));
            let _ = run_phase!(self.progress_phase_final(&mut ctx, entry, index, instruction,));
        }
    }

    #[inline(never)]
    // Context-passing phase helper extracted from progress_rules to isolate stack frames.
    #[allow(clippy::too_many_arguments)]
    fn progress_phase_1(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        instruction_count: usize,
        next_instruction: Option<&Instruction>,
        mut instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        if index == 0
            && instruction_count == 2
            && matches!(next_instruction, Some(Instruction::ZoneOp(_)))
            && let Instruction::PromptChoice(spec) = &mut instruction
            && let Some((cost, _, _)) = spec.as_mana_payment_mut()
            && let Some(keyword) = self
                .execution_bindings(entry.id())
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| t.upkeep_keyword)
        {
            let Some(price) = self.upkeep_price(keyword, cost, entry, index, ctx.append)? else {
                self.set_instruction(index + 2)?;
                return Ok(StepOutcome::Continue);
            };
            *cost = price;
        }
        if let Some((object, controller, reason)) =
            self.keyword_entry_candidate(&instruction, entry)?
        {
            if !self.settled_entry_destinations.contains_key(&object) {
                self.begin_battlefield_entry_replacement(object, controller, reason)?;
                return Ok(StepOutcome::Continue);
            }
            let destination = self.settled_entry_destinations[&object];
            if destination != crate::program::PublicZoneDestination::Battlefield {
                self.settled_entry_destinations.remove(&object);
                let physical = destination
                    .physical(Some(controller))
                    .ok_or(EffectError::InconsistentProgram)?;
                let current = self
                    .window
                    .cards()
                    .get(object)
                    .ok_or(EffectError::UnknownObject)?;
                let remains = matches!(
                    (current.zone(), physical),
                    (ObjectZone::Hand(_), ObjectDestination::Hand)
                        | (ObjectZone::Graveyard(_), ObjectDestination::Graveyard)
                );
                if !remains {
                    let before = self.rules_snapshot(None)?;
                    let (window, exit) = self.window.resolution_move_with_exit(
                        self.window.revision(),
                        object,
                        physical,
                    )?;
                    self.window = window;
                    self.emit_from(
                        crate::occurrence::EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |old, current, controllers| {
                            Ok(vec![exit_occurrence_at(
                                old,
                                current,
                                exit,
                                reason,
                                controllers,
                            )?])
                        },
                    )?;
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::Unearth
                        | crate::toolbox::ObjectMutation::Ninjutsu
                        | crate::toolbox::ObjectMutation::ResolveCounterKeyword(
                            crate::program::CounterKeyword::Persist
                                | crate::program::CounterKeyword::Undying
                        )
                )
        ) && let Some(frame) = self.entry_choice_frame()?
        {
            return Ok(StepOutcome::Pending(EffectDecision::EntryChoice(frame)));
        }
        #[cfg(test)]
        characteristic_observations::instruction(
            self,
            "Before",
            entry.id(),
            index,
            Some(&instruction),
        );
        if matches!(instruction, Instruction::OptionalSequence { .. })
            && matches!(
                next_instruction,
                Some(Instruction::MutateObject(spec))
                    if matches!(
                        spec.op,
                        crate::toolbox::ObjectMutation::ResolveTransfer(
                            crate::program::TransferKeyword::Graft(_)
                        )
                    )
            )
            && self.graft_pair(entry.id()).is_none()
        {
            self.set_instruction(index + 2)?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::RequireCondition(
                        crate::program::InterveningCondition::CastFromGraveyard
                    )
                )
        ) {
            if entry.cast_from_graveyard {
                self.advance_instruction()?;
            } else {
                self.set_instruction(instruction_count)?;
            }
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::StackOp(spec)
                if matches!(spec.op, crate::toolbox::StackOpKind::CopyCapturedAbility)
        ) {
            let source = self.delayed_ability_source(entry.id())?;
            if source.entry.cannot_be_copied {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            if !source.entry.targets().targets().is_empty() {
                let frame = EffectDecision::CopyTargets(self.copy_resolution_frame()?);
                return Ok(StepOutcome::Pending(frame));
            }
            self.finish_delayed_ability_copy(entry, &source, vec![], ctx.append)?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::StackOp(spec)
                if matches!(spec.op, crate::toolbox::StackOpKind::CopyOnCast(_))
        ) {
            let Instruction::StackOp(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::StackOpKind::CopyOnCast(kind) = spec.op else {
                unreachable!();
            };
            if let Some(frame) = self.progress_cast_copies(entry, kind, index, ctx.append)? {
                return Ok(StepOutcome::Pending(frame));
            }
            return Ok(StepOutcome::Continue);
        }
        if self.begin_look_top(&instruction, ctx.append)? {
            if let Some(frame) = self.look_top_frame() {
                return Ok(StepOutcome::Pending(frame));
            }
            if matches!(self.pending_work, Some(PendingWork::LookTop(_))) {
                return Ok(StepOutcome::ProgressLookTop);
            }
            return Ok(StepOutcome::Continue);
        }
        if self.begin_library_top(&instruction)? {
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::MutateObject(ref spec) = instruction
            && let crate::toolbox::ObjectMutation::KeywordZoneAction(
                crate::toolbox::KeywordZoneOp::ScheduleArtifactReturn(object),
            ) = spec.op
        {
            let StackKind::Emblem { emblem } = entry.kind() else {
                return Err(EffectError::InconsistentProgram);
            };
            self.triggers
                .delay_emblem_return(*emblem, entry.controller(), object);
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::RequireCondition(
                        crate::program::InterveningCondition::ReturnSourceOnBattlefield
                    )
                )
        ) {
            let StackKind::TriggeredAbility { source } = entry.kind() else {
                return Err(EffectError::InconsistentProgram);
            };
            if self
                .window
                .cards()
                .get(source.id())
                .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
            {
                self.advance_instruction()?;
            } else {
                self.set_instruction(instruction_count)?;
            }
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::ZoneOp(ref spec) = instruction
            && let crate::toolbox::ZoneDest::Delayed(
                crate::toolbox::DelayedZoneAction::ReturnGraveyardCard(object),
            ) = spec.destination
        {
            if let Some(player) = self.delayed_graveyard_return_player(object) {
                self.begin_graveyard_returns(
                    entry,
                    index,
                    player,
                    vec![object],
                    false,
                    ctx.append,
                )?;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::ZoneOp(ref spec) = instruction
            && let crate::toolbox::ZoneDest::Delayed(
                crate::toolbox::DelayedZoneAction::ReturnExiledTargetCohort {
                    next_end_step,
                    owner_controls,
                },
            ) = spec.destination
        {
            let Some(PendingWork::Resolution(cursor)) = &mut self.pending_work else {
                return Err(EffectError::WrongResolutionFrame);
            };
            let objects = std::mem::take(&mut cursor.impulse.flickered);
            if next_end_step {
                self.delay_spell_return_with_counters(entry, objects, owner_controls)?;
            } else {
                let origin = LinkedReturnOrigin::ChosenExile {
                    controller: (!owner_controls).then(|| entry.controller()),
                    tapped: false,
                    entry: entry.id(),
                    instruction: index,
                };
                self.begin_linked_cohort_return(origin, objects, ctx.append)?;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::ReturnExileWithCounters { .. }
                    )
                )
        ) {
            let Instruction::ZoneOp(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ZoneDest::Delayed(
                crate::toolbox::DelayedZoneAction::ReturnExileWithCounters {
                    objects,
                    owner_controls,
                },
            ) = spec.destination
            else {
                unreachable!();
            };
            self.begin_linked_cohort_return(
                LinkedReturnOrigin::ExileWithCounters {
                    controller: (!owner_controls).then(|| entry.controller()),
                    entry: entry.id(),
                    instruction: index,
                },
                objects,
                ctx.append,
            )?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::ReturnExile(_)
                    )
                )
        ) {
            let Instruction::ZoneOp(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ZoneDest::Delayed(crate::toolbox::DelayedZoneAction::ReturnExile(
                objects,
            )) = spec.destination
            else {
                unreachable!();
            };
            self.begin_linked_cohort_return(LinkedReturnOrigin::Exile, objects, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        Ok(StepOutcome::Next(instruction))
    }

    #[inline(never)]
    fn progress_phase_2(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        if matches!(
            &instruction,
            Instruction::StackOp(spec)
                if matches!(spec.op, crate::toolbox::StackOpKind::ChooseFoundSpell)
        ) {
            if let Some(frame) = self.found_spell_selection()? {
                return Ok(StepOutcome::Pending(EffectDecision::ResolutionSelect(
                    frame,
                )));
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::PutHandPermanentsOntoBattlefield { .. }
                    )
                )
        ) {
            if let Some(frame) = self.hand_entry_selection()? {
                return Ok(StepOutcome::Pending(EffectDecision::ResolutionSelect(
                    frame,
                )));
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::ExileHauntingTarget
                    )
                )
        ) {
            let binding = self
                .execution_bindings(entry.id())
                .and_then(|bindings| bindings.trigger.as_ref())
                .ok_or(EffectError::InconsistentProgram)?;
            let [member] = binding.causes.members() else {
                return Err(EffectError::InconsistentProgram);
            };
            let crate::occurrence::TriggerRelated::ZoneChange { after, .. } = &member.related
            else {
                return Err(EffectError::InconsistentProgram);
            };
            let gy_obj_id = after.object.id();
            let card_id = self.window.cards().get(gy_obj_id).and_then(|c| c.card_id());
            if let Ok(bound) = self.instruction_target(entry)
                && let TargetRef::Object(target_id) = bound.choice().target
                && self
                    .window
                    .cards()
                    .get(gy_obj_id)
                    .is_some_and(|card| matches!(card.zone(), ObjectZone::Graveyard(_)))
                && self
                    .window
                    .cards()
                    .get(target_id)
                    .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
            {
                self.move_objects_to_subject_destination_ids(
                    entry,
                    index,
                    entry.controller(),
                    &[gy_obj_id],
                    crate::program::SubjectDestination::Exile {
                        delayed_return: None,
                    },
                    ctx.append,
                )?;
                if let Some(cid) = card_id
                    && let Some(exiled) = self.window.cards().iter().find(|card| {
                        card.zone() == ObjectZone::Exile && card.card_id() == Some(cid)
                    })
                {
                    self.characteristics
                        .haunting_target
                        .insert(exiled.id(), target_id);
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::AuraSwap
                    )
                )
        ) {
            let pending_reply = self
                .resolution_cursor_mut()
                .and_then(|c| c.pending_prompt_reply.take());
            let controller = entry.controller();
            let Some(source_id) = (match entry.kind() {
                StackKind::ActivatedAbility { source, .. }
                | StackKind::TriggeredAbility { source } => Some(source.id()),
                _ => None,
            }) else {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            };
            let host_id = self
                .window
                .cards()
                .get(source_id)
                .filter(|card| card.zone() == ObjectZone::Battlefield)
                .and_then(|_| self.attached_to(source_id))
                .and_then(|target| match target {
                    TargetRef::Object(id)
                        if self
                            .window
                            .cards()
                            .get(id)
                            .is_some_and(|card| card.zone() == ObjectZone::Battlefield) =>
                    {
                        Some(id)
                    }
                    _ => None,
                });
            let Some(host_id) = host_id else {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            };
            let evaluated = self.evaluated_characteristics()?;
            let candidates: Vec<ObjectId> = self
                .window
                .cards()
                .iter()
                .filter(|card| card.zone() == ObjectZone::Hand(controller))
                .filter_map(|card| {
                    let view = evaluated.get(card.id())?;
                    let is_aura = matches!(
                        view.attachment_kind
                            .clone()
                            .or_else(|| self.attachment_kind(card.id())),
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    );
                    if is_aura
                        && self.aura_can_enchant_object(view, host_id, controller, &evaluated)
                    {
                        Some(card.id())
                    } else {
                        None
                    }
                })
                .collect();
            if let Some(crate::toolbox::PromptChoiceReply::Objects(chosen)) = pending_reply {
                if chosen.len() > 1 {
                    return Err(EffectError::SelectionOutsideDomain);
                }
                if let Some(&hand_aura_id) = chosen.first() {
                    if !candidates.contains(&hand_aura_id) {
                        return Err(EffectError::SelectionOutsideDomain);
                    }
                    let hand_aura_card_id = self
                        .window
                        .cards()
                        .get(hand_aura_id)
                        .and_then(|c| c.card_id());
                    self.move_objects_to_subject_destination_ids(
                        entry,
                        index,
                        controller,
                        &[source_id],
                        crate::program::SubjectDestination::Hand,
                        ctx.append,
                    )?;
                    self.move_objects_to_subject_destination_ids(
                        entry,
                        index,
                        controller,
                        &[hand_aura_id],
                        crate::program::SubjectDestination::Battlefield {
                            tapped: false,
                            attacking: false,
                            transformed: false,
                            under_owner_control: false,
                            with_counter: None,
                            attach_to_self: false,
                        },
                        ctx.append,
                    )?;
                    let new_aura_id = hand_aura_card_id.and_then(|cid| {
                        self.window
                            .cards()
                            .iter()
                            .find(|card| {
                                card.zone() == ObjectZone::Battlefield
                                    && card.card_id() == Some(cid)
                            })
                            .map(GameObject::id)
                    });
                    if let Some(new_aura_id) = new_aura_id {
                        let _ = self.attach_if_legal(
                            entry.id(),
                            new_aura_id,
                            TargetRef::Object(host_id),
                        );
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            if candidates.is_empty() {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            let frame = crate::toolbox::PromptChoiceFrame {
                revision: self.revision,
                entry: entry.id(),
                instruction: index,
                chooser: controller,
                category: crate::toolbox::ChoiceCategory::Generic,
                domain: crate::toolbox::ResolvedPromptDomain::Objects {
                    candidates,
                    min: 0,
                    max: 1,
                    hidden: true,
                },
            };
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.pending_prompt_frame = Some(frame.clone());
            }
            return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::KeywordZoneAction(
                        crate::toolbox::KeywordZoneOp::ReturnEarthbentCard
                    )
                )
        ) {
            let binding = self
                .execution_bindings(entry.id())
                .and_then(|bindings| bindings.trigger.as_ref())
                .ok_or(EffectError::InconsistentProgram)?;
            let [member] = binding.causes.members() else {
                return Err(EffectError::InconsistentProgram);
            };
            let crate::occurrence::TriggerRelated::ZoneChange { after, .. } = &member.related
            else {
                return Err(EffectError::InconsistentProgram);
            };
            let card_id = after.object.id();
            if self.window.cards().get(card_id).is_some_and(|card| {
                matches!(card.zone(), ObjectZone::Graveyard(_) | ObjectZone::Exile)
            }) {
                self.move_objects_to_subject_destination_ids(
                    entry,
                    index,
                    entry.controller(),
                    &[card_id],
                    crate::program::SubjectDestination::Battlefield {
                        tapped: true,
                        attacking: false,
                        transformed: false,
                        under_owner_control: true,
                        with_counter: None,
                        attach_to_self: false,
                    },
                    ctx.append,
                )?;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::ZoneOp(spec)
                if matches!(
                    spec.destination,
                    crate::toolbox::ZoneDest::Delayed(
                        crate::toolbox::DelayedZoneAction::ReturnChosenXGraveyardCreatures
                    )
                )
        ) {
            if self.linked_return_work.is_some() {
                return Err(EffectError::InconsistentProgram);
            }
            let player = entry.controller();
            let objects = self
                .legal_permanent_targets()?
                .into_iter()
                .collect::<Vec<_>>();
            if !objects.is_empty() {
                self.linked_return_work = Some(LinkedReturnWork {
                    origin: LinkedReturnOrigin::Graveyard {
                        player: Some(player),
                        controller: None,
                        subtype_counters: None,
                        entry_additions: crate::program::EntryAdditions::default(),
                        entry: entry.id(),
                        instruction: index,
                        tapped: false,
                        forest: false,
                        corpse: false,
                    },
                    wake_entry: Some(entry.id()),
                    objects,
                    orders: BTreeMap::new(),
                    graveyard_orders: BTreeMap::new(),
                    choices: BTreeMap::new(),
                    auras: BTreeMap::new(),
                    replacements: None,
                });
                self.finish_linked_return_if_ready(ctx.append)?;
            } else {
                self.delay_spell_sacrifice(entry.id(), player, vec![])?;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::SacrificeRandomUntilLand
                )
        ) && self
            .resolution_cursor()
            .is_some_and(|cursor| cursor.random_selection.is_none())
        {
            let objects = self.random_move_candidates(&instruction)?;
            match objects.as_slice() {
                [] => self.advance_instruction()?,
                [only] => {
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .random_selection = Some(*only);
                }
                _ => {
                    let cursor = self
                        .resolution_cursor()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .clone();
                    self.pending_work =
                        Some(PendingWork::OptionalEffect(Box::new(OptionalEffectWork {
                            cursor,
                            chooser: entry.controller(),
                            options: BTreeSet::new(),
                            rebound_or_buyback: false,
                            cast: None,
                        })));
                }
            }
            return Ok(StepOutcome::Continue);
        }

        if matches!(&instruction, Instruction::DrawCards(_))
            && let Some(cycled_lki) = self.payloads.get(&entry.id()).and_then(|p| match p {
                StackPayload::Instructions(ins)
                    if ins.is_cycling_ability && !ins.cycling_draw_replaced =>
                {
                    ins.source_lki.clone()
                }
                _ => None,
            })
        {
            let evaluated = self.evaluated_characteristics()?;
            let excluded = BTreeSet::new();
            let mut matched_body: Option<Vec<Instruction>> = None;
            let draw_player = entry.controller();
            for perm in evaluated.objects.values() {
                if perm.zone != ObjectZone::Battlefield {
                    continue;
                }
                let Some(perm_ctrl) = perm.controller else {
                    continue;
                };
                for ab in perm.active_battlefield_rules() {
                    if let crate::characteristics::StaticContinuousAbility::EventReplacement {
                        event:
                            crate::characteristics::ReplaceableEvent::CyclingDraw { player, filter },
                        condition,
                        action:
                            crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                                body,
                                ..
                            },
                        ..
                    } = ab
                    {
                        if !self.affected_players_matches(
                            player,
                            perm_ctrl,
                            Some(perm.object),
                            draw_player,
                        ) {
                            continue;
                        }
                        if let Some(cond) = condition
                            && !self.eval_static_source_condition_at(
                                &evaluated,
                                cond.as_ref(),
                                Some(perm.object),
                                perm_ctrl,
                                None,
                            )
                        {
                            continue;
                        }
                        if self.matches_object_filter(
                            *filter,
                            &cycled_lki,
                            perm_ctrl,
                            Some(perm.object),
                            &excluded,
                            &evaluated,
                        ) {
                            matched_body = Some(body.instructions.clone());
                            break;
                        }
                    }
                }
                if matched_body.is_some() {
                    break;
                }
            }
            if let Some(replacement_ins) = matched_body
                && let Some(StackPayload::Instructions(ins)) = self.payloads.get_mut(&entry.id())
            {
                ins.snapshot_body_before_splice();
                ins.cycling_draw_replaced = true;
                ins.body.instructions.splice(index..=index, replacement_ins);
                return Ok(StepOutcome::Continue);
            }
        }

        if let Instruction::DrawCards(spec) = &instruction
            && let crate::program::ValueExpr::PlayerStat(
                crate::program::PlayerStatExpr::CardsShortOfHandSize(required),
            ) = &spec.amount
            && self
                .window
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Hand(entry.controller()))
                .count()
                >= usize::from(*required)
        {
            self.complete_at_cut(
                entry,
                crate::occurrence::EntryCompletion::InterveningIfFalse,
                None,
                ctx.append,
            )?;
            self.payloads.remove(&entry.id());
            self.pending_work = None;
            return Ok(StepOutcome::Complete(RuleCompletion::Resolution));
        }
        let instruction = match self.progress_toolbox_instruction(ctx, entry, index, instruction)? {
            StepOutcome::Next(rest) => rest,
            other => return Ok(other),
        };
        let instruction = match self.progress_pass_c_instruction(ctx, entry, index, instruction)? {
            StepOutcome::Next(rest) => rest,
            other => return Ok(other),
        };
        if matches!(
            &instruction,
            Instruction::MutatePlayer(spec)
                if matches!(spec.op, crate::toolbox::PlayerMutation::OfferAnyPlayer { .. })
        ) {
            let Instruction::MutatePlayer(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::PlayerSelector::Group(players) = spec.players else {
                return Err(EffectError::InconsistentProgram);
            };
            let crate::toolbox::PlayerMutation::OfferAnyPlayer {
                cost_body,
                paid_body,
                declined_body,
            } = spec.op
            else {
                unreachable!();
            };
            let initialized = self
                .resolution_cursor()
                .ok_or(EffectError::WrongResolutionFrame)?
                .results
                .option_players_initialized;
            if !initialized {
                let cursor_snap = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .clone();
                let seats =
                    self.selection_players(players, entry.controller(), Some(&cursor_snap))?;
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.pending_option_players = seats.into();
                    cur.results.option_players_initialized = true;
                    cur.results.last_action_succeeded = false;
                }
            }
            let next_actor = self
                .resolution_cursor()
                .ok_or(EffectError::WrongResolutionFrame)?
                .results
                .pending_option_players
                .front()
                .copied();
            let Some(actor) = next_actor else {
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.option_players_initialized = false;
                    cur.results.loop_player = None;
                }
                if let Some(declined) = declined_body
                    && !declined.instructions.is_empty()
                {
                    self.splice_replacing_current_op(entry.id(), index, &declined.instructions)?;
                } else {
                    self.advance_instruction()?;
                }
                return Ok(StepOutcome::Continue);
            };
            let chosen = self
                .resolution_cursor_mut()
                .and_then(|c| c.chosen_option_index.take());
            let Some(idx) = chosen else {
                let frame = EffectDecision::OptionIndex(OptionIndexFrame {
                    option_objects: Vec::new(),
                    revision: self.revision,
                    origin: OptionOrigin::Resolution {
                        entry: entry.id(),
                        instruction: index,
                    },
                    chooser: actor,
                    count: 2,
                    labels: vec!["Accept".to_owned(), "Decline".to_owned()],
                });
                return Ok(StepOutcome::Pending(frame));
            };
            if idx == 0 {
                let mut combined = cost_body.instructions;
                if !paid_body.instructions.is_empty() {
                    let combined_end = combined.len() + 1 + paid_body.instructions.len();
                    combined.push(Instruction::BranchCondition {
                        condition: Box::new(crate::toolbox::ConditionExpr::Resolution(Box::new(
                            crate::program::ResolutionCondition {
                                left: ValueExpr::event(
                                    crate::program::EventValueKind::LastActionSucceeded,
                                ),
                                comparison: crate::program::Comparison::GreaterOrEqual,
                                right: ValueExpr::literal(1),
                            },
                        ))),
                        destination: combined_end,
                    });
                    let shift = isize::try_from(combined.len())
                        .map_err(|_| EffectError::InconsistentProgram)?;
                    for mut op in paid_body.instructions {
                        op.shift_jumps(shift, 0);
                        combined.push(op);
                    }
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.pending_option_players.clear();
                    cur.results.loop_player = Some(actor);
                    cur.chosen_opponent = Some(actor);
                }
                if combined.is_empty() {
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.option_players_initialized = false;
                        cur.results.loop_player = None;
                    }
                    self.advance_instruction()?;
                } else {
                    if let Some(StackPayload::Instructions(payload)) =
                        self.payloads.get_mut(&entry.id())
                    {
                        payload.snapshot_body_before_splice();
                        if let Some(Instruction::MutatePlayer(spec)) =
                            payload.body.instructions.get_mut(index)
                            && let crate::toolbox::PlayerMutation::OfferAnyPlayer {
                                declined_body,
                                ..
                            } = &mut spec.op
                        {
                            *declined_body = None;
                        }
                    }
                    self.splice_before_current_op(entry.id(), index, &combined)?;
                }
                return Ok(StepOutcome::Continue);
            }
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.pending_option_players.pop_front();
            }
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateCopy(_)
                    )
                )
        ) {
            let Instruction::MutateObject(mut spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ObjectMutation::TokenAttach(
                crate::toolbox::TokenAttachOp::CreateCopy(copy),
            ) = &spec.op
            else {
                unreachable!();
            };
            let named_donor = copy.mod_ext.named_donor;
            let mut donors = if named_donor.is_some() {
                Vec::new()
            } else {
                self.eval_object_query_at(
                    entry.controller(),
                    Some(entry),
                    &spec.source,
                    self.resolution_cursor(),
                )?
            };
            if named_donor.is_none()
                && donors.is_empty()
                && let Some(source) = spec.source.to_move_subject()
                && let Some(id) = self
                    .resolve_pass_c_move_subject(entry, source)?
                    .or_else(|| {
                        matches!(source, crate::program::MoveSubjectRef::AbilitySource)
                            .then(|| match entry.kind() {
                                StackKind::ActivatedAbility { source, .. } => Some(source.id()),
                                _ => None,
                            })
                            .flatten()
                    })
            {
                donors.push(id);
            }
            if donors.len() > 1 {
                let mut ops = Vec::with_capacity(donors.len());
                for (donor_idx, donor_id) in donors.into_iter().enumerate() {
                    let mut single = (*spec).clone();
                    single.source = crate::toolbox::ObjectQuery::Fixed(vec![donor_id]);
                    if donor_idx > 0
                        && let crate::toolbox::ObjectMutation::TokenAttach(
                            crate::toolbox::TokenAttachOp::CreateCopy(ref mut copy),
                        ) = single.op
                    {
                        copy.mod_ext.append_created_tokens = true;
                    }
                    ops.push(Instruction::MutateObject(Box::new(single)));
                }
                self.splice_replacing_current_op(entry.id(), index, &ops)?;
                return Ok(StepOutcome::Continue);
            }
            let donor_id = donors.into_iter().next();
            let donor_program = match named_donor {
                Some(slot) => self
                    .resolution_cursor()
                    .and_then(|cursor| cursor.env.card_name(slot))
                    .and_then(|name| self.lookup_named_program(name))
                    .map(|program| (program, false)),
                None => donor_id.and_then(|id| self.token_copy_donor(id)),
            };
            if let crate::toolbox::ObjectMutation::TokenAttach(
                crate::toolbox::TokenAttachOp::CreateCopy(ref mut copy),
            ) = spec.op
                && let Some(attach_query) = copy.attach_to.take()
            {
                // CR 303.4g: If an effect creates an Aura token attached to a specified object
                // and the Aura token's Layer 1 copiable enchant restriction cannot legally
                // enchant that object (e.g. Arna Kennerüd copying Animate Dead onto a
                // battlefield creature), the Aura token isn't created at all.
                let aura_blocked = if let Some((program, _)) = &donor_program
                    && let Some(crate::attachment::AttachmentKind::Aura(enchant)) =
                        program.permanent().and_then(|p| p.attachment.as_ref())
                    && !(copy.replace_types
                        && !copy.extra_types.is_empty()
                        && !copy.extra_types.contains(&CardType::Enchantment))
                {
                    let hosts = self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        &attach_query,
                        self.resolution_cursor(),
                    )?;
                    let evaluated = self.evaluated_characteristics()?;
                    !hosts.iter().any(|&host| {
                        self.enchant_permits(
                            **enchant,
                            TargetRef::Object(host),
                            entry.controller(),
                            &evaluated,
                        )
                    })
                } else {
                    false
                };
                if aura_blocked {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let attach_spec = crate::toolbox::MutateObjectSpec::all(
                    crate::toolbox::ObjectQuery::CreatedTokens,
                    crate::toolbox::ObjectMutation::Attach(crate::toolbox::AttachOp::ToObject {
                        host: attach_query,
                        ability: None,
                    }),
                );
                self.splice_replacing_current_op(
                    entry.id(),
                    index,
                    &[
                        Instruction::MutateObject(spec),
                        Instruction::MutateObject(Box::new(attach_spec)),
                    ],
                )?;
                return Ok(StepOutcome::Continue);
            }
            let crate::toolbox::ObjectMutation::TokenAttach(
                crate::toolbox::TokenAttachOp::CreateCopy(copy),
            ) = spec.op
            else {
                unreachable!();
            };
            let crate::toolbox::TokenCopySpec {
                count,
                recipients,
                enters_tapped,
                haste,
                nonlegendary,
                extra_types,
                extra_subtypes,
                extra_keywords,
                override_pt,
                extra_colors,
                override_colors,
                strip_mana_cost,
                extra_activated,
                extra_triggered,
                extra_static,
                extra_mana,
                extra_counters,
                keep_name,
                replace_subtypes,
                replace_types,
                extra_supertypes,
                override_name,
                mod_ext,
                ..
            } = *copy;
            let resolved_count = self
                .resolve_value_expr(entry.controller(), &count)?
                .max(0.into())
                .to_usize()
                .unwrap_or(0);
            if resolved_count > 0
                && let Some((mut program, donor_enters_transformed)) = donor_program
                && program.permanent().is_some()
            {
                if nonlegendary {
                    program
                        .supertypes
                        .remove(&crate::program::Supertype::Legendary);
                }
                program.supertypes.extend(extra_supertypes.iter().copied());
                if haste {
                    program.printed_keywords.insert(KeywordAbility::Haste);
                }
                program
                    .printed_keywords
                    .extend(extra_keywords.iter().copied());
                for kw in &mod_ext.remove_keywords {
                    program.printed_keywords.remove(kw);
                }
                if !mod_ext.remove_triggered.is_empty() {
                    program
                        .triggered
                        .retain(|tr| !mod_ext.remove_triggered.contains(&tr.id));
                }
                if mod_ext
                    .remove_keyword_tags
                    .contains(&crate::program::KeywordTag::Soulbond)
                {
                    program.triggered.retain(|t| {
                        !matches!(
                            &*t.condition.event,
                            crate::program::TriggerEvent::Keyword(
                                crate::program::TriggerKeywordEvent::Soulbond { .. }
                            )
                        )
                    });
                }
                if replace_types && !extra_types.is_empty() {
                    program.card_types = extra_types.clone();
                    if !program.card_types.contains(&CardType::Creature)
                        && extra_subtypes.is_empty()
                    {
                        program.creature_subtypes.clear();
                    }
                    if !program.card_types.contains(&CardType::Artifact) {
                        program.artifact_subtypes.clear();
                    }
                    if !program.card_types.contains(&CardType::Enchantment) {
                        program.enchantment_subtypes.clear();
                    }
                    if !program.card_types.contains(&CardType::Land) {
                        program.land_subtypes.clear();
                    }
                    if !program.card_types.contains(&CardType::Planeswalker) {
                        program.planeswalker_subtypes.clear();
                        program.printed_loyalty = None;
                        program.loyalty_is_x = false;
                        program.loyalty_is_star = false;
                    }
                } else {
                    program.card_types.extend(extra_types.iter().copied());
                }
                if replace_subtypes {
                    if !extra_subtypes.is_empty()
                        || (mod_ext.extra_artifact_subtypes.is_empty()
                            && mod_ext.extra_enchantment_subtypes.is_empty())
                    {
                        program.creature_subtypes = extra_subtypes.clone();
                    }
                    if !mod_ext.extra_artifact_subtypes.is_empty() {
                        program.artifact_subtypes = mod_ext.extra_artifact_subtypes.clone();
                    }
                    if !mod_ext.extra_enchantment_subtypes.is_empty() {
                        program.enchantment_subtypes = mod_ext.extra_enchantment_subtypes.clone();
                    }
                } else {
                    program
                        .creature_subtypes
                        .extend(extra_subtypes.iter().copied());
                    program
                        .artifact_subtypes
                        .extend(mod_ext.extra_artifact_subtypes.iter().copied());
                    program
                        .enchantment_subtypes
                        .extend(mod_ext.extra_enchantment_subtypes.iter().copied());
                }
                if let Some(loyalty) = mod_ext.override_starting_loyalty {
                    program.printed_loyalty = Some(loyalty);
                    program.loyalty_is_x = false;
                    program.loyalty_is_star = false;
                }
                if let Some(name) = override_name
                    && let Ok(card_name) =
                        spellwake_contracts::names::EnglishCardName::new(name.into_string())
                {
                    program.names = spellwake_contracts::names::ObjectNames::single(card_name);
                }
                let effective_override_pt = override_pt.or_else(|| {
                    let transform = mod_ext.pt_transform?;
                    match transform {
                        crate::toolbox::CopyPtTransform::TotalOfBinding(binding_id) => {
                            let bound_ids = self
                                .eval_object_query_at(
                                    entry.controller(),
                                    Some(entry),
                                    &crate::toolbox::ObjectQuery::Bound(binding_id),
                                    self.resolution_cursor(),
                                )
                                .ok()?;
                            let snapshot = self.rules_snapshot(None).ok();
                            let mut total_power = RulesInteger::from(0);
                            let mut total_toughness = RulesInteger::from(0);
                            for id in bound_ids {
                                let pt = snapshot
                                    .as_ref()
                                    .and_then(|s| s.view().appearance(id))
                                    .and_then(|a| a.current_power_toughness)
                                    .or_else(|| {
                                        self.departed_reflexive_sources
                                            .get(&id)
                                            .and_then(|a| a.current_power_toughness.clone())
                                    });
                                if let Some(pt) = pt {
                                    total_power = total_power.plus(&pt.power);
                                    total_toughness = total_toughness.plus(&pt.toughness);
                                }
                            }
                            Some((total_power, total_toughness))
                        }
                        crate::toolbox::CopyPtTransform::HalfRoundUp
                        | crate::toolbox::CopyPtTransform::HalfRoundDown => {
                            let base_pt = donor_id
                                .and_then(|donor| {
                                    self.rules_snapshot(None)
                                        .ok()
                                        .and_then(|s| s.view().appearance(donor))
                                        .and_then(|a| a.current_power_toughness)
                                        .or_else(|| {
                                            self.departed_reflexive_sources
                                                .get(&donor)
                                                .and_then(|a| a.current_power_toughness.clone())
                                        })
                                })
                                .or_else(|| {
                                    program
                                        .permanent()
                                        .and_then(|p| p.printed_pt.as_ref())
                                        .and_then(|pt| match (&pt.power, &pt.toughness) {
                                            (
                                                crate::characteristics::PrintedStat::Number(p),
                                                crate::characteristics::PrintedStat::Number(t),
                                            ) => Some(crate::characteristics::PowerToughness {
                                                power: p.clone(),
                                                toughness: t.clone(),
                                            }),
                                            _ => None,
                                        })
                                })?;
                            let half = |v: &RulesInteger| -> RulesInteger {
                                match transform {
                                    crate::toolbox::CopyPtTransform::HalfRoundUp => {
                                        v.nonnegative_half_rounded_up()
                                    }
                                    crate::toolbox::CopyPtTransform::HalfRoundDown => {
                                        v.nonnegative_half_rounded_down()
                                    }
                                    crate::toolbox::CopyPtTransform::TotalOfBinding(_) => {
                                        unreachable!()
                                    }
                                }
                            };
                            Some((half(&base_pt.power), half(&base_pt.toughness)))
                        }
                    }
                });
                let back_override_pt = effective_override_pt.clone();
                if let Some((p, t)) = effective_override_pt
                    && let crate::program::ProgramKind::Permanent(perm) = &mut program.kind
                {
                    perm.printed_pt = Some(crate::characteristics::PrintedPowerToughness {
                        power: crate::characteristics::PrintedStat::Number(p),
                        toughness: crate::characteristics::PrintedStat::Number(t),
                    });
                    let is_pt_cda = |ab: &crate::characteristics::StaticContinuousAbility| {
                        matches!(
                            ab,
                            crate::characteristics::StaticContinuousAbility::CharacteristicDefining {
                                parts,
                                ..
                            } if parts.0.iter().any(|part| matches!(
                                part,
                                crate::characteristics::DefiningPart::PowerToughness { .. }
                            ))
                        )
                    };
                    if program.continuous.as_deref().is_some_and(is_pt_cda) {
                        program.continuous = None;
                    }
                    program
                        .additional_battlefield_abilities
                        .retain(|ab| !is_pt_cda(ab));
                }
                let back_override_colors = override_colors.clone();
                if let Some(colors) = override_colors {
                    program.color_indicator = if colors.is_empty() {
                        None
                    } else {
                        Some(colors.clone())
                    };
                    program.effect_defined_colors = Some(colors);
                } else if !extra_colors.is_empty() {
                    let mut merged = program.defined_colors();
                    merged.extend(extra_colors.iter().copied());
                    program.color_indicator = Some(merged.clone());
                    program.effect_defined_colors = Some(merged);
                }
                if strip_mana_cost {
                    if let crate::program::ProgramKind::Permanent(perm) = &mut program.kind {
                        perm.casting_cost = None;
                    }
                    program.x_mana_symbols = 0;
                    program.hybrid_symbols.clear();
                }
                // CR 707.8a / 707.9b: When creating a double-faced token copy, copy exceptions
                // also modify permanent back faces (e.g. The Scarab God copying Lone Rider).
                for back_slot in [
                    program.transform_back.as_deref_mut(),
                    program.nightbound_back.as_deref_mut(),
                    program.modal_back.as_deref_mut(),
                ]
                .into_iter()
                .flatten()
                {
                    if back_slot.permanent().is_none() {
                        continue;
                    }
                    if nonlegendary {
                        back_slot
                            .supertypes
                            .remove(&crate::program::Supertype::Legendary);
                    }
                    if replace_types && !extra_types.is_empty() {
                        back_slot.card_types = extra_types.clone();
                        if !back_slot
                            .card_types
                            .contains(&crate::program::CardType::Planeswalker)
                        {
                            back_slot.planeswalker_subtypes.clear();
                            back_slot.printed_loyalty = None;
                            back_slot.loyalty_is_x = false;
                            back_slot.loyalty_is_star = false;
                        }
                    } else {
                        back_slot.card_types.extend(extra_types.iter().copied());
                    }
                    let back_has_creature_subtypes = back_slot
                        .card_types
                        .contains(&crate::program::CardType::Creature)
                        || back_slot
                            .card_types
                            .contains(&crate::program::CardType::Kindred);
                    if back_has_creature_subtypes {
                        if replace_subtypes {
                            back_slot.creature_subtypes = extra_subtypes.clone();
                        } else {
                            back_slot
                                .creature_subtypes
                                .extend(extra_subtypes.iter().copied());
                        }
                    } else if replace_subtypes {
                        back_slot.creature_subtypes.clear();
                    }
                    back_slot
                        .printed_keywords
                        .extend(extra_keywords.iter().copied());
                    if back_slot
                        .card_types
                        .contains(&crate::program::CardType::Creature)
                        && let Some((ref p, ref t)) = back_override_pt
                        && let crate::program::ProgramKind::Permanent(perm) = &mut back_slot.kind
                    {
                        perm.printed_pt = Some(crate::characteristics::PrintedPowerToughness {
                            power: crate::characteristics::PrintedStat::Number(p.clone()),
                            toughness: crate::characteristics::PrintedStat::Number(t.clone()),
                        });
                    }
                    if let Some(ref colors) = back_override_colors {
                        back_slot.color_indicator = if colors.is_empty() {
                            None
                        } else {
                            Some(colors.clone())
                        };
                        back_slot.effect_defined_colors = Some(colors.clone());
                    } else if !extra_colors.is_empty() {
                        let mut merged = back_slot.defined_colors();
                        merged.extend(extra_colors.iter().copied());
                        back_slot.color_indicator = Some(merged.clone());
                        back_slot.effect_defined_colors = Some(merged);
                    }
                    if strip_mana_cost {
                        if let crate::program::ProgramKind::Permanent(perm) = &mut back_slot.kind {
                            perm.casting_cost = None;
                        }
                        back_slot.x_mana_symbols = 0;
                        back_slot.hybrid_symbols.clear();
                    }
                }
                if keep_name {
                    let source_obj = match entry.kind() {
                        StackKind::CardSpell(id) => Some(*id),
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        _ => None,
                    };
                    if let Some(src_names) = source_obj
                        .and_then(|src| self.copiable_program(src))
                        .map(|prog| prog.names.clone())
                    {
                        program.names = src_names;
                    }
                }
                for mut ability in extra_activated {
                    let next = program
                        .activated
                        .iter()
                        .try_fold(0_u64, |candidate, a| {
                            a.id.0.checked_add(1).map(|n| n.max(candidate))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    ability.id = crate::activated::ActivatedAbilityId(next);
                    program.activated.push(ability);
                }
                for mut mana_ability in extra_mana {
                    let next = program
                        .mana
                        .iter()
                        .try_fold(0_u64, |candidate, m| {
                            m.id.0.checked_add(1).map(|n| n.max(candidate))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    mana_ability.id = crate::mana::ManaAbilityId(next);
                    program.mana.push(mana_ability);
                }
                for mut trigger in extra_triggered {
                    let next = program
                        .triggered
                        .iter()
                        .try_fold(0_u64, |candidate, t| {
                            t.id.0.checked_add(1).map(|n| n.max(candidate))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    trigger.id = crate::program::TriggeredAbilityId(next);
                    program.triggered.push(trigger);
                }
                for extra_stat in extra_static {
                    let next = program
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&program.additional_battlefield_abilities)
                        .try_fold(0_u64, |candidate, ab| {
                            ab.id().0.checked_add(1).map(|n| n.max(candidate))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    program.additional_battlefield_abilities.push(
                        extra_stat.with_component_id(crate::characteristics::StaticAbilityId(next)),
                    );
                }
                for (kind, count) in extra_counters {
                    if count > 0 {
                        program
                            .entry_counter_abilities
                            .push(super::entry_copy::fixed_entry_counter(kind, count));
                    }
                }
                let controller = entry.controller();
                let mut groups = Vec::new();
                use crate::token::TokenRecipients;
                if recipients == TokenRecipients::DestroyedPermanentControllers {
                    let mut counts: BTreeMap<SeatId, usize> = BTreeMap::new();
                    if let Some(cursor) = self.resolution_cursor() {
                        for &seat in &cursor.results.last_moved_controllers {
                            *counts.entry(seat).or_insert(0) += 1;
                        }
                    }
                    for (creator, mult) in counts {
                        let total = resolved_count.saturating_mul(mult);
                        if total > 0 {
                            groups.push((creator, total, program.clone(), enters_tapped));
                        }
                    }
                } else {
                    let prior_controller = match recipients {
                        TokenRecipients::CombatDamageSourceController => {
                            self.combat_damage_source_controller()?
                        }
                        TokenRecipients::RememberedTargetController => Some(
                            self.resolution_cursor()
                                .and_then(|cursor| cursor.remembered_permanent.as_ref())
                                .ok_or(EffectError::InconsistentProgram)?
                                .0,
                        ),
                        TokenRecipients::ExiledTargetController => Some(
                            self.resolution_cursor()
                                .and_then(|cursor| cursor.exiled_target.as_ref())
                                .ok_or(EffectError::InconsistentProgram)?
                                .controller,
                        ),
                        TokenRecipients::Player(role) => Some(self.resolving_player(role)?),
                        TokenRecipients::Controller
                        | TokenRecipients::EachPlayer
                        | TokenRecipients::EachOpponent
                        | TokenRecipients::DestroyedPermanentControllers => None,
                    };
                    for creator in
                        self.window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|seat| match recipients {
                                TokenRecipients::CombatDamageSourceController
                                | TokenRecipients::RememberedTargetController
                                | TokenRecipients::ExiledTargetController
                                | TokenRecipients::Player(_) => Some(*seat) == prior_controller,
                                TokenRecipients::Controller => *seat == controller,
                                TokenRecipients::EachPlayer => true,
                                TokenRecipients::EachOpponent => self
                                    .characteristics
                                    .is_opponent_of(self.window.participants(), controller, *seat),
                                TokenRecipients::DestroyedPermanentControllers => false,
                            })
                    {
                        groups.push((creator, resolved_count, program.clone(), enters_tapped));
                    }
                }
                if !groups.is_empty() {
                    if donor_enters_transformed && let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.next_token_copy_enters_transformed = true;
                    }
                    self.begin_materialized_token_entries(groups, None, false)?;
                    return Ok(StepOutcome::Continue);
                }
            }
            if !mod_ext.append_created_tokens
                && let Some(cursor) = self.resolution_cursor_mut()
            {
                cursor.last_created_tokens.clear();
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutatePlayer(spec)
                if matches!(spec.op, crate::toolbox::PlayerMutation::BindResolutionX(_))
        ) {
            let Instruction::MutatePlayer(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::PlayerMutation::BindResolutionX(expr) = spec.op else {
                unreachable!();
            };
            let value = self
                .resolve_value_expr(entry.controller(), &expr)?
                .max(0.into());
            self.window.set_resolving_chosen_x(value)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateAuraAttached { .. }
                    )
                )
        ) {
            let Instruction::MutateObject(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ObjectMutation::TokenAttach(
                crate::toolbox::TokenAttachOp::CreateAuraAttached {
                    definition,
                    up_to_one,
                },
            ) = spec.op
            else {
                unreachable!();
            };
            if matches!(spec.source, crate::toolbox::ObjectQuery::Bound(_)) {
                let resolved = self.eval_object_query_at(
                    entry.controller(),
                    Some(entry),
                    &spec.source,
                    self.resolution_cursor(),
                )?;
                if resolved.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
            } else {
                let host = spec
                    .source
                    .to_move_subject()
                    .ok_or(EffectError::InconsistentProgram)?;
                if up_to_one
                    && host == crate::program::MoveSubjectRef::TargetObject
                    && self.instruction_target(entry).is_err()
                {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
            }
            let host_target = self.resolve_create_aura_host(entry, &spec.source);
            let current = self.evaluated_characteristics()?;
            let preset_host = match host_target {
                Some(target) => {
                    if let Some(legal_domain) =
                        self.token_aura_domain(definition.program(), entry.controller(), &current)
                        && !legal_domain.contains(&target)
                    {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                    Some(target)
                }
                None => {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
            };
            let materialized = definition
                .materialize(&self.creature_vocabulary)
                .unwrap_or_else(|_| definition.program().clone());
            self.begin_materialized_token_entries_with_aura_hosts(
                vec![(entry.controller(), 1, materialized, false, preset_host)],
                None,
                false,
            )?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateAuraAttachedToPlayer { .. }
                    )
                )
        ) {
            let Instruction::MutateObject(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ObjectMutation::TokenAttach(
                crate::toolbox::TokenAttachOp::CreateAuraAttachedToPlayer { player, definition },
            ) = spec.op
            else {
                unreachable!();
            };
            let players = self.eval_player_selector_at(
                entry.controller(),
                Some(entry),
                &player,
                self.resolution_cursor(),
            )?;
            let current = self.evaluated_characteristics()?;
            let legal_domain = self
                .token_aura_domain(definition.program(), entry.controller(), &current)
                .unwrap_or_default();
            let player_targets: Vec<crate::targets::TargetRef> = players
                .into_iter()
                .map(crate::targets::TargetRef::Player)
                .filter(|target| legal_domain.contains(target))
                .collect();
            if player_targets.is_empty() {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            let materialized = definition
                .materialize(&self.creature_vocabulary)
                .unwrap_or_else(|_| definition.program().clone());
            let groups = player_targets
                .into_iter()
                .map(|target| {
                    (
                        entry.controller(),
                        1,
                        materialized.clone(),
                        false,
                        Some(target),
                    )
                })
                .collect();
            self.begin_materialized_token_entries_with_aura_hosts(groups, None, false)?;
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::ScheduleDelayedEventTrigger {
            trigger,
            extra_triggers,
            grouping,
            body,
            expires,
            once,
            bind_target,
            bind_player_target,
            bind_objects,
            bind_env_objects,
        } = instruction
        {
            if let Some(resolved_expires) = self.resolve_duration(entry, expires)? {
                let cursor_snap = self.resolution_cursor().cloned();
                let bound_targets: Vec<Option<ObjectId>> =
                    if let Some(query) = bind_objects.as_deref() {
                        self.eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            query,
                            cursor_snap.as_ref(),
                        )?
                        .into_iter()
                        .map(Some)
                        .collect()
                    } else if bind_target {
                        entry
                            .targets()
                            .targets()
                            .iter()
                            .filter_map(|t| match t.choice().target {
                                crate::targets::TargetRef::Object(id) => Some(Some(id)),
                                _ => None,
                            })
                            .collect()
                    } else {
                        vec![None]
                    };
                let mut resolved_env_objects = Vec::with_capacity(bind_env_objects.len());
                for (slot, query) in &bind_env_objects {
                    let ids = self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        query,
                        cursor_snap.as_ref(),
                    )?;
                    resolved_env_objects.push((*slot, ids));
                }
                if (bind_target || bind_objects.is_some()) && bound_targets.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let snapshot = self.rules_snapshot(None)?;
                let source_id = match entry.kind() {
                    StackKind::CardSpell(id) => *id,
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => source.id(),
                    _ => return Err(EffectError::InconsistentProgram),
                };
                let appearance = snapshot
                    .view()
                    .appearance(source_id)
                    .or_else(|| self.departed_reflexive_sources.get(&source_id).cloned())
                    .or_else(|| {
                        self.execution_bindings(entry.id())
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| t.source.clone())
                    })
                    .or_else(|| match entry.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => source
                            .card_id()
                            .and_then(|cid| self.window.cards().current_identity(cid))
                            .and_then(|cur| snapshot.view().appearance(cur)),
                        _ => None,
                    })
                    .ok_or(EffectError::InconsistentProgram)?;
                let bound_player = match &resolved_expires {
                    crate::characteristics::ResolvedDuration::UntilPlayerNextTurn {
                        player,
                        ..
                    }
                    | crate::characteristics::ResolvedDuration::ThroughNextTurn {
                        player, ..
                    } => Some(*player),
                    crate::characteristics::ResolvedDuration::WhilePlayerHasCounter {
                        player: Some(seat),
                        ..
                    } => Some(*seat),
                    _ => entry
                        .targets()
                        .targets()
                        .iter()
                        .find_map(|t| match t.choice().target {
                            crate::targets::TargetRef::Player(seat) => Some(seat),
                            _ => None,
                        })
                        .or_else(|| {
                            self.resolving_player(
                                crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                            )
                            .ok()
                        }),
                };
                if let crate::characteristics::ResolvedDuration::WhilePlayerHasCounter {
                    player,
                    ref counter,
                } = resolved_expires
                {
                    let Some(seat) = player.or(bound_player) else {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    };
                    if !self
                        .characteristics
                        .player_counter_count(seat, counter)
                        .is_positive()
                    {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                }
                let mut bound_trigger = (*trigger).clone();
                let mut bound_extra = extra_triggers.clone();
                let mut materialized_body = (*body).clone();
                let instance_id = entry.id().raw();
                if let Some(cond) = &mut bound_trigger.intervening_if {
                    cond.materialize_instance_tags(instance_id);
                }
                for extra in &mut bound_extra {
                    if let Some(cond) = &mut extra.intervening_if {
                        cond.materialize_instance_tags(instance_id);
                    }
                }
                materialized_body.materialize_instance_tags(instance_id);
                if let Some(seat) = bound_player {
                    bound_trigger.event.bind_specific_player_scope(seat);
                    for extra in &mut bound_extra {
                        extra.event.bind_specific_player_scope(seat);
                    }
                }
                if bind_player_target && bound_player.is_none() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let bound_regen_entry = std::iter::once(&bound_trigger)
                    .chain(bound_extra.iter())
                    .any(|spec| {
                        matches!(
                            *spec.event,
                            crate::program::TriggerEvent::StatusChanged {
                                kind: crate::program::StatusTriggerKind::Regenerated,
                                ..
                            }
                        )
                    })
                    .then(|| entry.id());
                for bound_target in bound_targets {
                    let per_target_expires = match &resolved_expires {
                        crate::characteristics::ResolvedDuration::WhileObjectInZone {
                            zone,
                            watched: None,
                        } if bound_target.is_some() => {
                            crate::characteristics::ResolvedDuration::WhileObjectInZone {
                                zone: *zone,
                                watched: bound_target,
                            }
                        }
                        other => other.clone(),
                    };
                    self.triggers.delay_event_trigger_grouped(
                        appearance.clone(),
                        entry.controller(),
                        bound_trigger.clone(),
                        bound_extra.clone(),
                        grouping,
                        materialized_body.clone(),
                        per_target_expires,
                        once,
                        bound_target,
                        if bind_player_target {
                            bound_player
                        } else {
                            None
                        },
                        bound_regen_entry,
                        resolved_env_objects.clone(),
                    );
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if self.begin_resolution_selection(&instruction, ctx.append)? {
            return Ok(StepOutcome::Continue);
        }
        if self.begin_resolution_choice(&instruction, ctx.append)? {
            // An unavailable free cast (for example, a missing target) simply finishes.
            let Some(frame) = self.pending_resolution_decision() else {
                return Ok(StepOutcome::Continue);
            };
            return Ok(StepOutcome::Pending(frame));
        }
        if self.progress_control(entry, &instruction, ctx.append)? {
            #[cfg(test)]
            characteristic_observations::instruction(self, "Completed", entry.id(), index, None);
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::SearchLibrary { filter } = &instruction {
            let searcher = match filter.searcher {
                crate::program::ResolvingPlayer::Controller => entry.controller(),
                other => self.resolving_player(other)?,
            };
            if self.player_cant_search_libraries_from(searcher, Some(entry.controller()))? {
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = false;
                    cursor.results.last_action_count = Some(0.into());
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            // Record that `searcher` actually performed a library search during this resolution
            // (CR 701.19: even if they fail to find, they searched and must shuffle if instructed).
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.env.push_player(
                    crate::toolbox::BindingId::SEARCHED_LIBRARY_PLAYERS,
                    searcher,
                );
            }
            let frame = match self.search_frame(&instruction) {
                Ok(lt) => EffectDecision::LibraryTop(lt),
                Err(EffectError::InvalidResolvingPlayer)
                    if matches!(
                        filter.source,
                        crate::program::SearchSource::MultiZone {
                            owner: crate::program::ResolvingPlayer::BoundObjectOwner(_)
                                | crate::program::ResolvingPlayer::BoundObjectController(_),
                            ..
                        }
                    ) =>
                {
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = false;
                        cursor.results.last_action_count = Some(0.into());
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                Err(err) => return Err(err),
            };
            return Ok(StepOutcome::Pending(frame));
        }
        Ok(StepOutcome::Next(instruction))
    }

    /// The source of a delayed or reflexive trigger may be a copy with no
    /// physical spell object of its own.
    fn resolving_trigger_source(
        &self,
        entry: &crate::stack_window::StackEntry,
        snapshot: &super::occurrence_flow::RulesSnapshot,
    ) -> Result<crate::occurrence::SupportedAppearance, EffectError> {
        match entry.kind() {
            StackKind::SpellCopy { .. } => match self.payloads.get(&entry.id()) {
                Some(StackPayload::Instructions(p)) => p.copied_source.as_deref().cloned(),
                _ => None,
            },
            StackKind::CardSpell(id) => snapshot.view().appearance(*id),
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                snapshot
                    .view()
                    .appearance(source.id())
                    .or_else(|| self.departed_reflexive_sources.get(&source.id()).cloned())
            }
            _ => None,
        }
        .or_else(|| {
            self.execution_bindings(entry.id())
                .and_then(|b| b.trigger.as_ref())
                .map(|t| t.source.clone())
        })
        .ok_or(EffectError::InconsistentProgram)
    }

    #[inline(never)]
    fn progress_phase_3(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        if matches!(
            &instruction,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::ExtortDrain
                    )
                )
        ) {
            self.drain_opponents(entry.id(), index, entry.controller(), &1.into(), ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutatePlayer(spec)
                if matches!(spec.op, crate::toolbox::PlayerMutation::RequireCondition(_))
        ) {
            let Instruction::MutatePlayer(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::PlayerMutation::RequireCondition(cond) = spec.op else {
                unreachable!();
            };
            use crate::program::InterveningCondition as IC;
            let holds = match cond {
                IC::Monarch { opponent } => self.characteristics.monarch.is_some_and(|monarch| {
                    if opponent {
                        monarch != entry.controller()
                    } else {
                        monarch == entry.controller()
                    }
                }),
                IC::NoOtherControlledCreatures => {
                    let cut = self.rules_snapshot(None)?;
                    let StackKind::TriggeredAbility { source } = entry.kind() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    !cut.view()
                        .evaluated
                        .has_other_controlled_creatures(entry.controller(), source.id())
                }
                IC::ControlledCreatureCount(count) => {
                    let cut = self.rules_snapshot(None)?;
                    cut.view()
                        .evaluated
                        .controlled_creature_count(entry.controller())
                        == usize::from(count)
                }
                IC::SourceLoyalty => self.loyalty_transfer_source(entry)?.is_some(),
                IC::OpponentLifeLoss(n) => self
                    .rules_snapshot(None)?
                    .view()
                    .opponent_lost_life(entry.controller(), n),
                IC::SourceQuestCounters(n) => {
                    let StackKind::TriggeredAbility { source } = entry.kind() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let count = if self
                        .window
                        .cards()
                        .get(source.id())
                        .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
                    {
                        self.counters_of_kind(source.id(), CounterKind::Quest)
                    } else {
                        self.departed_quest_counts
                            .get(&source.id())
                            .cloned()
                            .unwrap_or_else(|| 0.into())
                    };
                    count >= i64::from(n).into()
                }
                IC::NoLoyaltyActivation => !self
                    .characteristics
                    .loyalty_activators
                    .contains(&entry.controller()),
                IC::OwnCommander => self
                    .rules_snapshot(None)?
                    .view()
                    .controls_own_commander(entry.controller()),
                IC::GreatestArtifact => self
                    .rules_snapshot(None)?
                    .view()
                    .controls_greatest_artifact(entry.controller()),
                IC::OpponentMoreLands => self
                    .rules_snapshot(None)?
                    .view()
                    .opponent_has_more_lands(entry.controller()),
                IC::CastFromGraveyard | IC::ReturnSourceOnBattlefield => {
                    return Err(EffectError::InconsistentProgram);
                }
            };
            if !holds {
                self.complete_at_cut(
                    entry,
                    crate::occurrence::EntryCompletion::InterveningIfFalse,
                    None,
                    ctx.append,
                )?;
                self.pending_work = None;
                return Ok(StepOutcome::Complete(RuleCompletion::Resolution));
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(spec.op, crate::toolbox::ObjectMutation::ResolveTransfer(_))
        ) {
            let Instruction::MutateObject(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ObjectMutation::ResolveTransfer(key) = spec.op else {
                unreachable!();
            };
            self.resolve_transfer(key, entry, index, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::ScheduleDelayedStepTrigger {
            step,
            own_step_only,
            step_owner,
            skip_current_turn,
            expires_end_of_turn,
            body,
        } = instruction
        {
            let snapshot = self.rules_snapshot(None)?;
            let appearance = self.resolving_trigger_source(entry, &snapshot)?;
            let resolved_step_owner = match step_owner {
                Some(player) => {
                    let Some(seat) = self
                        .eval_player_selector_at(
                            entry.controller(),
                            Some(entry),
                            &crate::toolbox::PlayerSelector::Resolving(player),
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                    else {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    };
                    Some(seat)
                }
                None => None,
            };
            let min_turn = skip_current_turn.then(|| self.current_turn_number.saturating_add(1));
            let max_turn = expires_end_of_turn.then_some(self.current_turn_number);
            let mut materialized_body = body;
            materialized_body.materialize_instance_tags(entry.id().raw());
            if let Some(created) = self
                .resolution_cursor()
                .map(|c| c.last_created_tokens.clone())
                && !created.is_empty()
            {
                materialize_created_tokens_in_body(&mut materialized_body, &created);
            }
            if let Some(moved) = self
                .resolution_cursor()
                .map(|c| c.results.last_moved_objects.clone())
                && !moved.is_empty()
            {
                materialize_last_moved_in_body(&mut materialized_body, &moved);
            }
            // CR 608.2h: Delayed triggered abilities whose body does not declare its own target
            // cannot resolve parent-resolution values (`TargetObject` stats, `ResolutionX`, etc.)
            // once the creating spell/ability leaves the stack. Snapshot those values at creation.
            if matches!(*materialized_body.target, crate::program::BodyTarget::None) {
                self.materialize_resolving_values_in_body(
                    entry.controller(),
                    &mut materialized_body,
                );
            }
            if let crate::turn::StepTarget::NextGameFirstStep(inner_step) = step {
                self.pending_next_game_triggers
                    .push(NextGameDelayedTrigger {
                        appearance,
                        controller: entry.controller(),
                        with_player: resolved_step_owner,
                        step: inner_step,
                        body: materialized_body,
                    });
            } else {
                self.triggers.delay_step_body_with_owner(
                    appearance,
                    entry.controller(),
                    step,
                    own_step_only,
                    resolved_step_owner,
                    min_turn,
                    max_turn,
                    materialized_body,
                );
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::EmitReflexiveTrigger { body } = instruction {
            let snapshot = self.rules_snapshot(None)?;
            let appearance = self.resolving_trigger_source(entry, &snapshot)?;
            let before_waiting: BTreeSet<_> = self.triggers.waiting().keys().copied().collect();
            let parent_related_player: Option<SeatId> = self
                .execution_bindings(entry.id())
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| {
                    let mut players = t
                        .causes
                        .members()
                        .iter()
                        .filter_map(|member| member.related_player);
                    let first = players.next()?;
                    if players.all(|p| p == first) {
                        Some(first)
                    } else {
                        None
                    }
                });
            let parent_trigger_objects: Vec<ObjectId> = self
                .execution_bindings(entry.id())
                .and_then(|b| b.trigger.as_ref())
                .map(|t| {
                    t.causes
                        .members()
                        .iter()
                        .filter_map(|cause| cause.subject_object_id())
                        .collect()
                })
                .unwrap_or_default();
            let reflexive_ctx =
                self.resolution_cursor()
                    .map(|cursor| super::ReflexiveTriggerContext {
                        env: cursor.env.clone(),
                        last_sacrificed_creature: cursor.results.last_sacrificed_creature.clone(),
                        last_sacrificed_mv: cursor.results.last_sacrificed_mv.clone(),
                        resolution_x: entry.chosen_x().cloned(),
                        discarded_types: cursor.results.discarded_types.clone(),
                        exiled_target: cursor.exiled_target.clone(),
                        last_moved_objects: cursor.results.last_moved_objects.clone(),
                        last_moved_controllers: cursor.results.last_moved_controllers.clone(),
                        last_action_count: cursor.results.last_action_count.clone(),
                        last_action_lki: cursor.results.last_action_lki.clone(),
                        last_action_snapshots: cursor.results.last_action_snapshots.clone(),
                        last_destroyed_lki: cursor.results.last_destroyed_lki.clone(),
                        paid_energy: cursor.results.paid_energy.clone(),
                        parent_trigger_objects: if !parent_trigger_objects.is_empty() {
                            parent_trigger_objects.clone()
                        } else {
                            cursor.results.parent_trigger_objects.clone()
                        },
                    });
            let mut materialized_body = body;
            materialized_body.materialize_instance_tags(entry.id().raw());
            let emit_count = self
                .resolution_cursor()
                .and_then(|c| c.results.last_singular_token_reflexive_count)
                .filter(|&(tok_idx, _)| {
                    if tok_idx >= index {
                        return false;
                    }
                    let between_are_guards = self
                        .payloads
                        .get(&entry.id())
                        .and_then(StackPayload::instructions)
                        .and_then(|insns| insns.get(tok_idx + 1..index))
                        .is_some_and(|between| {
                            between.iter().all(|ins| {
                                matches!(
                                    ins,
                                    Instruction::BranchCondition { .. }
                                        | Instruction::SetObjectTag { .. }
                                        | Instruction::BindEnv { .. }
                                )
                            })
                        });
                    between_are_guards || index <= tok_idx + 2
                })
                .map_or(1, |(_, count)| count);
            if emit_count > 0 {
                self.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &snapshot,
                    None,
                    ctx.append,
                    |_, _, _| {
                        Ok((0..emit_count)
                            .map(|_| crate::occurrence::RulesOccurrence::ReflexiveTrigger {
                                source: Box::new(appearance.clone()),
                                controller: entry.controller(),
                                body: materialized_body.clone(),
                                chosen_x: entry.chosen_x().cloned(),
                                subject: None,
                                related_player: parent_related_player,
                            })
                            .collect())
                    },
                )?;
            }
            if let Some(captured) = reflexive_ctx {
                let new_ids: Vec<_> = self
                    .triggers
                    .waiting()
                    .keys()
                    .copied()
                    .filter(|id| !before_waiting.contains(id))
                    .collect();
                for tid in new_ids {
                    self.pending_reflexive_context.insert(tid, captured.clone());
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutatePlayer(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::RevealTopTwoPiles { .. }
                )
        ) {
            let player = entry.controller();
            if let Some(frame) =
                self.progress_revealed_piles(entry.id(), index, player, ctx.append)?
            {
                return Ok(StepOutcome::Pending(frame));
            }
            if self.random_resolution_pending() {
                return Ok(StepOutcome::Continue);
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(spec.op, crate::toolbox::ObjectMutation::Myriad)
        ) {
            if let Some(frame) = self.progress_myriad(entry)? {
                return Ok(StepOutcome::Pending(EffectDecision::MyriadDefender(frame)));
            }
            return Ok(StepOutcome::Continue);
        }
        Ok(StepOutcome::Next(instruction))
    }

    #[inline(never)]
    fn progress_phase_4(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        if let Instruction::ZoneOp(ref spec) = instruction
            && let crate::toolbox::ZoneDest::Delayed(
                crate::toolbox::DelayedZoneAction::ReturnGraveyardToHand(object),
            ) = spec.destination
        {
            if self
                .window
                .cards()
                .get(object)
                .is_none_or(|card| card.zone() != ObjectZone::Graveyard(card.owner()))
            {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            if !self.settled_entry_destinations.contains_key(&object) {
                self.begin_hand_return_replacement(object, entry.controller())?;
                return Ok(StepOutcome::Continue);
            }
            let destination = self
                .settled_entry_destinations
                .remove(&object)
                .ok_or(EffectError::InconsistentProgram)?;
            if destination != crate::program::PublicZoneDestination::Graveyard {
                let physical = destination
                    .physical(None)
                    .ok_or(EffectError::InconsistentProgram)?;
                let before = self.rules_snapshot(None)?;
                let (window, exit) = self.window.resolution_move_with_exit(
                    self.window.revision(),
                    object,
                    physical,
                )?;
                self.window = window;
                self.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before,
                    None,
                    ctx.append,
                    |old, current, controllers| {
                        Ok(vec![exit_occurrence_at(
                            old,
                            current,
                            exit,
                            crate::occurrence::ZoneReason::ReturnToOwnersHand,
                            controllers,
                        )?])
                    },
                )?;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        Ok(StepOutcome::Next(instruction))
    }

    #[inline(never)]
    fn progress_phase_5(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(spec.op, crate::toolbox::ObjectMutation::Ninjutsu)
        ) {
            if let Some((object, _, _)) = self.keyword_entry_candidate(&instruction, entry)? {
                self.settled_entry_destinations.remove(&object);
            }
            self.resolve_ninjutsu(entry, index, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::StackOp(spec)
                if matches!(spec.op, crate::toolbox::StackOpKind::EndStepCast { .. })
        ) {
            let Instruction::StackOp(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::StackOpKind::EndStepCast {
                kind,
                permanent,
                turn,
            } = spec.op
            else {
                unreachable!();
            };
            self.resolve_end_step_cast(entry, index, kind, permanent, turn, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::MutateObject(ref spec) = instruction
            && let crate::toolbox::ObjectMutation::ResolveGrowth(ref keyword) = spec.op
        {
            self.resolve_growth(keyword, entry, index, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::ResolveCounterKeyword(_)
                )
        ) {
            if let Some((object, _, _)) = self.keyword_entry_candidate(&instruction, entry)? {
                self.settled_entry_destinations.remove(&object);
            }
            let Instruction::MutateObject(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ObjectMutation::ResolveCounterKeyword(keyword) = spec.op else {
                unreachable!();
            };
            self.resolve_counter_keyword(keyword, entry, index, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::MutateObject(ref spec) = instruction
            && let crate::toolbox::ObjectMutation::ResolveKeywordTrigger(
                crate::program::CombatTriggerKeyword::Mobilize(amount),
            ) = &spec.op
        {
            let warrior = crate::program::mobilize_warrior(&self.creature_vocabulary)
                .map_err(|_| EffectError::InconsistentProgram)?;
            let mut creation = crate::token::TokenCreation::one(warrior);
            creation.amount = ValueExpr::Literal(amount.clone());
            creation.enters_tapped = true;
            self.begin_token_entries(&[creation], None, true)?;
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::MutateObject(ref spec) = instruction
            && let crate::toolbox::ObjectMutation::ResolveKeywordTrigger(keyword) = &spec.op
        {
            self.resolve_keyword_trigger(keyword, entry.id(), index, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::Unearth
                        | crate::toolbox::ObjectMutation::KeywordZoneAction(
                            crate::toolbox::KeywordZoneOp::ExileUnearthed(_)
                        )
                )
        ) {
            if let Some((object, _, _)) = self.keyword_entry_candidate(&instruction, entry)? {
                self.settled_entry_destinations.remove(&object);
            }
            self.resolve_unearth(entry, index, &instruction, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::StateMarker(
                        crate::toolbox::ObjectStateMarkerOp::RememberPermanentTarget
                    )
                )
        ) {
            let TargetRef::Object(object) = self.instruction_target(entry)?.choice().target else {
                return Err(EffectError::InconsistentProgram);
            };
            let controller = self
                .current_characteristics(object)?
                .and_then(|view| view.controller)
                .ok_or(EffectError::InconsistentProgram)?;
            let value = self
                .permanent_mana_value(object)
                .ok_or(EffectError::InconsistentProgram)?;
            self.resolution_cursor_mut()
                .ok_or(EffectError::WrongResolutionFrame)?
                .remembered_permanent = Some((controller, value));
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        Ok(StepOutcome::Next(instruction))
    }

    #[inline(never)]
    fn progress_phase_6(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::ResolvePowerAbility(_)
                )
        ) {
            let Instruction::MutateObject(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ObjectMutation::ResolvePowerAbility(kind) = spec.op else {
                unreachable!();
            };
            self.resolve_power_ability(entry, kind, index, ctx.append)?;
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        if matches!(
            &instruction,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateAndAttach { .. }
                    )
                )
        ) {
            let Instruction::MutateObject(spec) = instruction else {
                unreachable!();
            };
            let crate::toolbox::ObjectMutation::TokenAttach(
                crate::toolbox::TokenAttachOp::CreateAndAttach { definition },
            ) = spec.op
            else {
                unreachable!();
            };
            if self
                .resolution_cursor()
                .is_some_and(|cursor| cursor.chosen_token_equipment.is_some())
            {
                if let Some(frame) = self.token_equipment_selection()? {
                    return Ok(StepOutcome::Pending(EffectDecision::ResolutionSelect(
                        frame,
                    )));
                }
                let cursor = self
                    .resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                cursor.chosen_token_equipment = None;
                cursor.last_created_tokens.clear();
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            let StackKind::TriggeredAbility { source } = entry.kind() else {
                return Err(EffectError::InconsistentProgram);
            };
            self.begin_token_entries(
                &[crate::token::TokenCreation::one(*definition)],
                Some(source.id()),
                false,
            )?;
            return Ok(StepOutcome::Continue);
        }
        // CollectEvidence and Blight are handled interactively via `begin_resolution_selection`.
        if matches!(
            &instruction,
            Instruction::StackOp(spec) if matches!(spec.op, crate::toolbox::StackOpKind::Encore)
        ) {
            let StackKind::ActivatedAbility { source } = entry.kind() else {
                return Err(EffectError::InconsistentProgram);
            };
            let definition = source
                .base_program(&self.programs)
                .ok_or(EffectError::InconsistentProgram)?
                .clone();
            let opponents = self.opponents_of(entry.controller())?;
            let groups = opponents
                .iter()
                .map(|_| (entry.controller(), 1, definition.clone(), false))
                .collect();
            self.begin_materialized_token_entries(groups, None, false)?;
            return Ok(StepOutcome::Continue);
        }
        if let Instruction::CreateTokens { creations } = instruction {
            self.begin_token_entries(&creations, None, false)?;
            return Ok(StepOutcome::Continue);
        }
        Ok(StepOutcome::Next(instruction))
    }

    #[inline(never)]
    fn progress_phase_final(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: crate::stack_window::StackEntry,
        index: usize,
        instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        let _ = index;
        let target = if let Instruction::StackOp(ref spec) = instruction
            && let crate::toolbox::StackTargetSelector::Bound(binding) = spec.target
        {
            let Some(id) = self
                .resolution_cursor()
                .and_then(|c| c.env.target_stack_entries(binding).into_iter().next())
            else {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            };
            TargetRef::Stack(id)
        } else if let Instruction::StackOp(ref spec) = instruction
            && matches!(spec.target, crate::toolbox::StackTargetSelector::Source)
        {
            let Some(id) = self.stack_entry_for_source(&entry) else {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            };
            TargetRef::Stack(id)
        } else if let Instruction::StackOp(ref spec) = instruction
            && matches!(spec.target, crate::toolbox::StackTargetSelector::Triggering)
        {
            let Some(id) = self.triggering_stack_entry(entry.id()) else {
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            };
            TargetRef::Stack(id)
        } else {
            let bound = self.instruction_target(&entry)?;
            bound.choice().target
        };
        if !self.operation_available(&instruction, target)? {
            self.advance_instruction()?;
            #[cfg(test)]
            characteristic_observations::instruction(
                self,
                "SkippedUnavailable",
                entry.id(),
                index,
                None,
            );
            return Ok(StepOutcome::Continue);
        }
        if let Some(frame) = self.graveyard_aura_entry_frame()? {
            if frame.domain.is_empty() {
                self.settled_entry_destinations.remove(&frame.object);
                self.prospective_entry_copies.remove(&frame.object);
                self.prospective_entry_controllers.remove(&frame.object);
                self.prospective_devour_counters.remove(&frame.object);
                self.prospective_amplify_counters.remove(&frame.object);
                self.prospective_as_enters_counters.remove(&frame.object);
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            return Ok(StepOutcome::Pending(EffectDecision::LinkedAuraChoice(
                frame,
            )));
        }
        if let Some(frame) = self.entry_choice_frame()? {
            return Ok(StepOutcome::Pending(EffectDecision::EntryChoice(frame)));
        }
        match instruction {
            Instruction::StackOp(ref spec) if spec.is_interactive_copy_or_retarget() => {
                let is_change_only = matches!(
                    spec.op,
                    crate::toolbox::StackOpKind::Retarget {
                        single_target_only: true,
                        ..
                    }
                );
                let required_filter = spec.interactive_retarget_filter();
                let original = match spec.target {
                    crate::toolbox::StackTargetSelector::Bound(binding) => {
                        let Some(id) = self
                            .resolution_cursor()
                            .and_then(|c| c.env.target_stack_entries(binding).into_iter().next())
                        else {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        };
                        id
                    }
                    crate::toolbox::StackTargetSelector::Source => {
                        let Some(id) = self.stack_entry_for_source(&entry) else {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        };
                        id
                    }
                    crate::toolbox::StackTargetSelector::Triggering => {
                        let Some(id) = self.triggering_stack_entry(entry.id()) else {
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        };
                        id
                    }
                    _ => {
                        let TargetRef::Stack(original) = target else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        original
                    }
                };
                let Some(source) = self
                    .window
                    .entries()
                    .iter()
                    .find(|spell| spell.id() == original)
                else {
                    if matches!(
                        spec.target,
                        crate::toolbox::StackTargetSelector::Bound(_)
                            | crate::toolbox::StackTargetSelector::Source
                            | crate::toolbox::StackTargetSelector::Triggering
                    ) {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                    return Err(EffectError::InconsistentProgram);
                };
                if matches!(spec.op, crate::toolbox::StackOpKind::Copy { .. }) {
                    let is_spell = matches!(
                        source.kind(),
                        crate::stack_window::StackKind::CardSpell(_)
                            | crate::stack_window::StackKind::SpellCopy { .. }
                    );
                    let copy_prohibited = source.cannot_be_copied
                        || (is_spell
                            && self
                                .window
                                .spell_object(source)
                                .and_then(|obj| self.copiable_program(obj))
                                .is_some_and(|program| program.cannot_be_copied));
                    if copy_prohibited {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                }
                if is_change_only
                    && !self.can_change_only_target(source, required_filter, entry.controller())?
                {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if let crate::toolbox::StackOpKind::Copy {
                    ability_mode: false,
                    ref copy_controller,
                    ref exceptions,
                    ..
                } = spec.op
                    && copy_controller.is_none()
                    && matches!(
                        source.kind(),
                        crate::stack_window::StackKind::CardSpell(_)
                            | crate::stack_window::StackKind::SpellCopy { .. }
                    )
                {
                    if self.copy_run(entry.id()).is_some() {
                        if self.progress_copy_run(&entry, index, ctx.append)? {
                            return Ok(StepOutcome::Pending(EffectDecision::CopyTargets(
                                self.copy_resolution_frame()?,
                            )));
                        }
                        return Ok(StepOutcome::Continue);
                    }
                    let copier =
                        if matches!(spec.target, crate::toolbox::StackTargetSelector::Bound(_)) {
                            source.controller()
                        } else {
                            entry.controller()
                        };
                    let effective_copies = self.copy_spell_count(copier, 1)?;
                    if effective_copies == 0 {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                    if effective_copies > 1 {
                        let mut copy_src = self.capture_copy_source(original, 0.into())?;
                        copy_src.copy_exceptions = exceptions.clone();
                        self.start_copy_run(entry.id(), copy_src, effective_copies)?;
                        if self.progress_copy_run(&entry, index, ctx.append)? {
                            return Ok(StepOutcome::Pending(EffectDecision::CopyTargets(
                                self.copy_resolution_frame()?,
                            )));
                        }
                        return Ok(StepOutcome::Continue);
                    }
                }
                if source.targets().targets().is_empty() {
                    #[cfg(test)]
                    let copying_entry = entry.id();
                    let controller =
                        if matches!(spec.target, crate::toolbox::StackTargetSelector::Bound(_)) {
                            source.controller()
                        } else {
                            entry.controller()
                        };
                    self.apply_instruction(
                        entry,
                        instruction,
                        Some((controller, Vec::new())),
                        ctx.journal,
                        ctx.append,
                    )?;
                    self.advance_instruction()?;
                    #[cfg(test)]
                    characteristic_observations::instruction(
                        self,
                        "Completed",
                        copying_entry,
                        index,
                        None,
                    );
                    return Ok(StepOutcome::Continue);
                }
                return Ok(StepOutcome::Pending(EffectDecision::CopyTargets(
                    self.copy_resolution_frame()?,
                )));
            }
            other => {
                #[cfg(test)]
                let observed_entry = entry.id();
                self.apply_instruction(entry, other, None, ctx.journal, ctx.append)?;
                self.advance_instruction()?;
                #[cfg(test)]
                characteristic_observations::instruction(
                    self,
                    "Completed",
                    observed_entry,
                    index,
                    None,
                );
            }
        }
        Ok(StepOutcome::Continue)
    }

    pub(super) fn apply_turn_prevention_spec(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        spec: &crate::damage::TurnPreventionSpec,
        one_shot: bool,
    ) -> Result<StepOutcome, EffectError> {
        use crate::damage::{
            ActiveTurnPrevention, ActiveTurnPreventionKind, DamageSourceId,
            PreventionRecipientSpec, PreventionSourceSpec, ResolvedPreventionRecipient,
            ResolvedPreventionSource,
        };
        let ability_source_id = match entry.kind() {
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                Some(source.id())
            }
            _ => None,
        };
        let resolved_source = match &spec.source {
            PreventionSourceSpec::Any => ResolvedPreventionSource::Any,
            PreventionSourceSpec::AbilitySource => {
                let id = ability_source_id.ok_or(EffectError::InconsistentProgram)?;
                ResolvedPreventionSource::ExactSources(BTreeSet::from([DamageSourceId::Object(id)]))
            }
            PreventionSourceSpec::TargetPermanent => {
                let TargetRef::Object(target) = self.instruction_target(entry)?.choice().target
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                ResolvedPreventionSource::ExactSources(BTreeSet::from([DamageSourceId::Object(
                    target,
                )]))
            }
            PreventionSourceSpec::TargetSpell => {
                let TargetRef::Stack(target_entry_id) =
                    self.instruction_target(entry)?.choice().target
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let mut sources = BTreeSet::new();
                if let Some(target_entry) = self
                    .window
                    .entries()
                    .iter()
                    .find(|e| e.id() == target_entry_id)
                {
                    match target_entry.kind() {
                        StackKind::CardSpell(obj_id) => {
                            sources.insert(DamageSourceId::Object(*obj_id));
                        }
                        StackKind::SpellCopy { .. } => {
                            sources.insert(DamageSourceId::SpellCopy(target_entry_id));
                        }
                        _ => return Err(EffectError::InconsistentProgram),
                    }
                }
                if sources.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                ResolvedPreventionSource::ExactSources(sources)
            }
            PreventionSourceSpec::AllPermanentTargets => {
                let selected: BTreeSet<DamageSourceId> = self
                    .legal_permanent_targets()?
                    .into_iter()
                    .map(DamageSourceId::Object)
                    .collect();
                if selected.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                ResolvedPreventionSource::ExactSources(selected)
            }
            PreventionSourceSpec::ChosenSource(filter) => {
                let Some(chosen) = self
                    .resolution_cursor_mut()
                    .and_then(|cursor| cursor.chosen_damage_source.take())
                else {
                    let source_obj = match entry.kind() {
                        StackKind::CardSpell(id) => Some(*id),
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        _ => None,
                    };
                    let sources =
                        self.legal_damage_sources(filter, entry.controller(), source_obj)?;
                    if sources.is_empty() {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                    let frame = EffectDecision::DamageSourceChoice(DamageSourceChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: entry.controller(),
                        sources,
                    });
                    return Ok(StepOutcome::Pending(frame));
                };
                ResolvedPreventionSource::ExactSources(BTreeSet::from([chosen]))
            }
            PreventionSourceSpec::ChosenColor => {
                let Some(mana_type) = self
                    .resolution_cursor_mut()
                    .and_then(|cursor| cursor.chosen_effect_color.take())
                else {
                    let frame = EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: entry.controller(),
                        colors: mana_domains::colored_mana(),
                        split: None,
                    });
                    return Ok(StepOutcome::Pending(frame));
                };
                let color = mana_type
                    .color()
                    .ok_or(EffectError::SelectionOutsideDomain)?;
                ResolvedPreventionSource::Color(color)
            }
            PreventionSourceSpec::Filter(filter) => ResolvedPreventionSource::Filter(*filter),
            PreventionSourceSpec::CreaturesOtherThanTarget => {
                let TargetRef::Object(target) = self.instruction_target(entry)?.choice().target
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                ResolvedPreventionSource::CreaturesOtherThan(target)
            }
            PreventionSourceSpec::CreaturesOtherThanAbilitySource => {
                let id = ability_source_id.ok_or(EffectError::InconsistentProgram)?;
                ResolvedPreventionSource::CreaturesOtherThan(id)
            }
            PreventionSourceSpec::TargetingRecipient => {
                ResolvedPreventionSource::TargetingRecipient
            }
            PreventionSourceSpec::Bound(binding) => {
                let sources: BTreeSet<DamageSourceId> = self
                    .resolution_cursor()
                    .map(|c| c.env.objects(*binding))
                    .unwrap_or_default()
                    .iter()
                    .copied()
                    .map(DamageSourceId::Object)
                    .collect();
                if sources.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                ResolvedPreventionSource::ExactSources(sources)
            }
        };
        let resolved_recipient = match spec.recipient {
            PreventionRecipientSpec::Any => ResolvedPreventionRecipient::Any,
            PreventionRecipientSpec::Controller => ResolvedPreventionRecipient::Controller,
            PreventionRecipientSpec::ControllerAndControlledCreatures => {
                ResolvedPreventionRecipient::ControllerAndControlledCreatures
            }
            PreventionRecipientSpec::ControllerAndControlledPermanents => {
                ResolvedPreventionRecipient::ControllerAndControlledPermanents
            }
            PreventionRecipientSpec::ControlledCreatures => {
                ResolvedPreventionRecipient::ControlledCreatures
            }
            PreventionRecipientSpec::AllPlayers => ResolvedPreventionRecipient::AllPlayers,
            PreventionRecipientSpec::AllCreatures => ResolvedPreventionRecipient::AllCreatures,
            PreventionRecipientSpec::AbilitySource => {
                let id = ability_source_id.ok_or(EffectError::InconsistentProgram)?;
                ResolvedPreventionRecipient::ExactTarget(TargetRef::Object(id))
            }
            PreventionRecipientSpec::Target => {
                let target = self.instruction_target(entry)?.choice().target;
                ResolvedPreventionRecipient::ExactTarget(target)
            }
        };
        let before = self.rules_snapshot(None)?;
        self.damage_state.turn_preventions.insert(
            (entry.id(), index),
            ActiveTurnPrevention {
                controller: entry.controller(),
                one_shot,
                consumed_in_batch: None,
                kind: ActiveTurnPreventionKind::Spec {
                    combat_only: spec.combat_only,
                    source: resolved_source,
                    recipient: resolved_recipient,
                    both_directions: spec.both_directions,
                },
            },
        );
        self.emit_from(
            crate::occurrence::EventCause::Instruction {
                entry: entry.id(),
                instruction: index,
            },
            &before,
            None,
            ctx.append,
            |_, _, _| {
                Ok(vec![
                    crate::occurrence::RulesOccurrence::TurnPreventionSpecCreated {
                        creator: entry.id(),
                        instruction: index,
                        controller: entry.controller(),
                        spec: Box::new(spec.clone()),
                    },
                ])
            },
        )?;
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    pub(super) fn install_temporary_rule(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        rule_val: crate::program::TemporaryRuleKind,
        duration: crate::characteristics::ResolvedDuration,
        locked_objects: Option<BTreeSet<ObjectId>>,
    ) -> Result<(), EffectError> {
        let rule = Box::new(rule_val);
        use crate::program::TemporaryRuleKind;
        if let Some(resolved_dur) = self.resolve_duration(entry, duration)? {
            let source_object = match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    Some(source.id())
                }
                StackKind::CardSpell(id) => Some(*id),
                _ => None,
            };
            let bound_target = self
                .instruction_target(entry)
                .ok()
                .map(|t| t.choice().target)
                .or_else(|| entry.targets().targets().first().map(|t| t.choice().target));
            let second_bound_target = entry.targets().targets().get(1).map(|t| t.choice().target);
            let source_damage = self.resolution_damage_source(entry).ok();
            let source_entry = Some(entry.id());
            let mut rule = *rule;
            // CR 611.2c / CR 805.9: lock ChosenX and resolution-time / active-or-defending-player
            // expressions and conditions eagerly when creating a temporary static rule so prompted
            // teammate choices are preserved when the static rule is later evaluated.
            if let TemporaryRuleKind::TemporaryStatic {
                ability, condition, ..
            } = &mut rule
            {
                if let Ok(resolved_x) =
                    self.resolve_value_expr(entry.controller(), &ValueExpr::chosen_x())
                {
                    substitute_chosen_x_in_static(ability, &resolved_x);
                }
                if let Some(cond) = condition.as_deref_mut() {
                    self.freeze_resolving_player_in_condition(entry.controller(), entry, cond)?;
                }
                self.freeze_resolving_player_exprs_in_static(entry.controller(), entry, ability)?;
            }
            match rule {
                TemporaryRuleKind::DamageCantBePrevented => {
                    self.damage_state.prevention_disallowed_this_turn = true;
                    return Ok(());
                }
                TemporaryRuleKind::SourceDamageCantBePrevented => {
                    let src_id = match entry.kind() {
                        StackKind::CardSpell(id) => Some(crate::damage::DamageSourceId::Object(*id)),
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => {
                            Some(crate::damage::DamageSourceId::Object(source.id()))
                        }
                        StackKind::SpellCopy { .. } | StackKind::DelayedCopy { .. } => {
                            Some(crate::damage::DamageSourceId::SpellCopy(entry.id()))
                        }
                        StackKind::Emblem { emblem, .. } => {
                            Some(crate::damage::DamageSourceId::Emblem(*emblem))
                        }
                        StackKind::Monarch | StackKind::Speed => None,
                    };
                    if let Some(src_id) = src_id {
                        self.damage_state
                            .unpreventable_sources_this_turn
                            .insert(src_id);
                    }
                    return Ok(());
                }
                TemporaryRuleKind::PreventDamageShield {
                    amount: None,
                    source: None,
                    source_chosen_color: false,
                    source_chosen_type: false,
                    source_chosen_object: false,
                    source_is_target: false,
                    half_round_down: false,
                    recipient: crate::characteristics::StaticDamageRecipient::Any,
                    combat_only: true,
                    one_shot: false,
                    divided: false,
                    followup: None,
                } => {
                    self.damage_state.turn_preventions.insert(
                        (entry.id(), index),
                        crate::damage::ActiveTurnPrevention {
                            controller: entry.controller(),
                            one_shot: false,
                            consumed_in_batch: None,
                            kind: crate::damage::ActiveTurnPreventionKind::Legacy {
                                filter: crate::damage::TurnPreventionFilter::Combat,
                                protected_source: None,
                            },
                        },
                    );
                    return Ok(());
                }
                TemporaryRuleKind::ExileReplacement {
                    subject,
                    trigger: crate::program::TemporaryExileTrigger::Dies,
                    ..
                } if resolved_dur == crate::characteristics::ResolvedDuration::UntilEndOfTurn => {
                    if let Some(subject) = subject {
                        let affected = self.effect_group(entry, *subject)?;
                        for id in affected {
                            self.damage_exile_until_cleanup
                                .entry(id)
                                .or_default()
                                .insert((entry.id(), index));
                        }
                    }
                    return Ok(());
                }
                TemporaryRuleKind::TemporaryStatic {
                    ability,
                    condition: None,
                    one_shot: false,
                    ..
                } if matches!(
                    ability.as_ref(),
                    crate::characteristics::StaticContinuousAbility::Battlefield { .. }
                        | crate::characteristics::StaticContinuousAbility::Restriction {
                            rule: crate::characteristics::StaticRestriction::CantBeTargetedBy { .. }
                                | crate::characteristics::StaticRestriction::CantBeTargetedByExtended { .. }
                                | crate::characteristics::StaticRestriction::IgnoreOpponentsHexproof { .. }
                                | crate::characteristics::StaticRestriction::ActivateAbilitiesAsThoughHaste(_)
                                | crate::characteristics::StaticRestriction::CannotBeSacrificed(_)
                                | crate::characteristics::StaticRestriction::CannotBeUntapped(_),
                            ..
                        }
                ) =>
                {
                    self.characteristics.add_temporary_static(
                        entry.controller(),
                        source_object,
                        resolved_dur,
                        *ability,
                    )?;
                    return Ok(());
                }
                mut other => {
                    // CR 611.2c: freeze dynamic ValueExpr amounts at resolution.
                    if let TemporaryRuleKind::PreventDamageShield {
                        amount: Some(expr), ..
                    }
                    | TemporaryRuleKind::PreventHalfDamageShield {
                        half_amount: expr, ..
                    }
                    | TemporaryRuleKind::RedirectNextDamage {
                        amount: Some(expr), ..
                    }
                    | TemporaryRuleKind::SpellCostModifier { amount: expr, .. } = &mut other
                    {
                        let resolved =
                            self.resolve_value_expr(entry.controller(), expr.as_ref())?;
                        if !resolved.is_positive() {
                            return Ok(());
                        }
                        **expr = ValueExpr::Literal(resolved);
                    }
                    let cursor = self.resolution_cursor().cloned();
                    let resolve_bound = |binding: crate::toolbox::BindingId| {
                        cursor.as_ref().and_then(|c| match c.env.get(binding) {
                            Some(crate::toolbox::ExecValue::Objects(ids)) => {
                                ids.first().copied().map(TargetRef::Object)
                            }
                            Some(crate::toolbox::ExecValue::Players(seats)) => {
                                seats.first().copied().map(TargetRef::Player)
                            }
                            Some(crate::toolbox::ExecValue::Targets(targets)) => {
                                targets.first().copied()
                            }
                            _ => None,
                        })
                    };
                    let bound_target = match &other {
                        TemporaryRuleKind::PreventDamageShield {
                            recipient:
                                crate::characteristics::StaticDamageRecipient::BoundTarget(binding),
                            ..
                        }
                        | TemporaryRuleKind::RedirectNextDamage {
                            from:
                                crate::characteristics::StaticDamageRecipient::BoundTarget(binding),
                            ..
                        } => resolve_bound(*binding),
                        TemporaryRuleKind::TemporaryStatic { ability, .. }
                            if matches!(
                                ability.as_ref(),
                                crate::characteristics::StaticContinuousAbility::DamageRule {
                                    rule: crate::characteristics::StaticDamageRule::ModifyDamage {
                                        recipient:
                                            crate::characteristics::StaticDamageRecipient::TargetPlayerOrPermanent,
                                        ..
                                    },
                                    ..
                                }
                            ) =>
                        {
                            bound_target.or_else(|| {
                                self.resolving_player_identity_at(
                                    crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                                    cursor.as_ref(),
                                )
                                .ok()
                                .map(TargetRef::Player)
                            })
                        }
                        _ => bound_target,
                    };
                    let second_bound_target = match &other {
                        TemporaryRuleKind::RedirectNextDamage {
                            to: crate::characteristics::DamageRedirectTarget::BoundTarget(binding),
                            ..
                        } => resolve_bound(*binding),
                        _ => second_bound_target,
                    };
                    let resolved_players: BTreeSet<SeatId> = match &other {
                        TemporaryRuleKind::PlayerCantGainLife { players }
                        | TemporaryRuleKind::TemporaryPlayerRestriction { players, .. }
                        | TemporaryRuleKind::CantCastSpells { players, .. }
                        | TemporaryRuleKind::CantActivateAbilities { players, .. }
                        | TemporaryRuleKind::TurnedToStone { players }
                        | TemporaryRuleKind::PayCostAnyTimeAsInstant { players, .. }
                        | TemporaryRuleKind::CantPlayLands { players, .. }
                        | TemporaryRuleKind::PlayerGrantKeyword { players, .. }
                        | TemporaryRuleKind::SpellCostModifier { players, .. }
                        | TemporaryRuleKind::CastMaxMoreSpellsThisTurn { players, .. }
                        | TemporaryRuleKind::ExileReplacement {
                            players,
                            trigger: crate::program::TemporaryExileTrigger::SpellResolves,
                            ..
                        }
                        | TemporaryRuleKind::TemporaryStatic {
                            players: Some(players),
                            ..
                        } => self
                            .selection_players(*players, entry.controller(), cursor.as_ref())?
                            .into_iter()
                            .collect(),
                        TemporaryRuleKind::AdditionalLandPlay { player, .. }
                        | TemporaryRuleKind::FilteredFlash { player, .. }
                        | TemporaryRuleKind::ZoneCastPermission { player, .. }
                        | TemporaryRuleKind::IgnoreShroudForPlayer { player, .. }
                        | TemporaryRuleKind::NextSpellModifier { player, .. } => {
                            [self.resolving_player_identity_at(*player, cursor.as_ref())?]
                                .into_iter()
                                .collect()
                        }
                        TemporaryRuleKind::TemporaryStatic { ability, .. } => {
                            if let crate::characteristics::StaticContinuousAbility::EventReplacement {
                                event:
                                    crate::characteristics::ReplaceableEvent::LifeGain {
                                        player: crate::program::AffectedPlayers::One(rp),
                                    }
                                    | crate::characteristics::ReplaceableEvent::LifeLoss {
                                        player: crate::program::AffectedPlayers::One(rp),
                                    },
                                ..
                            } = ability.as_ref()
                            {
                                self.resolving_player_identity_at(*rp, cursor.as_ref())
                                    .into_iter()
                                    .collect()
                            } else {
                                BTreeSet::new()
                            }
                        }
                        _ => BTreeSet::new(),
                    };
                    let resolved_objects = match &other {
                        TemporaryRuleKind::ExileReplacement {
                            subject,
                            trigger:
                                crate::program::TemporaryExileTrigger::LeavesBattlefield
                                | crate::program::TemporaryExileTrigger::Dies,
                            ..
                        } => {
                            let affected: BTreeSet<ObjectId> = match subject.as_deref() {
                                Some(subj) => {
                                    self.effect_group(entry, *subj)?.into_iter().collect()
                                }
                                None => BTreeSet::new(),
                            };
                            if affected.is_empty() {
                                return Ok(());
                            }
                            affected
                        }
                        TemporaryRuleKind::PreventDamageShield {
                            source_is_target: true,
                            ..
                        } if locked_objects.is_some() => {
                            let objs = locked_objects.unwrap_or_default();
                            if objs.is_empty() {
                                return Ok(());
                            }
                            objs
                        }
                        TemporaryRuleKind::PreventDamageShield {
                            source_chosen_object: true,
                            ..
                        }
                        | TemporaryRuleKind::TemporaryStatic {
                            choose_damage_source: true,
                            ..
                        } => BTreeSet::new(),
                        TemporaryRuleKind::RedirectNextDamage { .. } => match bound_target {
                            Some(TargetRef::Object(obj)) => BTreeSet::from([obj]),
                            _ => BTreeSet::new(),
                        },
                        TemporaryRuleKind::ZoneCastPermission {
                            zone: crate::program::SourceZoneFilter::LastMoved,
                            ..
                        }
                        | TemporaryRuleKind::TemporaryPlayerRestriction {
                            kind: crate::program::TempPlayerRestrictionKind::CantPhaseIn,
                            ..
                        } => cursor
                            .as_ref()
                            .map(|c| {
                                c.results
                                    .last_moved_objects
                                    .iter()
                                    .copied()
                                    .collect::<BTreeSet<_>>()
                            })
                            .unwrap_or_default(),
                        TemporaryRuleKind::TemporaryStatic { ability, .. }
                            if matches!(
                                ability.as_ref(),
                                crate::characteristics::StaticContinuousAbility::ManaReplacement {
                                    rule,
                                    ..
                                } if rule.target_object
                            ) =>
                        {
                            match bound_target {
                                Some(TargetRef::Object(obj)) => BTreeSet::from([obj]),
                                _ => BTreeSet::new(),
                            }
                        }
                        TemporaryRuleKind::TemporaryStatic { .. } if locked_objects.is_some() => {
                            let objs = locked_objects.unwrap_or_default();
                            if objs.is_empty() {
                                return Ok(());
                            }
                            objs
                        }
                        TemporaryRuleKind::IgnoreShroudForPlayer { target, .. } => {
                            let affected: BTreeSet<ObjectId> =
                                self.effect_group(entry, **target)?.into_iter().collect();
                            if affected.is_empty() {
                                return Ok(());
                            }
                            affected
                        }
                        _ => BTreeSet::new(),
                    };
                    let mut other = other;
                    if let TemporaryRuleKind::TemporaryPlayerRestriction {
                        kind:
                            crate::program::TempPlayerRestrictionKind::AttackOnlyChosenDirection {
                                direction_binding,
                                ref mut resolved_direction,
                            },
                        ..
                    } = other
                    {
                        let idx = cursor.as_ref().and_then(|c| match c.env.get(direction_binding) {
                            Some(crate::toolbox::ExecValue::OptionIndex(i)) => Some(*i),
                            _ => c.results.chosen_option_index,
                        });
                        *resolved_direction = match idx {
                            Some(0) => Some(super::AttackDirection::Left),
                            Some(1) => Some(super::AttackDirection::Right),
                            _ => None,
                        };
                        if let Some(src) = source_object {
                            self.temporary_rules.retain(|existing| {
                                !(existing.source_object == Some(src)
                                    && matches!(
                                        existing.rule,
                                        TemporaryRuleKind::TemporaryPlayerRestriction {
                                            kind: crate::program::TempPlayerRestrictionKind::AttackOnlyChosenDirection { .. },
                                            ..
                                        }
                                    ))
                            });
                            self.sync_stoned_players();
                        }
                    }
                    if let TemporaryRuleKind::NextSpellModifier {
                        ref mut entry_counters,
                        ..
                    } = other
                    {
                        for (_, amt_expr) in entry_counters.iter_mut() {
                            if !amt_expr.is_world_evaluable()
                                || amt_expr.references_resolving_player(
                                    crate::program::ResolvingPlayer::ActivePlayer,
                                )
                                || amt_expr.references_resolving_player(
                                    crate::program::ResolvingPlayer::DefendingPlayer,
                                )
                            {
                                let resolved =
                                    self.resolve_value_expr(entry.controller(), amt_expr)?;
                                *amt_expr = ValueExpr::Literal(resolved);
                            }
                        }
                    }
                    let spell_cast_baselines =
                        if matches!(other, TemporaryRuleKind::CastMaxMoreSpellsThisTurn { .. }) {
                            resolved_players
                                .iter()
                                .map(|&seat| {
                                    (
                                        seat,
                                        self.characteristics
                                            .spells_cast_this_turn
                                            .get(&seat)
                                            .copied()
                                            .unwrap_or(0),
                                    )
                                })
                                .collect()
                        } else {
                            BTreeMap::new()
                        };
                    if let TemporaryRuleKind::PreventDamageShield {
                        amount: Some(amt_expr),
                        divided: true,
                        ..
                    } = &other
                        && let ValueExpr::Literal(total_val) = amt_expr.as_ref()
                    {
                        let division = match self.payloads.get(&entry.id()) {
                            Some(super::StackPayload::Instructions(bound)) => {
                                bound.target_division.clone()
                            }
                            _ => BTreeMap::new(),
                        };
                        let legal_targets: Vec<(crate::TargetId, TargetRef)> = self
                            .window
                            .target_assessment()
                            .map(|assessment| {
                                assessment
                                    .results()
                                    .iter()
                                    .filter(|r| r.legality == crate::targets::TargetLegality::Legal)
                                    .map(|r| (r.choice.id, r.choice.target))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let count = legal_targets.len();
                        for (tid, tref) in legal_targets {
                            let share = division.get(&tid).cloned().unwrap_or_else(|| if count == 1 {
                                total_val.clone()
                            } else {
                                0.into()
                            });
                            if !share.is_positive() {
                                continue;
                            }
                            let mut per_target_rule = other.clone();
                            if let TemporaryRuleKind::PreventDamageShield {
                                amount, divided, ..
                            } = &mut per_target_rule
                            {
                                *amount = Some(Box::new(ValueExpr::Literal(share)));
                                *divided = false;
                            }
                            let id = self.next_temp_rule_id;
                            self.next_temp_rule_id = self.next_temp_rule_id.saturating_add(1);
                            let timestamp = self.characteristics.allocate_timestamp();
                            self.temporary_rules.push(super::ActiveTemporaryRule {
                                id,
                                controller: entry.controller(),
                                source_object,
                                source_damage: source_damage.clone(),
                                source_entry,
                                rule: per_target_rule,
                                duration: resolved_dur.clone(),
                                resolved_players: resolved_players.clone(),
                                resolved_objects: resolved_objects.clone(),
                                target: Some(tref),
                                second_target: second_bound_target,
                                consumed: false,
                                spell_cast_baselines: BTreeMap::new(),
                                chosen_card_name: None,
                                chosen_damage_sources: None,
                                timestamp,
                            });
                        }
                        return Ok(());
                    }
                    let chosen_card_name = cursor
                        .as_ref()
                        .and_then(|c| c.results.chosen_card_name.clone())
                        .or_else(|| {
                            source_object
                                .and_then(|src| self.characteristics.named_cards.get(&src).cloned())
                        });
                    if matches!(other, TemporaryRuleKind::TemporaryStatic { .. })
                        && let Some(src_id) = source_object
                        && !self.departed_reflexive_sources.contains_key(&src_id)
                        && let Ok(snap) = self.rules_snapshot(None)
                        && let Some(app) = snap.view().appearance(src_id)
                    {
                        self.departed_reflexive_sources.insert(src_id, app);
                    }
                    let chosen_damage_sources = if matches!(
                        other,
                        TemporaryRuleKind::PreventDamageShield {
                            source_chosen_object: true,
                            ..
                        } | TemporaryRuleKind::TemporaryStatic {
                            choose_damage_source: true,
                            ..
                        }
                    ) {
                        let Some(chosen) = self
                            .resolution_cursor_mut()
                            .and_then(|c| c.chosen_damage_source.take())
                        else {
                            return Ok(());
                        };
                        Some(BTreeSet::from([chosen]))
                    } else {
                        None
                    };
                    let mut resolved_objects = resolved_objects;
                    if matches!(
                        other,
                        TemporaryRuleKind::PreventDamageShield {
                            source_chosen_object: true,
                            ..
                        }
                    ) && let Some(sources) = &chosen_damage_sources
                    {
                        for src in sources {
                            if let crate::damage::DamageSourceId::Object(id) = src {
                                resolved_objects.insert(*id);
                            }
                        }
                    }
                    let id = self.next_temp_rule_id;
                    self.next_temp_rule_id = self.next_temp_rule_id.saturating_add(1);
                    let timestamp = self.characteristics.allocate_timestamp();
                    self.temporary_rules.push(super::ActiveTemporaryRule {
                        id,
                        controller: entry.controller(),
                        source_object,
                        source_damage,
                        source_entry,
                        rule: other,
                        duration: resolved_dur,
                        resolved_players,
                        resolved_objects,
                        target: bound_target,
                        second_target: second_bound_target,
                        consumed: false,
                        spell_cast_baselines,
                        chosen_card_name,
                        chosen_damage_sources,
                        timestamp,
                    });
                    self.sync_stoned_players();
                }
            }
        }
        Ok(())
    }

    /// Whether `seat` is currently turned to stone (e.g. `Stone-Cold Basilisk`).
    #[must_use]
    pub fn is_player_stoned(&self, seat: SeatId) -> bool {
        self.temporary_rules.iter().any(|active| {
            matches!(
                active.rule,
                crate::program::TemporaryRuleKind::TurnedToStone { .. }
            ) && active.resolved_players.contains(&seat)
        })
    }

    /// Synchronize `characteristics.stoned_players` from active `TurnedToStone` temporary rules.
    pub(super) fn sync_stoned_players(&mut self) {
        self.characteristics.stoned_players.clear();
        for active in &self.temporary_rules {
            if matches!(
                active.rule,
                crate::program::TemporaryRuleKind::TurnedToStone { .. }
            ) {
                self.characteristics
                    .stoned_players
                    .extend(active.resolved_players.iter().copied());
            }
        }
    }

    /// Whether a player-targeted temporary rule applies to `seat` right now (dynamically
    /// resolving `AffectedPlayers::StonedPlayers` against active `TurnedToStone` rules).
    #[must_use]
    pub(super) fn temporary_rule_applies_to_player(
        &self,
        active: &super::ActiveTemporaryRule,
        seat: SeatId,
    ) -> bool {
        let is_dynamic_stoned = matches!(
            active.rule,
            crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                players: crate::program::AffectedPlayers::StonedPlayers,
                ..
            } | crate::program::TemporaryRuleKind::CantCastSpells {
                players: crate::program::AffectedPlayers::StonedPlayers,
                ..
            } | crate::program::TemporaryRuleKind::CantActivateAbilities {
                players: crate::program::AffectedPlayers::StonedPlayers,
                ..
            }
        );
        if is_dynamic_stoned {
            self.is_player_stoned(seat)
        } else {
            active.resolved_players.contains(&seat)
        }
    }

    /// Whether `source` carries an active `StaticModifierRule::MayActivateAbilitiesFromHand`
    /// permitting `actor` to activate its abilities while it is in a hand (e.g. `X`).
    #[must_use]
    pub(super) fn source_allows_hand_activation(
        &self,
        source: ObjectId,
        actor: SeatId,
        card: &GameObject,
        program: &Program,
    ) -> bool {
        if !matches!(card.zone(), ObjectZone::Hand(_)) {
            return false;
        }
        program
            .continuous
            .as_deref()
            .into_iter()
            .chain(program.additional_battlefield_abilities.iter())
            .any(|ab| {
                let crate::characteristics::StaticContinuousAbility::Modifier {
                    id,
                    rule:
                        crate::characteristics::StaticModifierRule::MayActivateAbilitiesFromHand {
                            owner_only,
                        },
                } = ab
                else {
                    return false;
                };
                if *owner_only && actor != card.owner() {
                    return false;
                }
                program.static_conditions.get(id).is_none_or(|cond| {
                    self.eval_condition_expr_with_source(
                        card.owner(),
                        None,
                        cond,
                        None,
                        Some(source),
                        None,
                    )
                    .unwrap_or(false)
                })
            })
    }

    /// Whether `spell` carries an active `StaticModifierRule::CantCastSource` preventing `actor`
    /// from casting it (e.g. `X`: the opponent holding it in hand can't cast it).
    #[must_use]
    pub(super) fn source_forbids_cast_by(
        &self,
        spell: ObjectId,
        actor: SeatId,
        card: &GameObject,
        program: &Program,
    ) -> bool {
        program
            .continuous
            .as_deref()
            .into_iter()
            .chain(program.additional_battlefield_abilities.iter())
            .any(|ab| {
                let crate::characteristics::StaticContinuousAbility::Modifier {
                    id,
                    rule:
                        crate::characteristics::StaticModifierRule::CantCastSource { holder_only },
                } = ab
                else {
                    return false;
                };
                if *holder_only && !matches!(card.zone(), ObjectZone::Hand(h) if h == actor) {
                    return false;
                }
                program.static_conditions.get(id).is_none_or(|cond| {
                    self.eval_condition_expr_with_source(
                        card.owner(),
                        None,
                        cond,
                        None,
                        Some(spell),
                        None,
                    )
                    .unwrap_or(false)
                })
            })
    }

    pub(super) fn apply_combat_action(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        affected: &[ObjectId],
        kind: crate::program::CombatActionKind,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        use crate::program::CombatActionKind;
        match kind {
            CombatActionKind::MustAttack => {
                for &object in affected {
                    let count = self.creatures_required_to_attack.entry(object).or_default();
                    *count = count
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?;
                }
            }
            CombatActionKind::MustBlock => {
                for &object in affected {
                    let count = self.must_block_this_turn.entry(object).or_default();
                    *count = count
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?;
                }
            }
            CombatActionKind::MustBeBlocked => {
                for &object in affected {
                    let count = self.must_be_blocked_this_turn.entry(object).or_default();
                    *count = count
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?;
                }
            }
            CombatActionKind::Goad => {
                let goader = entry.controller();
                for &object in affected {
                    self.goaded.entry(object).or_default().insert(goader);
                    self.characteristics.goaded_objects.insert(object);
                }
            }
            CombatActionKind::RemoveFromCombat | CombatActionKind::UntapAndRemoveFromCombat => {
                if kind == CombatActionKind::UntapAndRemoveFromCombat {
                    let changing: Vec<ObjectId> = affected
                        .iter()
                        .copied()
                        .filter(|id| {
                            self.window.cards().get(*id).and_then(GameObject::tapped) == Some(true)
                        })
                        .collect();
                    if !changing.is_empty() {
                        let before = self.rules_snapshot(None)?;
                        let occurrences = self.untap_for_effect_with_stun(entry.id(), &changing)?;
                        self.emit_from(
                            crate::occurrence::EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            append,
                            |_, _, _| Ok(occurrences),
                        )?;
                    }
                }
                if let Some(combat) = &mut self.combat {
                    combat.remove_from_combat(|id| affected.contains(&id));
                }
            }
            CombatActionKind::BecomeBlocked => {
                if let Some(combat) = &mut self.combat {
                    for &object in affected {
                        if combat.attacker(object).is_some() {
                            combat.mark_attacker_blocked(object);
                            self.characteristics.was_blocked_this_turn.insert(object);
                        }
                    }
                }
            }
            CombatActionKind::BecomeUnblocked => {
                if let Some(combat) = &mut self.combat {
                    for &object in affected {
                        combat.mark_attacker_unblocked(object);
                    }
                }
            }
            CombatActionKind::PreventCombatDamageByAndTo => {
                for &object in affected {
                    let id = self.next_temp_rule_id;
                    self.next_temp_rule_id = self.next_temp_rule_id.saturating_add(1);
                    let timestamp = self.characteristics.allocate_timestamp();
                    self.temporary_rules.push(super::ActiveTemporaryRule {
                        id,
                        controller: entry.controller(),
                        source_object: Some(object),
                        source_damage: None,
                        source_entry: None,
                        target: None,
                        second_target: None,
                        rule: crate::program::TemporaryRuleKind::temporary_static(
                            crate::characteristics::StaticContinuousAbility::DamageRule {
                                id: crate::characteristics::StaticAbilityId(id),
                                rule: crate::characteristics::StaticDamageRule::PreventSourceCombat,
                            },
                        ),
                        duration: crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                        resolved_players: BTreeSet::new(),
                        resolved_objects: BTreeSet::from([object]),
                        consumed: false,
                        spell_cast_baselines: BTreeMap::new(),
                        chosen_card_name: None,
                        chosen_damage_sources: None,
                        timestamp,
                    });
                }
            }
        }
        Ok(())
    }

    pub(in crate::effects) fn execute_add_mana(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        recipient: SeatId,
        mana_yield: &crate::program::EffectManaYield,
    ) -> Result<StepOutcome, EffectError> {
        use crate::program::EffectManaYield;
        let (inner_yield, retain_until_cleanup) = match mana_yield {
            EffectManaYield::RetainedUntilCleanup(inner) => (inner.as_ref(), true),
            other => (other, false),
        };
        let restriction_spend_rider = |restriction: &crate::mana::ManaRestriction| -> (bool, Option<crate::mana::ManaSpendEffect>) {
            match restriction {
                crate::mana::ManaRestriction::Predicate(pred) => (
                    pred.is_unrestricted_rider_only(),
                    pred.spend_rider
                        .as_ref()
                        .and_then(crate::mana::ManaSpendRider::to_spend_effect),
                ),
                _ => (false, None),
            }
        };
        let resolve_entry_mana_source = |this: &Self| {
            this.execution_bindings(entry.id())
                .and_then(|bindings| bindings.trigger.as_ref())
                .map(|t| t.source.clone())
                .or_else(|| {
                    let sid = match entry.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    }?;
                    this.rules_snapshot(None)
                        .ok()
                        .and_then(|snap| snap.view().appearance(sid))
                })
        };
        let mana_lot_source = retain_until_cleanup
            .then(|| resolve_entry_mana_source(self))
            .flatten();
        let produced: BTreeMap<_, _> = match inner_yield {
            EffectManaYield::RetainedUntilCleanup(_) => {
                return Err(EffectError::InconsistentProgram);
            }
            EffectManaYield::RestrictedChoice {
                colors,
                amount,
                restriction,
            } => {
                let qty = self.resolve_value_expr(entry.controller(), amount)?;
                if !qty.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let color = self
                    .resolution_cursor()
                    .and_then(|cursor| cursor.chosen_effect_color);
                let Some(color) = color else {
                    let frame = EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: recipient,
                        colors: colors.clone(),
                        split: None,
                    });
                    return Ok(StepOutcome::Pending(frame));
                };
                if !colors.contains(&color) {
                    return Err(EffectError::InconsistentProgram);
                }
                self.resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_effect_color = None;
                let (rider_only, rider_effect) = restriction_spend_rider(restriction);
                let rider_source = rider_effect
                    .is_some()
                    .then(|| resolve_entry_mana_source(self))
                    .flatten();
                let before_snapshot = self.rules_snapshot(None)?;
                let player = recipient;
                let prior = self.mana(player, color);
                let after = prior.plus(&qty);
                self.mana.insert((player, color), after.clone());
                if !rider_only {
                    let key = (player, color, restriction.clone());
                    let previous = self
                        .restricted_mana
                        .get(&key)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    self.restricted_mana.insert(key, previous.plus(&qty));
                }
                if let Some(effect) = rider_effect
                    && let Some(source) = rider_source
                {
                    let produced_map: BTreeMap<_, _> = [(color, qty.clone())].into();
                    self.record_mana_lots(source, player, &produced_map, effect)?;
                }
                if let Some(source) = mana_lot_source {
                    let retained: BTreeMap<_, _> = [(color, qty.clone())].into();
                    self.record_mana_lots(
                        source,
                        player,
                        &retained,
                        crate::mana::ManaSpendEffect::RetainUntilCleanup,
                    )?;
                }
                let produced_map: BTreeMap<_, _> = [(color, qty.clone())].into();
                self.record_entry_produced_mana(entry.id(), &produced_map);
                self.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before_snapshot,
                    None,
                    ctx.append,
                    |_, _, _| {
                        Ok(vec![
                            crate::occurrence::RulesOccurrence::ManaAddedByEffect {
                                entry: entry.id(),
                                player,
                                produced: produced_map,
                                before: [(color, prior)].into(),
                                after: [(color, after)].into(),
                            },
                        ])
                    },
                )?;
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            EffectManaYield::RestrictedFixed {
                bundle,
                restriction,
            } => {
                let (rider_only, rider_effect) = restriction_spend_rider(restriction);
                let rider_source = rider_effect
                    .is_some()
                    .then(|| resolve_entry_mana_source(self))
                    .flatten();
                let before_snapshot = self.rules_snapshot(None)?;
                let player = recipient;
                let mut before_map = BTreeMap::new();
                let mut after_map = BTreeMap::new();
                for (&color, amount) in bundle {
                    let prior = self.mana(player, color);
                    let after = prior.plus(amount);
                    self.mana.insert((player, color), after.clone());
                    if !rider_only {
                        let key = (player, color, restriction.clone());
                        let previous = self
                            .restricted_mana
                            .get(&key)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        self.restricted_mana.insert(key, previous.plus(amount));
                    }
                    before_map.insert(color, prior);
                    after_map.insert(color, after);
                }
                if let Some(effect) = rider_effect
                    && let Some(source) = rider_source
                {
                    self.record_mana_lots(source, player, bundle, effect)?;
                }
                if let Some(source) = mana_lot_source {
                    self.record_mana_lots(
                        source,
                        player,
                        bundle,
                        crate::mana::ManaSpendEffect::RetainUntilCleanup,
                    )?;
                }
                self.record_entry_produced_mana(entry.id(), bundle);
                self.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before_snapshot,
                    None,
                    ctx.append,
                    |_, _, _| {
                        Ok(vec![
                            crate::occurrence::RulesOccurrence::ManaAddedByEffect {
                                entry: entry.id(),
                                player,
                                produced: bundle.clone(),
                                before: before_map,
                                after: after_map,
                            },
                        ])
                    },
                )?;
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            EffectManaYield::RestrictedCounted {
                kind,
                amount,
                restriction,
            } => {
                let qty = self.resolve_value_expr(entry.controller(), amount)?;
                if !qty.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let (rider_only, rider_effect) = restriction_spend_rider(restriction);
                let rider_source = rider_effect
                    .is_some()
                    .then(|| resolve_entry_mana_source(self))
                    .flatten();
                let before_snapshot = self.rules_snapshot(None)?;
                let player = recipient;
                let prior = self.mana(player, *kind);
                let after = prior.plus(&qty);
                self.mana.insert((player, *kind), after.clone());
                if !rider_only {
                    let key = (player, *kind, restriction.clone());
                    let previous = self
                        .restricted_mana
                        .get(&key)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    self.restricted_mana.insert(key, previous.plus(&qty));
                }
                if let Some(effect) = rider_effect
                    && let Some(source) = rider_source
                {
                    let produced_map: BTreeMap<_, _> = [(*kind, qty.clone())].into();
                    self.record_mana_lots(source, player, &produced_map, effect)?;
                }
                if let Some(source) = mana_lot_source {
                    let retained: BTreeMap<_, _> = [(*kind, qty.clone())].into();
                    self.record_mana_lots(
                        source,
                        player,
                        &retained,
                        crate::mana::ManaSpendEffect::RetainUntilCleanup,
                    )?;
                }
                let produced_map: BTreeMap<_, _> = [(*kind, qty.clone())].into();
                self.record_entry_produced_mana(entry.id(), &produced_map);
                self.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before_snapshot,
                    None,
                    ctx.append,
                    |_, _, _| {
                        Ok(vec![
                            crate::occurrence::RulesOccurrence::ManaAddedByEffect {
                                entry: entry.id(),
                                player,
                                produced: produced_map,
                                before: [(*kind, prior)].into(),
                                after: [(*kind, after)].into(),
                            },
                        ])
                    },
                )?;
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            EffectManaYield::AnyCombination {
                colors,
                amount,
                restriction,
            } => {
                let any_combo_restriction = restriction.clone();
                let resolved = self
                    .resolve_value_expr(entry.controller(), amount)?
                    .max(0.into());
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let allowed = if colors.is_empty() {
                    mana_domains::colored_mana()
                } else {
                    colors.clone()
                };
                let combined_map: BTreeMap<ManaType, RulesInteger> = if allowed.len() == 1
                    && let Some(&only) = allowed.iter().next()
                {
                    [(only, resolved)].into()
                } else if allowed.len() == 2 {
                    let mut iter = allowed.iter().copied();
                    let (Some(first), Some(second)) = (iter.next(), iter.next()) else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let Some(portion) = self
                        .resolution_cursor_mut()
                        .and_then(|cursor| cursor.chosen_mana_split.take())
                    else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors: allowed,
                                split: Some((first, second, resolved)),
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    let remainder = resolved.minus(&portion);
                    [(first, portion), (second, remainder)]
                        .into_iter()
                        .filter(|(_, amt)| amt.is_positive())
                        .collect()
                } else {
                    let needed = resolved.to_usize().unwrap_or(0);
                    if needed == 0 {
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                    if let Some(color) = self
                        .resolution_cursor_mut()
                        .and_then(|cursor| cursor.chosen_effect_color.take())
                    {
                        if !allowed.contains(&color) {
                            return Err(EffectError::InconsistentProgram);
                        }
                        self.resolution_cursor_mut()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .chosen_distinct_colors
                            .push(color);
                    }
                    let picked = self
                        .resolution_cursor()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_distinct_colors
                        .clone();
                    if picked.len() < needed {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors: allowed,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_distinct_colors
                        .clear();
                    let mut combined: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                    for c in picked {
                        let slot = combined.entry(c).or_insert_with(|| 0.into());
                        *slot = slot.plus(&1.into());
                    }
                    combined
                };
                if let Some(restriction) = any_combo_restriction {
                    let (rider_only, rider_effect) = restriction_spend_rider(&restriction);
                    let rider_source = rider_effect
                        .is_some()
                        .then(|| resolve_entry_mana_source(self))
                        .flatten();
                    let before_snapshot = self.rules_snapshot(None)?;
                    let player = recipient;
                    let mut before_map = BTreeMap::new();
                    let mut after_map = BTreeMap::new();
                    for (&color, qty) in &combined_map {
                        let prior = self.mana(player, color);
                        let after = prior.plus(qty);
                        self.mana.insert((player, color), after.clone());
                        if !rider_only {
                            let key = (player, color, restriction.clone());
                            let previous = self
                                .restricted_mana
                                .get(&key)
                                .cloned()
                                .unwrap_or_else(|| 0.into());
                            self.restricted_mana.insert(key, previous.plus(qty));
                        }
                        before_map.insert(color, prior);
                        after_map.insert(color, after);
                    }
                    if let Some(effect) = rider_effect
                        && let Some(source) = rider_source
                    {
                        self.record_mana_lots(source, player, &combined_map, effect)?;
                    }
                    if let Some(source) = mana_lot_source {
                        self.record_mana_lots(
                            source,
                            player,
                            &combined_map,
                            crate::mana::ManaSpendEffect::RetainUntilCleanup,
                        )?;
                    }
                    self.record_entry_produced_mana(entry.id(), &combined_map);
                    self.emit_from(
                        crate::occurrence::EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before_snapshot,
                        None,
                        ctx.append,
                        |_, _, _| {
                            Ok(vec![
                                crate::occurrence::RulesOccurrence::ManaAddedByEffect {
                                    entry: entry.id(),
                                    player,
                                    produced: combined_map.clone(),
                                    before: before_map.clone(),
                                    after: after_map.clone(),
                                },
                            ])
                        },
                    )?;
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                combined_map
            }
            EffectManaYield::OnePerColorAmong { filter, zone } => {
                let evaluated = self.evaluated_characteristics()?;
                let source_id = resolve_entry_mana_source(self).map(|s| s.object.id());
                let mut present = crate::program::ColorMask::EMPTY;
                let check_obj = |obj_id: ObjectId, present: &mut crate::program::ColorMask| {
                    if let Some(ev) = evaluated.get(obj_id)
                        && self.matches_object_filter(
                            **filter,
                            ev,
                            entry.controller(),
                            source_id,
                            &BTreeSet::new(),
                            &evaluated,
                        )
                    {
                        for &c in &ev.defined.colors {
                            *present = present.union(crate::program::ColorMask::from_color(c));
                        }
                    }
                };
                match zone {
                    crate::program::ValueZone::Battlefield => {
                        for (&id, ev) in &evaluated.objects {
                            if ev.zone == ObjectZone::Battlefield {
                                check_obj(id, &mut present);
                            }
                        }
                    }
                    crate::program::ValueZone::LinkedExile => {
                        if let Some(src) = source_id {
                            for (&id, ev) in &evaluated.objects {
                                if ev.zone == ObjectZone::Exile && self.is_linked_exile_of(src, id)
                                {
                                    check_obj(id, &mut present);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                let mut bundle: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                for (color, mana) in [
                    (crate::characteristics::Color::White, ManaType::White),
                    (crate::characteristics::Color::Blue, ManaType::Blue),
                    (crate::characteristics::Color::Black, ManaType::Black),
                    (crate::characteristics::Color::Red, ManaType::Red),
                    (crate::characteristics::Color::Green, ManaType::Green),
                ] {
                    if present.contains(color) {
                        bundle.insert(mana, 1.into());
                    }
                }
                if bundle.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                bundle
            }
            EffectManaYield::Choice { colors, amount } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let color = self
                    .resolution_cursor()
                    .and_then(|cursor| cursor.chosen_effect_color);
                let Some(color) = color else {
                    let frame = EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: recipient,
                        colors: colors.clone(),
                        split: None,
                    });
                    return Ok(StepOutcome::Pending(frame));
                };
                if !colors.contains(&color) {
                    return Err(EffectError::InconsistentProgram);
                }
                self.resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_effect_color = None;
                [(color, resolved)].into()
            }
            EffectManaYield::ChoiceBundle { options } => {
                let chosen = self
                    .resolution_cursor_mut()
                    .and_then(|cursor| cursor.chosen_option_index.take());
                let Some(idx) = chosen else {
                    let count = u8::try_from(options.len())
                        .map_err(|_| EffectError::InconsistentProgram)?;
                    let labels = options
                        .iter()
                        .map(|bundle| {
                            let mut s = String::from("Add ");
                            for (mana_type, qty) in bundle {
                                let sym = match mana_type {
                                    crate::mana::ManaType::White => "{W}",
                                    crate::mana::ManaType::Blue => "{U}",
                                    crate::mana::ManaType::Black => "{B}",
                                    crate::mana::ManaType::Red => "{R}",
                                    crate::mana::ManaType::Green => "{G}",
                                    crate::mana::ManaType::Colourless => "{C}",
                                };
                                let n = qty.to_usize().unwrap_or(1);
                                for _ in 0..n {
                                    s.push_str(sym);
                                }
                            }
                            s
                        })
                        .collect();
                    let frame = EffectDecision::OptionIndex(OptionIndexFrame {
                        option_objects: Vec::new(),
                        revision: self.revision,
                        origin: OptionOrigin::Resolution {
                            entry: entry.id(),
                            instruction: index,
                        },
                        chooser: recipient,
                        count,
                        labels,
                    });
                    return Ok(StepOutcome::Pending(frame));
                };
                options
                    .get(usize::from(idx))
                    .cloned()
                    .ok_or(EffectError::InconsistentProgram)?
            }
            EffectManaYield::LandProducible { controller, amount } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let cursor = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                let players: BTreeSet<SeatId> = self
                    .selection_players(*controller, recipient, Some(cursor))?
                    .into_iter()
                    .collect();
                let colors = self.land_colors_for_players(&players)?;
                if colors.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if colors.len() == 1
                    && let Some(&only) = colors.iter().next()
                {
                    [(only, resolved)].into()
                } else {
                    let color = self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.chosen_effect_color);
                    let Some(color) = color else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    if !colors.contains(&color) {
                        return Err(EffectError::InconsistentProgram);
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_effect_color = None;
                    [(color, resolved)].into()
                }
            }
            EffectManaYield::FilterProducible {
                filter,
                amount,
                include_colorless,
            } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let source_id = resolve_entry_mana_source(self).map(|s| s.object.id());
                let colors = self.producible_mana_for_filter(
                    entry.controller(),
                    source_id,
                    filter,
                    *include_colorless,
                )?;
                if colors.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if colors.len() == 1
                    && let Some(&only) = colors.iter().next()
                {
                    [(only, resolved)].into()
                } else {
                    let color = self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.chosen_effect_color);
                    let Some(color) = color else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    if !colors.contains(&color) {
                        return Err(EffectError::InconsistentProgram);
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_effect_color = None;
                    [(color, resolved)].into()
                }
            }
            EffectManaYield::ColorAmong {
                filter,
                zone,
                amount,
            } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let evaluated = self.evaluated_characteristics()?;
                let source_id = resolve_entry_mana_source(self).map(|s| s.object.id());
                let mut colors = BTreeSet::new();
                let mut check_obj = |obj_id: ObjectId| {
                    if let Some(ev) = evaluated.get(obj_id)
                        && self.matches_object_filter(
                            **filter,
                            ev,
                            entry.controller(),
                            source_id,
                            &BTreeSet::new(),
                            &evaluated,
                        )
                    {
                        for &c in &ev.defined.colors {
                            let mt = match c {
                                crate::characteristics::Color::White => {
                                    crate::mana::ManaType::White
                                }
                                crate::characteristics::Color::Blue => crate::mana::ManaType::Blue,
                                crate::characteristics::Color::Black => {
                                    crate::mana::ManaType::Black
                                }
                                crate::characteristics::Color::Red => crate::mana::ManaType::Red,
                                crate::characteristics::Color::Green => {
                                    crate::mana::ManaType::Green
                                }
                            };
                            colors.insert(mt);
                        }
                    }
                };
                match zone {
                    crate::program::ValueZone::Battlefield => {
                        for (&id, ev) in &evaluated.objects {
                            if ev.zone == ObjectZone::Battlefield {
                                check_obj(id);
                            }
                        }
                    }
                    crate::program::ValueZone::Graveyard(rp) => {
                        let owner =
                            self.resolving_player_identity_at(*rp, self.resolution_cursor())?;
                        for (&id, ev) in &evaluated.objects {
                            if ev.zone == ObjectZone::Graveyard(owner) {
                                check_obj(id);
                            }
                        }
                    }
                    crate::program::ValueZone::AllGraveyards => {
                        for (&id, ev) in &evaluated.objects {
                            if matches!(ev.zone, ObjectZone::Graveyard(_)) {
                                check_obj(id);
                            }
                        }
                    }
                    crate::program::ValueZone::LinkedExile => {
                        if let Some(src) = source_id {
                            for (&id, ev) in &evaluated.objects {
                                if ev.zone == ObjectZone::Exile && self.is_linked_exile_of(src, id)
                                {
                                    check_obj(id);
                                }
                            }
                        }
                    }
                    crate::program::ValueZone::Exile(rp) => {
                        let owner = match rp {
                            Some(p) => Some(
                                self.resolving_player_identity_at(*p, self.resolution_cursor())?,
                            ),
                            None => None,
                        };
                        for (&id, ev) in &evaluated.objects {
                            if ev.zone == ObjectZone::Exile && owner.is_none_or(|o| ev.owner == o) {
                                check_obj(id);
                            }
                        }
                    }
                    crate::program::ValueZone::Hand(rp) => {
                        let owner =
                            self.resolving_player_identity_at(*rp, self.resolution_cursor())?;
                        for (&id, ev) in &evaluated.objects {
                            if ev.zone == ObjectZone::Hand(owner) {
                                check_obj(id);
                            }
                        }
                    }
                    _ => {}
                }
                if colors.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if colors.len() == 1
                    && let Some(&only) = colors.iter().next()
                {
                    [(only, resolved)].into()
                } else {
                    let color = self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.chosen_effect_color);
                    let Some(color) = color else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    if !colors.contains(&color) {
                        return Err(EffectError::InconsistentProgram);
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_effect_color = None;
                    [(color, resolved)].into()
                }
            }
            EffectManaYield::ColoredManaSymbolsOf(query) => {
                let ids = self.eval_object_query_at(
                    entry.controller(),
                    Some(entry),
                    query,
                    self.resolution_cursor(),
                )?;
                let evaluated = self.evaluated_characteristics()?;
                let mut bundle: BTreeMap<crate::mana::ManaType, RulesInteger> = BTreeMap::new();
                for id in ids {
                    if let Some(card) = evaluated.get(id) {
                        for (&color, count) in &card.defined.colored_mana_symbols {
                            if count.is_positive() {
                                let mt = match color {
                                    crate::characteristics::Color::White => {
                                        crate::mana::ManaType::White
                                    }
                                    crate::characteristics::Color::Blue => {
                                        crate::mana::ManaType::Blue
                                    }
                                    crate::characteristics::Color::Black => {
                                        crate::mana::ManaType::Black
                                    }
                                    crate::characteristics::Color::Red => {
                                        crate::mana::ManaType::Red
                                    }
                                    crate::characteristics::Color::Green => {
                                        crate::mana::ManaType::Green
                                    }
                                };
                                let slot =
                                    bundle.entry(mt).or_insert_with(|| RulesInteger::from(0));
                                *slot = slot.plus(count);
                            }
                        }
                    }
                }
                if bundle.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                bundle
            }
            EffectManaYield::TriggerProducedMana { amount } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let colors = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| {
                        t.causes.members().iter().find_map(|m| match m.related {
                            crate::occurrence::TriggerRelated::ManaSource(id) => Some(id),
                            _ => None,
                        })
                    })
                    .and_then(|id| self.characteristics.last_mana_produced_by_source.get(&id))
                    .cloned()
                    .unwrap_or_default();
                if colors.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if colors.len() == 1
                    && let Some(&only) = colors.iter().next()
                {
                    [(only, resolved)].into()
                } else {
                    let color = self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.chosen_effect_color);
                    let Some(color) = color else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    if !colors.contains(&color) {
                        return Err(EffectError::InconsistentProgram);
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_effect_color = None;
                    [(color, resolved)].into()
                }
            }
            EffectManaYield::CommanderIdentity { amount } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let colors = self.commander_mana_colors(recipient)?;
                if colors.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if colors.len() == 1
                    && let Some(&only) = colors.iter().next()
                {
                    [(only, resolved)].into()
                } else {
                    let color = self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.chosen_effect_color);
                    let Some(color) = color else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    if !colors.contains(&color) {
                        return Err(EffectError::InconsistentProgram);
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_effect_color = None;
                    [(color, resolved)].into()
                }
            }
            EffectManaYield::DraftColorsForCardsNamed { card_name, amount } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let mask = self
                    .characteristics
                    .draft_notes
                    .noted_colors(entry.controller(), card_name);
                let mut colors = BTreeSet::new();
                for (c, mt) in [
                    (crate::characteristics::Color::White, ManaType::White),
                    (crate::characteristics::Color::Blue, ManaType::Blue),
                    (crate::characteristics::Color::Black, ManaType::Black),
                    (crate::characteristics::Color::Red, ManaType::Red),
                    (crate::characteristics::Color::Green, ManaType::Green),
                ] {
                    if mask.contains(c) {
                        colors.insert(mt);
                    }
                }
                if colors.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if colors.len() == 1
                    && let Some(&only) = colors.iter().next()
                {
                    [(only, resolved)].into()
                } else {
                    let color = self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.chosen_effect_color);
                    let Some(color) = color else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    if !colors.contains(&color) {
                        return Err(EffectError::InconsistentProgram);
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_effect_color = None;
                    [(color, resolved)].into()
                }
            }
            EffectManaYield::SourceCircledColors { amount } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let mask = resolve_entry_mana_source(self)
                    .and_then(|src| self.window.cards().get(src.object.id()))
                    .and_then(|card| card.card_id())
                    .map(|cid| self.characteristics.draft_notes.circled_colors(cid))
                    .unwrap_or(crate::program::ColorMask::EMPTY);
                let mut colors = BTreeSet::new();
                for (c, mt) in [
                    (crate::characteristics::Color::White, ManaType::White),
                    (crate::characteristics::Color::Blue, ManaType::Blue),
                    (crate::characteristics::Color::Black, ManaType::Black),
                    (crate::characteristics::Color::Red, ManaType::Red),
                    (crate::characteristics::Color::Green, ManaType::Green),
                ] {
                    if mask.contains(c) {
                        colors.insert(mt);
                    }
                }
                if colors.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if colors.len() == 1
                    && let Some(&only) = colors.iter().next()
                {
                    [(only, resolved)].into()
                } else {
                    let color = self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.chosen_effect_color);
                    let Some(color) = color else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    if !colors.contains(&color) {
                        return Err(EffectError::InconsistentProgram);
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_effect_color = None;
                    [(color, resolved)].into()
                }
            }
            EffectManaYield::SourceChosenColor {
                amount,
                restriction,
            } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                let source_id = match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                };
                let chosen = source_id
                    .and_then(|id| self.entry_color_choices.get(&id).copied())
                    .or_else(|| self.resolution_cursor().and_then(|c| c.chosen_effect_color));
                if !resolved.is_positive() || chosen.is_none() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let Some(color) = chosen else {
                    return Err(EffectError::InconsistentProgram);
                };
                if let Some(restriction) = restriction {
                    let (rider_only, rider_effect) = restriction_spend_rider(restriction);
                    let rider_source = rider_effect
                        .is_some()
                        .then(|| resolve_entry_mana_source(self))
                        .flatten();
                    let before_snapshot = self.rules_snapshot(None)?;
                    let player = recipient;
                    let prior = self.mana(player, color);
                    let after = prior.plus(&resolved);
                    self.mana.insert((player, color), after.clone());
                    if !rider_only {
                        let key = (player, color, restriction.clone());
                        let previous = self
                            .restricted_mana
                            .get(&key)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        self.restricted_mana.insert(key, previous.plus(&resolved));
                    }
                    if let Some(effect) = rider_effect
                        && let Some(source) = rider_source
                    {
                        let produced_map: BTreeMap<_, _> = [(color, resolved.clone())].into();
                        self.record_mana_lots(source, player, &produced_map, effect)?;
                    }
                    if let Some(source) = mana_lot_source {
                        let retained: BTreeMap<_, _> = [(color, resolved.clone())].into();
                        self.record_mana_lots(
                            source,
                            player,
                            &retained,
                            crate::mana::ManaSpendEffect::RetainUntilCleanup,
                        )?;
                    }
                    let produced_map: BTreeMap<_, _> = [(color, resolved.clone())].into();
                    self.record_entry_produced_mana(entry.id(), &produced_map);
                    self.emit_from(
                        crate::occurrence::EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before_snapshot,
                        None,
                        ctx.append,
                        |_, _, _| {
                            Ok(vec![
                                crate::occurrence::RulesOccurrence::ManaAddedByEffect {
                                    entry: entry.id(),
                                    player,
                                    produced: produced_map,
                                    before: [(color, prior)].into(),
                                    after: [(color, after)].into(),
                                },
                            ])
                        },
                    )?;
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                [(color, resolved)].into()
            }
            EffectManaYield::DistinctColors { amount } => {
                let resolved = self
                    .resolve_value_expr(entry.controller(), amount)?
                    .max(0.into())
                    .min(5.into());
                let needed = resolved.to_usize().unwrap_or(0);
                if needed == 0 {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if let Some(color) = self
                    .resolution_cursor_mut()
                    .and_then(|cursor| cursor.chosen_effect_color.take())
                {
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_distinct_colors
                        .push(color);
                }
                let picked = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_distinct_colors
                    .clone();
                if picked.len() < needed {
                    let remaining: BTreeSet<ManaType> = mana_domains::colored_mana()
                        .into_iter()
                        .filter(|c| !picked.contains(c))
                        .collect();
                    let frame = EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: recipient,
                        colors: remaining,
                        split: None,
                    });
                    return Ok(StepOutcome::Pending(frame));
                }
                self.resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_distinct_colors
                    .clear();
                picked.into_iter().map(|c| (c, 1.into())).collect()
            }
            EffectManaYield::DistinctColorsEach {
                count_per_color,
                num_colors,
                restriction,
            } => {
                let per_color = self
                    .resolve_value_expr(entry.controller(), count_per_color)?
                    .max(0.into());
                let needed = usize::from(*num_colors).min(5);
                if needed == 0 || !per_color.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if let Some(color) = self
                    .resolution_cursor_mut()
                    .and_then(|cursor| cursor.chosen_effect_color.take())
                {
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_distinct_colors
                        .push(color);
                }
                let picked = self
                    .resolution_cursor()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_distinct_colors
                    .clone();
                if picked.len() < needed {
                    let remaining: BTreeSet<ManaType> = mana_domains::colored_mana()
                        .into_iter()
                        .filter(|c| !picked.contains(c))
                        .collect();
                    let frame = EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: recipient,
                        colors: remaining,
                        split: None,
                    });
                    return Ok(StepOutcome::Pending(frame));
                }
                self.resolution_cursor_mut()
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .chosen_distinct_colors
                    .clear();
                let bundle: BTreeMap<ManaType, RulesInteger> =
                    picked.into_iter().map(|c| (c, per_color.clone())).collect();
                if let Some(r) = restriction {
                    for (&color, qty) in &bundle {
                        let key = (recipient, color, r.clone());
                        let previous = self
                            .restricted_mana
                            .get(&key)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        self.restricted_mana.insert(key, previous.plus(qty));
                    }
                }
                bundle
            }
            EffectManaYield::AnyCombinationOfLastMovedColors {
                amount,
                restriction,
            } => {
                let resolved = self
                    .resolve_value_expr(entry.controller(), amount)?
                    .max(0.into());
                let needed = resolved.to_usize().unwrap_or(0);
                let evaluated = self.evaluated_characteristics()?;
                let mut allowed = BTreeSet::new();
                if let Some(obj_id) = self
                    .resolution_cursor()
                    .and_then(|c| c.results.revealed_top_card)
                    && let Some(view) = evaluated.get(obj_id)
                {
                    for &c in &view.current_colors {
                        allowed.insert(match c {
                            crate::characteristics::Color::White => ManaType::White,
                            crate::characteristics::Color::Blue => ManaType::Blue,
                            crate::characteristics::Color::Black => ManaType::Black,
                            crate::characteristics::Color::Red => ManaType::Red,
                            crate::characteristics::Color::Green => ManaType::Green,
                        });
                    }
                }
                if needed == 0 || allowed.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let bundle: BTreeMap<ManaType, RulesInteger> = if allowed.len() == 1
                    && let Some(&only) = allowed.iter().next()
                {
                    [(only, resolved)].into()
                } else {
                    if let Some(color) = self
                        .resolution_cursor_mut()
                        .and_then(|cursor| cursor.chosen_effect_color.take())
                    {
                        if !allowed.contains(&color) {
                            return Err(EffectError::InconsistentProgram);
                        }
                        self.resolution_cursor_mut()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .chosen_distinct_colors
                            .push(color);
                    }
                    let picked = self
                        .resolution_cursor()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_distinct_colors
                        .clone();
                    if picked.len() < needed {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: recipient,
                                colors: allowed,
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    }
                    self.resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .chosen_distinct_colors
                        .clear();
                    let mut combined: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                    for c in picked {
                        let slot = combined.entry(c).or_insert_with(|| 0.into());
                        *slot = slot.plus(&1.into());
                    }
                    combined
                };
                if let Some(r) = restriction {
                    for (&color, qty) in &bundle {
                        let key = (recipient, color, r.clone());
                        let previous = self
                            .restricted_mana
                            .get(&key)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        self.restricted_mana.insert(key, previous.plus(qty));
                    }
                }
                bundle
            }
            EffectManaYield::RetainedUntilEndOfCombat {
                kind,
                amount,
                firebend,
            } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    if *firebend {
                        let before_firebend = self.rules_snapshot(None)?;
                        self.emit_from(
                            crate::occurrence::EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before_firebend,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![
                                    crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                                        player: recipient,
                                        action: crate::program::PlayerTriggerAction::Firebended,
                                    },
                                ])
                            },
                        )?;
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let produced: BTreeMap<_, _> = [(*kind, resolved)].into();
                let source = self
                    .execution_bindings(entry.id())
                    .and_then(|bindings| bindings.trigger.as_ref())
                    .map(|t| t.source.clone())
                    .or_else(|| {
                        let sid = match entry.kind() {
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            StackKind::CardSpell(id) => Some(*id),
                            _ => None,
                        }?;
                        self.rules_snapshot(None)
                            .ok()
                            .and_then(|snap| snap.view().appearance(sid))
                    });
                if let Some(source) = source {
                    self.record_mana_lots(
                        source,
                        recipient,
                        &produced,
                        crate::mana::ManaSpendEffect::RetainUntilEndOfCombat,
                    )?;
                }
                produced
            }
            EffectManaYield::CombatDamageUntilCleanup(kind) => {
                let damage = self.resolve_value_expr(
                    entry.controller(),
                    &ValueExpr::event(EventValueKind::CombatDamageToPlayer),
                )?;
                let source = self
                    .execution_bindings(entry.id())
                    .and_then(|bindings| bindings.trigger.as_ref())
                    .ok_or(EffectError::InconsistentProgram)?
                    .source
                    .clone();
                let produced = [(*kind, damage)].into();
                self.record_mana_lots(
                    source,
                    recipient,
                    &produced,
                    crate::mana::ManaSpendEffect::RetainUntilCleanup,
                )?;
                produced
            }
            EffectManaYield::Counted { kind, amount } => {
                let resolved = self.resolve_value_expr(entry.controller(), amount)?;
                if !resolved.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                [(*kind, resolved)].into()
            }
            EffectManaYield::Split {
                first,
                second,
                amount,
            } => {
                let total = self.resolve_value_expr(entry.controller(), amount)?;
                if !total.is_positive() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let Some(portion) = self
                    .resolution_cursor_mut()
                    .and_then(|cursor| cursor.chosen_mana_split.take())
                else {
                    let frame = EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: recipient,
                        colors: [*first, *second].into(),
                        split: Some((*first, *second, total)),
                    });
                    return Ok(StepOutcome::Pending(frame));
                };
                let remainder = total.minus(&portion);
                [(*first, portion), (*second, remainder)]
                    .into_iter()
                    .filter(|(_, amount)| amount.is_positive())
                    .collect()
            }
            EffectManaYield::LastNotedMana {
                include_amount,
                restriction,
            } => {
                let mut produced = BTreeMap::new();
                if let Some(src_app) = resolve_entry_mana_source(self) {
                    let src = src_app.object.id();
                    const SLOTS: [(&str, ManaType); 6] = [
                        ("noted_mana_W", ManaType::White),
                        ("noted_mana_U", ManaType::Blue),
                        ("noted_mana_B", ManaType::Black),
                        ("noted_mana_R", ManaType::Red),
                        ("noted_mana_G", ManaType::Green),
                        ("noted_mana_C", ManaType::Colourless),
                    ];
                    for (name, mt) in SLOTS {
                        let amt =
                            self.state_tracks
                                .int_or_zero(&crate::toolbox::StateTrackKey::Object(
                                    src,
                                    name.to_owned(),
                                ));
                        if amt.is_positive() {
                            if *include_amount {
                                produced.insert(mt, amt);
                            } else {
                                produced.insert(mt, 1.into());
                                break;
                            }
                        }
                    }
                    if let Some(res) = restriction
                        && !produced.is_empty()
                    {
                        let mut resolved_res = res.clone();
                        if let crate::mana::ManaRestriction::Predicate(pred) = &mut resolved_res
                            && pred.only_last_exiled_with_source
                        {
                            pred.only_last_exiled_with_source = false;
                            pred.only_specific_card = self
                                .characteristics
                                .linked_exiles
                                .get(&src)
                                .and_then(|v| v.last().copied())
                                .and_then(|oid| self.window.cards().get(oid))
                                .and_then(|o| o.card_id());
                            pred.canonicalize();
                        }
                        for (&color, qty) in &produced {
                            let key = (recipient, color, resolved_res.clone());
                            let previous = self
                                .restricted_mana
                                .get(&key)
                                .cloned()
                                .unwrap_or_else(|| 0.into());
                            self.restricted_mana.insert(key, previous.plus(qty));
                        }
                    }
                }
                produced
            }
            EffectManaYield::Fixed(produced) => produced.clone(),
            EffectManaYield::HalfFixed(halves) => {
                let mut whole: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                for (&mt, amt) in halves {
                    if !amt.is_positive() {
                        continue;
                    }
                    let slot = self
                        .floating_mana
                        .half_mana
                        .entry((recipient, mt))
                        .or_insert_with(|| 0.into());
                    *slot = slot.plus(amt);
                    while *slot >= 2.into() {
                        *slot = slot.minus(&2.into());
                        let w = whole.entry(mt).or_insert_with(|| 0.into());
                        *w = w.plus(&1.into());
                    }
                    if !slot.is_positive() {
                        self.floating_mana.half_mana.remove(&(recipient, mt));
                    }
                }
                whole
            }
            EffectManaYield::InfiniteColorless => {
                self.floating_mana.infinite_colorless.insert(recipient);
                BTreeMap::new()
            }
            EffectManaYield::ObjectManaCost(query) => {
                let mut produced = BTreeMap::new();
                let ids = self.eval_object_query_at(
                    entry.controller(),
                    Some(entry),
                    query,
                    self.resolution_cursor(),
                )?;
                if let Some(cost) = ids
                    .first()
                    .and_then(|&id| self.copiable_program(id))
                    .and_then(|prog| prog.printed_mana_cost())
                {
                    if cost.generic.is_positive() {
                        produced.insert(ManaType::Colourless, cost.generic.clone());
                    }
                    for (&mt, amt) in &cost.required {
                        if amt.is_positive() {
                            let slot = produced.entry(mt).or_insert_with(|| 0.into());
                            *slot = slot.plus(amt);
                        }
                    }
                }
                produced
            }
        };
        let before_snapshot = self.rules_snapshot(None)?;
        let produced = if produced.is_empty() {
            produced
        } else {
            let source_id = resolve_entry_mana_source(self)
                .map(|s| s.object.id())
                .unwrap_or(ObjectId::SENTINEL);
            self.apply_mana_production_replacements(
                &before_snapshot.view().evaluated,
                source_id,
                None,
                entry.controller(),
                false,
                produced,
            )
        };
        if let Some(source) = mana_lot_source
            && !produced.is_empty()
        {
            self.record_mana_lots(
                source,
                recipient,
                &produced,
                crate::mana::ManaSpendEffect::RetainUntilCleanup,
            )?;
        }
        let player = recipient;
        let all_players_add = self.has_all_players_add_mana(&before_snapshot.view().evaluated);
        let before: BTreeMap<_, _> = produced
            .keys()
            .map(|kind| (*kind, self.mana(player, *kind)))
            .collect();
        for (kind, amount) in &produced {
            let current = self.mana(player, *kind);
            self.mana.insert((player, *kind), current.plus(amount));
        }
        if all_players_add {
            let other_seats: Vec<SeatId> = self
                .window
                .participants()
                .iter()
                .copied()
                .filter(|&s| s != player)
                .collect();
            for other in other_seats {
                for (kind, amount) in &produced {
                    let current = self.mana(other, *kind);
                    self.mana.insert((other, *kind), current.plus(amount));
                }
            }
        }
        let after: BTreeMap<_, _> = produced
            .keys()
            .map(|kind| (*kind, self.mana(player, *kind)))
            .collect();
        let emit_firebended = matches!(
            inner_yield,
            EffectManaYield::RetainedUntilEndOfCombat { firebend: true, .. }
        );
        self.record_entry_produced_mana(entry.id(), &produced);
        self.emit_from(
            crate::occurrence::EventCause::Instruction {
                entry: entry.id(),
                instruction: index,
            },
            &before_snapshot,
            None,
            ctx.append,
            |_, _, _| {
                let mut occs = vec![crate::occurrence::RulesOccurrence::ManaAddedByEffect {
                    entry: entry.id(),
                    player,
                    produced,
                    before,
                    after,
                }];
                if emit_firebended {
                    occs.push(crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                        player,
                        action: crate::program::PlayerTriggerAction::Firebended,
                    });
                }
                Ok(occs)
            },
        )?;
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    fn splice_before_current_op(
        &mut self,
        entry_id: StackEntryId,
        index: usize,
        ops: &[Instruction],
    ) -> Result<(), EffectError> {
        if ops.is_empty() {
            return Ok(());
        }
        let inserted = ops.len();
        let base = isize::try_from(index).map_err(|_| EffectError::InconsistentProgram)?;
        let mut spliced = Vec::with_capacity(inserted);
        for op in ops {
            let mut cloned = op.clone();
            cloned.shift_jumps(base, 0);
            spliced.push(cloned);
        }
        let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry_id) else {
            return Err(EffectError::InconsistentProgram);
        };
        payload.snapshot_body_before_splice();
        let delta = isize::try_from(inserted).map_err(|_| EffectError::InconsistentProgram)?;
        for op in &mut payload.body.instructions {
            op.shift_jumps(delta, index);
        }
        payload.body.instructions.splice(index..index, spliced);
        for mode in &mut payload.modes {
            mode.shift_for_splice(index, inserted + 1);
        }
        Ok(())
    }

    pub(super) fn splice_replacing_current_op(
        &mut self,
        entry_id: StackEntryId,
        index: usize,
        ops: &[Instruction],
    ) -> Result<(), EffectError> {
        let inserted = ops.len();
        let base = isize::try_from(index).map_err(|_| EffectError::InconsistentProgram)?;
        let mut spliced = Vec::with_capacity(inserted);
        for op in ops {
            let mut cloned = op.clone();
            cloned.shift_jumps(base, 0);
            spliced.push(cloned);
        }
        let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry_id) else {
            return Err(EffectError::InconsistentProgram);
        };
        payload.snapshot_body_before_splice();
        let delta = isize::try_from(inserted).map_err(|_| EffectError::InconsistentProgram)? - 1;
        for op in &mut payload.body.instructions {
            op.shift_jumps(delta, index + 1);
        }
        payload.body.instructions.splice(index..=index, spliced);
        for mode in &mut payload.modes {
            mode.shift_for_splice(index, inserted);
        }
        Ok(())
    }

    pub(super) fn remove_counters_from_objects(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        index: usize,
        objects: &[ObjectId],
        kind: Option<CounterKind>,
        amount: Option<&ValueExpr>,
        append: &mut RulesJournal,
    ) -> Result<RulesInteger, EffectError> {
        let per_object_cap = match amount {
            Some(expr) => {
                let cap = self.resolve_value_expr(entry.controller(), expr)?;
                if !cap.is_positive() {
                    return Ok(0.into());
                }
                Some(cap)
            }
            None => None,
        };
        let before_snapshot = self.rules_snapshot(None)?;
        let mut total_removed = RulesInteger::from(0);
        let mut occurrences = Vec::new();
        for &object in objects {
            if !self
                .window
                .cards()
                .get(object)
                .is_some_and(|c| matches!(c.zone(), ObjectZone::Battlefield | ObjectZone::Exile))
            {
                continue;
            }
            let kinds: Vec<CounterKind> = match kind {
                Some(ck) => vec![ck],
                None => self
                    .characteristics
                    .present_permanent_counter_kinds(object)
                    .into_iter()
                    .collect(),
            };
            let mut remaining = per_object_cap.clone();
            for ck in kinds {
                if remaining.as_ref().is_some_and(|r| !r.is_positive()) {
                    break;
                }
                if self.permanent_counter_removal_prevented(
                    &before_snapshot.view().evaluated,
                    object,
                    ck,
                ) {
                    continue;
                }
                let current_count = self.counters_of_kind(object, ck);
                if !current_count.is_positive() {
                    continue;
                }
                let to_remove = match &remaining {
                    Some(r) if r < &current_count => r.clone(),
                    _ => current_count.clone(),
                };
                if !to_remove.is_positive() {
                    continue;
                }
                if let Some(src) = self.entry_source_object(Some(entry)) {
                    self.characteristics
                        .record_counter_removed_by_source(src, ck, object);
                }
                match ck {
                    CounterKind::PlusOne | CounterKind::MinusOne => {
                        let before = self.characteristics.counters(object);
                        let delta = crate::characteristics::PowerToughnessCounters {
                            plus_one: if ck == CounterKind::PlusOne {
                                to_remove.clone()
                            } else {
                                0.into()
                            },
                            minus_one: if ck == CounterKind::MinusOne {
                                to_remove.clone()
                            } else {
                                0.into()
                            },
                        };
                        let after = self
                            .characteristics
                            .take_power_toughness_counters(object, &delta)
                            .map_err(|_| EffectError::InconsistentProgram)?;
                        occurrences.push(
                            crate::occurrence::RulesOccurrence::PermanentCounterChanged {
                                object,
                                kind: ck,
                                before: if ck == CounterKind::PlusOne {
                                    before.plus_one
                                } else {
                                    before.minus_one
                                },
                                after: if ck == CounterKind::PlusOne {
                                    after.plus_one
                                } else {
                                    after.minus_one
                                },
                            },
                        );
                    }
                    other => {
                        let after = current_count.minus(&to_remove);
                        if let Some(map) = self.characteristics.named_permanent_counters_mut(other)
                        {
                            if after.is_positive() {
                                map.insert(object, after.clone());
                            } else {
                                map.remove(&object);
                                if other.keyword_counter_ability().is_some() {
                                    self.characteristics
                                        .clear_keyword_counter_grant(object, other);
                                }
                            }
                            occurrences.push(match other {
                                CounterKind::Loyalty => {
                                    crate::occurrence::RulesOccurrence::LoyaltyCountersChanged {
                                        object,
                                        before: current_count,
                                        after,
                                    }
                                }
                                CounterKind::Time => {
                                    crate::occurrence::RulesOccurrence::TimeCounterRemoved {
                                        object,
                                        before: current_count,
                                        after,
                                    }
                                }
                                CounterKind::Fade => {
                                    crate::occurrence::RulesOccurrence::FadeCounterRemoved {
                                        object,
                                        before: current_count,
                                        after,
                                    }
                                }
                                _ => crate::occurrence::RulesOccurrence::PermanentCounterChanged {
                                    object,
                                    kind: other,
                                    before: current_count,
                                    after,
                                },
                            });
                        }
                    }
                }
                total_removed = total_removed.plus(&to_remove);
                if let Some(r) = &mut remaining {
                    *r = r.minus(&to_remove);
                }
            }
        }
        if !occurrences.is_empty() {
            self.emit_from(
                crate::occurrence::EventCause::Instruction {
                    entry: entry.id(),
                    instruction: index,
                },
                &before_snapshot,
                None,
                append,
                |_, _, _| Ok(occurrences),
            )?;
        }
        Ok(total_removed)
    }

    pub fn player_cant_search_libraries(&self, player: SeatId) -> Result<bool, EffectError> {
        self.player_cant_search_libraries_from(player, None)
    }

    pub fn player_cant_search_libraries_from(
        &self,
        player: SeatId,
        effect_controller: Option<SeatId>,
    ) -> Result<bool, EffectError> {
        let relation_matches = |relation: crate::program::PlayerRelation,
                                controller: SeatId|
         -> Result<bool, EffectError> {
            Ok(match relation {
                crate::program::PlayerRelation::Controller => player == controller,
                crate::program::PlayerRelation::Opponent => {
                    self.opponents_of(controller)?.contains(&player)
                }
                crate::program::PlayerRelation::OtherPlayer => player != controller,
                crate::program::PlayerRelation::AnyParticipant => true,
            })
        };
        let evaluated = self.evaluated_characteristics()?;
        for active in &self.temporary_rules {
            if let Some(ability) = self.active_temporary_static(active, &evaluated)
                && let crate::characteristics::StaticContinuousAbility::Restriction {
                    rule: crate::characteristics::StaticRestriction::PlayersCantSearchLibraries(rel),
                    ..
                } = ability
                && relation_matches(*rel, active.controller)?
            {
                return Ok(true);
            }
        }
        for source in evaluated
            .objects
            .values()
            .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
        {
            let Some(controller) = source.controller else {
                continue;
            };
            if Self::permanent_has_restriction(source, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::PlayersCantSearchLibraries(rel)
                        if relation_matches(*rel, controller).unwrap_or(false)
                )
            }) {
                return Ok(true);
            }
            if effect_controller == Some(player)
                && relation_matches(crate::program::PlayerRelation::Opponent, controller)?
                && source.has_battlefield_rule(|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::OpponentEffectProhibition {
                            kind: crate::characteristics::OpponentEffectProhibitionKind::SearchOwnLibrary,
                            ..
                        }
                    )
                })
            {
                return Ok(true);
            }
            for rule in source.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::IgnorableStatic {
                    id,
                    inner,
                    ..
                } = rule
                    && !self
                        .ignored_statics_this_turn
                        .contains(&(player, source.object, *id))
                    && inner.iter().any(|sub| {
                        matches!(
                            sub,
                            crate::characteristics::StaticContinuousAbility::Restriction {
                                rule: crate::characteristics::StaticRestriction::PlayersCantSearchLibraries(rel),
                                ..
                            } if relation_matches(*rel, controller).unwrap_or(false)
                        )
                    })
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Pay the cost of an `IgnorableStatic` ability on `source` so `actor` ignores it until cleanup (CR 116.2e).
    pub fn pay_to_ignore_static(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability_id: crate::characteristics::StaticAbilityId,
        payment: Option<&ManaPayment>,
        turn: Option<&TurnScheduler>,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let evaluated = self.evaluated_characteristics()?;
        let perm = evaluated.get(source).ok_or(EffectError::UnknownObject)?;
        if perm.zone != ObjectZone::Battlefield {
            return Err(EffectError::NotAbilitySource);
        }
        let perm_ctrl = perm.controller.ok_or(EffectError::NotAbilitySource)?;
        let (payer, cost) = perm
            .active_battlefield_rules()
            .find_map(|rule| match rule {
                crate::characteristics::StaticContinuousAbility::IgnorableStatic {
                    id,
                    payer,
                    cost,
                    ..
                } if *id == ability_id => Some((*payer, cost.as_ref().clone())),
                _ => None,
            })
            .ok_or(EffectError::UnknownActivatedAbility)?;
        let payer_ok = match payer {
            crate::program::PlayerRelation::Controller => actor == perm_ctrl,
            crate::program::PlayerRelation::Opponent => self
                .opponents_of(perm_ctrl)
                .is_ok_and(|opps| opps.contains(&actor)),
            crate::program::PlayerRelation::OtherPlayer => actor != perm_ctrl,
            crate::program::PlayerRelation::AnyParticipant => true,
        };
        if !payer_ok {
            return Err(EffectError::InvalidCastResource);
        }
        let mut next = self.clone();
        next.revision = revision;
        let mut append = RulesJournal::default();
        match &cost {
            crate::activated::ExtraActivationCost::PayMana(mana_cost) => {
                let spend_policy = self.general_mana_spend_policy(actor);
                let spend = self.prepare_mana_payment_with_policy(
                    mana_cost,
                    &spend_policy,
                    payment,
                    actor,
                )?;
                next.spend_mana_lots(actor, &spend, &[], payment.map(|p| &p.from_lots))?;
                next.debit_mana(actor, &spend);
            }
            crate::activated::ExtraActivationCost::SacrificePermanent { filter, count, .. } => {
                let needed = count.map_or(1, |n| usize::from(n.get()));
                let excluded = BTreeSet::new();
                let matching: Vec<ObjectId> = evaluated
                    .objects
                    .values()
                    .filter(|view| {
                        view.zone == ObjectZone::Battlefield
                            && view.controller == Some(actor)
                            && !view.cannot_be_sacrificed
                            && self.matches_object_filter(
                                *filter,
                                view,
                                actor,
                                Some(source),
                                &excluded,
                                &evaluated,
                            )
                    })
                    .map(|view| view.object)
                    .take(needed)
                    .collect();
                if matching.len() < needed {
                    return Err(EffectError::InvalidCastResource);
                }
                let moves: Vec<_> = matching
                    .iter()
                    .map(|&id| (id, crate::object_identity::ObjectDestination::Graveyard))
                    .collect();
                let before = next.rules_snapshot(turn)?;
                let (window, movements) = next.window.record_linked_return_moves(&moves)?;
                next.window = window;
                let cause = crate::occurrence::EventCause::TurnFaceUp {
                    actor,
                    source,
                    payment: ManaPayment::default(),
                };
                next.emit_from(cause, &before, turn, &mut append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|mv| {
                            zone_occurrence_at(
                                old,
                                cur,
                                mv,
                                crate::occurrence::ZoneReason::SacrificeCost,
                                ctrls,
                            )
                        })
                        .collect()
                })?;
            }
            crate::activated::ExtraActivationCost::ExileObjects {
                zone: crate::activated::CostExileZone::Graveyard,
                filter,
                count,
                ..
            } => {
                let needed = count.map_or(1, |n| usize::from(n.get()));
                let excluded = BTreeSet::new();
                let matching: Vec<ObjectId> = evaluated
                    .objects
                    .values()
                    .filter(|view| {
                        view.zone == ObjectZone::Graveyard(actor)
                            && self.matches_object_filter(
                                *filter,
                                view,
                                actor,
                                Some(source),
                                &excluded,
                                &evaluated,
                            )
                    })
                    .map(|view| view.object)
                    .take(needed)
                    .collect();
                if matching.len() < needed {
                    return Err(EffectError::InvalidCastResource);
                }
                let moves: Vec<_> = matching
                    .iter()
                    .map(|&id| (id, crate::object_identity::ObjectDestination::Exile))
                    .collect();
                let before = next.rules_snapshot(turn)?;
                let (window, movements) = next.window.record_linked_return_moves(&moves)?;
                next.window = window;
                let cause = crate::occurrence::EventCause::TurnFaceUp {
                    actor,
                    source,
                    payment: ManaPayment::default(),
                };
                next.emit_from(cause, &before, turn, &mut append, |old, cur, ctrls| {
                    movements
                        .iter()
                        .map(|mv| {
                            zone_occurrence_at(
                                old,
                                cur,
                                mv,
                                crate::occurrence::ZoneReason::ExileCost,
                                ctrls,
                            )
                        })
                        .collect()
                })?;
            }
            _ => return Err(EffectError::InvalidCastResource),
        }
        next.ignored_statics_this_turn
            .insert((actor, source, ability_id));
        if matches!(
            next.window.phase(),
            crate::stack_window::WindowPhase::Priority(crate::priority::PriorityPhase::Ready {
                holder
            }) if holder == actor
        ) {
            next.window = next
                .window
                .record_mana_action(next.window.revision(), actor)?;
        }
        Ok(RulesTransition::new(next, (), append))
    }
}

fn substitute_chosen_x_in_expr(expr: &mut ValueExpr, resolved_x: &RulesInteger) {
    match expr {
        ValueExpr::EventValue(crate::program::EventValueKind::ChosenX) => {
            *expr = ValueExpr::Literal(resolved_x.clone());
        }
        ValueExpr::Scale { expr: inner, .. } | ValueExpr::UnaryMath { expr: inner, .. } => {
            substitute_chosen_x_in_expr(inner, resolved_x);
        }
        ValueExpr::Add(left, right) | ValueExpr::Sub(left, right) | ValueExpr::Mul(left, right) => {
            substitute_chosen_x_in_expr(left, resolved_x);
            substitute_chosen_x_in_expr(right, resolved_x);
        }
        ValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            substitute_chosen_x_in_expr(left, resolved_x);
            substitute_chosen_x_in_expr(right, resolved_x);
            substitute_chosen_x_in_expr(then_value, resolved_x);
            substitute_chosen_x_in_expr(else_value, resolved_x);
        }
        _ => {}
    }
}

fn substitute_chosen_x_in_condition(
    cond: &mut crate::program::ResolutionCondition,
    resolved_x: &RulesInteger,
) {
    substitute_chosen_x_in_expr(&mut cond.left, resolved_x);
    substitute_chosen_x_in_expr(&mut cond.right, resolved_x);
}

fn substitute_chosen_x_in_numeric_expr(
    expr: &mut crate::characteristics::NumericExpression,
    resolved_x: &RulesInteger,
) {
    if let crate::characteristics::NumericExpression::Eval(inner) = expr {
        substitute_chosen_x_in_expr(inner, resolved_x);
    }
}

fn substitute_chosen_x_in_static(
    ability: &mut crate::characteristics::StaticContinuousAbility,
    resolved_x: &RulesInteger,
) {
    use crate::characteristics::{
        CastPermissionRule, DefiningPart, StaticContinuousAbility, StaticDamageOp,
        StaticDamageRule, StaticModifierRule, StaticPart, StaticReplacementAction,
    };
    match ability {
        StaticContinuousAbility::Battlefield { parts, .. } => {
            for part in &mut parts.0 {
                match part {
                    StaticPart::SetPT(pair) | StaticPart::ModifyPT(pair) => {
                        substitute_chosen_x_in_numeric_expr(&mut pair.power, resolved_x);
                        substitute_chosen_x_in_numeric_expr(&mut pair.toughness, resolved_x);
                    }
                    StaticPart::SetPower(expr) | StaticPart::SetToughness(expr) => {
                        substitute_chosen_x_in_numeric_expr(expr, resolved_x);
                    }
                    _ => {}
                }
            }
        }
        StaticContinuousAbility::CharacteristicDefining { parts, .. } => {
            for part in &mut parts.0 {
                if let DefiningPart::PowerToughness { power, toughness } = part {
                    if let Some(p) = power {
                        substitute_chosen_x_in_numeric_expr(p, resolved_x);
                    }
                    if let Some(t) = toughness {
                        substitute_chosen_x_in_numeric_expr(t, resolved_x);
                    }
                }
            }
        }
        StaticContinuousAbility::DamageRule { rule, .. } => {
            if let StaticDamageRule::ModifyDamage { op, .. }
            | StaticDamageRule::ConditionalModifyDamage { op, .. } = rule
                && let StaticDamageOp::AddExpr(expr)
                | StaticDamageOp::FloorToExpr(expr)
                | StaticDamageOp::PreventUpToExpr(expr) = op
            {
                substitute_chosen_x_in_expr(expr, resolved_x);
            }
        }
        StaticContinuousAbility::EventReplacement {
            action: StaticReplacementAction::ModifyAmount { add, .. },
            ..
        } => {
            substitute_chosen_x_in_expr(add, resolved_x);
        }
        StaticContinuousAbility::Modifier { rule, .. } => match rule {
            StaticModifierRule::OthersEnterWithCountersExpr { amount, .. } => {
                substitute_chosen_x_in_expr(amount, resolved_x);
            }
            StaticModifierRule::ConditionalModifyLifeGain { condition, .. } => {
                substitute_chosen_x_in_condition(condition, resolved_x);
            }
            _ => {}
        },
        StaticContinuousAbility::CastPermission {
            permission:
                CastPermissionRule::GraveyardSelfConditional { condition, .. }
                | CastPermissionRule::ExileSelfConditional { condition },
            ..
        } => {
            substitute_chosen_x_in_condition(condition, resolved_x);
        }
        _ => {}
    }
}

impl EffectWindow {
    fn freeze_resolving_player_in_value_expr(
        &self,
        controller: SeatId,
        expr: &mut ValueExpr,
        force_non_world: bool,
        clamp_zero: bool,
    ) -> Result<(), EffectError> {
        use crate::program::ResolvingPlayer;
        let needs_freeze = (force_non_world && !expr.is_world_evaluable())
            || expr.references_resolving_player(ResolvingPlayer::ActivePlayer)
            || expr.references_resolving_player(ResolvingPlayer::DefendingPlayer);
        if needs_freeze {
            let mut resolved = self.resolve_value_expr(controller, expr)?;
            if clamp_zero {
                resolved = resolved.max(0.into());
            }
            *expr = ValueExpr::Literal(resolved);
        }
        Ok(())
    }

    fn freeze_resolving_player_in_resolution_condition(
        &self,
        controller: SeatId,
        cond: &mut crate::program::ResolutionCondition,
    ) -> Result<(), EffectError> {
        self.freeze_resolving_player_in_value_expr(controller, &mut cond.left, false, false)?;
        self.freeze_resolving_player_in_value_expr(controller, &mut cond.right, false, false)?;
        Ok(())
    }

    /// Eagerly freeze any `ActivePlayer`/`DefendingPlayer` sub-expression or predicate inside a
    /// `ConditionExpr` attached to a `TemporaryStatic` rule so CR 805.9 / 805.4d teammate choices
    /// are preserved when the condition is evaluated later.
    fn freeze_resolving_player_in_condition(
        &self,
        controller: SeatId,
        entry: &crate::stack_window::StackEntry,
        cond: &mut crate::toolbox::ConditionExpr,
    ) -> Result<(), EffectError> {
        use crate::program::ResolvingPlayer;
        use crate::toolbox::ConditionExpr;
        match cond {
            ConditionExpr::Compare { left, right, .. } => {
                self.freeze_resolving_player_in_value_expr(controller, left, false, false)?;
                self.freeze_resolving_player_in_value_expr(controller, right, false, false)?;
            }
            ConditionExpr::Resolution(rc) => {
                self.freeze_resolving_player_in_resolution_condition(controller, rc)?;
            }
            ConditionExpr::And(items) | ConditionExpr::Or(items) => {
                for item in items {
                    self.freeze_resolving_player_in_condition(controller, entry, item)?;
                }
            }
            ConditionExpr::Not(inner) => {
                self.freeze_resolving_player_in_condition(controller, entry, inner)?;
            }
            other => {
                if other.references_resolving_player(ResolvingPlayer::ActivePlayer)
                    || other.references_resolving_player(ResolvingPlayer::DefendingPlayer)
                {
                    let val = self.eval_condition_expr_at(
                        controller,
                        Some(entry),
                        other,
                        self.resolution_cursor(),
                    )?;
                    *other = ConditionExpr::Always(val);
                }
            }
        }
        Ok(())
    }

    /// Eagerly evaluate and freeze `ValueExpr`s, conditions, and `ActivePlayer`/`DefendingPlayer`
    /// object/controller filters inside a `TemporaryStatic` ability so CR 805.9 / 805.4d teammate
    /// choices are preserved when the static rule is later evaluated.
    fn freeze_resolving_player_exprs_in_static(
        &self,
        controller: SeatId,
        entry: &crate::stack_window::StackEntry,
        ability: &mut crate::characteristics::StaticContinuousAbility,
    ) -> Result<(), EffectError> {
        use crate::characteristics::{
            ActivatedCostScope, CastPermissionRule, CombatTargetRule, GrantedSpellKeyword,
            ReplaceableEvent, SpellCostModifier, SpellDiscount, StaticContinuousAbility,
            StaticDamageOp, StaticDamageRecipient, StaticDamageRule, StaticDrawRule,
            StaticModifierRule, StaticReplacementAction, StaticRestriction, StaticUntapRule,
            TriggerMultiplierEvent,
        };
        use crate::program::{ControllerFilter, ObjectFilter, ResolvingPlayer};
        let chosen_active = self
            .resolution_cursor()
            .and_then(|c| c.chosen_active_player)
            .or_else(|| self.resolving_player(ResolvingPlayer::ActivePlayer).ok());
        let chosen_defending = self
            .resolution_cursor()
            .and_then(|c| c.chosen_defending_player)
            .or_else(|| self.resolving_player(ResolvingPlayer::DefendingPlayer).ok());
        let bind_filter = |filter: &mut ObjectFilter| {
            if let Some(ap) = chosen_active
                && filter.has_active_player()
            {
                *filter = filter.bind_active_player(ap);
            }
            if let Some(dp) = chosen_defending
                && filter.has_defending_player()
            {
                *filter = filter.bind_defending_player(dp);
            }
        };
        let bind_ctrl = |ctrl: &mut ControllerFilter| {
            if let Some(ap) = chosen_active {
                ctrl.bind_resolving_player(ResolvingPlayer::ActivePlayer, ap);
            }
            if let Some(dp) = chosen_defending {
                ctrl.bind_resolving_player(ResolvingPlayer::DefendingPlayer, dp);
            }
        };
        let bind_recipient = |rec: &mut StaticDamageRecipient| match rec {
            StaticDamageRecipient::MatchingPermanent(f)
            | StaticDamageRecipient::MatchingPermanentOrPlayer { permanent: f, .. } => {
                bind_filter(f);
            }
            _ => {}
        };
        fn bind_activated_scope(
            scope: &mut ActivatedCostScope,
            bind_filter: &impl Fn(&mut ObjectFilter),
        ) {
            match scope {
                ActivatedCostScope::PermanentFilter(f)
                | ActivatedCostScope::Targeting(f)
                | ActivatedCostScope::EquipTargeting(f)
                | ActivatedCostScope::GraveyardCardFilter(f) => bind_filter(f),
                ActivatedCostScope::PermanentAndTargeting { source, target } => {
                    bind_filter(source);
                    bind_filter(target);
                }
                ActivatedCostScope::CategoryOnPermanent { category, source } => {
                    bind_activated_scope(category, bind_filter);
                    bind_filter(source);
                }
                _ => {}
            }
        }
        fn bind_replaceable_event(
            ev: &mut ReplaceableEvent,
            bind_filter: &impl Fn(&mut ObjectFilter),
        ) {
            match ev {
                ReplaceableEvent::Explore { filter }
                | ReplaceableEvent::AssembleContraption { filter }
                | ReplaceableEvent::Untap { filter, .. }
                | ReplaceableEvent::Destroy { filter }
                | ReplaceableEvent::LeavesBattlefield { filter }
                | ReplaceableEvent::EnterBattlefield { filter, .. }
                | ReplaceableEvent::DestroyPermanent { filter, .. }
                | ReplaceableEvent::Connive { filter }
                | ReplaceableEvent::ZoneChange { filter, .. }
                | ReplaceableEvent::CyclingDraw { filter, .. } => bind_filter(filter),
                ReplaceableEvent::CreateTokens {
                    filter: Some(f), ..
                }
                | ReplaceableEvent::PutCounters {
                    selector: Some(f), ..
                } => bind_filter(f),
                _ => {}
            }
        }
        fn bind_trigger_event(
            ev: &mut TriggerMultiplierEvent,
            bind_filter: &impl Fn(&mut ObjectFilter),
            bind_ctrl: &impl Fn(&mut ControllerFilter),
        ) {
            match ev {
                TriggerMultiplierEvent::Enters(f)
                | TriggerMultiplierEvent::Dies(f)
                | TriggerMultiplierEvent::LeavesBattlefield(f)
                | TriggerMultiplierEvent::Attacks(f)
                | TriggerMultiplierEvent::TurnedFaceUp(f)
                | TriggerMultiplierEvent::DealtDamage(f) => bind_filter(f),
                TriggerMultiplierEvent::SpellCastOrCopy(sf) => bind_filter(&mut sf.object),
                TriggerMultiplierEvent::DealsDamage {
                    source_controller, ..
                } => bind_ctrl(source_controller),
                TriggerMultiplierEvent::AnyOf(items) => {
                    for item in items {
                        bind_trigger_event(item, bind_filter, bind_ctrl);
                    }
                }
                TriggerMultiplierEvent::Any
                | TriggerMultiplierEvent::DungeonRoom
                | TriggerMultiplierEvent::PlayerDraw
                | TriggerMultiplierEvent::PlayerGainsLife(_) => {}
            }
        }
        match ability {
            StaticContinuousAbility::DamageRule { rule, .. } => match rule {
                StaticDamageRule::ModifyDamage {
                    source,
                    recipient,
                    op,
                    ..
                } => {
                    if let Some(f) = source {
                        bind_filter(f);
                    }
                    bind_recipient(recipient);
                    if let StaticDamageOp::AddExpr(expr)
                    | StaticDamageOp::FloorToExpr(expr)
                    | StaticDamageOp::PreventUpToExpr(expr) = op
                    {
                        self.freeze_resolving_player_in_value_expr(controller, expr, false, true)?;
                    }
                }
                StaticDamageRule::ConditionalModifyDamage {
                    condition,
                    source,
                    recipient,
                    op,
                    ..
                } => {
                    self.freeze_resolving_player_in_condition(controller, entry, condition)?;
                    if let Some(f) = source {
                        bind_filter(f);
                    }
                    bind_recipient(recipient);
                    if let StaticDamageOp::AddExpr(expr)
                    | StaticDamageOp::FloorToExpr(expr)
                    | StaticDamageOp::PreventUpToExpr(expr) = op
                    {
                        self.freeze_resolving_player_in_value_expr(controller, expr, false, true)?;
                    }
                }
                StaticDamageRule::RedirectDamage { source, from, .. } => {
                    if let Some(f) = source {
                        bind_filter(f);
                    }
                    bind_recipient(from);
                }
                StaticDamageRule::DamageToFilterCantBePreventedOrRedirected(f) => {
                    bind_filter(f);
                }
                _ => {}
            },
            StaticContinuousAbility::Modifier { rule, .. } => {
                let bind_sel =
                    |sel: &mut crate::characteristics::PermanentSelector| -> Result<(), EffectError> {
                        if let Some(cond) = sel.source_condition.as_mut() {
                            self.freeze_resolving_player_in_condition(controller, entry, cond)?;
                        }
                        Ok(())
                    };
                match rule {
                    StaticModifierRule::OthersEnterWithCountersExpr {
                        selector, amount, ..
                    } => {
                        bind_sel(selector)?;
                        self.freeze_resolving_player_in_value_expr(controller, amount, true, true)?;
                    }
                    StaticModifierRule::OthersEnterWithCounters { selector, .. }
                    | StaticModifierRule::OthersEnterWithCopyOfEachCounterKindOnSelf { selector }
                    | StaticModifierRule::ModifyCounters { selector, .. }
                    | StaticModifierRule::IgnoreLegendForSelector(selector)
                    | StaticModifierRule::CrewAndSaddlePowerBonus { selector, .. }
                    | StaticModifierRule::OtherPermanentsEntryTap { selector, .. }
                    | StaticModifierRule::ObjectsAreTokens(selector)
                    | StaticModifierRule::HasAllCardNames(selector)
                    | StaticModifierRule::HasTextBoxOfExiledWithSelf(selector)
                    | StaticModifierRule::GraveyardCreaturesCanAttackAndBlock(selector)
                    | StaticModifierRule::TopOfLibraryAlsoOnBattlefield(selector)
                    | StaticModifierRule::CanAttackDuringOpponentsTurns(selector)
                    | StaticModifierRule::CountsAsMultipleObjects { selector, .. }
                    | StaticModifierRule::ObjectsAreMonoAndContinuous(selector)
                    | StaticModifierRule::MakeAllChoicesFor(selector)
                    | StaticModifierRule::TargetsChosenRandomly(selector)
                    | StaticModifierRule::ToughnessBecomesLoyalty(selector)
                    | StaticModifierRule::ShareAttachmentsWith(selector)
                    | StaticModifierRule::ShareCountersAndStickersWith(selector) => {
                        bind_sel(selector)?;
                    }
                    StaticModifierRule::TwiceLoyaltyPerTurn {
                        boast_selector: selector,
                        ..
                    }
                    | StaticModifierRule::StateBasedActionsDontApply { selector, .. } => {
                        if let Some(sel) = selector.as_deref_mut() {
                            bind_sel(sel)?;
                        }
                    }
                    StaticModifierRule::CanBlockOrBeBlockedOnlyBy {
                        selector, filter, ..
                    } => {
                        bind_sel(selector)?;
                        bind_filter(filter);
                    }
                    StaticModifierRule::ConditionalModifyLifeGain { condition, .. } => {
                        self.freeze_resolving_player_in_resolution_condition(
                            controller, condition,
                        )?;
                    }
                    StaticModifierRule::ActivatedAbilityCost { scope, scale, .. } => {
                        bind_activated_scope(scope, &bind_filter);
                        if let Some(expr) = scale.as_deref_mut() {
                            self.freeze_resolving_player_in_value_expr(
                                controller, expr, false, true,
                            )?;
                        }
                    }
                    StaticModifierRule::AdditionalTrigger(trigger) => {
                        bind_trigger_event(&mut trigger.event, &bind_filter, &bind_ctrl);
                    }
                    StaticModifierRule::HalveTokens { filter, .. } => {
                        if let Some(f) = filter.as_deref_mut() {
                            bind_filter(f);
                        }
                    }
                    StaticModifierRule::StealCreatedTokens { token_filter, .. } => {
                        if let Some(f) = token_filter.as_deref_mut() {
                            bind_filter(f);
                        }
                    }
                    StaticModifierRule::AssignAttackerCombatDamage { filter, .. }
                    | StaticModifierRule::AsFilterEntersBecome { filter, .. }
                    | StaticModifierRule::ModifyTokensFiltered { filter, .. }
                    | StaticModifierRule::BonusTokenFiltered { filter, .. }
                    | StaticModifierRule::AttachmentRestriction(filter)
                    | StaticModifierRule::TapToRerollDie(filter)
                    | StaticModifierRule::TapToModifyDieRoll { filter, .. } => bind_filter(filter),
                    StaticModifierRule::SpendManaAsAnyColor {
                        filter,
                        ability_source,
                        ..
                    } => {
                        if let Some(sf) = filter.as_deref_mut() {
                            bind_filter(&mut sf.object);
                        }
                        if let Some(f) = ability_source.as_deref_mut() {
                            bind_filter(f);
                        }
                    }
                    StaticModifierRule::DoubleCreatedTokens
                    | StaticModifierRule::DoublePlacedCounters
                    | StaticModifierRule::DoubleActorPlacedCounters
                    | StaticModifierRule::DevotionBonus(_)
                    | StaticModifierRule::NotLegendaryIfToken
                    | StaticModifierRule::DamageAsThoughWither
                    | StaticModifierRule::AttackingPlayerChoosesBlockers
                    | StaticModifierRule::DiscardFromHandAnyTimeAsInstant
                    | StaticModifierRule::PayLifeInsteadOfManaSymbol { .. }
                    | StaticModifierRule::DamageToControllerAsInfect
                    | StaticModifierRule::UnspentManaLossCausesLifeLoss
                    | StaticModifierRule::ActivateExhaustAsThoughNotActivated
                    | StaticModifierRule::GainLifeFromRadiation
                    | StaticModifierRule::AdditionalSelfPlusOneCounter
                    | StaticModifierRule::OtherCreaturesEnterWithSourceCounters
                    | StaticModifierRule::ModifyTokens { .. }
                    | StaticModifierRule::ModifyTokenSubtype { .. }
                    | StaticModifierRule::BonusTokenOnCreate { .. }
                    | StaticModifierRule::HalveOpponentCounters
                    | StaticModifierRule::AllPlayersAddMana
                    | StaticModifierRule::IgnoreSorceryActivationRestriction { .. }
                    | StaticModifierRule::ExileSelfIfWouldLeaveBattlefield
                    | StaticModifierRule::PlayerIsSubtype { .. }
                    | StaticModifierRule::ModifyLifeGain { .. }
                    | StaticModifierRule::MaximumLifeTotal { .. }
                    | StaticModifierRule::BecomesDayIfNeither
                    | StaticModifierRule::ExtraEntryLoyalty
                    | StaticModifierRule::AdditionalCreatureDeathTrigger
                    | StaticModifierRule::EnterControlledCreaturesAsEnchantedCopy
                    | StaticModifierRule::EnterControlledCreaturesAsSourceCopy
                    | StaticModifierRule::IgnoreLegendRule
                    | StaticModifierRule::RetainMana { .. }
                    | StaticModifierRule::ConvertUnspentMana(_)
                    | StaticModifierRule::ModifyMaxHandSize { .. }
                    | StaticModifierRule::ThresholdDesignation(_)
                    | StaticModifierRule::AdditionalBlockWhileMonarch
                    | StaticModifierRule::PlanarDieBlankIsChaos
                    | StaticModifierRule::PlanarDiePlaneswalkIsChaos
                    | StaticModifierRule::UntilEndOfTurnEffectsDontEnd
                    | StaticModifierRule::StackIsFifo
                    | StaticModifierRule::ReverseTurnPhases
                    | StaticModifierRule::ReverseTurnOrder
                    | StaticModifierRule::TokensBecomeCards { .. }
                    | StaticModifierRule::ModifyDieRollResult { .. }
                    | StaticModifierRule::DoubleDoublingEffects
                    | StaticModifierRule::YouAreStartingPlayer
                    | StaticModifierRule::ChooseAnyNumberOfModes { .. }
                    | StaticModifierRule::MayChooseSelfWhileSearchingLibrary
                    | StaticModifierRule::ChecklistNodes { .. }
                    | StaticModifierRule::CombatDamageUsesTheStack
                    | StaticModifierRule::SequentialPhases
                    | StaticModifierRule::PartyIsAlwaysFull
                    | StaticModifierRule::AllGraveyardsAreAlsoYours
                    | StaticModifierRule::TopOfLibraryIsFoodToken
                    | StaticModifierRule::CountersAreAlsoPredefinedTokens { .. }
                    | StaticModifierRule::YouChooseAllTargets
                    | StaticModifierRule::SwapCoinFlipWithD20
                    | StaticModifierRule::SwapD20WithCoinFlip
                    | StaticModifierRule::UninstallDieResultToReplaceRoll
                    | StaticModifierRule::CastFromGraveyardLifeLossManaOnly
                    | StaticModifierRule::AdditionalCardPlay { .. }
                    | StaticModifierRule::DayNightMarkerRule
                    | StaticModifierRule::ChecklistCardTypes(_)
                    | StaticModifierRule::ChecklistObjective { .. }
                    | StaticModifierRule::GrantAdventureToHandCards { .. }
                    | StaticModifierRule::RansomCost { .. }
                    | StaticModifierRule::MayChooseNotToUntapWithEffect { .. }
                    | StaticModifierRule::MayEnterStuckTo { .. }
                    | StaticModifierRule::MayActivateAbilitiesFromHand { .. }
                    | StaticModifierRule::CantCastSource { .. }
                    | StaticModifierRule::ConsumesAndConfusesEnchantedCreature
                    | StaticModifierRule::ChangeAllChosenNumberInstancesInText
                    | StaticModifierRule::EntersAsCopyOfXDifferentCreatures
                    | StaticModifierRule::WhileSearchingLibraryAction { .. }
                    | StaticModifierRule::SupplementalVariantRule { .. }
                    | StaticModifierRule::TabletopHonorStaticRule { .. } => {}
                }
            }
            StaticContinuousAbility::CostModifier { modifier, .. } => match modifier {
                SpellCostModifier::Discount {
                    matching, amount, ..
                }
                | SpellCostModifier::Increase {
                    matching, amount, ..
                } => {
                    bind_filter(&mut matching.object);
                    if let SpellDiscount::Dynamic(expr) = amount {
                        self.freeze_resolving_player_in_value_expr(controller, expr, false, true)?;
                    }
                }
                SpellCostModifier::IncreaseMana { matching, .. }
                | SpellCostModifier::DiscountHalfGeneric { matching, .. } => {
                    bind_filter(&mut matching.object);
                }
                SpellCostModifier::DiscountMana {
                    matching, scale, ..
                } => {
                    bind_filter(&mut matching.object);
                    if let Some(expr) = scale.as_deref_mut() {
                        self.freeze_resolving_player_in_value_expr(controller, expr, false, true)?;
                    }
                }
                SpellCostModifier::FirstSpellRule {
                    filter,
                    scaled_mana_discount,
                    ..
                } => {
                    bind_filter(&mut filter.object);
                    if let Some((_, expr)) = scaled_mana_discount.as_mut() {
                        self.freeze_resolving_player_in_value_expr(controller, expr, false, true)?;
                    }
                }
                SpellCostModifier::AlternativeForMatching { filter, .. }
                | SpellCostModifier::AlternativeForMatchingWithRider { filter, .. } => {
                    bind_filter(&mut filter.object);
                }
                SpellCostModifier::KeywordCastCostDynamic { scale: expr, .. } => {
                    self.freeze_resolving_player_in_value_expr(controller, expr, false, true)?;
                }
                SpellCostModifier::OptionalPayLifeColorDiscount { filter, .. }
                | SpellCostModifier::AdditionalExtraCost { filter, .. }
                | SpellCostModifier::OptionalVariableManaForCounters { filter, .. } => {
                    bind_filter(filter);
                }
                SpellCostModifier::IncreaseExceptType { .. }
                | SpellCostModifier::MinimumSpellCost(_)
                | SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { .. }
                | SpellCostModifier::ChosenTypeOneLessOfEachColor
                | SpellCostModifier::FreeSubtypeCreatureSpells(_)
                | SpellCostModifier::FreeColorlessHandSpellOnce
                | SpellCostModifier::PayLifeForEnchantmentOwnTurnOnce
                | SpellCostModifier::NonartifactSpellsHaveImprovise
                | SpellCostModifier::HighManaValueProtected { .. }
                | SpellCostModifier::KeywordCastCost { .. } => {}
            },
            StaticContinuousAbility::CastPermission { permission, .. } => match permission {
                CastPermissionRule::Flash { matching, .. }
                | CastPermissionRule::GrantSpellKeyword { matching, .. }
                | CastPermissionRule::GrantSpellCascade { matching, .. } => {
                    bind_filter(&mut matching.object);
                }
                CastPermissionRule::GrantSpellAbility {
                    matching, grant, ..
                } => {
                    bind_filter(&mut matching.object);
                    if let GrantedSpellKeyword::Affinity(filter) = grant.as_mut() {
                        bind_filter(filter);
                    }
                }
                CastPermissionRule::ControllerSpellsCannotBeCounteredFiltered(sf)
                | CastPermissionRule::AllSpellsCannotBeCounteredFiltered(sf) => {
                    bind_filter(&mut sf.object);
                }
                CastPermissionRule::PlayLibraryTopMatching { filter, .. }
                | CastPermissionRule::SuspendFromHandAtManaValue { filter }
                | CastPermissionRule::TapFilterForMana { filter, .. }
                | CastPermissionRule::GraveyardMatching { filter, .. }
                | CastPermissionRule::ExileMatching { filter, .. }
                | CastPermissionRule::PlayLibraryTopFiltered { filter, .. }
                | CastPermissionRule::GraveyardMatchingOwnTurn { filter, .. }
                | CastPermissionRule::ExileMatchingExt { filter, .. }
                | CastPermissionRule::CastAsThoughNamedCard { filter, .. } => {
                    bind_filter(filter);
                }
                CastPermissionRule::ZoneCastExt(spec) => {
                    bind_filter(&mut spec.filter);
                    if let Some(expr) = spec.max_mv.as_deref_mut() {
                        self.freeze_resolving_player_in_value_expr(controller, expr, false, true)?;
                    }
                }
                CastPermissionRule::GraveyardSelfConditional { condition, .. }
                | CastPermissionRule::ExileSelfConditional { condition } => {
                    self.freeze_resolving_player_in_resolution_condition(controller, condition)?;
                }
                _ => {}
            },
            StaticContinuousAbility::DrawRule { rule, .. } => match rule {
                StaticDrawRule::MaxHandSizeExpr { value, .. } => {
                    self.freeze_resolving_player_in_value_expr(controller, value, false, true)?;
                }
                StaticDrawRule::RevealFirstCardDrawn { filter, .. } => bind_filter(filter),
                _ => {}
            },
            StaticContinuousAbility::UntapRule {
                rule: StaticUntapRule::UntapCap { filter, .. },
                ..
            } => bind_filter(filter),
            StaticContinuousAbility::Restriction { rule, .. } => match rule {
                StaticRestriction::OthersEnterTappedAndAttacking {
                    condition: Some(cond),
                    ..
                } => {
                    self.freeze_resolving_player_in_condition(controller, entry, cond)?;
                }
                StaticRestriction::PreventMatchingActivations {
                    player_condition: Some(cond),
                    ..
                }
                | StaticRestriction::PreventMatchingNonManaActivations {
                    player_condition: Some(cond),
                    ..
                } => {
                    self.freeze_resolving_player_in_resolution_condition(controller, cond)?;
                }
                StaticRestriction::CantPlayLands {
                    player_condition,
                    filter,
                    ..
                } => {
                    if let Some(cond) = player_condition.as_deref_mut() {
                        self.freeze_resolving_player_in_resolution_condition(controller, cond)?;
                    }
                    if let Some(f) = filter.as_deref_mut() {
                        bind_filter(f);
                    }
                }
                StaticRestriction::ProhibitCasting {
                    filter,
                    player_condition,
                    ..
                } => {
                    bind_filter(&mut filter.object);
                    if let Some(cond) = player_condition.as_deref_mut() {
                        self.freeze_resolving_player_in_resolution_condition(controller, cond)?;
                    }
                }
                StaticRestriction::CantBeTargetedByExtended {
                    source_filter,
                    abilities_from_filter,
                    ..
                } => {
                    if let Some(f) = source_filter.as_deref_mut() {
                        bind_filter(f);
                    }
                    if let Some(f) = abilities_from_filter.as_deref_mut() {
                        bind_filter(f);
                    }
                }
                _ => {}
            },
            StaticContinuousAbility::ZoneEntryProhibition { filter, .. }
            | StaticContinuousAbility::MustTargetFilter { filter, .. }
            | StaticContinuousAbility::CostSacrificeRestriction { filter, .. } => {
                bind_filter(filter);
            }
            StaticContinuousAbility::FlexibleCombatDamage { target_filter, .. } => {
                bind_filter(target_filter);
            }
            StaticContinuousAbility::CastTargetRestriction {
                forbidden_filter, ..
            } => bind_filter(forbidden_filter),
            StaticContinuousAbility::AlternativePowerCost { from_filter, .. } => {
                bind_filter(from_filter);
            }
            StaticContinuousAbility::EventReplacement {
                event,
                condition,
                action,
                ..
            } => {
                bind_replaceable_event(event, &bind_filter);
                if let Some(cond) = condition.as_deref_mut() {
                    self.freeze_resolving_player_in_condition(controller, entry, cond)?;
                }
                match action {
                    StaticReplacementAction::ModifyAmount { add, .. } => {
                        self.freeze_resolving_player_in_value_expr(controller, add, false, false)?;
                    }
                    StaticReplacementAction::EnterThenSacrificeExcess { filter } => {
                        bind_filter(filter);
                    }
                    _ => {}
                }
            }
            StaticContinuousAbility::CombatTargetRule { rule, .. } => match rule {
                CombatTargetRule::CanBlockAdditionalExpr(expr) => {
                    self.freeze_resolving_player_in_value_expr(controller, expr, false, true)?;
                }
                CombatTargetRule::ControllerCantBeAttackedExceptBy { filter }
                | CombatTargetRule::CanBlockAsThoughKeyword { filter, .. } => {
                    bind_filter(filter);
                }
                _ => {}
            },
            StaticContinuousAbility::IgnorableStatic { inner, .. } => {
                for sub in inner {
                    self.freeze_resolving_player_exprs_in_static(controller, entry, sub)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn materialize_created_tokens_in_query(
    query: &mut crate::toolbox::ObjectQuery,
    created: &[ObjectId],
) {
    use crate::toolbox::ObjectQuery;
    match query {
        ObjectQuery::CreatedTokens => *query = ObjectQuery::Fixed(created.to_vec()),
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            materialize_created_tokens_in_query(source, created);
        }
        ObjectQuery::Union(qs) => {
            for q in qs {
                materialize_created_tokens_in_query(q, created);
            }
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            materialize_created_tokens_in_query(a, created);
            materialize_created_tokens_in_query(b, created);
        }
        ObjectQuery::NameExtremum { source, among, .. } => {
            materialize_created_tokens_in_query(source, created);
            if let Some(a) = among {
                materialize_created_tokens_in_query(a, created);
            }
        }
        _ => {}
    }
}

fn materialize_created_tokens_in_body(
    body: &mut crate::program::ExecutableBody,
    created: &[ObjectId],
) {
    for op in &mut body.instructions {
        match op {
            Instruction::ZoneOp(spec) => {
                materialize_created_tokens_in_query(&mut spec.source, created);
            }
            Instruction::MutateObject(spec) => {
                materialize_created_tokens_in_query(&mut spec.source, created);
            }
            Instruction::ApplyContinuous(spec) => {
                if let Some(sel) = &mut spec.selector {
                    materialize_created_tokens_in_query(sel, created);
                }
            }
            Instruction::SetObjectTag { query, .. } => {
                materialize_created_tokens_in_query(query, created);
            }
            Instruction::ForEach { query, body, .. } => {
                materialize_created_tokens_in_query(query, created);
                materialize_created_tokens_in_body(body, created);
            }
            Instruction::ForEachPlayerQuery { body, .. } => {
                materialize_created_tokens_in_body(body, created);
            }
            _ => {}
        }
    }
}

fn materialize_last_moved_in_query(query: &mut crate::toolbox::ObjectQuery, moved: &[ObjectId]) {
    use crate::toolbox::ObjectQuery;
    match query {
        ObjectQuery::LastMoved => *query = ObjectQuery::Fixed(moved.to_vec()),
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            materialize_last_moved_in_query(source, moved);
        }
        ObjectQuery::Union(qs) => {
            for q in qs {
                materialize_last_moved_in_query(q, moved);
            }
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            materialize_last_moved_in_query(a, moved);
            materialize_last_moved_in_query(b, moved);
        }
        ObjectQuery::NameExtremum { source, among, .. } => {
            materialize_last_moved_in_query(source, moved);
            if let Some(a) = among {
                materialize_last_moved_in_query(a, moved);
            }
        }
        _ => {}
    }
}

pub(super) fn materialize_last_moved_in_body(
    body: &mut crate::program::ExecutableBody,
    moved: &[ObjectId],
) {
    for op in &mut body.instructions {
        match op {
            Instruction::ZoneOp(spec) => {
                materialize_last_moved_in_query(&mut spec.source, moved);
            }
            Instruction::MutateObject(spec) => {
                materialize_last_moved_in_query(&mut spec.source, moved);
            }
            Instruction::ApplyContinuous(spec) => {
                if let Some(sel) = &mut spec.selector {
                    materialize_last_moved_in_query(sel, moved);
                }
            }
            Instruction::SetObjectTag { query, .. } => {
                materialize_last_moved_in_query(query, moved);
            }
            Instruction::ForEach { query, body, .. } => {
                materialize_last_moved_in_query(query, moved);
                materialize_last_moved_in_body(body, moved);
            }
            Instruction::ForEachPlayerQuery { body, .. } => {
                materialize_last_moved_in_body(body, moved);
            }
            _ => {}
        }
    }
}

impl EffectWindow {
    fn snapshot_value_expr_if_needed(
        &self,
        controller: SeatId,
        expr: &mut crate::program::ValueExpr,
    ) {
        if expr.uses_target()
            && let Ok(val) = self.resolve_value_expr(controller, expr)
        {
            *expr = crate::program::ValueExpr::Literal(val);
        }
    }

    fn materialize_resolving_values_in_body(
        &self,
        controller: SeatId,
        body: &mut crate::program::ExecutableBody,
    ) {
        for op in &mut body.instructions {
            match op {
                Instruction::MutatePlayer(spec) => {
                    if let crate::toolbox::PlayerMutation::AddMana(
                        crate::program::EffectManaYield::Counted { amount, .. },
                    ) = &mut spec.op
                    {
                        self.snapshot_value_expr_if_needed(controller, amount);
                    }
                }
                Instruction::AdjustLife(spec) => match &mut spec.op {
                    crate::toolbox::LifeOp::Gain(v)
                    | crate::toolbox::LifeOp::Lose(v)
                    | crate::toolbox::LifeOp::Set(v) => {
                        self.snapshot_value_expr_if_needed(controller, v);
                    }
                    _ => {}
                },
                Instruction::DrawCards(spec) => {
                    self.snapshot_value_expr_if_needed(controller, &mut spec.amount);
                }
                Instruction::ForEach { body, .. }
                | Instruction::ForEachPlayerQuery { body, .. } => {
                    self.materialize_resolving_values_in_body(controller, body);
                }
                _ => {}
            }
        }
    }
}
