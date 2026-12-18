//! Limited Play engine contracts: Booster Draft (2-8 seats + AI bot drafters),
//! 24/7 pod-draft -> Async 3-match Draft League, 6-pack Sealed & Async 5-match
//! Sealed Leagues, Prerelease (including 2HG), Cube Draft / CubeCobra import,
//! and exact coin-conserving Open Play vs Collection Play payout tables.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Supported Limited event variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitedVariant {
    BoosterDraft,
    SealedDeck,
    PrereleaseSealed,
    CubeDraft,
}

/// Match scheduling structure after draft/pool opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitedMatchStructure {
    /// Traditional in-pod Swiss rounds.
    PodSwiss,
    /// Cross-pod asynchronous league (3 matches for Draft, 5 matches for Sealed).
    AsyncLeague,
}

/// Economic fee, burn, and ownership boundary for a Limited event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitedEconomyMode {
    /// Free phantom play in Open Play (zero coins, zero prizes, open to all).
    OpenFree,
    /// Low-stakes phantom pod open to Day-1 / trade-restricted accounts (500 coins, 75 burn, flat return <= entry).
    NewPlayerPhantomDraft,
    /// Standard Collection Play Phantom Draft (1,500 coins, 225 burn, 15% sink).
    CollectionPhantomDraft,
    /// Collection Play Phantom Sealed 5-match Async League (2,000 coins, 300 burn, 15% sink).
    CollectionPhantomSealed,
    /// Collection Play Keeper Draft (3 owned Supply Shop packs + 600 coins, 200 coin burn; keep drafted cards).
    CollectionKeeperDraft,
    /// Collection Play Keeper Sealed (6 owned Supply Shop packs + 600 coins, 200 coin burn; keep opened cards).
    CollectionKeeperSealed,
}

/// Entry requirements and fee/burn schedule for a Limited economy mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitedEntrySchedule {
    pub entry_coins: u64,
    pub entry_pack_count: u8,
    pub burn_coins: u64,
    pub house_bonus_coins: u64,
    pub keeps_cards: bool,
    pub requires_maturity: bool,
    pub league_match_count: u8,
}

impl LimitedEconomyMode {
    #[must_use]
    pub const fn entry_schedule(self) -> LimitedEntrySchedule {
        match self {
            Self::OpenFree => LimitedEntrySchedule {
                entry_coins: 0,
                entry_pack_count: 0,
                burn_coins: 0,
                house_bonus_coins: 0,
                keeps_cards: false,
                requires_maturity: false,
                league_match_count: 3,
            },
            Self::NewPlayerPhantomDraft => LimitedEntrySchedule {
                entry_coins: 500,
                entry_pack_count: 0,
                burn_coins: 75,
                house_bonus_coins: 0,
                keeps_cards: false,
                requires_maturity: false,
                league_match_count: 3,
            },
            Self::CollectionPhantomDraft => LimitedEntrySchedule {
                entry_coins: 1_500,
                entry_pack_count: 0,
                burn_coins: 225,
                house_bonus_coins: 0,
                keeps_cards: false,
                requires_maturity: true,
                league_match_count: 3,
            },
            Self::CollectionPhantomSealed => LimitedEntrySchedule {
                entry_coins: 2_000,
                entry_pack_count: 0,
                burn_coins: 300,
                house_bonus_coins: 0,
                keeps_cards: false,
                requires_maturity: true,
                league_match_count: 5,
            },
            Self::CollectionKeeperDraft => LimitedEntrySchedule {
                entry_coins: 600,
                entry_pack_count: 3,
                burn_coins: 0,
                house_bonus_coins: 200,
                keeps_cards: true,
                requires_maturity: true,
                league_match_count: 3,
            },
            Self::CollectionKeeperSealed => LimitedEntrySchedule {
                entry_coins: 600,
                entry_pack_count: 6,
                burn_coins: 0,
                house_bonus_coins: 250,
                keeps_cards: true,
                requires_maturity: true,
                league_match_count: 5,
            },
        }
    }
}

/// Errors returned by Limited draft, deck validation, Cube import, or payout calculation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LimitedError {
    InvalidSeatCount(usize),
    InvalidRoundCount(usize),
    InvalidPackSize(usize),
    SeatOutOfRange(usize),
    CardNotInPack(String),
    AlreadyPickedThisStep(usize),
    DraftAlreadyComplete,
    DeckTooSmall {
        found: u32,
        minimum: u32,
    },
    QuantityOverflow,
    CardExceedsPool {
        card_id: String,
        requested: u32,
        available: u32,
    },
    EmptyCubeList,
    CubeSizeOutOfBounds {
        found: usize,
        min: usize,
        max: usize,
    },
    InvalidPayoutConservation,
}

impl std::fmt::Display for LimitedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSeatCount(n) => write!(f, "draft pod requires 2 to 8 seats, got {n}"),
            Self::InvalidRoundCount(n) => write!(f, "draft requires 1 to 6 rounds, got {n}"),
            Self::InvalidPackSize(n) => write!(
                f,
                "draft pack size must be equal per round and 1..=20, got {n}"
            ),
            Self::SeatOutOfRange(s) => write!(f, "seat index {s} is out of range"),
            Self::CardNotInPack(id) => write!(f, "card {id} is not in the seat's current pack"),
            Self::AlreadyPickedThisStep(s) => write!(f, "seat {s} already submitted a pick"),
            Self::DraftAlreadyComplete => write!(f, "draft is already complete"),
            Self::DeckTooSmall { found, minimum } => {
                write!(
                    f,
                    "limited main deck has {found} cards; minimum is {minimum}"
                )
            }
            Self::QuantityOverflow => write!(f, "limited deck quantity overflow"),
            Self::CardExceedsPool {
                card_id,
                requested,
                available,
            } => write!(
                f,
                "card {card_id} requests {requested} copies but pool contains {available}"
            ),
            Self::EmptyCubeList => write!(f, "cube list cannot be empty"),
            Self::CubeSizeOutOfBounds { found, min, max } => {
                write!(
                    f,
                    "cube list has {found} cards; supported range is {min}..={max}"
                )
            }
            Self::InvalidPayoutConservation => {
                write!(f, "limited payouts violate coin conservation")
            }
        }
    }
}

