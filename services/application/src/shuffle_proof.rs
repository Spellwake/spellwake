//! Cryptographic commit-reveal shuffle verification for `fisher-yates-u64-tail-v1`.
//!
//! Commitment is published atomically at game opening (`accept_reserved_game`) as
//! `SHA-256("spellwake-entropy-v1:" || game_id || master_seed_hex)`.
//! `master_seed_hex` is revealed strictly after the entire Match reaches a terminal state
//! (never mid-BO3 after Game 1, and never to eliminated Commander seats while a pod is live).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spellwake_engine::shuffle::{
    ENTROPY_COMMITMENT_DOMAIN, EntropyDrawKind, EntropyDrawRecord, SHUFFLE_ALGORITHM,
    replay_flip_coin, replay_shuffle, replay_uniform_index, verify_contiguous_tape,
};
use std::{error::Error, fmt};
use uuid::Uuid;

/// Domain prefix for deterministic SHA-256 counter-mode `EntropyTape` derivation.
pub use spellwake_engine::shuffle::ENTROPY_TAPE_KDF_DOMAIN;
/// Domain prefix for deterministic committed Game 1 opening d20 play/draw rolls.
pub const ENTROPY_OPENING_D20_DOMAIN: &str = "spellwake-entropy-v1:opening-d20:";

/// Unbiased u32 rejection limit for uniform d20 rolls: `floor(2^32 / 20) * 20`.
const OPENING_D20_REJECTION_LIMIT: u32 = 4_294_967_280;

/// Typed error when verifying a game's cryptographic commit-reveal shuffle bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShuffleProofError {
    InvalidSeedHex,
    UnsupportedAlgorithm(String),
    CommitmentMismatch,
    NonContiguousTape,
    OpeningRollReplayMismatch,
    ShuffleReplayMismatch { index: usize },
    DrawReplayMismatch { index: usize },
}

impl fmt::Display for ShuffleProofError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSeedHex => f.write_str("master seed must be 64 lowercase hex characters"),
            Self::UnsupportedAlgorithm(alg) => {
                write!(f, "unsupported shuffle algorithm: {alg}")
            }
            Self::CommitmentMismatch => {
                f.write_str("revealed master seed does not match pre-game commitment")
            }
            Self::NonContiguousTape => {
                f.write_str("entropy draw records do not cover [0..final_position] contiguously")
            }
            Self::OpeningRollReplayMismatch => {
                f.write_str("committed opening d20 play/draw roll does not match master seed")
            }
            Self::ShuffleReplayMismatch { index } => {
                write!(
                    f,
                    "shuffle #{index} replay does not match recorded library order"
                )
            }
            Self::DrawReplayMismatch { index } => {
                write!(
                    f,
                    "random draw #{index} replay does not match recorded outcome"
                )
            }
        }
    }
}

impl Error for ShuffleProofError {}

/// Compute the canonical pre-game SHA-256 commitment hex digest:
/// `SHA-256("spellwake-entropy-v1:" || game_id || master_seed_hex)`.
#[must_use]
pub fn compute_seed_commitment(game_id: Uuid, master_seed_hex: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(ENTROPY_COMMITMENT_DOMAIN.as_bytes());
    hasher.update(game_id.hyphenated().to_string().as_bytes());
    hasher.update(master_seed_hex.as_bytes());
    hex_lower(&hasher.finalize())
}

/// Parse a canonical 64-lowercase-hex master seed into 32 bytes.
///
/// # Errors
/// Returns [`ShuffleProofError::InvalidSeedHex`] if the string is not 64 lowercase hex characters.
pub fn parse_master_seed(master_seed_hex: &str) -> Result<[u8; 32], ShuffleProofError> {
    let bytes = master_seed_hex.as_bytes();
    if bytes.len() != 64 {
        return Err(ShuffleProofError::InvalidSeedHex);
    }
    let mut out = [0u8; 32];
    let (pairs, _) = bytes.as_chunks::<2>();
    for (slot, &[hi_byte, lo_byte]) in out.iter_mut().zip(pairs) {
        let hi = decode_lower_hex_nibble(hi_byte).ok_or(ShuffleProofError::InvalidSeedHex)?;
        let lo = decode_lower_hex_nibble(lo_byte).ok_or(ShuffleProofError::InvalidSeedHex)?;
        *slot = (hi << 4) | lo;
    }
    Ok(out)
}

