//! Application-layer format classification, preview-format isolation, computed paper formats
//! (`pre-fire-modern`, `canadian-highlander`), and all-printings Universes Beyond derivation.
//!
//! Reuses `spellwake_content`'s canonical ordinary (`FORMATS`, `EXTENDED_PAPER_FORMATS`,
//! `COMPUTED_PAPER_FORMATS`) vs preview (`PREVIEW_FORMATS`) split so preview eligibility
//! (`future` / Future Standard) can never leak into ordinary constructed/commander legality
//! or competitive queues, digital-only formats (`alchemy`, `historic`, `timeless`, `brawl`)
//! are rejected under Zero-Alchemy policy, and invented overlays like `futuremodern` are
//! rejected rather than treated as legal.

use serde::{Deserialize, Serialize};
use spellwake_card_programs::commander::oracle_singleton_copy_limit;
pub use spellwake_content::{
    COMPUTED_PAPER_FORMATS, EXCLUDED_DIGITAL_FORMATS, EXTENDED_PAPER_FORMATS, FORMATS, FormatClass,
    Legality, PREVIEW_FORMATS, classify_format, is_computed_paper_format,
    is_excluded_digital_format, is_extended_paper_format,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
};

/// Canonical six core ordinary base format keys.
pub const ORDINARY_FORMATS: [&str; 6] = FORMATS;

/// Canonical isolated preview format keys (`future` = Future Standard only).
pub const ISOLATED_PREVIEW_FORMATS: [&str; 1] = PREVIEW_FORMATS;

/// All 63 legal sets in consolidated `pre-fire-modern` (`8ED` through `RNA`, including `TSB`),
/// immediately preceding *War of the Spark* and *Modern Horizons 1*.
pub const PRE_FIRE_MODERN_SETS: [&str; 63] = [
    "8ed", "mrd", "dst", "5dn", "chk", "bok", "sok", "9ed", "rav", "gpt", "dis", "csp", "tsp",
    "tsb", "plc", "fut", "10e", "lrw", "mor", "shm", "eve", "ala", "con", "arb", "m10", "zen",
    "wwk", "roe", "m11", "som", "mbs", "nph", "m12", "isd", "dka", "avr", "m13", "rtr", "gtc",
    "dgm", "m14", "ths", "bng", "jou", "m15", "ktk", "frf", "dtk", "ori", "bfz", "ogw", "soi",
    "emn", "kld", "aer", "akh", "hou", "xln", "rix", "dom", "m19", "grn", "rna",
];

/// Version identifier for the bundled Pre-FIRE Modern banlist snapshot (post-RNA, pre-WAR/MH1).
pub const PRE_FIRE_MODERN_BANLIST_REVISION: &str = "pre-fire-modern-2019-01-25-v1";

/// Official Modern banned list immediately after *Ravnica Allegiance* (January 2019).
pub const PRE_FIRE_MODERN_BANNED_CARDS: [&str; 34] = [
    "Ancient Den",
    "Birthing Pod",
    "Blazing Shoal",
    "Chrome Mox",
    "Cloudpost",
    "Dark Depths",
    "Deathrite Shaman",
    "Dig Through Time",
    "Dread Return",
    "Eye of Ugin",
    "Gitaxian Probe",
    "Glimpse of Nature",
    "Golgari Grave-Troll",
    "Great Furnace",
    "Green Sun's Zenith",
    "Hypergenesis",
    "Krark-Clan Ironworks",
    "Mental Misstep",
    "Ponder",
    "Preordain",
    "Punishing Fire",
    "Rite of Flame",
    "Seat of the Synod",
    "Second Sunrise",
    "Seething Song",
    "Sensei's Divining Top",
    "Skullclamp",
    "Splinter Twin",
    "Stoneforge Mystic",
    "Summer Bloom",
    "Treasure Cruise",
    "Tree of Tales",
    "Umezawa's Jitte",
    "Vault of Whispers",
];

/// Version identifier for the bundled Canadian Highlander 10-point manifest.
pub const CANADIAN_HIGHLANDER_POINTS_REVISION: &str = "canlander-2026-q4-v1";

/// Maximum total points allowed in a Canadian Highlander deck.
pub const CANADIAN_HIGHLANDER_MAX_POINTS: u32 = 10;

/// Minimum main-deck size for Canadian Highlander.
pub const CANADIAN_HIGHLANDER_MIN_DECK_SIZE: usize = 100;

