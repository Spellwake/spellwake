//! Native Rust external data synchronization runner executed by Fly `/v1/internal/reconcile`
//! on Supabase `pg_cron` wakes (zero Bun subprocesses, zero raw PostgREST table mutations).
//!
//! Every write goes exclusively through `SECURITY DEFINER` RPCs via `BackendClient::rpc(...)`
//! (carrying only the `sb_secret_*` `apikey` header).

use crate::{
    backend::BackendClient,
    canlander_sync::{
        DEFAULT_CANLANDER_POINTS_SOURCE_URL, build_validated_canlander_manifest,
        parse_canlander_points_json, parse_canlander_points_text,
    },
    catalogue_source::is_universes_beyond_json,
    event_calendar::{
        AutomatedReleasePhase, IncomingReleaseScheduleInput, evaluate_automated_release_phase,
    },
    policy::PrintRunSupplyTier,
    price_collector::{CollectorConfig, CollectorError, PriceCollector},
};
use chrono::{DateTime, NaiveDate, Utc};
use flate2::read::GzDecoder;
use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use spellwake_card_programs::catalog_support::{
    SUPPORT_COMPILER_REVISION, evaluate_single_card_support, vocabulary_with_extra_subtypes,
};
use spellwake_content::{CatalogFace, FORMATS, Inventory, InventoryCard, Legality};
use spellwake_contracts::{
    catalogue_policy::{CardBucket, CataloguePolicy},
    creature_types::CreatureTypeVocabulary,
};
use spellwake_oracle_compiler::Vocabulary as OracleVocabulary;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::time::Duration;

pub mod creature_rules;
mod membership;

const MAX_EXTRACTION_PASSES: usize = 20;
const SCRYFALL_PACE_MS: u64 = 75;
const MAX_SCRYFALL_SEARCH_PAGES: usize = 20;

/// Execute one live automation sync domain natively in Rust and return a revision marker.
///
/// # Errors
/// Returns a safe, redacted error description suitable for `automation_sync_state.last_error`.
pub(crate) fn run_domain_sync(
    backend: &BackendClient,
    domain: &str,
    release: Option<&crate::native_game::CommanderRelease>,
) -> Result<Option<String>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("SpellwakeAutomation/1.0 (+https://spellwake.com)")
        .build()
        .map_err(|_| "http_client_init_failed".to_owned())?;

    match domain {
        "daily_prices" => sync_daily_prices(),
        "scryfall_catalog" => {
            let result = sync_scryfall_catalog(&client, backend, release)?;
            // The calendar can change independently of the Scryfall bulk revision.
            // A calendar outage must not invalidate a successful catalogue import.
            if let Err(reason) = membership::sync_standard(&client, backend) {
                tracing::warn!(%reason, "Standard rotation check deferred until next catalogue wake");
            }
            Ok(result)
        }
        "mtgjson_sealed" => sync_mtgjson_sealed(&client, backend),
        "sealed_msrp" => sync_sealed_msrp(&client),
        "commander_brackets" => sync_commander_brackets(&client, backend, release),
        "canlander_points" => sync_canlander_points(&client, backend, release),
        "crucible_releases" => sync_crucible_releases(backend),
        "ai_system_pool" => ai_pool::sync(&client, backend, release),
        _ => Err(format!("unsupported_sync_domain:{domain}")),
    }
}

fn fetch_json(client: &reqwest::blocking::Client, url: &str) -> Result<Value, String> {
    let resp = client
        .get(url)
        .header("Accept", "application/json")
        .send()
        .map_err(|_| "upstream_http_transport_error".to_owned())?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("upstream_http_status_{}", status.as_u16()));
    }
    resp.json::<Value>()
        .map_err(|_| "upstream_json_decode_error".to_owned())
}

fn daily_prices_extraction_ready(slot: NaiveDate, now: DateTime<Utc>) -> bool {
    slot.and_hms_opt(13, 0, 0)
        .is_some_and(|ready| now >= ready.and_utc())
}

fn run_daily_prices_sync<FCollect, FExtract, FNow>(
    today: NaiveDate,
    collect: FCollect,
    mut extract: FExtract,
    now: FNow,
) -> Result<Option<String>, String>
where
    FCollect: FnOnce(NaiveDate) -> Result<(), CollectorError>,
    FExtract: FnMut(NaiveDate) -> Result<bool, CollectorError>,
    FNow: FnOnce() -> DateTime<Utc>,
{
    collect(today).map_err(|err| {
        let tag = err.safe_tag();
        tracing::error!(error = %err, tag = %tag, "daily_prices collect_slot failed");
        format!("price_collect_slot_failed:{tag}")
    })?;
    if !daily_prices_extraction_ready(today, now()) {
        tracing::info!(
            slot = %today,
            "daily_prices slot established; deferring extraction until 13:00 UTC"
        );
        return Ok(Some(format!("{}:collected", today.format("%Y-%m-%d"))));
    }
    for _ in 0..MAX_EXTRACTION_PASSES {
        let more = extract(today).map_err(|err| {
            let tag = err.safe_tag();
            tracing::error!(error = %err, tag = %tag, "daily_prices extract_slot failed");
            format!("price_extract_slot_failed:{tag}")
        })?;
        if !more {
            break;
        }
    }
    Ok(Some(today.format("%Y-%m-%d").to_string()))
}

fn sync_daily_prices() -> Result<Option<String>, String> {
    let cfg = CollectorConfig::from_env().map_err(|_| "price_collector_unconfigured".to_owned())?;
    let collector =
        PriceCollector::new(cfg).map_err(|_| "price_collector_init_failed".to_owned())?;
    let today = Utc::now().date_naive();
    run_daily_prices_sync(
        today,
        |slot| {
            // Prune any orphaned `source-*` directories from prior aborted runs before downloading.
            collector.prune_source_stages();
            let collect_result = collector.collect_slot(slot);
            collector.prune_source_stages();
            collect_result.map(|_| ())
        },
        |slot| collector.extract_slot(slot).map(|report| report.more),
        Utc::now,
    )
}

const ALLOWED_DEFAULT_CARDS_PREFIX: &str = "https://data.scryfall.io/default-cards/";
const MAX_DEFAULT_CARDS_BYTES: u64 = 512 * 1024 * 1024;
const SYNC_COMPILER_STACK_BYTES: usize = 64 * 1024 * 1024;
const CATALOG_DEF_CHUNK_SIZE: usize = 100;
const CATALOG_PRINTING_CHUNK_SIZE: usize = 100;
const CATALOG_RPC_BACKOFF_MS: [u64; 3] = [0, 500, 1500];

fn sanitize_collector_number(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128)
}

fn sanitize_language(raw: Option<&str>) -> &str {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 16)
        .unwrap_or("en")
}

fn sanitize_reference_price_usd(raw: Option<&str>) -> Option<&str> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let parsed: f64 = trimmed.parse().ok()?;
    if !parsed.is_finite() || parsed < 0.0 || parsed >= 10_000_000_000.0 {
        return None;
    }
    Some(trimmed)
}

fn sanitize_flavor_name(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 256 || trimmed.contains('\0') {
        return None;
    }
    Some(trimmed.to_owned())
}

/// Extract a printing's alternate English title from a Scryfall card record.
/// Checks `flavor_name` (Godzilla / Universes Beyond reskins) first, then
/// English-only `printed_name` (Universes Within / CR 201.3 interchangeable
/// names such as `Eleven, the Mage` for `Cecily, Haunted Mage`), skipping
/// case-only stylizations (e.g. `VANDALBLAST` for `Vandalblast`).
fn extract_flavor_name(raw: &Value) -> Option<String> {
    let is_reversible = raw
        .get("layout")
        .and_then(Value::as_str)
        .is_some_and(|layout| layout.eq_ignore_ascii_case("reversible_card"));
    let extract_field = |field: &str| -> Option<String> {
        if let Some(root) = sanitize_flavor_name(raw.get(field).and_then(Value::as_str)) {
            return Some(root);
        }
        let faces = raw.get("card_faces").and_then(Value::as_array)?;
        let has_face_value = faces
            .iter()
            .any(|face| sanitize_flavor_name(face.get(field).and_then(Value::as_str)).is_some());
        if !has_face_value {
            return None;
        }
        let parts: Vec<String> = if is_reversible {
            // Reversible cards represent two printings of the same card (e.g.
            // "The AllSpark // The AllSpark" or "Chucky" on face 0 only). Keep
            // only explicit alternate face names and deduplicate identical sides.
            let mut deduped: Vec<String> = Vec::new();
            for face in faces {
                let face_name = face.get("name").and_then(Value::as_str).map(str::trim);
                if let Some(val) = sanitize_flavor_name(face.get(field).and_then(Value::as_str))
                    && face_name.is_none_or(|n| !val.eq_ignore_ascii_case(n))
                    && !deduped
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(&val))
                {
                    deduped.push(val);
                }
            }
            deduped
        } else {
            faces
                .iter()
                .filter_map(|face| {
                    sanitize_flavor_name(face.get(field).and_then(Value::as_str))
                        .or_else(|| sanitize_flavor_name(face.get("name").and_then(Value::as_str)))
                })
                .collect()
        };
        if parts.is_empty() {
            return None;
        }
        let joined = parts.join(" // ");
        sanitize_flavor_name(Some(joined.as_str()))
    };

    let oracle_name = raw.get("name").and_then(Value::as_str).map(str::trim);
    let differs_from_oracle = |candidate: &String| {
        oracle_name.is_none_or(|oracle| !candidate.eq_ignore_ascii_case(oracle))
    };

    if let Some(flavor) = extract_field("flavor_name").filter(differs_from_oracle) {
        return Some(flavor);
    }
    let is_english = raw
        .get("lang")
        .and_then(Value::as_str)
        .is_none_or(|lang| lang.eq_ignore_ascii_case("en"));
    if is_english && let Some(printed) = extract_field("printed_name").filter(differs_from_oracle) {
        return Some(printed);
    }
    None
}

fn rpc_with_retry<T: serde::de::DeserializeOwned>(
    backend: &BackendClient,
    rpc_name: &str,
    payload: &Value,
    error_prefix: &str,
) -> Result<T, String> {
    rpc_with_retry_delays(
        backend,
        rpc_name,
        payload,
        error_prefix,
        &CATALOG_RPC_BACKOFF_MS,
    )
}

fn rpc_with_retry_delays<T: serde::de::DeserializeOwned>(
    backend: &BackendClient,
    rpc_name: &str,
    payload: &Value,
    error_prefix: &str,
    delays_ms: &[u64],
) -> Result<T, String> {
    let mut last_tag = "unknown".to_owned();
    for (idx, delay_ms) in delays_ms.iter().enumerate() {
        if *delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(*delay_ms));
        }
        match backend.rpc_diagnostic(rpc_name, payload) {
            Ok(val) => return Ok(val),
            Err(err) => {
                last_tag = err.safe_tag();
                if !err.is_retryable() || idx + 1 >= delays_ms.len() {
                    break;
                }
            }
        }
    }
    Err(format!("{error_prefix}:{last_tag}"))
}

/// Result of evaluating a batch of Scryfall card JSON records through `CataloguePolicy`,
/// Stage 1 (`spellwake-oracle-compiler` v2), and Stage 2 (`v2_lowering` + `Program::validate`).
#[derive(Debug, Default)]
pub struct DynamicCatalogueBatch {
    pub definitions: Vec<Value>,
    pub printings: Vec<Value>,
    pub supported_count: usize,
    pub unsupported_count: usize,
    /// `(oracle_id, card_name, stage1_parsed, blocker_reason)` for every card that failed Stage 2.
    pub blockers: Vec<(String, String, bool, Option<String>)>,
}

pub(crate) fn printing_rules(raw: &Value) -> crate::native_game::preparation_source::PrintingRules {
    let label = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
            .map(str::to_ascii_lowercase)
    };
    let mark = label(&raw["watermark"]);
    let watermarks = match raw.get("card_faces").and_then(Value::as_array) {
        Some(faces) if !faces.is_empty() => faces
            .iter()
            .map(|face| label(&face["watermark"]).or_else(|| mark.clone()))
            .collect(),
        _ => vec![mark],
    };
    crate::native_game::preparation_source::PrintingRules {
        border_color: label(&raw["border_color"]),
        is_acorn: raw
            .get("security_stamp")
            .and_then(Value::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case("acorn")),
        watermarks,
    }
}
// The private writer deduplicates each batch by trimmed external ID and finish.
// A successful HTTP response alone cannot prove that the printing rows joined,
// or that the deployed function understood the new physical characteristics.
fn verify_printing_receipt(chunk: &[Value], receipt: &Value) -> Result<(), String> {
    if receipt["printingRulesVersion"].as_u64() != Some(1) {
        return Err("catalog_printing_rules_version_mismatch".to_owned());
    }
    let mut keys = BTreeSet::new();
    for row in chunk {
        let external = row["externalPrintingRef"]
            .as_str()
            .map(|s| s.trim_matches(' '))
            .filter(|s| !s.is_empty())
            .ok_or("catalog_printing_invalid_reference")?;
        let finish = row["finish"]
            .as_str()
            .map(|s| s.trim_matches(' '))
            .filter(|s| !s.is_empty())
            .unwrap_or("nonfoil");
        keys.insert((external, finish));
    }
    if receipt["printingsUpserted"].as_u64() != u64::try_from(keys.len()).ok() {
        return Err("catalog_printing_count_mismatch".to_owned());
    }
    Ok(())
}

fn json_str_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_scryfall_legality(value: Option<&str>) -> Legality {
    match value {
        Some("legal") => Legality::Legal,
        Some("restricted") => Legality::Restricted,
        Some("banned") => Legality::Banned,
        Some("not_legal") => Legality::NotLegal,
        Some(other) => Legality::Unknown(other.to_owned()),
        None => Legality::Missing,
    }
}

fn build_single_card_inventory(raw: &Value, oracle_id: &str) -> Inventory {
    let scryfall_id = raw
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or(oracle_id)
        .to_owned();
    let name = raw
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let layout = raw
        .get("layout")
        .and_then(Value::as_str)
        .unwrap_or("normal")
        .to_owned();

    let mut faces = Vec::new();
    let mut loyalties = Vec::new();
    let mut defenses = Vec::new();
    let mut back_indicator = None;

    if let Some(card_faces) = raw.get("card_faces").and_then(Value::as_array) {
        for (idx, face) in card_faces.iter().enumerate() {
            let face_ci = json_str_array(face.get("color_indicator"));
            faces.push(CatalogFace {
                name: face
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&name)
                    .to_owned(),
                type_line: face
                    .get("type_line")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                oracle_text: face
                    .get("oracle_text")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                mana_cost: face
                    .get("mana_cost")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                power: face.get("power").and_then(Value::as_str).map(str::to_owned),
                toughness: face
                    .get("toughness")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                color_indicator: (!face_ci.is_empty()).then_some(face_ci.clone()),
            });
            loyalties.push(
                face.get("loyalty")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            );
            defenses.push(
                face.get("defense")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            );
            if idx == 1 && !face_ci.is_empty() {
                back_indicator = Some(face_ci);
            }
        }
    } else {
        let raw_ci = json_str_array(raw.get("color_indicator"));
        faces.push(CatalogFace {
            name: name.clone(),
            type_line: raw
                .get("type_line")
                .and_then(Value::as_str)
                .map(str::to_owned),
            oracle_text: raw
                .get("oracle_text")
                .and_then(Value::as_str)
                .map(str::to_owned),
            mana_cost: raw
                .get("mana_cost")
                .and_then(Value::as_str)
                .map(str::to_owned),
            power: raw.get("power").and_then(Value::as_str).map(str::to_owned),
            toughness: raw
                .get("toughness")
                .and_then(Value::as_str)
                .map(str::to_owned),
            color_indicator: (!raw_ci.is_empty()).then_some(raw_ci),
        });
        loyalties.push(
            raw.get("loyalty")
                .and_then(Value::as_str)
                .map(str::to_owned),
        );
        defenses.push(
            raw.get("defense")
                .and_then(Value::as_str)
                .map(str::to_owned),
        );
    }

    let raw_legalities = raw.get("legalities").and_then(Value::as_object);
    let legalities: BTreeMap<String, Legality> = FORMATS
        .into_iter()
        .map(|format| {
            let status = raw_legalities
                .and_then(|map| map.get(format))
                .and_then(Value::as_str);
            (format.to_owned(), parse_scryfall_legality(status))
        })
        .collect();
    let eligible_formats: Vec<String> = legalities
        .iter()
        .filter(|(_, status)| status.is_eligible())
        .map(|(format, _)| format.clone())
        .collect();
    let required_by_base_formats = !eligible_formats.is_empty();

    let color_identity = json_str_array(raw.get("color_identity"));
    let card = InventoryCard {
        scryfall_id,
        oracle_id: Some(oracle_id.to_owned()),
        name,
        layout,
        faces,
        legalities,
        eligible_formats,
        required_by_base_formats,
        program_evidence: "dynamic-scryfall-sync",
    };
    Inventory::single_custom(card, loyalties, defenses, back_indicator, color_identity)
}

/// Constructed formats published atomically into `app.card_legality` during `scryfall_catalog`.
/// Indices `0..15` map 1:1 to Scryfall's `legalities` JSON keys; indices `15` (`pre-fire-modern`),
/// `16` (`canadian-highlander`), and `17` (`crucible`) are derived canonically across all collectible printings.
const DYNAMIC_LEGALITY_FORMATS: &[&str] = &[
    "standard",
    "pioneer",
    "modern",
    "legacy",
    "vintage",
    "pauper",
    "commander",
    "duel",
    "premodern",
    "predh",
    "penny",
    "oathbreaker",
    "oldschool",
    "paupercommander",
    "tlr",
    "pre-fire-modern",
    "canadian-highlander",
    "crucible",
];
const SCRYFALL_NATIVE_LEGALITY_COUNT: usize = 15;
const VINTAGE_SLOT: usize = 4;
const COMMANDER_SLOT: usize = 6;
const PAUPERCOMMANDER_SLOT: usize = 13;
const PRE_FIRE_MODERN_SLOT: usize = 15;
const CANLANDER_SLOT: usize = 16;
const CRUCIBLE_SLOT: usize = 17;
const DYNAMIC_LEGALITY_SCHEMA_VERSION: &str = "v4";

fn encode_legality_byte(status: Option<&str>) -> u8 {
    match status {
        Some("legal") => b'L',
        Some("restricted") => b'R',
        Some("banned") => b'B',
        _ => b'N',
    }
}

/// Merge Scryfall's per-printing legality across all collectible printings of an Oracle card
/// so a collector/memorabilia printing (`30a`, `ced`, `cei`, `wc97`-`wc04`, where Scryfall
/// reports `not_legal` across every constructed format) or a later reprint's `oldschool: not_legal`
/// can never overwrite a paper-legal printing's `legal`/`restricted`/`banned` status regardless of
/// streaming order in `default-cards`.
fn merge_printing_legality(current: u8, incoming: u8) -> u8 {
    if current == b'B' || incoming == b'B' {
        b'B'
    } else if current == b'R' || incoming == b'R' {
        b'R'
    } else if current == b'L' || incoming == b'L' {
        b'L'
    } else {
        b'N'
    }
}

fn is_pauper_commander_eligible_type(type_line: &str) -> bool {
    let front = type_line.split("//").next().unwrap_or(type_line);
    front.contains("Creature") || front.contains("Background")
}

fn normalize_pre_fire_name(name: &str) -> String {
    name.trim().replace('’', "'").to_ascii_lowercase()
}

