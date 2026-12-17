//! Server-side fetching and normalization for public Cube Cobra cube links.

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::Read,
    time::Duration,
};

const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
/// Cube Cobra `cubeJSON` embeds full Scryfall card details per entry, so a 1080-card cube
/// with a large maybeboard can span several megabytes.
const MAX_UPSTREAM_BYTES: usize = 16 * 1024 * 1024;
const MAX_CUBE_NAME_CHARS: usize = 128;
const MAX_TAG_CHARS: usize = 32;
const USER_AGENT: &str = "Spellwake/1.0";

/// Supported external cube hosting providers for link import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CubeLinkProvider {
    Cubecobra,
}

/// Validated public cube link target. Never carries arbitrary user-supplied URLs to HTTP clients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CubeLinkSource {
    Cubecobra { cube_id: String },
}

fn is_valid_cubecobra_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl CubeLinkSource {
    /// Parse and validate a public Cube Cobra cube URL.
    ///
    /// Accepts `https://cubecobra.com/c/{id}` and
    /// `https://cubecobra.com/cube/{list|overview|playtest|analysis|blog|records}/{id}`
    /// (with or without `www.`).
    ///
    /// # Errors
    /// Returns [`CubeLinkError::UnsupportedUrl`] for non-HTTPS URLs, URLs with credentials or
    /// explicit ports, unknown hosts, or invalid cube identifiers.
    pub fn parse(raw: &str) -> Result<Self, CubeLinkError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 2048 {
            return Err(CubeLinkError::UnsupportedUrl);
        }
        let url = reqwest::Url::parse(trimmed).map_err(|_| CubeLinkError::UnsupportedUrl)?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
        {
            return Err(CubeLinkError::UnsupportedUrl);
        }
        let host = url
            .host_str()
            .map(str::to_ascii_lowercase)
            .ok_or(CubeLinkError::UnsupportedUrl)?;
        let host = host.strip_prefix("www.").unwrap_or(&host);
        if host != "cubecobra.com" {
            return Err(CubeLinkError::UnsupportedUrl);
        }
        let segments: Vec<&str> = url
            .path_segments()
            .ok_or(CubeLinkError::UnsupportedUrl)?
            .filter(|segment| !segment.is_empty())
            .collect();

        let cube_id = match segments.as_slice() {
            ["c", id] => *id,
            ["cube", section, id]
                if matches!(
                    section.to_ascii_lowercase().as_str(),
                    "list" | "overview" | "playtest" | "analysis" | "blog" | "records"
                ) =>
            {
                *id
            }
            _ => return Err(CubeLinkError::UnsupportedUrl),
        };

        if !is_valid_cubecobra_id(cube_id) {
            return Err(CubeLinkError::UnsupportedUrl);
        }
        Ok(Self::Cubecobra {
            cube_id: cube_id.to_owned(),
        })
    }

    /// The provider that owns this validated cube source.
    #[must_use]
    pub const fn provider(&self) -> CubeLinkProvider {
        match self {
            Self::Cubecobra { .. } => CubeLinkProvider::Cubecobra,
        }
    }

    /// Fixed upstream API endpoint derived exclusively from the validated cube ID.
    #[must_use]
    pub fn upstream_url(&self) -> String {
        match self {
            Self::Cubecobra { cube_id } => {
                format!("https://cubecobra.com/cube/api/cubeJSON/{cube_id}")
            }
        }
    }
}

/// Request body for `POST /v1/cubes/import/link`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolveCubeLinkRequest {
    pub url: String,
}

/// Resolved plain-text cube list ready for Spellwake's standard cube intake pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedCubeLink {
    pub provider: CubeLinkProvider,
    pub name: Option<String>,
    pub text: String,
}

/// Recoverable failure modes when validating or fetching an external cube link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CubeLinkError {
    UnsupportedUrl,
    NotFound,
    TooLarge,
    UpstreamUnavailable,
    InvalidPayload,
}

impl fmt::Display for CubeLinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedUrl => f.write_str("unsupported cube link"),
            Self::NotFound => f.write_str("cube link not found or private"),
            Self::TooLarge => f.write_str("upstream cube payload is too large"),
            Self::UpstreamUnavailable => f.write_str("upstream cube service unavailable"),
            Self::InvalidPayload => f.write_str("invalid upstream cube payload"),
        }
    }
}

