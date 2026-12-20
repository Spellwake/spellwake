//! Canonical Spellwake catalogue & rules-engine eligibility policy.
//!
//! Loaded once from `crates/contracts/catalogue-policy.v1.json` so the Oracle
//! Parser, Rules Engine, Postgres seeder, application API, and web client all
//! classify every set and printing identically into one of 3 buckets:
//!
//! 1. [`CardBucket::Collectible`] — Site Catalogue: **Yes** | Parser & Engine: **Yes**
//! 2. [`CardBucket::InGameOnly`] — Site Collection/Market/Decks: **No** | Parser, Engine & Battlefield Renderer: **Yes**
//! 3. [`CardBucket::Excluded`] — Site: **No** | Parser & Engine: **No**

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const POLICY_JSON: &str = include_str!("../catalogue-policy.v1.json");

/// Canonical 3-bucket classification shared across Site DB, Parser, and Rules Engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardBucket {
    /// Paper Magic card that players can open, own, trade, predict, and build decks with.
    /// Includes all black-border sets (previews + banned-everywhere black-border cards),
    /// official Un-sets + `sunf` sticker sheets, Mystery Booster playtest (`mb2`/`cmb1`/`cmb2`),
    /// and the 12 sealed collector sets (`ced`, `cei`, `30a`, `ptc`, `wc97`-`wc04`).
    /// 100% target for the parser and rules engine.
    Collectible,
    /// Non-collectible in-game object or hosted game-mode supplement:
    /// Tokens, Emblems, Dungeons/helpers, Planechase (`planar`), Archenemy (`scheme`),
    /// and PvE Challenge Decks (`tbth`, `tdag`, `tfth`).
    /// Excluded from Collection/Market/Predictions/Decks; 100% target for parser,
    /// rules engine, and battlefield renderer.
    InGameOnly,
    /// Excluded everywhere (digital-only/Alchemy/MTGO-only, booster minigame ad inserts,
    /// art series, checklist cards, oversized displays, 1-of-1 trophies, Vanguard, `unk`/`phtr`).
    Excluded,
}

impl CardBucket {
    /// True if this card/set belongs in the site's collectible catalogue (Collection, Market, Supply, Predictions).
    #[must_use]
    pub const fn is_collectible(self) -> bool {
        matches!(self, Self::Collectible)
    }

    /// True if the Oracle Parser and Rules Engine must support this card/object.
    #[must_use]
    pub const fn is_engine_supported(self) -> bool {
        matches!(self, Self::Collectible | Self::InGameOnly)
    }
}

/// Non-collectible in-game object & hosted game-mode supplement rules.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InGameOnlyPolicy {
    pub token_and_emblem_layouts: Vec<String>,
    pub token_set_types: Vec<String>,
    pub token_set_name_prefixes: Vec<String>,
    pub token_set_name_suffixes: Vec<String>,
    pub planechase_layouts: Vec<String>,
    pub planechase_set_types: Vec<String>,
    pub planechase_set_codes: Vec<String>,
    pub archenemy_layouts: Vec<String>,
    pub archenemy_set_types: Vec<String>,
    pub archenemy_set_codes: Vec<String>,
    pub pve_challenge_set_codes: Vec<String>,
}

/// Excluded set and layout rules.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExcludedPolicy {
    pub set_types: Vec<String>,
    pub set_codes: Vec<String>,
    pub set_name_suffixes: Vec<String>,
    pub layouts: Vec<String>,
}

/// Declarative Spellwake catalogue policy parsed from `catalogue-policy.v1.json`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CataloguePolicy {
    pub version: String,
    pub paper_only: bool,
    pub exclude_digital: bool,
    pub base_formats: Vec<String>,
    pub included_collector_memorabilia_set_codes: Vec<String>,
    pub official_un_set_codes: Vec<String>,
    pub sticker_sheet_set_codes: Vec<String>,
    pub playtest_set_codes: Vec<String>,
    pub square_corner_set_codes: Vec<String>,
    pub in_game_only: InGameOnlyPolicy,
    pub excluded: ExcludedPolicy,
}

fn contains_ci(list: &[String], needle: &str) -> bool {
    list.iter().any(|entry| entry.eq_ignore_ascii_case(needle))
}