struct ScryfallStreamEvaluator {
    policy: &'static CataloguePolicy,
    vocabulary: CreatureTypeVocabulary,
    oracle_vocab: OracleVocabulary,
    nonland_names: Option<Arc<spellwake_engine::land::NonlandCardNames>>,
    pre_fire_banlist: BTreeSet<String>,
    crucible_sets: BTreeSet<String>,
    crucible_banlist: BTreeSet<String>,
    seen_oracles: BTreeMap<String, (bool, bool)>,
    oracle_legalities: BTreeMap<String, [u8; 18]>,
    /// Tracks Oracle IDs that have at least one uncommon creature/Background collectible printing
    /// so Pauper Commander (`restricted`) stays order-independent even if a `30a`/`ced`/`wc*`
    /// printing streams before a Commander-legal printing.
    oracle_uncommon_pdh_eligible: BTreeSet<String>,
    /// Definitions that may still need an order-independent aggregate update from later
    /// printings (e.g. `ubOnlyOracle: true -> false`, `isGameChanger: false -> true`, or
    /// `edhrecRank: null -> Some(rank)` when a `30a`/`ced`/UB printing streams first).
    reconcilable_defs: BTreeMap<String, Value>,
    pending_definitions: Vec<Value>,
    pending_printings: Vec<Value>,
    blockers: Vec<(String, String, bool, Option<String>)>,
    supported_count: usize,
    unsupported_count: usize,
    total_printings: usize,
    collect_blockers: bool,
}

impl ScryfallStreamEvaluator {
    fn new(vocabulary: &CreatureTypeVocabulary, collect_blockers: bool) -> Self {
        let effective_vocabulary = vocabulary_with_extra_subtypes(vocabulary);
        let oracle_vocab = OracleVocabulary::from_creature_members(effective_vocabulary.members());
        Self {
            policy: CataloguePolicy::canonical(),
            vocabulary: effective_vocabulary,
            oracle_vocab,
            nonland_names: None,
            pre_fire_banlist: crate::formats::default_pre_fire_modern_banlist(),
            crucible_sets: crate::crucible_format::active_set_codes_at(Utc::now()),
            crucible_banlist: crate::crucible_format::crucible_banlist_at(Utc::now()),
            seen_oracles: BTreeMap::new(),
            oracle_legalities: BTreeMap::new(),
            oracle_uncommon_pdh_eligible: BTreeSet::new(),
            reconcilable_defs: BTreeMap::new(),
            pending_definitions: Vec::new(),
            pending_printings: Vec::new(),
            blockers: Vec::new(),
            supported_count: 0,
            unsupported_count: 0,
            total_printings: 0,
            collect_blockers,
        }
    }

    fn evaluate_card(&mut self, raw: &Value) {
        let Some(scryfall_id) = raw.get("id").and_then(Value::as_str) else {
            return;
        };
        let Some(oracle_id) = raw.get("oracle_id").and_then(Value::as_str) else {
            return;
        };
        let Some(name) = raw.get("name").and_then(Value::as_str) else {
            return;
        };
        let set_code = raw.get("set").and_then(Value::as_str).unwrap_or("");
        let set_name = raw.get("set_name").and_then(Value::as_str).unwrap_or("");
        let set_type = raw.get("set_type").and_then(Value::as_str);
        let digital = raw.get("digital").and_then(Value::as_bool).unwrap_or(false);
        let layout = raw
            .get("layout")
            .and_then(Value::as_str)
            .unwrap_or("normal");
        let games = json_str_array(raw.get("games"));
        let has_paper = games.iter().any(|g| g.eq_ignore_ascii_case("paper"));
        let front_type_line = raw.get("type_line").and_then(Value::as_str).or_else(|| {
            raw.get("card_faces")
                .and_then(Value::as_array)
                .and_then(|faces| faces.first())
                .and_then(|f| f.get("type_line"))
                .and_then(Value::as_str)
        });

        let bucket = self.policy.classify_printing_full(
            set_code,
            set_name,
            set_type,
            digital,
            has_paper,
            layout,
            name,
            front_type_line,
        );
        if bucket != CardBucket::Collectible {
            return;
        }

        let is_ub = is_universes_beyond_json(raw);
        let oracle_ref = format!("scryfall:oracle:{oracle_id}");

        if !self.seen_oracles.contains_key(oracle_id) {
            let inventory = build_single_card_inventory(raw, oracle_id);
            let verdict = evaluate_single_card_support(
                &inventory.cards[0],
                &inventory,
                &self.vocabulary,
                &self.oracle_vocab,
                &mut self.nonland_names,
            );
            if verdict.stage2_playable {
                self.supported_count += 1;
            } else {
                self.unsupported_count += 1;
                if self.collect_blockers {
                    self.blockers.push((
                        oracle_id.to_owned(),
                        name.to_owned(),
                        verdict.stage1_parsed,
                        verdict.blocker_reason.clone(),
                    ));
                }
            }
            self.seen_oracles.insert(
                oracle_id.to_owned(),
                (verdict.stage1_parsed, verdict.stage2_playable),
            );

            let mut statuses = [b'N'; 18];
            if let Some(leg_map) = raw.get("legalities").and_then(Value::as_object) {
                for (slot, &fmt_key) in DYNAMIC_LEGALITY_FORMATS
                    .iter()
                    .take(SCRYFALL_NATIVE_LEGALITY_COUNT)
                    .enumerate()
                {
                    statuses[slot] =
                        encode_legality_byte(leg_map.get(fmt_key).and_then(Value::as_str));
                }
            }
            statuses[CANLANDER_SLOT] = match statuses[VINTAGE_SLOT] {
                b'L' | b'R' => b'L',
                b'B' => b'B',
                _ => b'N',
            };
            self.oracle_legalities.insert(oracle_ref.clone(), statuses);

            let colors = raw
                .get("colors")
                .or_else(|| {
                    raw.get("card_faces")
                        .and_then(Value::as_array)
                        .and_then(|faces| faces.first())
                        .and_then(|f| f.get("colors"))
                })
                .map(|v| json_str_array(Some(v)))
                .unwrap_or_default();
            let color_identity = json_str_array(raw.get("color_identity"));
            let type_line = raw.get("type_line").and_then(Value::as_str).or_else(|| {
                raw.get("card_faces")
                    .and_then(Value::as_array)
                    .and_then(|faces| faces.first())
                    .and_then(|f| f.get("type_line"))
                    .and_then(Value::as_str)
            });
            let mana_cost = raw
                .get("mana_cost")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    raw.get("card_faces")
                        .and_then(Value::as_array)
                        .and_then(|faces| faces.first())
                        .and_then(|f| f.get("mana_cost"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                });
            let mana_value = raw.get("cmc").and_then(Value::as_f64);
            let edhrec_rank = raw.get("edhrec_rank").and_then(Value::as_i64);
            let is_game_changer = raw
                .get("game_changer")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let def_payload = json!({
                "oracleRef": oracle_ref,
                "name": name,
                "isGameChanger": is_game_changer,
                "ubOnlyOracle": is_ub,
                "typeLine": type_line,
                "manaCost": mana_cost,
                "manaValue": mana_value,
                "colors": colors,
                "colorIdentity": color_identity,
                "edhrecRank": edhrec_rank,
                "stage1Parsed": verdict.stage1_parsed,
                "stage2Playable": verdict.stage2_playable,
                "compilerRevision": verdict.compiler_revision,
            });
            if is_ub || !is_game_changer || edhrec_rank.is_none() {
                self.reconcilable_defs
                    .insert(oracle_id.to_owned(), def_payload.clone());
            }
            self.pending_definitions.push(def_payload);
        } else {
            let incoming_game_changer = raw
                .get("game_changer")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let incoming_edhrec_rank = raw.get("edhrec_rank").and_then(Value::as_i64);
            if let Some(cached) = self.reconcilable_defs.get_mut(oracle_id) {
                let mut changed = false;
                if !is_ub && cached["ubOnlyOracle"] == json!(true) {
                    cached["ubOnlyOracle"] = json!(false);
                    changed = true;
                }
                if incoming_game_changer && cached["isGameChanger"] != json!(true) {
                    cached["isGameChanger"] = json!(true);
                    changed = true;
                }
                if incoming_edhrec_rank.is_some() && cached["edhrecRank"].is_null() {
                    cached["edhrecRank"] = json!(incoming_edhrec_rank);
                    changed = true;
                }
                if changed {
                    let updated = cached.clone();
                    let fully_settled = updated["ubOnlyOracle"] == json!(false)
                        && updated["isGameChanger"] == json!(true)
                        && !updated["edhrecRank"].is_null();
                    if fully_settled {
                        self.reconcilable_defs.remove(oracle_id);
                    }
                    if let Some(existing) = self.pending_definitions.iter_mut().rev().find(|d| {
                        d.get("oracleRef").and_then(Value::as_str) == Some(oracle_ref.as_str())
                    }) {
                        *existing = updated;
                    } else {
                        // Already flushed in an earlier chunk: re-queue the updated definition
                        // so the database upsert reconciles the oracle-level flags.
                        self.pending_definitions.push(updated);
                    }
                }
            }
        }

        let rarity = raw
            .get("rarity")
            .and_then(Value::as_str)
            .filter(|r| {
                matches!(
                    *r,
                    "common" | "uncommon" | "rare" | "mythic" | "special" | "bonus"
                )
            })
            .unwrap_or("common");

        if let Some(statuses) = self.oracle_legalities.get_mut(&oracle_ref) {
            if let Some(leg_map) = raw.get("legalities").and_then(Value::as_object) {
                for (slot, &fmt_key) in DYNAMIC_LEGALITY_FORMATS
                    .iter()
                    .take(SCRYFALL_NATIVE_LEGALITY_COUNT)
                    .enumerate()
                {
                    let incoming =
                        encode_legality_byte(leg_map.get(fmt_key).and_then(Value::as_str));
                    statuses[slot] = merge_printing_legality(statuses[slot], incoming);
                }
                statuses[CANLANDER_SLOT] = match statuses[VINTAGE_SLOT] {
                    b'L' | b'R' => b'L',
                    b'B' => b'B',
                    _ => b'N',
                };
            }
            if crate::formats::is_pre_fire_modern_set(set_code) {
                statuses[PRE_FIRE_MODERN_SLOT] = if self
                    .pre_fire_banlist
                    .contains(&normalize_pre_fire_name(name))
                {
                    b'B'
                } else {
                    b'L'
                };
            }
            if self.crucible_sets.contains(&set_code.to_ascii_uppercase()) {
                statuses[CRUCIBLE_SLOT] = if self
                    .crucible_banlist
                    .contains(&crate::crucible_format::normalize_crucible_card_name(name))
                {
                    b'B'
                } else {
                    b'L'
                };
            }

            // Pauper Commander (PDH) allows any uncommon creature or Background as commander
            // (represented canonically as `restricted` = commander-only), while Scryfall's
            // `legalities.paupercommander` marks non-common cards `not_legal`.
            if rarity == "uncommon"
                && front_type_line.is_some_and(is_pauper_commander_eligible_type)
            {
                self.oracle_uncommon_pdh_eligible.insert(oracle_ref.clone());
            }
            if statuses[COMMANDER_SLOT] == b'L'
                && statuses[PAUPERCOMMANDER_SLOT] == b'N'
                && self.oracle_uncommon_pdh_eligible.contains(&oracle_ref)
            {
                statuses[PAUPERCOMMANDER_SLOT] = b'R';
            }
        }
        let image_ref = raw
            .get("image_uris")
            .and_then(|u| u.get("normal"))
            .and_then(Value::as_str)
            .or_else(|| {
                raw.get("card_faces")
                    .and_then(Value::as_array)
                    .and_then(|faces| faces.first())
                    .and_then(|f| f.get("image_uris"))
                    .and_then(|u| u.get("normal"))
                    .and_then(Value::as_str)
            });
        let back_image_ref = raw
            .get("card_faces")
            .and_then(Value::as_array)
            .and_then(|faces| faces.get(1))
            .and_then(|f| f.get("image_uris"))
            .and_then(|u| u.get("normal"))
            .and_then(Value::as_str);
        let collector_number =
            sanitize_collector_number(raw.get("collector_number").and_then(Value::as_str));
        let language = sanitize_language(raw.get("lang").and_then(Value::as_str));
        let promo_types = json_str_array(raw.get("promo_types"));
        let border_color = raw.get("border_color").and_then(Value::as_str);
        let rules = printing_rules(raw);
        let frame_effects = json_str_array(raw.get("frame_effects"));
        let square_corners = self.policy.is_square_corner_set(set_code);
        let flavor_name = extract_flavor_name(raw);
        let prices = raw.get("prices");

        let finishes: Vec<String> = json_str_array(raw.get("finishes"))
            .into_iter()
            .filter(|f| matches!(f.as_str(), "nonfoil" | "foil" | "etched"))
            .collect();
        let finishes = if finishes.is_empty() {
            vec!["nonfoil".to_owned()]
        } else {
            finishes
        };
        let ext_printing_ref = format!("scryfall:{scryfall_id}");

        for finish in finishes {
            let price_key = match finish.as_str() {
                "foil" => "usd_foil",
                "etched" => "usd_etched",
                _ => "usd",
            };
            let ref_price = sanitize_reference_price_usd(
                prices
                    .and_then(|p| p.get(price_key))
                    .and_then(Value::as_str),
            );

            self.pending_printings.push(json!({
                "oracleRef": oracle_ref,
                "setCode": set_code.to_ascii_uppercase(),
                "externalPrintingRef": ext_printing_ref,
                "rarity": rarity,
                "finish": finish,
                "imageRef": image_ref,
                "collectorNumber": collector_number,
                "language": language,
                "isUniversesBeyond": is_ub,
                "promoTypes": promo_types,
                "borderColor": border_color,
                "printingRules": rules,
                "layout": layout,
                "squareCorners": square_corners,
                "backImageRef": back_image_ref,
                "frameEffects": frame_effects,
                "referencePriceUsd": ref_price,
                "flavorName": flavor_name,
                "printingName": name,
            }));
            self.total_printings += 1;
        }
    }

    fn flush_to_backend(&mut self, backend: &BackendClient, force: bool) -> Result<(), String> {
        let should_flush_defs = force || self.pending_definitions.len() >= CATALOG_DEF_CHUNK_SIZE;
        let should_flush_printings =
            force || self.pending_printings.len() >= CATALOG_PRINTING_CHUNK_SIZE;
        // Always upsert definitions before printings so every printing's oracleRef exists.
        if (should_flush_defs || should_flush_printings) && !self.pending_definitions.is_empty() {
            for chunk in self.pending_definitions.chunks(CATALOG_DEF_CHUNK_SIZE) {
                let _: Value = rpc_with_retry(
                    backend,
                    "upsert_dynamic_catalogue_cards",
                    &json!({ "p_definitions": chunk, "p_printings": [] }),
                    "rpc_upsert_dynamic_catalogue_definitions_failed",
                )?;
            }
            self.pending_definitions.clear();
        }
        if should_flush_printings && !self.pending_printings.is_empty() {
            for chunk in self.pending_printings.chunks(CATALOG_PRINTING_CHUNK_SIZE) {
                let receipt: Value = rpc_with_retry(
                    backend,
                    "upsert_dynamic_catalogue_cards",
                    &json!({ "p_definitions": [], "p_printings": chunk }),
                    "rpc_upsert_dynamic_catalogue_printings_failed",
                )?;
                verify_printing_receipt(chunk, &receipt)?;
            }
            self.pending_printings.clear();
        }
        Ok(())
    }

    fn legality_entries(&self) -> Vec<Value> {
        let mut entries = Vec::with_capacity(self.oracle_legalities.len());
        for (oracle_ref, statuses) in &self.oracle_legalities {
            if statuses.iter().all(|&b| b == b'N') {
                continue;
            }
            let encoded = std::str::from_utf8(statuses).unwrap_or("");
            entries.push(json!({ "o": oracle_ref, "s": encoded }));
        }
        entries
    }

    fn into_batch(self) -> DynamicCatalogueBatch {
        DynamicCatalogueBatch {
            definitions: self.pending_definitions,
            printings: self.pending_printings,
            supported_count: self.supported_count,
            unsupported_count: self.unsupported_count,
            blockers: self.blockers,
        }
    }
}

fn evaluate_and_prepare_scryfall_cards(
    cards: &[Value],
    vocabulary: &CreatureTypeVocabulary,
) -> DynamicCatalogueBatch {
    let mut evaluator = ScryfallStreamEvaluator::new(vocabulary, true);
    for raw in cards {
        evaluator.evaluate_card(raw);
    }
    evaluator.into_batch()
}

struct CountingReader<R> {
    inner: R,
    bytes_read: u64,
    max_bytes: u64,
}

impl<R> CountingReader<R> {
    fn new(inner: R, max_bytes: u64) -> Self {
        Self {
            inner,
            bytes_read: 0,
            max_bytes,
        }
    }
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.bytes_read = self.bytes_read.saturating_add(n as u64);
        if self.bytes_read > self.max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "scryfall_bulk_exceeded_size_bound",
            ));
        }
        Ok(n)
    }
}

fn stream_json_array_elements<R, F>(reader: R, mut on_item: F) -> Result<(), String>
where
    R: Read,
    F: FnMut(Value) -> Result<(), String>,
{
    struct ArrayStreamVisitor<'a, F> {
        on_item: &'a mut F,
        callback_error: &'a mut Option<String>,
    }

    impl<'de, F> Visitor<'de> for ArrayStreamVisitor<'_, F>
    where
        F: FnMut(Value) -> Result<(), String>,
    {
        type Value = ();

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a JSON array of Scryfall card objects")
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            while let Some(item) = seq.next_element::<Value>()? {
                if let Err(err) = (self.on_item)(item) {
                    *self.callback_error = Some(err);
                    return Err(de::Error::custom("stream_callback_aborted"));
                }
            }
            Ok(())
        }
    }

    let mut callback_error: Option<String> = None;
    let mut deserializer = serde_json::Deserializer::from_reader(BufReader::new(reader));
    let result = deserializer.deserialize_seq(ArrayStreamVisitor {
        on_item: &mut on_item,
        callback_error: &mut callback_error,
    });
    if let Some(err) = callback_error {
        return Err(err);
    }
    match result {
        Ok(()) => Ok(()),
        Err(err) => {
            if err
                .to_string()
                .contains("scryfall_bulk_exceeded_size_bound")
            {
                Err("scryfall_bulk_exceeded_size_bound".to_owned())
            } else {
                Err("scryfall_bulk_json_decode_failed".to_owned())
            }
        }
    }
}

fn stream_default_cards_from_reader<R, F>(
    reader: R,
    is_gzip_jsonl: bool,
    max_bytes: u64,
    mut on_card: F,
) -> Result<(), String>
where
    R: Read,
    F: FnMut(Value) -> Result<(), String>,
{
    let counting = CountingReader::new(reader, max_bytes);
    if is_gzip_jsonl {
        let buf_reader = BufReader::new(GzDecoder::new(counting));
        for line in buf_reader.lines() {
            let line = match line {
                Ok(l) => l,
                Err(err) => {
                    if err
                        .to_string()
                        .contains("scryfall_bulk_exceeded_size_bound")
                    {
                        return Err("scryfall_bulk_exceeded_size_bound".to_owned());
                    }
                    return Err("scryfall_bulk_gzip_decode_failed".to_owned());
                }
            };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                on_card(val)?;
            }
        }
        Ok(())
    } else {
        stream_json_array_elements(counting, on_card)
    }
}