impl std::error::Error for CubeLinkError {}

/// Fetch a public Cube Cobra cube and convert it into canonical Spellwake cube plain text.
///
/// # Errors
/// Returns [`CubeLinkError`] when the cube is missing/private, oversized, unreachable, or malformed.
pub fn fetch_cube_link(source: &CubeLinkSource) -> Result<ResolvedCubeLink, CubeLinkError> {
    let client = reqwest::blocking::Client::builder()
        .timeout(FETCH_TIMEOUT)
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| CubeLinkError::UpstreamUnavailable)?;

    let response = client
        .get(source.upstream_url())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .map_err(|_| CubeLinkError::UpstreamUnavailable)?;

    match response.status() {
        status if status.is_success() => {}
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::FORBIDDEN => {
            return Err(CubeLinkError::NotFound);
        }
        _ => return Err(CubeLinkError::UpstreamUnavailable),
    }

    let mut body = Vec::new();
    let limit = (MAX_UPSTREAM_BYTES as u64).saturating_add(1);
    response
        .take(limit)
        .read_to_end(&mut body)
        .map_err(|_| CubeLinkError::UpstreamUnavailable)?;
    if body.len() > MAX_UPSTREAM_BYTES {
        return Err(CubeLinkError::TooLarge);
    }

    match source {
        CubeLinkSource::Cubecobra { .. } => parse_cubecobra_json(&body),
    }
}

#[derive(Deserialize)]
struct CubeCobraPayload {
    name: Option<String>,
    cards: Option<CubeCobraCards>,
}

#[derive(Deserialize)]
struct CubeCobraCards {
    #[serde(default)]
    mainboard: Vec<CubeCobraCard>,
    #[serde(default)]
    maybeboard: Vec<CubeCobraCard>,
}

#[derive(Deserialize)]
struct CubeCobraCard {
    name: Option<String>,
    set: Option<String>,
    collector_number: Option<String>,
    #[serde(default)]
    tags: Option<Vec<String>>,
    details: Option<CubeCobraCardDetails>,
}

#[derive(Deserialize)]
struct CubeCobraCardFace {
    name: Option<String>,
    #[serde(alias = "flavorName")]
    flavor_name: Option<String>,
}

#[derive(Deserialize)]
struct CubeCobraCardDetails {
    name: Option<String>,
    #[serde(alias = "flavorName")]
    flavor_name: Option<String>,
    #[serde(alias = "cardFaces")]
    card_faces: Option<Vec<CubeCobraCardFace>>,
    set: Option<String>,
    collector_number: Option<String>,
}

fn sanitize_cube_name(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned: String = trimmed
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_CUBE_NAME_CHARS)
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
        (Some(set), None) => (Some(set.to_ascii_uppercase()), None),
        _ => (None, None),
    }
}

fn sanitize_tags(raw: Option<&[String]>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    for item in raw {
        let cleaned: String = item
            .chars()
            .filter(|ch| !ch.is_control() && *ch != '[' && *ch != ']' && *ch != ',')
            .collect();
        let trimmed = cleaned.trim();
        if !trimmed.is_empty() && trimmed.len() <= MAX_TAG_CHARS {
            seen.insert(trimmed.to_owned());
        }
    }
    seen.into_iter().collect()
}

type CardKey = (String, Option<String>, Option<String>, Vec<String>);

