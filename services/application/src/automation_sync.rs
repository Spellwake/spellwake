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
    event_calendar::{
        AutomatedReleasePhase, IncomingReleaseScheduleInput, evaluate_automated_release_phase,
    },
    policy::PrintRunSupplyTier,
    price_collector::{CollectorConfig, PriceCollector},
};
use chrono::{NaiveDate, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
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

fn sync_scryfall_catalog(
    client: &reqwest::blocking::Client,
    backend: &BackendClient,
) -> Result<Option<String>, String> {
    let bulk = fetch_json(client, "https://api.scryfall.com/bulk-data/all-cards")?;
    let rulings = fetch_json(client, "https://api.scryfall.com/bulk-data/rulings")?;
    let sets = fetch_json(client, "https://api.scryfall.com/sets")?;

    let bulk_updated = bulk
        .get("updated_at")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let rulings_updated = rulings
        .get("updated_at")
        .and_then(Value::as_str)
        .unwrap_or("unknown");

    let empty = Vec::new();
    let set_items = sets.get("data").and_then(Value::as_array).unwrap_or(&empty);
    let mut payload = Vec::with_capacity(set_items.len());
    for item in set_items {
        if let (Some(id), Some(code)) = (
            item.get("id").and_then(Value::as_str),
            item.get("code").and_then(Value::as_str),
        ) {
            payload.push(json!({
                "externalSetRef": id,
                "code": code.to_ascii_uppercase(),
                "setType": item.get("set_type").and_then(Value::as_str),
                "releasedAt": item.get("released_at").and_then(Value::as_str),
                "iconSvgUrl": item.get("icon_svg_uri").and_then(Value::as_str),
            }));
        }
    }
    for chunk in payload.chunks(200) {
        let _: i32 = backend
            .rpc("upsert_card_sets_metadata", &json!({ "p_sets": chunk }))
            .map_err(|_| "rpc_upsert_card_sets_metadata_failed".to_owned())?;
    }

    Ok(Some(format!(
        "scryfall:{bulk_updated}|rulings:{rulings_updated}|sets:{}",
        set_items.len()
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
}