impl std::error::Error for LimitedError {}

/// One card inside a draft pack with deterministic heuristic metadata for AI bot drafters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftCard {
    pub card_id: String,
    pub name: String,
    pub colors: Vec<char>,
    pub rarity_rank: u8, // 1=common, 2=uncommon, 3=rare, 4=mythic
    pub power_score: u16,
}

/// Controller type for a draft pod seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftSeatController {
    Human,
    AiBot,
}

/// Pass direction for a booster draft round (Round 1 Left, Round 2 Right, Round 3 Left).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassDirection {
    Left,
    Right,
}

/// Deterministic 2-8 seat Booster / Cube Draft state machine with optional AI bot seats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftPodState {
    pub seats: Vec<DraftSeatController>,
    pub round: u8,
    pub total_rounds: u8,
    pub pick_in_round: u8,
    pub current_packs: Vec<Vec<DraftCard>>,
    pub pending_round_packs: Vec<Vec<Vec<DraftCard>>>,
    pub drafted_pools: Vec<Vec<DraftCard>>,
    pub picked_this_step: Vec<bool>,
    pub completed: bool,
}

impl DraftPodState {
    /// Initialize a multi-round draft pod from pre-dealt booster packs (`packs_by_round[round][seat]`).
    /// Enforces `2..=8` seats, `1..=6` rounds, and uniform `1..=20` pack sizes across seats per round.
    pub fn new(
        seats: Vec<DraftSeatController>,
        mut packs_by_round: Vec<Vec<Vec<DraftCard>>>,
    ) -> Result<Self, LimitedError> {
        let seat_count = seats.len();
        if !(2..=8).contains(&seat_count) {
            return Err(LimitedError::InvalidSeatCount(seat_count));
        }
        if !(1..=6).contains(&packs_by_round.len()) {
            return Err(LimitedError::InvalidRoundCount(packs_by_round.len()));
        }
        for round_packs in &packs_by_round {
            if round_packs.len() != seat_count {
                return Err(LimitedError::InvalidSeatCount(round_packs.len()));
            }
            let expected_len = round_packs[0].len();
            if expected_len == 0 || expected_len > 20 {
                return Err(LimitedError::InvalidPackSize(expected_len));
            }
            for pack in round_packs {
                if pack.len() != expected_len {
                    return Err(LimitedError::InvalidPackSize(pack.len()));
                }
            }
        }
        let total_rounds = u8::try_from(packs_by_round.len())
            .map_err(|_| LimitedError::InvalidRoundCount(packs_by_round.len()))?;
        let current_packs = packs_by_round.remove(0);
        Ok(Self {
            seats,
            round: 1,
            total_rounds,
            pick_in_round: 1,
            current_packs,
            pending_round_packs: packs_by_round,
            drafted_pools: vec![Vec::new(); seat_count],
            picked_this_step: vec![false; seat_count],
            completed: false,
        })
    }

    #[must_use]
    pub const fn pass_direction(&self) -> PassDirection {
        if self.round % 2 == 1 {
            PassDirection::Left
        } else {
            PassDirection::Right
        }
    }

    /// Submit a single seat's card pick for the current step.
    /// When all seats have picked, remaining packs rotate automatically and the next round opens
    /// once packs empty.
    pub fn submit_pick(
        &mut self,
        seat_index: usize,
        card_id: &str,
    ) -> Result<DraftCard, LimitedError> {
        if self.completed {
            return Err(LimitedError::DraftAlreadyComplete);
        }
        if seat_index >= self.seats.len() {
            return Err(LimitedError::SeatOutOfRange(seat_index));
        }
        if self.picked_this_step[seat_index] {
            return Err(LimitedError::AlreadyPickedThisStep(seat_index));
        }
        let pack = &mut self.current_packs[seat_index];
        let pos = pack
            .iter()
            .position(|c| c.card_id == card_id)
            .ok_or_else(|| LimitedError::CardNotInPack(card_id.to_owned()))?;
        let picked = pack.remove(pos);
        self.drafted_pools[seat_index].push(picked.clone());
        self.picked_this_step[seat_index] = true;

        if self.picked_this_step.iter().all(|&done| done) {
            self.advance_step();
        }
        Ok(picked)
    }

    /// Deterministically pick the highest-value on-color card for every unpicked AI bot seat.
    pub fn resolve_ai_bot_picks(&mut self) -> Result<Vec<(usize, String)>, LimitedError> {
        if self.completed {
            return Ok(Vec::new());
        }
        let mut choices = Vec::new();
        for seat_index in 0..self.seats.len() {
            if self.seats[seat_index] != DraftSeatController::AiBot
                || self.picked_this_step[seat_index]
            {
                continue;
            }
            let card_id = choose_bot_pick(
                &self.current_packs[seat_index],
                &self.drafted_pools[seat_index],
            )
            .ok_or(LimitedError::InvalidPackSize(0))?;
            choices.push((seat_index, card_id));
        }
        let mut committed = Vec::with_capacity(choices.len());
        for (seat_index, card_id) in choices {
            self.submit_pick(seat_index, &card_id)?;
            committed.push((seat_index, card_id));
        }
        Ok(committed)
    }

    fn advance_step(&mut self) {
        self.picked_this_step.fill(false);
        let packs_empty = self.current_packs.iter().all(Vec::is_empty);
        if packs_empty {
            if !self.pending_round_packs.is_empty() {
                self.current_packs = self.pending_round_packs.remove(0);
                self.round = self.round.saturating_add(1);
                self.pick_in_round = 1;
            } else {
                self.completed = true;
            }
            return;
        }
        // Rotate packs according to round pass direction.
        match self.pass_direction() {
            PassDirection::Left => {
                // Seat i passes its pack to seat (i + 1) % n.
                self.current_packs.rotate_right(1);
            }
            PassDirection::Right => {
                // Seat i passes its pack to seat (i - 1 + n) % n.
                self.current_packs.rotate_left(1);
            }
        }
        self.pick_in_round = self.pick_in_round.saturating_add(1);
    }
}

