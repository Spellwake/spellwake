//! Automated Canadian Highlander points-list synchronization, fail-closed validation,
//! deterministic manifest hashing, and revision diffing.
//!
//! Unlike Commander Game Changers (ingested directly from Scryfall bulk Oracle data),
//! Canadian Highlander points are published by the CanLander Council on a periodic cadence.
//! This module parses structured JSON or canonical text/markdown point lists, rejects
//! truncated or malformed upstream payloads before touching Postgres, and computes an
//! exact diff against the active revision so scheduled syncs remain strictly idempotent.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Canonical public Canadian Highlander points source URL.
pub const DEFAULT_CANLANDER_POINTS_SOURCE_URL: &str =
    "https://www.canadianhighlander.ca/points-list/";

/// Recommended automated check interval in days (daily check before `ai_system_pool`, 35-day max staleness alert).
pub const DEFAULT_CANLANDER_SYNC_INTERVAL_DAYS: u32 = 1;
pub const MAX_CANLANDER_STALENESS_DAYS: u32 = 35;

/// Minimum pointed-card count required for an automated sync payload to be accepted.
/// Guards against truncated feeds, Cloudflare error pages, or broken HTML parses.
pub const MIN_CANLANDER_POINTED_CARDS: usize = 20;

/// Core anchor cards that must be present with positive points in any genuine CanLander
/// list unless an operator explicitly approves a council-override payload.
pub const CANLANDER_SANITY_ANCHORS: &[&str] = &["black lotus", "ancestral recall", "time walk"];

/// Single pointed card entry in a Canadian Highlander manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanlanderPointEntry {
    pub card_name: String,
    pub normalized_name: String,
    pub points: u8,
}

/// Validated, deterministic Canadian Highlander points manifest ready for revision publication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanlanderPointsManifest {
    pub source_url: String,
    pub fetched_at_rfc3339: String,
    pub content_digest: String,
    pub entries: Vec<CanlanderPointEntry>,
}

/// Entry-level change between two CanLander points manifests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanlanderPointChange {
    pub card_name: String,
    pub previous_points: u8,
    pub next_points: u8,
}

/// Idempotent diff between the currently active revision and a newly fetched manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanlanderPointsDiff {
    pub previous_digest: Option<String>,
    pub next_digest: String,
    pub added: Vec<CanlanderPointEntry>,
    pub removed: Vec<CanlanderPointEntry>,
    pub changed: Vec<CanlanderPointChange>,
}

impl CanlanderPointsDiff {
    /// Returns true when the synced manifest matches the active revision bit-for-bit.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

/// Typed validation and parse failures for CanLander points synchronization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanlanderSyncError {
    MalformedPayload(String),
    InvalidPointsValue { card_name: String, points: i64 },
    DuplicateCard { normalized_name: String },
    TooFewPointedCards { found: usize, minimum: usize },
    MissingSanityAnchor { card_name: String },
    InvalidMetadata(String),
}

impl std::fmt::Display for CanlanderSyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MalformedPayload(msg) => write!(f, "malformed canlander payload: {msg}"),
            Self::InvalidPointsValue { card_name, points } => {
                write!(
                    f,
                    "invalid canlander points value {points} for '{card_name}' (must be 1..=10)"
                )
            }
            Self::DuplicateCard { normalized_name } => {
                write!(
                    f,
                    "duplicate card '{normalized_name}' in canlander points list"
                )
            }
            Self::TooFewPointedCards { found, minimum } => {
                write!(
                    f,
                    "canlander payload has only {found} pointed cards (minimum required: {minimum})"
                )
            }
            Self::MissingSanityAnchor { card_name } => {
                write!(
                    f,
                    "canlander sanity anchor '{card_name}' missing from synced payload"
                )
            }
            Self::InvalidMetadata(msg) => write!(f, "invalid canlander sync metadata: {msg}"),
        }
    }
}

impl std::error::Error for CanlanderSyncError {}

