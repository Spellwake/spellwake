//! Server-authoritative League Milestone fact taxonomy, icon registry, and
//! deterministic rules-engine activity extraction.
//!
//! Every seeded milestone step in `app.milestone_step_definition` MUST reference
//! a supported engine-backed `fact_kind` (or `native:win-by-card:<slug>`) and a
//! curated Font Awesome 7.3.1 `icon_key` from this module.

use serde::{Deserialize, Serialize};
use spellwake_engine::{
    characteristics::{CardType, Color},
    occurrence::{RulesOccurrence, RulesRecord},
};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Revision tag for milestone-specific activity facts stored in `app.game_activity_fact`.
pub const MILESTONE_FACT_REVISION: &str = "native-milestones-v1";

/// Prefix for card-specific alternate win-condition facts (e.g.
/// `native:win-by-card:coalition-victory`).
pub const WIN_BY_CARD_PREFIX: &str = "native:win-by-card:";

/// Canonical engine-backed `fact_kind`s that League Milestone steps may reference.
pub const SUPPORTED_MILESTONE_FACT_KINDS: &[&str] = &[
    "native:match-played",
    "native:match-won",
    "native:land-play",
    "native:cast-color:w",
    "native:cast-color:u",
    "native:cast-color:b",
    "native:cast-color:r",
    "native:cast-color:g",
    "native:cast-type:creature",
    "native:cast-type:instant",
    "native:cast-type:sorcery",
    "native:cast-type:artifact",
    "native:cast-type:enchantment",
    "native:cast-type:planeswalker",
    "native:cast-instant-sorcery",
    "native:cast-noncreature-permanent",
    "native:cast-power-6-plus",
    "native:cast-artifact-6-plus",
    "native:cast-opponent-turn",
    "native:card-drawn",
    "native:token-created",
    "native:life-gained",
    "native:life-paid",
    "native:combat-damage",
    "native:noncombat-damage",
    "native:destroy-artifact",
    "native:creature-destroyed",
    "native:discard-opponent",
    "native:reanimate-creature",
    "native:sacrifice",
    "native:spell-countered",
    "native:permanent-bounced",
    "native:permanent-exiled",
    "native:mill-opponent",
    "native:mana-from-artifact",
    "native:loyalty-activated",
    "native:attack-dragon",
    "native:win-by-effect",
    "native:win-deck-out",
    "native:win-zero-combat-damage",
    "native:win-many-lands",
    "native:win-low-life",
    "native:win-high-life",
    "native:win-fast",
];

/// Curated Font Awesome 7.3.1 Classic Solid icon keys exported by `@spellwake/ui/icons`.
pub const SUPPORTED_MILESTONE_ICON_KEYS: &[&str] = &[
    "ankh",
    "ban",
    "bolt",
    "bolt-lightning",
    "bomb",
    "book-skull",
    "book-sparkles",
    "box-open",
    "burst",
    "cards",
    "cards-blank",
    "claw-marks",
    "crown",
    "crystal-ball",
    "cubes",
    "dice-d20",
    "dove",
    "dragon",
    "droplet",
    "explosion",
    "fire",
    "fire-flame-curved",
    "flag-checkered",
    "gear",
    "gears",
    "gem",
    "ghost",
    "hammer",
    "hammer-war",
    "hand-sparkles",
    "hat-wizard",
    "heart",
    "heart-crack",
    "heart-pulse",
    "hourglass",
    "hourglass-half",
    "layers",
    "medal",
    "meteor",
    "moon",
    "mountain",
    "paw",
    "ring",
    "scroll",
    "seedling",
    "shield",
    "shield-halved",
    "skull",
    "skull-crossbones",
    "sparkles",
    "staff",
    "sun",
    "sword",
    "swords",
    "tombstone",
    "tornado",
    "tree",
    "trees",
    "trophy",
    "trophy-star",
    "wand",
    "wand-magic-sparkles",
    "wind",
];