/// Deterministically derive `count` 64-bit little-endian `EntropyTape` words from
/// `(game_id, master_seed)` using SHA-256 counter-mode KDF.
///
/// Matches the browser Web Crypto verifier bit-for-bit (`SHA-256("spellwake-entropy-v1:tape:" ||
/// game_id_utf8 || master_seed_32 || block_index_u32_be)` -> 4 little-endian `u64` words/block).
#[must_use]
pub fn derive_entropy_words(game_id: Uuid, master_seed: &[u8; 32], count: usize) -> Vec<u64> {
    let mut words = Vec::with_capacity(count);
    let game_str = game_id.hyphenated().to_string();
    let mut block_index = 0u32;
    while words.len() < count {
        let block = spellwake_engine::shuffle::entropy_block(
            game_str.as_bytes(),
            master_seed,
            &block_index.to_be_bytes(),
        );
        words.extend(block.into_iter().take(count - words.len()));
        block_index = block_index
            .checked_add(1)
            .expect("entropy block index overflow");
    }
    words
}

/// Wire kind for a logged `EntropyTape` draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WireDrawKind {
    Shuffle,
    UniformIndex,
    CoinFlip,
}

impl From<WireDrawKind> for EntropyDrawKind {
    fn from(value: WireDrawKind) -> Self {
        match value {
            WireDrawKind::Shuffle => Self::Shuffle,
            WireDrawKind::UniformIndex => Self::UniformIndex,
            WireDrawKind::CoinFlip => Self::CoinFlip,
        }
    }
}

/// Wire entry for one logged entropy span (`Shuffle`, `UniformIndex`, or `CoinFlip`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedDrawEntry {
    pub kind: WireDrawKind,
    pub entropy_start: usize,
    pub entropy_end: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Vec<u64>>,
}

/// Deterministically derive one unbiased d20 roll (`1..=20`) from the pre-game
/// committed `(game_id, master_seed_hex)` for `(round_index, seat_pos)`.
///
/// Matches Postgres `app.derive_committed_opening_d20` and the browser Web Crypto
/// verifier bit-for-bit.
#[must_use]
pub fn derive_opening_d20_roll(
    game_id: Uuid,
    master_seed_hex: &str,
    round_index: usize,
    seat_pos: usize,
) -> u8 {
    let game_str = game_id.hyphenated().to_string();
    let mut attempt = 0u32;
    loop {
        let mut hasher = Sha256::new();
        hasher.update(ENTROPY_OPENING_D20_DOMAIN.as_bytes());
        hasher.update(game_str.as_bytes());
        hasher.update(b":");
        hasher.update(master_seed_hex.as_bytes());
        hasher.update(b":");
        hasher.update(round_index.to_string().as_bytes());
        hasher.update(b":");
        hasher.update(seat_pos.to_string().as_bytes());
        hasher.update(b":");
        hasher.update(attempt.to_string().as_bytes());
        let digest = hasher.finalize();
        let word = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
        if word < OPENING_D20_REJECTION_LIMIT {
            return u8::try_from((word % 20) + 1).expect("d20 roll always fits in u8");
        }
        attempt = attempt
            .checked_add(1)
            .expect("opening d20 rejection attempt overflow");
    }
}

/// Deterministically replay all Game 1 opening d20 tiebreaker rounds for ordered `seat_ids`,
/// returning `(roll_rounds, chooser_seat_id)`.
///
/// # Errors
/// Returns [`ShuffleProofError::OpeningRollReplayMismatch`] if `seat_ids` has fewer than 2
/// or more than 6 seats, or contains duplicate seat IDs.
pub fn replay_opening_d20_rolls(
    game_id: Uuid,
    master_seed_hex: &str,
    seat_ids: &[Uuid],
) -> Result<(Vec<Vec<u8>>, Uuid), ShuffleProofError> {
    if !(2..=6).contains(&seat_ids.len()) {
        return Err(ShuffleProofError::OpeningRollReplayMismatch);
    }
    let unique_count = seat_ids
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    if unique_count != seat_ids.len() {
        return Err(ShuffleProofError::OpeningRollReplayMismatch);
    }

    let mut contenders: Vec<Uuid> = seat_ids.to_vec();
    let mut rounds: Vec<Vec<u8>> = Vec::new();
    let mut round_index = 0usize;

    while contenders.len() > 1 {
        let round_rolls: Vec<u8> = (0..contenders.len())
            .map(|seat_pos| {
                derive_opening_d20_roll(game_id, master_seed_hex, round_index, seat_pos)
            })
            .collect();
        let highest = round_rolls.iter().copied().max().unwrap_or(0);
        contenders = contenders
            .into_iter()
            .zip(&round_rolls)
            .filter_map(|(seat, &face)| (face == highest).then_some(seat))
            .collect();
        rounds.push(round_rolls);
        round_index = round_index.saturating_add(1);
    }

    let chooser = contenders
        .first()
        .copied()
        .ok_or(ShuffleProofError::OpeningRollReplayMismatch)?;
    Ok((rounds, chooser))
}