fn stream_default_cards_from_uri<F>(
    client: &reqwest::blocking::Client,
    download_uri: &str,
    on_card: F,
) -> Result<(), String>
where
    F: FnMut(Value) -> Result<(), String>,
{
    if !download_uri.starts_with(ALLOWED_DEFAULT_CARDS_PREFIX) {
        return Err("untrusted_scryfall_bulk_uri".to_owned());
    }
    let resp = client
        .get(download_uri)
        .header("Accept", "*/*")
        .send()
        .map_err(|_| "scryfall_bulk_download_failed".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!("scryfall_bulk_http_{}", resp.status().as_u16()));
    }
    stream_default_cards_from_reader(
        resp,
        download_uri.ends_with(".gz"),
        MAX_DEFAULT_CARDS_BYTES,
        on_card,
    )
}

fn build_bulk_download_http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(600))
        .user_agent("SpellwakeAutomation/1.0 (+https://spellwake.com)")
        .build()
        .map_err(|_| "http_client_init_failed".to_owned())
}

/// Stream Scryfall's latest `default-cards` bulk export one card object at a time with size
/// and origin validation, avoiding buffering the full archive in memory.
///
/// # Errors
/// Returns an error string if the Scryfall bulk metadata or archive cannot be fetched/decoded,
/// or if `on_card` returns an error.
pub fn stream_scryfall_default_cards<F>(
    client: &reqwest::blocking::Client,
    on_card: F,
) -> Result<(), String>
where
    F: FnMut(Value) -> Result<(), String>,
{
    let bulk = fetch_json(client, "https://api.scryfall.com/bulk-data/default-cards")?;
    let download_uri = bulk
        .get("jsonl_download_uri")
        .or_else(|| bulk.get("download_uri"))
        .and_then(Value::as_str)
        .ok_or_else(|| "missing_scryfall_default_cards_uri".to_owned())?;
    stream_default_cards_from_uri(client, download_uri, on_card)
}

/// Evaluate a batch of Scryfall card JSON objects through `CataloguePolicy`, Stage 1
/// (`spellwake-oracle-compiler` v2), and Stage 2 (`v2_lowering` + `Program::validate`)
/// on a dedicated 64 MiB-stack compiler thread.
///
/// # Errors
/// Returns an error string if the creature vocabulary cannot be loaded or the compiler thread fails.
pub fn evaluate_scryfall_cards_on_compiler_thread(
    cards: Vec<Value>,
) -> Result<DynamicCatalogueBatch, String> {
    let vocab_for_thread = creature_rules::current()?;
    std::thread::Builder::new()
        .name("spellwake-scryfall-sync-compiler".to_owned())
        .stack_size(SYNC_COMPILER_STACK_BYTES)
        .spawn(move || evaluate_and_prepare_scryfall_cards(&cards, &vocab_for_thread))
        .map_err(|_| "sync_compiler_thread_spawn_failed".to_owned())?
        .join()
        .map_err(|_| "sync_compiler_thread_panicked".to_owned())
}

/// Download Scryfall's latest `default-cards` bulk export with size and origin validation.
///
/// Prefer [`stream_scryfall_default_cards`] for bounded-memory full-archive scans.
///
/// # Errors
/// Returns an error string if the Scryfall bulk metadata or archive cannot be fetched/decoded.
pub fn fetch_scryfall_default_cards(
    client: &reqwest::blocking::Client,
) -> Result<Vec<Value>, String> {
    let mut cards = Vec::new();
    stream_scryfall_default_cards(client, |card| {
        cards.push(card);
        Ok(())
    })?;
    Ok(cards)
}

/// Run the streaming `scryfall_catalog` sync while acquiring and releasing the shared
/// `app.automation_sync_state` lease so external runners (such as GitHub Actions) coordinate
/// safely with Fly.io `pg_cron` wakes and record the completion fingerprint.
///
/// # Errors
/// Returns an error string if the lease RPC fails or the catalog sync fails.
pub fn sync_scryfall_catalog_with_lease(
    backend: &BackendClient,
    owner: &str,
) -> Result<String, String> {
    let acquired = backend
        .rpc::<bool>(
            "acquire_automation_sync_lease",
            &json!({
                "p_domain": "scryfall_catalog",
                "p_owner": owner,
                "p_lease_seconds": 900,
            }),
        )
        .map_err(|e| format!("acquire_automation_sync_lease failed: {e}"))?;
    if !acquired {
        return Ok("skipped_lease_held".to_owned());
    }

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("SpellwakeAutomation/1.0 (+https://spellwake.com)")
        .build()
        .map_err(|_| "http_client_init_failed".to_owned())?;

    let result = sync_scryfall_catalog(&client, backend, None);
    let (ok, revision, err_text) = match &result {
        Ok(rev) => (true, rev.clone(), None),
        Err(msg) => (false, None, Some(msg.clone())),
    };
    backend
        .rpc::<i32>(
            "finish_automation_sync_lease",
            &json!({
                "p_domain": "scryfall_catalog",
                "p_owner": owner,
                "p_ok": ok,
                "p_remote_etag": Value::Null,
                "p_remote_updated_at": revision,
                "p_error": err_text,
            }),
        )
        .map_err(|_| "finish_automation_sync_lease_failed".to_owned())?;

    result.map(|rev| rev.unwrap_or_else(|| "ok".to_owned()))
}

fn scryfall_sync_fingerprint(bulk_updated: &str, vocabulary: &CreatureTypeVocabulary) -> String {
    let crucible_marker = crate::crucible_format::active_legality_fingerprint_at(Utc::now());
    format!(
        "scryfall:{bulk_updated}|compiler:{SUPPORT_COMPILER_REVISION}|legality:{DYNAMIC_LEGALITY_SCHEMA_VERSION}|printing:v1|crucible:{crucible_marker}|rules:{}|vocab:{}",
        vocabulary.rules_revision(),
        vocabulary.id()
    )
}

fn can_skip(
    previous: &str,
    fingerprint: &str,
    vocabulary: &CreatureTypeVocabulary,
) -> Result<bool, String> {
    // Live 205.3m tokens never contain a comma or a pipe. Keep the last
    // accepted membership in the same lease result as its fingerprint.
    if previous
        .split('|')
        .find_map(|s| s.strip_prefix("members:"))
        .is_some_and(|labels| {
            labels
                .split(',')
                .any(|label| vocabulary.resolve_label(label).is_none())
        })
    {
        return Err("catalog_creature_type_removed".to_owned());
    }
    if let Some(revision) = previous.split('|').find_map(|s| s.strip_prefix("rules:"))
        && (revision > vocabulary.rules_revision()
            || (revision == vocabulary.rules_revision()
                && !previous
                    .split('|')
                    .any(|s| s == format!("vocab:{}", vocabulary.id()))))
    {
        return Err("catalog_rules_regression".to_owned());
    }
    Ok(previous == fingerprint || previous.starts_with(&format!("{fingerprint}|")))
}

fn sync_crucible_releases(backend: &BackendClient) -> Result<Option<String>, String> {
    let now = Utc::now();
    let overlays = crate::crucible_format::refresh_published_overlays(backend, true)?;

    let notify_result = backend
        .rpc::<Value>("dispatch_due_crucible_release_notifications", &json!({}))
        .map_err(|err| format!("crucible_notify_failed:{err}"))?;

    let fingerprint = crate::crucible_format::active_legality_fingerprint_at(now);
    let active_sets: Vec<String> = crate::crucible_format::active_set_codes_at(now)
        .into_iter()
        .collect();
    let banned_names: Vec<String> = crate::crucible_format::crucible_banlist_at(now)
        .into_iter()
        .collect();
    let source_ref = format!("crucible-release:{fingerprint}");

    let legality_result = backend
        .rpc::<Value>(
            "publish_crucible_legality",
            &json!({
                "p_source_ref": source_ref,
                "p_set_codes": active_sets,
                "p_banned_names": banned_names,
            }),
        )
        .map_err(|err| format!("crucible_legality_publish_failed:{err}"))?;

    let due_keys: Vec<String> = overlays
        .iter()
        .filter(|rel| {
            chrono::DateTime::parse_from_rfc3339(&rel.effective_at)
                .map(|dt| dt.with_timezone(&Utc) <= now)
                .unwrap_or(false)
        })
        .map(|rel| rel.release_key.clone())
        .collect();

    if !due_keys.is_empty() {
        let _ = backend.rpc::<i32>(
            "mark_crucible_releases_legality_synced",
            &json!({ "p_release_keys": due_keys }),
        );
    }

    tracing::info!(
        %fingerprint,
        ?notify_result,
        ?legality_result,
        "synchronized due Crucible scheduled releases"
    );

    Ok(Some(fingerprint))
}

// Each card expands into up to 18 indexed rows. Bound the work of one
// statement independently of the total number of cards in the snapshot.
const LEGALITY_BATCH_SIZE: usize = 256;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegalityReceipt {
    legality_revision_id: String,
    inserted_rows: u64,
    carried_canlander_points: u64,
}

#[derive(Default)]
struct LegalityPublication {
    revision: Option<String>,
    rows: u64,
    carried_points: u64,
    chunks: usize,
}

fn publish_legality_batches(
    entries: &[Value],
    mut publish: impl FnMut(
        Option<&str>,
        &[Value],
        bool,
    ) -> Result<LegalityReceipt, crate::backend::RpcDiagnosticError>,
) -> Result<LegalityPublication, String> {
    use crate::backend::RpcDiagnosticError;
    let mut result = LegalityPublication::default();
    let mut batch_size = LEGALITY_BATCH_SIZE;
    let mut offset = 0;
    let mut retries = 0;
    while offset < entries.len() {
        let end = (offset + batch_size).min(entries.len());
        let receipt = match publish(
            result.revision.as_deref(),
            &entries[offset..end],
            end == entries.len(),
        ) {
            Ok(receipt) => receipt,
            Err(error) => {
                // A cancelled PostgreSQL statement rolled back. Retry the same
                // offset with less work, keeping successful chunks and revision.
                if matches!(&error, RpcDiagnosticError::Http { pg_code: Some(code), .. } if code == "57014")
                    && end - offset > 32
                {
                    batch_size = (end - offset).div_ceil(2);
                    tracing::warn!(
                        offset,
                        batch_size,
                        "reducing legality batch after database cancellation"
                    );
                    continue;
                }
                if error.is_retryable() && retries + 1 < CATALOG_RPC_BACKOFF_MS.len() {
                    retries += 1;
                    std::thread::sleep(Duration::from_millis(CATALOG_RPC_BACKOFF_MS[retries]));
                    continue;
                }
                return Err(format!(
                    "rpc_publish_dynamic_card_legalities_failed:{}:offset={offset}:size={}",
                    error.safe_tag(),
                    end - offset
                ));
            }
        };
        if receipt.legality_revision_id.trim().is_empty()
            || result
                .revision
                .as_ref()
                .is_some_and(|id| id != &receipt.legality_revision_id)
        {
            return Err("invalid_legality_revision_receipt".to_owned());
        }
        result.revision = Some(receipt.legality_revision_id);
        result.rows += receipt.inserted_rows;
        result.carried_points += receipt.carried_canlander_points;
        result.chunks += 1;
        retries = 0;
        offset = end;
    }
    Ok(result)
}

fn sync_scryfall_catalog(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
    release: Option<&crate::native_game::CommanderRelease>,
) -> Result<Option<String>, String> {
    // Ensure published DB Crucible overlays (scheduled B&R drops / season reveals) are merged
    // before computing the legality fingerprint and deriving Crucible card legality.
    let _ = crate::crucible_format::refresh_published_overlays(backend, true);

    let bulk = fetch_json(client, "https://api.scryfall.com/bulk-data/default-cards")?;
    let bulk_updated = bulk
        .get("updated_at")
        .and_then(Value::as_str)
        .ok_or("missing_scryfall_bulk_revision")?;

    // Fetch the small rules input before deciding whether the large archive can be skipped.
    let vocabulary = creature_rules::current()?;
    let fingerprint = scryfall_sync_fingerprint(bulk_updated, &vocabulary);
    if let Some(prev) = backend
        .rpc::<Option<String>>(
            "read_automation_sync_revision",
            &json!({ "p_domain": "scryfall_catalog" }),
        )
        .map_err(|_| "catalog_revision_unavailable")?
        && can_skip(&prev, &fingerprint, &vocabulary)?
    {
        return Ok(Some(prev));
    }

    let rulings = fetch_json(client, "https://api.scryfall.com/bulk-data/rulings")?;
    let sets = fetch_json(client, "https://api.scryfall.com/sets")?;
    let rulings_updated = rulings
        .get("updated_at")
        .and_then(Value::as_str)
        .unwrap_or("unknown");

    let policy = CataloguePolicy::canonical();
    let empty = Vec::new();
    let set_items = sets.get("data").and_then(Value::as_array).unwrap_or(&empty);
    let mut set_payload = Vec::with_capacity(set_items.len());
    for item in set_items {
        let (Some(id), Some(code), Some(name)) = (
            item.get("id").and_then(Value::as_str),
            item.get("code").and_then(Value::as_str),
            item.get("name").and_then(Value::as_str),
        ) else {
            continue;
        };
        let set_type = item.get("set_type").and_then(Value::as_str);
        let digital = item
            .get("digital")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if policy.classify_set(code, name, set_type, digital) != CardBucket::Collectible {
            continue;
        }
        set_payload.push(json!({
            "externalSetRef": format!("scryfall:set:{}", code.to_ascii_lowercase()),
            "code": code.to_ascii_uppercase(),
            "name": name,
            "setType": set_type,
            "releasedAt": item.get("released_at").and_then(Value::as_str),
            "iconSvgUrl": item.get("icon_svg_uri").and_then(Value::as_str),
            "cardCount": item.get("card_count").and_then(Value::as_i64),
            "scryfallSetId": id,
        }));
    }
    for chunk in set_payload.chunks(CATALOG_DEF_CHUNK_SIZE) {
        let _: i32 = rpc_with_retry(
            backend,
            "upsert_card_sets_metadata",
            &json!({ "p_sets": chunk }),
            "rpc_upsert_card_sets_metadata_failed",
        )?;
    }

    // Stream default-cards one card at a time on a 64 MiB-stack worker thread and flush
    // definitions/printings in bounded batches so peak RAM stays under ~100 MiB.
    let download_uri = bulk
        .get("jsonl_download_uri")
        .or_else(|| bulk.get("download_uri"))
        .and_then(Value::as_str)
        .ok_or_else(|| "missing_scryfall_default_cards_uri".to_owned())?
        .to_owned();
    let bulk_client = build_bulk_download_http_client()?;
    let observed_at = Utc::now();
    let (supported_count, unsupported_count, total_printings, legality_entries, crucible_sets) =
        std::thread::scope(|scope| {
            let vocab_ref = &vocabulary;
            let bulk_client_ref = &bulk_client;
            let download_uri_ref = download_uri.as_str();
            std::thread::Builder::new()
                .name("spellwake-scryfall-sync-compiler".to_owned())
                .stack_size(SYNC_COMPILER_STACK_BYTES)
                .spawn_scoped(scope, move || {
                    let mut evaluator = ScryfallStreamEvaluator::new(vocab_ref, false);
                    stream_default_cards_from_uri(bulk_client_ref, download_uri_ref, |card| {
                        evaluator.evaluate_card(&card);
                        evaluator.flush_to_backend(backend, false)
                    })?;
                    evaluator.flush_to_backend(backend, true)?;
                    let legality_entries = evaluator.legality_entries();
                    Ok::<_, String>((
                        evaluator.supported_count,
                        evaluator.unsupported_count,
                        evaluator.total_printings,
                        legality_entries,
                        evaluator.crucible_sets,
                    ))
                })
                .map_err(|_| "sync_compiler_thread_spawn_failed".to_owned())?
                .join()
                .map_err(|_| "sync_compiler_thread_panicked".to_owned())?
        })?;

    let mut legality_rows_published = 0u64;
    if !legality_entries.is_empty() {
        let source_ref = format!("scryfall:dynamic:{bulk_updated}");
        let publication =
            publish_legality_batches(&legality_entries, |revision, entries, finalize| {
                backend.rpc_diagnostic(
                    "publish_dynamic_card_legalities_chunk",
                    &json!({
                        "p_legality_revision_id": revision,
                        "p_source_ref": source_ref,
                        "p_format_keys": DYNAMIC_LEGALITY_FORMATS,
                        "p_entries": entries,
                        "p_finalize": finalize,
                    }),
                )
            })?;
        legality_rows_published = publication.rows;
        membership::publish(
            backend,
            "crucible",
            &crucible_sets
                .into_iter()
                .map(|code| (code.clone(), code))
                .collect(),
            &[],
            observed_at,
        )?;
        tracing::info!(
            legality_revision_id = publication.revision.as_deref().unwrap_or("none"),
            legality_rows_published,
            carried_points = publication.carried_points,
            total_chunks = publication.chunks,
            "published all-format dynamic card legalities from scryfall catalog"
        );
    }

    if let Ok(reconciled) = backend.rpc::<Value>(
        "reconcile_ai_system_pool_legality",
        &json!({
            "p_commander_legality": release.map(|r| r.legality_revision_id),
        }),
    ) {
        tracing::info!(
            ?reconciled,
            "reconciled ai_system_pool after scryfall catalog sync"
        );
    }

    Ok(Some(format!(
        "{fingerprint}|rulings:{rulings_updated}|sets:{}|supported:{supported_count}|unsupported:{unsupported_count}|printings:{total_printings}|legality_rows:{legality_rows_published}|members:{}",
        set_payload.len(),
        vocabulary.members().join(","),
    )))
}

fn infer_supply_tier(set_type: &str, set_code: &str, name: &str) -> (&'static str, u32) {
    let lower_name = name.to_ascii_lowercase();
    let upper_code = set_code.to_ascii_uppercase();
    let tier = if matches!(
        upper_code.as_str(),
        "LEA" | "LEB" | "2ED" | "ARN" | "ATQ" | "LEG" | "CED" | "CEI" | "30A"
    ) || matches!(set_type, "masters" | "memorabilia" | "vault" | "spellbook")
        || lower_name.contains("masters")
        || lower_name.contains("remastered")
    {
        PrintRunSupplyTier::LimitedCollector
    } else if matches!(
        set_type,
        "draft_innovation" | "commander" | "funny" | "jumpstart"
    ) || lower_name.contains("horizons")
        || lower_name.contains("commander")
    {
        PrintRunSupplyTier::InnovationSupplemental
    } else {
        PrintRunSupplyTier::StandardPremier
    };
    let label = match tier {
        PrintRunSupplyTier::StandardPremier => "standard_premier",
        PrintRunSupplyTier::InnovationSupplemental => "innovation_supplemental",
        PrintRunSupplyTier::LimitedCollector => "limited_collector",
    };
    (label, tier.relative_supply_ratio_bps())
}

fn phase_db_label(phase: AutomatedReleasePhase) -> &'static str {
    match phase {
        AutomatedReleasePhase::Announced => "announced",
        AutomatedReleasePhase::SpoilerOpenPlayOnly => "spoiler_open_play_only",
        AutomatedReleasePhase::SpoilerPhantomPreview => "spoiler_phantom_preview",
        AutomatedReleasePhase::AwaitingCollationVerification => "awaiting_collation_verification",
        AutomatedReleasePhase::PrePrereleaseLive => "pre_prerelease_live",
    }
}