/// Normalize a Magic card name for case- and apostrophe-insensitive matching while preserving `//`.
#[must_use]
pub fn normalize_canlander_card_name(raw: &str) -> String {
    raw.trim()
        .replace(['\u{2019}', '\u{2018}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Parse a JSON Canadian Highlander points payload.
///
/// Accepts either:
/// - `{ "entries": [{ "name": "Black Lotus", "points": 7 }, ...] }`
/// - `{ "cards": { "Black Lotus": 7, ... } }`
/// - `[{ "name": "Black Lotus", "points": 7 }, ...]`
pub fn parse_canlander_points_json(raw: &str) -> Result<Vec<(String, i64)>, CanlanderSyncError> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|err| CanlanderSyncError::MalformedPayload(err.to_string()))?;

    let mut parsed = Vec::new();
    match value {
        serde_json::Value::Array(items) => {
            parse_json_entry_array(&items, &mut parsed)?;
        }
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::Array(items)) =
                map.get("entries").or_else(|| map.get("points"))
            {
                parse_json_entry_array(items, &mut parsed)?;
            } else if let Some(serde_json::Value::Object(cards)) = map.get("cards") {
                for (name, pts) in cards {
                    let points = pts.as_i64().ok_or_else(|| {
                        CanlanderSyncError::MalformedPayload(format!(
                            "card '{name}' has non-integer points"
                        ))
                    })?;
                    parsed.push((name.clone(), points));
                }
            } else {
                return Err(CanlanderSyncError::MalformedPayload(
                    "expected top-level array or object with 'entries'/'points'/'cards'".to_owned(),
                ));
            }
        }
        _ => {
            return Err(CanlanderSyncError::MalformedPayload(
                "expected JSON array or object".to_owned(),
            ));
        }
    }
    Ok(parsed)
}

fn parse_json_entry_array(
    items: &[serde_json::Value],
    out: &mut Vec<(String, i64)>,
) -> Result<(), CanlanderSyncError> {
    for item in items {
        let obj = item.as_object().ok_or_else(|| {
            CanlanderSyncError::MalformedPayload("array entry must be an object".to_owned())
        })?;
        let name = obj
            .get("name")
            .or_else(|| obj.get("cardName"))
            .or_else(|| obj.get("card_name"))
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                CanlanderSyncError::MalformedPayload("entry missing string 'name'".to_owned())
            })?;
        let points = obj
            .get("points")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(|| {
                CanlanderSyncError::MalformedPayload(format!(
                    "entry '{name}' missing integer 'points'"
                ))
            })?;
        out.push((name.to_owned(), points));
    }
    Ok(())
}

/// Parse a markdown/plain-text Canadian Highlander points list.
///
/// Supports both section headers (`## 7 Points`, `10 points:`) followed by card lines
/// and inline notations (`- Black Lotus (7)`, `Black Lotus - 7`, `Black Lotus: 7`).
pub fn parse_canlander_points_text(raw: &str) -> Result<Vec<(String, i64)>, CanlanderSyncError> {
    let mut table_parsed = Vec::new();
    let mut parsed = Vec::new();
    let mut current_section_points: Option<i64> = None;

    for raw_line in raw.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }

        // Check section heading like "## 7 Points", "7 Points:", "1 Point"
        let heading = trimmed.trim_start_matches('#').trim().trim_end_matches(':');
        if let Some(section_pts) = parse_section_points_header(heading) {
            current_section_points = Some(section_pts);
            continue;
        }

        // Skip markdown headings that are not point buckets.
        if trimmed.starts_with('#') {
            continue;
        }

        let line = trimmed.trim_start_matches(['-', '*', '•']).trim();
        if line.is_empty() {
            continue;
        }

        if let Some((name, pts)) = parse_tab_table_points_line(line) {
            table_parsed.push((name.clone(), pts));
            parsed.push((name, pts));
        } else if let Some((name, pts)) = parse_inline_points_line(line) {
            parsed.push((name, pts));
        } else if let Some(section_pts) = current_section_points {
            parsed.push((line.to_owned(), section_pts));
        }
    }

    if table_parsed.len() >= MIN_CANLANDER_POINTED_CARDS {
        return Ok(table_parsed);
    }

    if parsed.is_empty() {
        return Err(CanlanderSyncError::MalformedPayload(
            "no pointed cards parsed from text payload".to_owned(),
        ));
    }
    Ok(parsed)
}

