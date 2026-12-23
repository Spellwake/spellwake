//! Counter replacement choices are keyed to the exact would-be placement cut.
use super::*;
use crate::toolbox::{PromptChoiceFrame, PromptChoiceReply};

/// An action can interleave placement ordering and ordinary replacement
/// choices. Share one sequenced tape, checking the entire domain on replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReplacementAnswer {
    Counters(CounterReplacementChoice, usize),
    Search(Box<LibraryTopFrame>, Vec<ObjectId>),
    Prompt(
        Box<(PromptChoiceFrame, Option<PromptObjectLimits>)>,
        PromptChoiceReply,
    ),
}

/// An affected controller must choose where the additional +1/+1 counter
/// is inserted among the applicable doubling replacements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterReplacementChoice {
    pub(super) chooser: SeatId,
    pub(super) object: ObjectId,
    pub(super) original: PowerToughnessCounters,
    pub(super) doublers: usize,
    pub(super) ordinal: usize,
}

impl CounterReplacementChoice {
    pub fn chooser(&self) -> SeatId {
        self.chooser
    }
    pub fn object(&self) -> ObjectId {
        self.object
    }
    pub fn doublers(&self) -> usize {
        self.doublers
    }
    pub fn original(&self) -> &PowerToughnessCounters {
        &self.original
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct CounterOrderCursor {
    choices: Vec<ReplacementAnswer>,
    consumed: usize,
}

impl EffectWindow {
    pub(crate) fn prepare_counter_replacements(&mut self, choices: Vec<ReplacementAnswer>) {
        self.counter_order = CounterOrderCursor {
            choices,
            consumed: 0,
        };
    }

    pub(crate) fn finish_counter_replacements(&mut self) -> Result<(), EffectError> {
        if self.counter_order.consumed != self.counter_order.choices.len() {
            return Err(EffectError::InconsistentProgram);
        }
        self.counter_order = CounterOrderCursor::default();
        Ok(())
    }

    pub(super) fn replacement_search_reply(
        &mut self,
        frame: LibraryTopFrame,
    ) -> Result<Vec<ObjectId>, EffectError> {
        let ordinal = self.counter_order.consumed;
        let Some(answer) = self.counter_order.choices.get(ordinal) else {
            return Err(EffectError::ReplacementSearchRequired(Box::new(frame)));
        };
        let ReplacementAnswer::Search(expected, selected) = answer else {
            return Err(EffectError::InconsistentProgram);
        };
        if expected.as_ref() != &frame {
            return Err(EffectError::InconsistentProgram);
        }
        let eligible = frame.eligible_results();
        let max = if frame.is_bounded_batch_search() {
            frame.search_batch_limit()
        } else {
            1
        }
        .min(eligible.len());
        if selected.len() > max
            || frame.requires_search_result() && selected.len() != max
            || selected
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != selected.len()
            || !selected.iter().all(|id| eligible.contains(id))
        {
            return Err(EffectError::InvalidLibraryPartition);
        }
        self.counter_order.consumed += 1;
        Ok(selected.clone())
    }

    pub(super) fn replacement_prompt_reply(
        &mut self,
        frame: PromptChoiceFrame,
        limits: Option<PromptObjectLimits>,
    ) -> Result<PromptChoiceReply, EffectError> {
        let ordinal = self.counter_order.consumed;
        let Some(answer) = self.counter_order.choices.get(ordinal) else {
            return Err(EffectError::ReplacementPromptRequired(Box::new((
                frame, limits,
            ))));
        };
        let ReplacementAnswer::Prompt(expected, reply) = answer else {
            return Err(EffectError::InconsistentProgram);
        };
        if expected.0 != frame || expected.1 != limits {
            return Err(EffectError::InconsistentProgram);
        }
        crate::toolbox::choice::validate_prompt_reply(&frame, reply)?;
        self.counter_order.consumed += 1;
        Ok(reply.clone())
    }

    pub(super) fn counter_replacement_order(
        &mut self,
        chooser: SeatId,
        object: ObjectId,
        original: PowerToughnessCounters,
        doublers: usize,
    ) -> Result<usize, EffectError> {
        let ordinal = self.counter_order.consumed;
        let frame = CounterReplacementChoice {
            chooser,
            object,
            original,
            doublers,
            ordinal,
        };
        let Some(choice) = self.counter_order.choices.get(ordinal) else {
            return Err(EffectError::CounterReplacementRequired(frame));
        };
        let ReplacementAnswer::Counters(expected, before_addition) = choice else {
            return Err(EffectError::InconsistentProgram);
        };
        if expected != &frame || *before_addition > doublers {
            return Err(EffectError::InconsistentProgram);
        }
        self.counter_order.consumed = ordinal
            .checked_add(1)
            .ok_or(EffectError::InconsistentProgram)?;
        Ok(*before_addition)
    }
}
