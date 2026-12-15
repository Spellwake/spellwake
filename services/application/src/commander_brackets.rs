//! Built-in two-layer Hybrid Commander Bracket System (Brackets 1 to 5, WotC Dec 14, 2026 Beta Update).
//!
//! - Layer 1 (synchronous, zero LLM cost): deterministic floor from Scryfall `game_changer`
//!   count (`1..=3` -> B3, `4..=6` -> B4, `7+` -> B5), Permanent Fast Mana Game Changers
//!   (`1..=3` -> B4, `4+` -> B5; *Sol Ring* excluded), Mass Land Denial (`>= 1` -> B5),
//!   multiple extra-turn spells (`>= 2` -> B4), known 2-card combos (`>= 1` -> B4), and
//!   informational `Includes UB` / `Universes Within` tag. Nonland tutors are governed through
//!   the Game Changers list rather than a separate count threshold.
//! - Layer 2 (lazy, private, globally cached, prompt-injection safe): passes ONLY canonical
//!   Scryfall card names + quantities + Layer 1 floor JSON (zero user-authored deck names or
//!   notes), caches globally by SHA-256 of sorted `(oracle_id, section, quantity)` +
//!   `prompt_version`, completely bypasses decks with `custom_entries` (`Custom / Unrated`),
//!   clamps `estimated_bracket >= deterministic_floor`, and falls back immediately to
//!   `floor_only` on LLM outages.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Current prompt version pinned into the global canonical deck-bracket cache key.
/// Bumped to `v2` for the December 14, 2026 Commander Brackets Beta Update.
pub const COMMANDER_BRACKET_PROMPT_VERSION: &str = "commander-bracket-v2";

/// Canonical Mass Land Denial (MLD) cards enforcing a Bracket 5 (Unlimited) floor.
pub const MLD_CARDS: &[&str] = &[
    "armageddon",
    "ravages of war",
    "catastrophe",
    "jokulhaups",
    "obliterate",
    "decree of annihilation",
    "winter orb",
    "static orb",
    "stasis",
    "blood moon",
    "magus of the moon",
    "back to basics",
    "ruination",
    "sunder",
    "fall of the thran",
    "devastation",
    "epicenter",
    "impending disaster",
    "worldslayer",
];

/// Canonical Permanent Fast Mana Game Changers (WotC Dec 14, 2026 categorization; *Sol Ring* excluded).
/// `1..=3` enforces a Bracket 4 (High-Power) floor; `4+` enforces a Bracket 5 (Unlimited) floor.
pub const PERMANENT_FAST_MANA_CARDS: &[&str] = &[
    "ancient tomb",
    "chrome mox",
    "gaea's cradle",
    "gemstone caverns",
    "grim monolith",
    "lion's eye diamond",
    "mana vault",
    "mishra's workshop",
    "mox amber",
    "mox diamond",
    "mox opal",
    "serra's sanctum",
];