/// Canonical Canadian Highlander pointed cards `(English Oracle name, point value)`.
pub const CANADIAN_HIGHLANDER_POINTS_LIST: &[(&str, u32)] = &[
    ("Ancestral Recall", 7),
    ("Black Lotus", 7),
    ("Time Walk", 7),
    ("Time Vault", 7),
    ("Thassa's Oracle", 7),
    ("Flash", 5),
    ("Demonic Tutor", 4),
    ("Mana Crypt", 4),
    ("Sol Ring", 4),
    ("Mox Emerald", 3),
    ("Mox Jet", 3),
    ("Mox Pearl", 3),
    ("Mox Ruby", 3),
    ("Mox Sapphire", 3),
    ("Tinker", 3),
    ("Underworld Breach", 3),
    ("Minsc & Boo, Timeless Heroes", 2),
    ("Mana Vault", 2),
    ("Mystical Tutor", 2),
    ("Vampiric Tutor", 2),
    ("Merchant Scroll", 1),
    ("Imperial Seal", 1),
    ("Enlightened Tutor", 1),
    ("Gamble", 1),
    ("Intuition", 1),
    ("Natural Order", 1),
    ("Personal Tutor", 1),
    ("Spellseeker", 1),
    ("Summoner's Pact", 1),
    ("Survival of the Fittest", 1),
    ("Worldly Tutor", 1),
    ("Tolarian Academy", 1),
    ("Gaea's Cradle", 1),
    ("Ancient Tomb", 1),
    ("Strip Mine", 1),
    ("Wasteland", 1),
    ("Library of Alexandria", 1),
    ("Mishra's Workshop", 1),
    ("Bazaar of Baghdad", 1),
    ("Karakas", 1),
    ("Dark Ritual", 1),
    ("Fastbond", 1),
    ("Mox Diamond", 1),
    ("Chrome Mox", 1),
    ("Force of Will", 1),
    ("Mana Drain", 1),
    ("Daze", 1),
    ("Mental Misstep", 1),
    ("Mind Twist", 1),
    ("Balance", 1),
    ("Channel", 1),
    ("Demonic Consultation", 1),
    ("Tainted Pact", 1),
    ("Doomsday", 1),
    ("Gifts Ungiven", 1),
    ("Oath of Druids", 1),
    ("Price of Progress", 1),
    ("True-Name Nemesis", 1),
    ("Oko, Thief of Crowns", 1),
    ("White Plume Adventurer", 1),
    ("Seasoned Dungeoneer", 1),
    ("Nadu, Winged Wisdom", 1),
    ("Psychic Frog", 1),
    ("Orcish Bowmasters", 1),
    ("Dig Through Time", 1),
    ("Treasure Cruise", 1),
    ("Timetwister", 1),
    ("Wheel of Fortune", 1),
    ("Yawgmoth's Will", 1),
    ("Uro, Titan of Nature's Wrath", 1),
];

/// Returns `true` if `set_code` (ASCII case-insensitive) is one of the 63 Pre-FIRE Modern sets.
#[must_use]
pub fn is_pre_fire_modern_set(set_code: &str) -> bool {
    PRE_FIRE_MODERN_SETS
        .iter()
        .any(|legal| legal.eq_ignore_ascii_case(set_code))
}

/// Build the default Pre-FIRE Modern banlist keyed by normalized lowercase card name.
#[must_use]
pub fn default_pre_fire_modern_banlist() -> BTreeSet<String> {
    PRE_FIRE_MODERN_BANNED_CARDS
        .into_iter()
        .map(normalize_card_name)
        .collect()
}

/// Derive `pre-fire-modern` legality from **all printings** of an Oracle card (never from
/// single-printing `oracle_cards`), ensuring reprinted staples remain legal while post-RNA
/// originals are excluded.
#[must_use]
pub fn compute_pre_fire_modern_legality(
    all_printing_set_codes: &[&str],
    card_name: &str,
    banlist: &BTreeSet<String>,
) -> Legality {
    let printed_in_window = all_printing_set_codes
        .iter()
        .any(|code| is_pre_fire_modern_set(code));
    if !printed_in_window {
        return Legality::NotLegal;
    }
    if banlist.contains(&normalize_card_name(card_name)) {
        Legality::Banned
    } else {
        Legality::Legal
    }
}

