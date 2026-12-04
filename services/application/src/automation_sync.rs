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
    custom_cards::load_custom_card_vocabulary_from_env,
    event_calendar::{
        AutomatedReleasePhase, IncomingReleaseScheduleInput, evaluate_automated_release_phase,
    },
    policy::PrintRunSupplyTier,
    price_collector::{CollectorConfig, PriceCollector},
};
use chrono::{NaiveDate, Utc};
use flate2::read::GzDecoder;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use spellwake_card_programs::catalog_support::{
    SUPPORT_COMPILER_REVISION, evaluate_single_card_support,
};
use spellwake_content::{CatalogFace, Inventory, InventoryCard};
use spellwake_contracts::{
    catalogue_policy::{CardBucket, CataloguePolicy},
    creature_types::CreatureTypeVocabulary,
};
use spellwake_oracle_compiler::Vocabulary as OracleVocabulary;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::time::Duration;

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
) -> Result<Option<String>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("SpellwakeAutomation/1.0 (+https://spellwake.com)")
        .build()
        .map_err(|_| "http_client_init_failed".to_owned())?;

    match domain {
        "daily_prices" => sync_daily_prices(),
        "scryfall_catalog" => sync_scryfall_catalog(&client, backend),
        "mtgjson_sealed" => sync_mtgjson_sealed(&client, backend),
        "sealed_msrp" => sync_sealed_msrp(&client),
        "commander_brackets" => sync_commander_brackets(&client, backend),
        "canlander_points" => sync_canlander_points(&client, backend),
        "ai_system_pool" => sync_ai_system_pool(&client),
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

fn sync_daily_prices() -> Result<Option<String>, String> {
    let cfg = CollectorConfig::from_env().map_err(|_| "price_collector_unconfigured".to_owned())?;
    let collector =
        PriceCollector::new(cfg).map_err(|_| "price_collector_init_failed".to_owned())?;
    let today = Utc::now().date_naive();
    collector
        .collect_slot(today)
        .map_err(|_| "price_collect_slot_failed".to_owned())?;
    for _ in 0..MAX_EXTRACTION_PASSES {
        let report = collector
            .extract_slot(today)
            .map_err(|_| "price_extract_slot_failed".to_owned())?;
        if !report.more {
            break;
        }
    }
    Ok(Some(today.format("%Y-%m-%d").to_string()))
}

const ALLOWED_DEFAULT_CARDS_PREFIX: &str = "https://data.scryfall.io/default-cards/";
const MAX_DEFAULT_CARDS_BYTES: u64 = 512 * 1024 * 1024;
const SYNC_COMPILER_STACK_BYTES: usize = 64 * 1024 * 1024;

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
            if idx == 1 {
                let ci = json_str_array(face.get("color_indicator"));
                if !ci.is_empty() {
                    back_indicator = Some(ci);
                }
            }
        }
    } else {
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

    let color_identity = json_str_array(raw.get("color_identity"));
    let card = InventoryCard {
        scryfall_id,
        oracle_id: Some(oracle_id.to_owned()),
        name,
        layout,
        faces,
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "dynamic-scryfall-sync",
    };
    Inventory::single_custom(card, loyalties, defenses, back_indicator, color_identity)
}