/// Collapse alternate reversible printings of a single Oracle identity. Preserve
/// other face-only records separately from cards with a top-level Oracle ID.
#[must_use]
pub fn audit_card_key<'a>(
    oracle: Option<&str>,
    layout: &str,
    faces: impl Iterator<Item = &'a str>,
    printing: &str,
    sequence: usize,
) -> String {
    if let Some(id) = oracle.map(str::trim).filter(|id| !id.is_empty()) {
        return id.to_owned();
    }
    let mut ids = faces.map(str::trim).filter(|id| !id.is_empty());
    if let Some(first) = ids.next() {
        if layout == "reversible_card" && ids.all(|id| id == first) {
            return first.to_owned();
        }
        return format!("face-oracle:{first}");
    }
    if printing.trim().is_empty() {
        format!("seq:{sequence}")
    } else {
        format!("id:{printing}")
    }
}

/// Scryfall-native tabletop paper format legality keys used to recognize paper-legal
/// Oracle cards even when Scryfall's single representative printing in `oracle-cards`
/// is a digital-only MTGO remaster (`vma`, `tpr`, `me1`..`me4`) or an excluded
/// promotional/memorabilia reprint (e.g. `ovnt`, `olgc`, `ptg`). Digital-only formats
/// (`alchemy`, `historic`, `timeless`, `brawl`, `standardbrawl`, `gladiator`) are
/// intentionally omitted.
pub const PAPER_FORMAT_LEGALITY_KEYS: &[&str] = &[
    "standard",
    "pioneer",
    "modern",
    "legacy",
    "vintage",
    "pauper",
    "commander",
    "duel",
    "oldschool",
    "premodern",
    "predh",
    "penny",
    "oathbreaker",
    "paupercommander",
    "tlr",
];

impl CataloguePolicy {
    /// True if a raw Scryfall `legalities` map reports `legal`, `restricted`, or `banned`
    /// in at least one tabletop paper format.
    #[must_use]
    pub fn has_paper_format_legality<'a, I>(legalities: I) -> bool
    where
        I: IntoIterator<Item = (&'a str, &'a str)>,
    {
        legalities.into_iter().any(|(format, status)| {
            PAPER_FORMAT_LEGALITY_KEYS
                .iter()
                .any(|key| key.eq_ignore_ascii_case(format))
                && (status.eq_ignore_ascii_case("legal")
                    || status.eq_ignore_ascii_case("restricted")
                    || status.eq_ignore_ascii_case("banned"))
        })
    }