/// Wire proof payload for Game 1 committed opening d20 play/draw rolls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpeningRollProof {
    pub seat_ids: Vec<Uuid>,
    pub roll_rounds: Vec<Vec<u8>>,
    pub chooser_seat_id: Uuid,
}

/// Post-match revealed commit-reveal proof bundle for one completed game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShuffleProofBundle {
    pub game_id: Uuid,
    pub algorithm: String,
    pub seed_commitment: String,
    pub master_seed: String,
    pub final_entropy_position: usize,
    pub draws: Vec<VerifiedDrawEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_roll: Option<OpeningRollProof>,
}

/// Summary returned after verifying a complete [`ShuffleProofBundle`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShuffleVerificationResult {
    pub commitment_verified: bool,
    pub contiguous_tape_verified: bool,
    pub opening_roll_verified: bool,
    pub shuffles_verified: usize,
    pub random_draws_verified: usize,
    pub final_entropy_position: usize,
}

/// Verify a post-match revealed commit-reveal shuffle bundle end-to-end.
///
/// # Errors
/// Rejects malformed seeds, mismatched SHA-256 commitments, non-contiguous tape spans,
/// tampered Game 1 opening d20 rolls, or any shuffle / coin-flip / uniform-index draw
/// whose replay diverges from the tape.
pub fn verify_shuffle_proof(
    bundle: &ShuffleProofBundle,
) -> Result<ShuffleVerificationResult, ShuffleProofError> {
    if bundle.algorithm != SHUFFLE_ALGORITHM {
        return Err(ShuffleProofError::UnsupportedAlgorithm(
            bundle.algorithm.clone(),
        ));
    }
    let master_seed_bytes = parse_master_seed(&bundle.master_seed)?;
    let expected_commitment = compute_seed_commitment(bundle.game_id, &bundle.master_seed);
    if expected_commitment != bundle.seed_commitment {
        return Err(ShuffleProofError::CommitmentMismatch);
    }

    let opening_roll_verified = if let Some(opening) = &bundle.opening_roll {
        let (expected_rounds, expected_chooser) =
            replay_opening_d20_rolls(bundle.game_id, &bundle.master_seed, &opening.seat_ids)?;
        if expected_rounds != opening.roll_rounds || expected_chooser != opening.chooser_seat_id {
            return Err(ShuffleProofError::OpeningRollReplayMismatch);
        }
        true
    } else {
        false
    };

    let engine_records: Vec<EntropyDrawRecord> = bundle
        .draws
        .iter()
        .map(|draw| EntropyDrawRecord {
            kind: draw.kind.into(),
            entropy_start: draw.entropy_start,
            entropy_end: draw.entropy_end,
            bound: draw.bound,
            outcome: draw.outcome,
        })
        .collect();
    if !verify_contiguous_tape(&engine_records, bundle.final_entropy_position) {
        return Err(ShuffleProofError::NonContiguousTape);
    }

    let words = derive_entropy_words(
        bundle.game_id,
        &master_seed_bytes,
        bundle.final_entropy_position,
    );

    let mut shuffles_verified = 0usize;
    let mut random_draws_verified = 0usize;

    for (index, draw) in bundle.draws.iter().enumerate() {
        match draw.kind {
            WireDrawKind::Shuffle => {
                let (Some(before), Some(after)) = (&draw.before, &draw.after) else {
                    return Err(ShuffleProofError::ShuffleReplayMismatch { index });
                };
                let (replayed, end) = replay_shuffle(&words, draw.entropy_start, before)
                    .map_err(|_| ShuffleProofError::ShuffleReplayMismatch { index })?;
                if replayed != *after || end != draw.entropy_end {
                    return Err(ShuffleProofError::ShuffleReplayMismatch { index });
                }
                shuffles_verified += 1;
            }
            WireDrawKind::UniformIndex => {
                let (Some(bound), Some(expected)) = (draw.bound, draw.outcome) else {
                    return Err(ShuffleProofError::DrawReplayMismatch { index });
                };
                let (replayed, end) = replay_uniform_index(&words, draw.entropy_start, bound)
                    .map_err(|_| ShuffleProofError::DrawReplayMismatch { index })?;
                if replayed != expected || end != draw.entropy_end {
                    return Err(ShuffleProofError::DrawReplayMismatch { index });
                }
                random_draws_verified += 1;
            }
            WireDrawKind::CoinFlip => {
                let Some(expected) = draw.outcome else {
                    return Err(ShuffleProofError::DrawReplayMismatch { index });
                };
                let (won, end) = replay_flip_coin(&words, draw.entropy_start)
                    .map_err(|_| ShuffleProofError::DrawReplayMismatch { index })?;
                if usize::from(won) != expected || end != draw.entropy_end {
                    return Err(ShuffleProofError::DrawReplayMismatch { index });
                }
                random_draws_verified += 1;
            }
        }
    }

    Ok(ShuffleVerificationResult {
        commitment_verified: true,
        contiguous_tape_verified: true,
        opening_roll_verified,
        shuffles_verified,
        random_draws_verified,
        final_entropy_position: bundle.final_entropy_position,
    })
}