fn parse_tab_table_points_line(line: &str) -> Option<(String, i64)> {
    if !line.contains('\t') {
        return None;
    }
    let cells: Vec<&str> = line
        .split('\t')
        .map(str::trim)
        .filter(|cell| !cell.is_empty())
        .collect();
    if cells.len() < 2 {
        return None;
    }
    let pts = cells[1].parse::<i64>().ok()?;
    let name = cells[0].trim();
    if name.is_empty() {
        return None;
    }
    Some((name.to_owned(), pts))
}

fn parse_section_points_header(heading: &str) -> Option<i64> {
    let lower = heading.to_ascii_lowercase();
    let mut parts = lower.split_whitespace();
    let first = parts.next()?;
    let second = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if second != "point" && second != "points" && second != "pt" && second != "pts" {
        return None;
    }
    first.parse::<i64>().ok()
}

fn parse_inline_points_line(line: &str) -> Option<(String, i64)> {
    // Form 1: "Black Lotus (7)" or "Black Lotus (7 pts)"
    if let Some(open) = line.rfind('(')
        && line.ends_with(')')
    {
        let inner = line[open + 1..line.len() - 1].trim();
        let num_token = inner.split_whitespace().next()?;
        if let Ok(pts) = num_token.parse::<i64>() {
            let name = line[..open].trim();
            if !name.is_empty() {
                return Some((name.to_owned(), pts));
            }
        }
    }

    // Form 2: "Black Lotus - 7" or "Black Lotus: 7" / "Black Lotus:7" or "Black Lotus, 7"
    for sep in [" - ", ":", ","] {
        if let Some((left, right)) = line.rsplit_once(sep)
            && let Some(num_token) = right.split_whitespace().next()
            && let Ok(pts) = num_token.parse::<i64>()
        {
            let name = left.trim();
            if !name.is_empty() {
                return Some((name.to_owned(), pts));
            }
        }
    }
    None
}

/// Validate raw `(card_name, points)` rows fail-closed and build a deterministic manifest.
pub fn build_validated_canlander_manifest(
    raw_entries: &[(String, i64)],
    source_url: &str,
    fetched_at_rfc3339: &str,
    require_sanity_anchors: bool,
) -> Result<CanlanderPointsManifest, CanlanderSyncError> {
    if source_url.trim().is_empty() || fetched_at_rfc3339.trim().is_empty() {
        return Err(CanlanderSyncError::InvalidMetadata(
            "source_url and fetched_at_rfc3339 must be non-empty".to_owned(),
        ));
    }

    let mut seen = BTreeSet::new();
    let mut entries = Vec::with_capacity(raw_entries.len());

    for (raw_name, raw_points) in raw_entries {
        let display_name = raw_name
            .trim()
            .replace(['\u{2019}', '\u{2018}'], "'")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if display_name.is_empty() {
            return Err(CanlanderSyncError::MalformedPayload(
                "empty card name in canlander list".to_owned(),
            ));
        }
        if !(1..=10).contains(raw_points) {
            return Err(CanlanderSyncError::InvalidPointsValue {
                card_name: display_name,
                points: *raw_points,
            });
        }
        let normalized_name = normalize_canlander_card_name(&display_name);
        if !seen.insert(normalized_name.clone()) {
            return Err(CanlanderSyncError::DuplicateCard { normalized_name });
        }
        let points =
            u8::try_from(*raw_points).map_err(|_| CanlanderSyncError::InvalidPointsValue {
                card_name: display_name.clone(),
                points: *raw_points,
            })?;
        entries.push(CanlanderPointEntry {
            card_name: display_name,
            normalized_name,
            points,
        });
    }

    if entries.len() < MIN_CANLANDER_POINTED_CARDS {
        return Err(CanlanderSyncError::TooFewPointedCards {
            found: entries.len(),
            minimum: MIN_CANLANDER_POINTED_CARDS,
        });
    }

    if require_sanity_anchors {
        for &anchor in CANLANDER_SANITY_ANCHORS {
            if !seen.contains(anchor) {
                return Err(CanlanderSyncError::MissingSanityAnchor {
                    card_name: anchor.to_owned(),
                });
            }
        }
    }

    entries.sort_by(|a, b| a.normalized_name.cmp(&b.normalized_name));

    let mut hasher = Sha256::new();
    hasher.update(b"spellwake-canlander-points-v1\n");
    for entry in &entries {
        hasher.update(entry.normalized_name.as_bytes());
        hasher.update(b"\t");
        hasher.update(entry.points.to_string().as_bytes());
        hasher.update(b"\n");
    }
    let raw_digest = hasher.finalize();
    let mut hex_digest = String::with_capacity(64);
    for byte in raw_digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex_digest, "{byte:02x}");
    }
    let digest = format!("sha256:{hex_digest}");

    Ok(CanlanderPointsManifest {
        source_url: source_url.trim().to_owned(),
        fetched_at_rfc3339: fetched_at_rfc3339.trim().to_owned(),
        content_digest: digest,
        entries,
    })
}

