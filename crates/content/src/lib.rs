//! Dated Oracle-catalogue inventory, not card compilation or engine qualification.
//! Additional provider fields are deliberately ignored; required identity/name/layout,
//! the six core base formats, the nine extended Scryfall-native paper formats,
//! the isolated `future` preview format, and `game_changer` are validated/normalized
//! rather than inferred legal.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::BufRead,
};

pub mod creature_types;
pub mod refresh;
pub mod snapshot;
pub use spellwake_contracts::catalogue_policy::{CardBucket, CataloguePolicy};

/// Six ordinary base formats governing regular deck legality and required-card inventory.
pub const FORMATS: [&str; 6] = [
    "commander",
    "standard",
    "pioneer",
    "modern",
    "legacy",
    "vintage",
];

/// Nine additional Scryfall-native paper formats supported directly from Scryfall legalities.
pub const EXTENDED_PAPER_FORMATS: [&str; 9] = [
    "pauper",
    "penny",
    "premodern",
    "predh",
    "paupercommander",
    "duel",
    "oldschool",
    "oathbreaker",
    "tlr",
];

/// Curated computed paper formats derived from all-printings set membership or points manifests.
pub const COMPUTED_PAPER_FORMATS: [&str; 3] =
    ["pre-fire-modern", "canadian-highlander", "crucible"];

/// Digital-only formats explicitly excluded by Spellwake's Zero-Alchemy policy.
pub const EXCLUDED_DIGITAL_FORMATS: [&str; 6] = [
    "alchemy",
    "historic",
    "timeless",
    "brawl",
    "standardbrawl",
    "competitivebrawl",
];

/// Scryfall preview formats isolated from ordinary base-format legality.
///
/// Scryfall publishes `future` for Future Standard only; Spellwake never synthesizes
/// custom `futuremodern` or `futurelegacy` overlays.
pub const PREVIEW_FORMATS: [&str; 1] = ["future"];

/// Separation between ordinary constructed/commander formats and isolated preview formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormatClass {
    Ordinary,
    Preview,
}

/// Classify a format key into ordinary paper format vs isolated preview scope.
///
/// Unmapped, invented (such as `futuremodern`), or excluded digital formats (such as
/// `alchemy`, `historic`, `timeless`, `brawl`) return `None` and are never silently
/// treated as legal.
#[must_use]
pub fn classify_format(key: &str) -> Option<FormatClass> {
    if FORMATS.contains(&key)
        || EXTENDED_PAPER_FORMATS.contains(&key)
        || COMPUTED_PAPER_FORMATS.contains(&key)
    {
        Some(FormatClass::Ordinary)
    } else if PREVIEW_FORMATS.contains(&key) {
        Some(FormatClass::Preview)
    } else {
        None
    }
}

/// Returns `true` if `key` is an ordinary paper format (core, extended Scryfall-native, or computed).
#[must_use]
pub fn is_ordinary_format(key: &str) -> bool {
    classify_format(key) == Some(FormatClass::Ordinary)
}

/// Returns `true` if `key` is one of the eight Scryfall-native extended paper formats.
#[must_use]
pub fn is_extended_paper_format(key: &str) -> bool {
    EXTENDED_PAPER_FORMATS.contains(&key)
}

/// Returns `true` if `key` is one of the curated computed paper formats.
#[must_use]
pub fn is_computed_paper_format(key: &str) -> bool {
    COMPUTED_PAPER_FORMATS.contains(&key)
}

/// Returns `true` if `key` is an Arena digital-only format excluded by Zero-Alchemy policy.
#[must_use]
pub fn is_excluded_digital_format(key: &str) -> bool {
    EXCLUDED_DIGITAL_FORMATS.contains(&key)
}

/// Returns `true` if `key` is an isolated Scryfall preview format (currently `future`).
#[must_use]
pub fn is_preview_format(key: &str) -> bool {
    classify_format(key) == Some(FormatClass::Preview)
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct BulkMetadata {
    pub object: String,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub updated_at: String,
    pub jsonl_download_uri: String,
    pub compressed_size: u64,
}
#[derive(Debug, Deserialize)]
struct RawFace {
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    color_indicator: Option<Vec<String>>,
    name: String,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    power: Option<String>,
    #[serde(default)]
    toughness: Option<String>,
    #[serde(default)]
    loyalty: Option<String>,
    #[serde(default)]
    defense: Option<String>,
}
#[derive(Debug, Deserialize)]
struct RelatedPart {
    component: String,
    name: String,
}

#[derive(Debug, Deserialize)]
struct RawCard {
    #[serde(default)]
    all_parts: Vec<RelatedPart>,

    #[serde(default)]
    color_identity: Option<Vec<String>>,
    #[serde(default)]
    color_indicator: Option<Vec<String>>,
    object: String,
    id: String,
    #[serde(default)]
    oracle_id: Option<String>,
    name: String,
    layout: String,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_text: Option<String>,
    #[serde(default)]
    mana_cost: Option<String>,
    #[serde(default)]
    power: Option<String>,
    #[serde(default)]
    toughness: Option<String>,
    #[serde(default)]
    loyalty: Option<String>,
    #[serde(default)]
    defense: Option<String>,
    #[serde(default)]
    card_faces: Option<Vec<RawFace>>,
    #[serde(default)]
    game_changer: Option<bool>,
    #[serde(default)]
    set: Option<String>,
    #[serde(default)]
    set_name: Option<String>,
    #[serde(default)]
    set_type: Option<String>,
    #[serde(default)]
    digital: Option<bool>,
    #[serde(default)]
    games: Option<Vec<String>>,
    legalities: BTreeMap<String, String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "value", rename_all = "kebab-case")]
pub enum Legality {
    Legal,
    Restricted,
    Banned,
    NotLegal,
    Unknown(String),
    Missing,
}
impl Legality {
    fn read(value: Option<&String>) -> Self {
        match value.map(String::as_str) {
            Some("legal") => Self::Legal,
            Some("restricted") => Self::Restricted,
            Some("banned") => Self::Banned,
            Some("not_legal") => Self::NotLegal,
            Some(value) => Self::Unknown(value.into()),
            None => Self::Missing,
        }
    }