/// Deterministic AI bot drafter heuristic: weighs base power + rarity + color affinity
/// from previously drafted cards so bot pods produce realistic color signals.
#[must_use]
pub fn choose_bot_pick(pack: &[DraftCard], pool: &[DraftCard]) -> Option<String> {
    let mut color_counts: BTreeMap<char, u32> = BTreeMap::new();
    for card in pool {
        for &c in &card.colors {
            *color_counts.entry(c).or_insert(0) += 1;
        }
    }
    let mut top_colors: Vec<(char, u32)> = color_counts.into_iter().collect();
    top_colors.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let primary_pair: BTreeSet<char> = top_colors.into_iter().take(2).map(|(c, _)| c).collect();

    pack.iter()
        .max_by(|a, b| {
            let score_a = bot_card_score(a, &primary_pair);
            let score_b = bot_card_score(b, &primary_pair);
            score_a
                .cmp(&score_b)
                .then_with(|| b.card_id.cmp(&a.card_id))
        })
        .map(|c| c.card_id.clone())
}

fn bot_card_score(card: &DraftCard, primary_colors: &BTreeSet<char>) -> u32 {
    let base = u32::from(card.power_score) + u32::from(card.rarity_rank) * 15;
    if card.colors.is_empty() {
        return base + 12; // Colorless cards stay open.
    }
    let on_color = card
        .colors
        .iter()
        .filter(|c| primary_colors.contains(c))
        .count();
    let off_color = card.colors.len().saturating_sub(on_color);
    let affinity = if primary_colors.is_empty() {
        0
    } else if off_color == 0 {
        25
    } else if on_color > 0 {
        8
    } else {
        0
    };
    base + affinity
}

/// Canonical unlimited basic land names allowed in any quantity in Limited deck construction.
pub const LIMITED_BASIC_LANDS: &[&str] = &["plains", "island", "swamp", "mountain", "forest"];

#[must_use]
pub fn is_limited_basic_land(name: &str) -> bool {
    LIMITED_BASIC_LANDS.contains(&name.trim().to_ascii_lowercase().as_str())
}

/// Validate a 40-card Limited deck against the player's sealed/drafted pool.
/// Unlimited basic-land exemptions MUST come from server-authoritative `unlimited_basic_card_ids`
/// (never trusting a caller-supplied display name paired with an arbitrary `card_id`).
pub fn validate_limited_deck(
    pool_counts: &BTreeMap<String, u32>,
    unlimited_basic_card_ids: &BTreeSet<String>,
    main_deck: &[(String, u32)], // (card_id, quantity)
    minimum_main_cards: u32,
) -> Result<u32, LimitedError> {
    let mut total_main = 0u32;
    let mut nonbasic_used: BTreeMap<&str, u32> = BTreeMap::new();

    for (card_id, qty) in main_deck {
        if *qty == 0 {
            continue;
        }
        total_main = total_main
            .checked_add(*qty)
            .ok_or(LimitedError::QuantityOverflow)?;
        if !unlimited_basic_card_ids.contains(card_id) {
            let entry = nonbasic_used.entry(card_id.as_str()).or_insert(0);
            *entry = entry
                .checked_add(*qty)
                .ok_or(LimitedError::QuantityOverflow)?;
        }
    }

    if total_main < minimum_main_cards {
        return Err(LimitedError::DeckTooSmall {
            found: total_main,
            minimum: minimum_main_cards,
        });
    }

    for (card_id, requested) in nonbasic_used {
        let available = pool_counts.get(card_id).copied().unwrap_or(0);
        if requested > available {
            return Err(LimitedError::CardExceedsPool {
                card_id: card_id.to_owned(),
                requested,
                available,
            });
        }
    }

    Ok(total_main)
}

/// Validate Two-Headed Giant (`2HG`) teammate decks jointly against a single shared pool so
/// teammates cannot double-play the same non-basic pool card across both decks.
pub fn validate_two_headed_giant_decks(
    shared_pool_counts: &BTreeMap<String, u32>,
    unlimited_basic_card_ids: &BTreeSet<String>,
    deck_a: &[(String, u32)],
    deck_b: &[(String, u32)],
    minimum_per_deck: u32,
) -> Result<(u32, u32), LimitedError> {
    let count_a = validate_limited_deck(
        shared_pool_counts,
        unlimited_basic_card_ids,
        deck_a,
        minimum_per_deck,
    )?;
    let count_b = validate_limited_deck(
        shared_pool_counts,
        unlimited_basic_card_ids,
        deck_b,
        minimum_per_deck,
    )?;
    let mut combined: Vec<(String, u32)> = Vec::with_capacity(deck_a.len() + deck_b.len());
    combined.extend_from_slice(deck_a);
    combined.extend_from_slice(deck_b);
    let min_total = minimum_per_deck
        .checked_mul(2)
        .ok_or(LimitedError::QuantityOverflow)?;
    validate_limited_deck(
        shared_pool_counts,
        unlimited_basic_card_ids,
        &combined,
        min_total,
    )?;
    Ok((count_a, count_b))
}

/// Parsed CubeCobra / custom Cube list ready for 2-8 seat Cube Drafts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedCubeList {
    pub card_names: Vec<String>,
    pub list_hash: String,
}

