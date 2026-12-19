//! Server-side fetching and normalization for public Moxfield and Archidekt deck links.

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    io::Read,
    time::Duration,
};

const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_UPSTREAM_BYTES: usize = 8 * 1024 * 1024;
const MAX_DECK_NAME_CHARS: usize = 120;
const USER_AGENT: &str = "Spellwake/1.0";

/// Supported external deck hosting providers for link import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeckLinkProvider {
    Moxfield,
    Archidekt,
}

/// Validated public deck link target. Never carries arbitrary user-supplied URLs to HTTP clients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeckLinkSource {
    Moxfield { public_id: String },
    Archidekt { deck_id: String },
}

impl DeckLinkSource {
    /// Parse and validate a public Moxfield or Archidekt deck URL.
    ///
    /// # Errors
    /// Returns [`DeckLinkError::UnsupportedUrl`] for non-HTTPS URLs, URLs with credentials or
    /// explicit ports, unknown hosts, or invalid deck identifiers.
    pub fn parse(raw: &str) -> Result<Self, DeckLinkError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 2048 {
            return Err(DeckLinkError::UnsupportedUrl);
        }
        let url = reqwest::Url::parse(trimmed).map_err(|_| DeckLinkError::UnsupportedUrl)?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
        {
            return Err(DeckLinkError::UnsupportedUrl);
        }
        let host = url
            .host_str()
            .map(str::to_ascii_lowercase)
            .ok_or(DeckLinkError::UnsupportedUrl)?;
        let host = host.strip_prefix("www.").unwrap_or(&host);
        let segments: Vec<&str> = url
            .path_segments()
            .ok_or(DeckLinkError::UnsupportedUrl)?
            .filter(|segment| !segment.is_empty())
            .collect();

        match host {
            "moxfield.com" => {
                if segments.len() != 2 || segments[0] != "decks" {
                    return Err(DeckLinkError::UnsupportedUrl);
                }
                let public_id = segments[1];
                if !(1..=64).contains(&public_id.len())
                    || !public_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                {
                    return Err(DeckLinkError::UnsupportedUrl);
                }
                Ok(Self::Moxfield {
                    public_id: public_id.to_owned(),
                })
            }
            "archidekt.com" => {
                // Archidekt links may be `/decks/{id}` or `/decks/{id}/{slug}`.
                if !(2..=3).contains(&segments.len()) || segments[0] != "decks" {
                    return Err(DeckLinkError::UnsupportedUrl);
                }
                let deck_id = segments[1];
                if !(1..=18).contains(&deck_id.len())
                    || !deck_id.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(DeckLinkError::UnsupportedUrl);
                }
                Ok(Self::Archidekt {
                    deck_id: deck_id.to_owned(),
                })
            }
            _ => Err(DeckLinkError::UnsupportedUrl),
        }
    }

    /// The provider that owns this validated deck source.
    #[must_use]
    pub const fn provider(&self) -> DeckLinkProvider {
        match self {
            Self::Moxfield { .. } => DeckLinkProvider::Moxfield,
            Self::Archidekt { .. } => DeckLinkProvider::Archidekt,
        }
    }

    /// Fixed upstream API endpoint derived exclusively from the validated deck ID.
    #[must_use]
    pub fn upstream_url(&self) -> String {
        match self {
            Self::Moxfield { public_id } => {
                format!("https://api2.moxfield.com/v3/decks/all/{public_id}")
            }
            Self::Archidekt { deck_id } => {
                format!("https://archidekt.com/api/decks/{deck_id}/")
            }
        }
    }
}

/// Request body for `POST /v1/decks/import/link`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolveDeckLinkRequest {
    pub url: String,
}

/// Resolved plain-text deck list ready for the client's standard deck intake pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedDeckLink {
    pub provider: DeckLinkProvider,
    pub name: Option<String>,
    pub text: String,
}

/// Recoverable failure modes when validating or fetching an external deck link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeckLinkError {
    UnsupportedUrl,
    NotFound,
    TooLarge,
    UpstreamUnavailable,
    InvalidPayload,
}

impl fmt::Display for DeckLinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedUrl => f.write_str("unsupported deck link"),
            Self::NotFound => f.write_str("deck link not found or private"),
            Self::TooLarge => f.write_str("upstream deck payload is too large"),
            Self::UpstreamUnavailable => f.write_str("upstream deck service unavailable"),
            Self::InvalidPayload => f.write_str("invalid upstream deck payload"),
        }
    }
}