/// Compute a deterministic diff between an optional prior manifest and a newly synced manifest.
#[must_use]
pub fn diff_canlander_manifests(
    previous: Option<&CanlanderPointsManifest>,
    next: &CanlanderPointsManifest,
) -> CanlanderPointsDiff {
    let prev_map: BTreeMap<&str, &CanlanderPointEntry> = previous
        .map(|m| {
            m.entries
                .iter()
                .map(|e| (e.normalized_name.as_str(), e))
                .collect()
        })
        .unwrap_or_default();
    let next_map: BTreeMap<&str, &CanlanderPointEntry> = next
        .entries
        .iter()
        .map(|e| (e.normalized_name.as_str(), e))
        .collect();

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();

    for (key, next_entry) in &next_map {
        match prev_map.get(key) {
            None => added.push((*next_entry).clone()),
            Some(prev_entry) if prev_entry.points != next_entry.points => {
                changed.push(CanlanderPointChange {
                    card_name: next_entry.card_name.clone(),
                    previous_points: prev_entry.points,
                    next_points: next_entry.points,
                });
            }
            Some(_) => {}
        }
    }

    for (key, prev_entry) in &prev_map {
        if !next_map.contains_key(key) {
            removed.push((*prev_entry).clone());
        }
    }

    CanlanderPointsDiff {
        previous_digest: previous.map(|m| m.content_digest.clone()),
        next_digest: next.content_digest.clone(),
        added,
        removed,
        changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_20_card_text() -> String {
        [
            "## 7 Points",
            "- Black Lotus",
            "- Ancestral Recall",
            "- Time Walk",
            "## 6 Points",
            "- Thassa\u{2019}s Oracle",
            "## 5 Points",
            "- Flash",
            "- Time Vault",
            "## 4 Points",
            "- Demonic Tutor",
            "- Sol Ring",
            "- Mana Crypt",
            "## 3 Points",
            "- Mox Sapphire",
            "- Mox Jet",
            "- Mox Ruby",
            "- Mox Pearl",
            "- Mox Emerald",
            "- Tolarian Academy",
            "## 2 Points",
            "- Tinkering Example (2)",
            "- Vampiric Tutor",
            "- Yawgmoth's Will",
            "## 1 Point",
            "- Fire // Ice",
            "- Strip Mine",
        ]
        .join("\n")
    }

    #[test]
    fn parses_text_and_json_produces_identical_digest_and_diffs_changes() {
        let text_rows = parse_canlander_points_text(&sample_20_card_text()).expect("parse text");
        let manifest_a = build_validated_canlander_manifest(
            &text_rows,
            DEFAULT_CANLANDER_POINTS_SOURCE_URL,
            "2026-11-28T00:00:00Z",
            true,
        )
        .expect("manifest a");

        // Reversed order JSON payload should produce the exact same sha256 digest.
        let reversed_json = serde_json::to_string(
            &text_rows
                .iter()
                .rev()
                .map(|(name, points)| serde_json::json!({ "name": name, "points": points }))
                .collect::<Vec<_>>(),
        )
        .expect("serialize json");
        let json_rows = parse_canlander_points_json(&reversed_json).expect("parse json");
        let manifest_b = build_validated_canlander_manifest(
            &json_rows,
            DEFAULT_CANLANDER_POINTS_SOURCE_URL,
            "2026-11-29T00:00:00Z",
            true,
        )
        .expect("manifest b");

        assert_eq!(manifest_a.content_digest, manifest_b.content_digest);
        assert!(manifest_a.content_digest.starts_with("sha256:"));
        assert!(diff_canlander_manifests(Some(&manifest_a), &manifest_b).is_empty());

        // Verify split card and curly-apostrophe normalization.
        assert!(
            manifest_a
                .entries
                .iter()
                .any(|e| e.normalized_name == "thassa's oracle" && e.points == 6)
        );
        assert!(
            manifest_a
                .entries
                .iter()
                .any(|e| e.normalized_name == "fire // ice" && e.points == 1)
        );

        // Mutate one point value and add one card -> exact diff reported.
        let mut updated_rows = text_rows;
        for row in &mut updated_rows {
            if row.0 == "Flash" {
                row.1 = 6;
            }
        }
        updated_rows.push(("Mana Drain".to_owned(), 1));
        let manifest_c = build_validated_canlander_manifest(
            &updated_rows,
            DEFAULT_CANLANDER_POINTS_SOURCE_URL,
            "2026-12-01T00:00:00Z",
            true,
        )
        .expect("manifest c");

        let diff = diff_canlander_manifests(Some(&manifest_a), &manifest_c);
        assert!(!diff.is_empty());
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].normalized_name, "mana drain");
        assert_eq!(diff.changed.len(), 1);
        assert_eq!(diff.changed[0].previous_points, 5);
        assert_eq!(diff.changed[0].next_points, 6);
        assert!(diff.removed.is_empty());
    }

    #[test]
    fn fail_closed_rejects_truncated_duplicate_out_of_range_and_missing_anchors() {
        // Truncated list rejected.
        let short = vec![("Black Lotus".to_owned(), 7)];
        assert!(matches!(
            build_validated_canlander_manifest(
                &short,
                DEFAULT_CANLANDER_POINTS_SOURCE_URL,
                "2026-11-28T00:00:00Z",
                true
            ),
            Err(CanlanderSyncError::TooFewPointedCards { .. })
        ));

        // Out-of-range point value rejected.
        let mut bad_pts = parse_canlander_points_text(&sample_20_card_text()).expect("parse");
        bad_pts[0].1 = 11;
        assert!(matches!(
            build_validated_canlander_manifest(
                &bad_pts,
                DEFAULT_CANLANDER_POINTS_SOURCE_URL,
                "2026-11-28T00:00:00Z",
                true
            ),
            Err(CanlanderSyncError::InvalidPointsValue { .. })
        ));

        // Duplicate card (case/apostrophe collision) rejected.
        let mut dup = parse_canlander_points_text(&sample_20_card_text()).expect("parse");
        dup.push(("THASSA'S ORACLE".to_owned(), 6));
        assert!(matches!(
            build_validated_canlander_manifest(
                &dup,
                DEFAULT_CANLANDER_POINTS_SOURCE_URL,
                "2026-11-28T00:00:00Z",
                true
            ),
            Err(CanlanderSyncError::DuplicateCard { .. })
        ));

        // Missing sanity anchor rejected.
        let mut no_lotus = parse_canlander_points_text(&sample_20_card_text()).expect("parse");
        no_lotus.retain(|(name, _)| name != "Black Lotus");
        no_lotus.push(("Extra Card".to_owned(), 1));
        assert!(matches!(
            build_validated_canlander_manifest(
                &no_lotus,
                DEFAULT_CANLANDER_POINTS_SOURCE_URL,
                "2026-11-28T00:00:00Z",
                true
            ),
            Err(CanlanderSyncError::MissingSanityAnchor { .. })
        ));
    }
}