fn decode_lower_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[test]
fn proof_word_order_matches_the_original_v1_format() {
    assert_eq!(
        derive_entropy_words(Uuid::from_u128(5), &[37; 32], 7),
        vec![
            7634720739327679826,
            6415597462996185154,
            1382568770197486133,
            4693401414646534466,
            13426141910628153179,
            6210148134516234507,
            6350707913690767744
        ]
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_reveal_verifies_contiguous_shuffles_and_random_draws_and_detects_tampering() {
        let game_id = Uuid::parse_str("11111111-2222-4333-8444-555555555555").unwrap();
        let master_seed = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let seed_bytes = parse_master_seed(master_seed).unwrap();
        let commitment = compute_seed_commitment(game_id, master_seed);

        let words = derive_entropy_words(game_id, &seed_bytes, 64);
        let before: Vec<u64> = (1..=10).collect();
        let (after, end1) = replay_shuffle(&words, 0, &before).unwrap();
        let (coin, end2) = replay_flip_coin(&words, end1).unwrap();
        let (pick, end3) = replay_uniform_index(&words, end2, 7).unwrap();

        let seat_a = Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap();
        let seat_b = Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").unwrap();
        let (opening_rounds, opening_chooser) =
            replay_opening_d20_rolls(game_id, master_seed, &[seat_a, seat_b]).unwrap();

        let bundle = ShuffleProofBundle {
            game_id,
            algorithm: SHUFFLE_ALGORITHM.to_owned(),
            seed_commitment: commitment.clone(),
            master_seed: master_seed.to_owned(),
            final_entropy_position: end3,
            opening_roll: Some(OpeningRollProof {
                seat_ids: vec![seat_a, seat_b],
                roll_rounds: opening_rounds.clone(),
                chooser_seat_id: opening_chooser,
            }),
            draws: vec![
                VerifiedDrawEntry {
                    kind: WireDrawKind::Shuffle,
                    entropy_start: 0,
                    entropy_end: end1,
                    bound: None,
                    outcome: None,
                    before: Some(before),
                    after: Some(after),
                },
                VerifiedDrawEntry {
                    kind: WireDrawKind::CoinFlip,
                    entropy_start: end1,
                    entropy_end: end2,
                    bound: Some(2),
                    outcome: Some(usize::from(coin)),
                    before: None,
                    after: None,
                },
                VerifiedDrawEntry {
                    kind: WireDrawKind::UniformIndex,
                    entropy_start: end2,
                    entropy_end: end3,
                    bound: Some(7),
                    outcome: Some(pick),
                    before: None,
                    after: None,
                },
            ],
        };

        let result = verify_shuffle_proof(&bundle).unwrap();
        assert!(result.commitment_verified);
        assert!(result.contiguous_tape_verified);
        assert!(result.opening_roll_verified);
        assert_eq!(result.shuffles_verified, 1);
        assert_eq!(result.random_draws_verified, 2);

        // Tampering with the committed opening d20 roll fails verification.
        let mut bad_opening = bundle.clone();
        bad_opening.opening_roll.as_mut().unwrap().chooser_seat_id = if opening_chooser == seat_a {
            seat_b
        } else {
            seat_a
        };
        assert_eq!(
            verify_shuffle_proof(&bad_opening),
            Err(ShuffleProofError::OpeningRollReplayMismatch)
        );

        // Tampering with the revealed seed fails commitment verification.
        let mut bad_seed = bundle.clone();
        bad_seed.master_seed =
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff".to_owned();
        assert_eq!(
            verify_shuffle_proof(&bad_seed),
            Err(ShuffleProofError::CommitmentMismatch)
        );

        // Tampering with a shuffled card order fails replay verification.
        let mut tampered_order = bundle.clone();
        tampered_order.draws[0].after.as_mut().unwrap().swap(0, 1);
        assert_eq!(
            verify_shuffle_proof(&tampered_order),
            Err(ShuffleProofError::ShuffleReplayMismatch { index: 0 })
        );

        // Leaving a hidden gap in the tape fails contiguous verification.
        let mut hidden_burn = bundle;
        hidden_burn.final_entropy_position += 1;
        assert_eq!(
            verify_shuffle_proof(&hidden_burn),
            Err(ShuffleProofError::NonContiguousTape)
        );
    }
}