impl std::error::Error for DeckLinkError {}

/// Fetch a public Moxfield or Archidekt deck and convert it into plain-text deck intake format.
///
/// # Errors
/// Returns [`DeckLinkError`] when the deck is missing/private, oversized, unreachable, or malformed.
pub fn fetch_deck_link(source: &DeckLinkSource) -> Result<ResolvedDeckLink, DeckLinkError> {
    let client = reqwest::blocking::Client::builder()
        .timeout(FETCH_TIMEOUT)
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| DeckLinkError::UpstreamUnavailable)?;

    let response = client
        .get(source.upstream_url())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .map_err(|_| DeckLinkError::UpstreamUnavailable)?;

    match response.status() {
        status if status.is_success() => {}
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::FORBIDDEN => {
            return Err(DeckLinkError::NotFound);
        }
        _ => return Err(DeckLinkError::UpstreamUnavailable),
    }

    let mut body = Vec::new();
    let limit = (MAX_UPSTREAM_BYTES as u64).saturating_add(1);
    response
        .take(limit)
        .read_to_end(&mut body)
        .map_err(|_| DeckLinkError::UpstreamUnavailable)?;
    if body.len() > MAX_UPSTREAM_BYTES {
        return Err(DeckLinkError::TooLarge);
    }

    match source {
        DeckLinkSource::Moxfield { .. } => parse_moxfield_deck(&body),
        DeckLinkSource::Archidekt { .. } => parse_archidekt_deck(&body),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Commander,
    Companion,
    Main,
    Sideboard,
    Considering,
}

impl Section {
    const fn heading(self) -> &'static str {
        match self {
            Self::Commander => "Commander",
            Self::Companion => "Companion",
            Self::Main => "Deck",
            Self::Sideboard => "Sideboard",
            Self::Considering => "Considering",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct CardLine {
    name: String,
    set_code: Option<String>,
    collector_number: Option<String>,
    quantity: u64,
}

fn sanitize_deck_name(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned: String = trimmed
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_DECK_NAME_CHARS)
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_owned())
    }
}

fn sanitize_printing_hint(
    set_code: Option<&str>,
    collector_number: Option<&str>,
) -> (Option<String>, Option<String>) {
    let set = set_code
        .map(str::trim)
        .filter(|s| (1..=16).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()));
    let cn = collector_number.map(str::trim).filter(|c| {
        (1..=128).contains(&c.len())
            && c.bytes()
                .all(|b| b.is_ascii_graphic() && !b.is_ascii_whitespace())
    });
    match (set, cn) {
        (Some(set), Some(cn)) => (Some(set.to_ascii_uppercase()), Some(cn.to_owned())),
        _ => (None, None),
    }
}

fn format_sections(
    mut sections: BTreeMap<Section, Vec<CardLine>>,
) -> Result<String, DeckLinkError> {
    let mut blocks: Vec<String> = Vec::new();
    for (section, lines) in &mut sections {
        if lines.is_empty() {
            continue;
        }
        lines.sort();
        let mut block = Vec::with_capacity(lines.len() + 1);
        block.push(section.heading().to_owned());
        for line in lines.iter() {
            if let (Some(set), Some(cn)) = (&line.set_code, &line.collector_number) {
                block.push(format!("{} {} ({set}) {cn}", line.quantity, line.name));
            } else {
                block.push(format!("{} {}", line.quantity, line.name));
            }
        }
        blocks.push(block.join("\n"));
    }
    if blocks.is_empty() {
        return Err(DeckLinkError::InvalidPayload);
    }
    Ok(blocks.join("\n\n"))
}

