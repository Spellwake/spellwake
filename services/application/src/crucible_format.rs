//! Spellwake **Crucible** rotating format manifest, time-driven quarterly rotation queue,
//! legality derivation, and hand-curated starter deck loader.
//!
//! Single source of truth lives in the repository at `formats/crucible/manifest.json` and
//! `formats/crucible/decks/*.json`. Seasons are aligned to Spellwake's UTC calendar quarters
//! (Jan 1, Apr 1, Jul 1, Oct 1) and automatically activate once `effectiveAt <= now` for any
//! finalized (`status != "to_be_announced"`) season.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spellwake_content::Legality;
use std::collections::BTreeSet;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};

const EMBEDDED_MANIFEST_JSON: &str = include_str!("../../../formats/crucible/manifest.json");

const EMBEDDED_DECK_FILES: &[(&str, &str)] = &[
    (
        "decks/mono-black-devotion.json",
        include_str!("../../../formats/crucible/decks/mono-black-devotion.json"),
    ),
    (
        "decks/merfolk-devotion.json",
        include_str!("../../../formats/crucible/decks/merfolk-devotion.json"),
    ),
    (
        "decks/nykthos-elves.json",
        include_str!("../../../formats/crucible/decks/nykthos-elves.json"),
    ),
    (
        "decks/mono-red-devotion.json",
        include_str!("../../../formats/crucible/decks/mono-red-devotion.json"),
    ),
    (
        "decks/boros-heroic-burn.json",
        include_str!("../../../formats/crucible/decks/boros-heroic-burn.json"),
    ),
    (
        "decks/boros-giants-titans.json",
        include_str!("../../../formats/crucible/decks/boros-giants-titans.json"),
    ),
    (
        "decks/dimir-faeries.json",
        include_str!("../../../formats/crucible/decks/dimir-faeries.json"),
    ),
    (
        "decks/doran-guard.json",
        include_str!("../../../formats/crucible/decks/doran-guard.json"),
    ),
    (
        "decks/kithkin-heights.json",
        include_str!("../../../formats/crucible/decks/kithkin-heights.json"),
    ),
    (
        "decks/quillspike.json",
        include_str!("../../../formats/crucible/decks/quillspike.json"),
    ),
    (
        "decks/constellation.json",
        include_str!("../../../formats/crucible/decks/constellation.json"),
    ),
    (
        "decks/azorius-control.json",
        include_str!("../../../formats/crucible/decks/azorius-control.json"),
    ),
    (
        "decks/cloud-patrol.json",
        include_str!("../../../formats/crucible/decks/cloud-patrol.json"),
    ),
    (
        "decks/moonlit-marsh.json",
        include_str!("../../../formats/crucible/decks/moonlit-marsh.json"),
    ),
    (
        "decks/ember-feast.json",
        include_str!("../../../formats/crucible/decks/ember-feast.json"),
    ),
    (
        "decks/wild-trail.json",
        include_str!("../../../formats/crucible/decks/wild-trail.json"),
    ),
    (
        "decks/sunlit-auras.json",
        include_str!("../../../formats/crucible/decks/sunlit-auras.json"),
    ),
    (
        "decks/dawn-and-dusk.json",
        include_str!("../../../formats/crucible/decks/dawn-and-dusk.json"),
    ),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleDeckRules {
    pub min_main: u32,
    pub max_sideboard: u32,
    pub max_copies: u32,
    pub starting_life: u32,
    pub match_structure: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleRotationPolicy {
    pub cadence: String,
    pub quarter_alignment: String,
    pub block_lifespan_seasons: u32,
    pub core_set_lifespan_seasons: u32,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleSetRef {
    pub code: String,
    pub name: String,
    pub released_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleBlock {
    pub slot: String,
    pub name: String,
    pub era: String,
    pub rotates_out_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotates_out_at: Option<DateTime<Utc>>,
    pub sets: Vec<CrucibleSetRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleBanEntry {
    pub card_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printing_id: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleBanlist {
    pub revision: String,
    pub effective_at: String,
    pub entries: Vec<CrucibleBanEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleWatchlistEntry {
    pub card_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printing_id: Option<String>,
    pub priority: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleWatchlist {
    pub revision: String,
    pub effective_at: String,
    #[serde(default)]
    pub entries: Vec<CrucibleWatchlistEntry>,
}

/// A new quarter sharing its predecessor's card pool and live rulings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleSeasonContinuation {
    pub season_id: String,
    pub season_label: String,
    pub effective_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleSeasonEntry {
    pub season_id: String,
    pub season_label: String,
    pub effective_at: String,
    pub ends_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<CrucibleSeasonContinuation>,
    pub status: String,
    pub blocks: Vec<CrucibleBlock>,
    pub banlist: CrucibleBanlist,
    #[serde(default)]
    pub watchlist: CrucibleWatchlist,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleWeeklyEvent {
    pub slot_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format_key: Option<String>,
    pub day: String,
    pub time_et: String,
    pub regional_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleAnnouncement {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printing_id: Option<String>,
    pub published_at: String,
    pub title: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleCuratedDeckMeta {
    pub r#ref: String,
    pub name: String,
    pub archetype: String,
    pub colors: Vec<String>,
    pub tier: String,
    pub summary: String,
    pub file: String,
}

/// Authored manifest stored in `formats/crucible/manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleSourceManifest {
    pub schema: String,
    pub format_key: String,
    pub name: String,
    pub tagline: String,
    pub deck_rules: CrucibleDeckRules,
    pub rotation_policy: CrucibleRotationPolicy,
    pub seasons: Vec<CrucibleSeasonEntry>,
    pub weekly_events: Vec<CrucibleWeeklyEvent>,
    pub announcements: Vec<CrucibleAnnouncement>,
    #[serde(default)]
    pub curated_decks: Vec<CrucibleCuratedDeckMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleActiveRotation {
    pub cadence: String,
    pub quarter_alignment: String,
    pub block_lifespan_seasons: u32,
    pub core_set_lifespan_seasons: u32,
    pub season_id: String,
    pub season_label: String,
    pub effective_at: String,
    pub next_rotation_at: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CruciblePreliminaryBanlist {
    pub revision: String,
    pub effective_at: String,
    pub entries: Vec<CrucibleBanEntry>,
    pub added_bans: Vec<CrucibleBanEntry>,
    pub removed_bans: Vec<CrucibleBanEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CruciblePreliminaryWatchlist {
    pub revision: String,
    pub effective_at: String,
    pub entries: Vec<CrucibleWatchlistEntry>,
    pub added_watchlist: Vec<CrucibleWatchlistEntry>,
    pub removed_watchlist: Vec<CrucibleWatchlistEntry>,
}

/// One queued upcoming quarter with computed block/set/ban/watchlist diffs against the prior season.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleQueuedRotation {
    pub season_id: String,
    pub season_label: String,
    pub effective_at: String,
    pub ends_at: String,
    pub status: String,
    pub rotating_out_blocks: Vec<CrucibleBlock>,
    pub rotating_out_set_codes: Vec<String>,
    pub staying_blocks: Vec<CrucibleBlock>,
    pub staying_set_codes: Vec<String>,
    pub incoming_blocks: Vec<CrucibleBlock>,
    pub incoming_set_codes: Vec<String>,
    pub preliminary_banlist: CruciblePreliminaryBanlist,
    pub preliminary_watchlist: CruciblePreliminaryWatchlist,
    pub notes: String,
}

/// Only these fields from a scheduled tournament may cross the public boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleEvent {
    pub starts_at: DateTime<Utc>,
    pub state: CrucibleEventState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_mix: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrucibleEventState {
    Scheduled,
    Open,
}

/// Public API response payload served by `GET /v1/formats/crucible`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CruciblePublicManifest {
    pub schema: String,
    pub format_key: String,
    pub name: String,
    pub tagline: String,
    pub deck_rules: CrucibleDeckRules,
    pub rotation: CrucibleActiveRotation,
    pub active_blocks: Vec<CrucibleBlock>,
    pub active_set_codes: Vec<String>,
    pub banlist: CrucibleBanlist,
    pub watchlist: CrucibleWatchlist,
    pub rotation_queue: Vec<CrucibleQueuedRotation>,
    /// Null when the calendar is unavailable, empty when there are no events.
    pub upcoming_events: Option<Vec<CrucibleEvent>>,
    pub weekly_events: Vec<CrucibleWeeklyEvent>,
    pub announcements: Vec<CrucibleAnnouncement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleDeckCard {
    pub name: String,
    pub quantity: u16,
    pub section: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrucibleCuratedDeckFile {
    pub source_deck_ref: String,
    pub name: String,
    pub tier: String,
    pub archetype_tags: Vec<String>,
    pub cards: Vec<CrucibleDeckCard>,
}

/// Normalize a card name for case-insensitive / curly-apostrophe banlist comparison.
#[must_use]
pub fn normalize_crucible_card_name(name: &str) -> String {
    name.trim().replace('’', "'").to_ascii_lowercase()
}

/// Snapshot shipped with the binary for installations without a runtime manifest.
#[must_use]
pub fn source_manifest() -> &'static CrucibleSourceManifest {
    static MANIFEST: OnceLock<CrucibleSourceManifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        serde_json::from_str(EMBEDDED_MANIFEST_JSON)
            .expect("embedded formats/crucible/manifest.json must be valid JSON")
    })
}

fn parse_utc(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

// The local launcher supplies a fixed path. Never derive it from a request or
// from the process working directory. Keep API and catalogue resolution in sync.
fn read_manifest(path: &std::path::Path) -> std::io::Result<CrucibleSourceManifest> {
    let source: CrucibleSourceManifest = serde_json::from_slice(&std::fs::read(path)?)?;
    if source.format_key != "crucible"
        || source.schema != source_manifest().schema
        || source.seasons.is_empty()
        || source.seasons.iter().any(|season| {
            !matches!(
                (parse_utc(&season.effective_at), parse_utc(&season.ends_at)),
                (Some(start), Some(end)) if start < end && season.continuation.as_ref().is_none_or(|next| {
                    parse_utc(&next.effective_at).is_some_and(|at| start < at && at < end)
                })
            )
        })
        || source
            .seasons
            .windows(2)
            .any(|pair| parse_utc(&pair[0].effective_at) >= parse_utc(&pair[1].effective_at))
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid Crucible manifest or season schedule",
        ));
    }
    Ok(source)
}

/// One published (`publish_at <= now`) scheduled Crucible release fetched from Postgres
/// `app.read_published_crucible_releases()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CruciblePublishedReleaseOverlay {
    pub release_key: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printing_id: Option<String>,
    pub publish_at: String,
    pub effective_at: String,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CrucibleBanUpdatePayload {
    #[serde(default)]
    season_id: Option<String>,
    #[serde(default)]
    add_bans: Vec<CrucibleBanEntry>,
    #[serde(default)]
    remove_bans: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CrucibleWatchlistUpdatePayload {
    #[serde(default)]
    season_id: Option<String>,
    #[serde(default)]
    add_watchlist: Vec<CrucibleWatchlistEntry>,
    #[serde(default)]
    remove_watchlist: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CrucibleSeasonRevealPayload {
    season: CrucibleSeasonEntry,
    #[serde(default)]
    next_season_placeholder: Option<CrucibleSeasonEntry>,
}

const PUBLISHED_OVERLAY_TTL: Duration = Duration::from_secs(30);

struct PublishedOverlayCache {
    fetched_at: Option<Instant>,
    overlays: Vec<CruciblePublishedReleaseOverlay>,
}

fn overlay_cache() -> &'static RwLock<PublishedOverlayCache> {
    static CACHE: OnceLock<RwLock<PublishedOverlayCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        RwLock::new(PublishedOverlayCache {
            fetched_at: None,
            overlays: Vec::new(),
        })
    })
}

/// Drop the cached published Crucible release overlays so the next read fetches fresh DB state.
pub fn invalidate_published_overlays() {
    if let Ok(mut guard) = overlay_cache().write() {
        guard.fetched_at = None;
    }
}

/// Refresh cached published Crucible release overlays from Postgres (`read_published_crucible_releases`)
/// when `force` is `true` or the 30-second cache TTL has expired.
pub fn refresh_published_overlays(
    backend: &crate::backend::BackendClient,
    force: bool,
) -> Result<Vec<CruciblePublishedReleaseOverlay>, String> {
    if !force
        && let Ok(guard) = overlay_cache().read()
        && let Some(fetched) = guard.fetched_at
        && fetched.elapsed() < PUBLISHED_OVERLAY_TTL
    {
        return Ok(guard.overlays.clone());
    }

    let overlays = backend
        .rpc::<Vec<CruciblePublishedReleaseOverlay>>(
            "read_published_crucible_releases",
            &serde_json::json!({}),
        )
        .map_err(|err| format!("read_published_crucible_releases_failed:{err}"))?;

    if let Ok(mut guard) = overlay_cache().write() {
        guard.overlays = overlays.clone();
        guard.fetched_at = Some(Instant::now());
    }
    Ok(overlays)
}

fn cached_published_overlays() -> Vec<CruciblePublishedReleaseOverlay> {
    overlay_cache()
        .read()
        .map(|guard| guard.overlays.clone())
        .unwrap_or_default()
}

fn prepend_announcement(
    announcements: &mut Vec<CrucibleAnnouncement>,
    announcement: CrucibleAnnouncement,
) {
    announcements.retain(|existing| existing.id != announcement.id);
    announcements.push(announcement);
}

fn upsert_season(seasons: &mut Vec<CrucibleSeasonEntry>, incoming: CrucibleSeasonEntry) {
    if let Some(existing) = seasons
        .iter_mut()
        .find(|s| s.season_id == incoming.season_id)
    {
        *existing = incoming;
    } else {
        seasons.push(incoming);
    }
    seasons.sort_by(|a, b| {
        parse_utc(&a.effective_at)
            .cmp(&parse_utc(&b.effective_at))
            .then_with(|| a.season_id.cmp(&b.season_id))
    });
}

/// Merge published (`publish_at <= now`) private-DB Crucible release overlays onto `base`.
/// Embargoed overlays (`publish_at > now`) and future-dated announcements are never emitted.
#[must_use]
pub fn apply_published_overlays(
    base: &CrucibleSourceManifest,
    overlays: &[CruciblePublishedReleaseOverlay],
    now: DateTime<Utc>,
) -> CrucibleSourceManifest {
    let mut merged = base.clone();
    merged
        .announcements
        .retain(|a| parse_utc(&a.published_at).is_none_or(|published| published <= now));

    let mut due_overlays: Vec<&CruciblePublishedReleaseOverlay> = overlays
        .iter()
        .filter(|rel| parse_utc(&rel.publish_at).is_some_and(|pub_at| pub_at <= now))
        .collect();
    due_overlays.sort_by(|a, b| {
        parse_utc(&a.publish_at)
            .cmp(&parse_utc(&b.publish_at))
            .then_with(|| a.release_key.cmp(&b.release_key))
    });

    for rel in due_overlays {
        match rel.kind.as_str() {
            "season_reveal" => {
                match serde_json::from_value::<CrucibleSeasonRevealPayload>(rel.payload.clone()) {
                    Ok(reveal) => {
                        upsert_season(&mut merged.seasons, reveal.season);
                        if let Some(placeholder) = reveal.next_season_placeholder
                            && !merged
                                .seasons
                                .iter()
                                .any(|s| s.season_id == placeholder.season_id)
                        {
                            upsert_season(&mut merged.seasons, placeholder);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(
                            release_key = %rel.release_key,
                            %error,
                            "ignoring malformed Crucible season_reveal overlay payload"
                        );
                    }
                }
            }
            "ban_update" => {
                match serde_json::from_value::<CrucibleBanUpdatePayload>(rel.payload.clone()) {
                    Ok(update) => {
                        if let Some(eff_time) = parse_utc(&rel.effective_at)
                            && eff_time <= now
                        {
                            let target_idx = update
                                .season_id
                                .as_deref()
                                .and_then(|sid| season_index_by_id(&merged.seasons, sid))
                                .unwrap_or_else(|| active_season_index(&merged.seasons, eff_time));
                            if let Some(season) = merged.seasons.get_mut(target_idx) {
                                let remove_set: BTreeSet<String> = update
                                    .remove_bans
                                    .iter()
                                    .map(|name| normalize_crucible_card_name(name))
                                    .collect();
                                if !remove_set.is_empty() {
                                    season.banlist.entries.retain(|entry| {
                                        !remove_set.contains(&normalize_crucible_card_name(
                                            &entry.card_name,
                                        ))
                                    });
                                }
                                for added in update.add_bans {
                                    let norm = normalize_crucible_card_name(&added.card_name);
                                    if let Some(existing) =
                                        season.banlist.entries.iter_mut().find(|e| {
                                            normalize_crucible_card_name(&e.card_name) == norm
                                        })
                                    {
                                        *existing = added;
                                    } else {
                                        season.banlist.entries.push(added);
                                    }
                                }
                                season.banlist.revision = rel.release_key.clone();
                                season.banlist.effective_at = rel.effective_at.clone();
                            }
                        }
                    }
                    Err(error) => {
                        tracing::warn!(
                            release_key = %rel.release_key,
                            %error,
                            "ignoring malformed Crucible ban_update overlay payload"
                        );
                    }
                }
            }
            "watchlist_update" => {
                match serde_json::from_value::<CrucibleWatchlistUpdatePayload>(rel.payload.clone())
                {
                    Ok(update) => {
                        if let Some(eff_time) = parse_utc(&rel.effective_at)
                            && eff_time <= now
                        {
                            let target_idx = update
                                .season_id
                                .as_deref()
                                .and_then(|sid| season_index_by_id(&merged.seasons, sid))
                                .unwrap_or_else(|| active_season_index(&merged.seasons, eff_time));
                            if let Some(season) = merged.seasons.get_mut(target_idx) {
                                let remove_set: BTreeSet<String> = update
                                    .remove_watchlist
                                    .iter()
                                    .map(|name| normalize_crucible_card_name(name))
                                    .collect();
                                if !remove_set.is_empty() {
                                    season.watchlist.entries.retain(|entry| {
                                        !remove_set.contains(&normalize_crucible_card_name(
                                            &entry.card_name,
                                        ))
                                    });
                                }
                                for added in update.add_watchlist {
                                    let norm = normalize_crucible_card_name(&added.card_name);
                                    if let Some(existing) =
                                        season.watchlist.entries.iter_mut().find(|e| {
                                            normalize_crucible_card_name(&e.card_name) == norm
                                        })
                                    {
                                        *existing = added;
                                    } else {
                                        season.watchlist.entries.push(added);
                                    }
                                }
                                season.watchlist.revision = rel.release_key.clone();
                                season.watchlist.effective_at = rel.effective_at.clone();
                            }
                        }
                    }
                    Err(error) => {
                        tracing::warn!(
                            release_key = %rel.release_key,
                            %error,
                            "ignoring malformed Crucible watchlist_update overlay payload"
                        );
                    }
                }
            }
            _ => {}
        }

        prepend_announcement(
            &mut merged.announcements,
            CrucibleAnnouncement {
                id: rel.release_key.clone(),
                printing_id: rel.printing_id.clone(),
                published_at: rel.publish_at.clone(),
                title: rel.title.clone(),
                summary: rel.summary.clone(),
            },
        );
    }

    merged.announcements.sort_by(|a, b| {
        parse_utc(&b.published_at)
            .cmp(&parse_utc(&a.published_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    merged
}

/// Resolve the active Crucible season and computed rotation queue at `now` with published overlays.
#[must_use]
pub fn resolve_public_manifest_with_overlays(
    base: &CrucibleSourceManifest,
    overlays: &[CruciblePublishedReleaseOverlay],
    now: DateTime<Utc>,
) -> CruciblePublicManifest {
    let merged = apply_published_overlays(base, overlays, now);
    resolve_public_manifest_from(&merged, now)
}

fn current_manifest_at(now: DateTime<Utc>) -> CruciblePublicManifest {
    let overlays = cached_published_overlays();
    if let Some(path) = std::env::var_os("SPELLWAKE_CRUCIBLE_MANIFEST") {
        match read_manifest(std::path::Path::new(&path)) {
            Ok(source) => {
                return resolve_public_manifest_with_overlays(&source, &overlays, now);
            }
            Err(error) => tracing::warn!(%error, "Using the embedded Crucible schedule"),
        }
    }
    resolve_public_manifest_with_overlays(source_manifest(), &overlays, now)
}

fn block_set_codes(blocks: &[CrucibleBlock]) -> Vec<String> {
    blocks
        .iter()
        .flat_map(|b| b.sets.iter().map(|s| s.code.to_ascii_uppercase()))
        .collect()
}

fn block_identity(block: &CrucibleBlock) -> (String, Vec<String>) {
    let codes = block
        .sets
        .iter()
        .map(|s| s.code.to_ascii_uppercase())
        .collect();
    (block.name.to_ascii_lowercase(), codes)
}

fn season_index_by_id(seasons: &[CrucibleSeasonEntry], id: &str) -> Option<usize> {
    seasons.iter().position(|season| {
        season.season_id == id
            || season
                .continuation
                .as_ref()
                .is_some_and(|next| next.season_id == id)
    })
}

fn active_season_index(seasons: &[CrucibleSeasonEntry], now: DateTime<Utc>) -> usize {
    let mut chosen = 0usize;
    for (idx, season) in seasons.iter().enumerate() {
        if season.status == "to_be_announced" {
            continue;
        }
        if let Some(eff) = parse_utc(&season.effective_at)
            && eff <= now
        {
            chosen = idx;
        }
    }
    chosen
}

/// Resolve the active Crucible season and computed upcoming rotation queue at `now`.
#[must_use]
pub fn resolve_public_manifest_from(
    src: &CrucibleSourceManifest,
    now: DateTime<Utc>,
) -> CruciblePublicManifest {
    let active_idx = active_season_index(&src.seasons, now);
    let active = &src.seasons[active_idx];
    // A continuation changes the season identity without queuing a set rotation.
    let (season_id, season_label, effective_at) = match &active.continuation {
        Some(next) if parse_utc(&next.effective_at).is_some_and(|at| at <= now) => {
            (&next.season_id, &next.season_label, &next.effective_at)
        }
        _ => (
            &active.season_id,
            &active.season_label,
            &active.effective_at,
        ),
    };
    let active_set_codes = block_set_codes(&active.blocks);
    let active_banlist = active.banlist.clone();
    let active_ban_names: BTreeSet<String> = active_banlist
        .entries
        .iter()
        .map(|e| normalize_crucible_card_name(&e.card_name))
        .collect();
    let mut active_watchlist = active.watchlist.clone();
    active_watchlist
        .entries
        .retain(|e| !active_ban_names.contains(&normalize_crucible_card_name(&e.card_name)));

    let mut rotation_queue = Vec::new();
    let mut prev_blocks = &active.blocks;
    let mut prev_ban_entries = active_banlist.entries.clone();
    let mut prev_watch_entries = active_watchlist.entries.clone();
    for next_season in src.seasons.iter().skip(active_idx + 1) {
        let prev_block_ids: Vec<(String, Vec<String>)> =
            prev_blocks.iter().map(block_identity).collect();
        let next_block_ids: Vec<(String, Vec<String>)> =
            next_season.blocks.iter().map(block_identity).collect();

        let rotating_out_blocks: Vec<CrucibleBlock> = prev_blocks
            .iter()
            .filter(|b| !next_block_ids.contains(&block_identity(b)))
            .cloned()
            .collect();
        let staying_blocks: Vec<CrucibleBlock> = next_season
            .blocks
            .iter()
            .filter(|b| prev_block_ids.contains(&block_identity(b)))
            .cloned()
            .collect();
        let incoming_blocks: Vec<CrucibleBlock> = next_season
            .blocks
            .iter()
            .filter(|b| !prev_block_ids.contains(&block_identity(b)))
            .cloned()
            .collect();

        let prev_ban_names: BTreeSet<String> = prev_ban_entries
            .iter()
            .map(|e| normalize_crucible_card_name(&e.card_name))
            .collect();
        let next_ban_names: BTreeSet<String> = next_season
            .banlist
            .entries
            .iter()
            .map(|e| normalize_crucible_card_name(&e.card_name))
            .collect();

        let added_bans: Vec<CrucibleBanEntry> = next_season
            .banlist
            .entries
            .iter()
            .filter(|e| !prev_ban_names.contains(&normalize_crucible_card_name(&e.card_name)))
            .cloned()
            .collect();
        let removed_bans: Vec<CrucibleBanEntry> = prev_ban_entries
            .iter()
            .filter(|e| !next_ban_names.contains(&normalize_crucible_card_name(&e.card_name)))
            .cloned()
            .collect();

        let next_watch_entries: Vec<CrucibleWatchlistEntry> = next_season
            .watchlist
            .entries
            .iter()
            .filter(|e| !next_ban_names.contains(&normalize_crucible_card_name(&e.card_name)))
            .cloned()
            .collect();
        let prev_watch_names: BTreeSet<String> = prev_watch_entries
            .iter()
            .map(|e| normalize_crucible_card_name(&e.card_name))
            .collect();
        let next_watch_names: BTreeSet<String> = next_watch_entries
            .iter()
            .map(|e| normalize_crucible_card_name(&e.card_name))
            .collect();

        let added_watchlist: Vec<CrucibleWatchlistEntry> = next_watch_entries
            .iter()
            .filter(|e| !prev_watch_names.contains(&normalize_crucible_card_name(&e.card_name)))
            .cloned()
            .collect();
        let removed_watchlist: Vec<CrucibleWatchlistEntry> = prev_watch_entries
            .iter()
            .filter(|e| !next_watch_names.contains(&normalize_crucible_card_name(&e.card_name)))
            .cloned()
            .collect();

        rotation_queue.push(CrucibleQueuedRotation {
            season_id: next_season.season_id.clone(),
            season_label: next_season.season_label.clone(),
            effective_at: next_season.effective_at.clone(),
            ends_at: next_season.ends_at.clone(),
            status: next_season.status.clone(),
            rotating_out_set_codes: block_set_codes(&rotating_out_blocks),
            rotating_out_blocks,
            staying_set_codes: block_set_codes(&staying_blocks),
            staying_blocks,
            incoming_set_codes: block_set_codes(&incoming_blocks),
            incoming_blocks,
            preliminary_banlist: CruciblePreliminaryBanlist {
                revision: next_season.banlist.revision.clone(),
                effective_at: next_season.banlist.effective_at.clone(),
                entries: next_season.banlist.entries.clone(),
                added_bans,
                removed_bans,
            },
            preliminary_watchlist: CruciblePreliminaryWatchlist {
                revision: next_season.watchlist.revision.clone(),
                effective_at: next_season.watchlist.effective_at.clone(),
                entries: next_watch_entries.clone(),
                added_watchlist,
                removed_watchlist,
            },
            notes: next_season.notes.clone(),
        });

        prev_blocks = &next_season.blocks;
        prev_ban_entries = next_season.banlist.entries.clone();
        prev_watch_entries = next_watch_entries;
    }

    let next_rotation_at = rotation_queue
        .first()
        .map(|q| q.effective_at.clone())
        .unwrap_or_else(|| active.ends_at.clone());

    CruciblePublicManifest {
        schema: src.schema.clone(),
        format_key: src.format_key.clone(),
        name: src.name.clone(),
        tagline: src.tagline.clone(),
        deck_rules: src.deck_rules.clone(),
        rotation: CrucibleActiveRotation {
            cadence: src.rotation_policy.cadence.clone(),
            quarter_alignment: src.rotation_policy.quarter_alignment.clone(),
            block_lifespan_seasons: src.rotation_policy.block_lifespan_seasons,
            core_set_lifespan_seasons: src.rotation_policy.core_set_lifespan_seasons,
            season_id: season_id.clone(),
            season_label: season_label.clone(),
            effective_at: effective_at.clone(),
            next_rotation_at,
            summary: src.rotation_policy.summary.clone(),
        },
        active_blocks: active.blocks.clone(),
        active_set_codes,
        banlist: active_banlist,
        watchlist: active_watchlist,
        rotation_queue,
        upcoming_events: None,
        weekly_events: src.weekly_events.clone(),
        announcements: src.announcements.clone(),
    }
}

/// Resolve the active Crucible manifest at the current UTC timestamp.
#[must_use]
pub fn active_public_manifest() -> CruciblePublicManifest {
    current_manifest_at(Utc::now())
}

/// Public API JSON representation of the active Crucible manifest and rotation queue.
#[must_use]
pub fn public_manifest_json(backend: Option<&crate::backend::BackendClient>) -> Value {
    let mut manifest = active_public_manifest();
    if let Some(backend) = backend {
        match backend.rpc("read_upcoming_crucible_events", &serde_json::json!({})) {
            Ok(events) => manifest.upcoming_events = Some(events),
            Err(error) => tracing::warn!(?error, "Crucible calendar unavailable"),
        }
    }
    serde_json::to_value(manifest).expect("CruciblePublicManifest must serialize to JSON")
}

/// Fetch a fresh Crucible manifest including published DB overlays and upcoming calendar
/// events, returning `Err` on backend failure so callers can serve stale-on-error cache entries.
/// # Errors
/// Returns a redacted error tag if either overlay refresh or upcoming calendar RPC fails.
pub fn fetch_public_manifest_json(
    backend: &crate::backend::BackendClient,
) -> Result<Value, String> {
    refresh_published_overlays(backend, false)?;
    let events: Vec<CrucibleEvent> = backend
        .rpc("read_upcoming_crucible_events", &serde_json::json!({}))
        .map_err(|err| format!("read_upcoming_crucible_events_failed:{err}"))?;
    let mut manifest = active_public_manifest();
    manifest.upcoming_events = Some(events);
    Ok(serde_json::to_value(manifest).expect("CruciblePublicManifest must serialize to JSON"))
}

/// Stable fingerprint token for the currently active Crucible season, sets and banlist revision
/// so `scryfall_catalog` automatically publishes a new legality revision on quarter rollover
/// or banlist updates.
#[must_use]
pub fn active_legality_fingerprint_at(now: DateTime<Utc>) -> String {
    let resolved = current_manifest_at(now);
    let mut sets = resolved.active_set_codes;
    sets.sort_unstable();
    sets.dedup();
    format!(
        "{}:{}:{}",
        resolved.rotation.season_id,
        resolved.banlist.revision,
        sets.join(",")
    )
}

/// Parsed starter and competitive decks loaded from `formats/crucible/decks/*.json`.
#[must_use]
pub fn curated_decks() -> &'static [CrucibleCuratedDeckFile] {
    static DECKS: OnceLock<Vec<CrucibleCuratedDeckFile>> = OnceLock::new();
    DECKS.get_or_init(|| {
        EMBEDDED_DECK_FILES
            .iter()
            .map(|(path, raw)| {
                serde_json::from_str::<CrucibleCuratedDeckFile>(raw)
                    .unwrap_or_else(|err| panic!("invalid embedded Crucible deck {path}: {err}"))
            })
            .collect()
    })
}

/// Active uppercase set codes for the current Crucible season at `now`.
#[must_use]
pub fn active_set_codes_at(now: DateTime<Utc>) -> BTreeSet<String> {
    current_manifest_at(now)
        .active_set_codes
        .into_iter()
        .map(|code| code.to_ascii_uppercase())
        .collect()
}

/// Returns `true` if `set_code` (ASCII case-insensitive) is active in the current Crucible season.
#[must_use]
pub fn is_crucible_set(set_code: &str) -> bool {
    active_set_codes_at(Utc::now()).contains(&set_code.to_ascii_uppercase())
}

/// Build the active Crucible banlist keyed by normalized lowercase Oracle name at `now`.
#[must_use]
pub fn crucible_banlist_at(now: DateTime<Utc>) -> BTreeSet<String> {
    current_manifest_at(now)
        .banlist
        .entries
        .into_iter()
        .map(|entry| normalize_crucible_card_name(&entry.card_name))
        .collect()
}

/// Build the active Crucible banlist keyed by normalized lowercase Oracle name.
#[must_use]
pub fn crucible_banlist() -> BTreeSet<String> {
    crucible_banlist_at(Utc::now())
}

/// Derive `crucible` legality from **all printings** of an Oracle card (exact paper-true
/// cross-printing rule: any printing in an active Crucible set makes the card legal unless
/// banned in the active Crucible banlist).
#[must_use]
pub fn compute_crucible_legality(
    all_printing_set_codes: &[&str],
    card_name: &str,
    active_sets: &BTreeSet<String>,
    banlist: &BTreeSet<String>,
) -> Legality {
    let printed_in_season = all_printing_set_codes
        .iter()
        .any(|code| active_sets.contains(&code.to_ascii_uppercase()));
    if !printed_in_season {
        return Legality::NotLegal;
    }
    if banlist.contains(&normalize_crucible_card_name(card_name)) {
        Legality::Banned
    } else {
        Legality::Legal
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn runtime_manifest_picks_up_edits_and_rejects_an_empty_schedule() {
        let path = std::env::temp_dir().join(format!("crucible-{}.json", uuid::Uuid::new_v4()));
        let mut edited = source_manifest().clone();
        std::fs::write(&path, EMBEDDED_MANIFEST_JSON).unwrap();
        assert_eq!(read_manifest(&path).unwrap(), edited);

        edited.seasons[0].season_label = "Updated season".to_owned();
        std::fs::write(&path, serde_json::to_vec(&edited).unwrap()).unwrap();
        let now = parse_utc(&edited.seasons[0].effective_at).unwrap();
        let updated = resolve_public_manifest_from(&read_manifest(&path).unwrap(), now);
        assert_eq!(updated.rotation.season_label, "Updated season");

        edited.seasons.clear();
        std::fs::write(&path, serde_json::to_vec(&edited).unwrap()).unwrap();
        let err = read_manifest(&path).unwrap_err();
        std::fs::remove_file(path).unwrap();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn embedded_crucible_manifest_resolves_season_1_with_shadowmoor_and_rotation_queue() {
        let now = parse_utc("2027-01-15T00:00:00Z").unwrap();
        let m = resolve_public_manifest_from(source_manifest(), now);
        assert_eq!(m.schema, "spellwake-format-manifest-v2");
        assert_eq!(m.format_key, "crucible");
        assert_eq!(m.name, "Crucible");
        assert_eq!(m.rotation.season_id, "2027-q1");
        assert_eq!(
            m.active_set_codes,
            vec!["THS", "BNG", "JOU", "LRW", "MOR", "SHM", "EVE", "M11"]
        );

        let active_sets = active_set_codes_at(now);
        let bans = crucible_banlist_at(now);
        assert_eq!(
            compute_crucible_legality(&["ths", "m14"], "Thoughtseize", &active_sets, &bans),
            Legality::Legal
        );
        assert_eq!(
            compute_crucible_legality(&["shm"], "Kitchen Finks", &active_sets, &bans),
            Legality::Legal
        );
        assert_eq!(
            compute_crucible_legality(&["eve"], "Figure of Destiny", &active_sets, &bans),
            Legality::Legal
        );
        assert_eq!(
            compute_crucible_legality(&["mor", "2x2"], "Bitterblossom", &active_sets, &bans),
            Legality::Legal
        );
        let synthetic_bans = BTreeSet::from(["bitterblossom".to_owned()]);
        assert_eq!(
            compute_crucible_legality(
                &["mor", "2x2"],
                "Bitterblossom",
                &active_sets,
                &synthetic_bans
            ),
            Legality::Banned
        );
        assert_eq!(
            compute_crucible_legality(&["ktk"], "Siege Rhino", &active_sets, &bans),
            Legality::NotLegal
        );

        assert!(m.banlist.entries.is_empty());
        assert_eq!(m.watchlist.entries.len(), 7);
        assert_eq!(m.watchlist.entries[0].card_name, "Nykthos, Shrine to Nyx");
        assert_eq!(m.watchlist.entries[0].priority, "critical");
        assert!(
            m.watchlist
                .entries
                .iter()
                .any(|e| e.card_name == "Bitterblossom" && e.priority == "critical")
        );

        assert_eq!(m.rotation_queue.len(), 1);
        let q3 = &m.rotation_queue[0];
        assert_eq!(q3.season_id, "2027-q3");
        assert_eq!(q3.status, "to_be_announced");
        assert_eq!(q3.rotating_out_set_codes, vec!["THS", "BNG", "JOU"]);
        assert_eq!(
            q3.staying_set_codes,
            vec!["LRW", "MOR", "SHM", "EVE", "M11"]
        );
        assert!(q3.incoming_set_codes.is_empty());
        assert!(q3.preliminary_banlist.entries.is_empty());
        assert!(q3.preliminary_banlist.removed_bans.is_empty());
        assert_eq!(q3.preliminary_watchlist.entries.len(), 5);
        assert_eq!(q3.preliminary_watchlist.removed_watchlist.len(), 2);
        assert_eq!(
            q3.preliminary_watchlist.removed_watchlist[0].card_name,
            "Nykthos, Shrine to Nyx"
        );
    }

    #[test]
    fn april_changes_season_without_rotating_the_inaugural_pool() {
        let src = source_manifest();
        let march = resolve_public_manifest_from(src, parse_utc("2027-03-31T23:59:59Z").unwrap());
        let april = resolve_public_manifest_from(src, parse_utc("2027-04-01T00:00:00Z").unwrap());
        assert_eq!(march.rotation.season_label, "Season 1 · Inaugural");
        assert_eq!(april.rotation.season_label, "Season 2 · Inaugural");
        assert_eq!(april.rotation.season_id, "2027-q2");
        assert_eq!(april.rotation.effective_at, "2027-04-01T00:00:00Z");
        assert_eq!(april.active_blocks, march.active_blocks);
        assert_eq!(april.rotation_queue, march.rotation_queue);
        assert_eq!(april.rotation_queue[0].season_label, "Season 3 · Q3 2027");
        for manifest in [march, april] {
            assert_eq!(manifest.rotation.next_rotation_at, "2027-07-01T00:00:00Z");
        }
    }

    #[test]
    fn queued_scheduled_season_activates_automatically_at_quarter_rollover_and_tba_fails_closed() {
        let mut custom = source_manifest().clone();
        // While Season 3 is `to_be_announced`, crossing 2027-07-01 holds Season 2 safely.
        let after_q3 = parse_utc("2027-07-02T00:00:00Z").unwrap();
        let held = resolve_public_manifest_from(&custom, after_q3);
        assert_eq!(held.rotation.season_id, "2027-q2");

        // Once Season 3 is finalized (`scheduled`) with an incoming block + preemptive ban + watchlist,
        // crossing 2027-07-01 activates Season 3 automatically.
        custom.seasons[1].status = "scheduled".to_owned();
        custom.seasons[1].blocks.push(CrucibleBlock {
            slot: "block-a".to_owned(),
            name: "Example Block".to_owned(),
            era: "2011–2012".to_owned(),
            rotates_out_label: "Season 7 · Q3 2028 (Jul 1, 2028)".to_owned(),
            rotates_out_at: parse_utc("2028-07-01T00:00:00Z"),
            sets: vec![
                CrucibleSetRef {
                    code: "EX1".to_owned(),
                    name: "Example Set One".to_owned(),
                    released_at: "2011-09-30".to_owned(),
                },
                CrucibleSetRef {
                    code: "EX2".to_owned(),
                    name: "Example Set Two".to_owned(),
                    released_at: "2012-02-03".to_owned(),
                },
            ],
        });
        custom.seasons[1].banlist.entries.push(CrucibleBanEntry {
            card_name: "Snapcaster Mage".to_owned(),
            printing_id: None,
            reason: "Example preemptive ban test".to_owned(),
        });
        custom.seasons[1]
            .watchlist
            .entries
            .push(CrucibleWatchlistEntry {
                card_name: "Liliana of the Veil".to_owned(),
                printing_id: None,
                priority: "high".to_owned(),
                reason: "Example preemptive watchlist test".to_owned(),
            });

        let before_q3 = parse_utc("2027-06-15T00:00:00Z").unwrap();
        let preview = resolve_public_manifest_from(&custom, before_q3);
        assert_eq!(preview.rotation.season_id, "2027-q2");
        assert_eq!(
            preview.rotation_queue[0].incoming_set_codes,
            vec!["EX1", "EX2"]
        );
        assert_eq!(
            preview.rotation_queue[0].preliminary_banlist.added_bans[0].card_name,
            "Snapcaster Mage"
        );
        assert_eq!(
            preview.rotation_queue[0]
                .preliminary_watchlist
                .added_watchlist[0]
                .card_name,
            "Liliana of the Veil"
        );

        let flipped = resolve_public_manifest_from(&custom, after_q3);
        assert_eq!(flipped.rotation.season_id, "2027-q3");
        assert_eq!(
            flipped.active_set_codes,
            vec!["LRW", "MOR", "SHM", "EVE", "M11", "EX1", "EX2"]
        );
        assert_eq!(flipped.banlist.entries.len(), 1);
        assert_eq!(flipped.banlist.entries[0].card_name, "Snapcaster Mage");
        assert!(
            flipped
                .watchlist
                .entries
                .iter()
                .any(|e| e.card_name == "Liliana of the Veil")
        );
        assert!(flipped.rotation_queue.is_empty());
    }

    #[test]
    fn embedded_crucible_curated_decks_match_manifest_and_deck_rules() {
        let now = parse_utc("2027-01-15T00:00:00Z").unwrap();
        let src = source_manifest();
        let m = resolve_public_manifest_from(src, now);
        let bans = crucible_banlist_at(now);
        let decks = curated_decks();
        assert_eq!(decks.len(), 18);
        assert_eq!(decks.iter().filter(|d| d.tier == "starter").count(), 6);
        assert_eq!(decks.len(), src.curated_decks.len());

        let basics = ["plains", "island", "swamp", "mountain", "forest"];
        for (meta, deck) in src.curated_decks.iter().zip(decks.iter()) {
            assert_eq!(meta.r#ref, deck.source_deck_ref);
            assert_eq!(meta.name, deck.name);
            assert_eq!(meta.tier, deck.tier);
            assert_eq!(
                deck.tier == "starter",
                deck.archetype_tags.iter().any(|tag| tag == "welcome"),
                "{}",
                deck.name
            );
            let mut main_qty: u32 = 0;
            let mut sb_qty: u32 = 0;
            let mut copies: BTreeMap<String, u32> = BTreeMap::new();
            for card in &deck.cards {
                let norm = normalize_crucible_card_name(&card.name);
                assert!(
                    !bans.contains(&norm),
                    "curated deck '{}' contains banned card '{}'",
                    deck.name,
                    card.name
                );
                match card.section.as_str() {
                    "main" => main_qty += u32::from(card.quantity),
                    "sideboard" => sb_qty += u32::from(card.quantity),
                    other => panic!("unexpected section '{other}' in '{}'", deck.name),
                }
                *copies.entry(norm).or_insert(0) += u32::from(card.quantity);
            }
            assert_eq!(main_qty, m.deck_rules.min_main, "{}", deck.name);
            let expected_sideboard = match deck.tier.as_str() {
                "starter" => 0,
                "competitive" => m.deck_rules.max_sideboard,
                other => panic!("unexpected tier '{other}' in '{}'", deck.name),
            };
            assert_eq!(sb_qty, expected_sideboard, "{}", deck.name);
            for (card_name, qty) in copies {
                if !basics.contains(&card_name.as_str()) {
                    assert!(
                        qty <= m.deck_rules.max_copies,
                        "deck '{}' has {qty} copies of '{card_name}'",
                        deck.name
                    );
                }
            }
        }
    }

    #[test]
    fn scheduled_db_overlays_stay_embargoed_until_publish_at_then_drop_atomically() {
        let base = source_manifest();
        let ban_overlay = CruciblePublishedReleaseOverlay {
            release_key: "crucible-2027-02-02-br".to_owned(),
            kind: "ban_update".to_owned(),
            title: "February 2, 2027 B&R Update".to_owned(),
            summary: "Nykthos, Shrine to Nyx is banned effective immediately.".to_owned(),
            printing_id: Some("834b27a0-dfd7-4f96-8cde-cacac4b24acc".to_owned()),
            publish_at: "2027-02-02T15:00:00Z".to_owned(),
            effective_at: "2027-02-02T15:00:00Z".to_owned(),
            payload: serde_json::json!({
                "addBans": [{
                    "cardName": "Nykthos, Shrine to Nyx",
                    "printingId": "834b27a0-dfd7-4f96-8cde-cacac4b24acc",
                    "reason": "Too much devotion mana too early."
                }],
                "removeBans": []
            }),
        };

        // 1 second before publish_at: completely invisible everywhere (zero leak).
        let before = parse_utc("2027-02-02T14:59:59Z").unwrap();
        let m_before =
            resolve_public_manifest_with_overlays(base, std::slice::from_ref(&ban_overlay), before);
        assert!(
            !m_before
                .banlist
                .entries
                .iter()
                .any(|e| e.card_name == "Nykthos, Shrine to Nyx")
        );
        assert!(
            !m_before
                .announcements
                .iter()
                .any(|a| a.id == "crucible-2027-02-02-br")
        );
        assert!(
            m_before
                .watchlist
                .entries
                .iter()
                .any(|w| w.card_name == "Nykthos, Shrine to Nyx")
        );

        // At publish_at == effective_at: WotC-style same-day atomic drop!
        let at_drop = parse_utc("2027-02-02T15:00:00Z").unwrap();
        let overlays = &[ban_overlay];
        let m_after = resolve_public_manifest_with_overlays(base, overlays, at_drop);
        let april = resolve_public_manifest_with_overlays(
            base,
            overlays,
            parse_utc("2027-04-01T00:00:00Z").unwrap(),
        );
        assert_eq!(april.banlist, m_after.banlist);
        assert_eq!(april.watchlist, m_after.watchlist);
        assert_eq!(m_after.banlist.revision, "crucible-2027-02-02-br");
        assert!(
            m_after
                .banlist
                .entries
                .iter()
                .any(|e| e.card_name == "Nykthos, Shrine to Nyx")
        );
        assert_eq!(m_after.announcements[0].id, "crucible-2027-02-02-br");
        // Newly banned card is automatically stripped from active watchlist.
        assert!(
            !m_after
                .watchlist
                .entries
                .iter()
                .any(|w| w.card_name == "Nykthos, Shrine to Nyx")
        );
    }

    #[test]
    fn scheduled_season_reveal_overlay_publishes_queue_and_activates_on_quarter_day() {
        let base = source_manifest();
        let mut s3 = base.seasons[1].clone();
        s3.status = "scheduled".to_owned();
        s3.blocks.push(CrucibleBlock {
            slot: "block-a".to_owned(),
            name: "Example Block".to_owned(),
            era: "2010".to_owned(),
            rotates_out_label: "Season 7 · Q3 2028 (Jul 1, 2028)".to_owned(),
            rotates_out_at: parse_utc("2028-07-01T00:00:00Z"),
            sets: vec![
                CrucibleSetRef {
                    code: "EX1".to_owned(),
                    name: "Example Set One".to_owned(),
                    released_at: "2010-04-28".to_owned(),
                },
                CrucibleSetRef {
                    code: "EX2".to_owned(),
                    name: "Example Set Two".to_owned(),
                    released_at: "2010-07-14".to_owned(),
                },
            ],
        });

        let reveal_overlay = CruciblePublishedReleaseOverlay {
            release_key: "example-season-reveal".to_owned(),
            kind: "season_reveal".to_owned(),
            title: "Season 3 Reveal: Example Block".to_owned(),
            summary: "Example Set One and Example Set Two enter Crucible on July 1, 2027."
                .to_owned(),
            printing_id: None,
            publish_at: "2027-04-08T00:00:00Z".to_owned(),
            effective_at: "2027-07-01T00:00:00Z".to_owned(),
            payload: serde_json::json!({ "season": s3 }),
        };

        // Before reveal: Season 3 stays TBA and the incoming block is hidden.
        let before_reveal = parse_utc("2027-04-07T23:59:59Z").unwrap();
        let m0 = resolve_public_manifest_with_overlays(
            base,
            std::slice::from_ref(&reveal_overlay),
            before_reveal,
        );
        assert_eq!(m0.rotation_queue[0].status, "to_be_announced");
        assert!(m0.rotation_queue[0].incoming_set_codes.is_empty());

        // On reveal day: Season 2 still active, Season 3 now scheduled with EX1/EX2 in queue!
        let on_reveal = parse_utc("2027-04-08T00:00:00Z").unwrap();
        let m1 = resolve_public_manifest_with_overlays(
            base,
            std::slice::from_ref(&reveal_overlay),
            on_reveal,
        );
        assert_eq!(m1.rotation.season_id, "2027-q2");
        assert_eq!(m1.rotation_queue[0].status, "scheduled");
        assert_eq!(m1.rotation_queue[0].incoming_set_codes, vec!["EX1", "EX2"]);
        assert_eq!(m1.announcements[0].id, "example-season-reveal");

        // On quarter activation: Season 3 activates automatically!
        let on_rotate = parse_utc("2027-07-01T00:00:00Z").unwrap();
        let m2 = resolve_public_manifest_with_overlays(base, &[reveal_overlay], on_rotate);
        assert_eq!(m2.rotation.season_id, "2027-q3");
        assert!(m2.active_set_codes.contains(&"EX1".to_owned()));
        assert!(!m2.active_set_codes.contains(&"THS".to_owned()));
    }

    #[test]
    fn public_event_serialization_supports_constructed_limited_and_legacy_rows() {
        let rich: CrucibleEvent = serde_json::from_value(serde_json::json!({
            "startsAt": "2027-01-15T18:00:00Z",
            "state": "scheduled",
            "title": "Crucible Keeper Draft",
            "formatKey": "draft",
            "setCode": "BNG",
            "packMix": ["BNG", "THS", "THS"]
        }))
        .unwrap();
        assert_eq!(rich.title.as_deref(), Some("Crucible Keeper Draft"));
        assert_eq!(rich.format_key.as_deref(), Some("draft"));
        assert_eq!(rich.set_code.as_deref(), Some("BNG"));
        assert_eq!(
            rich.pack_mix.as_deref(),
            Some(&["BNG".to_owned(), "THS".to_owned(), "THS".to_owned()][..])
        );

        let legacy: CrucibleEvent = serde_json::from_value(serde_json::json!({
            "startsAt": "2027-01-15T18:00:00Z",
            "state": "open"
        }))
        .unwrap();
        assert_eq!(legacy.title, None);
        assert_eq!(legacy.format_key, None);
        assert_eq!(legacy.set_code, None);
        assert_eq!(legacy.pack_mix, None);

        let m = source_manifest();
        assert_eq!(m.weekly_events.len(), 7);
        assert!(
            m.weekly_events.iter().any(|e| e.slot_key == "fri-draft-na"
                && e.title.as_deref() == Some("Crucible Keeper Draft"))
        );
        assert!(
            m.weekly_events
                .iter()
                .any(|e| e.slot_key == "sat-sealed-challenge"
                    && e.title.as_deref() == Some("Crucible Keeper Sealed"))
        );
    }
}