/// Parse a CubeCobra plain-text export or line-separated card list (`180..=1080` cards).
/// Preserves split / DFC / Adventure card names containing ` // `, skips whole-line `#` / `//`
/// comments and explicit `0` quantities, and strips optional leading quantities (`1 `, `1x `),
/// inline `#` comments, foil markers, and trailing `(SET) 123` annotations.
pub fn parse_cubecobra_list(raw: &str) -> Result<ParsedCubeList, LimitedError> {
    let mut card_names = Vec::new();
    let mut in_metadata = false;
    let mut in_maybeboard = false;
    for raw_line in raw.lines() {
        let trimmed = raw_line.trim_start_matches('\u{feff}').trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if let Some(inner) = trimmed
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            match inner.trim().to_ascii_lowercase().as_str() {
                "metadata" => {
                    in_metadata = true;
                    continue;
                }
                "maybeboard" | "considering" => {
                    in_metadata = false;
                    in_maybeboard = true;
                    continue;
                }
                "main" | "mainboard" | "deck" | "cube" | "commander" | "sideboard" => {
                    in_metadata = false;
                    in_maybeboard = false;
                    continue;
                }
                _ => {}
            }
        }
        let header_norm = trimmed
            .trim_start_matches('#')
            .trim()
            .trim_end_matches(':')
            .trim()
            .to_ascii_lowercase();
        if matches!(header_norm.as_str(), "maybeboard" | "considering") {
            in_metadata = false;
            in_maybeboard = true;
            continue;
        }
        if matches!(header_norm.as_str(), "main" | "mainboard" | "cube" | "deck") {
            in_metadata = false;
            in_maybeboard = false;
            continue;
        }
        if in_metadata || in_maybeboard || trimmed.starts_with('#') {
            continue;
        }
        // Strip inline '#' comments only (never split on '//' which is part of MTG split/DFC names).
        let without_comment = trimmed.split('#').next().unwrap_or(trimmed).trim();
        if without_comment.is_empty() {
            continue;
        }
        let Some((qty, rest)) = parse_optional_leading_qty(without_comment) else {
            // Explicit 0-quantity line: skip cleanly.
            continue;
        };
        let rest = strip_leading_bracket_prefix(rest);
        let clean_name = strip_trailing_annotations(rest).trim();
        if clean_name.is_empty() {
            continue;
        }
        for _ in 0..qty.min(8) {
            card_names.push(clean_name.to_owned());
        }
    }
    if card_names.is_empty() {
        return Err(LimitedError::EmptyCubeList);
    }
    if !(180..=1080).contains(&card_names.len()) {
        return Err(LimitedError::CubeSizeOutOfBounds {
            found: card_names.len(),
            min: 180,
            max: 1080,
        });
    }
    // Lowercase BEFORE sorting so case-only differences cannot change hash order.
    let mut sorted: Vec<String> = card_names.iter().map(|n| n.to_ascii_lowercase()).collect();
    sorted.sort();
    let mut hasher = Sha256::new();
    hasher.update(b"spellwake-cube-v1:");
    for name in &sorted {
        hasher.update(name.as_bytes());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hash = String::with_capacity(7 + 64);
    hash.push_str("sha256:");
    for byte in digest {
        hash.push(HEX[(byte >> 4) as usize] as char);
        hash.push(HEX[(byte & 0x0f) as usize] as char);
    }
    Ok(ParsedCubeList {
        card_names,
        list_hash: hash,
    })
}

fn parse_optional_leading_qty(line: &str) -> Option<(usize, &str)> {
    let mut parts = line.splitn(2, char::is_whitespace);
    let first = parts.next()?;
    let Some(rest) = parts.next() else {
        return Some((1, line));
    };
    let digits = first
        .strip_suffix('x')
        .or_else(|| first.strip_suffix('X'))
        .unwrap_or(first);
    if !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n) = digits.parse::<usize>()
    {
        if n == 0 {
            return None;
        }
        return Some((n, rest.trim()));
    }
    Some((1, line))
}

fn strip_leading_bracket_prefix(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix('[')
        && let Some((inside, after)) = rest.split_once(']')
    {
        let code = inside.split_once(':').map(|(s, _)| s).unwrap_or(inside);
        if (2..=8).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return after.trim_start();
        }
    }
    line
}

fn strip_trailing_annotations(mut name: &str) -> &str {
    loop {
        let before = name;
        name = name.trim();
        for suffix in ["*F*", "*E*", "*f*", "*e*", "*Foil*", "*Etched*"] {
            if let Some(stripped) = name.strip_suffix(suffix) {
                name = stripped.trim();
            }
        }
        if let Some((head, tail)) = name.split_once('|') {
            let set_code = tail.split('|').next().unwrap_or("").trim();
            if (2..=8).contains(&set_code.len())
                && set_code.bytes().all(|b| b.is_ascii_alphanumeric())
                && !head.trim().is_empty()
            {
                name = head.trim();
            }
        }
        if let Some(idx) = name.rfind(" (") {
            let tail = &name[idx + 2..];
            if let Some(close) = tail.find(')') {
                let code = &tail[..close];
                let after = tail[close + 1..].trim();
                let valid_after =
                    after.is_empty() || (!after.contains(char::is_whitespace) && after.len() <= 16);
                if valid_after
                    && (2..=6).contains(&code.len())
                    && code.bytes().all(|b| b.is_ascii_alphanumeric())
                {
                    name = name[..idx].trim();
                }
            }
        }
        if name == before {
            return name;
        }
    }
}

/// Exact coin-conserving payout summary for an 8-player Limited Draft Pod (3 rounds).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitedPodPayoutTable {
    pub total_entries_coins: u64,
    pub total_burn_coins: u64,
    pub total_house_bonus_coins: u64,
    pub prize_pool_coins: u64,
    pub payout_3_0: u64,
    pub payout_2_1_each: u64,
    pub payout_1_2_each: u64,
    pub payout_0_3_each: u64,
}

