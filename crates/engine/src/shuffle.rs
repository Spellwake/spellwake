//! Deterministic private shuffle entropy. The trusted host supplies independent
//! uniform secret words; shape validation cannot establish their randomness.
use crate::{
    object_identity::{GameObjects, ObjectId},
    priority::SeatId,
};
use std::fmt;

pub const SHUFFLE_ALGORITHM: &str = "fisher-yates-u64-tail-v1";
pub const ENTROPY_COMMITMENT_DOMAIN: &str = "spellwake-entropy-v1:";

/// Every consumer of the deterministic `EntropyTape` records its span so commit-reveal
/// verification can prove contiguous `[0..final_position]` coverage with zero hidden draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntropyDrawKind {
    Shuffle,
    UniformIndex,
    CoinFlip,
}

/// Logged span consumed from an `EntropyTape` by any random engine operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntropyDrawRecord {
    pub kind: EntropyDrawKind,
    pub entropy_start: usize,
    pub entropy_end: usize,
    pub bound: Option<usize>,
    pub outcome: Option<usize>,
}

/// Verify that logged entropy draws form an unbroken, non-overlapping partition of
/// `[0..final_position]`.
#[must_use]
pub fn verify_contiguous_tape(records: &[EntropyDrawRecord], final_position: usize) -> bool {
    let mut cursor = 0usize;
    for record in records {
        if record.entropy_start != cursor || record.entropy_end < record.entropy_start {
            return false;
        }
        cursor = record.entropy_end;
    }
    cursor == final_position
}

/// Deterministically replay a single `fisher-yates-u64-tail-v1` shuffle starting at
/// `start_position` on raw tape `words`, returning `(replayed_order, end_position)`.
///
/// # Errors
/// Returns [`EntropyError`] if `start_position > words.len()` or the tape runs out of words.
pub fn replay_shuffle<T: Clone>(
    words: &[u64],
    start_position: usize,
    before: &[T],
) -> Result<(Vec<T>, usize), EntropyError> {
    if start_position > words.len() {
        return Err(EntropyError::Exhausted);
    }
    let mut tape = EntropyTape {
        words: words.to_vec(),
        position: start_position,
    };
    let mut order = before.to_vec();
    for index in (1..order.len()).rev() {
        let selected = tape.below(index + 1)?;
        order.swap(index, selected);
    }
    Ok((order, tape.position()))
}

/// Deterministically replay a `uniform_index` draw starting at `start_position`.
///
/// # Errors
/// Returns [`EntropyError`] if `bound == 0`, `start_position > words.len()`, or words exhaust.
pub fn replay_uniform_index(
    words: &[u64],
    start_position: usize,
    bound: usize,
) -> Result<(usize, usize), EntropyError> {
    if start_position > words.len() {
        return Err(EntropyError::Exhausted);
    }
    let tape = EntropyTape {
        words: words.to_vec(),
        position: start_position,
    };
    let (index, next) = tape.uniform_index(bound)?;
    Ok((index, next.position()))
}

/// Deterministically replay a `flip_coin` draw starting at `start_position`.
///
/// # Errors
/// Returns [`EntropyError`] if `start_position > words.len()` or words exhaust.
pub fn replay_flip_coin(
    words: &[u64],
    start_position: usize,
) -> Result<(bool, usize), EntropyError> {
    if start_position > words.len() {
        return Err(EntropyError::Exhausted);
    }
    let tape = EntropyTape {
        words: words.to_vec(),
        position: start_position,
    };
    let (won, next) = tape.flip_coin()?;
    Ok((won, next.position()))
}
#[derive(Clone, PartialEq, Eq)]
pub struct EntropyTape {
    words: Vec<u64>,
    position: usize,
}
impl fmt::Debug for EntropyTape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EntropyTape")
            .field("position", &self.position)
            .field("available", &self.remaining())
            .finish_non_exhaustive()
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntropyError {
    Exhausted,
    InvalidBound,
    Capacity,
    EmptySupply,
}
impl EntropyTape {
    pub fn new(words: Vec<u64>) -> Self {
        Self { words, position: 0 }
    }
    pub fn position(&self) -> usize {
        self.position
    }
    pub fn remaining(&self) -> usize {
        self.words.len() - self.position
    }
    pub fn appended(&self, words: Vec<u64>) -> Result<Self, EntropyError> {
        if words.is_empty() {
            return Err(EntropyError::EmptySupply);
        }
        let mut next = self.clone();
        next.words
            .try_reserve(words.len())
            .map_err(|_| EntropyError::Capacity)?;
        next.words.extend(words);
        Ok(next)
    }
    fn below(&mut self, bound: usize) -> Result<usize, EntropyError> {
        let bound = u64::try_from(bound).map_err(|_| EntropyError::InvalidBound)?;
        if bound == 0 {
            return Err(EntropyError::InvalidBound);
        }
        let domain = 1u128 << 64;
        let limit = (domain / u128::from(bound)) * u128::from(bound);
        loop {
            let word = *self
                .words
                .get(self.position)
                .ok_or(EntropyError::Exhausted)?;
            self.position += 1;
            if u128::from(word) < limit {
                return usize::try_from(word % bound).map_err(|_| EntropyError::InvalidBound);
            }
        }
    }
    pub(crate) fn uniform_index(&self, bound: usize) -> Result<(usize, Self), EntropyError> {
        let mut next = self.clone();
        let index = next.below(bound)?;
        Ok((index, next))
    }

    pub fn uniform_index_recorded(
        &self,
        bound: usize,
    ) -> Result<(usize, Self, EntropyDrawRecord), EntropyError> {
        let start = self.position;
        let (index, next) = self.uniform_index(bound)?;
        let record = EntropyDrawRecord {
            kind: EntropyDrawKind::UniformIndex,
            entropy_start: start,
            entropy_end: next.position,
            bound: Some(bound),
            outcome: Some(index),
        };
        Ok((index, next, record))
    }

    pub(crate) fn flip_coin(&self) -> Result<(bool, Self), EntropyError> {
        let mut next = self.clone();
        let won = next.below(2)? == 1;
        Ok((won, next))
    }

    pub fn flip_coin_recorded(&self) -> Result<(bool, Self, EntropyDrawRecord), EntropyError> {
        let start = self.position;
        let (won, next) = self.flip_coin()?;
        let record = EntropyDrawRecord {
            kind: EntropyDrawKind::CoinFlip,
            entropy_start: start,
            entropy_end: next.position,
            bound: Some(2),
            outcome: Some(usize::from(won)),
        };
        Ok((won, next, record))
    }
    pub(crate) fn shuffled(
        &self,
        mut order: Vec<ObjectId>,
    ) -> Result<(Vec<ObjectId>, Self), EntropyError> {
        let mut next = self.clone();
        for index in (1..order.len()).rev() {
            let selected = next.below(index + 1)?;
            order.swap(index, selected);
        }
        Ok((order, next))
    }
}
/// Private current-input fact, including empty/single-card shuffle events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShuffleRecord {
    pub player: SeatId,
    pub algorithm: &'static str,
    pub before: Vec<ObjectId>,
    pub after: Vec<ObjectId>,
    pub entropy_start: usize,
    pub entropy_end: usize,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryShuffle {
    pub next: GameObjects,
    pub entropy: EntropyTape,
    pub record: ShuffleRecord,
}