/// Default owned list of canonical Permanent Fast Mana Game Changers for manifest hydration.
#[must_use]
pub fn default_permanent_fast_mana_card_names() -> Vec<String> {
    PERMANENT_FAST_MANA_CARDS
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

/// Canonical extra-turn spells counted toward multi-extra-turn heuristic (`>= 2` -> Bracket 4+).
pub const EXTRA_TURN_CARDS: &[&str] = &[
    "time warp",
    "time stretch",
    "temporal manipulation",
    "capture of jingzhou",
    "expropriate",
    "nexus of fate",
    "alrund's epiphany",
    "temporal mastery",
    "beacon of tomorrows",
    "karn's temporal sundering",
    "walk the aeons",
    "part the waterveil",
    "temporal trespass",
    "medomai the ageless",
    "sage of hours",
    "time sieve",
];

/// Canonical nonland tutors counted toward tutor density.
pub const NONLAND_TUTOR_CARDS: &[&str] = &[
    "demonic tutor",
    "vampiric tutor",
    "imperial seal",
    "mystical tutor",
    "enlightened tutor",
    "worldly tutor",
    "gamble",
    "grim tutor",
    "diabolic intent",
    "eladamri's call",
    "chord of calling",
    "finale of devastation",
    "green sun's zenith",
    "natural order",
    "tinker",
    "intuition",
    "spellseeker",
    "fabricate",
    "whir of invention",
    "tainted pact",
    "demonic consultation",
];

/// Known 2-card infinite / instant-win combo pairs: `(card_a, card_b, early_game)`.
/// Under the Dec 14, 2026 rules, any intentional 2-card combo enforces a Bracket 4+ floor.
pub const TWO_CARD_COMBO_PAIRS: &[(&str, &str, bool)] = &[
    ("thassa's oracle", "demonic consultation", true),
    ("thassa's oracle", "tainted pact", true),
    ("underworld breach", "brain freeze", true),
    ("underworld breach", "lion's eye diamond", true),
    ("isochron scepter", "dramatic reversal", true),
    ("basalt monolith", "kinnan, bonder prodigy", true),
    ("devoted druid", "swift reconfiguration", true),
    ("heliod, sun-crowned", "walking ballista", false),
    ("kiki-jiki, mirror breaker", "zealous conscripts", false),
    ("kiki-jiki, mirror breaker", "felidar guardian", false),
    ("splinter twin", "deceiver exarch", false),
    ("splinter twin", "pestermite", false),
    ("exquisite blood", "sanguine bond", false),
    ("niv-mizzet, parun", "curiosity", false),
];

/// Commander deck card input for bracket evaluation (never carries user-authored deck names/notes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketDeckCard {
    pub oracle_id: String,
    pub canonical_name: String,
    pub section: String,
    pub quantity: u32,
    pub is_game_changer: bool,
    pub is_universes_beyond: bool,
}

/// Layer 1 deterministic rules floor output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeterministicBracketFloor {
    /// Minimum allowed bracket (`1..=5`; players may declare up, never below this floor).
    pub floor_bracket: u8,
    pub game_changer_count: u32,
    pub permanent_fast_mana_count: u32,
    pub mld_count: u32,
    pub extra_turn_count: u32,
    pub tutor_count: u32,
    pub two_card_combos_found: u32,
    pub includes_universes_beyond: bool,
    pub floor_reasons: Vec<String>,
}

/// Confidence level returned by Layer 2 LLM or deterministic outage fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BracketConfidence {
    High,
    Medium,
    Low,
    FloorOnly,
    CustomUnrated,
}

/// Public spoiler-free bracket summary shown to opponents in lobbies and matchmaking.
/// Opponents NEVER see the card list or `owner_explanation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicBracketBadge {
    /// `None` when the deck contains Open Play `custom_entries` (`Custom / Unrated`).
    pub estimated_bracket: Option<u8>,
    pub declared_bracket: Option<u8>,
    pub deterministic_floor: Option<u8>,
    pub game_changer_count: u32,
    pub includes_universes_beyond: bool,
    pub confidence: BracketConfidence,
    pub table_summary_tags: Vec<String>,
}

/// Full private assessment stored for the deck owner (adds private `owner_explanation`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckBracketAssessment {
    pub public_badge: PublicBracketBadge,
    pub owner_explanation: String,
    pub canonical_cache_key: Option<String>,
}

/// One 2-card infinite or instant-win combo entry synced from Commander Spellbook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedTwoCardCombo {
    pub card_a: String,
    pub card_b: String,
    pub early_game: bool,
}

/// Live synced Commander Bracket rules manifest hydrated from Scryfall `oracle_tags`
/// (`otag:mass-land-denial`, `otag:extra-turn`, `otag:tutor`) and Commander Spellbook
/// (`variants.json`), replacing static hardcoded card lists in production.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommanderBracketManifest {
    pub source_digest: String,
    pub mld_card_names: Vec<String>,
    pub extra_turn_card_names: Vec<String>,
    pub nonland_tutor_card_names: Vec<String>,
    #[serde(default = "default_permanent_fast_mana_card_names")]
    pub permanent_fast_mana_card_names: Vec<String>,
    pub two_card_combos: Vec<SyncedTwoCardCombo>,
}