/// Compute exact coin-conserving 8-player pod payout schedule (`1x 3-0`, `3x 2-1`, `3x 1-2`, `1x 0-3`).
/// - `NewPlayerPhantomDraft`: flat participation return `<= entry_coins` (`425` each on `500` entry / `75` burn)
///   so Day-0 alts can never profit from pod-stuffing.
/// - All other paid pods: 50% to 3-0, 40% across three 2-1 seats, 10% across three 1-2 seats, dust to 3-0.
///
/// Guarantees exact single-coin conservation:
/// `payout_3_0 + 3*payout_2_1_each + 3*payout_1_2_each + payout_0_3_each + total_burn == total_entries`.
pub fn compute_8p_draft_pod_payouts(
    mode: LimitedEconomyMode,
) -> Result<LimitedPodPayoutTable, LimitedError> {
    let sched = mode.entry_schedule();
    let total_entries = sched.entry_coins.saturating_mul(8);
    let total_burn = sched.burn_coins.saturating_mul(8);
    let total_house_bonus = sched.house_bonus_coins.saturating_mul(8);
    let prize_pool = total_entries
        .saturating_sub(total_burn)
        .saturating_add(total_house_bonus);
    if prize_pool == 0 {
        return Ok(LimitedPodPayoutTable {
            total_entries_coins: total_entries,
            total_burn_coins: total_burn,
            total_house_bonus_coins: total_house_bonus,
            prize_pool_coins: 0,
            payout_3_0: 0,
            payout_2_1_each: 0,
            payout_1_2_each: 0,
            payout_0_3_each: 0,
        });
    }
    if mode == LimitedEconomyMode::NewPlayerPhantomDraft {
        // Flat participation return strictly <= entry_coins (prevents Day-0 alt laundering).
        let flat = prize_pool / 8;
        let dust_burn = prize_pool % 8;
        let effective_burn = total_burn + dust_burn;
        let effective_pool = flat * 8;
        if flat > sched.entry_coins
            || effective_pool + effective_burn != total_entries + total_house_bonus
        {
            return Err(LimitedError::InvalidPayoutConservation);
        }
        return Ok(LimitedPodPayoutTable {
            total_entries_coins: total_entries,
            total_burn_coins: effective_burn,
            total_house_bonus_coins: total_house_bonus,
            prize_pool_coins: effective_pool,
            payout_3_0: flat,
            payout_2_1_each: flat,
            payout_1_2_each: flat,
            payout_0_3_each: flat,
        });
    }

    let payout_2_1_each = (prize_pool * 40 / 100) / 3;
    let payout_1_2_each = (prize_pool * 10 / 100) / 3;
    let payout_3_0 = prize_pool - payout_2_1_each * 3 - payout_1_2_each * 3;
    if payout_3_0 + payout_2_1_each * 3 + payout_1_2_each * 3 + total_burn
        != total_entries + total_house_bonus
    {
        return Err(LimitedError::InvalidPayoutConservation);
    }
    Ok(LimitedPodPayoutTable {
        total_entries_coins: total_entries,
        total_burn_coins: total_burn,
        total_house_bonus_coins: total_house_bonus,
        prize_pool_coins: prize_pool,
        payout_3_0,
        payout_2_1_each,
        payout_1_2_each,
        payout_0_3_each: 0,
    })
}

/// Dynamic record-bucket payout breakdown for any 3-round Limited pod size (6 to 11 players).
/// Tier buckets use 50% (`3-0`), 40% (`2-1`), and 10% (`1-2`) renormalized over non-empty buckets,
/// with integer-division dust awarded to the top non-empty tier's first seat (`top_tier_dust`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitedRecordBucketPayouts {
    pub prize_pool_coins: u64,
    pub payout_3_0_each: u64,
    pub payout_2_1_each: u64,
    pub payout_1_2_each: u64,
    /// Remainder coins awarded to the 1st-ranked player in the highest non-empty paid tier.
    pub top_tier_dust: u64,
}

/// Compute exact coin-conserving record-bucket payouts for a 3-round Limited pod of any size.
///
/// For an exact 8-player pod (`1` at 3-0, `3` at 2-1, `3` at 1-2), `payout_3_0_each + top_tier_dust`
/// matches [`compute_8p_draft_pod_payouts`] to the exact coin.
pub fn compute_record_pod_payouts(
    prize_pool_coins: u64,
    count_3_0: usize,
    count_2_1: usize,
    count_1_2: usize,
) -> Result<LimitedRecordBucketPayouts, LimitedError> {
    if prize_pool_coins == 0 || (count_3_0 == 0 && count_2_1 == 0 && count_1_2 == 0) {
        return Ok(LimitedRecordBucketPayouts {
            prize_pool_coins: 0,
            payout_3_0_each: 0,
            payout_2_1_each: 0,
            payout_1_2_each: 0,
            top_tier_dust: 0,
        });
    }

    let w_3_0: u128 = if count_3_0 > 0 { 5_000 } else { 0 };
    let w_2_1: u128 = if count_2_1 > 0 { 4_000 } else { 0 };
    let w_1_2: u128 = if count_1_2 > 0 { 1_000 } else { 0 };
    let total_w = w_3_0 + w_2_1 + w_1_2;
    let pool = u128::from(prize_pool_coins);

    let payout_3_0_each = if count_3_0 > 0 {
        ((pool * w_3_0 / total_w) / (count_3_0 as u128)) as u64
    } else {
        0
    };
    let payout_2_1_each = if count_2_1 > 0 {
        ((pool * w_2_1 / total_w) / (count_2_1 as u128)) as u64
    } else {
        0
    };
    let payout_1_2_each = if count_1_2 > 0 {
        ((pool * w_1_2 / total_w) / (count_1_2 as u128)) as u64
    } else {
        0
    };

    let distributed = payout_3_0_each.saturating_mul(count_3_0 as u64)
        + payout_2_1_each.saturating_mul(count_2_1 as u64)
        + payout_1_2_each.saturating_mul(count_1_2 as u64);
    let top_tier_dust = prize_pool_coins.saturating_sub(distributed);

    if distributed + top_tier_dust != prize_pool_coins {
        return Err(LimitedError::InvalidPayoutConservation);
    }

    Ok(LimitedRecordBucketPayouts {
        prize_pool_coins,
        payout_3_0_each,
        payout_2_1_each,
        payout_1_2_each,
        top_tier_dust,
    })
}

/// Lifecycle state of a Limited event (`app.limited_event.state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitedEventState {
    Registering,
    Drafting,
    Deckbuilding,
    Playing,
    Completed,
    Canceled,
}

/// Authoritative server-side seat record prior to client roster projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitedPodSeatRecord {
    pub enrollment_id: String,
    pub seat_index: u8,
    pub account_id: Option<String>,
    pub controller_kind: DraftSeatController,
    pub team_index: Option<u8>,
    pub wins: u8,
    pub losses: u8,
    pub draws: u8,
    pub matches_completed: u8,
    pub dropped: bool,
    pub enrolled_at_iso: String,
}