fn sync_mtgjson_sealed(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
) -> Result<Option<String>, String> {
    let meta = fetch_json(client, "https://mtgjson.com/api/v5/Meta.json")?;
    let set_list = fetch_json(client, "https://mtgjson.com/api/v5/SetList.json")?;
    let scryfall_sets = fetch_json(client, "https://api.scryfall.com/sets")?;

    let version = meta
        .pointer("/data/version")
        .and_then(Value::as_str)
        .unwrap_or("5");
    let date = meta
        .pointer("/data/date")
        .and_then(Value::as_str)
        .unwrap_or("unknown");

    let mut mtg_by_code: BTreeMap<String, (u32, bool)> = BTreeMap::new();
    if let Some(items) = set_list.get("data").and_then(Value::as_array) {
        for item in items {
            if let Some(code) = item.get("code").and_then(Value::as_str) {
                let expected = item
                    .get("totalSetSize")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(200);
                let has_sealed = item
                    .get("sealedProduct")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty());
                mtg_by_code.insert(code.to_ascii_uppercase(), (expected, has_sealed));
            }
        }
    }

    let now_unix_day = Utc::now().timestamp().div_euclid(86_400);
    let mut schedules = Vec::new();
    if let Some(items) = scryfall_sets.get("data").and_then(Value::as_array) {
        for s in items {
            let Some(set_type) = s.get("set_type").and_then(Value::as_str) else {
                continue;
            };
            if !matches!(
                set_type,
                "core" | "expansion" | "masters" | "draft_innovation" | "commander" | "funny"
            ) {
                continue;
            }
            let (Some(code), Some(name), Some(released_at)) = (
                s.get("code").and_then(Value::as_str),
                s.get("name").and_then(Value::as_str),
                s.get("released_at").and_then(Value::as_str),
            ) else {
                continue;
            };
            let upper = code.to_ascii_uppercase();
            if !(2..=16).contains(&upper.len()) || !upper.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                continue;
            }
            let Ok(release_date) = NaiveDate::parse_from_str(released_at, "%Y-%m-%d") else {
                continue;
            };
            let global_release_unix_day = release_date
                .and_hms_opt(0, 0, 0)
                .map(|dt| dt.and_utc().timestamp().div_euclid(86_400))
                .unwrap_or(now_unix_day);
            let spoiled = s
                .get("card_count")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0);
            let (expected_size, has_collation) = mtg_by_code
                .get(&upper)
                .copied()
                .unwrap_or((spoiled.max(200), false));
            let expected_size = expected_size.max(15);
            let phase = evaluate_automated_release_phase(
                &IncomingReleaseScheduleInput {
                    set_code: upper.clone(),
                    set_name: name.to_owned(),
                    global_release_unix_day,
                    spoiled_card_count: spoiled,
                    expected_set_size: expected_size,
                    has_verified_collation_sheets: has_collation,
                },
                now_unix_day,
            );
            let (supply_tier, ratio_bps) = infer_supply_tier(set_type, &upper, name);
            schedules.push(json!({
                "setCode": upper,
                "setName": name,
                "setType": set_type,
                "globalReleaseDate": released_at,
                "supplyTier": supply_tier,
                "relativeSupplyRatioBps": ratio_bps,
                "spoiledCardCount": spoiled,
                "expectedSetSize": expected_size,
                "hasVerifiedCollationSheets": has_collation,
                "phase": phase_db_label(phase),
            }));
        }
    }

    for chunk in schedules.chunks(200) {
        let _: i32 = backend
            .rpc(
                "upsert_automated_release_schedules",
                &json!({ "p_schedules": chunk }),
            )
            .map_err(|_| "rpc_upsert_automated_release_schedules_failed".to_owned())?;
    }

    // Automatically ingest per-set MTGJSON booster collation sheets & pack order
    // for any newly released or uncollated sealed products.
    let collated = sync_uncollated_sealed_products(client, backend).unwrap_or(0);

    Ok(Some(format!(
        "mtgjson:{version}:{date}:releases-{}:collated-{collated}",
        schedules.len()
    )))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct UncollatedSetBatch {
    set_code: String,
    products: Vec<UncollatedSealedProduct>,
    printings: Vec<SetPrintingRef>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct UncollatedSealedProduct {
    id: String,
    sku_key: String,
    title: String,
    product_line: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetPrintingRef {
    id: String,
    scryfall_id: String,
    finish: String,
}

fn match_mtgjson_booster_key<'a>(
    sku_key: &str,
    title: &str,
    product_line: &str,
    available_keys: &'a [String],
) -> Option<&'a str> {
    let has = |target: &str| {
        available_keys
            .iter()
            .find(|k| k.as_str() == target)
            .map(String::as_str)
    };
    let sku = sku_key.to_ascii_lowercase();
    let title_lower = title.to_ascii_lowercase();

    if sku.contains("collector") && sku.contains("sample") {
        return has("collector-sample");
    }
    if product_line == "collector_booster" || sku.contains("collector") {
        return has("collector").or_else(|| has("collector-jp"));
    }
    if sku.contains("promo") || product_line == "promo_pack" {
        return has("promo");
    }
    if sku.contains("prerelease") || product_line == "prerelease_pack" {
        return has("prerelease");
    }
    if product_line == "set_booster" || sku.contains("set-booster") {
        return has("set");
    }
    if product_line == "play_booster" {
        if sku.contains("value-booster") || sku.contains("nightmare") {
            return None;
        }
        return has("play").or_else(|| has("default"));
    }
    if product_line == "draft_booster" {
        return has("draft").or_else(|| has("default"));
    }
    if product_line == "tournament_pack" {
        return has("tournament");
    }
    if product_line == "jumpstart_booster" {
        return has("jumpstart");
    }
    if product_line == "theme_booster" {
        return available_keys
            .iter()
            .find(|k| k.starts_with("theme"))
            .map(String::as_str);
    }
    if title_lower.contains("booster") {
        return has("default")
            .or_else(|| has("play"))
            .or_else(|| has("draft"));
    }
    None
}

fn resolve_sheet_finish_kind(
    sheet_key: &str,
    sheet_is_foil: bool,
    sample_promos: &std::collections::BTreeSet<String>,
) -> &'static str {
    let lower = sheet_key.to_ascii_lowercase();
    let is_foil = sheet_is_foil
        || lower.contains("foil")
        || lower.contains("etched")
        || lower.contains("textured")
        || lower.contains("gilded")
        || lower.contains("halo")
        || lower.contains("galaxy")
        || lower.contains("surge")
        || lower.contains("confetti")
        || lower.contains("fractured")
        || lower.contains("raised")
        || lower.contains("ripple")
        || lower.contains("oilslick")
        || lower.contains("oil_slick")
        || lower.contains("neonink")
        || lower.contains("neon_ink")
        || lower.contains("doublerainbow")
        || lower.contains("silverscroll")
        || lower.contains("firstplace");

    if !is_foil {
        return "nonfoil";
    }
    if lower.contains("etched") || sample_promos.contains("etched") {
        return "etched";
    }
    if lower.contains("fractured") || sample_promos.contains("fracturefoil") {
        return "fractured";
    }
    if lower.contains("textured") || sample_promos.contains("textured") {
        return "textured";
    }
    if lower.contains("raised") || sample_promos.contains("raisedfoil") {
        return "raised_foil";
    }
    if lower.contains("galaxy") || sample_promos.contains("galaxyfoil") {
        return "galaxy";
    }
    if lower.contains("surge") || sample_promos.contains("surgefoil") {
        return "surge";
    }
    if lower.contains("halo") || sample_promos.contains("halofoil") {
        return "halo";
    }
    if lower.contains("gilded") || sample_promos.contains("gilded") {
        return "gilded";
    }
    if lower.contains("confetti") || sample_promos.contains("confettifoil") {
        return "confetti";
    }
    if lower.contains("oilslick")
        || lower.contains("oil_slick")
        || sample_promos.contains("oilslick")
    {
        return "oil_slick";
    }
    if lower.contains("doublerainbow") || sample_promos.contains("doublerainbow") {
        return "double_rainbow";
    }
    if lower.contains("ripple") || sample_promos.contains("ripplefoil") {
        return "ripple";
    }
    if lower.contains("firstplace") || sample_promos.contains("firstplacefoil") {
        return "first_place";
    }
    if lower.contains("silverscroll") || sample_promos.contains("silverscroll") {
        return "silver_scroll";
    }
    if lower.contains("neon") || sample_promos.iter().any(|p| p.starts_with("neonink")) {
        return "neon_ink";
    }
    if sample_promos.contains("stepandcompleat")
        || sample_promos.contains("manafoil")
        || sample_promos.contains("dragonscale")
    {
        return "pattern_foil";
    }
    "traditional"
}

fn resolve_reveal_chapter(product_line: &str, sheet_key: &str, is_foil: bool) -> u8 {
    let k = sheet_key.to_ascii_lowercase();
    let is_land = k.contains("land") || k.contains("basic");
    let is_common = k.contains("common") && !k.contains("uncommon");
    let is_uncommon = k.contains("uncommon");
    let is_rare_mythic = k.contains("rare") || k.contains("mythic") || k.contains("rm");
    let is_showcase_or_fun = k.contains("showcase")
        || k.contains("borderless")
        || k.contains("extended")
        || k.contains("retro")
        || k.contains("commander")
        || k.contains("boosterfun")
        || k.contains("headturner")
        || k.contains("serialized")
        || k.contains("textured")
        || k.contains("specialguest")
        || k.contains("guest");
    let is_list = k.contains("list") || k.contains("specialguest");
    let is_wildcard = k.contains("wildcard");
    let is_reprint_or_bonus = k.contains("reprint")
        || k.contains("bonus")
        || k.contains("archive")
        || k.contains("enchanting")
        || k.contains("breaking")
        || k.contains("bigscore")
        || k.contains("multiverse")
        || k.contains("timeshifted")
        || k.contains("dfc")
        || k.contains("lesson");

    match product_line {
        "collector_booster" => {
            if is_common {
                0
            } else if is_uncommon {
                1
            } else if is_land {
                2
            } else if is_foil && is_rare_mythic && !is_showcase_or_fun {
                3
            } else if !is_foil && is_showcase_or_fun && !is_rare_mythic {
                4
            } else if is_foil && is_showcase_or_fun && !is_rare_mythic {
                5
            } else if !is_foil && (is_showcase_or_fun || is_rare_mythic) {
                6
            } else if k.contains("serialized") || k.contains("textured") || k.contains("fractured")
            {
                8
            } else {
                7
            }
        }
        "play_booster" => {
            if is_common && !is_foil {
                0
            } else if is_list && !is_foil {
                1
            } else if is_uncommon && !is_foil {
                2
            } else if is_reprint_or_bonus && !is_foil {
                3
            } else if is_wildcard && !is_foil {
                4
            } else if is_rare_mythic && !is_foil {
                5
            } else if is_foil && !is_land {
                6
            } else if is_land {
                7
            } else if is_foil {
                6
            } else {
                4
            }
        }
        "set_booster" => {
            if is_land {
                0
            } else if is_common && !is_foil {
                1
            } else if is_uncommon && !is_foil {
                2
            } else if is_showcase_or_fun && !is_foil && !is_rare_mythic {
                3
            } else if is_wildcard && !is_foil {
                4
            } else if is_rare_mythic && !is_foil {
                5
            } else if is_foil {
                6
            } else if is_list {
                7
            } else {
                4
            }
        }
        "promo_pack" | "prerelease_pack" => {
            if is_common {
                0
            } else if is_uncommon {
                1
            } else if is_rare_mythic && !is_foil {
                2
            } else {
                3
            }
        }
        _ => {
            if is_common && !is_foil {
                0
            } else if is_uncommon && !is_foil {
                1
            } else if is_rare_mythic && !is_foil {
                2
            } else if is_reprint_or_bonus && !is_foil {
                3
            } else if is_foil && !is_land {
                4
            } else if is_land {
                5
            } else if is_foil {
                4
            } else {
                3
            }
        }
    }
}

type CardMetaMap = BTreeMap<String, (String, Vec<String>)>;

fn extract_mtgjson_card_meta(set_json: &Value, card_meta: &mut CardMetaMap) {
    let Some(cards) = set_json.pointer("/data/cards").and_then(Value::as_array) else {
        return;
    };
    for card in cards {
        let (Some(uuid), Some(scry_id)) = (
            card.get("uuid").and_then(Value::as_str),
            card.pointer("/identifiers/scryfallId")
                .and_then(Value::as_str),
        ) else {
            continue;
        };
        let promos: Vec<String> = card
            .get("promoTypes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_lowercase)
                    .collect()
            })
            .unwrap_or_default();
        card_meta.insert(uuid.to_owned(), (scry_id.to_ascii_lowercase(), promos));
    }
}