impl CommanderBracketManifest {
    /// Boot-time fallback manifest built from the embedded canonical starter lists.
    #[must_use]
    pub fn embedded_fallback() -> Self {
        Self {
            source_digest:
                "sha256:0000000000000000000000000000000000000000000000000000000000000000".to_owned(),
            mld_card_names: MLD_CARDS.iter().map(|s| (*s).to_owned()).collect(),
            extra_turn_card_names: EXTRA_TURN_CARDS.iter().map(|s| (*s).to_owned()).collect(),
            nonland_tutor_card_names: NONLAND_TUTOR_CARDS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            permanent_fast_mana_card_names: default_permanent_fast_mana_card_names(),
            two_card_combos: TWO_CARD_COMBO_PAIRS
                .iter()
                .map(|&(a, b, early_game)| SyncedTwoCardCombo {
                    card_a: a.to_owned(),
                    card_b: b.to_owned(),
                    early_game,
                })
                .collect(),
        }
    }
}

/// Compute Layer 1 synchronous deterministic bracket floor using the embedded fallback lists.
#[must_use]
pub fn evaluate_deterministic_floor(cards: &[BracketDeckCard]) -> DeterministicBracketFloor {
    evaluate_deterministic_floor_with_manifest(cards, None)
}

/// Normalize card names consistently across Rust bracket/pool logic and SQL
/// (`app.normalize_card_lookup_name`): trims, normalizes curly apostrophes, folds common
/// Latin diacritics after full Unicode lowercasing, expands single-slash split cards
/// (`Fire/Ice` -> `fire // ice`), and collapses whitespace.
#[must_use]
pub(crate) fn normalize_card_lookup_name(raw: &str) -> String {
    let mut folded = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        match ch {
            '\u{2018}' | '\u{2019}' => folded.push('\''),
            _ => {
                for lower in ch.to_lowercase() {
                    let mapped = match lower {
                        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
                        'é' | 'è' | 'ê' | 'ë' => 'e',
                        'í' | 'ì' | 'î' | 'ï' => 'i',
                        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
                        'ú' | 'ù' | 'û' | 'ü' => 'u',
                        'ý' | 'ÿ' => 'y',
                        'ñ' => 'n',
                        'ç' => 'c',
                        other => other,
                    };
                    folded.push(mapped);
                }
            }
        }
    }
    let slash_normalized = if !folded.contains(" // ")
        && folded.matches('/').count() == 1
        && !folded.starts_with('/')
        && !folded.ends_with('/')
    {
        folded.replace('/', " // ")
    } else {
        folded
    };
    slash_normalized
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compute Layer 1 synchronous deterministic bracket floor in O(N) with zero LLM cost,
/// preferring a live synced Scryfall `oracle_tags` + Commander Spellbook manifest when present.
#[must_use]
pub fn evaluate_deterministic_floor_with_manifest(
    cards: &[BracketDeckCard],
    manifest: Option<&CommanderBracketManifest>,
) -> DeterministicBracketFloor {
    let mld_set: BTreeSet<String> = match manifest {
        Some(m) => m
            .mld_card_names
            .iter()
            .map(|s| normalize_card_lookup_name(s))
            .collect(),
        None => MLD_CARDS
            .iter()
            .map(|s| normalize_card_lookup_name(s))
            .collect(),
    };
    let extra_turn_set: BTreeSet<String> = match manifest {
        Some(m) => m
            .extra_turn_card_names
            .iter()
            .map(|s| normalize_card_lookup_name(s))
            .collect(),
        None => EXTRA_TURN_CARDS
            .iter()
            .map(|s| normalize_card_lookup_name(s))
            .collect(),
    };
    let tutor_set: BTreeSet<String> = match manifest {
        Some(m) => m
            .nonland_tutor_card_names
            .iter()
            .map(|s| normalize_card_lookup_name(s))
            .collect(),
        None => NONLAND_TUTOR_CARDS
            .iter()
            .map(|s| normalize_card_lookup_name(s))
            .collect(),
    };
    let fast_mana_set: BTreeSet<String> = match manifest {
        Some(m) => m
            .permanent_fast_mana_card_names
            .iter()
            .map(|s| normalize_card_lookup_name(s))
            .collect(),
        None => PERMANENT_FAST_MANA_CARDS
            .iter()
            .map(|s| normalize_card_lookup_name(s))
            .collect(),
    };

    let mut game_changer_count = 0u32;
    let mut permanent_fast_mana_count = 0u32;
    let mut mld_count = 0u32;
    let mut extra_turn_count = 0u32;
    let mut tutor_count = 0u32;
    let mut includes_ub = false;
    let mut normalized_names = BTreeSet::new();

    for card in cards {
        if card.quantity == 0 || card.section == "considering" {
            continue;
        }
        let name = normalize_card_lookup_name(&card.canonical_name);
        let front = name.split_once(" // ").map(|(f, _)| f.trim().to_owned());
        let matches_set = |set: &BTreeSet<String>| {
            set.contains(&name) || front.as_ref().is_some_and(|f| set.contains(f))
        };
        if card.is_game_changer {
            game_changer_count = game_changer_count.saturating_add(card.quantity);
        }
        if matches_set(&fast_mana_set) {
            permanent_fast_mana_count = permanent_fast_mana_count.saturating_add(card.quantity);
        }
        if card.is_universes_beyond {
            includes_ub = true;
        }
        if matches_set(&mld_set) {
            mld_count = mld_count.saturating_add(card.quantity);
        }
        if matches_set(&extra_turn_set) {
            extra_turn_count = extra_turn_count.saturating_add(card.quantity);
        }
        if matches_set(&tutor_set) {
            tutor_count = tutor_count.saturating_add(card.quantity);
        }
        normalized_names.insert(name);
        if let Some(f) = front {
            normalized_names.insert(f);
        }
    }

    let mut two_card_combos_found = 0u32;
    let has_combo_card = |raw: &str| {
        let norm = normalize_card_lookup_name(raw);
        if normalized_names.contains(&norm) {
            return true;
        }
        norm.split_once(" // ")
            .is_some_and(|(f, _)| normalized_names.contains(f.trim()))
    };
    match manifest {
        Some(m) => {
            for combo in &m.two_card_combos {
                if has_combo_card(&combo.card_a) && has_combo_card(&combo.card_b) {
                    two_card_combos_found += 1;
                }
            }
        }
        None => {
            for &(a, b, _) in TWO_CARD_COMBO_PAIRS {
                if has_combo_card(a) && has_combo_card(b) {
                    two_card_combos_found += 1;
                }
            }
        }
    }

    let mut floor_bracket = 1u8;
    let mut reasons = Vec::new();

    if game_changer_count >= 7 {
        floor_bracket = floor_bracket.max(5);
        reasons.push(format!(
            "{game_changer_count} Game Changers (Bracket 5 floor)"
        ));
    } else if game_changer_count >= 4 {
        floor_bracket = floor_bracket.max(4);
        reasons.push(format!(
            "{game_changer_count} Game Changers (Bracket 4+ floor)"
        ));
    } else if game_changer_count >= 1 {
        floor_bracket = floor_bracket.max(3);
        reasons.push(format!(
            "{game_changer_count} Game Changer(s) (Bracket 3+ floor)"
        ));
    }
    if permanent_fast_mana_count >= 4 {
        floor_bracket = floor_bracket.max(5);
        reasons.push(format!(
            "{permanent_fast_mana_count} Permanent Fast Mana Game Changers (Bracket 5 floor)"
        ));
    } else if permanent_fast_mana_count >= 1 {
        floor_bracket = floor_bracket.max(4);
        reasons.push(format!(
            "{permanent_fast_mana_count} Permanent Fast Mana Game Changer(s) (Bracket 4+ floor)"
        ));
    }
    if mld_count > 0 {
        floor_bracket = floor_bracket.max(5);
        reasons.push("Mass Land Denial present (Bracket 5 floor)".to_owned());
    }
    if extra_turn_count >= 2 {
        floor_bracket = floor_bracket.max(4);
        reasons.push(format!(
            "{extra_turn_count} extra-turn spells (Bracket 4+ floor)"
        ));
    }
    if two_card_combos_found > 0 {
        floor_bracket = floor_bracket.max(4);
        reasons.push("2-card combo detected (Bracket 4+ floor)".to_owned());
    }

    DeterministicBracketFloor {
        floor_bracket,
        game_changer_count,
        permanent_fast_mana_count,
        mld_count,
        extra_turn_count,
        tutor_count,
        two_card_combos_found,
        includes_universes_beyond: includes_ub,
        floor_reasons: reasons,
    }
}