/// Client-safe projected seat view matching `app.read_limited_pod_roster`.
/// In blinded Collection Play pods, opponent identity fields are strictly `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LimitedPodSeatView {
    pub seat_index: u8,
    pub seat_label: String,
    pub controller_kind: DraftSeatController,
    pub team_index: Option<u8>,
    pub is_self: bool,
    pub enrollment_id: Option<String>,
    pub account_id: Option<String>,
    pub wins: u8,
    pub losses: u8,
    pub draws: u8,
    pub matches_completed: u8,
    pub dropped: bool,
    pub enrolled_at: Option<String>,
}

/// Rolling lookback window (15 minutes) for Collection Play Limited pre-start withdrawal checks.
pub const COLLECTION_DRAFT_DODGE_WINDOW_SECONDS: i64 = 15 * 60;
/// Cooldown duration (5 minutes) enforced after repeated pre-start withdrawals.
pub const COLLECTION_DRAFT_DODGE_COOLDOWN_SECONDS: i64 = 5 * 60;
/// Number of voluntary pre-start Collection Play Limited withdrawals within the window that triggers cooldown.
pub const COLLECTION_DRAFT_DODGE_THRESHOLD: usize = 2;

/// Whether opponent seat identities must be blinded for this Limited pod state.
///
/// Collection Play pods blind opponent identities throughout registration, drafting,
/// and cancellation so groups cannot verify pod overlap and collude. Open Play lobbies
/// keep friend identities visible in all states.
#[must_use]
pub const fn is_limited_pod_blinded(is_collection_play: bool, state: LimitedEventState) -> bool {
    is_collection_play
        && matches!(
            state,
            LimitedEventState::Registering
                | LimitedEventState::Drafting
                | LimitedEventState::Canceled
        )
}

/// Project active Limited pod seats for `viewer_account_id`, matching the SQL
/// blinding contract in `app.read_limited_pod_roster`.
#[must_use]
pub fn project_limited_pod_roster(
    is_collection_play: bool,
    state: LimitedEventState,
    viewer_account_id: &str,
    seats: &[LimitedPodSeatRecord],
) -> Vec<LimitedPodSeatView> {
    let pod_blinded = is_limited_pod_blinded(is_collection_play, state);
    let mut active: Vec<&LimitedPodSeatRecord> = seats.iter().filter(|s| !s.dropped).collect();
    active.sort_by_key(|s| s.seat_index);

    active
        .into_iter()
        .map(|seat| {
            let is_self = seat
                .account_id
                .as_deref()
                .is_some_and(|id| id == viewer_account_id);
            let reveal_identity = !pod_blinded || is_self;
            LimitedPodSeatView {
                seat_index: seat.seat_index,
                seat_label: format!("Seat {}", usize::from(seat.seat_index) + 1),
                controller_kind: seat.controller_kind,
                team_index: seat.team_index,
                is_self,
                enrollment_id: reveal_identity.then(|| seat.enrollment_id.clone()),
                account_id: if reveal_identity {
                    seat.account_id.clone()
                } else {
                    None
                },
                wins: seat.wins,
                losses: seat.losses,
                draws: seat.draws,
                matches_completed: seat.matches_completed,
                dropped: seat.dropped,
                enrolled_at: reveal_identity.then(|| seat.enrolled_at_iso.clone()),
            }
        })
        .collect()
}