/// Determine whether one printing is Universes Beyond from its Scryfall `promo_types` and `security_stamp`.
#[must_use]
pub fn is_printing_universes_beyond(promo_types: &[String], security_stamp: Option<&str>) -> bool {
    promo_types
        .iter()
        .any(|tag| tag.eq_ignore_ascii_case("universesbeyond"))
        || security_stamp.is_some_and(|stamp| stamp.eq_ignore_ascii_case("triangle"))
}

/// Printing-aggregated Universes Beyond summary for one Oracle card across all printings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OracleUbSummary {
    pub has_ub_printing: bool,
    pub ub_only_oracle: bool,
}

impl OracleUbSummary {
    /// Aggregate across every printing of an Oracle card. A card with both UB and non-UB
    /// printings (e.g., *Sol Ring*) has `has_ub_printing = true` and `ub_only_oracle = false`.
    #[must_use]
    pub fn from_printings<I: IntoIterator<Item = bool>>(printing_ub_flags: I) -> Self {
        let mut count = 0usize;
        let mut ub_count = 0usize;
        for is_ub in printing_ub_flags {
            count += 1;
            if is_ub {
                ub_count += 1;
            }
        }
        Self {
            has_ub_printing: ub_count > 0,
            ub_only_oracle: count > 0 && ub_count == count,
        }
    }
}

/// Build the default Canadian Highlander points map keyed by normalized lowercase Oracle name.
#[must_use]
pub fn default_canadian_highlander_points() -> BTreeMap<String, u32> {
    CANADIAN_HIGHLANDER_POINTS_LIST
        .iter()
        .map(|(name, points)| (normalize_card_name(name), *points))
        .collect()
}

/// Single deck entry passed into the Canadian Highlander validator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanlanderDeckEntry {
    pub name: String,
    pub type_line: String,
    pub oracle_text: String,
    pub section: String,
    pub quantity: usize,
    pub vintage_legality: Legality,
}

/// Pointed card contribution reported by the Canadian Highlander validator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointedCardSummary {
    pub name: String,
    pub points: u32,
}

/// Typed violation returned by Canadian Highlander deck validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CanlanderViolation {
    DisallowedSection {
        section: String,
        card_name: String,
    },
    MainDeckTooSmall {
        actual: usize,
        minimum: usize,
    },
    NotVintageEligible {
        card_name: String,
        status: Legality,
    },
    CopyLimitExceeded {
        card_name: String,
        quantity: usize,
        limit: usize,
    },
    PointsBudgetExceeded {
        total_points: u32,
        max_points: u32,
    },
}

/// Complete Canadian Highlander validation summary (used for WIP Deck Builder badges and
/// hard match-admission rejection).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanlanderValidationReport {
    pub points_revision: String,
    pub main_count: usize,
    pub total_points: u32,
    pub max_points: u32,
    pub pointed_cards: Vec<PointedCardSummary>,
    pub violations: Vec<CanlanderViolation>,
}

impl CanlanderValidationReport {
    /// Returns `true` when the deck has zero Canadian Highlander format violations.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.violations.is_empty()
    }
}

