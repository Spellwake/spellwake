//! Forward control instructions use the existing payload/cursor/journal owners.
use super::*;

/// Internal binding sentinel used by `RepeatLoop`'s synthetic "Repeat" / "Stop" prompt so
/// `PromptChoice` does not overwrite the loop's accumulated `last_action_count`.
pub(super) const REPEAT_LOOP_SENTINEL_BINDING: crate::toolbox::BindingId =
    crate::toolbox::BindingId(u16::MAX - 3);

impl EffectWindow {
    /// Exact installed trigger-count context, shared by amounts and conditions.
    #[cfg(test)]
    pub(super) fn resolution_trigger_count(
        &self,
        controller: SeatId,
    ) -> Result<RulesInteger, EffectError> {
        self.resolution_trigger_count_at(controller, self.resolution_cursor())
    }
    pub(super) fn resolution_trigger_count_at(
        &self,
        controller: SeatId,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<RulesInteger, EffectError> {
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::InconsistentProgram)?;
        let cursor = cursor.ok_or(EffectError::InconsistentProgram)?;
        if cursor.entry != entry.id() || entry.controller() != controller {
            return Err(EffectError::InconsistentProgram);
        }
        let binding = self
            .execution_bindings(entry.id())
            .and_then(|value| value.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        if !matches!(entry.kind(), StackKind::TriggeredAbility { source } if source == &binding.source.object)
        {
            return Err(EffectError::InconsistentProgram);
        }
        Ok(RulesInteger::from_usize(binding.causes.len()))
    }
    /// Move the sole live cursor; no instruction can jump backwards or past end.
    pub(super) fn set_instruction(&mut self, destination: usize) -> Result<(), EffectError> {
        let cursor = self
            .resolution_cursor()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let entry = self
            .window
            .resolving()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let length = self
            .payloads
            .get(&cursor.entry)
            .and_then(StackPayload::instructions)
            .ok_or(EffectError::InconsistentProgram)?
            .len();
        if cursor.entry != entry.id() || destination <= cursor.instruction || destination > length {
            return Err(EffectError::InconsistentProgram);
        }
        self.resolution_cursor_mut()
            .ok_or(EffectError::WrongResolutionFrame)?
            .instruction = destination;
        Ok(())
    }
    pub(super) fn progress_control(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        instruction: &Instruction,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        let from = self
            .instruction_index()
            .ok_or(EffectError::WrongResolutionFrame)?;
        if matches!(
            instruction,
            Instruction::Jump { .. } | Instruction::RepeatLoop(_)
        ) && (self.window.resolving() != Some(entry)
            || self.resolution_cursor().map(|cursor| cursor.entry) != Some(entry.id()))
        {
            return Err(EffectError::InconsistentProgram);
        }
        match instruction {
            Instruction::Jump { destination } => {
                self.set_instruction(*destination)?;
                append
                    .records
                    .push(crate::occurrence::RulesRecord::InstructionJump {
                        entry: entry.id(),
                        instruction: from,
                        next: *destination,
                    });
            }
            Instruction::RepeatLoop(spec) => {
                let cap = if spec.max_iterations == 0 {
                    256usize
                } else {
                    usize::from(spec.max_iterations)
                };
                if let Some(count) = &spec.count
                    && spec.continue_if.is_none()
                    && spec.optional_repeat_by.is_none()
                    && spec.reset_continue_slot.is_none()
                    && spec.player_rebind.is_none()
                {
                    let iterations = self
                        .resolve_value_expr(entry.controller(), count)?
                        .max(0.into())
                        .min(RulesInteger::from_usize(cap))
                        .to_usize()
                        .ok_or(EffectError::InconsistentProgram)?;
                    let body_len = spec.body.instructions.len();
                    let inserted = iterations.saturating_mul(body_len);
                    let mut unrolled = Vec::with_capacity(inserted);
                    for k in 0..iterations {
                        let base = isize::try_from(from + k * body_len)
                            .map_err(|_| EffectError::InconsistentProgram)?;
                        for op in &spec.body.instructions {
                            let mut cloned = op.clone();
                            cloned.shift_jumps(base, 0);
                            unrolled.push(cloned);
                        }
                    }
                    let Some(StackPayload::Instructions(payload)) =
                        self.payloads.get_mut(&entry.id())
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    payload.snapshot_body_before_splice();
                    let delta = isize::try_from(inserted)
                        .map_err(|_| EffectError::InconsistentProgram)?
                        - 1;
                    for op in &mut payload.body.instructions {
                        op.shift_jumps(delta, from + 1);
                    }
                    payload.body.instructions.splice(from..=from, unrolled);
                    for mode in &mut payload.modes {
                        mode.shift_for_splice(from, inserted);
                    }
                } else {
                    let splice_at_from = |this: &mut Self,
                                          replacement: Vec<Instruction>|
                     -> Result<(), EffectError> {
                        let inserted = replacement.len();
                        let Some(StackPayload::Instructions(payload)) =
                            this.payloads.get_mut(&entry.id())
                        else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        payload.snapshot_body_before_splice();
                        let delta = isize::try_from(inserted)
                            .map_err(|_| EffectError::InconsistentProgram)?
                            - 1;
                        for op in &mut payload.body.instructions {
                            op.shift_jumps(delta, from + 1);
                        }
                        payload.body.instructions.splice(from..=from, replacement);
                        for mode in &mut payload.modes {
                            mode.shift_for_splice(from, inserted);
                        }
                        Ok(())
                    };

                    let mut effective_max = u16::try_from(cap).unwrap_or(u16::MAX);
                    if spec.completed_iterations == 0
                        && let Some(count) = &spec.count
                    {
                        let n = self
                            .resolve_value_expr(entry.controller(), count)?
                            .max(0.into())
                            .min(RulesInteger::from_usize(cap))
                            .to_usize()
                            .ok_or(EffectError::InconsistentProgram)?;
                        effective_max = u16::try_from(n).unwrap_or(effective_max);
                    }

                    let should_check = spec.completed_iterations > 0 || spec.check_before_first;
                    if should_check && let Some(cond) = &spec.continue_if {
                        let passed = self.eval_condition_expr_at(
                            entry.controller(),
                            Some(entry),
                            cond,
                            self.resolution_cursor(),
                        )?;
                        if spec.optional_repeat_by.is_some() && spec.completed_iterations > 0 {
                            let paid_count = if passed {
                                usize::from(spec.completed_iterations)
                            } else {
                                usize::from(spec.completed_iterations.saturating_sub(1))
                            };
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.last_action_count =
                                    Some(RulesInteger::from_usize(paid_count));
                                cur.results.last_action_succeeded = paid_count > 0;
                            }
                        }
                        if !passed {
                            splice_at_from(self, Vec::new())?;
                            return Ok(true);
                        }
                    }

                    if spec.completed_iterations >= effective_max {
                        splice_at_from(self, Vec::new())?;
                        return Ok(true);
                    }

                    if let Some(rebind) = &spec.player_rebind {
                        let selector = if spec.completed_iterations == 0 {
                            &rebind.init
                        } else {
                            &rebind.next
                        };
                        let seats = self.eval_player_selector_at(
                            entry.controller(),
                            Some(entry),
                            selector,
                            self.resolution_cursor(),
                        )?;
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.env
                                .bind(rebind.slot, crate::toolbox::ExecValue::Players(seats));
                        }
                    }

                    let mut next_spec = (**spec).clone();
                    next_spec.count = None;
                    next_spec.max_iterations = effective_max;
                    next_spec.completed_iterations = spec.completed_iterations.saturating_add(1);

                    if (spec.completed_iterations > 0 || spec.check_before_first)
                        && let Some(chooser) = &spec.optional_repeat_by
                    {
                        let mut branch_ops = Vec::with_capacity(spec.body.instructions.len() + 2);
                        let body_offset: isize = if let Some(slot) = spec.reset_continue_slot {
                            branch_ops.push(Instruction::BindEnv {
                                binding: slot,
                                value: Box::new(crate::toolbox::ExecValue::Bool(false)),
                            });
                            1
                        } else {
                            0
                        };
                        for op in &spec.body.instructions {
                            let mut cloned = op.clone();
                            if body_offset != 0 {
                                cloned.shift_jumps(body_offset, 0);
                            }
                            branch_ops.push(cloned);
                        }
                        branch_ops.push(Instruction::RepeatLoop(Box::new(next_spec)));
                        let prompt =
                            Instruction::PromptChoice(Box::new(crate::toolbox::PromptChoiceSpec {
                                chooser: chooser.clone(),
                                domain: crate::toolbox::PromptDomain::Options {
                                    labels: vec!["Repeat".to_owned(), "Stop".to_owned()],
                                    min: 1,
                                    max: 1,
                                    allow_repeat: false,
                                    secret: false,
                                    exclude_used_on_source: false,
                                    dynamic_count: None,
                                },
                                category: crate::toolbox::ChoiceCategory::Generic,
                                bind_to: REPEAT_LOOP_SENTINEL_BINDING,
                                bind_unchosen: None,
                                tag_partition: None,
                                auto_resolve_trivial: false,
                                option_branches: vec![
                                    crate::program::ExecutableBody::new(
                                        crate::program::BodyTarget::None,
                                        branch_ops,
                                    ),
                                    crate::program::ExecutableBody::new(
                                        crate::program::BodyTarget::None,
                                        Vec::new(),
                                    ),
                                ],
                            }));
                        splice_at_from(self, vec![prompt])?;
                    } else {
                        if let Some(slot) = spec.reset_continue_slot
                            && let Some(cur) = self.resolution_cursor_mut()
                        {
                            cur.env.bind(slot, crate::toolbox::ExecValue::Bool(false));
                        }
                        let base =
                            isize::try_from(from).map_err(|_| EffectError::InconsistentProgram)?;
                        let mut spliced = Vec::with_capacity(spec.body.instructions.len() + 1);
                        for op in &spec.body.instructions {
                            let mut cloned = op.clone();
                            cloned.shift_jumps(base, 0);
                            spliced.push(cloned);
                        }
                        spliced.push(Instruction::RepeatLoop(Box::new(next_spec)));
                        splice_at_from(self, spliced)?;
                    }
                }
            }
            Instruction::OptionalSequence { .. }
            | Instruction::ZoneOp(_)
            | Instruction::ApplyContinuous(_)
            | Instruction::PromptChoice(_)
            | Instruction::BranchCondition { .. }
            | Instruction::ForEach { .. }
            | Instruction::ForEachPlayerQuery { .. }
            | Instruction::BindEnv { .. }
            | Instruction::SetObjectTag { .. }
            | Instruction::UpdateStateTrack { .. }
            | Instruction::SideDeckOp(_)
            | Instruction::StackOp(_)
            | Instruction::ScheduleDelayedEventTrigger { .. }
            | Instruction::CreateTokens { .. }
            | Instruction::FixedTargetClause(_)
            | Instruction::SearchLibrary { .. }
            | Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. }
            | Instruction::DrawCards(_)
            | Instruction::MutateObject(_)
            | Instruction::AdjustLife(_)
            | Instruction::DealDamage(_)
            | Instruction::MutatePlayer(_) => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        game::{GameCommand, GameContext, GameId, GameInput, GameState},
        mana::ManaCost,
        object_identity::CardId,
        program::{
            Comparison, CreatureTypeSlot, Program, TriggerGrouping, TriggerSpec, TriggeredAbility,
            TriggeredAbilityId,
        },
        test_support::creature_types,
        turn::{Step, TurnStart},
    };
    use std::{collections::BTreeSet, sync::Arc};
    const A: SeatId = SeatId(0);
    const B: SeatId = SeatId(1);
    fn paused() -> EffectWindow {
        paused_with_tail(None)
    }
    fn paused_with_tail(tail: Option<Instruction>) -> EffectWindow {
        let mut program = Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(
                    crate::toolbox::AdjustLifeSpec::gain(
                        crate::toolbox::PlayerSelector::Resolving(
                            crate::program::ResolvingPlayer::Controller,
                        ),
                        crate::program::ValueExpr::Literal(0.into()),
                    ),
                ))],
            ),
        );
        program.triggered.push(TriggeredAbility {
            id: TriggeredAbilityId(1),
            condition: TriggerSpec::self_cast(),
            grouping: TriggerGrouping::EachOccurrence,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::PromptChoice(Box::new(crate::toolbox::PromptChoiceSpec {
                        chooser: crate::toolbox::PlayerSelector::Resolving(
                            crate::program::ResolvingPlayer::Controller,
                        ),
                        domain: crate::toolbox::PromptDomain::Subtype {
                            kind: crate::toolbox::SubtypeChoiceKind::Creature,
                            excluding: BTreeSet::new(),
                            legacy_slot: Some(CreatureTypeSlot::new(0)),
                        },
                        category: crate::toolbox::ChoiceCategory::Generic,
                        bind_to: crate::toolbox::BindingId(0),
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })),
                    Instruction::BranchCondition {
                        condition: Box::new(crate::toolbox::ConditionExpr::Resolution(Box::new(
                            crate::program::ResolutionCondition {
                                left: crate::program::ValueExpr::event(
                                    crate::program::EventValueKind::MatchedOccurrences,
                                ),
                                comparison: Comparison::Equal,
                                right: crate::program::ValueExpr::Literal(1.into()),
                            },
                        ))),
                        destination: 2,
                    },
                ],
            ),
        });
        if let Some(tail) = tail {
            program.triggered[0].body.instructions.push(tail);
        }
        let seed = GameSeed::with_uniform_life(
            vec![A, B],
            A,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: A,
                    destination: ObjectDestination::Hand,
                    program,
                },
                SeedCard {
                    card: CardId(2),
                    owner: B,
                    destination: ObjectDestination::Battlefield { controller: B },
                    program: Program::artifact(None, vec![]),
                },
            ],
            vec![CardId(2)],
            vec![],
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            creature_types::selected_vocabulary().unwrap(),
            Arc::new(spellwake_contracts::names::NameRules::literal_names()),
        );
        let context = GameContext::new(
            "conditional-context-unit".into(),
            seed.creature_vocabulary.rules_revision().into(),
            "literal partial".into(),
            "unit".into(),
            "unit".into(),
            seed.creature_vocabulary.id(),
            seed.name_rules.id(),
        )
        .unwrap();
        let mut game = GameState::initialize_scheduled(
            GameId(6051),
            context,
            seed,
            TurnStart {
                number: 3,
                step: Step::PrecombatMain,
            },
        )
        .unwrap()
        .into_state();
        let source = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .unwrap();
        for (actor, command) in [
            (
                A,
                GameCommand::CastUntargeted {
                    spell: source,
                    payment: None,
                },
            ),
            (A, GameCommand::Pass),
            (B, GameCommand::Pass),
        ] {
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command,
                })
                .unwrap()
                .into_state();
        }
        assert_eq!(game.execution().instruction_index(), Some(0));
        game.execution().clone()
    }
    #[test]
    fn count_context_rejects_wrong_controller_cursor_missing_binding_and_source() {
        let state = paused();
        assert_eq!(state.resolution_trigger_count(A), Ok(1.into()));
        assert_eq!(
            state.resolution_trigger_count(B),
            Err(EffectError::InconsistentProgram)
        );
        let resolving = state.window.resolving().unwrap().id();
        let original = state.window.entries()[0].id();
        assert_ne!(original, resolving);
        let mut wrong = state.clone();
        wrong.resolution_cursor_mut().unwrap().entry = original;
        let saved = wrong.clone();
        assert_eq!(
            wrong.resolution_trigger_count(A),
            Err(EffectError::InconsistentProgram)
        );
        assert_eq!(wrong, saved);
        let mut missing = state.clone();
        let StackPayload::Instructions(payload) = missing.payloads.get_mut(&resolving).unwrap()
        else {
            panic!("instruction payload")
        };
        payload.bindings.trigger = None;
        assert_eq!(
            missing.resolution_trigger_count(A),
            Err(EffectError::InconsistentProgram)
        );
        let other = state
            .window
            .cards()
            .get(state.window.cards().current_identity(CardId(2)).unwrap())
            .unwrap()
            .clone();
        let mut foreign = state;
        let StackPayload::Instructions(payload) = foreign.payloads.get_mut(&resolving).unwrap()
        else {
            panic!("instruction payload")
        };
        payload.bindings.trigger.as_mut().unwrap().source.object = other;
        assert_eq!(
            foreign.resolution_trigger_count(A),
            Err(EffectError::InconsistentProgram)
        );
    }
    #[test]
    fn checked_control_rejects_foreign_entry_and_invalid_destinations_before_changes() {
        let state = paused();
        let foreign = state.window.entries()[0].clone();
        let actual = state.window.resolving().unwrap().clone();
        for (entry, op) in [
            (&foreign, Instruction::Jump { destination: 1 }),
            (&actual, Instruction::Jump { destination: 0 }),
            (
                &actual,
                Instruction::Jump {
                    destination: usize::MAX,
                },
            ),
        ] {
            let mut next = state.clone();
            let mut append = RulesJournal::default();
            assert!(next.progress_control(entry, &op, &mut append).is_err());
            assert_eq!(next, state);
            assert!(append.records.is_empty());
        }
    }
    #[test]
    fn exhausted_allocation_after_accepted_local_and_branch_has_no_adoptable_partial_transition() {
        use crate::token::{TokenCreation, TokenDefinition, TokenName, TokenRecipients};
        let v = creature_types::selected_vocabulary().unwrap();
        let token = TokenDefinition::new(
            Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
            TokenName::Default {
                ordered_subtypes: vec![],
            },
            &v,
        )
        .unwrap();
        let healthy = paused_with_tail(Some(Instruction::CreateTokens {
            creations: vec![TokenCreation {
                definition: token,
                amount: ValueExpr::Literal(1.into()),
                base_size: None,
                enters_tapped: false,
                recipients: TokenRecipients::Controller,
                attacking_defender: None,
            }],
        }));
        let human = v.resolve_label("Human").unwrap();
        let frame = EffectDecision::PromptChoice(
            healthy
                .resolution_cursor()
                .unwrap()
                .pending_prompt_frame
                .clone()
                .unwrap(),
        );
        let accepted = healthy
            .resume_rule(
                healthy.revision(),
                &frame,
                A,
                DecisionReply::PromptChoice(crate::toolbox::PromptChoiceReply::CreatureType(human)),
                None,
            )
            .unwrap();
        assert!(accepted.append().records.iter().any(|row| matches!(
            row,
            crate::occurrence::RulesRecord::InstructionBranch {
                instruction: 1,
                result: true,
                next: 2,
                ..
            }
        )));
        let mut exhausted = healthy;
        exhausted.window.set_test_next_object_identity(u64::MAX);
        let saved = exhausted.clone();
        let frame = EffectDecision::PromptChoice(
            exhausted
                .resolution_cursor()
                .unwrap()
                .pending_prompt_frame
                .clone()
                .unwrap(),
        );
        let result = exhausted.resume_rule(
            exhausted.revision(),
            &frame,
            A,
            DecisionReply::PromptChoice(crate::toolbox::PromptChoiceReply::CreatureType(human)),
            None,
        );
        assert!(result.is_err());
        assert_eq!(exhausted, saved);
        assert!(exhausted.resolution_state().unwrap().locals().is_empty());
        assert_eq!(exhausted.instruction_index(), Some(0));
    }
}