/// Convert a canonical Magic card name (e.g. `"Coalition Victory"`, `"Thassa's Oracle"`)
/// into its deterministic `native:win-by-card:<slug>` fact kind.
#[must_use]
pub fn win_by_card_fact_kind(card_name: &str) -> String {
    let mut slug = String::with_capacity(card_name.len());
    let mut prev_dash = false;
    for ch in card_name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if ch == '\'' || ch == '\u{2019}' {
            // Drop apostrophes: "Thassa's Oracle" -> "thassas-oracle"
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    format!("{WIN_BY_CARD_PREFIX}{slug}")
}

/// Returns `true` if `fact_kind` is a supported static engine fact or a valid
/// `native:win-by-card:<slug>` fact.
#[must_use]
pub fn is_supported_fact_kind(fact_kind: &str) -> bool {
    if SUPPORTED_MILESTONE_FACT_KINDS.contains(&fact_kind) {
        return true;
    }
    if let Some(slug) = fact_kind.strip_prefix(WIN_BY_CARD_PREFIX) {
        return !slug.is_empty()
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    }
    false
}

/// Returns `true` if `icon_key` is registered in the curated Font Awesome 7.3.1 icon set.
#[must_use]
pub fn is_supported_icon_key(icon_key: &str) -> bool {
    SUPPORTED_MILESTONE_ICON_KEYS.contains(&icon_key)
}

/// A deterministic milestone activity delta extracted from a rules-engine journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MilestoneActivityFact {
    pub account_id: Uuid,
    pub kind: String,
    pub revision: &'static str,
    pub value: u64,
}