    /// Returns `true` when the card is `legal` or `restricted` in a format.
    #[must_use]
    pub fn is_eligible(&self) -> bool {
        matches!(self, Self::Legal | Self::Restricted)
    }
}

/// Isolated preview-format legality summary. Preview eligibility (`future` / Future Standard)
/// never alters ordinary base-format legality, `eligibleFormats`, or `requiredByBaseFormats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFormatInventory {
    pub formats: Vec<String>,
    pub isolated_from_ordinary_legality: bool,
    pub eligible_by_format: BTreeMap<String, usize>,
    pub preview_only_records: usize,
    pub preview_not_in_standard: usize,
    pub ordinary_overlap_records: usize,
    pub unknown_preview_legality_records: usize,
}
/// Printed mana value of one face outside the stack.
#[must_use]
pub fn mana_cost_value(cost: &str) -> u32 {
    let mut total: u32 = 0;
    let mut rest = cost;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let sym = &after_open[..close];
        rest = &after_open[close + 1..];
        if let Ok(num) = sym.parse::<u32>() {
            total = total.saturating_add(num);
        } else if matches!(sym, "X" | "Y" | "Z") {
            // Variable symbols contribute 0 to mana value outside the stack (CR 202.3e).
        } else if let Some((lhs, rhs)) = sym.split_once('/') {
            // Twobrid ({2/W}) contributes 2; regular hybrid ({W/U}) or Phyrexian ({W/P}) contributes 1.
            let lhs_val = lhs.parse::<u32>().unwrap_or(1);
            let rhs_val = rhs.parse::<u32>().unwrap_or(1);
            total = total.saturating_add(lhs_val.max(rhs_val));
        } else if !sym.is_empty() {
            total = total.saturating_add(1);
        }
    }
    total
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogFace {
    pub name: String,
    pub type_line: Option<String>,
    pub oracle_text: Option<String>,
    pub mana_cost: Option<String>,
    pub power: Option<String>,
    pub toughness: Option<String>,
    /// Printed color indicator from Scryfall (`["W", "U", ...]`), omitted from the historical
    /// published inventory projection just like `source_back_indicators`.
    #[serde(skip)]
    pub color_indicator: Option<Vec<String>>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryCard {
    pub scryfall_id: String,
    pub oracle_id: Option<String>,
    pub name: String,
    pub layout: String,
    pub faces: Vec<CatalogFace>,
    pub legalities: BTreeMap<String, Legality>,
    pub eligible_formats: Vec<String>,
    pub required_by_base_formats: bool,
    pub program_evidence: &'static str,
}
impl InventoryCard {
    /// Templates have their own Oracle identities and may share a name
    /// with a physical card without representing that card.
    #[must_use]
    pub fn is_token_or_emblem(&self) -> bool {
        CataloguePolicy::canonical()
            .in_game_only
            .token_and_emblem_layouts
            .iter()
            .any(|layout| layout.eq_ignore_ascii_case(self.layout.trim()))
    }
}

/// Summary of canonical 3-bucket [`CataloguePolicy`] classifications across an [`Inventory`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyBucketSummary {
    pub collectible: usize,
    pub in_game_only: usize,
    pub excluded: usize,
    pub engine_supported: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    // Additional source facts for format admission. Keep the published inventory contract stable.
    #[serde(skip)]
    source_back_indicators: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    source_meld_sets: BTreeMap<String, MeldSet>,
    #[serde(skip)]
    source_color_identities: BTreeMap<String, Vec<String>>,
    // Source-only face data is immutable to inventory consumers and omitted from
    // the historical materialized projection, like source_back_indicators.
    #[serde(skip)]
    source_loyalties: BTreeMap<String, Vec<Option<String>>>,
    #[serde(skip)]
    source_defenses: BTreeMap<String, Vec<Option<String>>>,
    // Isolated preview-format legalities (Scryfall `future` / Future Standard) kept
    // strictly separate from ordinary `InventoryCard::legalities` and `eligibleFormats`.
    #[serde(skip)]
    source_preview_legalities: Vec<BTreeMap<String, Legality>>,
    #[serde(skip)]
    source_preview_by_oracle: BTreeMap<String, BTreeMap<String, Legality>>,
    // Extended Scryfall-native paper format legalities and official Commander Game Changer flag
    // kept in sidecars so historical 6-format InventoryCard projections remain stable.
    #[serde(skip)]
    source_extended_legalities: Vec<BTreeMap<String, Legality>>,
    #[serde(skip)]
    source_extended_by_oracle: BTreeMap<String, BTreeMap<String, Legality>>,
    #[serde(skip)]
    source_game_changers: BTreeSet<String>,
    // Canonical 3-bucket catalogue policy classification aligned 1:1 with `self.cards`.
    #[serde(skip)]
    source_buckets: Vec<CardBucket>,
    #[serde(skip)]
    source_bucket_by_oracle: BTreeMap<String, CardBucket>,
    pub source: BulkMetadata,
    pub compressed_sha256: String,
    pub source_records: usize,
    pub unique_oracle_ids: usize,
    pub missing_oracle_ids: usize,
    pub duplicate_oracle_ids: Vec<String>,
    pub unknown_legality_records: usize,
    pub missing_required_oracle_ids: usize,
    pub base_format_inventory_resolved: bool,
    pub eligible_by_format: BTreeMap<String, usize>,
    pub required_records: usize,
    pub required_faces: usize,
    pub required_without_program_evidence: usize,
    pub qualified_by_this_report: usize,
    pub executable_registry: &'static str,
    pub scope: &'static str,
    pub cards: Vec<InventoryCard>,
}
/// Dated source identities for the two printed components and their combined back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeldSet {
    pub parts: [String; 2],
    pub result: String,
}

