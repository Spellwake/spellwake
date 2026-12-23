//! Resume the exact native action whose tentative cut needs a counter order.
use super::*;
use crate::effects::ReplacementAnswer;

/// The accepted executor stays at the pre-action cut until all placement choices
/// have been provided. Deterministic entropy and normal action validation are
/// replayed from that same executor with the already issued answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SuspendedCounterPlacement {
    input: GameInput,
    previous_decision: Option<Box<DecisionState>>,
    choices: Vec<ReplacementAnswer>,
    limits: Option<crate::effects::PromptObjectLimits>,
}

impl GameState {
    /// Frozen selection limits for a replacement, entry or resolving-stack decision.
    /// # Errors
    /// Returns an error if a bound expression cannot be evaluated.
    pub fn prompt_object_limits(
        &self,
        frame: &crate::toolbox::PromptChoiceFrame,
    ) -> Result<Option<crate::effects::PromptObjectLimits>, EffectError> {
        if let Some(work) = &self.counter_replacement {
            return Ok(match self.pending.as_deref().map(|p| &p.frame) {
                Some(RuleFrame::PromptChoice(active)) if active == frame => work.limits.clone(),
                _ => None,
            });
        }
        self.execution.prompt_object_limits(frame)
    }

    pub(super) fn advance_with_counter_replacement(
        &self,
        input: GameInput,
    ) -> Result<NativeCandidate, GameError> {
        self.validate_basis(&input.basis)?;
        if !self
            .execution
            .window()
            .participants()
            .contains(&input.actor)
        {
            return Err(GameError::UnknownActor);
        }
        if self.outcome().is_some() {
            return Err(GameError::GameEnded);
        }
        if matches!(input.command, GameCommand::Concede) {
            return self.advance_inner(input);
        }
        let mut work;
        let result = if let Some(suspended) = &self.counter_replacement {
            let pending = self
                .pending
                .as_ref()
                .ok_or(GameError::UnexpectedKernelPhase)?;
            let GameCommand::Reply { decision, choice } = input.command else {
                return Err(GameError::DecisionRequired);
            };
            if decision != pending.id {
                return Err(GameError::WrongDecision);
            }
            if input.actor != pending.chooser {
                return Err(GameError::WrongChooser);
            }
            let answer = match (&pending.frame, choice) {
                (
                    RuleFrame::CounterReplacement(frame),
                    DecisionReply::ApplyCounterDoublersFirst(number),
                ) => {
                    if number > frame.doublers() {
                        return Err(EffectError::IllegalTarget.into());
                    }
                    ReplacementAnswer::Counters(frame.clone(), number)
                }
                (RuleFrame::PromptChoice(frame), DecisionReply::PromptChoice(reply)) => {
                    crate::toolbox::choice::validate_prompt_reply(frame, &reply)?;
                    ReplacementAnswer::Prompt(
                        Box::new((frame.clone(), suspended.limits.clone())),
                        reply,
                    )
                }
                (RuleFrame::LibraryTop(frame), DecisionReply::LibraryTop(reply)) => {
                    use crate::effects::LibraryTopReply;
                    let selected = match reply {
                        LibraryTopReply::Search { selected }
                            if !frame.is_bounded_batch_search() =>
                        {
                            selected.into_iter().collect()
                        }
                        LibraryTopReply::SearchWithEntryChoices { selected, choices }
                            if choices.is_empty() =>
                        {
                            selected
                        }
                        _ => return Err(EffectError::WrongDecisionKind.into()),
                    };
                    ReplacementAnswer::Search(Box::new(frame.clone()), selected)
                }
                _ => return Err(EffectError::WrongDecisionKind.into()),
            };
            work = suspended.clone();
            work.choices.push(answer);
            let mut replay = self.clone();
            replay.pending = work.previous_decision.clone();
            replay.counter_replacement = None;
            replay
                .execution
                .prepare_counter_replacements(work.choices.clone());
            let mut original = work.input.clone();
            original.basis = self.basis.clone();
            replay.advance_inner(original)
        } else {
            work = Box::new(SuspendedCounterPlacement {
                input: input.clone(),
                previous_decision: self.pending.clone(),
                choices: Vec::new(),
                limits: None,
            });
            self.advance_inner(input)
        };
        match result {
            Ok(mut candidate) => {
                candidate.next.execution.finish_counter_replacements()?;
                Ok(candidate)
            }
            Err(GameError::Effect(
                error @ (EffectError::CounterReplacementRequired(_)
                | EffectError::ReplacementPromptRequired(_)
                | EffectError::ReplacementSearchRequired(_)),
            )) => {
                let frame = match error {
                    EffectError::CounterReplacementRequired(choice) => {
                        work.limits = None;
                        RuleFrame::CounterReplacement(choice)
                    }
                    EffectError::ReplacementPromptRequired(choice) => {
                        let (frame, limits) = *choice;
                        work.limits = limits;
                        RuleFrame::PromptChoice(frame)
                    }
                    EffectError::ReplacementSearchRequired(frame) => {
                        work.limits = None;
                        RuleFrame::LibraryTop(*frame)
                    }
                    _ => unreachable!(),
                };
                let mut next = self.clone();
                next.basis.revision = self
                    .basis
                    .revision
                    .checked_add(1)
                    .ok_or(GameError::RevisionExhausted)?;
                next.bind_decision(frame)?;
                next.counter_replacement = Some(work);
                Ok(NativeCandidate {
                    base: CandidateBase::Advance(self.basis.clone()),
                    next,
                    facts: TransitionFacts::default(),
                })
            }
            Err(error) => Err(error),
        }
    }
}