/// Validate a Canadian Highlander deck against Vintage legality, 100-card singleton rules
/// (using shared `oracle_singleton_copy_limit`), explicit `sideboard`/`companion` rejection,
/// and the versioned 10-point manifest.
///
/// `points_manifest` keys must be pre-normalized lowercase English Oracle names (as returned
/// by [`default_canadian_highlander_points`]). Pass `allow_considering = true` for WIP Deck
/// Builder checks and `false` for strict match admission.
#[must_use]
pub fn validate_canadian_highlander_deck_with_options(
    entries: &[CanlanderDeckEntry],
    points_manifest: &BTreeMap<String, u32>,
    points_revision: &str,
    allow_considering: bool,
) -> CanlanderValidationReport {
    let mut main_count = 0usize;
    let mut violations = Vec::new();
    let mut copies_by_name: BTreeMap<String, (String, usize, usize)> = BTreeMap::new();
    let mut pointed_by_name: BTreeMap<String, (String, u32)> = BTreeMap::new();

    for entry in entries {
        if entry.quantity == 0 {
            continue;
        }
        let section = entry.section.as_str();
        if allow_considering && section == "considering" {
            continue;
        }
        if section != "main" {
            violations.push(CanlanderViolation::DisallowedSection {
                section: entry.section.clone(),
                card_name: entry.name.clone(),
            });
            continue;
        }

        main_count = main_count.saturating_add(entry.quantity);

        if !entry.vintage_legality.is_eligible() {
            violations.push(CanlanderViolation::NotVintageEligible {
                card_name: entry.name.clone(),
                status: entry.vintage_legality.clone(),
            });
        }

        let normalized = normalize_card_name(&entry.name);
        let limit = oracle_singleton_copy_limit(&entry.name, &entry.type_line, &entry.oracle_text);
        let slot = copies_by_name
            .entry(normalized.clone())
            .or_insert_with(|| (entry.name.clone(), 0, limit));
        slot.1 = slot.1.saturating_add(entry.quantity);

        if let Some(&points) = points_manifest.get(&normalized) {
            pointed_by_name
                .entry(normalized)
                .or_insert_with(|| (entry.name.clone(), points));
        }
    }

    if main_count < CANADIAN_HIGHLANDER_MIN_DECK_SIZE {
        violations.push(CanlanderViolation::MainDeckTooSmall {
            actual: main_count,
            minimum: CANADIAN_HIGHLANDER_MIN_DECK_SIZE,
        });
    }

    for (card_name, quantity, limit) in copies_by_name.into_values() {
        if quantity > limit {
            violations.push(CanlanderViolation::CopyLimitExceeded {
                card_name,
                quantity,
                limit,
            });
        }
    }

    let mut pointed_cards: Vec<PointedCardSummary> = pointed_by_name
        .into_values()
        .map(|(name, points)| PointedCardSummary { name, points })
        .collect();
    pointed_cards.sort_by(|a, b| b.points.cmp(&a.points).then_with(|| a.name.cmp(&b.name)));

    let total_points = pointed_cards
        .iter()
        .fold(0u32, |acc, item| acc.saturating_add(item.points));
    if total_points > CANADIAN_HIGHLANDER_MAX_POINTS {
        violations.push(CanlanderViolation::PointsBudgetExceeded {
            total_points,
            max_points: CANADIAN_HIGHLANDER_MAX_POINTS,
        });
    }

    CanlanderValidationReport {
        points_revision: points_revision.to_owned(),
        main_count,
        total_points,
        max_points: CANADIAN_HIGHLANDER_MAX_POINTS,
        pointed_cards,
        violations,
    }
}

/// Convenience wrapper for WIP Deck Builder validation (ignores `considering` entries).
#[must_use]
pub fn validate_canadian_highlander_deck(
    entries: &[CanlanderDeckEntry],
    points_manifest: &BTreeMap<String, u32>,
    points_revision: &str,
) -> CanlanderValidationReport {
    validate_canadian_highlander_deck_with_options(entries, points_manifest, points_revision, true)
}

/// Strict match-admission validator for Canadian Highlander (forbids all non-`main` sections).
#[must_use]
pub fn validate_canadian_highlander_admission(
    entries: &[CanlanderDeckEntry],
    points_manifest: &BTreeMap<String, u32>,
    points_revision: &str,
) -> CanlanderValidationReport {
    validate_canadian_highlander_deck_with_options(entries, points_manifest, points_revision, false)
}

fn normalize_card_name(name: &str) -> String {
    name.trim().replace('’', "'").to_ascii_lowercase()
}

/// Typed rejection when evaluating a card's format legality across ordinary vs preview scopes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatLegalityError {
    /// Format key is neither a supported ordinary base format nor a supported preview format.
    UnknownFormat(String),
    /// A preview legality map accidentally contained an ordinary format key or vice versa.
    ScopeContamination {
        scope: FormatClass,
        foreign_key: String,
    },
}

impl fmt::Display for FormatLegalityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat(key) => write!(f, "unsupported format key: {key}"),
            Self::ScopeContamination { scope, foreign_key } => {
                write!(
                    f,
                    "format scope {scope:?} contains foreign key {foreign_key}"
                )
            }
        }
    }
}

impl Error for FormatLegalityError {}

/// Evaluated legality decision for a single card in one explicitly classified format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatLegalityDecision {
    pub format_key: String,
    pub format_class: FormatClass,
    pub status: Legality,
    pub allowed: bool,
    pub competitive_queue_allowed: bool,
}

/// Returns `true` only for ordinary base formats; preview formats cannot enter competitive queues.
#[must_use]
pub fn is_competitive_eligible_format(format_key: &str) -> bool {
    classify_format(format_key) == Some(FormatClass::Ordinary)
}