impl Inventory {
    /// Construct a minimal single-card inventory for compiling one custom card without
    /// altering or impersonating any dated official Scryfall bulk snapshot.
    #[must_use]
    pub fn single_custom(
        mut card: InventoryCard,
        loyalties: Vec<Option<String>>,
        defenses: Vec<Option<String>>,
        back_color_indicator: Option<Vec<String>>,
        color_identity: Vec<String>,
    ) -> Self {
        let mut source_back_indicators = BTreeMap::new();
        let mut source_color_identities = BTreeMap::new();
        let mut source_loyalties = BTreeMap::new();
        let mut source_defenses = BTreeMap::new();

        let effective_back_indicator = back_color_indicator.or_else(|| {
            card.faces
                .get(1)
                .and_then(|f| f.color_indicator.clone())
                .filter(|v| !v.is_empty())
        });
        if let Some(indicator) = effective_back_indicator.as_ref()
            && let Some(back_face) = card.faces.get_mut(1)
            && back_face.color_indicator.is_none()
        {
            back_face.color_indicator = Some(indicator.clone());
        }

        if let Some(oracle_id) = card.oracle_id.as_ref() {
            if let Some(indicator) = effective_back_indicator {
                source_back_indicators.insert(oracle_id.clone(), indicator);
            }
            source_color_identities.insert(oracle_id.clone(), color_identity);
            source_loyalties.insert(oracle_id.clone(), loyalties);
            if defenses.iter().any(Option::is_some) {
                source_defenses.insert(oracle_id.clone(), defenses);
            }
        }

        Self {
            source_back_indicators,
            source_meld_sets: BTreeMap::new(),
            source_color_identities,
            source_loyalties,
            source_defenses,
            source_preview_legalities: vec![BTreeMap::new()],
            source_preview_by_oracle: BTreeMap::new(),
            source_extended_legalities: vec![BTreeMap::new()],
            source_extended_by_oracle: BTreeMap::new(),
            source_game_changers: BTreeSet::new(),
            source_buckets: vec![CardBucket::Collectible],
            source_bucket_by_oracle: card
                .oracle_id
                .as_ref()
                .map(|id| BTreeMap::from([(id.clone(), CardBucket::Collectible)]))
                .unwrap_or_default(),
            source: BulkMetadata {
                object: "custom_card".to_owned(),
                id: "custom-card-single".to_owned(),
                kind: "custom_card".to_owned(),
                updated_at: "1970-01-01T00:00:00Z".to_owned(),
                jsonl_download_uri: String::new(),
                compressed_size: 0,
            },
            compressed_sha256: String::new(),
            source_records: 1,
            unique_oracle_ids: usize::from(card.oracle_id.is_some()),
            missing_oracle_ids: usize::from(card.oracle_id.is_none()),
            duplicate_oracle_ids: Vec::new(),
            unknown_legality_records: 0,
            missing_required_oracle_ids: 0,
            base_format_inventory_resolved: false,
            eligible_by_format: BTreeMap::new(),
            required_records: 0,
            required_faces: 0,
            required_without_program_evidence: 0,
            qualified_by_this_report: 0,
            executable_registry: "custom-card-single",
            scope: "open-play-custom-card",
            cards: vec![card],
        }
    }