fn evaluate_and_prepare_scryfall_cards(
    cards: &[Value],
    vocabulary: &CreatureTypeVocabulary,
) -> DynamicCatalogueBatch {
    let policy = CataloguePolicy::canonical();
    let oracle_vocab = OracleVocabulary::from_creature_members(vocabulary.members());
    let mut nonland_names = None;
    let mut seen_oracles: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    let mut batch = DynamicCatalogueBatch::default();

    for raw in cards {
        let Some(scryfall_id) = raw.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(oracle_id) = raw.get("oracle_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = raw.get("name").and_then(Value::as_str) else {
            continue;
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

        let bucket =
            policy.classify_printing(set_code, set_name, set_type, digital, has_paper, layout);
        if bucket != CardBucket::Collectible {
            continue;
        }

        let is_ub = is_universes_beyond_json(raw);
        let oracle_ref = format!("scryfall:oracle:{oracle_id}");

        if !seen_oracles.contains_key(oracle_id) {
            let inventory = build_single_card_inventory(raw, oracle_id);
            let verdict = evaluate_single_card_support(
                &inventory.cards[0],
                &inventory,
                vocabulary,
                &oracle_vocab,
                &mut nonland_names,
            );
            if verdict.stage2_playable {
                batch.supported_count += 1;
            } else {
                batch.unsupported_count += 1;
                batch.blockers.push((
                    oracle_id.to_owned(),
                    name.to_owned(),
                    verdict.stage1_parsed,
                    verdict.blocker_reason.clone(),
                ));
            }
            seen_oracles.insert(
                oracle_id.to_owned(),
                (verdict.stage1_parsed, verdict.stage2_playable),
            );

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
            let mana_value = raw.get("cmc").and_then(Value::as_f64);
            let edhrec_rank = raw.get("edhrec_rank").and_then(Value::as_i64);
            let is_game_changer = raw
                .get("game_changer")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            batch.definitions.push(json!({
                "oracleRef": oracle_ref,
                "name": name,
                "isGameChanger": is_game_changer,
                "ubOnlyOracle": is_ub,
                "typeLine": type_line,
                "manaValue": mana_value,
                "colors": colors,
                "colorIdentity": color_identity,
                "edhrecRank": edhrec_rank,
                "stage1Parsed": verdict.stage1_parsed,
                "stage2Playable": verdict.stage2_playable,
                "compilerRevision": verdict.compiler_revision,
            }));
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
        let collector_number = raw.get("collector_number").and_then(Value::as_str);
        let language = raw.get("lang").and_then(Value::as_str).unwrap_or("en");
        let promo_types = json_str_array(raw.get("promo_types"));
        let border_color = raw.get("border_color").and_then(Value::as_str);
        let frame_effects = json_str_array(raw.get("frame_effects"));
        let square_corners = policy.is_square_corner_set(set_code);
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
            let ref_price = prices
                .and_then(|p| p.get(price_key))
                .and_then(Value::as_str);

            batch.printings.push(json!({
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
                "layout": layout,
                "squareCorners": square_corners,
                "backImageRef": back_image_ref,
                "frameEffects": frame_effects,
                "referencePriceUsd": ref_price,
            }));
        }
    }

    batch
}

fn fetch_default_cards(
    client: &reqwest::blocking::Client,
    download_uri: &str,
) -> Result<Vec<Value>, String> {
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
    let mut limited = resp.take(MAX_DEFAULT_CARDS_BYTES + 1);
    let mut raw_bytes = Vec::new();
    limited
        .read_to_end(&mut raw_bytes)
        .map_err(|_| "scryfall_bulk_read_failed".to_owned())?;
    if raw_bytes.len() as u64 > MAX_DEFAULT_CARDS_BYTES {
        return Err("scryfall_bulk_exceeded_size_bound".to_owned());
    }

    if download_uri.ends_with(".gz") {
        let reader = BufReader::new(GzDecoder::new(raw_bytes.as_slice()));
        let mut out = Vec::new();
        for line in reader.lines() {
            let line = line.map_err(|_| "scryfall_bulk_gzip_decode_failed".to_owned())?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                out.push(val);
            }
        }
        Ok(out)
    } else {
        serde_json::from_slice::<Vec<Value>>(&raw_bytes)
            .map_err(|_| "scryfall_bulk_json_decode_failed".to_owned())
    }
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
    let vocabulary = load_custom_card_vocabulary_from_env()
        .map_err(|_| "creature_vocabulary_load_failed".to_owned())?;
    let vocab_for_thread = Arc::clone(&vocabulary);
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
/// # Errors
/// Returns an error string if the Scryfall bulk metadata or archive cannot be fetched/decoded.
pub fn fetch_scryfall_default_cards(
    client: &reqwest::blocking::Client,
) -> Result<Vec<Value>, String> {
    let bulk = fetch_json(client, "https://api.scryfall.com/bulk-data/default-cards")?;
    let download_uri = bulk
        .get("jsonl_download_uri")
        .or_else(|| bulk.get("download_uri"))
        .and_then(Value::as_str)
        .ok_or_else(|| "missing_scryfall_default_cards_uri".to_owned())?;
    fetch_default_cards(client, download_uri)
}

fn scryfall_sync_fingerprint(bulk_updated: &str) -> String {
    format!("scryfall:{bulk_updated}|compiler:{SUPPORT_COMPILER_REVISION}")
}

fn sync_scryfall_catalog(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
) -> Result<Option<String>, String> {
    let bulk = fetch_json(client, "https://api.scryfall.com/bulk-data/default-cards")?;
    let bulk_updated = bulk
        .get("updated_at")
        .and_then(Value::as_str)
        .unwrap_or("unknown");

    // Fast-path: if neither Scryfall's bulk export timestamp nor our compiler revision changed
    // since the last successful sync, exit immediately (~150ms, zero download, zero DB writes).
    let fingerprint = scryfall_sync_fingerprint(bulk_updated);
    if let Ok(Some(prev)) = backend.rpc::<Option<String>>(
        "read_automation_sync_revision",
        &json!({ "p_domain": "scryfall_catalog" }),
    ) && (prev == fingerprint || prev.starts_with(&format!("{fingerprint}|")))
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
    for chunk in set_payload.chunks(200) {
        let _: i32 = backend
            .rpc("upsert_card_sets_metadata", &json!({ "p_sets": chunk }))
            .map_err(|_| "rpc_upsert_card_sets_metadata_failed".to_owned())?;
    }

    // Download default-cards and run every collectible card through the Stage 1 + Stage 2
    // parser/rules-engine compiler gate on a 16 MiB-stack worker thread.
    let download_uri = bulk
        .get("jsonl_download_uri")
        .or_else(|| bulk.get("download_uri"))
        .and_then(Value::as_str)
        .ok_or_else(|| "missing_scryfall_default_cards_uri".to_owned())?;
    let cards = fetch_default_cards(client, download_uri)?;
    let vocabulary = load_custom_card_vocabulary_from_env()
        .map_err(|_| "creature_vocabulary_load_failed".to_owned())?;
    let vocab_for_thread = Arc::clone(&vocabulary);
    let batch = std::thread::Builder::new()
        .name("spellwake-scryfall-sync-compiler".to_owned())
        .stack_size(SYNC_COMPILER_STACK_BYTES)
        .spawn(move || evaluate_and_prepare_scryfall_cards(&cards, &vocab_for_thread))
        .map_err(|_| "sync_compiler_thread_spawn_failed".to_owned())?
        .join()
        .map_err(|_| "sync_compiler_thread_panicked".to_owned())?;

    for chunk in batch.definitions.chunks(200) {
        let _: Value = backend
            .rpc(
                "upsert_dynamic_catalogue_cards",
                &json!({ "p_definitions": chunk, "p_printings": [] }),
            )
            .map_err(|_| "rpc_upsert_dynamic_catalogue_definitions_failed".to_owned())?;
    }
    for chunk in batch.printings.chunks(500) {
        let _: Value = backend
            .rpc(
                "upsert_dynamic_catalogue_cards",
                &json!({ "p_definitions": [], "p_printings": chunk }),
            )
            .map_err(|_| "rpc_upsert_dynamic_catalogue_printings_failed".to_owned())?;
    }

    Ok(Some(format!(
        "{fingerprint}|rulings:{rulings_updated}|sets:{}|supported:{}|unsupported:{}|printings:{}",
        set_payload.len(),
        batch.supported_count,
        batch.unsupported_count,
        batch.printings.len()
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

    Ok(Some(format!(
        "mtgjson:{version}:{date}:releases-{}",
        schedules.len()
    )))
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
        if let Some(items) = page.get("data").and_then(Value::as_array) {
            for card in items {
                if let Some(name) = card.get("name").and_then(Value::as_str) {
                    names.insert(normalize_card_name(name));
                }
            }
        }
        let has_more = page
            .get("has_more")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        next_url = if has_more {
            page.get("next_page")
                .and_then(Value::as_str)
                .map(str::to_owned)
        } else {
            None
        };
    }
    Ok(names.into_iter().collect())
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
    raw.trim()
        .replace(['\u{2018}', '\u{2019}'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn sync_commander_brackets(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
) -> Result<Option<String>, String> {
    // Sequential paced Scryfall queries (respecting Scryfall's 50-100ms policy).
    let mld = fetch_scryfall_query_names(client, "otag:mass-land-denial f:commander")?;
    std::thread::sleep(Duration::from_millis(SCRYFALL_PACE_MS));
    let extra_turns = fetch_scryfall_query_names(client, "otag:extra-turn f:commander")?;
    std::thread::sleep(Duration::from_millis(SCRYFALL_PACE_MS));
    let tutors = fetch_scryfall_query_names(client, "otag:tutor -t:land f:commander")?;
    std::thread::sleep(Duration::from_millis(SCRYFALL_PACE_MS));
    let game_changers = fetch_scryfall_query_names(client, "is:gamechanger")?;

    let spellbook = fetch_json(client, "https://json.commanderspellbook.com/variants.json")?;
    let variants = spellbook
        .as_array()
        .or_else(|| spellbook.get("variants").and_then(Value::as_array))
        .ok_or_else(|| "spellbook_variants_missing".to_owned())?;

    let mut combos_map: BTreeMap<(String, String), bool> = BTreeMap::new();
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
        let early = matches!(bracket_tag.as_str(), "R" | "S")
            || item
                .get("easyPrerequisites")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            || mana_needed.is_some_and(|m| m.len() <= 6);
        let entry = combos_map.entry(pair).or_insert(early);
        if early {
            *entry = true;
        }
    }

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
        "twoCardCombos": combos_json,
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
            }),
        )
        .map_err(|_| "rpc_publish_commander_bracket_manifest_failed".to_owned())?;

    Ok(Some(source_digest))
}

fn decode_common_html_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&#8217;", "'")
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
            } else {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    decode_common_html_entities(&out)
}

fn sync_canlander_points(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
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

    let _: uuid::Uuid = backend
        .rpc(
            "record_canlander_sync_run",
            &json!({
                "p_source_url": manifest.source_url,
                "p_content_digest": manifest.content_digest,
                "p_entry_count": i32::try_from(manifest.entries.len()).unwrap_or(0),
                "p_status": "unchanged",
                "p_legality_revision_id": Value::Null,
            }),
        )
        .map_err(|_| "rpc_record_canlander_sync_run_failed".to_owned())?;

    Ok(Some(manifest.content_digest))
}

fn sync_ai_system_pool(client: &reqwest::blocking::Client) -> Result<Option<String>, String> {
    let deck_list = fetch_json(client, "https://mtgjson.com/api/v5/DeckList.json")?;
    let edhrec = fetch_json(client, "https://json.edhrec.com/pages/commanders/year.json")?;
    let deck_count = deck_list
        .get("data")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let has_edhrec = edhrec.get("container").is_some();
    if deck_count == 0 || !has_edhrec {
        return Err("ai_system_pool_upstream_empty".to_owned());
    }
    Ok(Some(format!("ai-pool:decks-{deck_count}")))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