fn format_board_lines(cards: &[CubeCobraCard]) -> Vec<String> {
    let mut merged: BTreeMap<CardKey, (String, u16)> = BTreeMap::new();
    for card in cards {
        let set_raw = card
            .details
            .as_ref()
            .and_then(|d| d.set.as_deref())
            .or(card.set.as_deref());
        let cn_raw = card
            .details
            .as_ref()
            .and_then(|d| d.collector_number.as_deref())
            .or(card.collector_number.as_deref());
        let (set_code, collector_number) = sanitize_printing_hint(set_raw, cn_raw);
        let details_face_flavor = card
            .details
            .as_ref()
            .and_then(|d| d.card_faces.as_deref())
            .and_then(|faces| {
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
            });
        let details_flavor = card
            .details
            .as_ref()
            .and_then(|d| d.flavor_name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(details_face_flavor.as_deref());
        let details_name = card
            .details
            .as_ref()
            .and_then(|d| d.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let top_name = card
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        // Prefer canonical Scryfall name in `details.name` when printing hints are present;
        // when printing hints are absent, prefer `details.flavor_name` so alternate printings
        // resolve directly to the reskin.
        let raw_name = if set_code.is_none() || collector_number.is_none() {
            details_flavor.or(details_name).or(top_name).unwrap_or("")
        } else {
            details_name.or(details_flavor).or(top_name).unwrap_or("")
        };
        if raw_name.is_empty() {
            continue;
        }
        let tags = sanitize_tags(card.tags.as_deref());
        let key = (
            raw_name.to_ascii_lowercase(),
            set_code,
            collector_number,
            tags,
        );
        let entry = merged
            .entry(key)
            .or_insert_with(|| (raw_name.to_owned(), 0));
        entry.1 = entry.1.saturating_add(1).min(99);
    }

    let mut lines = Vec::with_capacity(merged.len());
    for ((_, set_code, collector_number, tags), (display_name, qty)) in merged {
        let mut line = format!("{qty} {display_name}");
        match (set_code, collector_number) {
            (Some(set), Some(cn)) => {
                line.push_str(&format!(" ({set}) {cn}"));
            }
            (Some(set), None) => {
                line.push_str(&format!(" ({set})"));
            }
            _ => {}
        }
        if !tags.is_empty() {
            line.push_str(&format!(" [{}]", tags.join(", ")));
        }
        lines.push(line);
    }
    lines
}

/// Parse a Cube Cobra `/cube/api/cubeJSON/{id}` response into canonical Spellwake cube text.
///
/// # Errors
/// Returns [`CubeLinkError::InvalidPayload`] if the JSON is malformed or contains no cards.
pub fn parse_cubecobra_json(bytes: &[u8]) -> Result<ResolvedCubeLink, CubeLinkError> {
    let payload: CubeCobraPayload =
        serde_json::from_slice(bytes).map_err(|_| CubeLinkError::InvalidPayload)?;
    let Some(cards) = payload.cards else {
        return Err(CubeLinkError::InvalidPayload);
    };
    let main_lines = format_board_lines(&cards.mainboard);
    let considering_lines = format_board_lines(&cards.maybeboard);
    if main_lines.is_empty() && considering_lines.is_empty() {
        return Err(CubeLinkError::InvalidPayload);
    }

    let mut blocks: Vec<String> = Vec::new();
    if !main_lines.is_empty() {
        let mut block = Vec::with_capacity(main_lines.len() + 1);
        block.push("Main".to_owned());
        block.extend(main_lines);
        blocks.push(block.join("\n"));
    }
    if !considering_lines.is_empty() {
        let mut block = Vec::with_capacity(considering_lines.len() + 1);
        block.push("Considering".to_owned());
        block.extend(considering_lines);
        blocks.push(block.join("\n"));
    }

    Ok(ResolvedCubeLink {
        provider: CubeLinkProvider::Cubecobra,
        name: sanitize_cube_name(payload.name.as_deref()),
        text: blocks.join("\n\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cubecobra_links_strictly() {
        assert_eq!(
            CubeLinkSource::parse(
                "https://cubecobra.com/cube/list/5b73c9bb-4928-4d6a-9580-30d5a718d925"
            )
            .unwrap(),
            CubeLinkSource::Cubecobra {
                cube_id: "5b73c9bb-4928-4d6a-9580-30d5a718d925".to_owned()
            }
        );
        assert_eq!(
            CubeLinkSource::parse("  https://www.cubecobra.com/c/modovintage/  ").unwrap(),
            CubeLinkSource::Cubecobra {
                cube_id: "modovintage".to_owned()
            }
        );
        assert_eq!(
            CubeLinkSource::parse("https://cubecobra.com/cube/overview/modovintage?view=spoiler")
                .unwrap(),
            CubeLinkSource::Cubecobra {
                cube_id: "modovintage".to_owned()
            }
        );
        assert_eq!(
            CubeLinkSource::parse("https://cubecobra.com/cube/playtest/My_Cube-1").unwrap(),
            CubeLinkSource::Cubecobra {
                cube_id: "My_Cube-1".to_owned()
            }
        );

        for rejected in [
            "",
            "http://cubecobra.com/c/modovintage",
            "https://user:pass@cubecobra.com/c/modovintage",
            "https://cubecobra.com:8443/c/modovintage",
            "https://cubecobra.com/cube/list/modovintage/extra",
            "https://cubecobra.com/cube/api/cubeJSON/modovintage",
            "https://cubecobra.com/user/view/someone",
            "https://moxfield.com/decks/abc123",
            "https://example.com/c/modovintage",
        ] {
            assert_eq!(
                CubeLinkSource::parse(rejected),
                Err(CubeLinkError::UnsupportedUrl),
                "expected {rejected:?} to be rejected"
            );
        }
    }

    #[test]
    fn parses_cubecobra_json_with_printings_tags_duplicates_and_maybeboard() {
        let payload = br#"{
            "name": "Foundations Student Cube",
            "cards": {
                "mainboard": [
                    {
                        "name": "Healer's Hawk",
                        "collector_number": "142",
                        "tags": ["lifegain", "flyers"],
                        "details": { "name": "Healer's Hawk", "set": "fdn", "collector_number": "142" }
                    },
                    {
                        "name": "Healer's Hawk",
                        "collector_number": "142",
                        "tags": ["flyers", "lifegain"],
                        "details": { "name": "Healer's Hawk", "set": "fdn", "collector_number": "142" }
                    },
                    {
                        "name": "Custom Nickname",
                        "tags": [],
                        "details": { "name": "Lightning Bolt", "set": "sta", "collector_number": "105" }
                    }
                ],
                "maybeboard": [
                    {
                        "name": "Time Vault",
                        "tags": ["combo"],
                        "details": { "name": "Time Vault", "set": "vma", "collector_number": "287" }
                    }
                ]
            }
        }"#;

        let resolved = parse_cubecobra_json(payload).unwrap();
        assert_eq!(resolved.provider, CubeLinkProvider::Cubecobra);
        assert_eq!(resolved.name.as_deref(), Some("Foundations Student Cube"));
        assert_eq!(
            resolved.text,
            "Main\n2 Healer's Hawk (FDN) 142 [flyers, lifegain]\n1 Lightning Bolt (STA) 105\n\nConsidering\n1 Time Vault (VMA) 287 [combo]"
        );
    }

    #[test]
    fn preserves_alternate_flavor_name_when_cubecobra_printing_hint_is_missing() {
        let payload = br#"{
            "name": "Reskin Cube",
            "cards": {
                "mainboard": [
                    {
                        "name": "Stay with Me",
                        "tags": [],
                        "details": {
                            "name": "Rhystic Study",
                            "flavor_name": "Stay with Me"
                        }
                    },
                    {
                        "name": "Godzilla, King of the Monsters",
                        "tags": [],
                        "details": {
                            "name": "Zilortha, Strength Incarnate",
                            "flavor_name": "Godzilla, King of the Monsters",
                            "set": "iko",
                            "collector_number": "375"
                        }
                    },
                    {
                        "name": "Lucy Westenra",
                        "tags": [],
                        "details": {
                            "name": "Innocent Traveler // Malicious Invader",
                            "card_faces": [
                                { "name": "Innocent Traveler", "flavor_name": "Lucy Westenra" },
                                { "name": "Malicious Invader", "flavor_name": "Lucy, Arisen Vampire" }
                            ]
                        }
                    }
                ],
                "maybeboard": []
            }
        }"#;
        let resolved = parse_cubecobra_json(payload).unwrap();
        assert_eq!(
            resolved.text,
            "Main\n1 Lucy Westenra // Lucy, Arisen Vampire\n1 Stay with Me\n1 Zilortha, Strength Incarnate (IKO) 375"
        );
    }
}