// --- Moxfield ---

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoxfieldDeck {
    name: Option<String>,
    boards: Option<MoxfieldBoards>,
    // Fallback fields for v2-shaped responses.
    mainboard: Option<HashMap<String, MoxfieldEntry>>,
    commanders: Option<HashMap<String, MoxfieldEntry>>,
    companions: Option<HashMap<String, MoxfieldEntry>>,
    sideboard: Option<HashMap<String, MoxfieldEntry>>,
    maybeboard: Option<HashMap<String, MoxfieldEntry>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoxfieldBoards {
    mainboard: Option<MoxfieldBoard>,
    commanders: Option<MoxfieldBoard>,
    companions: Option<MoxfieldBoard>,
    signature_spells: Option<MoxfieldBoard>,
    sideboard: Option<MoxfieldBoard>,
    maybeboard: Option<MoxfieldBoard>,
}

#[derive(Deserialize)]
struct MoxfieldBoard {
    #[serde(default)]
    cards: HashMap<String, MoxfieldEntry>,
}

#[derive(Deserialize)]
struct MoxfieldEntry {
    quantity: u64,
    card: MoxfieldCard,
}

#[derive(Deserialize)]
struct MoxfieldCardFace {
    name: Option<String>,
    #[serde(alias = "flavorName")]
    flavor_name: Option<String>,
}

#[derive(Deserialize)]
struct MoxfieldCard {
    name: Option<String>,
    #[serde(alias = "flavorName")]
    flavor_name: Option<String>,
    #[serde(alias = "printedName")]
    printed_name: Option<String>,
    #[serde(alias = "cardFaces")]
    card_faces: Option<Vec<MoxfieldCardFace>>,
    set: Option<String>,
    cn: Option<String>,
    collector_number: Option<String>,
}

fn joined_moxfield_face_flavor(faces: Option<&[MoxfieldCardFace]>) -> Option<String> {
    let faces = faces?;
    if !faces.iter().any(|f| {
        f.flavor_name
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    }) {
        return None;
    }
    let parts: Vec<&str> = faces
        .iter()
        .filter_map(|f| {
            f.flavor_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| f.name.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        })
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" // "))
    }
}

fn push_moxfield_entries(
    target: &mut BTreeMap<Section, Vec<CardLine>>,
    section: Section,
    entries: Option<HashMap<String, MoxfieldEntry>>,
) {
    let Some(entries) = entries else {
        return;
    };
    let bucket = target.entry(section).or_default();
    for entry in entries.into_values() {
        if entry.quantity == 0 {
            continue;
        }
        let cn = entry
            .card
            .cn
            .as_deref()
            .or(entry.card.collector_number.as_deref());
        let (set_code, collector_number) = sanitize_printing_hint(entry.card.set.as_deref(), cn);
        let face_flavor = joined_moxfield_face_flavor(entry.card.card_faces.as_deref());
        let flavor_name = entry
            .card
            .flavor_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(face_flavor.as_deref());
        let oracle_name = entry
            .card
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let printed_name = entry
            .card
            .printed_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        // When printing hints are absent, prefer flavor_name so Spellwake resolves the
        // exact alternate printing; when printing hints are present, canonical name +
        // (SET) CN already identifies the printing uniquely.
        let name = if set_code.is_none() || collector_number.is_none() {
            flavor_name.or(oracle_name).or(printed_name).unwrap_or("")
        } else {
            oracle_name.or(flavor_name).or(printed_name).unwrap_or("")
        };
        if name.is_empty() {
            continue;
        }
        bucket.push(CardLine {
            name: name.to_owned(),
            set_code,
            collector_number,
            quantity: entry.quantity,
        });
    }
}

/// Parse a Moxfield v3 (or v2) JSON deck response into canonical Spellwake deck text.
///
/// # Errors
/// Returns [`DeckLinkError::InvalidPayload`] if the JSON is malformed or contains no cards.
pub fn parse_moxfield_deck(bytes: &[u8]) -> Result<ResolvedDeckLink, DeckLinkError> {
    let deck: MoxfieldDeck =
        serde_json::from_slice(bytes).map_err(|_| DeckLinkError::InvalidPayload)?;
    let mut sections: BTreeMap<Section, Vec<CardLine>> = BTreeMap::new();
    if let Some(boards) = deck.boards {
        push_moxfield_entries(
            &mut sections,
            Section::Commander,
            boards.commanders.map(|b| b.cards),
        );
        push_moxfield_entries(
            &mut sections,
            Section::Commander,
            boards.signature_spells.map(|b| b.cards),
        );
        push_moxfield_entries(
            &mut sections,
            Section::Companion,
            boards.companions.map(|b| b.cards),
        );
        push_moxfield_entries(
            &mut sections,
            Section::Main,
            boards.mainboard.map(|b| b.cards),
        );
        push_moxfield_entries(
            &mut sections,
            Section::Sideboard,
            boards.sideboard.map(|b| b.cards),
        );
        push_moxfield_entries(
            &mut sections,
            Section::Considering,
            boards.maybeboard.map(|b| b.cards),
        );
    } else {
        push_moxfield_entries(&mut sections, Section::Commander, deck.commanders);
        push_moxfield_entries(&mut sections, Section::Companion, deck.companions);
        push_moxfield_entries(&mut sections, Section::Main, deck.mainboard);
        push_moxfield_entries(&mut sections, Section::Sideboard, deck.sideboard);
        push_moxfield_entries(&mut sections, Section::Considering, deck.maybeboard);
    }
    Ok(ResolvedDeckLink {
        provider: DeckLinkProvider::Moxfield,
        name: sanitize_deck_name(deck.name.as_deref()),
        text: format_sections(sections)?,
    })
}