fn collect_external_source_sets(
    parent_set_code: &str,
    boosters_obj: &serde_json::Map<String, Value>,
    products: &[UncollatedSealedProduct],
    available_keys: &[String],
) -> std::collections::BTreeSet<String> {
    let parent_upper = parent_set_code.to_ascii_uppercase();
    let mut external = std::collections::BTreeSet::new();
    for product in products {
        let Some(booster_key) = match_mtgjson_booster_key(
            &product.sku_key,
            &product.title,
            &product.product_line,
            available_keys,
        ) else {
            continue;
        };
        let Some(source_codes) = boosters_obj
            .get(booster_key)
            .and_then(|def| def.get("sourceSetCodes"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for code in source_codes.iter().filter_map(Value::as_str) {
            let upper = code.trim().to_ascii_uppercase();
            if !upper.is_empty() && upper != parent_upper {
                external.insert(upper);
            }
        }
    }
    external
}

fn sync_uncollated_sealed_products(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
) -> Result<usize, String> {
    let batches: Vec<UncollatedSetBatch> = backend
        .rpc("list_uncollated_sealed_products", &json!({ "p_limit": 12 }))
        .map_err(|_| "rpc_list_uncollated_sealed_products_failed".to_owned())?;

    let mut total_collated = 0usize;
    let mut external_set_cache: BTreeMap<String, CardMetaMap> = BTreeMap::new();

    for batch in batches {
        if batch.products.is_empty() || batch.printings.is_empty() {
            continue;
        }
        let url = format!("https://mtgjson.com/api/v5/{}.json", batch.set_code);
        let Ok(set_json) = fetch_json(client, &url) else {
            continue;
        };
        let Some(boosters_obj) = set_json.pointer("/data/booster").and_then(Value::as_object)
        else {
            continue;
        };
        let available_keys: Vec<String> = boosters_obj.keys().cloned().collect();
        if available_keys.is_empty() {
            continue;
        }

        // Index MTGJSON card UUID -> (scryfallId, promoTypes) for parent set.
        let mut card_meta: CardMetaMap = BTreeMap::new();
        extract_mtgjson_card_meta(&set_json, &mut card_meta);

        // Also index any cross-set bonus/insert sheets (EXP, MPS, STA, SPG, PLST, commander decks, etc.)
        // declared in MTGJSON `sourceSetCodes`, caching secondary sets across batches.
        let external_sets = collect_external_source_sets(
            &batch.set_code,
            boosters_obj,
            &batch.products,
            &available_keys,
        );
        for ext_code in external_sets {
            let ext_meta = external_set_cache
                .entry(ext_code.clone())
                .or_insert_with(|| {
                    let mut map = CardMetaMap::new();
                    let ext_url = format!("https://mtgjson.com/api/v5/{ext_code}.json");
                    if let Ok(ext_json) = fetch_json(client, &ext_url) {
                        extract_mtgjson_card_meta(&ext_json, &mut map);
                    }
                    map
                });
            for (uuid, meta) in ext_meta {
                card_meta
                    .entry(uuid.clone())
                    .or_insert_with(|| meta.clone());
            }
        }

        // Index set printings by (scryfallId, isFoil) and fallback by scryfallId.
        let mut by_scry_finish: BTreeMap<(String, bool), String> = BTreeMap::new();
        let mut by_scry_any: BTreeMap<String, String> = BTreeMap::new();
        for p in &batch.printings {
            let is_foil = p.finish != "nonfoil" && p.finish != "non-foil";
            by_scry_finish.insert((p.scryfall_id.clone(), is_foil), p.id.clone());
            if !by_scry_any.contains_key(&p.scryfall_id) || !is_foil {
                by_scry_any.insert(p.scryfall_id.clone(), p.id.clone());
            }
        }

        // Resolve any cross-set scryfallIds referenced by this batch's booster sheets.
        let mut missing_scry_ids: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for product in &batch.products {
            let Some(booster_key) = match_mtgjson_booster_key(
                &product.sku_key,
                &product.title,
                &product.product_line,
                &available_keys,
            ) else {
                continue;
            };
            let Some(sheets_obj) = boosters_obj
                .get(booster_key)
                .and_then(|d| d.get("sheets"))
                .and_then(Value::as_object)
            else {
                continue;
            };
            for sheet_val in sheets_obj.values() {
                let Some(cards_obj) = sheet_val.get("cards").and_then(Value::as_object) else {
                    continue;
                };
                for uuid in cards_obj.keys() {
                    if let Some((scry_id, _)) = card_meta.get(uuid)
                        && !by_scry_any.contains_key(scry_id)
                    {
                        missing_scry_ids.insert(scry_id.clone());
                    }
                }
            }
        }

        if !missing_scry_ids.is_empty() {
            let all_missing: Vec<String> = missing_scry_ids.into_iter().collect();
            for chunk in all_missing.chunks(1000) {
                if let Ok(extra_printings) = backend.rpc::<Vec<SetPrintingRef>>(
                    "resolve_printings_by_scryfall_ids",
                    &json!({ "p_scryfall_ids": chunk }),
                ) {
                    for p in extra_printings {
                        let is_foil = p.finish != "nonfoil" && p.finish != "non-foil";
                        by_scry_finish.insert((p.scryfall_id.clone(), is_foil), p.id.clone());
                        if !by_scry_any.contains_key(&p.scryfall_id) || !is_foil {
                            by_scry_any.insert(p.scryfall_id.clone(), p.id.clone());
                        }
                    }
                }
            }
        }

        for product in &batch.products {
            let Some(booster_key) = match_mtgjson_booster_key(
                &product.sku_key,
                &product.title,
                &product.product_line,
                &available_keys,
            ) else {
                continue;
            };
            let Some(def) = boosters_obj.get(booster_key) else {
                continue;
            };
            let (Some(variants_arr), Some(sheets_obj)) = (
                def.get("boosters").and_then(Value::as_array),
                def.get("sheets").and_then(Value::as_object),
            ) else {
                continue;
            };

            let mut resolved_chapters: BTreeMap<String, u8> = BTreeMap::new();
            let mut sheets_payload: Vec<Value> = Vec::new();

            for (sheet_key, sheet_val) in sheets_obj {
                let Some(cards_obj) = sheet_val.get("cards").and_then(Value::as_object) else {
                    continue;
                };
                let sheet_foil = sheet_val
                    .get("foil")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mut sample_promos = std::collections::BTreeSet::new();
                for uuid in cards_obj.keys().take(12) {
                    if let Some((_, promos)) = card_meta.get(uuid) {
                        for promo in promos {
                            sample_promos.insert(promo.clone());
                        }
                    }
                }
                let finish_kind = resolve_sheet_finish_kind(sheet_key, sheet_foil, &sample_promos);
                let is_foil = finish_kind != "nonfoil";
                let chapter = resolve_reveal_chapter(&product.product_line, sheet_key, is_foil);

                let mut entries_map: BTreeMap<String, u64> = BTreeMap::new();
                for (uuid, weight_val) in cards_obj {
                    let Some((scry_id, _)) = card_meta.get(uuid) else {
                        continue;
                    };
                    let Some(printing_id) = by_scry_finish
                        .get(&(scry_id.clone(), is_foil))
                        .or_else(|| by_scry_any.get(scry_id))
                    else {
                        continue;
                    };
                    let w = weight_val.as_u64().unwrap_or(1).max(1);
                    *entries_map.entry(printing_id.clone()).or_insert(0) += w;
                }
                if entries_map.is_empty() {
                    continue;
                }
                let total_weight: u64 = entries_map.values().sum();
                let entries: Vec<Value> = entries_map
                    .into_iter()
                    .map(|(printing_id, weight)| json!({ "printingId": printing_id, "weight": weight }))
                    .collect();

                resolved_chapters.insert(sheet_key.clone(), chapter);
                sheets_payload.push(json!({
                    "sheetKey": sheet_key,
                    "entries": entries,
                    "totalWeight": total_weight,
                    "isFoil": is_foil,
                    "finishKind": finish_kind,
                    "isFixed": sheet_val.get("fixed").and_then(Value::as_bool).unwrap_or(false),
                    "balanceColors": sheet_val.get("balanceColors").and_then(Value::as_bool).unwrap_or(false),
                    "allowDuplicates": sheet_val.get("allowDuplicates").and_then(Value::as_bool).unwrap_or(false),
                    "revealChapter": chapter,
                }));
            }

            let mut variants_payload: Vec<Value> = Vec::new();
            let mut total_variant_weight: u64 = 0;

            for variant in variants_arr {
                let Some(contents_obj) = variant.get("contents").and_then(Value::as_object) else {
                    continue;
                };
                let mut slots: Vec<(u8, String, u64)> = Vec::new();
                let mut all_resolved = true;
                for (sheet_key, count_val) in contents_obj {
                    let count = count_val.as_u64().unwrap_or(0);
                    if count == 0 {
                        continue;
                    }
                    if let Some(&chapter) = resolved_chapters.get(sheet_key) {
                        slots.push((chapter, sheet_key.clone(), count));
                    } else {
                        all_resolved = false;
                    }
                }
                if slots.is_empty() {
                    continue;
                }
                slots.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                let card_sum: u64 = slots.iter().map(|s| s.2).sum();
                if all_resolved || card_sum >= 8 {
                    let weight = variant
                        .get("weight")
                        .and_then(Value::as_u64)
                        .unwrap_or(1)
                        .max(1);
                    total_variant_weight = total_variant_weight.saturating_add(weight);
                    let slots_json: Vec<Value> = slots
                        .into_iter()
                        .map(|(chapter, sheet_key, count)| {
                            json!({
                                "sheetKey": sheet_key,
                                "count": count,
                                "chapter": chapter,
                            })
                        })
                        .collect();
                    variants_payload.push(json!({
                        "weight": weight,
                        "slots": slots_json,
                    }));
                }
            }

            if variants_payload.is_empty() || sheets_payload.is_empty() {
                continue;
            }

            let payload = json!({
                "sealedProductId": product.id,
                "boosterConfig": {
                    "boosterKey": booster_key,
                    "totalWeight": total_variant_weight,
                    "variants": variants_payload,
                },
                "sheets": sheets_payload,
            });

            if backend
                .rpc::<i32>(
                    "upsert_sealed_product_collation",
                    &json!({ "p_payload": payload }),
                )
                .is_ok()
            {
                total_collated += 1;
            }
        }
    }

    Ok(total_collated)
}

fn sync_sealed_msrp(client: &reqwest::blocking::Client) -> Result<Option<String>, String> {
    let meta = fetch_json(client, "https://mtgjson.com/api/v5/Meta.json")?;
    let date = meta
        .pointer("/data/date")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let head = client
        .head("https://mtgjson.com/api/v5/AllPricesToday.json")
        .send()
        .map_err(|_| "all_prices_today_head_failed".to_owned())?;
    if !head.status().is_success() {
        return Err(format!("all_prices_today_http_{}", head.status().as_u16()));
    }
    Ok(Some(format!("mtgjson-prices:{date}")))
}

fn fetch_scryfall_query_names(
    client: &reqwest::blocking::Client,
    query: &str,
) -> Result<Vec<String>, String> {
    let mut names = BTreeSet::new();
    visit_scryfall_search(client, query, |card| {
        if let Some(name) = card.get("name").and_then(Value::as_str) {
            names.insert(normalize_card_name(name));
        }
        Ok(())
    })?;
    Ok(names.into_iter().collect())
}

fn visit_scryfall_search(
    client: &reqwest::blocking::Client,
    query: &str,
    mut visit: impl FnMut(&Value) -> Result<(), String>,
) -> Result<(), String> {
    let mut expected = None;
    let mut received = 0;
    let mut next_url = Some(format!(
        "https://api.scryfall.com/cards/search?q={}&unique=cards",
        url_encode_query(query)
    ));
    let mut pages = 0usize;
    while let Some(url) = next_url {
        if pages >= MAX_SCRYFALL_SEARCH_PAGES {
            return Err("scryfall_search_pagination_limit_exceeded".to_owned());
        }
        if pages > 0 {
            std::thread::sleep(Duration::from_millis(SCRYFALL_PACE_MS));
        }
        pages += 1;
        let page = fetch_json(client, &url)?;
        if pages == 1 {
            expected = page.get("total_cards").and_then(Value::as_u64);
        }
        let items = page
            .get("data")
            .and_then(Value::as_array)
            .ok_or("scryfall_search_missing_cards")?;
        for card in items {
            visit(card)?;
        }
        received += items.len();
        let has_more = page
            .get("has_more")
            .and_then(Value::as_bool)
            .ok_or("scryfall_search_missing_pagination")?;
        next_url = if has_more {
            Some(
                page.get("next_page")
                    .and_then(Value::as_str)
                    .filter(|url| url.starts_with("https://api.scryfall.com/cards/search?"))
                    .ok_or("scryfall_search_invalid_next_page")?
                    .to_owned(),
            )
        } else {
            None
        };
    }
    if expected != Some(received as u64) || received == 0 {
        return Err("scryfall_search_incomplete".to_owned());
    }
    Ok(())
}

fn url_encode_query(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            other => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

fn normalize_card_name(raw: &str) -> String {
    crate::commander_brackets::normalize_card_lookup_name(raw)
}

const SPELLBOOK_TWO_CARD_API_PREFIX: &str = "https://backend.commanderspellbook.com/";
const SPELLBOOK_TWO_CARD_API_URL: &str = "https://backend.commanderspellbook.com/variants/?format=json&limit=100&q=cards%3D2+legal%3Acommander";
const MAX_SPELLBOOK_PAGES: usize = 150;
const SPELLBOOK_PACE_MS: u64 = 40;

fn extract_spellbook_two_card_combos(
    variants: &[Value],
    combos_map: &mut BTreeMap<(String, String), bool>,
) {
    for item in variants {
        let Some(uses) = item.get("uses").and_then(Value::as_array) else {
            continue;
        };
        if uses.len() != 2 {
            continue;
        }
        if item
            .pointer("/legalities/commander")
            .and_then(Value::as_bool)
            == Some(false)
        {
            continue;
        }
        let mut names = Vec::with_capacity(2);
        for u in uses {
            let card_val = u.get("card");
            let name = card_val
                .and_then(Value::as_str)
                .or_else(|| card_val.and_then(|c| c.get("name")).and_then(Value::as_str));
            if let Some(n) = name {
                names.push(normalize_card_name(n));
            }
        }
        if names.len() != 2 || names[0] == names[1] {
            continue;
        }
        let pair = if names[0] < names[1] {
            (names[0].clone(), names[1].clone())
        } else {
            (names[1].clone(), names[0].clone())
        };
        let bracket_tag = item
            .get("bracketTag")
            .or_else(|| item.get("bracket_tag"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_uppercase();
        let mana_needed = item
            .get("manaNeeded")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let easy_prereq = item.get("easyPrerequisites").is_some_and(|v| {
            v.as_bool().unwrap_or(false) || v.as_str().is_some_and(|s| !s.trim().is_empty())
        });
        let early = matches!(bracket_tag.as_str(), "R" | "S")
            || easy_prereq
            || mana_needed.is_some_and(|m| m.len() <= 6);
        let entry = combos_map.entry(pair).or_insert(early);
        if early {
            *entry = true;
        }
    }
}

fn fetch_spellbook_two_card_combos(
    client: &reqwest::blocking::Client,
) -> Result<BTreeMap<(String, String), bool>, String> {
    let mut combos_map: BTreeMap<(String, String), bool> = BTreeMap::new();
    let mut next_url = Some(SPELLBOOK_TWO_CARD_API_URL.to_owned());

    for page_idx in 0..MAX_SPELLBOOK_PAGES {
        let Some(url) = next_url.take() else {
            break;
        };
        if !url.starts_with(SPELLBOOK_TWO_CARD_API_PREFIX) {
            return Err("untrusted_spellbook_next_url".to_owned());
        }
        if page_idx > 0 {
            std::thread::sleep(Duration::from_millis(SPELLBOOK_PACE_MS));
        }
        let page = fetch_json(client, &url)?;
        let results = page
            .get("results")
            .and_then(Value::as_array)
            .or_else(|| page.as_array())
            .ok_or_else(|| "spellbook_variants_missing".to_owned())?;
        extract_spellbook_two_card_combos(results, &mut combos_map);
        next_url = page
            .get("next")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
    }

    Ok(combos_map)
}

fn sync_commander_brackets(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
    release: Option<&crate::native_game::CommanderRelease>,
) -> Result<Option<String>, String> {
    // Sequential paced Scryfall queries (respecting Scryfall's 50-100ms policy).
    // Publish the complete Game Changer list before unrelated tag or combo queries.
    let game_changers = membership::sync_game_changers(client, backend)?;
    std::thread::sleep(Duration::from_millis(SCRYFALL_PACE_MS));
    let mld = fetch_scryfall_query_names(client, "otag:mass-land-denial f:commander")?;
    std::thread::sleep(Duration::from_millis(SCRYFALL_PACE_MS));
    let extra_turns = fetch_scryfall_query_names(client, "otag:extra-turn f:commander")?;
    std::thread::sleep(Duration::from_millis(SCRYFALL_PACE_MS));
    let tutors = fetch_scryfall_query_names(client, "otag:tutor -t:land f:commander")?;
    let permanent_fast_mana = crate::commander_brackets::default_permanent_fast_mana_card_names();

    // Query Commander Spellbook's filtered 2-card API (~4k combos, <5 MiB RAM)
    // instead of buffering the 800+ MiB full variants.json bulk file.
    let combos_map = fetch_spellbook_two_card_combos(client)?;

    if mld.len() < 15 || extra_turns.len() < 15 || tutors.len() < 20 || combos_map.len() < 10 {
        return Err("commander_bracket_manifest_below_sanity_floor".to_owned());
    }

    let combos_json: Vec<Value> = combos_map
        .into_iter()
        .map(|((card_a, card_b), early_game)| {
            json!({
                "cardA": card_a,
                "cardB": card_b,
                "earlyGame": early_game,
            })
        })
        .collect();

    let canonical = serde_json::to_string(&json!({
        "mldCardNames": mld,
        "extraTurnCardNames": extra_turns,
        "nonlandTutorCardNames": tutors,
        "permanentFastManaCardNames": permanent_fast_mana,
        "twoCardCombos": combos_json,
        "gameChangerOracleIds": game_changers.keys().collect::<Vec<_>>(),
        "gameChangerCount": game_changers.len(),
    }))
    .map_err(|_| "manifest_serialize_failed".to_owned())?;
    let digest_bytes = Sha256::digest(canonical.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest_bytes {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    let source_digest = format!("sha256:{hex}");
    let now_iso = Utc::now().to_rfc3339();

    let _: uuid::Uuid = backend
        .rpc(
            "publish_commander_bracket_manifest",
            &json!({
                "p_source_digest": source_digest,
                "p_mld": mld,
                "p_extra_turns": extra_turns,
                "p_tutors": tutors,
                "p_two_card_combos": combos_json,
                "p_game_changer_count": i32::try_from(game_changers.len()).unwrap_or(0),
                "p_scryfall_updated_at": now_iso,
                "p_spellbook_updated_at": now_iso,
                "p_permanent_fast_mana": permanent_fast_mana,
            }),
        )
        .map_err(|_| "rpc_publish_commander_bracket_manifest_failed".to_owned())?;

    if let Ok(reconciled) = backend.rpc::<Value>(
        "reconcile_ai_system_pool_legality",
        &json!({
            "p_commander_legality": release.map(|r| r.legality_revision_id),
        }),
    ) {
        tracing::info!(
            ?reconciled,
            "reconciled ai_system_pool after commander bracket manifest publish"
        );
    }

    Ok(Some(source_digest))
}

fn decode_common_html_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&#039;", "'")
        .replace("&#x27;", "'")
        .replace("&#8217;", "'")
        .replace("&#x2019;", "'")
        .replace("&rsquo;", "'")
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn strip_html_preserving_lines(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut in_script = false;
    let mut in_style = false;
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let mut tag = String::new();
            for t in chars.by_ref() {
                if t == '>' {
                    break;
                }
                tag.push(t.to_ascii_lowercase());
            }
            let trimmed = tag.trim();
            let tag_name = trimmed
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("");
            if trimmed.starts_with("/script") {
                in_script = false;
                continue;
            }
            if trimmed.starts_with("/style") {
                in_style = false;
                continue;
            }
            if tag_name == "script" && !trimmed.ends_with('/') {
                in_script = true;
                continue;
            }
            if tag_name == "style" && !trimmed.ends_with('/') {
                in_style = true;
                continue;
            }
            if in_script || in_style {
                continue;
            }
            if trimmed.starts_with("br")
                || trimmed.starts_with("/p")
                || trimmed.starts_with("/li")
                || trimmed.starts_with("/tr")
                || trimmed.starts_with("/div")
                || trimmed.starts_with("/h1")
                || trimmed.starts_with("/h2")
                || trimmed.starts_with("/h3")
                || trimmed.starts_with("/h4")
                || trimmed.starts_with("/h5")
                || trimmed.starts_with("/h6")
            {
                out.push('\n');
            } else if trimmed.starts_with("/td") || trimmed.starts_with("/th") {
                out.push('\t');
            } else {
                out.push(' ');
            }
        } else if !in_script && !in_style {
            out.push(ch);
        }
    }
    decode_common_html_entities(&out)
}

fn sync_canlander_points(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
    release: Option<&crate::native_game::CommanderRelease>,
) -> Result<Option<String>, String> {
    let resp = client
        .get(DEFAULT_CANLANDER_POINTS_SOURCE_URL)
        .send()
        .map_err(|_| "canlander_http_transport_error".to_owned())?;
    if !resp.status().is_success() {
        return Err(format!("canlander_http_{}", resp.status().as_u16()));
    }
    let raw = resp
        .text()
        .map_err(|_| "canlander_body_read_failed".to_owned())?;
    let trimmed = raw.trim();
    let entries = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        parse_canlander_points_json(trimmed)
    } else {
        let plain = if trimmed.contains('<') && trimmed.contains('>') {
            strip_html_preserving_lines(trimmed)
        } else {
            trimmed.to_owned()
        };
        parse_canlander_points_text(&plain)
    }
    .map_err(|_| "canlander_parse_failed".to_owned())?;
    let manifest = build_validated_canlander_manifest(
        &entries,
        DEFAULT_CANLANDER_POINTS_SOURCE_URL,
        &Utc::now().to_rfc3339(),
        true,
    )
    .map_err(|_| "canlander_validation_failed".to_owned())?;

    let entries_json: Vec<Value> = manifest
        .entries
        .iter()
        .map(|entry| {
            json!({
                "cardName": entry.card_name,
                "points": entry.points,
            })
        })
        .collect();

    let published: Value = backend
        .rpc(
            "publish_canlander_points_manifest",
            &json!({
                "p_source_url": manifest.source_url,
                "p_content_digest": manifest.content_digest,
                "p_entries": entries_json,
            }),
        )
        .map_err(|_| "rpc_publish_canlander_points_manifest_failed".to_owned())?;
    tracing::info!(?published, "published canlander points manifest");

    if let Ok(reconciled) = backend.rpc::<Value>(
        "reconcile_ai_system_pool_legality",
        &json!({
            "p_commander_legality": release.map(|r| r.legality_revision_id),
        }),
    ) {
        tracing::info!(
            ?reconciled,
            "reconciled ai_system_pool after canlander points sync"
        );
    }

    Ok(Some(manifest.content_digest))
}

mod ai_pool;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom_cards::load_custom_card_vocabulary_from_env;

    #[test]
    fn same_bulk_recompiles_after_rules_change_and_rejects_rollback() {
        let old =
            CreatureTypeVocabulary::new("CR-20260925".into(), [1; 32], vec!["Advisor".into()])
                .unwrap();
        let next = CreatureTypeVocabulary::new(
            "CR-20261106".into(),
            [2; 32],
            vec!["Advisor".into(), "Vau-N’Akat".into()],
        )
        .unwrap();
        let before = scryfall_sync_fingerprint("bulk", &old);
        let after = scryfall_sync_fingerprint("bulk", &next);
        let before_printing_rules = after.replace("|printing:v1", "");
        assert!(!can_skip(&before_printing_rules, &after, &next).unwrap());
        assert!(!can_skip(&before, &after, &next).unwrap());
        assert!(!can_skip("scryfall:bulk|compiler:old", &after, &next).unwrap());
        assert!(can_skip(&format!("{after}|supported:1"), &after, &next).unwrap());
        assert!(can_skip(&after, &before, &old).is_err());
        assert!(can_skip(&format!("{before}|members:Advisor,Future"), &after, &next).is_err());
    }

    #[test]
    fn strip_html_decodes_entities_and_feeds_canlander_parser() {
        let html = r#"
            <div class="entry-content">
                <ul>
                    <li>Black Lotus - 7</li>
                    <li>Ancestral Recall - 7</li>
                    <li>Time Walk - 7</li>
                    <li>Sol Ring - 4</li>
                    <li>Demonic Tutor - 4</li>
                    <li>Thassa&#8217;s Oracle - 2</li>
                    <li>Minsc &amp; Boo, Timeless Heroes - 1</li>
                    <li>Mox Pearl - 3</li>
                    <li>Mox Sapphire - 3</li>
                    <li>Mox Jet - 3</li>
                    <li>Mox Ruby - 3</li>
                    <li>Mox Emerald - 3</li>
                    <li>Mana Crypt - 4</li>
                    <li>Vampiric Tutor - 2</li>
                    <li>Imperial Seal - 1</li>
                    <li>Mystical Tutor - 2</li>
                    <li>Tinker - 3</li>
                    <li>Flash - 6</li>
                    <li>Time Vault - 7</li>
                    <li>Tolarian Academy - 1</li>
                    <li>Yawgmoth&#39;s Will - 2</li>
                </ul>
            </div>
        "#;
        let plain = strip_html_preserving_lines(html);
        let parsed = parse_canlander_points_text(&plain).expect("must parse stripped HTML");
        assert!(
            parsed
                .iter()
                .any(|(name, points)| name == "Thassa's Oracle" && *points == 2),
            "decoded apostrophe entry missing: {parsed:?}"
        );
        assert!(
            parsed
                .iter()
                .any(|(name, points)| name == "Minsc & Boo, Timeless Heroes" && *points == 1),
            "decoded ampersand entry missing: {parsed:?}"
        );
        let manifest = build_validated_canlander_manifest(
            &parsed,
            DEFAULT_CANLANDER_POINTS_SOURCE_URL,
            "2026-11-29T12:00:00Z",
            true,
        )
        .expect("sanity anchors must validate");
        assert_eq!(manifest.entries.len(), 21);
    }

    #[test]
    fn strip_html_preserves_table_columns_for_live_canlander_points_page() {
        let html = r#"
            <style>body { margin: 0; padding: 0; opacity: 1; }</style>
            <script>const config = { version: 0 };</script>
            <p>Updated: 2026</p>
            <table>
              <thead><tr><th>Card Name</th><th>Points</th><th>Colors</th><th>Types</th></tr></thead>
              <tbody>
                <tr><td>Ancestral Recall</td><td>8</td><td>Blue</td><td>Instant</td></tr>
                <tr><td>Ancient Tomb</td><td>1</td><td>Colourless</td><td>Land</td></tr>
                <tr><td>Balance</td><td>1</td><td>White</td><td>Sorcery</td></tr>
                <tr><td>Black Lotus</td><td>7</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Demonic Tutor</td><td>3</td><td>Black</td><td>Sorcery</td></tr>
                <tr><td>Dig Through Time</td><td>1</td><td>Blue</td><td>Instant</td></tr>
                <tr><td>Enlightened Tutor</td><td>1</td><td>White</td><td>Instant</td></tr>
                <tr><td>Flash</td><td>5</td><td>Blue</td><td>Instant</td></tr>
                <tr><td>Imperial Seal</td><td>1</td><td>Black</td><td>Sorcery</td></tr>
                <tr><td>Mana Crypt</td><td>4</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Mox Emerald</td><td>3</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Mox Jet</td><td>3</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Mox Pearl</td><td>3</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Mox Ruby</td><td>3</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Mox Sapphire</td><td>3</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Mystical Tutor</td><td>1</td><td>Blue</td><td>Instant</td></tr>
                <tr><td>Sol Ring</td><td>3</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Thassa&#8217;s Oracle</td><td>7</td><td>Blue</td><td>Creature</td></tr>
                <tr><td>Time Vault</td><td>7</td><td>Colourless</td><td>Artifact</td></tr>
                <tr><td>Time Walk</td><td>5</td><td>Blue</td><td>Sorcery</td></tr>
                <tr><td>Yawgmoth&#039;s Will</td><td>1</td><td>Black</td><td>Sorcery</td></tr>
              </tbody>
            </table>
        "#;
        let plain = strip_html_preserving_lines(html);
        let parsed = parse_canlander_points_text(&plain).expect("HTML table rows must parse");
        assert_eq!(parsed.len(), 21);
        assert!(
            parsed
                .iter()
                .any(|(n, p)| n == "Ancestral Recall" && *p == 8)
        );
        assert!(
            parsed
                .iter()
                .any(|(n, p)| n == "Thassa's Oracle" && *p == 7)
        );
        assert!(
            parsed
                .iter()
                .any(|(n, p)| n == "Yawgmoth's Will" && *p == 1)
        );
        let manifest = build_validated_canlander_manifest(
            &parsed,
            DEFAULT_CANLANDER_POINTS_SOURCE_URL,
            "2026-12-12T12:00:00Z",
            true,
        )
        .expect("live table shape must validate");
        assert_eq!(manifest.entries.len(), 21);
    }

    #[test]
    fn scryfall_evaluator_collects_all_format_legalities_and_pre_fire_across_printings() {
        let vocabulary = load_custom_card_vocabulary_from_env().expect("embedded vocab must load");
        let mut evaluator = ScryfallStreamEvaluator::new(&vocabulary, false);
        // First printing seen is a 2025 reprint (not in Pre-FIRE set list), second is from M10 (in Pre-FIRE).
        evaluator.evaluate_card(&json!({
            "id": "11111111-1111-4111-8111-111111111111",
            "oracle_id": "22222222-2222-4222-8222-222222222222",
            "name": "Lightning Bolt",
            "set": "fdn",
            "set_name": "Foundations",
            "set_type": "core",
            "digital": false,
            "layout": "normal",
            "games": ["paper"],
            "type_line": "Instant",
            "mana_cost": "{R}",
            "cmc": 1.0,
            "oracle_text": "Lightning Bolt deals 3 damage to any target.",
            "colors": ["R"],
            "color_identity": ["R"],
            "rarity": "uncommon",
            "finishes": ["nonfoil"],
            "legalities": {
                "standard": "not_legal",
                "pioneer": "not_legal",
                "modern": "legal",
                "legacy": "legal",
                "vintage": "legal",
                "pauper": "legal",
                "commander": "legal",
                "duel": "legal",
                "premodern": "not_legal",
                "predh": "legal",
                "penny": "not_legal",
                "oathbreaker": "legal",
                "oldschool": "not_legal",
                "paupercommander": "legal",
                "tlr": "legal"
            }
        }));
        evaluator.evaluate_card(&json!({
            "id": "33333333-3333-4333-8333-333333333333",
            "oracle_id": "22222222-2222-4222-8222-222222222222",
            "name": "Lightning Bolt",
            "set": "m10",
            "set_name": "Magic 2010",
            "set_type": "core",
            "digital": false,
            "layout": "normal",
            "games": ["paper"],
            "type_line": "Instant",
            "mana_cost": "{R}",
            "cmc": 1.0,
            "oracle_text": "Lightning Bolt deals 3 damage to any target.",
            "colors": ["R"],
            "color_identity": ["R"],
            "rarity": "common",
            "finishes": ["nonfoil"]
        }));
        let entries = evaluator.legality_entries();
        assert_eq!(entries.len(), 1);
        let statuses = entries[0]["s"].as_str().unwrap().as_bytes();
        assert_eq!(statuses.len(), DYNAMIC_LEGALITY_FORMATS.len());
        assert_eq!(statuses[0], b'N'); // standard
        assert_eq!(statuses[2], b'L'); // modern
        assert_eq!(statuses[5], b'L'); // pauper
        assert_eq!(statuses[14], b'L'); // tlr
        assert_eq!(statuses[PRE_FIRE_MODERN_SLOT], b'L'); // printed in M10, not banned
        assert_eq!(statuses[CANLANDER_SLOT], b'L'); // derived from vintage legal
    }

    #[test]
    fn spellbook_combo_extractor_handles_api_results_and_string_prereqs() {
        let mut combos = BTreeMap::new();
        let results = vec![
            json!({
                "uses": [{"card": {"name": "Sanguine Bond"}}, {"card": {"name": "Exquisite Blood"}}],
                "legalities": {"commander": true},
                "bracketTag": "S",
                "manaNeeded": "",
                "easyPrerequisites": ""
            }),
            json!({
                "uses": [{"card": {"name": "Hullbreaker Horror"}}, {"card": {"name": "Sol Ring"}}],
                "legalities": {"commander": true},
                "bracketTag": "E",
                "manaNeeded": "{10}",
                "easyPrerequisites": ""
            }),
            json!({
                "uses": [{"card": {"name": "Banned A"}}, {"card": {"name": "Banned B"}}],
                "legalities": {"commander": false},
                "bracketTag": "R"
            }),
        ];
        extract_spellbook_two_card_combos(&results, &mut combos);
        assert_eq!(combos.len(), 2);
        assert_eq!(
            combos.get(&("exquisite blood".to_owned(), "sanguine bond".to_owned())),
            Some(&true)
        );
        assert_eq!(
            combos.get(&("hullbreaker horror".to_owned(), "sol ring".to_owned())),
            Some(&true) // manaNeeded "{10}" len <= 6
        );
    }

    #[test]
    fn dynamic_scryfall_sync_gates_supported_unsupported_and_policy_excluded_cards() {
        let vocabulary = load_custom_card_vocabulary_from_env().expect("embedded vocab must load");
        let sample_cards = vec![
            // 1. Newly spoiled paper creature that passes Stage 1 + Stage 2
            json!({
                "id": "11111111-1111-4111-8111-111111111111",
                "oracle_id": "22222222-2222-4222-8222-222222222222",
                "name": "Spoiler Skyhawk",
                "set": "ecl",
                "set_name": "Lorwyn Eclipsed",
                "set_type": "expansion",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Creature — Bird",
                "mana_cost": "{1}{W}",
                "cmc": 2.0,
                "oracle_text": "Flying, vigilance",
                "power": "2",
                "toughness": "2",
                "colors": ["W"],
                "color_identity": ["W"],
                "rarity": "uncommon",
                "finishes": ["nonfoil", "foil"]
            }),
            // 2. Paper card with unsupported nonsense rules text -> stage2Playable = false (silently gated)
            json!({
                "id": "33333333-3333-4333-8333-333333333333",
                "oracle_id": "44444444-4444-4444-8444-444444444444",
                "name": "Broken Mechanic Card",
                "set": "ecl",
                "set_name": "Lorwyn Eclipsed",
                "set_type": "expansion",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Sorcery",
                "mana_cost": "{U}",
                "cmc": 1.0,
                "oracle_text": "Flibbertigibbet the quantum orb sideways until next Tuesday.",
                "colors": ["U"],
                "color_identity": ["U"],
                "rarity": "rare",
                "finishes": ["nonfoil"]
            }),
            // 3. Digital-only Alchemy card -> Excluded by CataloguePolicy
            json!({
                "id": "55555555-5555-4555-8555-555555555555",
                "oracle_id": "66666666-6666-4666-8666-666666666666",
                "name": "Alchemy Digital Card",
                "set": "ydsk",
                "set_name": "Alchemy: Duskmourn",
                "set_type": "alchemy",
                "digital": true,
                "layout": "normal",
                "games": ["arena"],
                "type_line": "Creature — Bear",
                "mana_cost": "{1}{G}",
                "cmc": 2.0,
                "oracle_text": "",
                "power": "2",
                "toughness": "2",
                "colors": ["G"],
                "color_identity": ["G"],
                "rarity": "common",
                "finishes": ["nonfoil"]
            }),
            // 4. Token -> InGameOnly (not Collectible)
            json!({
                "id": "77777777-7777-4777-8777-777777777777",
                "oracle_id": "88888888-8888-4888-8888-888888888888",
                "name": "Bird",
                "set": "tecl",
                "set_name": "Lorwyn Eclipsed Tokens",
                "set_type": "token",
                "digital": false,
                "layout": "token",
                "games": ["paper"],
                "type_line": "Token Creature — Bird",
                "cmc": 0.0,
                "oracle_text": "Flying",
                "power": "1",
                "toughness": "1",
                "colors": ["W"],
                "color_identity": ["W"],
                "rarity": "common",
                "finishes": ["nonfoil"]
            }),
        ];

        let batch = std::thread::Builder::new()
            .stack_size(SYNC_COMPILER_STACK_BYTES)
            .spawn(move || evaluate_and_prepare_scryfall_cards(&sample_cards, &vocabulary))
            .expect("spawn compiler thread")
            .join()
            .expect("join compiler thread");

        assert_eq!(
            batch.definitions.len(),
            2,
            "only Collectible cards enter definitions"
        );
        assert_eq!(
            batch.definitions[0].get("manaCost").and_then(Value::as_str),
            Some("{1}{W}"),
            "synced card definitions must preserve printed manaCost"
        );
        assert_eq!(
            batch.definitions[1].get("manaCost").and_then(Value::as_str),
            Some("{U}"),
            "synced card definitions must preserve printed manaCost"
        );
        assert_eq!(batch.supported_count, 1);
        assert_eq!(batch.unsupported_count, 1);
        assert_eq!(
            batch.printings.len(),
            3,
            "2 finishes for Spoiler Skyhawk + 1 for Broken"
        );

        let skyhawk = batch
            .definitions
            .iter()
            .find(|d| d["name"] == "Spoiler Skyhawk")
            .expect("Spoiler Skyhawk definition");
        assert_eq!(skyhawk["stage1Parsed"], json!(true));
        assert_eq!(skyhawk["stage2Playable"], json!(true));

        let broken = batch
            .definitions
            .iter()
            .find(|d| d["name"] == "Broken Mechanic Card")
            .expect("Broken Mechanic Card definition");
        assert_eq!(broken["stage1Parsed"], json!(false));
        assert_eq!(broken["stage2Playable"], json!(false));
    }

    #[test]
    fn reveal_chapters_differ_authentically_by_product_line() {
        // Set Boosters open with Land (chapter 0) before Commons (1).
        assert!(
            resolve_reveal_chapter("set_booster", "land", false)
                < resolve_reveal_chapter("set_booster", "common", false)
        );
        // Play Boosters place Commons (0) -> Uncommons (2) -> Rare (5) -> Foil (6) -> Land (7).
        assert!(
            resolve_reveal_chapter("play_booster", "common", false)
                < resolve_reveal_chapter("play_booster", "newUncommon", false)
        );
        assert!(
            resolve_reveal_chapter("play_booster", "newRareMythic", false)
                < resolve_reveal_chapter("play_booster", "foilWithShowcase", true)
        );
        assert!(
            resolve_reveal_chapter("play_booster", "foilWithShowcase", true)
                < resolve_reveal_chapter("play_booster", "land", false)
        );
        // Collector Boosters lead with Foil Commons (0) -> Foil Uncommons (1) -> Foil Land (2)
        // and finish with Foil Showcase Rare/Mythic (7) / Serialized (8).
        assert_eq!(
            resolve_reveal_chapter("collector_booster", "foilCommon", true),
            0
        );
        assert!(
            resolve_reveal_chapter("collector_booster", "foilRareMythic", true)
                < resolve_reveal_chapter("collector_booster", "showcaseRm", false)
        );
        assert!(
            resolve_reveal_chapter("collector_booster", "showcaseRm", false)
                < resolve_reveal_chapter("collector_booster", "foilShowcaseRm", true)
        );
    }

    #[test]
    fn collects_external_source_sets_excluding_parent_set() {
        let boosters: serde_json::Map<String, Value> = serde_json::from_value(json!({
            "play": { "sourceSetCodes": ["MKM", "PLST", "SPG"] },
            "collector": { "sourceSetCodes": ["MKC", "MKM", "SPG"] },
            "promo": { "sourceSetCodes": ["PMKM"] }
        }))
        .expect("boosters map");
        let available: Vec<String> = boosters.keys().cloned().collect();
        let products = vec![
            UncollatedSealedProduct {
                id: "00000000-0000-0000-0000-000000000001".to_owned(),
                sku_key: "mkm-play-booster".to_owned(),
                title: "Murders at Karlov Manor Play Booster".to_owned(),
                product_line: "play_booster".to_owned(),
            },
            UncollatedSealedProduct {
                id: "00000000-0000-0000-0000-000000000002".to_owned(),
                sku_key: "mkm-collector-booster".to_owned(),
                title: "Murders at Karlov Manor Collector Booster".to_owned(),
                product_line: "collector_booster".to_owned(),
            },
        ];

        let external = collect_external_source_sets("mkm", &boosters, &products, &available);
        let expected: std::collections::BTreeSet<String> = ["MKC", "PLST", "SPG"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(external, expected);
    }

    #[test]
    fn extracts_mtgjson_card_meta_and_matches_2027_booster_pack_keys() {
        let set_json = json!({
            "data": {
                "cards": [
                    {
                        "uuid": "u-1",
                        "identifiers": { "scryfallId": "ABCDEF-1234" },
                        "promoTypes": ["BoosterFun", "FractureFoil"]
                    },
                    {
                        "uuid": "u-missing-scry",
                        "identifiers": {}
                    }
                ]
            }
        });
        let mut meta = CardMetaMap::new();
        extract_mtgjson_card_meta(&set_json, &mut meta);
        assert_eq!(meta.len(), 1);
        assert_eq!(
            meta.get("u-1"),
            Some(&(
                "abcdef-1234".to_owned(),
                vec!["boosterfun".to_owned(), "fracturefoil".to_owned()]
            ))
        );

        let keys_2027 = vec!["default".to_owned(), "collector".to_owned()];
        assert_eq!(
            match_mtgjson_booster_key(
                "nau-booster-pack",
                "Nauctis: The Sunken Realm Booster Pack",
                "play_booster",
                &keys_2027,
            ),
            Some("default")
        );
        assert_eq!(
            match_mtgjson_booster_key(
                "nau-collector-booster",
                "Nauctis: The Sunken Realm Collector Booster",
                "collector_booster",
                &keys_2027,
            ),
            Some("collector")
        );
        assert_eq!(
            match_mtgjson_booster_key(
                "dsk-value-booster",
                "Duskmourn Value Booster",
                "play_booster",
                &keys_2027,
            ),
            None
        );
    }

    #[test]
    fn build_single_card_inventory_populates_base_format_legalities_matching_content() {
        let black_border_raw = json!({
            "id": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "oracle_id": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            "name": "Standard Commander Staple",
            "layout": "normal",
            "type_line": "Instant",
            "mana_cost": "{W}",
            "oracle_text": "You gain 3 life.",
            "color_identity": ["W"],
            "legalities": {
                "standard": "legal",
                "commander": "legal",
                "vintage": "restricted",
                "modern": "banned",
                "pioneer": "not_legal",
                "legacy": "not_legal",
                "future": "legal",
                "pauper": "legal",
                "alchemy": "legal"
            }
        });
        let inv =
            build_single_card_inventory(&black_border_raw, "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb");
        let card = &inv.cards[0];
        assert!(card.required_by_base_formats);
        assert_eq!(
            card.eligible_formats,
            vec![
                "commander".to_owned(),
                "standard".to_owned(),
                "vintage".to_owned(),
            ]
        );
        assert_eq!(card.legalities.len(), FORMATS.len());
        assert_eq!(card.legalities.get("standard"), Some(&Legality::Legal));
        assert_eq!(card.legalities.get("commander"), Some(&Legality::Legal));
        assert_eq!(card.legalities.get("vintage"), Some(&Legality::Restricted));
        assert_eq!(card.legalities.get("modern"), Some(&Legality::Banned));
        assert_eq!(card.legalities.get("pioneer"), Some(&Legality::NotLegal));
        assert_eq!(card.legalities.get("legacy"), Some(&Legality::NotLegal));
        assert!(!card.legalities.contains_key("future"));
        assert!(!card.legalities.contains_key("pauper"));
        assert!(!card.legalities.contains_key("alchemy"));

        let unset_raw = json!({
            "id": "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            "oracle_id": "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
            "name": "Silver-Border Playtest Card",
            "layout": "normal",
            "type_line": "Sorcery",
            "mana_cost": "{U}",
            "oracle_text": "Draw a card.",
            "color_identity": ["U"],
            "legalities": {
                "standard": "not_legal",
                "commander": "not_legal",
                "pioneer": "not_legal",
                "modern": "not_legal",
                "legacy": "not_legal",
                "vintage": "not_legal",
                "future": "legal",
                "pauper": "legal"
            }
        });
        let unset_inv =
            build_single_card_inventory(&unset_raw, "dddddddd-dddd-4ddd-8ddd-dddddddddddd");
        let unset_card = &unset_inv.cards[0];
        assert!(!unset_card.required_by_base_formats);
        assert!(unset_card.eligible_formats.is_empty());

        let missing_raw = json!({
            "id": "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
            "oracle_id": "ffffffff-ffff-4fff-8fff-ffffffffffff",
            "name": "No Legalities Field",
            "layout": "normal",
            "type_line": "Sorcery",
            "mana_cost": "{R}",
            "oracle_text": "Draw a card."
        });
        let missing_inv =
            build_single_card_inventory(&missing_raw, "ffffffff-ffff-4fff-8fff-ffffffffffff");
        let missing_card = &missing_inv.cards[0];
        assert!(!missing_card.required_by_base_formats);
        assert!(missing_card.eligible_formats.is_empty());
        for format in FORMATS {
            assert_eq!(
                missing_card.legalities.get(format),
                Some(&Legality::Missing)
            );
        }
    }

    #[test]
    fn scryfall_sync_isolates_tabletop_honor_system_by_base_format_legality() {
        let vocabulary = CreatureTypeVocabulary::new(
            "test-ths-isolation-vocab".to_owned(),
            [0x55; 32],
            vec!["Bird".to_owned(), "Human".to_owned()],
        )
        .expect("vocab");
        let oracle_vocab = OracleVocabulary::from_creature_members(vocabulary.members());

        let black_border_ths = json!({
            "id": "10101010-1010-4010-8010-101010101010",
            "oracle_id": "20202020-2020-4020-8020-202020202020",
            "name": "Black Border THS Probe",
            "layout": "normal",
            "type_line": "Sorcery",
            "mana_cost": "{1}{U}",
            "oracle_text": "Ask a person outside the game to high-five you.",
            "color_identity": ["U"],
            "legalities": {
                "standard": "legal",
                "commander": "legal",
                "pioneer": "legal",
                "modern": "legal",
                "legacy": "legal",
                "vintage": "legal"
            }
        });
        let unset_ths = json!({
            "id": "30303030-3030-4030-8030-303030303030",
            "oracle_id": "40404040-4040-4040-8040-404040404040",
            "name": "Un-Set THS Probe",
            "layout": "normal",
            "type_line": "Sorcery",
            "mana_cost": "{1}{U}",
            "oracle_text": "Ask a person outside the game to high-five you.",
            "color_identity": ["U"],
            "legalities": {
                "standard": "not_legal",
                "commander": "not_legal",
                "pioneer": "not_legal",
                "modern": "not_legal",
                "legacy": "not_legal",
                "vintage": "not_legal"
            }
        });

        let (bb_required, bb_verdict, unset_required, unset_verdict) = std::thread::Builder::new()
            .stack_size(SYNC_COMPILER_STACK_BYTES)
            .spawn(move || {
                let mut nonland_names = None;
                let bb_inv = build_single_card_inventory(
                    &black_border_ths,
                    "20202020-2020-4020-8020-202020202020",
                );
                let bb_verdict = evaluate_single_card_support(
                    &bb_inv.cards[0],
                    &bb_inv,
                    &vocabulary,
                    &oracle_vocab,
                    &mut nonland_names,
                );
                let unset_inv =
                    build_single_card_inventory(&unset_ths, "40404040-4040-4040-8040-404040404040");
                let unset_verdict = evaluate_single_card_support(
                    &unset_inv.cards[0],
                    &unset_inv,
                    &vocabulary,
                    &oracle_vocab,
                    &mut nonland_names,
                );
                (
                    bb_inv.cards[0].required_by_base_formats,
                    bb_verdict,
                    unset_inv.cards[0].required_by_base_formats,
                    unset_verdict,
                )
            })
            .expect("spawn compiler thread")
            .join()
            .expect("join compiler thread");

        assert!(bb_required);
        assert!(
            bb_verdict.stage1_parsed,
            "THS test card must parse in Stage 1 so Stage 2 specifically exercises THS gating"
        );
        assert!(
            !bb_verdict.stage2_playable,
            "black-border base-format card must compile with allow_tabletop_honor_system = false"
        );
        assert!(!unset_required);
        assert!(unset_verdict.stage1_parsed);
        assert!(
            unset_verdict.stage2_playable,
            "Un-set card with required_by_base_formats = false must allow THS lowering (blocker: {:?})",
            unset_verdict.blocker_reason
        );
    }

    #[test]
    fn stream_default_cards_parses_json_array_and_gzip_jsonl_and_enforces_size_bound() {
        use flate2::{Compression, write::GzEncoder};
        use std::io::Write;

        let array_payload = br#"[{"id":"a","name":"Island"},{"id":"b","name":"Mountain"}]"#;
        let mut seen = Vec::new();
        stream_default_cards_from_reader(array_payload.as_slice(), false, 1024, |card| {
            seen.push(card["name"].as_str().unwrap_or_default().to_owned());
            Ok(())
        })
        .expect("stream json array");
        assert_eq!(seen, vec!["Island", "Mountain"]);

        // Enforces max_bytes while streaming
        let too_small_err =
            stream_default_cards_from_reader(array_payload.as_slice(), false, 10, |_card| Ok(()))
                .expect_err("must reject oversize stream");
        assert_eq!(too_small_err, "scryfall_bulk_exceeded_size_bound");

        // Propagates callback abort cleanly
        let abort_err =
            stream_default_cards_from_reader(array_payload.as_slice(), false, 1024, |_card| {
                Err("rpc_failed".to_owned())
            })
            .expect_err("must propagate callback error");
        assert_eq!(abort_err, "rpc_failed");

        // Gzipped JSONL streaming
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(b"{\"id\":\"c\",\"name\":\"Swamp\"}\n\n{\"id\":\"d\",\"name\":\"Forest\"}\n")
            .expect("write gz");
        let gz_bytes = encoder.finish().expect("finish gz");
        let mut gz_seen = Vec::new();
        stream_default_cards_from_reader(gz_bytes.as_slice(), true, 1024, |card| {
            gz_seen.push(card["name"].as_str().unwrap_or_default().to_owned());
            Ok(())
        })
        .expect("stream gz jsonl");
        assert_eq!(gz_seen, vec!["Swamp", "Forest"]);
    }

    #[test]
    fn legality_timeout_shrinks_only_the_uncommitted_slice_and_finalizes_once() {
        let cards: Vec<_> = (0..400).map(Value::from).collect();
        let mut calls = Vec::new();
        let result = publish_legality_batches(&cards, |revision, chunk, finalize| {
            calls.push((chunk[0].as_u64().unwrap(), chunk.len(), finalize));
            assert_eq!(revision, (calls.len() > 1).then_some("revision"));
            if calls.len() == 2 {
                return Err(crate::backend::RpcDiagnosticError::Http {
                    status: 500,
                    pg_code: Some("57014".into()),
                });
            }
            Ok(LegalityReceipt {
                legality_revision_id: "revision".into(),
                inserted_rows: chunk.len() as u64,
                carried_canlander_points: if finalize { 20 } else { 0 },
            })
        })
        .unwrap();
        assert_eq!(
            calls,
            [
                (0, 256, false),
                (256, 144, true),
                (256, 72, false),
                (328, 72, true)
            ]
        );
        assert_eq!(
            (result.rows, result.carried_points, result.chunks),
            (400, 20, 3)
        );
    }

    #[test]
    fn legality_publication_stops_on_revision_drift_or_permanent_failure() {
        let cards = vec![Value::Null; 600];
        let mut calls = 0;
        let result = publish_legality_batches(&cards, |_, _, finalize| {
            calls += 1;
            assert!(!finalize);
            Ok(LegalityReceipt {
                legality_revision_id: calls.to_string(),
                inserted_rows: 0,
                carried_canlander_points: 0,
            })
        });
        assert_eq!(
            result.err().as_deref(),
            Some("invalid_legality_revision_receipt")
        );
        assert_eq!(calls, 2);
        let result = publish_legality_batches(&cards, |_, _, _| {
            Err(crate::backend::RpcDiagnosticError::Http {
                status: 400,
                pg_code: Some("23514".into()),
            })
        });
        assert!(
            result
                .err()
                .unwrap()
                .ends_with("http_400_pg_23514:offset=0:size=256")
        );
    }

    #[test]
    fn catalog_rpc_retry_recovers_from_transient_timeout_and_surfaces_safe_pg_codes() {
        use crate::{
            backend::BackendConfig,
            test_http::{Mock, Step},
        };

        let path = "/rest/v1/rpc/upsert_dynamic_catalogue_cards";
        let mut timeout_step = Step::json(path, json!({ "code": "57014", "message": "timeout" }));
        timeout_step.status = 500;
        let ok_step = Step::json(
            path,
            json!({ "definitionsUpserted": 0, "printingsUpserted": 1 }),
        );
        let mut bad_req = Step::json(path, json!({ "code": "23514", "message": "check failed" }));
        bad_req.status = 400;

        let mock = Mock::new(vec![timeout_step, ok_step, bad_req]);
        let client = BackendClient::new(
            BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
            "catalog-retry-test",
            Duration::from_secs(2),
        )
        .unwrap();

        let res: Value = rpc_with_retry_delays(
            &client,
            "upsert_dynamic_catalogue_cards",
            &json!({ "p_definitions": [], "p_printings": [] }),
            "rpc_upsert_dynamic_catalogue_printings_failed",
            &[0, 0, 0],
        )
        .expect("transient 500/57014 must retry and succeed");
        assert_eq!(res["printingsUpserted"], 1);

        let err = rpc_with_retry_delays::<Value>(
            &client,
            "upsert_dynamic_catalogue_cards",
            &json!({ "p_definitions": [], "p_printings": [] }),
            "rpc_upsert_dynamic_catalogue_printings_failed",
            &[0, 0, 0],
        )
        .expect_err("non-retryable 400 must fail immediately");
        assert_eq!(
            err,
            "rpc_upsert_dynamic_catalogue_printings_failed:http_400_pg_23514"
        );
    }

    #[test]
    fn printing_field_sanitizers_enforce_schema_bounds() {
        assert_eq!(sanitize_collector_number(Some(" 42a ")), Some("42a"));
        assert_eq!(sanitize_collector_number(Some("")), None);
        let too_long = "x".repeat(129);
        assert_eq!(sanitize_collector_number(Some(&too_long)), None);

        assert_eq!(sanitize_language(Some("ja")), "ja");
        assert_eq!(sanitize_language(Some("")), "en");
        assert_eq!(
            sanitize_language(Some("this-language-tag-is-too-long")),
            "en"
        );

        assert_eq!(sanitize_reference_price_usd(Some("12.34")), Some("12.34"));
        assert_eq!(sanitize_reference_price_usd(Some("-1.00")), None);
        assert_eq!(sanitize_reference_price_usd(Some("NaN")), None);
        assert_eq!(sanitize_reference_price_usd(Some("99999999999.99")), None);
    }

    #[test]
    fn dynamic_scryfall_sync_supports_ub_subtypes_planeswalkers_and_battles() {
        // Use the embedded CR-20260925 vocabulary (which predates Star Trek UB subtypes) to prove
        // ScryfallStreamEvaluator augments Stage 2 with EXTRA_CREATURE_SUBTYPES and forwards
        // planeswalker loyalty + battle defense end-to-end.
        let vocabulary = load_custom_card_vocabulary_from_env().expect("embedded vocab must load");
        let sample_cards = vec![
            // 1. UB Star Trek Borg + Assimilate (meta subtype + assimilate-borg-subtype)
            json!({
                "id": "a1111111-1111-4111-8111-111111111111",
                "oracle_id": "b1111111-1111-4111-8111-111111111111",
                "name": "Borg Assimilator Probe",
                "set": "trk",
                "set_name": "Star Trek",
                "set_type": "expansion",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Artifact Creature \u{2014} Borg Officer",
                "mana_cost": "{2}{U}{B}",
                "cmc": 4.0,
                "oracle_text": "When this creature enters, assimilate target creature.",
                "power": "3",
                "toughness": "3",
                "colors": ["U", "B"],
                "color_identity": ["U", "B"],
                "rarity": "rare",
                "finishes": ["nonfoil"]
            }),
            // 2. UB Star Trek token creation + subtype filter (Klingon / Vulcan / Romulan)
            json!({
                "id": "a2222222-2222-4222-8222-222222222222",
                "oracle_id": "b2222222-2222-4222-8222-222222222222",
                "name": "Klingon Diplomacy Probe",
                "set": "trk",
                "set_name": "Star Trek",
                "set_type": "expansion",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Creature \u{2014} Klingon Warrior",
                "mana_cost": "{2}{R}",
                "cmc": 3.0,
                "oracle_text": "When this creature enters, create a 1/1 white Vulcan creature token. Other Romulan creatures you control get +1/+1.",
                "power": "2",
                "toughness": "2",
                "colors": ["R"],
                "color_identity": ["R"],
                "rarity": "uncommon",
                "finishes": ["nonfoil"]
            }),
            // 3. Planeswalker with printed loyalty
            json!({
                "id": "a3333333-3333-4333-8333-333333333333",
                "oracle_id": "b3333333-3333-4333-8333-333333333333",
                "name": "Jace Probe",
                "set": "fdn",
                "set_name": "Foundations",
                "set_type": "core",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Legendary Planeswalker \u{2014} Jace",
                "mana_cost": "{2}{U}{U}",
                "cmc": 4.0,
                "oracle_text": "+1: Draw a card.\n\u{2212}2: Scry 2.",
                "loyalty": "4",
                "colors": ["U"],
                "color_identity": ["U"],
                "rarity": "mythic",
                "finishes": ["nonfoil"]
            }),
            // 4. Battle Siege with printed defense
            json!({
                "id": "a4444444-4444-4444-8444-444444444444",
                "oracle_id": "b4444444-4444-4444-8444-444444444444",
                "name": "Invasion Probe // Victorious Knight",
                "set": "mom",
                "set_name": "March of the Machine",
                "set_type": "expansion",
                "digital": false,
                "layout": "transform",
                "games": ["paper"],
                "cmc": 3.0,
                "color_identity": ["W"],
                "rarity": "rare",
                "finishes": ["nonfoil"],
                "card_faces": [
                    {
                        "name": "Invasion Probe",
                        "type_line": "Battle \u{2014} Siege",
                        "mana_cost": "{2}{W}",
                        "oracle_text": "(As a Siege enters, choose an opponent to protect it. You and others can attack it. When it's defeated, exile it, then cast it transformed.)\nWhen Invasion Probe enters, you gain 3 life.",
                        "defense": "4",
                        "colors": ["W"]
                    },
                    {
                        "name": "Victorious Knight",
                        "type_line": "Creature \u{2014} Human Knight",
                        "mana_cost": "",
                        "oracle_text": "Vigilance",
                        "power": "3",
                        "toughness": "3",
                        "colors": ["W"],
                        "color_indicator": ["W"]
                    }
                ]
            }),
        ];

        let batch = std::thread::Builder::new()
            .stack_size(SYNC_COMPILER_STACK_BYTES)
            .spawn(move || evaluate_and_prepare_scryfall_cards(&sample_cards, &vocabulary))
            .expect("spawn compiler thread")
            .join()
            .expect("join compiler thread");

        assert_eq!(
            batch.blockers,
            Vec::<(String, String, bool, Option<String>)>::new(),
            "all UB subtype, planeswalker, and battle cards must pass Stage 2 cleanly"
        );
        assert_eq!(batch.supported_count, 4);
        assert_eq!(batch.unsupported_count, 0);
    }

    #[test]
    fn dynamic_legality_merges_oldschool_printings_and_marks_uncommon_pdh_commanders() {
        let oldschool_slot = DYNAMIC_LEGALITY_FORMATS
            .iter()
            .position(|&format| format == "oldschool")
            .unwrap();
        let vocabulary = load_custom_card_vocabulary_from_env().expect("embedded vocab must load");
        let cards = vec![
            // 1. Reprint of Sol Ring arrives BEFORE Alpha printing: must still merge to `R` in oldschool.
            json!({
                "id": "c1111111-1111-4111-8111-111111111111",
                "oracle_id": "d1111111-1111-4111-8111-111111111111",
                "name": "Sol Ring",
                "set": "fdn",
                "set_name": "Foundations",
                "set_type": "core",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Artifact",
                "mana_cost": "{1}",
                "cmc": 1.0,
                "oracle_text": "{T}: Add {C}{C}.",
                "colors": [],
                "color_identity": [],
                "rarity": "uncommon",
                "finishes": ["nonfoil"],
                "legalities": {
                    "commander": "legal",
                    "vintage": "restricted",
                    "oldschool": "not_legal",
                    "paupercommander": "not_legal"
                }
            }),
            json!({
                "id": "c1111111-1111-4111-8111-111111111112",
                "oracle_id": "d1111111-1111-4111-8111-111111111111",
                "name": "Sol Ring",
                "set": "lea",
                "set_name": "Limited Edition Alpha",
                "set_type": "core",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Artifact",
                "mana_cost": "{1}",
                "cmc": 1.0,
                "oracle_text": "{T}: Add {C}{C}.",
                "colors": [],
                "color_identity": [],
                "rarity": "uncommon",
                "finishes": ["nonfoil"],
                "legalities": {
                    "commander": "legal",
                    "vintage": "restricted",
                    "oldschool": "restricted",
                    "paupercommander": "not_legal"
                }
            }),
            // 2. Uncommon creature commander (Tatyova): Scryfall marks paupercommander=not_legal,
            //    evaluator must promote to `R` (commander-only) without affecting non-creatures like Sol Ring.
            json!({
                "id": "c2222222-2222-4222-8222-222222222222",
                "oracle_id": "d2222222-2222-4222-8222-222222222222",
                "name": "Tatyova, Benthic Druid",
                "set": "dom",
                "set_name": "Dominaria",
                "set_type": "expansion",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Legendary Creature \u{2014} Merfolk Druid",
                "mana_cost": "{3}{G}{U}",
                "cmc": 5.0,
                "oracle_text": "Landfall \u{2014} Whenever a land you control enters, you gain 1 life and draw a card.",
                "power": "3",
                "toughness": "3",
                "colors": ["G", "U"],
                "color_identity": ["G", "U"],
                "rarity": "uncommon",
                "finishes": ["nonfoil"],
                "legalities": {
                    "commander": "legal",
                    "vintage": "legal",
                    "oldschool": "not_legal",
                    "paupercommander": "not_legal"
                }
            }),
        ];

        let mut evaluator = ScryfallStreamEvaluator::new(&vocabulary, false);
        for card in &cards {
            evaluator.evaluate_card(card);
        }

        let sol_ring = evaluator
            .oracle_legalities
            .get("scryfall:oracle:d1111111-1111-4111-8111-111111111111")
            .expect("Sol Ring legalities recorded");
        assert_eq!(sol_ring[oldschool_slot], b'R');
        assert_eq!(sol_ring[PAUPERCOMMANDER_SLOT], b'N');

        let tatyova = evaluator
            .oracle_legalities
            .get("scryfall:oracle:d2222222-2222-4222-8222-222222222222")
            .expect("Tatyova legalities recorded");
        assert_eq!(tatyova[PAUPERCOMMANDER_SLOT], b'R');
        assert_eq!(tatyova[oldschool_slot], b'N');
    }

    #[test]
    fn dynamic_printing_receipt_requires_version_and_exact_unique_keys() {
        let chunk = [
            json!({"externalPrintingRef":" same ", "finish":" foil "}),
            json!({"externalPrintingRef":"same", "finish":"foil"}),
            json!({"externalPrintingRef":"same", "finish":" "}),
            json!({"externalPrintingRef":"same"}),
            json!({"externalPrintingRef":"reprint", "finish":"nonfoil"}),
        ];
        let accepted = json!({"printingRulesVersion":1,"printingsUpserted":3});
        verify_printing_receipt(&chunk, &accepted).unwrap();
        for stale in [
            json!({"printingsUpserted":3}),
            json!({"printingRulesVersion":2,"printingsUpserted":3}),
            json!({"printingRulesVersion":1,"printingsUpserted":2}),
            json!({"printingRulesVersion":1,"printingsUpserted":4}),
            json!({"printingRulesVersion":1,"printingsUpserted":"3"}),
            json!({"printingRulesVersion":1}),
        ] {
            assert!(verify_printing_receipt(&chunk, &stale).is_err());
        }
        assert!(verify_printing_receipt(&[json!({"externalPrintingRef":" "})], &accepted).is_err());
    }

    #[test]
    fn dynamic_sync_keeps_each_physical_printing_of_a_repeated_oracle() {
        let vocabulary = load_custom_card_vocabulary_from_env().expect("embedded vocab must load");
        let common = json!({
            "oracle_id":"b2c6aa39-2d2a-459c-a555-fb48ba993373", "name":"Island",
            "layout":"normal", "games":["paper"], "type_line":"Basic Land — Island",
            "colors":[], "color_identity":["U"], "rarity":"common",
            "legalities":{"commander":"legal"}, "set_type":"expansion"
        });
        let cards = [
            json!({"id":"0291245a-d0c6-48d3-af72-f2ad8e47f9cf","set":"prwk","border_color":"black","watermark":"izzet","finishes":["foil"]}),
            json!({"id":"069b4d6c-7542-4a42-8822-031f02131033","set":"2ed","border_color":"white","finishes":["nonfoil"]}),
            json!({"id":"000f1f50-08e5-4d83-8159-98f06a0e2279","set":"eld","border_color":"black","finishes":["foil","nonfoil"]}),
        ].map(|mut card| {
            card.as_object_mut().unwrap().extend(common.as_object().unwrap().clone());
            card
        });
        let batch = std::thread::Builder::new()
            .stack_size(SYNC_COMPILER_STACK_BYTES)
            .spawn(move || evaluate_and_prepare_scryfall_cards(&cards, &vocabulary))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(batch.definitions.len(), 1);
        assert_eq!(batch.printings.len(), 4);
        assert_eq!(
            batch.printings[0]["printingRules"]["watermarks"],
            json!(["izzet"])
        );
        assert_eq!(batch.printings[1]["printingRules"]["borderColor"], "white");
        assert_eq!(
            batch.printings[1]["printingRules"]["watermarks"],
            json!([null])
        );
        assert_eq!(
            batch.printings[2]["printingRules"],
            batch.printings[3]["printingRules"]
        );
        assert_ne!(batch.printings[2]["finish"], batch.printings[3]["finish"]);
    }

    #[test]
    fn extract_flavor_name_handles_godzilla_dfc_and_universes_within_printings() {
        let vocabulary = load_custom_card_vocabulary_from_env().expect("embedded vocab must load");
        let cards = vec![
            json!({
                "id": "e1111111-1111-4111-8111-111111111111",
                "oracle_id": "f1111111-1111-4111-8111-111111111111",
                "name": "Zilortha, Strength Incarnate",
                "flavor_name": "Godzilla, King of the Monsters",
                "set": "iko",
                "set_name": "Ikoria: Lair of Behemoths",
                "set_type": "expansion",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Legendary Creature \u{2014} Dinosaur",
                "mana_cost": "{3}{R}{G}",
                "cmc": 5.0,
                "oracle_text": "Trample",
                "power": "7",
                "toughness": "3",
                "colors": ["R", "G"],
                "color_identity": ["R", "G"],
                "rarity": "mythic",
                "finishes": ["foil"],
                "legalities": { "commander": "legal" }
            }),
            json!({
                "id": "e2222222-2222-4222-8222-222222222222",
                "oracle_id": "f2222222-2222-4222-8222-222222222222",
                "name": "Cecily, Haunted Mage",
                "set": "slx",
                "set_name": "Universes Within",
                "set_type": "masters",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Legendary Creature \u{2014} Human Wizard",
                "mana_cost": "{1}{U}{B}{R}",
                "cmc": 4.0,
                "oracle_text": "Your maximum hand size is eleven.",
                "power": "3",
                "toughness": "5",
                "colors": ["U", "B", "R"],
                "color_identity": ["U", "B", "R"],
                "rarity": "mythic",
                "finishes": ["nonfoil"],
                "legalities": { "commander": "legal" }
            }),
            json!({
                "id": "e2222222-2222-4222-8222-222222222223",
                "oracle_id": "f2222222-2222-4222-8222-222222222222",
                "name": "Eleven, the Mage",
                "set": "sld",
                "set_name": "Secret Lair Drop",
                "set_type": "box",
                "digital": false,
                "layout": "normal",
                "games": ["paper"],
                "type_line": "Legendary Creature \u{2014} Human Wizard",
                "mana_cost": "{1}{U}{B}{R}",
                "cmc": 4.0,
                "oracle_text": "Your maximum hand size is eleven.",
                "power": "3",
                "toughness": "5",
                "colors": ["U", "B", "R"],
                "color_identity": ["U", "B", "R"],
                "rarity": "mythic",
                "finishes": ["nonfoil"],
                "legalities": { "commander": "legal" }
            }),
        ];

        let pending_printings = std::thread::Builder::new()
            .stack_size(SYNC_COMPILER_STACK_BYTES)
            .spawn(move || {
                let mut evaluator = ScryfallStreamEvaluator::new(&vocabulary, false);
                for card in &cards {
                    evaluator.evaluate_card(card);
                }
                evaluator.pending_printings
            })
            .expect("spawn compiler thread")
            .join()
            .expect("join compiler thread");

        assert_eq!(pending_printings.len(), 3);
        assert_eq!(
            pending_printings[0]["flavorName"],
            json!("Godzilla, King of the Monsters")
        );
        assert_eq!(
            pending_printings[0]["printingName"],
            json!("Zilortha, Strength Incarnate")
        );
        assert_eq!(pending_printings[2]["flavorName"], json!(null));
        assert_eq!(
            pending_printings[2]["printingName"],
            json!("Eleven, the Mage")
        );

        let dfc = json!({
            "name": "Front Real // Back Real",
            "card_faces": [
                { "name": "Front Real", "flavor_name": "Dracula, the Voyager" },
                { "name": "Back Real", "flavor_name": "Dracula's Coffin" }
            ]
        });
        assert_eq!(
            extract_flavor_name(&dfc).as_deref(),
            Some("Dracula, the Voyager // Dracula's Coffin")
        );

        let uw_printed = json!({
            "name": "Cecily, Haunted Mage",
            "printed_name": "Eleven, the Mage",
            "lang": "en"
        });
        assert_eq!(
            extract_flavor_name(&uw_printed).as_deref(),
            Some("Eleven, the Mage")
        );

        let all_caps = json!({
            "name": "Vandalblast",
            "printed_name": "VANDALBLAST",
            "lang": "en"
        });
        assert_eq!(extract_flavor_name(&all_caps), None);

        let localized = json!({
            "name": "Lightning Bolt",
            "printed_name": "Foudre",
            "lang": "fr"
        });
        assert_eq!(extract_flavor_name(&localized), None);

        let rev_same = json!({
            "layout": "reversible_card",
            "name": "Doubling Cube // Doubling Cube",
            "card_faces": [
                { "name": "Doubling Cube", "flavor_name": "The AllSpark" },
                { "name": "Doubling Cube", "flavor_name": "The AllSpark" }
            ]
        });
        assert_eq!(
            extract_flavor_name(&rev_same).as_deref(),
            Some("The AllSpark")
        );

        let rev_one_side = json!({
            "layout": "reversible_card",
            "name": "Kardur, Doomscourge // Kardur, Doomscourge",
            "card_faces": [
                { "name": "Kardur, Doomscourge", "flavor_name": "Chucky" },
                { "name": "Kardur, Doomscourge" }
            ]
        });
        assert_eq!(
            extract_flavor_name(&rev_one_side).as_deref(),
            Some("Chucky")
        );

        let rev_two_sides = json!({
            "layout": "reversible_card",
            "name": "Birds of Paradise // Birds of Paradise",
            "card_faces": [
                { "name": "Birds of Paradise", "flavor_name": "African Swallow" },
                { "name": "Birds of Paradise", "flavor_name": "European Swallow" }
            ]
        });
        assert_eq!(
            extract_flavor_name(&rev_two_sides).as_deref(),
            Some("African Swallow // European Swallow")
        );

        let rev_normal = json!({
            "layout": "reversible_card",
            "name": "Command Tower // Command Tower",
            "card_faces": [
                { "name": "Command Tower" },
                { "name": "Command Tower" }
            ]
        });
        assert_eq!(extract_flavor_name(&rev_normal), None);
    }

    #[test]
    fn ub_only_oracle_is_order_independent_across_printings_and_flushes() {
        std::thread::Builder::new()
            .stack_size(SYNC_COMPILER_STACK_BYTES)
            .spawn(ub_only_oracle_is_order_independent_across_printings_and_flushes_inner)
            .unwrap()
            .join()
            .unwrap();
    }

    fn ub_only_oracle_is_order_independent_across_printings_and_flushes_inner() {
        let vocab = CreatureTypeVocabulary::new(
            "test-ub-order".to_owned(),
            [0u8; 32],
            vec!["Human".to_owned()],
        )
        .unwrap();

        let sol_ring_ub = json!({
            "id": "11111111-1111-4111-8111-111111111111",
            "oracle_id": "aaaa1111-1111-4111-8111-111111111111",
            "name": "Sol Ring",
            "layout": "normal",
            "set": "pip",
            "set_name": "Fallout",
            "set_type": "commander",
            "digital": false,
            "games": ["paper"],
            "rarity": "uncommon",
            "type_line": "Artifact",
            "mana_cost": "{1}",
            "cmc": 1.0,
            "oracle_text": "{T}: Add {C}{C}.",
            "colors": [],
            "color_identity": [],
            "finishes": ["nonfoil"],
            "promo_types": ["universesbeyond"],
            "security_stamp": "triangle",
            "legalities": { "commander": "legal", "vintage": "restricted" }
        });
        let sol_ring_paper = json!({
            "id": "22222222-2222-4222-8222-222222222222",
            "oracle_id": "aaaa1111-1111-4111-8111-111111111111",
            "name": "Sol Ring",
            "layout": "normal",
            "set": "lea",
            "set_name": "Limited Edition Alpha",
            "set_type": "core",
            "digital": false,
            "games": ["paper"],
            "rarity": "uncommon",
            "type_line": "Artifact",
            "mana_cost": "{1}",
            "cmc": 1.0,
            "oracle_text": "{T}: Add {C}{C}.",
            "colors": [],
            "color_identity": [],
            "finishes": ["nonfoil"],
            "legalities": { "commander": "legal", "vintage": "restricted" }
        });
        let true_ub = json!({
            "id": "33333333-3333-4333-8333-333333333333",
            "oracle_id": "bbbb2222-2222-4222-8222-222222222222",
            "name": "The One Ring",
            "layout": "normal",
            "set": "ltr",
            "set_name": "The Lord of the Rings: Tales of Middle-earth",
            "set_type": "draft_innovation",
            "digital": false,
            "games": ["paper"],
            "rarity": "mythic",
            "type_line": "Legendary Artifact",
            "mana_cost": "{4}",
            "cmc": 4.0,
            "oracle_text": "Indestructible",
            "colors": [],
            "color_identity": [],
            "finishes": ["nonfoil"],
            "security_stamp": "triangle",
            "legalities": { "commander": "legal", "legacy": "legal", "vintage": "legal" }
        });
        let lotus_vma = json!({
            "id": "44444444-4444-4444-8444-444444444444",
            "oracle_id": "cccc3333-3333-4333-8333-333333333333",
            "name": "Black Lotus",
            "layout": "normal",
            "set": "vma",
            "set_name": "Vintage Masters",
            "set_type": "masters",
            "digital": true,
            "games": ["mtgo"],
            "rarity": "mythic",
            "type_line": "Artifact",
            "mana_cost": "{0}",
            "cmc": 0.0,
            "oracle_text": "{T}, Sacrifice Black Lotus: Add three mana of any one color.",
            "colors": [],
            "color_identity": [],
            "finishes": ["nonfoil"],
            "legalities": { "vintage": "restricted" }
        });
        let lotus_lea = json!({
            "id": "55555555-5555-4555-8555-555555555555",
            "oracle_id": "cccc3333-3333-4333-8333-333333333333",
            "name": "Black Lotus",
            "layout": "normal",
            "set": "lea",
            "set_name": "Limited Edition Alpha",
            "set_type": "core",
            "digital": false,
            "games": ["paper"],
            "rarity": "rare",
            "type_line": "Artifact",
            "mana_cost": "{0}",
            "cmc": 0.0,
            "oracle_text": "{T}, Sacrifice Black Lotus: Add three mana of any one color.",
            "colors": [],
            "color_identity": [],
            "finishes": ["nonfoil"],
            "legalities": { "vintage": "restricted" }
        });

        // Case 1: UB printing precedes non-UB printing within the same batch,
        // and digital VMA printing precedes physical LEA printing.
        let batch = evaluate_and_prepare_scryfall_cards(
            &[
                sol_ring_ub.clone(),
                sol_ring_paper.clone(),
                true_ub.clone(),
                lotus_vma,
                lotus_lea,
            ],
            &vocab,
        );
        let sol_def = batch
            .definitions
            .iter()
            .find(|d| d["name"] == "Sol Ring")
            .expect("Sol Ring definition");
        assert_eq!(sol_def["ubOnlyOracle"], json!(false));

        let ring_def = batch
            .definitions
            .iter()
            .find(|d| d["name"] == "The One Ring")
            .expect("The One Ring definition");
        assert_eq!(ring_def["ubOnlyOracle"], json!(true));

        let lotus_def = batch
            .definitions
            .iter()
            .find(|d| d["name"] == "Black Lotus")
            .expect("Black Lotus definition");
        assert_eq!(lotus_def["ubOnlyOracle"], json!(false));
        assert!(
            batch.printings.iter().all(|p| p["setCode"] != json!("VMA")),
            "digital-only VMA printing should not enter paper printings"
        );
        assert!(
            batch
                .printings
                .iter()
                .any(|p| p["printingName"] == json!("Black Lotus") && p["setCode"] == json!("LEA"))
        );

        // Case 2: UB printing was already flushed before the non-UB printing arrived ->
        // evaluator queues a corrective definition with ubOnlyOracle = false.
        let mut evaluator = ScryfallStreamEvaluator::new(&vocab, false);
        evaluator.evaluate_card(&sol_ring_ub);
        assert_eq!(evaluator.pending_definitions.len(), 1);
        assert_eq!(
            evaluator.pending_definitions[0]["ubOnlyOracle"],
            json!(true)
        );
        // Simulate a chunk flush to Postgres
        evaluator.pending_definitions.clear();
        evaluator.evaluate_card(&sol_ring_paper);
        assert_eq!(evaluator.pending_definitions.len(), 1);
        assert_eq!(evaluator.pending_definitions[0]["name"], json!("Sol Ring"));
        assert_eq!(
            evaluator.pending_definitions[0]["ubOnlyOracle"],
            json!(false)
        );

        // Case 3: Collector memorabilia printing (`30a` with all `not_legal`, null `edhrec_rank`,
        // `game_changer: false`) precedes regular `lea` printing -> merged legalities, Canlander,
        // `isGameChanger`, and `edhrecRank` all survive order-independently!
        let lotus_30a = json!({
            "id": "66666666-6666-4666-8666-666666666666",
            "oracle_id": "dddd4444-4444-4444-8444-444444444444",
            "name": "Demonic Tutor",
            "layout": "normal",
            "set": "30a",
            "set_name": "30th Anniversary Edition",
            "set_type": "memorabilia",
            "digital": false,
            "games": ["paper"],
            "rarity": "uncommon",
            "type_line": "Sorcery",
            "mana_cost": "{1}{B}",
            "cmc": 2.0,
            "oracle_text": "Search your library for a card, put that card into your hand, then shuffle.",
            "colors": ["B"],
            "color_identity": ["B"],
            "finishes": ["nonfoil"],
            "game_changer": false,
            "legalities": { "vintage": "not_legal", "commander": "not_legal", "legacy": "not_legal" }
        });
        let tutor_lea = json!({
            "id": "77777777-7777-4777-8777-777777777777",
            "oracle_id": "dddd4444-4444-4444-8444-444444444444",
            "name": "Demonic Tutor",
            "layout": "normal",
            "set": "lea",
            "set_name": "Limited Edition Alpha",
            "set_type": "core",
            "digital": false,
            "games": ["paper"],
            "rarity": "uncommon",
            "type_line": "Sorcery",
            "mana_cost": "{1}{B}",
            "cmc": 2.0,
            "oracle_text": "Search your library for a card, put that card into your hand, then shuffle.",
            "colors": ["B"],
            "color_identity": ["B"],
            "finishes": ["nonfoil"],
            "game_changer": true,
            "edhrec_rank": 12,
            "legalities": { "vintage": "restricted", "commander": "legal", "legacy": "banned" }
        });
        let mut mem_eval = ScryfallStreamEvaluator::new(&vocab, false);
        mem_eval.evaluate_card(&lotus_30a);
        mem_eval.evaluate_card(&tutor_lea);
        let tutor_ref = "scryfall:oracle:dddd4444-4444-4444-8444-444444444444";
        let merged = mem_eval
            .oracle_legalities
            .get(tutor_ref)
            .expect("merged legalities");
        assert_eq!(merged[VINTAGE_SLOT], b'R');
        assert_eq!(merged[COMMANDER_SLOT], b'L');
        assert_eq!(merged[CANLANDER_SLOT], b'L');
        assert_eq!(merged[3], b'B'); // legacy banned
        let tutor_def = mem_eval
            .pending_definitions
            .iter()
            .find(|d| d["name"] == "Demonic Tutor")
            .expect("Demonic Tutor def");
        assert_eq!(tutor_def["isGameChanger"], json!(true));
        assert_eq!(tutor_def["edhrecRank"], json!(12));
    }

    #[test]
    fn daily_prices_defers_extraction_before_1300_utc_and_drains_after() {
        let slot = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let before_cutoff = slot.and_hms_opt(12, 59, 59).unwrap().and_utc();
        let at_cutoff = slot.and_hms_opt(13, 0, 0).unwrap().and_utc();
        let after_cutoff = slot.and_hms_opt(13, 5, 0).unwrap().and_utc();

        assert!(!daily_prices_extraction_ready(slot, before_cutoff));
        assert!(daily_prices_extraction_ready(slot, at_cutoff));
        assert!(daily_prices_extraction_ready(slot, after_cutoff));

        // During the 12:00-12:59 UTC acquisition window, collect succeeds and extraction is deferred.
        let mut collected = 0usize;
        let mut extracted = 0usize;
        let pre = run_daily_prices_sync(
            slot,
            |s| {
                assert_eq!(s, slot);
                collected += 1;
                Ok(())
            },
            |_| {
                extracted += 1;
                Ok(false)
            },
            || before_cutoff,
        );
        assert_eq!(pre, Ok(Some("2026-12-22:collected".to_owned())));
        assert_eq!(collected, 1);
        assert_eq!(extracted, 0);

        // At/after 13:00 UTC, collect runs (idempotent) and extraction drains across pages.
        let mut collected_post = 0usize;
        let mut extracted_post = 0usize;
        let post = run_daily_prices_sync(
            slot,
            |s| {
                assert_eq!(s, slot);
                collected_post += 1;
                Ok(())
            },
            |s| {
                assert_eq!(s, slot);
                extracted_post += 1;
                Ok(extracted_post < 3)
            },
            || at_cutoff,
        );
        assert_eq!(post, Ok(Some("2026-12-22".to_owned())));
        assert_eq!(collected_post, 1);
        assert_eq!(extracted_post, 3);

        // Extraction errors after 13:00 UTC surface with their safe diagnostic tag.
        let err = run_daily_prices_sync(
            slot,
            |_| Ok(()),
            |_| Err(CollectorError::Backend),
            || after_cutoff,
        );
        assert_eq!(err, Err("price_extract_slot_failed:backend".to_owned()));

        // Collection errors fail immediately without invoking extraction.
        let mut extract_called = false;
        let collect_err = run_daily_prices_sync(
            slot,
            |_| Err(CollectorError::NotDue),
            |_| {
                extract_called = true;
                Ok(false)
            },
            || after_cutoff,
        );
        assert_eq!(
            collect_err,
            Err("price_collect_slot_failed:not_due".to_owned())
        );
        assert!(!extract_called);
    }
}