/// Evaluate whether a card is legal in `requested_format`, strictly isolating ordinary
/// legalities from preview (`future`) legalities.
///
/// # Errors
/// Returns [`FormatLegalityError::UnknownFormat`] if `requested_format` is unmapped (including
/// invented keys such as `futuremodern` or `futurelegacy`), or
/// [`FormatLegalityError::ScopeContamination`] if either legality map carries keys from the
/// opposite format class.
pub fn evaluate_card_legality(
    requested_format: &str,
    ordinary_legalities: &BTreeMap<String, Legality>,
    preview_legalities: &BTreeMap<String, Legality>,
) -> Result<FormatLegalityDecision, FormatLegalityError> {
    for key in ordinary_legalities.keys() {
        if classify_format(key) == Some(FormatClass::Preview) {
            return Err(FormatLegalityError::ScopeContamination {
                scope: FormatClass::Ordinary,
                foreign_key: key.clone(),
            });
        }
    }
    for key in preview_legalities.keys() {
        if classify_format(key) == Some(FormatClass::Ordinary) {
            return Err(FormatLegalityError::ScopeContamination {
                scope: FormatClass::Preview,
                foreign_key: key.clone(),
            });
        }
    }

    let format_class = classify_format(requested_format)
        .ok_or_else(|| FormatLegalityError::UnknownFormat(requested_format.to_owned()))?;

    let status = match format_class {
        FormatClass::Ordinary => ordinary_legalities
            .get(requested_format)
            .cloned()
            .unwrap_or(Legality::Missing),
        FormatClass::Preview => preview_legalities
            .get(requested_format)
            .cloned()
            .unwrap_or(Legality::Missing),
    };

    let allowed = status.is_eligible();
    let competitive_queue_allowed = allowed && format_class == FormatClass::Ordinary;

    Ok(FormatLegalityDecision {
        format_key: requested_format.to_owned(),
        format_class,
        status,
        allowed,
        competitive_queue_allowed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordinary_map(entries: &[(&str, Legality)]) -> BTreeMap<String, Legality> {
        entries
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    #[test]
    fn preview_future_legality_never_leaks_into_ordinary_standard_or_competitive_queues() {
        let ordinary = ordinary_map(&[
            ("standard", Legality::NotLegal),
            ("modern", Legality::Legal),
            ("commander", Legality::Legal),
        ]);
        let preview = ordinary_map(&[("future", Legality::Legal)]);

        // Preview-set reprint: legal in Future Standard, NOT legal in ordinary Standard.
        let std_decision = evaluate_card_legality("standard", &ordinary, &preview).unwrap();
        assert_eq!(std_decision.format_class, FormatClass::Ordinary);
        assert_eq!(std_decision.status, Legality::NotLegal);
        assert!(!std_decision.allowed);
        assert!(!std_decision.competitive_queue_allowed);

        // Existing ordinary Modern legality is preserved while a new printing is previewed.
        let mod_decision = evaluate_card_legality("modern", &ordinary, &preview).unwrap();
        assert!(mod_decision.allowed);
        assert!(mod_decision.competitive_queue_allowed);

        // Preview format allows preview play only, never competitive queues.
        let future_decision = evaluate_card_legality("future", &ordinary, &preview).unwrap();
        assert_eq!(future_decision.format_class, FormatClass::Preview);
        assert!(future_decision.allowed);
        assert!(!future_decision.competitive_queue_allowed);
        assert!(!is_competitive_eligible_format("future"));
        assert!(is_competitive_eligible_format("standard"));
    }

    #[test]
    fn rejects_invented_future_overlays_and_cross_scope_contamination() {
        let ordinary = ordinary_map(&[("standard", Legality::Legal)]);
        let preview = ordinary_map(&[("future", Legality::Legal)]);

        assert_eq!(
            evaluate_card_legality("futuremodern", &ordinary, &preview),
            Err(FormatLegalityError::UnknownFormat("futuremodern".into()))
        );
        assert_eq!(
            evaluate_card_legality("futurelegacy", &ordinary, &preview),
            Err(FormatLegalityError::UnknownFormat("futurelegacy".into()))
        );

        let contaminated_ordinary =
            ordinary_map(&[("standard", Legality::Legal), ("future", Legality::Legal)]);
        assert_eq!(
            evaluate_card_legality("standard", &contaminated_ordinary, &preview),
            Err(FormatLegalityError::ScopeContamination {
                scope: FormatClass::Ordinary,
                foreign_key: "future".into(),
            })
        );

        let contaminated_preview =
            ordinary_map(&[("future", Legality::Legal), ("modern", Legality::Legal)]);
        assert_eq!(
            evaluate_card_legality("future", &ordinary, &contaminated_preview),
            Err(FormatLegalityError::ScopeContamination {
                scope: FormatClass::Preview,
                foreign_key: "modern".into(),
            })
        );
    }

    #[test]
    fn missing_or_unknown_legality_is_never_silently_allowed() {
        let ordinary = ordinary_map(&[("standard", Legality::Unknown("unmapped".into()))]);
        let preview = BTreeMap::new();

        let unknown = evaluate_card_legality("standard", &ordinary, &preview).unwrap();
        assert!(!unknown.allowed);

        let missing = evaluate_card_legality("pioneer", &ordinary, &preview).unwrap();
        assert_eq!(missing.status, Legality::Missing);
        assert!(!missing.allowed);

        let missing_preview = evaluate_card_legality("future", &ordinary, &preview).unwrap();
        assert_eq!(missing_preview.status, Legality::Missing);
        assert!(!missing_preview.allowed);
    }

    #[test]
    fn extended_and_computed_paper_formats_pass_while_digital_formats_fail() {
        let ordinary = ordinary_map(&[
            ("pauper", Legality::Legal),
            ("premodern", Legality::Legal),
            ("predh", Legality::Legal),
            ("paupercommander", Legality::Legal),
            ("duel", Legality::Banned),
            ("oldschool", Legality::NotLegal),
            ("oathbreaker", Legality::Legal),
            ("tlr", Legality::Legal),
            ("pre-fire-modern", Legality::Legal),
            ("canadian-highlander", Legality::Legal),
        ]);
        let preview = BTreeMap::new();

        for key in EXTENDED_PAPER_FORMATS
            .into_iter()
            .chain(COMPUTED_PAPER_FORMATS)
        {
            assert!(is_competitive_eligible_format(key));
            let decision = evaluate_card_legality(key, &ordinary, &preview).unwrap();
            assert_eq!(decision.format_class, FormatClass::Ordinary);
        }

        for digital in EXCLUDED_DIGITAL_FORMATS {
            assert!(!is_competitive_eligible_format(digital));
            assert_eq!(
                evaluate_card_legality(digital, &ordinary, &preview),
                Err(FormatLegalityError::UnknownFormat(digital.to_owned()))
            );
        }
    }

    #[test]
    fn pre_fire_modern_uses_all_printings_including_tsb_and_banlist() {
        assert_eq!(PRE_FIRE_MODERN_SETS.len(), 63);
        assert!(is_pre_fire_modern_set("tsb"));
        assert!(is_pre_fire_modern_set("8ED"));
        assert!(is_pre_fire_modern_set("RNA"));
        assert!(!is_pre_fire_modern_set("war"));
        assert!(!is_pre_fire_modern_set("mh1"));

        let banlist = default_pre_fire_modern_banlist();
        // Lightning Bolt reprinted after 2019 remains legal because M10/M11 are in the window.
        assert_eq!(
            compute_pre_fire_modern_legality(&["fdn", "2x2", "m11"], "Lightning Bolt", &banlist),
            Legality::Legal
        );
        // Time Spiral Timeshifted card is legal.
        assert_eq!(
            compute_pre_fire_modern_legality(&["tsb"], "Lord of Atlantis", &banlist),
            Legality::Legal
        );
        // Post-RNA card is excluded.
        assert_eq!(
            compute_pre_fire_modern_legality(&["mh2", "mul"], "Ragavan, Nimble Pilferer", &banlist),
            Legality::NotLegal
        );
        // Splinter Twin was banned in RNA-era Modern.
        assert_eq!(
            compute_pre_fire_modern_legality(&["roe", "mm2"], "Splinter Twin", &banlist),
            Legality::Banned
        );
    }

    #[test]
    fn universes_beyond_distinguishes_reprints_from_ub_only_oracles() {
        assert!(is_printing_universes_beyond(
            &["universesbeyond".to_owned()],
            None
        ));
        assert!(is_printing_universes_beyond(&[], Some("triangle")));
        assert!(!is_printing_universes_beyond(&[], Some("oval")));

        // Sol Ring has both UB and non-UB printings.
        let sol_ring = OracleUbSummary::from_printings([true, false, false]);
        assert!(sol_ring.has_ub_printing);
        assert!(!sol_ring.ub_only_oracle);

        // The One Ring has only UB printings.
        let one_ring = OracleUbSummary::from_printings([true, true]);
        assert!(one_ring.has_ub_printing);
        assert!(one_ring.ub_only_oracle);
    }

    #[test]
    fn canadian_highlander_validates_points_sections_singleton_and_vintage_pool() {
        let points = default_canadian_highlander_points();
        let entry = |name: &str,
                     type_line: &str,
                     oracle_text: &str,
                     section: &str,
                     quantity: usize,
                     vintage: Legality| {
            CanlanderDeckEntry {
                name: name.to_owned(),
                type_line: type_line.to_owned(),
                oracle_text: oracle_text.to_owned(),
                section: section.to_owned(),
                quantity,
                vintage_legality: vintage,
            }
        };

        // Valid 100-card deck: Black Lotus (7) + Mox Sapphire (3) = 10 pts,
        // 7 Seven Dwarves, 9 Nazgul, 82 Islands.
        let valid_deck = vec![
            entry(
                "Black Lotus",
                "Artifact",
                "",
                "main",
                1,
                Legality::Restricted,
            ),
            entry(
                "Mox Sapphire",
                "Artifact",
                "",
                "main",
                1,
                Legality::Restricted,
            ),
            entry(
                "Seven Dwarves",
                "Creature — Dwarf",
                "A deck can have up to seven cards named Seven Dwarves.",
                "main",
                7,
                Legality::Legal,
            ),
            entry(
                "Nazgûl",
                "Creature — Wraith Knight",
                "A deck can have up to nine cards named Nazgûl.",
                "main",
                9,
                Legality::Legal,
            ),
            entry(
                "Island",
                "Basic Land — Island",
                "",
                "main",
                82,
                Legality::Legal,
            ),
        ];
        let report = validate_canadian_highlander_deck(
            &valid_deck,
            &points,
            CANADIAN_HIGHLANDER_POINTS_REVISION,
        );
        assert!(report.is_valid(), "{:?}", report.violations);
        assert_eq!(report.total_points, 10);
        assert_eq!(report.main_count, 100);

        // Invalid deck: 11 pts + sideboard + companion + duplicate non-basic + Vintage banned.
        let invalid_deck = vec![
            entry(
                "Black Lotus",
                "Artifact",
                "",
                "main",
                1,
                Legality::Restricted,
            ),
            entry("Sol Ring", "Artifact", "", "main", 1, Legality::Restricted),
            entry("Lightning Bolt", "Instant", "", "main", 2, Legality::Legal),
            entry("Chaos Orb", "Artifact", "", "main", 1, Legality::Banned),
            entry(
                "Lurrus of the Dream-Den",
                "Creature",
                "",
                "companion",
                1,
                Legality::Legal,
            ),
            entry("Pyroblast", "Instant", "", "sideboard", 1, Legality::Legal),
            entry(
                "Island",
                "Basic Land — Island",
                "",
                "main",
                90,
                Legality::Legal,
            ),
        ];
        let bad = validate_canadian_highlander_deck(
            &invalid_deck,
            &points,
            CANADIAN_HIGHLANDER_POINTS_REVISION,
        );
        assert!(!bad.is_valid());
        assert_eq!(bad.total_points, 11);
        assert!(bad.violations.iter().any(|v| matches!(
            v,
            CanlanderViolation::PointsBudgetExceeded {
                total_points: 11,
                max_points: 10
            }
        )));
        assert!(bad.violations.iter().any(|v| matches!(v, CanlanderViolation::DisallowedSection { section, .. } if section == "companion")));
        assert!(bad.violations.iter().any(|v| matches!(v, CanlanderViolation::DisallowedSection { section, .. } if section == "sideboard")));
        assert!(bad.violations.iter().any(|v| matches!(v, CanlanderViolation::CopyLimitExceeded { card_name, quantity: 2, limit: 1 } if card_name == "Lightning Bolt")));
        assert!(bad.violations.iter().any(|v| matches!(v, CanlanderViolation::NotVintageEligible { card_name, .. } if card_name == "Chaos Orb")));
        assert!(bad.violations.iter().any(|v| matches!(
            v,
            CanlanderViolation::MainDeckTooSmall {
                actual: 95,
                minimum: 100
            }
        )));
    }
}
