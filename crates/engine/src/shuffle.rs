//! Deterministic private shuffle entropy. The trusted host supplies independent
//! uniform secret words; shape validation cannot establish their randomness.
use crate::{
    object_identity::{GameObjects, ObjectId},
    priority::SeatId,
};
use sha2::{Digest, Sha256};
use std::{fmt, sync::Arc};

pub const ENTROPY_TAPE_KDF_DOMAIN: &str = "spellwake-entropy-v1:tape:";

/// Return one block of four little-endian words. The proof format uses the
/// canonical game UUID text and a big-endian u32 counter. The live reserve
/// uses the binary game ID and a big-endian u64 counter with its own seed.
#[must_use]
pub fn entropy_block(context: &[u8], seed: &[u8; 32], counter: &[u8]) -> [u64; 4] {
    let digest = Sha256::new()
        .chain_update(ENTROPY_TAPE_KDF_DOMAIN.as_bytes())
        .chain_update(context)
        .chain_update(seed)
        .chain_update(counter)
        .finalize();
    let (words, _) = digest[..].as_chunks::<8>();
    std::array::from_fn(|idx| u64::from_le_bytes(words[idx]))
}

/// Private, deterministic continuation of a finite opening. Only the current
/// four-word block is retained. Never serialize or include in debug output.
#[derive(Clone, PartialEq, Eq)]
struct Reserve {
    left: usize,
    game: [u8; 16],
    seed: [u8; 32],
    block: [u64; 4],
}
// Limit work on a single tentative input, including rejected words. There
// is no cumulative game limit. Resource exhaustion is never a partial result.
const RESERVE_INPUT_WORDS: usize = 1024 * 1024 / 8;
impl Reserve {
    fn word(&mut self, index: usize) -> Result<u64, EntropyError> {
        if index.is_multiple_of(4) {
            let block = u64::try_from(index / 4).map_err(|_| EntropyError::Capacity)?;
            self.block = entropy_block(&self.game, &self.seed, &block.to_be_bytes());
        }
        Ok(self.block[index % 4])
    }
}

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
        words: Arc::new(words.to_vec()),
        reserve: None,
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
        words: Arc::new(words.to_vec()),
        reserve: None,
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
        words: Arc::new(words.to_vec()),
        reserve: None,
        position: start_position,
    };
    let (won, next) = tape.flip_coin()?;
    Ok((won, next.position()))
}
#[derive(Clone, PartialEq, Eq)]
pub struct EntropyTape {
    words: Arc<Vec<u64>>,
    reserve: Option<Box<Reserve>>,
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
        Self {
            words: Arc::new(words),
            position: 0,
            reserve: None,
        }
    }
    pub(crate) fn bind_reserve(&mut self, game: u128, seed: [u8; 32]) -> Result<(), EntropyError> {
        if self.reserve.is_some() {
            return Err(EntropyError::InvalidBound);
        }
        self.reserve = Some(Box::new(Reserve {
            left: RESERVE_INPUT_WORDS,
            game: game.to_be_bytes(),
            seed,
            block: [0; 4],
        }));
        Ok(())
    }
    pub fn position(&self) -> usize {
        self.position
    }
    /// Number of pre-supplied words still available, excluding a reserve.
    pub fn remaining(&self) -> usize {
        self.words.len().saturating_sub(self.position)
    }
    /// Legacy finite tapes can be replenished only by the trusted host.
    #[must_use]
    pub fn needs_refill(&self, needed: usize) -> bool {
        self.reserve.is_none() && self.remaining() < needed
    }
    pub(crate) fn finish_input(&mut self) {
        if let Some(reserve) = self.reserve.as_mut() {
            reserve.left = RESERVE_INPUT_WORDS;
        }
    }
    fn require_draws(&self, count: usize) -> Result<(), EntropyError> {
        if self.needs_refill(count) {
            return Err(EntropyError::Exhausted);
        }
        if self
            .reserve
            .as_ref()
            .is_some_and(|reserve| reserve.left < count)
        {
            return Err(EntropyError::Capacity);
        }
        self.position
            .checked_add(count)
            .ok_or(EntropyError::Capacity)?;
        Ok(())
    }
    pub fn appended(&self, words: Vec<u64>) -> Result<Self, EntropyError> {
        if words.is_empty() {
            return Err(EntropyError::EmptySupply);
        }
        if self.reserve.is_some() {
            return Err(EntropyError::InvalidBound);
        }
        let mut next = self.clone();
        let prefix = Arc::make_mut(&mut next.words);
        prefix
            .try_reserve(words.len())
            .map_err(|_| EntropyError::Capacity)?;
        prefix.extend(words);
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
            if let Some(reserve) = self.reserve.as_mut() {
                reserve.left = reserve.left.checked_sub(1).ok_or(EntropyError::Capacity)?;
            }
            let word = if let Some(word) = self.words.get(self.position) {
                *word
            } else {
                self.reserve
                    .as_mut()
                    .ok_or(EntropyError::Exhausted)?
                    .word(self.position - self.words.len())?
            };
            self.position = self.position.checked_add(1).ok_or(EntropyError::Capacity)?;
            if u128::from(word) < limit {
                return usize::try_from(word % bound).map_err(|_| EntropyError::InvalidBound);
            }
        }
    }
    /// Draw from a provisional cursor, leaving the accepted prefix unchanged.
    pub(crate) fn uniform_indices(
        &self,
        bound: usize,
        count: usize,
    ) -> Result<(Vec<usize>, Self), EntropyError> {
        self.require_draws(count)?;
        let mut next = self.clone();
        let mut indices = Vec::new();
        indices
            .try_reserve_exact(count)
            .map_err(|_| EntropyError::Capacity)?;
        for _ in 0..count {
            indices.push(next.below(bound)?);
        }
        Ok((indices, next))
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

    /// One actual flip can correspond to many inspected coins. Retain the
    /// only possible outcome if all agree. Otherwise the flipper must choose.
    pub(crate) fn coin_group(&mut self, doublers: usize) -> Result<Option<bool>, EntropyError> {
        let shift = u32::try_from(doublers).map_err(|_| EntropyError::Capacity)?;
        let count = 1usize.checked_shl(shift).ok_or(EntropyError::Capacity)?;
        if count > RESERVE_INPUT_WORDS {
            return Err(EntropyError::Capacity);
        }
        self.require_draws(count)?;
        let first = self.below(2)? == 1;
        let mut mixed = false;
        for _ in 1..count {
            let won = self.below(2)? == 1;
            mixed |= won != first;
        }
        Ok((!mixed).then_some(first))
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

#[test]
fn opening_reserve_preserves_prefix_and_replays_across_boundaries() {
    let finite = EntropyTape::new(vec![4, u64::MAX]);
    assert_eq!(finite.uniform_indices(6, 3), Err(EntropyError::Exhausted));
    let mut live = finite.clone();
    live.bind_reserve(5, [37; 32]).unwrap();
    assert!(live.bind_reserve(5, [38; 32]).is_err());
    assert!(live.appended(vec![2]).is_err());
    let expected = EntropyTape::new(vec![
        4,
        u64::MAX,
        5691222816766128020,
        10155010800140155645,
        6405718897674110772,
        15857873357904693135,
        9815600717141412209,
        9134275145437365581,
        1744136547620759202,
        5244880051897508900,
    ]);
    let (actual, next) = live.uniform_indices(6, 9).unwrap();
    // u64::MAX is rejected by the d6 sampler before crossing the boundary.
    assert_eq!(next.position(), 10);
    assert_eq!(actual, expected.uniform_indices(6, 9).unwrap().0);
    let (mut joined, cut) = live.uniform_indices(6, 3).unwrap();
    let (tail, restored) = cut.uniform_indices(6, 6).unwrap();
    joined.extend(tail);
    assert_eq!(joined, actual);
    assert_eq!(restored, next);
    assert_eq!(live.position(), 0);
    assert_eq!(finite.remaining(), 2);
    assert!(!format!("{live:?}").contains("37, 37"));
    let (rolls, after) = live.uniform_indices(6, 70_000).unwrap();
    assert_eq!(rolls.len(), 70_000);
    assert!(after.position() > 70_000);
    assert_eq!(after.words.len(), 2);
    assert_eq!(
        after.uniform_indices(6, 70_000),
        Err(EntropyError::Capacity)
    );
    assert_eq!(
        after.uniform_indices(6, usize::MAX),
        Err(EntropyError::Capacity)
    );
    let mut resumed = after.clone();
    resumed.finish_input();
    let (_, end) = resumed.uniform_indices(6, 70_000).unwrap();
    assert_eq!(end.position(), after.position() + 70_000);
}

#[test]
fn coin_groups_consume_all_physical_flips_and_reject_unavailable_work() {
    let mut words = vec![0; 32];
    words[31] = 1;
    let mut tape = EntropyTape::new(words);
    assert_eq!(tape.coin_group(6), Err(EntropyError::Exhausted));
    assert_eq!(tape.coin_group(usize::MAX), Err(EntropyError::Capacity));
    assert_eq!(tape.position(), 0);
    assert_eq!(tape.coin_group(5), Ok(None));
    assert_eq!(tape.position(), 32);
    assert_eq!(EntropyTape::new(vec![1; 32]).coin_group(5), Ok(Some(true)));
    assert_eq!(EntropyTape::new(vec![0; 32]).coin_group(5), Ok(Some(false)));
}