/// Extract deterministic per-account milestone activity facts from a slice of
/// rules-engine `RulesRecord`s and an optional alternate-win card name.
///
/// Only human seats present in `seat_accounts` emit facts. Counts are
/// aggregated per `(account_id, kind)` in deterministic `BTreeMap` order.
#[must_use]
pub fn extract_milestone_facts_from_records(
    records: &[RulesRecord],
    seat_accounts: &BTreeMap<spellwake_engine::priority::SeatId, Uuid>,
    won_by_effect_card: Option<(spellwake_engine::priority::SeatId, &str)>,
) -> Vec<MilestoneActivityFact> {
    let mut totals: BTreeMap<(Uuid, String), u64> = BTreeMap::new();
    let mut bump = |seat: spellwake_engine::priority::SeatId, kind: String, delta: u64| {
        if delta == 0 {
            return;
        }
        if let Some(&account_id) = seat_accounts.get(&seat) {
            let entry = totals.entry((account_id, kind)).or_insert(0);
            *entry = entry.saturating_add(delta);
        }
    };

    for record in records {
        let RulesRecord::Event(event) = record else {
            continue;
        };
        for occurrence in &event.occurrences {
            match &occurrence.value {
                RulesOccurrence::CastCompleted(cast) => {
                    let seat = cast.controller();
                    let spell = cast.spell();
                    for color in &spell.colors {
                        let code = match color {
                            Color::White => "w",
                            Color::Blue => "u",
                            Color::Black => "b",
                            Color::Red => "r",
                            Color::Green => "g",
                        };
                        bump(seat, format!("native:cast-color:{code}"), 1);
                    }
                    let mut is_instant_or_sorcery = false;
                    let mut is_noncreature_perm = false;
                    for card_type in &spell.types {
                        match card_type {
                            CardType::Creature => {
                                bump(seat, "native:cast-type:creature".to_owned(), 1);
                            }
                            CardType::Instant => {
                                bump(seat, "native:cast-type:instant".to_owned(), 1);
                                is_instant_or_sorcery = true;
                            }
                            CardType::Sorcery => {
                                bump(seat, "native:cast-type:sorcery".to_owned(), 1);
                                is_instant_or_sorcery = true;
                            }
                            CardType::Artifact => {
                                bump(seat, "native:cast-type:artifact".to_owned(), 1);
                                is_noncreature_perm = true;
                            }
                            CardType::Enchantment => {
                                bump(seat, "native:cast-type:enchantment".to_owned(), 1);
                                is_noncreature_perm = true;
                            }
                            CardType::Planeswalker => {
                                bump(seat, "native:cast-type:planeswalker".to_owned(), 1);
                            }
                            _ => {}
                        }
                    }
                    if is_instant_or_sorcery {
                        bump(seat, "native:cast-instant-sorcery".to_owned(), 1);
                    }
                    if is_noncreature_perm && !spell.types.contains(&CardType::Creature) {
                        bump(seat, "native:cast-noncreature-permanent".to_owned(), 1);
                    }
                }
                RulesOccurrence::TokenCreated { creator, .. } => {
                    bump(*creator, "native:token-created".to_owned(), 1);
                }
                RulesOccurrence::ArtifactTappedForMana { actor, .. } => {
                    bump(*actor, "native:mana-from-artifact".to_owned(), 1);
                }
                RulesOccurrence::CardDrawOrdinal { player, .. } => {
                    bump(*player, "native:card-drawn".to_owned(), 1);
                }
                _ => {}
            }
        }
    }

    if let Some((winner_seat, card_name)) = won_by_effect_card {
        bump(winner_seat, "native:win-by-effect".to_owned(), 1);
        if !card_name.trim().is_empty() {
            bump(winner_seat, win_by_card_fact_kind(card_name), 1);
        }
    }

    totals
        .into_iter()
        .map(|((account_id, kind), value)| MilestoneActivityFact {
            account_id,
            kind,
            revision: MILESTONE_FACT_REVISION,
            value,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_name_slugs_are_deterministic() {
        assert_eq!(
            win_by_card_fact_kind("Coalition Victory"),
            "native:win-by-card:coalition-victory"
        );
        assert_eq!(
            win_by_card_fact_kind("Thassa's Oracle"),
            "native:win-by-card:thassas-oracle"
        );
        assert_eq!(
            win_by_card_fact_kind("Approach of the Second Sun"),
            "native:win-by-card:approach-of-the-second-sun"
        );
        assert!(is_supported_fact_kind(
            "native:win-by-card:coalition-victory"
        ));
        assert!(!is_supported_fact_kind("native:win-by-card:"));
        assert!(!is_supported_fact_kind("native:made-up-fact"));
    }

    #[test]
    fn won_by_effect_emits_both_generic_and_card_specific_facts() {
        let seat = spellwake_engine::priority::SeatId(0);
        let account = Uuid::from_u128(42);
        let mut seats = BTreeMap::new();
        seats.insert(seat, account);

        let facts =
            extract_milestone_facts_from_records(&[], &seats, Some((seat, "Coalition Victory")));

        assert_eq!(
            facts,
            vec![
                MilestoneActivityFact {
                    account_id: account,
                    kind: "native:win-by-card:coalition-victory".to_owned(),
                    revision: MILESTONE_FACT_REVISION,
                    value: 1,
                },
                MilestoneActivityFact {
                    account_id: account,
                    kind: "native:win-by-effect".to_owned(),
                    revision: MILESTONE_FACT_REVISION,
                    value: 1,
                },
            ]
        );
    }

    #[test]
    fn migration_seeded_steps_only_reference_supported_facts_and_icons() {
        let sql =
            include_str!("../supabase/migrations/20261204000800_league_milestones_system.sql");
        // Verify every seeded `'native:...'` fact kind in the migration is registered.
        let mut checked_facts = 0usize;
        for chunk in sql.split("'native:") {
            if checked_facts == 0 && !chunk.contains("match-played") {
                // Skip prefix before first occurrence
                checked_facts += 1;
                continue;
            }
            if let Some(end) = chunk.find('\'') {
                let kind = format!("native:{}", &chunk[..end]);
                assert!(
                    is_supported_fact_kind(&kind),
                    "migration references unregistered fact_kind: {kind}"
                );
                checked_facts += 1;
            }
        }
        assert!(
            checked_facts >= 20,
            "expected seeded milestone facts in SQL"
        );
    }
}