/// Compute global canonical cache key from aggregated `(oracle_id, section) -> quantity` +
/// `prompt_version` formatted as `sha256:<64 lowercase hex>` matching SQL CHECK constraints.
/// Immune to printing/art swaps, split basic-land printings, and user-authored deck names.
#[must_use]
pub fn compute_bracket_cache_key(cards: &[BracketDeckCard], prompt_version: &str) -> String {
    let mut aggregated: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    for c in cards {
        if c.quantity == 0 || c.section == "considering" {
            continue;
        }
        let entry = aggregated
            .entry((c.oracle_id.as_str(), c.section.as_str()))
            .or_insert(0);
        *entry = entry.saturating_add(u64::from(c.quantity));
    }
    let mut hasher = Sha256::new();
    hasher.update(prompt_version.as_bytes());
    hasher.update(b":");
    for ((oracle_id, section), quantity) in aggregated {
        hasher.update(oracle_id.as_bytes());
        hasher.update(b"|");
        hasher.update(section.as_bytes());
        hasher.update(b"|");
        hasher.update(quantity.to_string().as_bytes());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256:");
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Prompt-injection-safe Layer 2 LLM payload containing ONLY canonical Scryfall card names,
/// quantities, sections, and the Layer 1 deterministic floor (zero user deck names/notes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeLlmBracketInput {
    pub prompt_version: String,
    pub floor: DeterministicBracketFloor,
    pub cards: Vec<(String, String, u32)>,
}

/// Build the Layer 2 LLM input, returning `None` if `has_custom_entries` is true so custom
/// Open Play decks completely bypass Layer 2 and never pollute the global cache.
#[must_use]
pub fn build_safe_llm_input(
    cards: &[BracketDeckCard],
    has_custom_entries: bool,
    floor: &DeterministicBracketFloor,
) -> Option<SafeLlmBracketInput> {
    if has_custom_entries {
        return None;
    }
    let mut aggregated: BTreeMap<(String, String), u32> = BTreeMap::new();
    for c in cards {
        if c.quantity == 0 || c.section == "considering" {
            continue;
        }
        let entry = aggregated
            .entry((c.section.clone(), c.canonical_name.clone()))
            .or_insert(0);
        *entry = entry.saturating_add(c.quantity);
    }
    let canonical_cards: Vec<(String, String, u32)> = aggregated
        .into_iter()
        .map(|((section, name), qty)| (section, name, qty))
        .collect();
    Some(SafeLlmBracketInput {
        prompt_version: COMMANDER_BRACKET_PROMPT_VERSION.to_owned(),
        floor: floor.clone(),
        cards: canonical_cards,
    })
}

/// Clamp a Layer 2 LLM output or build a `floor_only` outage fallback / `Custom / Unrated` badge.
/// Players may manually declare a higher bracket (`declared_bracket >= floor`), never lower.
#[must_use]
pub fn finalize_bracket_assessment(
    cards: &[BracketDeckCard],
    has_custom_entries: bool,
    llm_estimate: Option<(u8, BracketConfidence, Vec<String>, String)>,
    manual_declared_bracket: Option<u8>,
) -> DeckBracketAssessment {
    finalize_bracket_assessment_with_manifest(
        cards,
        has_custom_entries,
        llm_estimate,
        manual_declared_bracket,
        None,
    )
}

/// Same as `finalize_bracket_assessment`, evaluating Layer 1 against a live synced
/// Scryfall `oracle_tags` + Commander Spellbook manifest when supplied.
#[must_use]
pub fn finalize_bracket_assessment_with_manifest(
    cards: &[BracketDeckCard],
    has_custom_entries: bool,
    llm_estimate: Option<(u8, BracketConfidence, Vec<String>, String)>,
    manual_declared_bracket: Option<u8>,
    manifest: Option<&CommanderBracketManifest>,
) -> DeckBracketAssessment {
    if has_custom_entries {
        return DeckBracketAssessment {
            public_badge: PublicBracketBadge {
                estimated_bracket: None,
                declared_bracket: manual_declared_bracket.map(|b| b.clamp(1, 5)),
                deterministic_floor: None,
                game_changer_count: 0,
                includes_universes_beyond: false,
                confidence: BracketConfidence::CustomUnrated,
                table_summary_tags: vec!["Custom / Unrated".to_owned()],
            },
            owner_explanation: "Decks containing Open Play custom cards bypass bracket evaluation."
                .to_owned(),
            canonical_cache_key: None,
        };
    }

    let floor = evaluate_deterministic_floor_with_manifest(cards, manifest);
    let cache_key = compute_bracket_cache_key(cards, COMMANDER_BRACKET_PROMPT_VERSION);
    let (estimated, confidence, mut tags, explanation) = match llm_estimate {
        Some((raw_bracket, conf, llm_tags, owner_text)) => (
            raw_bracket.clamp(floor.floor_bracket, 5),
            conf,
            llm_tags.into_iter().take(4).collect::<Vec<_>>(),
            owner_text,
        ),
        None => {
            let mut default_tags = Vec::new();
            if floor.mld_count > 0 {
                default_tags.push("Mass Land Denial".to_owned());
            }
            if floor.permanent_fast_mana_count > 0 {
                default_tags.push("Permanent Fast Mana".to_owned());
            }
            if floor.two_card_combos_found > 0 {
                default_tags.push("2-Card Combo".to_owned());
            }
            if floor.extra_turn_count >= 2 {
                default_tags.push("Multiple Extra Turns".to_owned());
            }
            if default_tags.is_empty() {
                default_tags.push(match floor.floor_bracket {
                    1 | 2 => "Battlecruiser / Casual Floor".to_owned(),
                    3 => "Clash / Interactive".to_owned(),
                    4 => "High-Power".to_owned(),
                    _ => "Unlimited".to_owned(),
                });
            }
            let summary = if floor.floor_reasons.is_empty() {
                "Evaluated using deterministic rules floor (LLM unavailable).".to_owned()
            } else {
                floor.floor_reasons.join("; ")
            };
            (
                floor.floor_bracket,
                BracketConfidence::FloorOnly,
                default_tags,
                summary,
            )
        }
    };

    if floor.includes_universes_beyond && !tags.iter().any(|t| t == "Includes UB") {
        if tags.len() >= 4 {
            tags.truncate(3);
        }
        tags.push("Includes UB".to_owned());
    }
    let declared = manual_declared_bracket.map(|b| b.clamp(floor.floor_bracket, 5));

    DeckBracketAssessment {
        public_badge: PublicBracketBadge {
            estimated_bracket: Some(estimated),
            declared_bracket: declared,
            deterministic_floor: Some(floor.floor_bracket),
            game_changer_count: floor.game_changer_count,
            includes_universes_beyond: floor.includes_universes_beyond,
            confidence,
            table_summary_tags: tags,
        },
        owner_explanation: explanation,
        canonical_cache_key: Some(cache_key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(oracle: &str, name: &str, gc: bool, ub: bool) -> BracketDeckCard {
        BracketDeckCard {
            oracle_id: oracle.to_owned(),
            canonical_name: name.to_owned(),
            section: "main".to_owned(),
            quantity: 1,
            is_game_changer: gc,
            is_universes_beyond: ub,
        }
    }

    #[test]
    fn deterministic_floor_enforces_game_changers_combos_mld_and_clamps_llm() {
        let deck = vec![
            card("o1", "Thassa's Oracle", true, false),
            card("o2", "Demonic Consultation", false, false),
            card("o3", "The One Ring", true, true),
        ];
        let floor = evaluate_deterministic_floor(&deck);
        assert_eq!(floor.floor_bracket, 4);
        assert_eq!(floor.game_changer_count, 2);
        assert_eq!(floor.two_card_combos_found, 1);
        assert!(floor.includes_universes_beyond);

        // Even if LLM says Bracket 2 or player tries to declare Bracket 1, clamped >= 4.
        let assessed = finalize_bracket_assessment(
            &deck,
            false,
            Some((
                2,
                BracketConfidence::Medium,
                vec!["Fast Combo Threat".to_owned()],
                "Oracle + Consultation combo".to_owned(),
            )),
            Some(1),
        );
        assert_eq!(assessed.public_badge.estimated_bracket, Some(4));
        assert_eq!(assessed.public_badge.declared_bracket, Some(4));

        // Outage fallback produces floor_only cleanly without blocking queue entry.
        let fallback = finalize_bracket_assessment(&deck, false, None, None);
        assert_eq!(fallback.public_badge.estimated_bracket, Some(4));
        assert_eq!(
            fallback.public_badge.confidence,
            BracketConfidence::FloorOnly
        );

        // Custom-card Open Play decks completely bypass Layer 2 LLM & cache.
        assert!(build_safe_llm_input(&deck, true, &floor).is_none());
        let custom = finalize_bracket_assessment(&deck, true, None, None);
        assert_eq!(
            custom.public_badge.confidence,
            BracketConfidence::CustomUnrated
        );
        assert_eq!(custom.canonical_cache_key, None);
    }

    #[test]
    fn global_cache_key_is_order_independent_and_immune_to_printing_swaps() {
        let mut islands_30 = card("o2", "Island", false, false);
        islands_30.quantity = 30;
        let a = vec![card("o1", "Sol Ring", false, false), islands_30];

        let mut alpha_15 = card("o2", "Island", false, false);
        alpha_15.quantity = 15;
        let mut unfinity_15 = card("o2", "Island", false, false);
        unfinity_15.quantity = 15;
        let b = vec![alpha_15, card("o1", "Sol Ring", false, true), unfinity_15];

        let key_a = compute_bracket_cache_key(&a, COMMANDER_BRACKET_PROMPT_VERSION);
        let key_b = compute_bracket_cache_key(&b, COMMANDER_BRACKET_PROMPT_VERSION);
        assert!(key_a.starts_with("sha256:"));
        assert_eq!(key_a.len(), 71);
        assert_eq!(key_a, key_b);

        // Any 2-card combo (including formerly "late-game" pairs) enforces Bracket 4+ under Dec 14, 2026 rules.
        let combo_deck = vec![
            card("o10", "Exquisite Blood", false, false),
            card("o11", "Sanguine Bond", false, false),
        ];
        assert_eq!(evaluate_deterministic_floor(&combo_deck).floor_bracket, 4);
    }

    #[test]
    fn dec_2026_rules_enforce_b5_mld_gc_caps_permanent_fast_mana_extra_turns_and_no_tutor_floor() {
        // Sol Ring alone is explicitly excluded from Permanent Fast Mana.
        let sol_ring_only = vec![card("o-sol", "Sol Ring", false, false)];
        let sol_floor = evaluate_deterministic_floor(&sol_ring_only);
        assert_eq!(sol_floor.floor_bracket, 1);
        assert_eq!(sol_floor.permanent_fast_mana_count, 0);

        // 1..=3 non-fast-mana Game Changers -> Bracket 3; 4..=6 -> Bracket 4; 7+ -> Bracket 5.
        let gcs_3: Vec<_> = ["Rhystic Study", "Smothering Tithe", "The One Ring"]
            .iter()
            .enumerate()
            .map(|(i, n)| card(&format!("gc-{i}"), n, true, false))
            .collect();
        assert_eq!(evaluate_deterministic_floor(&gcs_3).floor_bracket, 3);

        let gcs_6: Vec<_> = [
            "Rhystic Study",
            "Smothering Tithe",
            "The One Ring",
            "Cyclonic Rift",
            "Force of Will",
            "Mana Drain",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| card(&format!("gc6-{i}"), n, true, false))
        .collect();
        assert_eq!(evaluate_deterministic_floor(&gcs_6).floor_bracket, 4);

        let mut gcs_7 = gcs_6;
        gcs_7.push(card("gc7", "Griselbrand", true, false));
        assert_eq!(evaluate_deterministic_floor(&gcs_7).floor_bracket, 5);

        // Permanent Fast Mana: 1..=3 -> Bracket 4+, 4+ -> Bracket 5.
        let fast_1 = vec![card("fm-1", "Ancient Tomb", true, false)];
        let fm1_floor = evaluate_deterministic_floor(&fast_1);
        assert_eq!(fm1_floor.permanent_fast_mana_count, 1);
        assert_eq!(fm1_floor.floor_bracket, 4);

        let fast_4: Vec<_> = ["Ancient Tomb", "Chrome Mox", "Mox Opal", "Gemstone Caverns"]
            .iter()
            .enumerate()
            .map(|(i, n)| card(&format!("fm4-{i}"), n, true, false))
            .collect();
        let fm4_floor = evaluate_deterministic_floor(&fast_4);
        assert_eq!(fm4_floor.permanent_fast_mana_count, 4);
        assert_eq!(fm4_floor.floor_bracket, 5);

        // Mass Land Denial now enforces Bracket 5 (Unlimited).
        let mld = vec![card("mld-1", "Armageddon", false, false)];
        assert_eq!(evaluate_deterministic_floor(&mld).floor_bracket, 5);

        // Extra turns: 1 allowed in B1-B3, 2+ enforces Bracket 4+.
        let one_extra = vec![card("et-1", "Time Warp", false, false)];
        assert_eq!(evaluate_deterministic_floor(&one_extra).floor_bracket, 1);
        let two_extra = vec![
            card("et-1", "Time Warp", false, false),
            card("et-2", "Temporal Manipulation", false, false),
        ];
        assert_eq!(evaluate_deterministic_floor(&two_extra).floor_bracket, 4);

        // Non-GC nonland tutors do not independently escalate the deterministic floor.
        let tutors: Vec<_> = [
            "Grim Tutor",
            "Diabolic Intent",
            "Eladamri's Call",
            "Chord of Calling",
            "Finale of Devastation",
            "Spellseeker",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| card(&format!("tut-{i}"), n, false, false))
        .collect();
        let tutor_floor = evaluate_deterministic_floor(&tutors);
        assert_eq!(tutor_floor.tutor_count, 6);
        assert_eq!(tutor_floor.floor_bracket, 1);
    }

    #[test]
    fn synced_manifest_overrides_hardcoded_lists_with_live_spellbook_and_oracle_tags() {
        let manifest = CommanderBracketManifest {
            source_digest:
                "sha256:1111111111111111111111111111111111111111111111111111111111111111".to_owned(),
            mld_card_names: vec!["new future mld spell".to_owned()],
            extra_turn_card_names: vec![],
            nonland_tutor_card_names: vec![],
            permanent_fast_mana_card_names: vec![],
            two_card_combos: vec![SyncedTwoCardCombo {
                card_a: "brand new combo a".to_owned(),
                card_b: "brand new combo b".to_owned(),
                early_game: true,
            }],
        };
        let deck = vec![
            card("o1", "Brand  New Combo A", false, false),
            card("o2", "Brand New Combo B", false, false),
        ];
        assert_eq!(evaluate_deterministic_floor(&deck).floor_bracket, 1);
        let floor = evaluate_deterministic_floor_with_manifest(&deck, Some(&manifest));
        assert_eq!(floor.floor_bracket, 4);
        assert_eq!(floor.two_card_combos_found, 1);

        let finalized =
            finalize_bracket_assessment_with_manifest(&deck, false, None, Some(2), Some(&manifest));
        assert_eq!(finalized.public_badge.estimated_bracket, Some(4));
        assert_eq!(finalized.public_badge.declared_bracket, Some(4));
    }

    #[test]
    fn normalizes_diacritics_smart_quotes_single_slash_and_dfc_front_faces() {
        assert_eq!(
            normalize_card_lookup_name("Lim-D\u{00fb}l\u{2019}s Vault"),
            "lim-dul's vault"
        );
        assert_eq!(normalize_card_lookup_name("Fire/Ice"), "fire // ice");
        assert_eq!(
            normalize_card_lookup_name("  L\u{00f3}rien   Revealed "),
            "lorien revealed"
        );

        let manifest = CommanderBracketManifest {
            source_digest:
                "sha256:2222222222222222222222222222222222222222222222222222222222222222".to_owned(),
            mld_card_names: vec![],
            extra_turn_card_names: vec![],
            nonland_tutor_card_names: vec![
                "Lim-D\u{00fb}l's Vault".to_owned(),
                "Demonic Tutor".to_owned(),
                "Vampiric Tutor".to_owned(),
            ],
            permanent_fast_mana_card_names: default_permanent_fast_mana_card_names(),
            two_card_combos: vec![SyncedTwoCardCombo {
                card_a: "Birgi, God of Storytelling".to_owned(),
                card_b: "Grinning Ignus".to_owned(),
                early_game: true,
            }],
        };

        // Deck uses ASCII "Lim-Dul's Vault" and full DFC name "Birgi // Harnfel".
        let deck = vec![
            card("o1", "Lim-Dul's Vault", false, false),
            card("o2", "Demonic Tutor", false, false),
            card("o3", "Vampiric Tutor", false, false),
            card(
                "o4",
                "Birgi, God of Storytelling // Harnfel, Horn of Bounty",
                false,
                false,
            ),
            card("o5", "Grinning Ignus", false, false),
        ];
        let floor = evaluate_deterministic_floor_with_manifest(&deck, Some(&manifest));
        assert_eq!(floor.tutor_count, 3);
        assert_eq!(floor.two_card_combos_found, 1);
        assert_eq!(floor.floor_bracket, 4);
    }
}