    /// Returns the embedded canonical catalogue policy (`catalogue-policy.v1.json`).
    #[must_use]
    pub fn canonical() -> &'static Self {
        static POLICY: OnceLock<CataloguePolicy> = OnceLock::new();
        POLICY.get_or_init(|| {
            serde_json::from_str(POLICY_JSON)
                .expect("embedded crates/contracts/catalogue-policy.v1.json must be valid")
        })
    }

    /// True if `set_code` has square corners (`lea`, `ced`, `cei`).
    #[must_use]
    pub fn is_square_corner_set(&self, set_code: &str) -> bool {
        contains_ci(&self.square_corner_set_codes, set_code.trim())
    }

    /// True if a layout belongs to `in_game_only` (tokens, emblems, Planechase `planar`, Archenemy `scheme`).
    #[must_use]
    pub fn is_in_game_only_layout(&self, layout: &str) -> bool {
        let l = layout.trim();
        let g = &self.in_game_only;
        contains_ci(&g.token_and_emblem_layouts, l)
            || contains_ci(&g.planechase_layouts, l)
            || contains_ci(&g.archenemy_layouts, l)
    }

    /// Classifies a set into `Collectible`, `InGameOnly`, or `Excluded`.
    #[must_use]
    pub fn classify_set(
        &self,
        code: &str,
        name: &str,
        set_type: Option<&str>,
        digital: bool,
    ) -> CardBucket {
        if self.exclude_digital && digital {
            return CardBucket::Excluded;
        }
        let code_t = code.trim();
        let name_l = name.trim().to_ascii_lowercase();
        let g = &self.in_game_only;

        // 1. Explicitly excluded sets & non-card insert suffixes
        if contains_ci(&self.excluded.set_codes, code_t) {
            return CardBucket::Excluded;
        }
        if self
            .excluded
            .set_name_suffixes
            .iter()
            .any(|s| name_l.ends_with(&s.to_ascii_lowercase()))
        {
            return CardBucket::Excluded;
        }

        // 2. Hosted game-mode supplements & token sets -> InGameOnly
        if contains_ci(&g.planechase_set_codes, code_t)
            || contains_ci(&g.archenemy_set_codes, code_t)
            || contains_ci(&g.pve_challenge_set_codes, code_t)
            || g.token_set_name_prefixes
                .iter()
                .any(|p| name_l.starts_with(&p.to_ascii_lowercase()))
            || g.token_set_name_suffixes
                .iter()
                .any(|s| name_l.ends_with(&s.to_ascii_lowercase()))
        {
            return CardBucket::InGameOnly;
        }

        if let Some(raw_type) = set_type {
            let st = raw_type.trim();
            if contains_ci(&g.token_set_types, st)
                || contains_ci(&g.planechase_set_types, st)
                || contains_ci(&g.archenemy_set_types, st)
            {
                return CardBucket::InGameOnly;
            }
            if st.eq_ignore_ascii_case("memorabilia") {
                if contains_ci(&self.included_collector_memorabilia_set_codes, code_t) {
                    return CardBucket::Collectible;
                }
                return CardBucket::Excluded;
            }
            if contains_ci(&self.excluded.set_types, st) {
                return CardBucket::Excluded;
            }
        }

        CardBucket::Collectible
    }

    /// Classifies an individual printing across the 3 canonical buckets.
    #[must_use]
    pub fn classify_printing(
        &self,
        set_code: &str,
        set_name: &str,
        set_type: Option<&str>,
        digital: bool,
        has_paper: bool,
        layout: &str,
    ) -> CardBucket {
        if (self.exclude_digital && digital) || (self.paper_only && !has_paper) {
            return CardBucket::Excluded;
        }
        if contains_ci(&self.excluded.layouts, layout.trim()) {
            return CardBucket::Excluded;
        }
        let set_bucket = self.classify_set(set_code, set_name, set_type, digital);
        if set_bucket == CardBucket::Excluded {
            return CardBucket::Excluded;
        }
        if self.is_in_game_only_layout(layout) {
            return CardBucket::InGameOnly;
        }
        set_bucket
    }

    /// True if a printing is a non-gameplay paper insert (World Championship player bios,
    /// decklists, or ads; DFC substitute checklists; or token-set paper reminder/celebration
    /// inserts such as `Companion`, `On an Adventure`, `Plot`, `Ticket Bucket-Bot`,
    /// `God Pack Celebration Card`, `A Mysterious Creature`, and `The Ring // The Ring Tempts You`).
    #[must_use]
    pub fn is_excluded_non_gameplay_insert(
        &self,
        set_code: &str,
        name: &str,
        type_line: Option<&str>,
    ) -> bool {
        let Some(tl) = type_line.map(str::trim) else {
            return false;
        };
        let name_l = name.trim().to_ascii_lowercase();
        let set_l = set_code.trim().to_ascii_lowercase();

        // Paper disguise/cloak overlay and double-faced Ring rules-reminder insert in token sets.
        if (name_l == "a mysterious creature" && tl.eq_ignore_ascii_case("Creature"))
            || name_l == "the ring // the ring tempts you"
        {
            return true;
        }

        if !tl.eq_ignore_ascii_case("Card") && !tl.eq_ignore_ascii_case("Card // Card") {
            return false;
        }
        let is_wc_insert = set_l.starts_with("wc")
            && (name_l.contains(" bio") || name_l.contains("decklist") || name_l.ends_with(" ad"));
        let is_checklist = name_l.contains("checklist");
        let is_token_reminder_insert = matches!(
            name_l.as_str(),
            "companion"
                | "on an adventure"
                | "plot"
                | "ticket bucket-bot"
                | "god pack celebration card"
        );
        is_wc_insert || is_checklist || is_token_reminder_insert
    }

    /// Classifies an individual printing across the 3 canonical buckets, also excluding
    /// non-gameplay `Card` inserts (World Championship player bios/decklists/ads and DFC
    /// substitute checklists).
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn classify_printing_full(
        &self,
        set_code: &str,
        set_name: &str,
        set_type: Option<&str>,
        digital: bool,
        has_paper: bool,
        layout: &str,
        name: &str,
        type_line: Option<&str>,
    ) -> CardBucket {
        if self.is_excluded_non_gameplay_insert(set_code, name, type_line) {
            return CardBucket::Excluded;
        }
        self.classify_printing(set_code, set_name, set_type, digital, has_paper, layout)
    }

    /// Classifies an Oracle-level representative record (such as a row from Scryfall's
    /// `oracle-cards` bulk export, where Scryfall emits one representative printing per
    /// `oracle_id`—usually the newest).
    ///
    /// Classic paper-legal cards (Power Nine, ABUR Dual Lands, `Lotus Petal`, `Mox Diamond`,
    /// etc.) often have a digital-only MTGO remaster (`vma`, `tpr`, `me1`..`me4`) or an
    /// excluded promotional/memorabilia set (`ovnt`, `olgc`, `ptg`, etc.) as their single
    /// representative printing. When `has_paper_legality` is true and the record is neither
    /// an Alchemy set nor an excluded layout/non-gameplay insert, the Oracle identity stays
    /// in [`CardBucket::Collectible`] (or [`CardBucket::InGameOnly`] for in-game-only
    /// layouts) rather than being accidentally dropped.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn classify_oracle_representative(
        &self,
        set_code: &str,
        set_name: &str,
        set_type: Option<&str>,
        digital: bool,
        has_paper: bool,
        layout: &str,
        name: &str,
        type_line: Option<&str>,
        has_paper_legality: bool,
    ) -> CardBucket {
        if self.is_excluded_non_gameplay_insert(set_code, name, type_line) {
            return CardBucket::Excluded;
        }
        if contains_ci(&self.excluded.layouts, layout.trim()) {
            return CardBucket::Excluded;
        }
        let is_alchemy_set = set_type.is_some_and(|st| st.trim().eq_ignore_ascii_case("alchemy"));
        if is_alchemy_set {
            return CardBucket::Excluded;
        }
        let direct =
            self.classify_printing(set_code, set_name, set_type, digital, has_paper, layout);
        if direct != CardBucket::Excluded {
            return direct;
        }
        if has_paper_legality {
            return if self.is_in_game_only_layout(layout) {
                CardBucket::InGameOnly
            } else {
                CardBucket::Collectible
            };
        }
        CardBucket::Excluded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversible_reprints_count_once_but_distinct_faces_stay_separate() {
        let original = audit_card_key(Some("a"), "normal", std::iter::empty(), "p1", 1);
        let variant =
            |back| audit_card_key(None, "reversible_card", ["a", back].into_iter(), "p2", 2);
        assert_eq!(original, variant("a"));
        assert_ne!(original, variant("b"));
        assert_ne!(
            original,
            audit_card_key(None, "normal", std::iter::empty(), "p1", 1)
        );
    }

    #[test]
    fn canonical_policy_classifies_all_three_buckets() {
        let p = CataloguePolicy::canonical();
        assert_eq!(p.version, "catalogue-policy-v1");

        // 1. Collectible (site = yes, engine = yes)
        for (code, name, st) in [
            ("lea", "Limited Edition Alpha", Some("core")),
            ("ltr", "The Lord of the Rings", Some("draft_innovation")),
            ("sunf", "Unfinity Sticker Sheets", Some("funny")),
            ("ced", "Collectors' Edition", Some("memorabilia")),
            ("30a", "30th Anniversary Edition", Some("memorabilia")),
            ("wc99", "World Championship Decks 1999", Some("memorabilia")),
            ("ugl", "Unglued", Some("funny")),
            ("unf", "Unfinity", Some("funny")),
            ("mb2", "Mystery Booster 2", Some("masters")),
            ("cmb1", "Mystery Booster Playtest Cards 2019", Some("funny")),
            ("cmb2", "Mystery Booster Playtest Cards 2021", Some("funny")),
        ] {
            let bucket = p.classify_set(code, name, st, false);
            assert_eq!(
                bucket,
                CardBucket::Collectible,
                "expected {code} to be Collectible"
            );
            assert!(bucket.is_collectible());
            assert!(bucket.is_engine_supported());
        }

        // 2. InGameOnly (site = no, engine = yes)
        for (code, name, st) in [
            ("tneo", "Kamigawa: Neon Dynasty Tokens", Some("token")),
            ("ohop", "Planechase Planes", Some("planechase")),
            ("oarc", "Archenemy Schemes", Some("archenemy")),
            ("tbth", "Battle the Horde", Some("memorabilia")),
            ("tdag", "Defeat a God", Some("memorabilia")),
            ("tfth", "Face the Hydra", Some("memorabilia")),
        ] {
            let bucket = p.classify_set(code, name, st, false);
            assert_eq!(
                bucket,
                CardBucket::InGameOnly,
                "expected {code} to be InGameOnly"
            );
            assert!(!bucket.is_collectible());
            assert!(bucket.is_engine_supported());
        }
        assert_eq!(
            p.classify_printing(
                "ltr",
                "LTR",
                Some("draft_innovation"),
                false,
                true,
                "emblem"
            ),
            CardBucket::InGameOnly
        );
        assert_eq!(
            p.classify_printing(
                "who",
                "Doctor Who",
                Some("commander"),
                false,
                true,
                "planar"
            ),
            CardBucket::InGameOnly
        );
        assert_eq!(
            p.classify_printing(
                "dsc",
                "Duskmourn Commander",
                Some("commander"),
                false,
                true,
                "scheme"
            ),
            CardBucket::InGameOnly
        );

        // 3. Excluded (site = no, engine = no)
        for (code, name, st, digital) in [
            ("o90p", "Oversized 90's Promos", Some("memorabilia"), false),
            ("ovnt", "Vintage Championship", Some("memorabilia"), false),
            (
                "oc19",
                "Commander 2019 Oversized",
                Some("memorabilia"),
                false,
            ),
            ("oafr", "AFR Oversized Dungeons", Some("memorabilia"), false),
            ("unk", "Unknown Event", Some("funny"), false),
            ("phtr", "Heroes of the Realm", Some("memorabilia"), false),
            ("pvan", "Vanguard Series", Some("vanguard"), false),
            ("mneo", "Neon Dynasty Minigames", Some("minigame"), false),
            (
                "aneo",
                "Neon Dynasty Art Series",
                Some("memorabilia"),
                false,
            ),
            ("vma", "Vintage Masters", Some("masters"), true),
        ] {
            let bucket = p.classify_set(code, name, st, digital);
            assert_eq!(
                bucket,
                CardBucket::Excluded,
                "expected {code} to be Excluded"
            );
            assert!(!bucket.is_collectible());
            assert!(!bucket.is_engine_supported());
        }

        // MTGO-only "Name Sticker" Goblin is excluded via has_paper = false
        assert_eq!(
            p.classify_printing("unf", "Unfinity", Some("funny"), false, false, "normal"),
            CardBucket::Excluded
        );

        // Excluded sets/types must stay Excluded even when printing layout is planar/token
        assert_eq!(
            p.classify_printing(
                "ounk",
                "Unknown Event",
                Some("funny"),
                false,
                true,
                "planar"
            ),
            CardBucket::Excluded
        );
        assert_eq!(
            p.classify_printing(
                "pssc",
                "Secret Lair Showdown",
                Some("promo"),
                false,
                true,
                "planar"
            ),
            CardBucket::Excluded
        );
        assert_eq!(
            p.classify_printing(
                "mmh2",
                "Modern Horizons 2 Minigames",
                Some("minigame"),
                false,
                true,
                "double_faced_token"
            ),
            CardBucket::Excluded
        );

        // Non-gameplay Card inserts (WC player bios, decklists, ads, DFC checklists) -> Excluded
        assert_eq!(
            p.classify_printing_full(
                "wc04",
                "World Championship Decks 2004",
                Some("memorabilia"),
                false,
                true,
                "token",
                "Gabriel Nassif Bio",
                Some("Card"),
            ),
            CardBucket::Excluded
        );
        assert_eq!(
            p.classify_printing_full(
                "wc98",
                "World Championship Decks 1998",
                Some("memorabilia"),
                false,
                true,
                "token",
                "Ben Rubin Decklist",
                Some("Card"),
            ),
            CardBucket::Excluded
        );
        assert_eq!(
            p.classify_printing_full(
                "txln",
                "Ixalan Tokens",
                Some("token"),
                false,
                true,
                "token",
                "Ixalan Checklist",
                Some("Card"),
            ),
            CardBucket::Excluded
        );
        // Real helper cards stay InGameOnly
        assert_eq!(
            p.classify_printing_full(
                "tcm2",
                "Commander Anthology Volume II Tokens",
                Some("token"),
                false,
                true,
                "token",
                "Experience",
                Some("Card"),
            ),
            CardBucket::InGameOnly
        );

        // Square corners
        assert!(p.is_square_corner_set("lea"));
        assert!(p.is_square_corner_set("ced"));
        assert!(p.is_square_corner_set("cei"));
        assert!(!p.is_square_corner_set("leb"));
    }

    #[test]
    fn oracle_representative_preserves_paper_cards_with_digital_or_excluded_newest_printing() {
        let p = CataloguePolicy::canonical();

        // Power Nine (`Black Lotus` in Vintage Masters `vma`: digital-only MTGO reprint)
        let lotus_paper = CataloguePolicy::has_paper_format_legality([
            ("vintage", "restricted"),
            ("commander", "banned"),
            ("legacy", "banned"),
        ]);
        assert!(lotus_paper);
        assert_eq!(
            p.classify_oracle_representative(
                "vma",
                "Vintage Masters",
                Some("masters"),
                true,
                false,
                "normal",
                "Black Lotus",
                Some("Artifact"),
                lotus_paper,
            ),
            CardBucket::Collectible
        );

        // ABUR Dual Land (`Volcanic Island` in `vma`)
        let dual_paper = CataloguePolicy::has_paper_format_legality([
            ("legacy", "legal"),
            ("vintage", "legal"),
            ("commander", "legal"),
        ]);
        assert_eq!(
            p.classify_oracle_representative(
                "vma",
                "Vintage Masters",
                Some("masters"),
                true,
                false,
                "normal",
                "Volcanic Island",
                Some("Land — Island Mountain"),
                dual_paper,
            ),
            CardBucket::Collectible
        );

        // Paper-legal card whose newest Scryfall representative printing is an excluded
        // memorabilia/trophy set (`ovnt`)
        assert_eq!(
            p.classify_oracle_representative(
                "ovnt",
                "Vintage Championship",
                Some("memorabilia"),
                false,
                true,
                "normal",
                "Ancestral Recall",
                Some("Instant"),
                lotus_paper,
            ),
            CardBucket::Collectible
        );

        // Banned-everywhere paper card (`Shahrazad` in digital/excluded set) stays Collectible
        let banned_paper = CataloguePolicy::has_paper_format_legality([
            ("vintage", "banned"),
            ("legacy", "banned"),
            ("commander", "banned"),
        ]);
        assert!(banned_paper);
        assert_eq!(
            p.classify_oracle_representative(
                "vma",
                "Vintage Masters",
                Some("masters"),
                true,
                false,
                "normal",
                "Shahrazad",
                Some("Sorcery"),
                banned_paper,
            ),
            CardBucket::Collectible
        );

        // True Alchemy set stays Excluded (Zero-Alchemy invariant)
        let arena_only = CataloguePolicy::has_paper_format_legality([
            ("alchemy", "legal"),
            ("historic", "legal"),
            ("timeless", "legal"),
            ("brawl", "legal"),
            ("gladiator", "legal"),
            ("vintage", "not_legal"),
        ]);
        assert!(!arena_only);
        assert_eq!(
            p.classify_oracle_representative(
                "ymkm",
                "Alchemy: Murders at Karlov Manor",
                Some("alchemy"),
                true,
                false,
                "normal",
                "A-Example",
                Some("Creature — Detective"),
                arena_only,
            ),
            CardBucket::Excluded
        );
        // Even if someone mistakenly passed has_paper_legality=true for an alchemy set_type
        assert_eq!(
            p.classify_oracle_representative(
                "ymkm",
                "Alchemy: Murders at Karlov Manor",
                Some("alchemy"),
                true,
                false,
                "normal",
                "A-Example",
                Some("Creature — Detective"),
                true,
            ),
            CardBucket::Excluded
        );

        // True digital-only non-Alchemy card (e.g. `j21` Jumpstart: Historic Horizons) stays Excluded
        assert_eq!(
            p.classify_oracle_representative(
                "j21",
                "Jumpstart: Historic Horizons",
                Some("draft_innovation"),
                true,
                false,
                "normal",
                "Davriel, Soul Broker",
                Some("Legendary Planeswalker — Davriel"),
                arena_only,
            ),
            CardBucket::Excluded
        );

        // Art series & Vanguard stay Excluded even if legalities were present
        assert_eq!(
            p.classify_oracle_representative(
                "amh2",
                "Modern Horizons 2 Art Series",
                Some("memorabilia"),
                false,
                true,
                "art_series",
                "Ragavan // Ragavan",
                Some("Card // Card"),
                true,
            ),
            CardBucket::Excluded
        );
    }
}