    /// The two meld components and the result named by this row’s related-card data.
    pub fn meld_set(&self, oracle: &str) -> Option<&MeldSet> {
        self.source_meld_sets.get(oracle)
    }
    /// Printed color indicator from the second face of the pinned transforming card.
    pub fn back_color_indicator(&self, oracle: &str) -> Option<&[String]> {
        self.source_back_indicators.get(oracle).map(Vec::as_slice)
    }
    /// Printed loyalty of the exact source face; absent and nonnumeric values stay distinct.
    pub fn source_loyalty(&self, oracle_id: &str, face_index: usize) -> Option<&str> {
        self.source_loyalties
            .get(oracle_id)?
            .get(face_index)?
            .as_deref()
    }
    /// Printed defense on the specified face in the exact catalogue input.
    pub fn source_defense(&self, oracle_id: &str, face_index: usize) -> Option<&str> {
        self.source_defenses
            .get(oracle_id)?
            .get(face_index)?
            .as_deref()
    }
    /// Hash the immutable source loyalty sidecar in sorted Oracle-ID order.
    ///
    /// # Errors
    /// Returns the JSON encoding error if the canonical sidecar cannot be encoded.
    pub fn source_loyalty_sha256(&self) -> Result<String, serde_json::Error> {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        serde_json::to_writer(&mut digest, &self.source_loyalties)?;
        Ok(format!("{:x}", digest.finalize()))
    }
    /// Provider-declared full color identity, including back faces and indicators.
    /// A missing source field is distinct from a colorless card.
    pub fn source_color_identity(&self, oracle_id: &str) -> Option<&[String]> {
        self.source_color_identities
            .get(oracle_id)
            .map(Vec::as_slice)
    }
    /// Isolated preview-format legality map aligned 1:1 with `self.cards[index]`.
    #[must_use]
    pub fn preview_legalities_at(&self, index: usize) -> Option<&BTreeMap<String, Legality>> {
        self.source_preview_legalities.get(index)
    }
    /// Extended Scryfall-native paper format legalities aligned 1:1 with `self.cards[index]`.
    #[must_use]
    pub fn extended_legalities_at(&self, index: usize) -> Option<&BTreeMap<String, Legality>> {
        self.source_extended_legalities.get(index)
    }
    /// Extended Scryfall-native paper format legality for an Oracle ID and extended format key.
    ///
    /// Returns [`Legality::Missing`] for unknown/unmapped format keys or absent Oracle IDs.
    #[must_use]
    pub fn extended_legality(&self, oracle_id: &str, format: &str) -> Legality {
        if !is_extended_paper_format(format) {
            return Legality::Missing;
        }
        self.source_extended_by_oracle
            .get(oracle_id)
            .and_then(|map| map.get(format))
            .cloned()
            .unwrap_or(Legality::Missing)
    }
    /// Returns `true` if Scryfall marks `oracle_id` as an official Commander Game Changer.
    #[must_use]
    pub fn is_game_changer(&self, oracle_id: &str) -> bool {
        self.source_game_changers.contains(oracle_id)
    }
    /// All Oracle IDs flagged with `game_changer: true` in this Scryfall snapshot.
    #[must_use]
    pub fn game_changer_oracle_ids(&self) -> &BTreeSet<String> {
        &self.source_game_changers
    }
    /// Isolated preview-format legality for an Oracle ID and preview format key (e.g. `"future"`).
    ///
    /// Returns [`Legality::Missing`] for unknown/unmapped format keys or absent Oracle IDs;
    /// never infers legality from ordinary formats or custom overlays.
    #[must_use]
    pub fn preview_legality(&self, oracle_id: &str, format: &str) -> Legality {
        if !is_preview_format(format) {
            return Legality::Missing;
        }
        self.source_preview_by_oracle
            .get(oracle_id)
            .and_then(|map| map.get(format))
            .cloned()
            .unwrap_or(Legality::Missing)
    }
    /// Returns `true` if `self.cards[index]` is legal or restricted in at least one isolated
    /// preview format (`PREVIEW_FORMATS`), independent of ordinary base-format legality.
    #[must_use]
    pub fn is_preview_eligible_at(&self, index: usize) -> bool {
        self.source_preview_legalities
            .get(index)
            .is_some_and(|map| map.values().any(Legality::is_eligible))
    }
    /// Canonical [`CardBucket`] classification for `self.cards[index]` under [`CataloguePolicy::canonical()`].
    #[must_use]
    pub fn bucket_at(&self, index: usize) -> Option<CardBucket> {
        self.source_buckets.get(index).copied()
    }
    /// Canonical [`CardBucket`] classification for `oracle_id` under [`CataloguePolicy::canonical()`].
    #[must_use]
    pub fn bucket_for_oracle(&self, oracle_id: &str) -> Option<CardBucket> {
        self.source_bucket_by_oracle.get(oracle_id).copied()
    }
    /// Returns `true` if `self.cards[index]` must be supported by the Oracle Parser and Rules Engine
    /// (`Collectible` or `InGameOnly`) under [`CataloguePolicy::canonical()`].
    #[must_use]
    pub fn is_engine_supported_at(&self, index: usize) -> bool {
        self.bucket_at(index)
            .is_some_and(CardBucket::is_engine_supported)
    }
    /// Summarize canonical 3-bucket counts across all records in this inventory.
    #[must_use]
    pub fn policy_bucket_summary(&self) -> PolicyBucketSummary {
        let mut summary = PolicyBucketSummary::default();
        for &bucket in &self.source_buckets {
            match bucket {
                CardBucket::Collectible => {
                    summary.collectible += 1;
                    summary.engine_supported += 1;
                }
                CardBucket::InGameOnly => {
                    summary.in_game_only += 1;
                    summary.engine_supported += 1;
                }
                CardBucket::Excluded => {
                    summary.excluded += 1;
                }
            }
        }
        summary
    }
    /// Summarize isolated preview-format eligibility without mutating or mixing into ordinary
    /// base-format legality counts.
    #[must_use]
    pub fn preview_inventory(&self) -> PreviewFormatInventory {
        let mut eligible_by_format: BTreeMap<String, usize> = PREVIEW_FORMATS
            .into_iter()
            .map(|format| (format.to_owned(), 0))
            .collect();
        let mut preview_only_records = 0usize;
        let mut preview_not_in_standard = 0usize;
        let mut ordinary_overlap_records = 0usize;
        let mut unknown_preview_legality_records = 0usize;
        for (card, preview) in self.cards.iter().zip(self.source_preview_legalities.iter()) {
            if preview
                .values()
                .any(|status| matches!(status, Legality::Missing | Legality::Unknown(_)))
            {
                unknown_preview_legality_records += 1;
            }
            let mut preview_eligible = false;
            for (format, status) in preview {
                if status.is_eligible() {
                    preview_eligible = true;
                    if let Some(count) = eligible_by_format.get_mut(format) {
                        *count += 1;
                    }
                }
            }
            if preview_eligible {
                if card.required_by_base_formats {
                    ordinary_overlap_records += 1;
                } else {
                    preview_only_records += 1;
                }
                let standard_eligible = card
                    .legalities
                    .get("standard")
                    .is_some_and(Legality::is_eligible);
                if preview.get("future").is_some_and(Legality::is_eligible) && !standard_eligible {
                    preview_not_in_standard += 1;
                }
            }
        }
        PreviewFormatInventory {
            formats: PREVIEW_FORMATS.into_iter().map(str::to_owned).collect(),
            isolated_from_ordinary_legality: true,
            eligible_by_format,
            preview_only_records,
            preview_not_in_standard,
            ordinary_overlap_records,
            unknown_preview_legality_records,
        }
    }
}
#[derive(Debug)]
pub enum CatalogError {
    Invalid(String),
    Io(std::io::Error),
}
impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::Io(error) => std::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for CatalogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Invalid(_) => None,
        }
    }
}