// --- Archidekt ---

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArchidektDeck {
    name: Option<String>,
    #[serde(default)]
    categories: Vec<ArchidektCategory>,
    #[serde(default)]
    cards: Vec<ArchidektCardEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArchidektCategory {
    name: String,
    #[serde(default)]
    is_premier: bool,
    #[serde(default = "default_true")]
    included_in_deck: bool,
}

const fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArchidektCardEntry {
    quantity: u64,
    #[serde(default)]
    categories: Option<Vec<String>>,
    #[serde(default)]
    companion: bool,
    card: ArchidektCard,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArchidektCard {
    oracle_card: Option<ArchidektOracleCard>,
    display_name: Option<String>,
    edition: Option<ArchidektEdition>,
    collector_number: Option<String>,
}

#[derive(Deserialize)]
struct ArchidektOracleCard {
    name: Option<String>,
}

#[derive(Deserialize)]
struct ArchidektEdition {
    editioncode: Option<String>,
}

fn classify_archidekt_section(
    entry: &ArchidektCardEntry,
    category_meta: &HashMap<String, (bool, bool)>,
) -> Section {
    let cats: Vec<String> = entry
        .categories
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|cat| cat.trim().to_ascii_lowercase())
        .filter(|cat| !cat.is_empty())
        .collect();

    if entry.companion || cats.iter().any(|c| c == "companion") {
        return Section::Companion;
    }
    if cats.iter().any(|c| {
        c == "commander"
            || c == "oathbreaker"
            || c == "signature spell"
            || category_meta
                .get(c)
                .is_some_and(|&(_, is_premier)| is_premier)
    }) {
        return Section::Commander;
    }
    if cats.iter().any(|c| c == "sideboard") {
        return Section::Sideboard;
    }
    if cats.iter().any(|c| c == "maybeboard" || c == "considering") {
        return Section::Considering;
    }
    if !cats.is_empty()
        && cats
            .iter()
            .all(|c| category_meta.get(c).is_some_and(|&(included, _)| !included))
    {
        return Section::Considering;
    }
    Section::Main
}

/// Parse an Archidekt `/api/decks/{id}/` JSON deck response into canonical Spellwake deck text.
///
/// # Errors
/// Returns [`DeckLinkError::InvalidPayload`] if the JSON is malformed or contains no cards.
pub fn parse_archidekt_deck(bytes: &[u8]) -> Result<ResolvedDeckLink, DeckLinkError> {
    let deck: ArchidektDeck =
        serde_json::from_slice(bytes).map_err(|_| DeckLinkError::InvalidPayload)?;
    let category_meta: HashMap<String, (bool, bool)> = deck
        .categories
        .into_iter()
        .map(|cat| {
            (
                cat.name.trim().to_ascii_lowercase(),
                (cat.included_in_deck, cat.is_premier),
            )
        })
        .collect();

    let mut sections: BTreeMap<Section, Vec<CardLine>> = BTreeMap::new();
    for entry in &deck.cards {
        if entry.quantity == 0 {
            continue;
        }
        let section = classify_archidekt_section(entry, &category_meta);
        let set_code = entry
            .card
            .edition
            .as_ref()
            .and_then(|edition| edition.editioncode.as_deref());
        let (set_code, collector_number) =
            sanitize_printing_hint(set_code, entry.card.collector_number.as_deref());
        let oracle_name = entry
            .card
            .oracle_card
            .as_ref()
            .and_then(|oracle| oracle.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let display_name = entry
            .card
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let name = if set_code.is_none() || collector_number.is_none() {
            display_name.or(oracle_name).unwrap_or("")
        } else {
            oracle_name.or(display_name).unwrap_or("")
        };
        if name.is_empty() {
            continue;
        }
        sections.entry(section).or_default().push(CardLine {
            name: name.to_owned(),
            set_code,
            collector_number,
            quantity: entry.quantity,
        });
    }

    Ok(ResolvedDeckLink {
        provider: DeckLinkProvider::Archidekt,
        name: sanitize_deck_name(deck.name.as_deref()),
        text: format_sections(sections)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_moxfield_and_archidekt_deck_links_strictly() {
        assert_eq!(
            DeckLinkSource::parse("https://moxfield.com/decks/oEWXWHM5eEGMmopExLWRCA").unwrap(),
            DeckLinkSource::Moxfield {
                public_id: "oEWXWHM5eEGMmopExLWRCA".to_owned()
            }
        );
        assert_eq!(
            DeckLinkSource::parse("  https://www.moxfield.com/decks/abc_123-XYZ/  ").unwrap(),
            DeckLinkSource::Moxfield {
                public_id: "abc_123-XYZ".to_owned()
            }
        );
        assert_eq!(
            DeckLinkSource::parse("https://archidekt.com/decks/7031486").unwrap(),
            DeckLinkSource::Archidekt {
                deck_id: "7031486".to_owned()
            }
        );
        assert_eq!(
            DeckLinkSource::parse("https://www.archidekt.com/decks/7031486/buffs_by_hans#Beats")
                .unwrap(),
            DeckLinkSource::Archidekt {
                deck_id: "7031486".to_owned()
            }
        );

        for rejected in [
            "",
            "http://moxfield.com/decks/abc123",
            "http://archidekt.com/decks/7031486",
            "https://user:pass@moxfield.com/decks/abc123",
            "https://archidekt.com:8443/decks/7031486",
            "https://moxfield.com/users/someone",
            "https://moxfield.com/decks/abc/extra",
            "https://archidekt.com/decks/not-a-number",
            "https://archidekt.com/decks/7031486/slug/extra",
            "https://example.com/decks/123",
            "https://tappedout.net/mtg-decks/goblins/",
        ] {
            assert_eq!(
                DeckLinkSource::parse(rejected),
                Err(DeckLinkError::UnsupportedUrl),
                "expected {rejected:?} to be rejected"
            );
        }
    }

    #[test]
    fn parses_moxfield_v3_payload_into_sections() {
        let payload = br#"{
            "name": "Izzet Tempo",
            "boards": {
                "commanders": {
                    "cards": {
                        "cmd1": {
                            "quantity": 1,
                            "card": { "name": "Niv-Mizzet, Parun", "set": "grn", "cn": "192" }
                        }
                    }
                },
                "mainboard": {
                    "cards": {
                        "c1": {
                            "quantity": 4,
                            "card": { "name": "Lightning Bolt", "set": "sta", "cn": "105" }
                        },
                        "c2": {
                            "quantity": 1,
                            "card": { "name": "Island" }
                        }
                    }
                },
                "sideboard": {
                    "cards": {
                        "s1": {
                            "quantity": 2,
                            "card": { "name": "Flusterstorm", "set": "ima", "cn": "55" }
                        }
                    }
                },
                "maybeboard": {
                    "cards": {
                        "m1": {
                            "quantity": 1,
                            "card": { "name": "Counterspell", "set": "mh2", "cn": "267" }
                        }
                    }
                }
            }
        }"#;

        let resolved = parse_moxfield_deck(payload).unwrap();
        assert_eq!(resolved.provider, DeckLinkProvider::Moxfield);
        assert_eq!(resolved.name.as_deref(), Some("Izzet Tempo"));
        assert_eq!(
            resolved.text,
            "Commander\n1 Niv-Mizzet, Parun (GRN) 192\n\nDeck\n1 Island\n4 Lightning Bolt (STA) 105\n\nSideboard\n2 Flusterstorm (IMA) 55\n\nConsidering\n1 Counterspell (MH2) 267"
        );
    }

    #[test]
    fn parses_archidekt_payload_with_categories_and_companions() {
        let payload = br#"{
            "name": "Buffs by Hans",
            "categories": [
                { "name": "Commander", "isPremier": true, "includedInDeck": true },
                { "name": "Beats", "isPremier": false, "includedInDeck": true },
                { "name": "Cut Candidates", "isPremier": false, "includedInDeck": false }
            ],
            "cards": [
                {
                    "quantity": 1,
                    "categories": ["Commander"],
                    "companion": false,
                    "card": {
                        "oracleCard": { "name": "Hans Eriksson" },
                        "edition": { "editioncode": "cmr" },
                        "collectorNumber": "279"
                    }
                },
                {
                    "quantity": 1,
                    "categories": ["Beats"],
                    "companion": true,
                    "card": {
                        "oracleCard": { "name": "Kaheera, the Orphanguard" },
                        "edition": { "editioncode": "iko" },
                        "collectorNumber": "224"
                    }
                },
                {
                    "quantity": 1,
                    "categories": ["Beats"],
                    "companion": false,
                    "card": {
                        "oracleCard": { "name": "Gaea's Gift" },
                        "edition": { "editioncode": "bro" },
                        "collectorNumber": "182"
                    }
                },
                {
                    "quantity": 2,
                    "categories": ["Sideboard"],
                    "companion": false,
                    "card": {
                        "oracleCard": { "name": "Veil of Summer" },
                        "edition": { "editioncode": "m20" },
                        "collectorNumber": "198"
                    }
                },
                {
                    "quantity": 1,
                    "categories": ["Cut Candidates"],
                    "companion": false,
                    "card": {
                        "oracleCard": { "name": "Giant Growth" }
                    }
                }
            ]
        }"#;

        let resolved = parse_archidekt_deck(payload).unwrap();
        assert_eq!(resolved.provider, DeckLinkProvider::Archidekt);
        assert_eq!(resolved.name.as_deref(), Some("Buffs by Hans"));
        assert_eq!(
            resolved.text,
            "Commander\n1 Hans Eriksson (CMR) 279\n\nCompanion\n1 Kaheera, the Orphanguard (IKO) 224\n\nDeck\n1 Gaea's Gift (BRO) 182\n\nSideboard\n2 Veil of Summer (M20) 198\n\nConsidering\n1 Giant Growth"
        );
    }

    #[test]
    fn preserves_alternate_flavor_names_for_moxfield_and_archidekt_links() {
        let moxfield = br#"{
            "name": "Kaiju",
            "boards": {
                "mainboard": {
                    "cards": {
                        "c1": {
                            "quantity": 1,
                            "card": {
                                "name": "Zilortha, Strength Incarnate",
                                "flavor_name": "Godzilla, King of the Monsters"
                            }
                        },
                        "c2": {
                            "quantity": 1,
                            "card": {
                                "name": "Rhystic Study",
                                "flavor_name": "Stay with Me",
                                "set": "fca",
                                "cn": "31"
                            }
                        },
                        "c3": {
                            "quantity": 1,
                            "card": {
                                "name": "Innocent Traveler // Malicious Invader",
                                "card_faces": [
                                    { "name": "Innocent Traveler", "flavor_name": "Lucy Westenra" },
                                    { "name": "Malicious Invader", "flavor_name": "Lucy, Arisen Vampire" }
                                ]
                            }
                        }
                    }
                }
            }
        }"#;
        let mox = parse_moxfield_deck(moxfield).unwrap();
        assert_eq!(
            mox.text,
            "Deck\n1 Godzilla, King of the Monsters\n1 Lucy Westenra // Lucy, Arisen Vampire\n1 Rhystic Study (FCA) 31"
        );

        let archidekt = br#"{
            "name": "Reskins",
            "cards": [
                {
                    "quantity": 1,
                    "categories": ["Main"],
                    "companion": false,
                    "card": {
                        "oracleCard": { "name": "Rhystic Study" },
                        "displayName": "Stay with Me"
                    }
                },
                {
                    "quantity": 1,
                    "categories": ["Main"],
                    "companion": false,
                    "card": {
                        "oracleCard": { "name": "Cecily, Haunted Mage" },
                        "displayName": "Eleven, the Mage",
                        "edition": { "editioncode": "sld" },
                        "collectorNumber": "343"
                    }
                }
            ]
        }"#;
        let arch = parse_archidekt_deck(archidekt).unwrap();
        assert_eq!(
            arch.text,
            "Deck\n1 Cecily, Haunted Mage (SLD) 343\n1 Stay with Me"
        );
    }
}