/// Compute remaining cooldown seconds for Collection Play Limited enrollment given
/// timestamps (UTC epoch seconds) of voluntary withdrawals from non-canceled Collection pods.
#[must_use]
pub fn collection_draft_dodge_cooldown_remaining_seconds(
    now_epoch_secs: i64,
    voluntary_drop_epochs: &[i64],
) -> u64 {
    let window_start = now_epoch_secs.saturating_sub(COLLECTION_DRAFT_DODGE_WINDOW_SECONDS);
    let mut recent_count: usize = 0;
    let mut latest_drop: Option<i64> = None;

    for &drop_ts in voluntary_drop_epochs {
        if drop_ts >= window_start && drop_ts <= now_epoch_secs {
            recent_count = recent_count.saturating_add(1);
            latest_drop = Some(latest_drop.map_or(drop_ts, |prev| prev.max(drop_ts)));
        }
    }

    if recent_count < COLLECTION_DRAFT_DODGE_THRESHOLD {
        return 0;
    }

    let Some(latest) = latest_drop else {
        return 0;
    };
    let cooldown_end = latest.saturating_add(COLLECTION_DRAFT_DODGE_COOLDOWN_SECONDS);
    let remaining = cooldown_end.saturating_sub(now_epoch_secs);
    u64::try_from(remaining.max(0)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pack(prefix: &str, count: usize) -> Vec<DraftCard> {
        (0..count)
            .map(|i| DraftCard {
                card_id: format!("{prefix}-{i}"),
                name: format!("Card {prefix}-{i}"),
                colors: vec![match i % 5 {
                    0 => 'W',
                    1 => 'U',
                    2 => 'B',
                    3 => 'R',
                    _ => 'G',
                }],
                rarity_rank: if i == 0 { 4 } else { 1 },
                power_score: if i == 0 { 90 } else { 40 + (i as u16) },
            })
            .collect()
    }

    #[test]
    fn draft_pod_rotates_left_right_left_rejects_uneven_packs_and_resolves_ai_bots() {
        let seats = vec![
            DraftSeatController::Human,
            DraftSeatController::AiBot,
            DraftSeatController::AiBot,
            DraftSeatController::AiBot,
        ];
        // Uneven pack lengths in the same round must be rejected up front.
        let uneven = vec![vec![
            sample_pack("r1s0", 2),
            sample_pack("r1s1", 3),
            sample_pack("r1s2", 2),
            sample_pack("r1s3", 2),
        ]];
        assert!(matches!(
            DraftPodState::new(seats.clone(), uneven),
            Err(LimitedError::InvalidPackSize(3))
        ));

        let packs = vec![
            vec![
                sample_pack("r1s0", 2),
                sample_pack("r1s1", 2),
                sample_pack("r1s2", 2),
                sample_pack("r1s3", 2),
            ],
            vec![
                sample_pack("r2s0", 2),
                sample_pack("r2s1", 2),
                sample_pack("r2s2", 2),
                sample_pack("r2s3", 2),
            ],
            vec![
                sample_pack("r3s0", 2),
                sample_pack("r3s1", 2),
                sample_pack("r3s2", 2),
                sample_pack("r3s3", 2),
            ],
        ];
        let mut pod = DraftPodState::new(seats, packs).unwrap();
        assert_eq!(pod.pass_direction(), PassDirection::Left);

        // Round 1, pick 1 (Left): seat 0 passes to 1, receives from 3 (r1s3).
        pod.submit_pick(0, "r1s0-0").unwrap();
        assert_eq!(pod.resolve_ai_bot_picks().unwrap().len(), 3);
        assert_eq!(pod.pick_in_round, 2);
        assert!(pod.current_packs[0][0].card_id.starts_with("r1s3-"));

        // Finish Round 1 -> enters Round 2 (Right).
        let r1_p2 = pod.current_packs[0][0].card_id.clone();
        pod.submit_pick(0, &r1_p2).unwrap();
        pod.resolve_ai_bot_picks().unwrap();
        assert_eq!(pod.round, 2);
        assert_eq!(pod.pass_direction(), PassDirection::Right);

        // Round 2, pick 1 (Right): seat 0 receives pack previously at seat 1 (r2s1).
        pod.submit_pick(0, "r2s0-0").unwrap();
        pod.resolve_ai_bot_picks().unwrap();
        assert!(pod.current_packs[0][0].card_id.starts_with("r2s1-"));

        // Finish Round 2 -> enters Round 3 (Left).
        let r2_p2 = pod.current_packs[0][0].card_id.clone();
        pod.submit_pick(0, &r2_p2).unwrap();
        pod.resolve_ai_bot_picks().unwrap();
        assert_eq!(pod.round, 3);
        assert_eq!(pod.pass_direction(), PassDirection::Left);

        // Finish Round 3.
        for _ in 0..2 {
            let next_id = pod.current_packs[0][0].card_id.clone();
            pod.submit_pick(0, &next_id).unwrap();
            pod.resolve_ai_bot_picks().unwrap();
        }
        assert!(pod.completed);
        assert_eq!(pod.drafted_pools[0].len(), 6);
    }

    #[test]
    fn limited_deck_validates_authoritative_basics_overflow_and_2hg_shared_pool() {
        let mut pool = BTreeMap::new();
        pool.insert("bolt".to_owned(), 2);
        let basics = BTreeSet::from(["basic-mtn".to_owned()]);

        let valid_deck = vec![("bolt".to_owned(), 2), ("basic-mtn".to_owned(), 38)];
        assert_eq!(
            validate_limited_deck(&pool, &basics, &valid_deck, 40).unwrap(),
            40
        );

        let illegal_deck = vec![("bolt".to_owned(), 3), ("basic-mtn".to_owned(), 37)];
        assert!(matches!(
            validate_limited_deck(&pool, &basics, &illegal_deck, 40),
            Err(LimitedError::CardExceedsPool { .. })
        ));

        let overflow_deck = vec![("basic-mtn".to_owned(), u32::MAX), ("bolt".to_owned(), 1)];
        assert!(matches!(
            validate_limited_deck(&pool, &basics, &overflow_deck, 40),
            Err(LimitedError::QuantityOverflow)
        ));

        // 2HG rejects teammates double-playing the same shared pool card.
        let deck_a = vec![("bolt".to_owned(), 2), ("basic-mtn".to_owned(), 38)];
        let deck_b = vec![("bolt".to_owned(), 1), ("basic-mtn".to_owned(), 39)];
        assert!(matches!(
            validate_two_headed_giant_decks(&pool, &basics, &deck_a, &deck_b, 40),
            Err(LimitedError::CardExceedsPool { .. })
        ));
    }

    #[test]
    fn cubecobra_parser_preserves_split_cards_case_insensitive_hash_and_payout_specs() {
        let mut raw_a =
            String::from("# Vintage Cube\n// Section\n0 Sol Ring\n1 Fire // Ice (MH2) 290 *F*\n");
        let mut raw_b = String::from("1 fire // ice\n");
        for i in 0..359 {
            raw_a.push_str(&format!("1 Card Name {i} (MH3) {i}\n"));
            raw_b.push_str(&format!("1 card name {i}\n"));
        }
        let parsed_a = parse_cubecobra_list(&raw_a).unwrap();
        let parsed_b = parse_cubecobra_list(&raw_b).unwrap();
        assert_eq!(parsed_a.card_names.len(), 360);
        assert_eq!(parsed_a.card_names[0], "Fire // Ice");
        assert!(parsed_a.list_hash.starts_with("sha256:"));
        assert_eq!(parsed_a.list_hash.len(), 71);
        assert_eq!(parsed_a.list_hash, parsed_b.list_hash);

        // NewPlayerPhantomDraft returns flat <= entry_coins (prevents Day-0 alt laundering).
        let np = compute_8p_draft_pod_payouts(LimitedEconomyMode::NewPlayerPhantomDraft).unwrap();
        assert_eq!(np.payout_3_0, 425);
        assert_eq!(np.payout_0_3_each, 425);
        assert!(np.payout_3_0 <= 500);

        // Keeper Draft & Sealed enforce zero burn + house bonus matching SQL 20261207000800.
        assert_eq!(
            LimitedEconomyMode::CollectionKeeperDraft
                .entry_schedule()
                .burn_coins,
            0
        );
        assert_eq!(
            LimitedEconomyMode::CollectionKeeperDraft
                .entry_schedule()
                .house_bonus_coins,
            200
        );
        assert_eq!(
            LimitedEconomyMode::CollectionKeeperSealed
                .entry_schedule()
                .burn_coins,
            0
        );
        assert_eq!(
            LimitedEconomyMode::CollectionKeeperSealed
                .entry_schedule()
                .house_bonus_coins,
            250
        );

        for mode in [
            LimitedEconomyMode::OpenFree,
            LimitedEconomyMode::NewPlayerPhantomDraft,
            LimitedEconomyMode::CollectionPhantomDraft,
            LimitedEconomyMode::CollectionKeeperDraft,
        ] {
            let p = compute_8p_draft_pod_payouts(mode).unwrap();
            assert_eq!(
                p.payout_3_0
                    + p.payout_2_1_each * 3
                    + p.payout_1_2_each * 3
                    + p.payout_0_3_each
                    + p.total_burn_coins,
                p.total_entries_coins + p.total_house_bonus_coins
            );
        }
    }

    #[test]
    fn collection_limited_pod_blinds_opponent_identities_until_draft_locks() {
        let seats = vec![
            LimitedPodSeatRecord {
                enrollment_id: "enr-1".to_owned(),
                seat_index: 1,
                account_id: Some("acct-alice".to_owned()),
                controller_kind: DraftSeatController::Human,
                team_index: None,
                wins: 0,
                losses: 0,
                draws: 0,
                matches_completed: 0,
                dropped: false,
                enrolled_at_iso: "2026-11-29T15:00:00Z".to_owned(),
            },
            LimitedPodSeatRecord {
                enrollment_id: "enr-0".to_owned(),
                seat_index: 0,
                account_id: Some("acct-bob".to_owned()),
                controller_kind: DraftSeatController::Human,
                team_index: None,
                wins: 0,
                losses: 0,
                draws: 0,
                matches_completed: 0,
                dropped: false,
                enrolled_at_iso: "2026-11-29T14:59:00Z".to_owned(),
            },
            LimitedPodSeatRecord {
                enrollment_id: "enr-dropped".to_owned(),
                seat_index: 2,
                account_id: Some("acct-charlie".to_owned()),
                controller_kind: DraftSeatController::Human,
                team_index: None,
                wins: 0,
                losses: 0,
                draws: 0,
                matches_completed: 0,
                dropped: true,
                enrolled_at_iso: "2026-11-29T14:58:00Z".to_owned(),
            },
        ];

        for blinded_state in [
            LimitedEventState::Registering,
            LimitedEventState::Drafting,
            LimitedEventState::Canceled,
        ] {
            assert!(is_limited_pod_blinded(true, blinded_state));
            let view = project_limited_pod_roster(true, blinded_state, "acct-alice", &seats);
            assert_eq!(view.len(), 2);
            assert_eq!(view[0].seat_index, 0);
            assert_eq!(view[0].seat_label, "Seat 1");
            assert!(!view[0].is_self);
            assert_eq!(view[0].account_id, None);
            assert_eq!(view[0].enrollment_id, None);
            assert_eq!(view[0].enrolled_at, None);
            assert_eq!(view[1].seat_index, 1);
            assert_eq!(view[1].seat_label, "Seat 2");
            assert!(view[1].is_self);
            assert_eq!(view[1].account_id.as_deref(), Some("acct-alice"));
            assert_eq!(view[1].enrollment_id.as_deref(), Some("enr-1"));
        }

        for revealed_state in [
            LimitedEventState::Deckbuilding,
            LimitedEventState::Playing,
            LimitedEventState::Completed,
        ] {
            assert!(!is_limited_pod_blinded(true, revealed_state));
            let view = project_limited_pod_roster(true, revealed_state, "acct-alice", &seats);
            assert_eq!(view[0].account_id.as_deref(), Some("acct-bob"));
            assert_eq!(view[0].enrollment_id.as_deref(), Some("enr-0"));
        }

        assert!(!is_limited_pod_blinded(
            false,
            LimitedEventState::Registering
        ));
        let open_view =
            project_limited_pod_roster(false, LimitedEventState::Registering, "acct-alice", &seats);
        assert_eq!(open_view[0].account_id.as_deref(), Some("acct-bob"));
    }

    #[test]
    fn collection_draft_dodge_cooldown_enforces_two_drops_in_15m_with_5m_wait() {
        let now = 10_000;
        assert_eq!(
            collection_draft_dodge_cooldown_remaining_seconds(now, &[now - 60]),
            0
        );
        assert_eq!(
            collection_draft_dodge_cooldown_remaining_seconds(now, &[now - 600, now - 120]),
            180
        );
        assert_eq!(
            collection_draft_dodge_cooldown_remaining_seconds(now, &[now - 600, now - 300]),
            0
        );
        assert_eq!(
            collection_draft_dodge_cooldown_remaining_seconds(now, &[now - 901, now - 30]),
            0
        );
    }

    #[test]
    fn record_pod_payouts_match_8p_and_scale_to_any_pod_size() {
        let p8_fixed =
            compute_8p_draft_pod_payouts(LimitedEconomyMode::CollectionKeeperDraft).unwrap();
        let p8_dyn = compute_record_pod_payouts(p8_fixed.prize_pool_coins, 1, 3, 3).unwrap();
        assert_eq!(
            p8_dyn.payout_3_0_each + p8_dyn.top_tier_dust,
            p8_fixed.payout_3_0
        );
        assert_eq!(p8_dyn.payout_2_1_each, p8_fixed.payout_2_1_each);
        assert_eq!(p8_dyn.payout_1_2_each, p8_fixed.payout_1_2_each);

        // Non-8-player pods (6, 7, 9, 10) and draw-affected pods (0 players at 3-0) conserve coins.
        for (pool, c30, c21, c12) in [
            (4_800, 1, 2, 2),
            (5_600, 1, 2, 3),
            (7_200, 1, 3, 4),
            (8_000, 1, 4, 4),
            (6_400, 0, 4, 3),
        ] {
            let p = compute_record_pod_payouts(pool, c30, c21, c12).unwrap();
            let total = p.payout_3_0_each * (c30 as u64)
                + p.payout_2_1_each * (c21 as u64)
                + p.payout_1_2_each * (c12 as u64)
                + p.top_tier_dust;
            assert_eq!(total, pool);
        }
    }
}