pub fn inventory(
    reader: impl BufRead,
    source: BulkMetadata,
    compressed_sha256: String,
) -> Result<Inventory, CatalogError> {
    if source.object != "bulk_data"
        || source.kind != "oracle_cards"
        || source.id.is_empty()
        || source.updated_at.is_empty()
        || !source
            .jsonl_download_uri
            .starts_with("https://data.scryfall.io/oracle-cards/")
        || source.compressed_size == 0
    {
        return Err(CatalogError::Invalid(
            "invalid Oracle snapshot metadata".into(),
        ));
    }
    if compressed_sha256.len() != 64
        || !compressed_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(CatalogError::Invalid("invalid snapshot SHA-256".into()));
    }
    let mut cards = Vec::new();
    let mut source_back_indicators = BTreeMap::new();
    let mut source_meld_sets = BTreeMap::new();
    let mut source_color_identities = BTreeMap::new();
    let mut source_defenses = BTreeMap::new();
    let mut source_loyalties = BTreeMap::new();
    let mut source_preview_legalities = Vec::new();
    let mut source_preview_by_oracle = BTreeMap::new();
    let mut source_extended_legalities = Vec::new();
    let mut source_extended_by_oracle = BTreeMap::new();
    let mut source_game_changers = BTreeSet::new();
    let mut source_buckets = Vec::new();
    let mut source_bucket_by_oracle = BTreeMap::new();
    let policy = CataloguePolicy::canonical();
    let mut record_ids = BTreeSet::new();
    let mut oracle_ids = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    let mut missing = 0;
    let mut unknown = 0;
    let mut eligible_by_format: BTreeMap<_, _> = FORMATS
        .into_iter()
        .map(|format| (format.to_owned(), 0))
        .collect();
    let mut required_records = 0;
    let mut missing_required_oracle_ids = 0;
    let mut required_faces = 0;
    for (index, line) in reader.lines().enumerate() {
        let line = line.map_err(CatalogError::Io)?;
        let raw: RawCard = serde_json::from_str(&line).map_err(|error| {
            CatalogError::Invalid(format!("line {}: invalid card: {error}", index + 1))
        })?;
        if raw.object != "card"
            || raw.id.trim().is_empty()
            || raw.name.trim().is_empty()
            || raw.layout.trim().is_empty()
        {
            return Err(CatalogError::Invalid(format!(
                "line {}: missing card identity/name/layout",
                index + 1
            )));
        }
        if !record_ids.insert(raw.id.clone()) {
            return Err(CatalogError::Invalid(format!(
                "line {}: duplicate Scryfall identity",
                index + 1
            )));
        }
        if let Some(id) = &raw.oracle_id {
            if id.trim().is_empty() {
                return Err(CatalogError::Invalid(format!(
                    "line {}: empty Oracle identity",
                    index + 1
                )));
            }
            if !oracle_ids.insert(id.clone()) {
                duplicates.insert(id.clone());
            }
        } else {
            missing += 1;
        }
        let legalities: BTreeMap<_, _> = FORMATS
            .into_iter()
            .map(|format| {
                (
                    format.to_owned(),
                    Legality::read(raw.legalities.get(format)),
                )
            })
            .collect();
        let preview_legalities: BTreeMap<_, _> = PREVIEW_FORMATS
            .into_iter()
            .map(|format| {
                (
                    format.to_owned(),
                    Legality::read(raw.legalities.get(format)),
                )
            })
            .collect();
        let extended_legalities: BTreeMap<_, _> = EXTENDED_PAPER_FORMATS
            .into_iter()
            .map(|format| {
                (
                    format.to_owned(),
                    Legality::read(raw.legalities.get(format)),
                )
            })
            .collect();
        if legalities
            .values()
            .any(|status| matches!(status, Legality::Missing | Legality::Unknown(_)))
        {
            unknown += 1;
        }
        let eligible_formats: Vec<_> = legalities
            .iter()
            .filter(|(_, status)| status.is_eligible())
            .map(|(format, _)| format.clone())
            .collect();
        for format in &eligible_formats {
            *eligible_by_format
                .get_mut(format)
                .expect("known format key") += 1;
        }
        if raw.layout == "meld"
            && let Some(id) = raw.oracle_id.as_ref()
        {
            let mut parts: Vec<_> = raw
                .all_parts
                .iter()
                .filter(|p| p.component == "meld_part")
                .map(|p| p.name.clone())
                .collect();
            parts.sort();
            parts.dedup();
            let results: Vec<_> = raw
                .all_parts
                .iter()
                .filter(|p| p.component == "meld_result")
                .map(|p| p.name.as_str())
                .collect();
            if let ([first, second], [result]) = (parts.as_slice(), results.as_slice())
                && (raw.name == *first || raw.name == *second || raw.name == *result)
            {
                source_meld_sets.insert(
                    id.clone(),
                    MeldSet {
                        parts: [first.clone(), second.clone()],
                        result: (*result).to_owned(),
                    },
                );
            }
        }
        let effective_oracle_id = raw.oracle_id.clone().or_else(|| {
            raw.card_faces
                .as_ref()
                .and_then(|fs| fs.first())
                .and_then(|f| f.oracle_id.clone())
        });
        if matches!(
            raw.layout.as_str(),
            "transform" | "modal_dfc" | "double_faced_token"
        ) && let Some(oracle) = &effective_oracle_id
            && let Some(faces) = &raw.card_faces
            && let [_, back] = faces.as_slice()
            && let Some(indicator) = &back.color_indicator
            && !indicator.is_empty()
        {
            source_back_indicators.insert(oracle.clone(), indicator.clone());
        }
        if let Some(oracle) = &effective_oracle_id {
            let defenses: Vec<_> = match &raw.card_faces {
                Some(faces) if !faces.is_empty() => {
                    faces.iter().map(|face| face.defense.clone()).collect()
                }
                _ => vec![raw.defense.clone()],
            };
            if defenses.iter().any(Option::is_some) {
                source_defenses.insert(oracle.clone(), defenses);
            }
            let loyalties = match &raw.card_faces {
                Some(faces) if !faces.is_empty() => {
                    faces.iter().map(|face| face.loyalty.clone()).collect()
                }
                _ => vec![raw.loyalty.clone()],
            };
            source_loyalties.insert(oracle.clone(), loyalties);
        }
        let faces = match raw.card_faces {
            Some(faces) if !faces.is_empty() => faces
                .into_iter()
                .map(|face| CatalogFace {
                    name: face.name,
                    type_line: face.type_line,
                    oracle_text: face.oracle_text,
                    mana_cost: face.mana_cost,
                    power: face.power,
                    toughness: face.toughness,
                    color_indicator: face.color_indicator.filter(|v| !v.is_empty()),
                })
                .collect(),
            _ => vec![CatalogFace {
                name: raw.name.clone(),
                type_line: raw.type_line,
                oracle_text: raw.oracle_text,
                mana_cost: raw.mana_cost,
                power: raw.power,
                toughness: raw.toughness,
                color_indicator: raw.color_indicator.filter(|v| !v.is_empty()),
            }],
        };
        if faces.iter().any(|face| face.name.trim().is_empty()) {
            return Err(CatalogError::Invalid(format!(
                "line {}: empty face name",
                index + 1
            )));
        }
        let required_by_base_formats = !eligible_formats.is_empty();
        if required_by_base_formats {
            if raw.oracle_id.is_none() {
                missing_required_oracle_ids += 1;
            }
            required_records += 1;
            required_faces += faces.len();
        }
        if let (Some(id), Some(colors)) = (&raw.oracle_id, raw.color_identity) {
            source_color_identities.insert(id.clone(), colors);
        }
        let has_paper = raw
            .games
            .as_ref()
            .is_none_or(|games| games.iter().any(|g| g.eq_ignore_ascii_case("paper")));
        let has_paper_legality = legalities
            .values()
            .chain(extended_legalities.values())
            .any(|l| matches!(l, Legality::Legal | Legality::Restricted | Legality::Banned));
        let bucket = policy.classify_oracle_representative(
            raw.set.as_deref().unwrap_or(""),
            raw.set_name.as_deref().unwrap_or(""),
            raw.set_type.as_deref(),
            raw.digital.unwrap_or(false),
            has_paper,
            &raw.layout,
            &raw.name,
            faces.first().and_then(|f| f.type_line.as_deref()),
            has_paper_legality,
        );
        if let Some(id) = &effective_oracle_id {
            source_preview_by_oracle.insert(id.clone(), preview_legalities.clone());
            source_extended_by_oracle.insert(id.clone(), extended_legalities.clone());
            source_bucket_by_oracle.insert(id.clone(), bucket);
            if raw.game_changer.unwrap_or(false) {
                source_game_changers.insert(id.clone());
            }
        }
        source_preview_legalities.push(preview_legalities);
        source_extended_legalities.push(extended_legalities);
        source_buckets.push(bucket);
        cards.push(InventoryCard {
            scryfall_id: raw.id,
            oracle_id: effective_oracle_id,
            name: raw.name,
            layout: raw.layout,
            faces,
            legalities,
            eligible_formats,
            required_by_base_formats,
            program_evidence: "missing",
        });
    }
    if cards.is_empty() {
        return Err(CatalogError::Invalid("empty Oracle snapshot".into()));
    }
    Ok(Inventory {
        source_back_indicators,
        source_meld_sets,
        source_color_identities,
        source_loyalties,
        source_defenses,
        source_preview_legalities,
        source_preview_by_oracle,
        source_extended_legalities,
        source_extended_by_oracle,
        source_game_changers,
        source_buckets,
        source_bucket_by_oracle,
        source,
        compressed_sha256,
        source_records: cards.len(),
        unique_oracle_ids: oracle_ids.len(),
        missing_oracle_ids: missing,
        duplicate_oracle_ids: duplicates.iter().cloned().collect(),
        unknown_legality_records: unknown,
        missing_required_oracle_ids,
        base_format_inventory_resolved: unknown == 0
            && duplicates.is_empty()
            && missing_required_oracle_ids == 0,
        eligible_by_format,
        required_records,
        required_faces,
        required_without_program_evidence: required_records,
        qualified_by_this_report: 0,
        executable_registry: "not-connected",
        scope: "Dated catalogue inventory only; Planechase pool and Treachery role qualification are separate. No executable or behavior evidence is consumed.",
        cards,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn catalog_error_preserves_io_source_and_kind() {
        use std::error::Error;
        let error = CatalogError::Io(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "fixture read denied",
        ));
        let source = error
            .source()
            .unwrap()
            .downcast_ref::<std::io::Error>()
            .unwrap();
        assert_eq!(source.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(source.to_string(), "fixture read denied");
        assert!(
            CatalogError::Invalid("invalid fixture".into())
                .source()
                .is_none()
        );
    }

    fn metadata() -> BulkMetadata {
        BulkMetadata {
            object: "bulk_data".into(),
            id: "fixture".into(),
            kind: "oracle_cards".into(),
            updated_at: "fixture-date".into(),
            jsonl_download_uri: "https://data.scryfall.io/oracle-cards/fixture.jsonl.gz".into(),
            compressed_size: 1,
        }
    }
    fn raw(id: &str) -> serde_json::Value {
        serde_json::json!({"object":"card","id":id,"oracle_id":id,"name":"Fixture","layout":"normal","type_line":"Land","oracle_text":"","legalities":{"commander":"legal","standard":"banned","pioneer":"not_legal","modern":"not_legal","legacy":"legal","vintage":"restricted"}})
    }
    fn run(input: String) -> Result<Inventory, CatalogError> {
        inventory(Cursor::new(input), metadata(), "a".repeat(64))
    }
    #[test]
    fn separates_inventory_from_program_and_qualification_evidence() {
        let report = run(raw("1").to_string()).unwrap();
        assert_eq!(report.required_records, 1);
        assert_eq!(report.required_faces, 1);
        assert_eq!(report.required_without_program_evidence, 1);
        assert_eq!(report.qualified_by_this_report, 0);
        assert_eq!(report.eligible_by_format["vintage"], 1);
        assert_eq!(report.eligible_by_format["standard"], 0);
    }
    #[test]
    fn retains_all_faces_and_flags_unknown_or_missing_statuses() {
        let mut card = raw("1");
        card["legalities"]["standard"] = serde_json::json!("unrecognized");
        card["legalities"].as_object_mut().unwrap().remove("modern");
        card["card_faces"] = serde_json::json!([{"name":"Front","oracle_text":"front","power":"1","toughness":"2"},{"name":"Back","oracle_text":"back","power":"3","toughness":"4"}]);
        let report = run(card.to_string()).unwrap();
        assert_eq!(report.required_faces, 2);
        assert_eq!(report.cards[0].faces[0].power.as_deref(), Some("1"));
        assert_eq!(report.cards[0].faces[1].toughness.as_deref(), Some("4"));
        assert_eq!(report.unknown_legality_records, 1);
        assert_eq!(report.cards[0].legalities["modern"], Legality::Missing);
        assert_eq!(
            report.cards[0].legalities["standard"],
            Legality::Unknown("unrecognized".into())
        );
    }
    #[test]
    fn retains_outside_scope_and_unresolved_identities_without_calling_them_supported() {
        let mut first = raw("1");
        first["oracle_id"] = serde_json::Value::Null;
        for status in first["legalities"].as_object_mut().unwrap().values_mut() {
            *status = serde_json::json!("not_legal");
        }
        let second = raw("2");
        let mut third = raw("3");
        third["oracle_id"] = serde_json::json!("2");
        let report = run(format!("{first}\n{second}\n{third}")).unwrap();
        assert_eq!(report.source_records, 3);
        assert_eq!(report.required_records, 2);
        assert_eq!(report.missing_oracle_ids, 1);
        assert_eq!(report.duplicate_oracle_ids, vec!["2"]);
        assert!(!report.cards[0].required_by_base_formats);
    }
    #[test]
    fn rejects_empty_malformed_and_duplicate_records() {
        assert!(run("".into()).is_err());
        assert!(run("{}".into()).is_err());
        let card = raw("1");
        assert!(run(format!("{card}\n{card}")).is_err());
    }

    #[test]
    fn preview_formats_are_strictly_isolated_from_ordinary_legality() {
        assert_eq!(classify_format("standard"), Some(FormatClass::Ordinary));
        assert_eq!(classify_format("commander"), Some(FormatClass::Ordinary));
        assert_eq!(classify_format("future"), Some(FormatClass::Preview));
        // Never invent custom future overlays for non-Standard formats.
        assert_eq!(classify_format("futuremodern"), None);
        assert_eq!(classify_format("futurelegacy"), None);

        // Card 1: preview-only spoiler (legal in `future`, not legal in any ordinary format).
        let mut spoiler = raw("1");
        for status in spoiler["legalities"].as_object_mut().unwrap().values_mut() {
            *status = serde_json::json!("not_legal");
        }
        spoiler["legalities"]["future"] = serde_json::json!("legal");
        spoiler["legalities"]["futuremodern"] = serde_json::json!("legal");

        // Card 2: existing Modern-legal card reprinted in an upcoming Standard preview set.
        let mut reprint = raw("2");
        reprint["legalities"]["commander"] = serde_json::json!("legal");
        reprint["legalities"]["standard"] = serde_json::json!("not_legal");
        reprint["legalities"]["modern"] = serde_json::json!("legal");
        reprint["legalities"]["legacy"] = serde_json::json!("legal");
        reprint["legalities"]["vintage"] = serde_json::json!("legal");
        reprint["legalities"]["future"] = serde_json::json!("legal");

        // Card 3: currently Standard-legal card rotating out before Future Standard.
        let mut rotating = raw("3");
        rotating["legalities"]["standard"] = serde_json::json!("legal");
        rotating["legalities"]["future"] = serde_json::json!("not_legal");

        let report = run(format!("{spoiler}\n{reprint}\n{rotating}")).unwrap();

        // Ordinary base-format inventory excludes the preview-only spoiler completely.
        assert_eq!(report.source_records, 3);
        assert_eq!(report.required_records, 2);
        assert!(!report.cards[0].required_by_base_formats);
        assert!(report.cards[0].eligible_formats.is_empty());
        assert!(!report.cards[0].legalities.contains_key("future"));
        assert!(!report.cards[0].legalities.contains_key("futuremodern"));

        // Existing ordinary legality on reprint is preserved; `future` never leaks into `standard`.
        assert!(report.cards[1].required_by_base_formats);
        assert_eq!(report.cards[1].legalities["modern"], Legality::Legal);
        assert_eq!(report.cards[1].legalities["standard"], Legality::NotLegal);
        assert_eq!(report.eligible_by_format["standard"], 1);

        // Preview inventory tracks `future` in isolation.
        let preview = report.preview_inventory();
        assert!(preview.isolated_from_ordinary_legality);
        assert_eq!(preview.formats, vec!["future"]);
        assert_eq!(preview.eligible_by_format["future"], 2);
        assert_eq!(preview.preview_only_records, 1);
        assert_eq!(preview.preview_not_in_standard, 2);
        assert_eq!(preview.ordinary_overlap_records, 1);
        assert_eq!(preview.unknown_preview_legality_records, 0);

        assert_eq!(report.preview_legality("1", "future"), Legality::Legal);
        assert_eq!(
            report.preview_legality("1", "futuremodern"),
            Legality::Missing
        );
        assert_eq!(report.preview_legality("3", "future"), Legality::NotLegal);
    }

    #[test]
    fn extended_paper_formats_and_game_changer_are_ingested_while_digital_formats_are_rejected() {
        for key in EXTENDED_PAPER_FORMATS {
            assert_eq!(classify_format(key), Some(FormatClass::Ordinary));
            assert!(is_extended_paper_format(key));
        }
        for key in COMPUTED_PAPER_FORMATS {
            assert_eq!(classify_format(key), Some(FormatClass::Ordinary));
            assert!(is_computed_paper_format(key));
        }
        for key in EXCLUDED_DIGITAL_FORMATS {
            assert_eq!(classify_format(key), None);
            assert!(is_excluded_digital_format(key));
        }

        let mut card = raw("gc-1");
        card["game_changer"] = serde_json::json!(true);
        card["legalities"]["pauper"] = serde_json::json!("not_legal");
        card["legalities"]["premodern"] = serde_json::json!("legal");
        card["legalities"]["predh"] = serde_json::json!("legal");
        card["legalities"]["paupercommander"] = serde_json::json!("not_legal");
        card["legalities"]["duel"] = serde_json::json!("banned");
        card["legalities"]["oldschool"] = serde_json::json!("not_legal");
        card["legalities"]["oathbreaker"] = serde_json::json!("legal");
        card["legalities"]["tlr"] = serde_json::json!("legal");
        card["legalities"]["alchemy"] = serde_json::json!("legal");

        let report = run(card.to_string()).unwrap();
        assert!(report.base_format_inventory_resolved);
        assert!(report.is_game_changer("gc-1"));
        assert_eq!(report.game_changer_oracle_ids().len(), 1);
        assert_eq!(
            report.extended_legality("gc-1", "premodern"),
            Legality::Legal
        );
        assert_eq!(report.extended_legality("gc-1", "duel"), Legality::Banned);
        assert_eq!(
            report.extended_legality("gc-1", "oathbreaker"),
            Legality::Legal
        );
        assert_eq!(report.extended_legality("gc-1", "tlr"), Legality::Legal);
        // Zero-Alchemy policy: digital formats never resolve through extended_legality.
        assert_eq!(
            report.extended_legality("gc-1", "alchemy"),
            Legality::Missing
        );
        assert!(
            !report
                .extended_legalities_at(0)
                .unwrap()
                .contains_key("alchemy")
        );
    }

    #[test]
    fn canonical_catalogue_policy_classifies_inventory_records_into_three_buckets() {
        let mut collectible_bb = raw("bb-1");
        collectible_bb["set"] = serde_json::json!("lea");
        collectible_bb["set_name"] = serde_json::json!("Limited Edition Alpha");
        collectible_bb["set_type"] = serde_json::json!("core");
        collectible_bb["digital"] = serde_json::json!(false);
        collectible_bb["games"] = serde_json::json!(["paper", "mtgo"]);

        let mut collectible_un = raw("un-1");
        collectible_un["set"] = serde_json::json!("unf");
        collectible_un["set_name"] = serde_json::json!("Unfinity");
        collectible_un["set_type"] = serde_json::json!("funny");
        collectible_un["digital"] = serde_json::json!(false);
        collectible_un["games"] = serde_json::json!(["paper"]);

        let mut in_game_token = raw("tok-1");
        in_game_token["layout"] = serde_json::json!("token");
        in_game_token["set"] = serde_json::json!("tneo");
        in_game_token["set_name"] = serde_json::json!("Kamigawa: Neon Dynasty Tokens");
        in_game_token["set_type"] = serde_json::json!("token");
        in_game_token["digital"] = serde_json::json!(false);
        in_game_token["games"] = serde_json::json!(["paper"]);

        let mut in_game_plane = raw("pln-1");
        in_game_plane["layout"] = serde_json::json!("planar");
        in_game_plane["set"] = serde_json::json!("ohop");
        in_game_plane["set_name"] = serde_json::json!("Planechase Planes");
        in_game_plane["set_type"] = serde_json::json!("planechase");
        in_game_plane["digital"] = serde_json::json!(false);
        in_game_plane["games"] = serde_json::json!(["paper"]);

        let mut excluded_digital = raw("dig-1");
        excluded_digital["set"] = serde_json::json!("ymkm");
        excluded_digital["set_name"] = serde_json::json!("Alchemy: Murders at Karlov Manor");
        excluded_digital["set_type"] = serde_json::json!("alchemy");
        excluded_digital["digital"] = serde_json::json!(true);
        excluded_digital["games"] = serde_json::json!(["arena"]);

        let mut excluded_art = raw("art-1");
        excluded_art["layout"] = serde_json::json!("art_series");
        excluded_art["set"] = serde_json::json!("aneo");
        excluded_art["set_name"] = serde_json::json!("Neon Dynasty Art Series");
        excluded_art["set_type"] = serde_json::json!("memorabilia");
        excluded_art["digital"] = serde_json::json!(false);
        excluded_art["games"] = serde_json::json!(["paper"]);

        let input = [
            collectible_bb,
            collectible_un,
            in_game_token,
            in_game_plane,
            excluded_digital,
            excluded_art,
        ]
        .into_iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n");

        let report = run(input).unwrap();
        assert_eq!(report.bucket_at(0), Some(CardBucket::Collectible));
        assert_eq!(report.bucket_at(1), Some(CardBucket::Collectible));
        assert_eq!(report.bucket_at(2), Some(CardBucket::InGameOnly));
        assert_eq!(report.bucket_at(3), Some(CardBucket::InGameOnly));
        assert_eq!(report.bucket_at(4), Some(CardBucket::Excluded));
        assert_eq!(report.bucket_at(5), Some(CardBucket::Excluded));

        assert_eq!(
            report.bucket_for_oracle("un-1"),
            Some(CardBucket::Collectible)
        );
        assert_eq!(
            report.bucket_for_oracle("pln-1"),
            Some(CardBucket::InGameOnly)
        );
        assert_eq!(
            report.bucket_for_oracle("dig-1"),
            Some(CardBucket::Excluded)
        );
        assert!(report.is_engine_supported_at(0));
        assert!(report.is_engine_supported_at(2));
        assert!(!report.is_engine_supported_at(4));

        assert_eq!(
            report.policy_bucket_summary(),
            PolicyBucketSummary {
                collectible: 2,
                in_game_only: 2,
                excluded: 2,
                engine_supported: 4,
            }
        );
    }

    #[test]
    fn scryfall_color_indicators_populate_catalog_faces_without_changing_serialized_contract() {
        let mut dfc = raw("dfc-1");
        dfc["name"] = serde_json::json!("Ambitious Farmhand // Seasoned Cathar");
        dfc["layout"] = serde_json::json!("transform");
        dfc["card_faces"] = serde_json::json!([
            {
                "name": "Ambitious Farmhand",
                "mana_cost": "{1}{W}",
                "type_line": "Creature — Human Peasant",
                "oracle_text": "When this creature enters, you may search your library for a basic Plains card.",
                "power": "1",
                "toughness": "1"
            },
            {
                "name": "Seasoned Cathar",
                "mana_cost": "",
                "type_line": "Creature — Human Knight",
                "oracle_text": "Lifelink",
                "power": "3",
                "toughness": "3",
                "color_indicator": ["W"]
            }
        ]);

        let mut dryad = raw("single-1");
        dryad["name"] = serde_json::json!("Dryad Arbor");
        dryad["type_line"] = serde_json::json!("Land Creature — Forest Dryad");
        dryad["power"] = serde_json::json!("1");
        dryad["toughness"] = serde_json::json!("1");
        dryad["color_indicator"] = serde_json::json!(["G"]);

        let report = run(format!("{dfc}\n{dryad}")).unwrap();
        assert_eq!(
            report.back_color_indicator("dfc-1"),
            Some(&["W".to_owned()][..])
        );
        assert_eq!(report.cards[0].faces[0].color_indicator, None);
        assert_eq!(
            report.cards[0].faces[1].color_indicator,
            Some(vec!["W".to_owned()])
        );
        assert_eq!(
            report.cards[1].faces[0].color_indicator,
            Some(vec!["G".to_owned()])
        );

        // Historical serialized CatalogFace contract omits color_indicator.
        let serialized = serde_json::to_value(&report.cards[0].faces[1]).unwrap();
        assert!(serialized.get("color_indicator").is_none());
    }
}
