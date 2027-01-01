//! Multi-source dynamic AI `system_pool` deck synchronization.
//!
//! Pulls candidate decklists from structured public feeds across all Spellwake
//! constructed formats and all five Commander brackets (1 to 5, including
//! partner/background commanders and starter/precon tiers), enforces Spellwake's
//! own deterministic Commander bracket floor (with DFC front-face and apostrophe
//! normalization), and submits every candidate through `app.import_ai_pool_deck_v2`
//! so the database resolves canonical Oracle definitions, format legality,
//! `stage2_playable`, and Commander release programs fail-closed.
use super::{BackendClient, fetch_json};
use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::time::Duration;

const EDHREC: &str = "https://json.edhrec.com/pages";
const MTGJSON: &str = "https://mtgjson.com/api/v5";
const MTGTOP8: &str = "https://www.mtgtop8.com";
const GOLDFISH: &str = "https://www.mtggoldfish.com";
const ARCHIDEKT: &str = "https://archidekt.com/api/decks";
const MAX_HTML_BYTES: usize = 2_000_000;
const ARCHIDEKT_PACE_MS: u64 = 1_100;
const ARCHIDEKT_RATE_LIMIT_BACKOFF_MS: u64 = 4_000;
const ARCHIDEKT_MAX_DETAIL_FETCHES_PER_RUN: usize = 120;
const MTGTOP8_PACE_MS: u64 = 120;
const TARGET_DECKS_PER_FORMAT: u32 = 32;
const TARGET_DECKS_PER_BRACKET: u32 = 32;
const GOLDFISH_BACKFILL_WATERMARK: u32 = 40;
const ARCHIDEKT_WATERMARK: u32 = TARGET_DECKS_PER_FORMAT;

/// MTGTop8 format codes mapped to Spellwake format keys.
const MTGTOP8_FORMATS: &[(&str, &str)] = &[
    ("ST", "standard"),
    ("PI", "pioneer"),
    ("MO", "modern"),
    ("LE", "legacy"),
    ("VI", "vintage"),
    ("PAU", "pauper"),
    ("PREM", "premodern"),
    ("HIGH", "canadian-highlander"),
    ("EDH", "duel"),
];

/// MTGGoldfish constructed formats pulled alongside MTGTop8 for deep metagame coverage.
const GOLDFISH_FORMATS: &[&str] = &[
    "standard",
    "pioneer",
    "modern",
    "legacy",
    "pauper",
    "vintage",
    "premodern",
];

/// Extended formats fetched politely from Archidekt's public search API when under watermark:
/// `(deck_format_id, optional_name_query, spellwake_format_key)`.
const ARCHIDEKT_EXTENDED_FORMATS: &[(u8, &str, &str)] = &[
    (10, "", "penny"),
    (14, "", "oathbreaker"),
    (17, "", "paupercommander"),
    (23, "", "predh"),
    (27, "", "tlr"),
    (5, "old+school", "oldschool"),
    (2, "2015+modern", "pre-fire-modern"),
];

const PLAYABLE_MTGJSON_TYPES: &[&str] = &[
    "Commander Deck",
    "Challenger Deck",
    "Pioneer Challenger Deck",
    "Arena Starter Deck",
    "Welcome Deck",
    "Starter Deck",
    "Duel Deck",
    "Event Deck",
    "Theme Deck",
    "Intro Pack",
    "Planeswalker Deck",
];

#[derive(Deserialize)]
struct AverageDeck {
    commander_v2: Vec<(String, u16)>,
    cards: BTreeMap<String, Vec<(String, u16)>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PoolInventoryBucket {
    format_key: String,
    tier: String,
    commander_bracket: Option<u8>,
    active_count: u32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BracketRules {
    #[serde(default)]
    game_changers: BTreeSet<String>,
    manifest: Option<crate::commander_brackets::CommanderBracketManifest>,
    #[serde(default)]
    canlander_points: BTreeMap<String, u32>,
    #[serde(default)]
    pool_inventory: Vec<PoolInventoryBucket>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportOutcome {
    admitted: bool,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    offending_cards: Vec<String>,
}

/// Normalize card names consistently with `commander_brackets.rs` and SQL matching.
fn normalize_card_name(raw: &str) -> String {
    crate::commander_brackets::normalize_card_lookup_name(raw)
}

/// Normalize single-slash split card display names (`Fire/Ice` -> `Fire // Ice`)
/// while preserving canonical casing for DB import diagnostics.
fn normalize_export_card_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.contains(" // ")
        && trimmed.matches('/').count() == 1
        && !trimmed.starts_with('/')
        && !trimmed.ends_with('/')
    {
        trimmed
            .replace('/', " // ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        trimmed.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

impl BracketRules {
    fn is_game_changer(&self, raw_name: &str) -> bool {
        let norm = normalize_card_name(raw_name);
        if self.game_changers.contains(&norm) {
            return true;
        }
        if let Some((front, _)) = norm.split_once(" // ") {
            return self.game_changers.contains(front.trim());
        }
        false
    }

    fn floor_for_cards(&self, cards: &[(String, u16)]) -> u8 {
        use crate::commander_brackets::{
            BracketDeckCard, evaluate_deterministic_floor_with_manifest,
        };
        let mapped: Vec<_> = cards
            .iter()
            .map(|(name, qty)| BracketDeckCard {
                oracle_id: String::new(),
                canonical_name: name.clone(),
                quantity: u32::from(*qty),
                section: "main".into(),
                is_game_changer: self.is_game_changer(name),
                is_universes_beyond: false,
            })
            .collect();
        evaluate_deterministic_floor_with_manifest(&mapped, self.manifest.as_ref()).floor_bracket
    }

    fn active_count(&self, format_key: &str, tier: Option<&str>, bracket: Option<u8>) -> u32 {
        self.pool_inventory
            .iter()
            .filter(|b| {
                b.format_key == format_key
                    && tier.is_none_or(|t| b.tier == t)
                    && bracket.is_none_or(|br| b.commander_bracket == Some(br))
            })
            .map(|b| b.active_count)
            .sum()
    }

    fn canlander_points_total(&self, cards: &[(String, u16)]) -> u32 {
        let fallback;
        let points_map: &BTreeMap<String, u32> = if self.canlander_points.is_empty() {
            fallback = crate::formats::default_canadian_highlander_points()
                .into_iter()
                .map(|(k, v)| (normalize_card_name(&k), v))
                .collect();
            &fallback
        } else {
            &self.canlander_points
        };
        cards.iter().fold(0u32, |acc, (name, qty)| {
            let norm = normalize_card_name(name);
            let pts = points_map
                .get(&norm)
                .copied()
                .or_else(|| {
                    norm.split_once(" // ")
                        .and_then(|(front, _)| points_map.get(front.trim()).copied())
                })
                .unwrap_or(0);
            acc.saturating_add(pts.saturating_mul(u32::from(*qty)))
        })
    }
}

fn commander_list(
    data: &Value,
    slug: &str,
    variant: &str,
    bracket: u8,
    rules: &BracketRules,
) -> Option<Value> {
    // The cardviews elsewhere in this payload duplicate cards and omit basic land quantities.
    let deck: AverageDeck = serde_json::from_value(data.get("deck")?.clone()).ok()?;
    if !(1..=2).contains(&deck.commander_v2.len())
        || deck
            .commander_v2
            .iter()
            .any(|(name, qty)| *qty != 1 || name.trim().is_empty())
    {
        return None;
    }

    let mut all_cards: Vec<(String, u16)> = Vec::with_capacity(100);
    let mut commander_names: Vec<String> = Vec::with_capacity(deck.commander_v2.len());
    let mut cards = Vec::with_capacity(100);
    let mut count = 0u32;

    for (name, qty) in &deck.commander_v2 {
        let trimmed = name.trim().to_owned();
        commander_names.push(trimmed.clone());
        all_cards.push((trimmed.clone(), *qty));
        count = count.checked_add(u32::from(*qty))?;
        cards.push(json!({"name": trimmed, "quantity": 1, "section": "commander"}));
    }

    for (card, quantity) in deck.cards.into_values().flatten() {
        let trimmed = card.trim();
        if quantity == 0 || trimmed.is_empty() {
            return None;
        }
        count = count.checked_add(u32::from(quantity))?;
        all_cards.push((trimmed.to_owned(), quantity));
        cards.push(json!({"name": trimmed, "quantity": quantity, "section": "main"}));
    }

    if count != 100 {
        return None;
    }

    let resolved_bracket = bracket.max(rules.floor_for_cards(&all_cards));
    let label = commander_names.join(" // ");
    let tier = if resolved_bracket <= 2 {
        "starter"
    } else {
        "competitive"
    };
    let title = truncate_title(&format!("{label} (Bracket {resolved_bracket})"));

    Some(json!({
        "formatKey": "commander",
        "name": title,
        "tier": tier,
        "commanderBracket": resolved_bracket,
        "commanderName": label,
        "commanderNames": commander_names,
        "archetypeTags": ["commander", variant],
        "sourceProvider": "edhrec_bracket",
        "sourceDeckRef": format!("edhrec:{slug}:{variant}"),
        "cards": cards
    }))
}

fn truncate_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= 120 {
        trimmed.to_owned()
    } else {
        trimmed.chars().take(120).collect()
    }
}

fn tournament_list(
    provider: &str,
    format: &str,
    name: &str,
    id: &str,
    text: &str,
    rules: &BracketRules,
) -> Option<Value> {
    let mut main_cards: Vec<(String, u16)> = Vec::new();
    let mut side_cards: Vec<(String, u16)> = Vec::new();
    let (mut main_qty, mut side_qty) = (0u32, 0u32);
    let mut sideboard = false;

    for raw_line in text.trim().lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            // Only treat a blank line as starting the sideboard once a full maindeck
            // has been read; blank lines inside a maindeck (e.g. separating Creatures/Lands)
            // must not push lands into the sideboard.
            let ready_for_sideboard = match format {
                "canadian-highlander" => false,
                "duel" => main_qty >= 98,
                _ => main_qty >= 60,
            };
            if ready_for_sideboard {
                sideboard = true;
            }
            continue;
        }
        let lower_line = line.to_ascii_lowercase();
        if lower_line == "sideboard"
            || lower_line.starts_with("sideboard:")
            || lower_line.starts_with("sideboard ")
        {
            sideboard = true;
            continue;
        }
        let (line_is_sb, card_line) = if let Some(rest) = line
            .strip_prefix("SB:")
            .or_else(|| line.strip_prefix("sb:"))
            .or_else(|| line.strip_prefix("Sb:"))
        {
            (true, rest.trim())
        } else {
            (sideboard, line)
        };
        let (qty_str, raw_name) = card_line.split_once(' ')?;
        let quantity = qty_str.trim_end_matches(['x', 'X']).parse::<u16>().ok()?;
        let card_name = normalize_export_card_name(raw_name);
        if quantity == 0 || card_name.is_empty() {
            return None;
        }
        if line_is_sb {
            side_qty = side_qty.checked_add(u32::from(quantity))?;
            side_cards.push((card_name, quantity));
        } else {
            main_qty = main_qty.checked_add(u32::from(quantity))?;
            main_cards.push((card_name, quantity));
        }
    }

    if format == "duel" {
        // MTGTop8 exports Duel Commander with the 1-2 commanders in the Sideboard block.
        if !(1..=2).contains(&side_qty) || (main_qty + side_qty) != 100 {
            return None;
        }
        let mut cards = Vec::with_capacity(main_cards.len() + side_cards.len());
        let mut commander_names = Vec::with_capacity(side_cards.len());
        let mut seen_cmd = BTreeSet::new();
        for (card, qty) in &side_cards {
            if *qty != 1 || !seen_cmd.insert(normalize_card_name(card)) {
                return None;
            }
            commander_names.push(card.clone());
            cards.push(json!({"name": card, "quantity": 1, "section": "commander"}));
        }
        for (card, qty) in &main_cards {
            cards.push(json!({"name": card, "quantity": qty, "section": "main"}));
        }
        let label = commander_names.join(" // ");
        return Some(json!({
            "formatKey": "duel",
            "name": truncate_title(&format!("{label} (Duel)")),
            "tier": "competitive",
            "commanderName": label,
            "commanderNames": commander_names,
            "archetypeTags": ["duel", "competitive"],
            "sourceProvider": provider,
            "sourceDeckRef": format!("{provider}:{format}:{id}"),
            "cards": cards
        }));
    }

    if format == "canadian-highlander" {
        if main_qty < 100 || side_qty != 0 {
            return None;
        }
        if rules.canlander_points_total(&main_cards) > 10 {
            return None;
        }
        let cards: Vec<Value> = main_cards
            .iter()
            .map(|(card, qty)| json!({"name": card, "quantity": qty, "section": "main"}))
            .collect();
        return Some(json!({
            "formatKey": "canadian-highlander",
            "name": truncate_title(name),
            "tier": "competitive",
            "archetypeTags": ["canadian-highlander", "competitive"],
            "sourceProvider": provider,
            "sourceDeckRef": format!("{provider}:{format}:{id}"),
            "cards": cards
        }));
    }

    if main_qty < 60 || side_qty > 15 {
        return None;
    }

    let mut cards = Vec::with_capacity(main_cards.len() + side_cards.len());
    for (card, qty) in main_cards {
        cards.push(json!({"name": card, "quantity": qty, "section": "main"}));
    }
    for (card, qty) in side_cards {
        cards.push(json!({"name": card, "quantity": qty, "section": "sideboard"}));
    }

    Some(json!({
        "formatKey": format,
        "name": truncate_title(name),
        "tier": "competitive",
        "archetypeTags": [format, "competitive"],
        "sourceProvider": provider,
        "sourceDeckRef": format!("{provider}:{format}:{id}"),
        "cards": cards
    }))
}

fn slug_ok(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 120
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn decode_utf8_or_latin1(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(text) => text,
        // MTGTop8 serves ISO-8859-1 HTML and deck exports (e.g. accented player/card names
        // like "Lim-Dûl's Vault"); falling back to Latin-1 preserves exact Unicode code points.
        Err(err) => err.into_bytes().into_iter().map(char::from).collect(),
    }
}

fn fetch_bounded_text(client: &Client, url: &str) -> Option<String> {
    let response = client.get(url).send().ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    response
        .take((MAX_HTML_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_HTML_BYTES).then(|| decode_utf8_or_latin1(bytes))
}

fn top_goldfish_archetypes<'a>(page: &'a str, format: &str) -> Vec<&'a str> {
    let mut slugs = Vec::new();
    for part in page.split("href=\"/archetype/").skip(1) {
        if let Some((slug, _)) = part.split_once("#paper\"")
            && slug_ok(slug)
            && slug.starts_with(format)
            && !slugs.contains(&slug)
        {
            slugs.push(slug);
            if slugs.len() == 60 {
                break;
            }
        }
    }
    slugs
}

fn mtgtop8_archetype_links(page: &str) -> Vec<String> {
    let mut links = Vec::new();
    for part in page.split("archetype?a=").skip(1) {
        let end = part
            .find(['"', '\'', '>', ' ', '\r', '\n'])
            .unwrap_or(part.len());
        let raw = &part[..end];
        let clean = raw.replace("&amp;", "&");
        if clean.is_empty() || clean.len() > 80 {
            continue;
        }
        let valid = clean
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'&' | b'=' | b'_' | b'-'));
        if !valid {
            continue;
        }
        let full = format!("archetype?a={clean}");
        if !links.contains(&full) {
            links.push(full);
            if links.len() == 48 {
                break;
            }
        }
    }
    links
}

fn mtgtop8_event_links(page: &str) -> Vec<String> {
    let mut links = Vec::new();
    for part in page.split("event?e=").skip(1) {
        let end = part
            .find(['"', '\'', '>', ' ', '\r', '\n'])
            .unwrap_or(part.len());
        let raw = &part[..end];
        let clean = raw.replace("&amp;", "&");
        if clean.is_empty() || clean.len() > 80 {
            continue;
        }
        let valid = clean
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'&' | b'=' | b'_' | b'-'));
        if !valid {
            continue;
        }
        // Only follow event index links (skip deck-specific links that already carry d=).
        if clean.split('&').any(|seg| seg.starts_with("d=")) {
            continue;
        }
        let full = format!("event?e={clean}");
        if !links.contains(&full) {
            links.push(full);
            if links.len() == 36 {
                break;
            }
        }
    }
    links
}

fn mtgtop8_deck_ids(html: &str, max_ids: usize) -> Vec<String> {
    let mut ids = Vec::new();
    // MTGTop8 uses both `event?e=123&d=456` (archetype pages) and relative `?e=123&d=456` (event pages).
    for part in html.split("?e=").skip(1) {
        let end = part
            .find(['"', '\'', '>', ' ', '\r', '\n'])
            .unwrap_or(part.len());
        let query = part[..end].replace("&amp;", "&");
        for segment in query.split('&') {
            if let Some(id) = segment.strip_prefix("d=")
                && !id.is_empty()
                && id.len() <= 16
                && id.bytes().all(|b| b.is_ascii_digit())
            {
                let owned = id.to_owned();
                if !ids.contains(&owned) {
                    ids.push(owned);
                    if ids.len() >= max_ids {
                        return ids;
                    }
                }
            }
        }
    }
    ids
}

#[cfg(test)]
fn mtgtop8_first_deck_id(archetype_html: &str) -> Option<String> {
    mtgtop8_deck_ids(archetype_html, 1).into_iter().next()
}

fn mtgtop8_feed(
    client: &Client,
    code: &str,
    format: &str,
    rules: &BracketRules,
    out: &mut Vec<Value>,
) -> usize {
    let Some(page) = fetch_bounded_text(client, &format!("{MTGTOP8}/format?f={code}")) else {
        return 0;
    };
    let active = rules.active_count(format, None, None);
    let target = if active < TARGET_DECKS_PER_FORMAT {
        40usize
    } else {
        6usize
    };
    let slot = usize::try_from(chrono::Utc::now().timestamp().div_euclid(300)).unwrap_or(0);
    let mut added = 0usize;
    let mut seen_ids = BTreeSet::new();

    let archetypes = mtgtop8_archetype_links(&page);
    if !archetypes.is_empty() {
        let offset = (slot * 5) % archetypes.len();
        let decks_per_arch = if active < TARGET_DECKS_PER_FORMAT {
            2usize
        } else {
            1usize
        };
        for arch in archetypes
            .iter()
            .cycle()
            .skip(offset)
            .take(archetypes.len().min(target))
        {
            if added >= target {
                break;
            }
            std::thread::sleep(Duration::from_millis(MTGTOP8_PACE_MS));
            let Some(arch_html) = fetch_bounded_text(client, &format!("{MTGTOP8}/{arch}")) else {
                continue;
            };
            for deck_id in mtgtop8_deck_ids(&arch_html, decks_per_arch) {
                if added >= target {
                    break;
                }
                if !seen_ids.insert(deck_id.clone()) {
                    continue;
                }
                std::thread::sleep(Duration::from_millis(MTGTOP8_PACE_MS));
                let Some(export_text) =
                    fetch_bounded_text(client, &format!("{MTGTOP8}/mtgo?d={deck_id}"))
                else {
                    continue;
                };
                let title = format!("{format} Meta #{deck_id}");
                if let Some(candidate) =
                    tournament_list("mtgtop8", format, &title, &deck_id, &export_text, rules)
                {
                    out.push(candidate);
                    added += 1;
                }
            }
        }
        return added;
    }

    // Formats like Duel Commander (`EDH`) link directly to `event?e=...` pages instead of
    // `archetype?a=...` pages; walk recent events and sample top-finishing decks from each.
    let events = mtgtop8_event_links(&page);
    if events.is_empty() {
        return 0;
    }
    let offset = (slot * 7) % events.len();
    let max_events = if active < TARGET_DECKS_PER_FORMAT {
        12usize
    } else {
        4usize
    };
    for event_link in events
        .iter()
        .cycle()
        .skip(offset)
        .take(events.len().min(max_events))
    {
        if added >= target {
            break;
        }
        std::thread::sleep(Duration::from_millis(MTGTOP8_PACE_MS));
        let Some(event_html) = fetch_bounded_text(client, &format!("{MTGTOP8}/{event_link}"))
        else {
            continue;
        };
        for deck_id in mtgtop8_deck_ids(&event_html, 8) {
            if added >= target {
                break;
            }
            if !seen_ids.insert(deck_id.clone()) {
                continue;
            }
            std::thread::sleep(Duration::from_millis(MTGTOP8_PACE_MS));
            let Some(export_text) =
                fetch_bounded_text(client, &format!("{MTGTOP8}/mtgo?d={deck_id}"))
            else {
                continue;
            };
            let title = format!("{format} Meta #{deck_id}");
            if let Some(candidate) =
                tournament_list("mtgtop8", format, &title, &deck_id, &export_text, rules)
            {
                out.push(candidate);
                added += 1;
            }
        }
    }
    added
}

fn goldfish_feed(client: &Client, format: &str, rules: &BracketRules, out: &mut Vec<Value>) {
    let active = rules.active_count(format, None, None);
    if active >= GOLDFISH_BACKFILL_WATERMARK {
        return;
    }
    let Some(page) = fetch_bounded_text(client, &format!("{GOLDFISH}/metagame/{format}/full"))
    else {
        return;
    };
    let archetypes = top_goldfish_archetypes(&page, format);
    if archetypes.is_empty() {
        return;
    }
    let target = if active < TARGET_DECKS_PER_FORMAT {
        20usize
    } else {
        6usize
    };
    let slot = usize::try_from(chrono::Utc::now().timestamp().div_euclid(300)).unwrap_or(0);
    let offset = (slot * 7) % archetypes.len();
    for &slug in archetypes
        .iter()
        .cycle()
        .skip(offset)
        .take(archetypes.len().min(target))
    {
        let Some(page) = fetch_bounded_text(client, &format!("{GOLDFISH}/archetype/{slug}")) else {
            continue;
        };
        let Some((_, tail)) = page.split_once("href=\"/deck/download/") else {
            continue;
        };
        let Some((id, _)) = tail.split_once('"') else {
            continue;
        };
        if id.parse::<u64>().is_err() {
            continue;
        }
        if let Some(text) = fetch_bounded_text(client, &format!("{GOLDFISH}/deck/download/{id}"))
            && let Some(candidate) = tournament_list(
                "mtggoldfish",
                format,
                &slug.replace('-', " "),
                id,
                &text,
                rules,
            )
        {
            out.push(candidate);
        }
    }
}

fn commander_feed(client: &Client, rules: &BracketRules, out: &mut Vec<Value>) {
    let slot = usize::try_from(chrono::Utc::now().timestamp().div_euclid(300)).unwrap_or(0);
    let mut seen_refs = BTreeSet::new();
    let sparse_brackets: [bool; 5] = [
        rules.active_count("commander", None, Some(1)) < TARGET_DECKS_PER_BRACKET,
        rules.active_count("commander", None, Some(2)) < TARGET_DECKS_PER_BRACKET,
        rules.active_count("commander", None, Some(3)) < TARGET_DECKS_PER_BRACKET,
        rules.active_count("commander", None, Some(4)) < TARGET_DECKS_PER_BRACKET,
        rules.active_count("commander", None, Some(5)) < TARGET_DECKS_PER_BRACKET,
    ];
    let any_sparse = sparse_brackets.iter().any(|&s| s);

    // 1. General Commander index across all 5 brackets (Exhibition B1 through cEDH B5).
    if let Ok(page) = fetch_json(client, &format!("{EDHREC}/commanders/year.json"))
        && let Some(top) = page
            .pointer("/container/json_dict/cardlists/0/cardviews")
            .and_then(Value::as_array)
    {
        let pool_len = top.len().min(100);
        let rest = pool_len.saturating_sub(4);
        let offset = if rest > 0 { (slot * 11) % rest } else { 0 };
        let take_rot = if any_sparse { 20usize } else { 6usize };
        let rotation = top
            .iter()
            .skip(4)
            .take(rest)
            .cycle()
            .skip(offset)
            .take(rest.min(take_rot));
        for (idx, commander) in top.iter().take(4).chain(rotation).enumerate() {
            let Some(slug) = commander["sanitized"].as_str().filter(|s| slug_ok(s)) else {
                continue;
            };
            for (variant, bracket) in [
                ("exhibition", 1u8),
                ("core", 2u8),
                ("upgraded", 3u8),
                ("optimized", 4u8),
                ("cedh", 5u8),
            ] {
                let is_sparse = sparse_brackets[usize::from(bracket - 1)];
                // Keep steady-state refresh light once a bracket already has >= 32 decks.
                if !is_sparse && idx >= 4 {
                    continue;
                }
                let ref_key = format!("edhrec:{slug}:{variant}");
                if !seen_refs.insert(ref_key) {
                    continue;
                }
                let url = format!("{EDHREC}/average-decks/{slug}/{variant}.json");
                if let Ok(data) = fetch_json(client, &url)
                    && let Some(candidate) = commander_list(&data, slug, variant, bracket, rules)
                {
                    out.push(candidate);
                }
            }
        }
    }

    // 2. Dedicated cEDH commander index so Bracket 5 (including Partner pairs) reaches 32+.
    if let Ok(page) = fetch_json(client, &format!("{EDHREC}/commanders/cedh.json"))
        && let Some(top) = page
            .pointer("/container/json_dict/cardlists/0/cardviews")
            .and_then(Value::as_array)
    {
        let pool_len = top.len().min(80);
        let rest = pool_len.saturating_sub(3);
        let offset = if rest > 0 { (slot * 7) % rest } else { 0 };
        let take_rot = if sparse_brackets[4] { 13usize } else { 3usize };
        let rotation = top
            .iter()
            .skip(3)
            .take(rest)
            .cycle()
            .skip(offset)
            .take(rest.min(take_rot));
        for commander in top.iter().take(3).chain(rotation) {
            let Some(slug) = commander["sanitized"].as_str().filter(|s| slug_ok(s)) else {
                continue;
            };
            let ref_key = format!("edhrec:{slug}:cedh");
            if !seen_refs.insert(ref_key) {
                continue;
            }
            let url = format!("{EDHREC}/average-decks/{slug}/cedh.json");
            if let Ok(data) = fetch_json(client, &url)
                && let Some(candidate) = commander_list(&data, slug, "cedh", 5, rules)
            {
                out.push(candidate);
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MtgjsonDeckIndexEntry {
    file_name: String,
    name: String,
    #[serde(default, rename = "type")]
    deck_type: String,
    #[serde(default)]
    release_date: String,
}

#[derive(Clone, Deserialize)]
struct MtgjsonCardRow {
    name: String,
    count: u16,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MtgjsonDeckData {
    #[serde(default)]
    commander: Vec<MtgjsonCardRow>,
    #[serde(default)]
    main_board: Vec<MtgjsonCardRow>,
    #[serde(default)]
    side_board: Vec<MtgjsonCardRow>,
}

fn classify_mtgjson_format(deck_type: &str) -> Option<&'static str> {
    if !PLAYABLE_MTGJSON_TYPES.contains(&deck_type) {
        return None;
    }
    match deck_type {
        "Commander Deck" => Some("commander"),
        "Pioneer Challenger Deck" => Some("pioneer"),
        "Event Deck" => Some("modern"),
        "Duel Deck" => Some("legacy"),
        _ => Some("standard"),
    }
}

fn parse_mtgjson_deck(
    entry: &MtgjsonDeckIndexEntry,
    data: MtgjsonDeckData,
    format_key: &str,
    rules: &BracketRules,
) -> Option<Value> {
    let mut cards = Vec::new();
    let mut all_cards: Vec<(String, u16)> = Vec::new();
    let mut commander_names = Vec::new();
    let (mut cmd_qty, mut main_qty, mut side_qty) = (0u32, 0u32, 0u32);

    for row in data.commander {
        let name = row.name.trim();
        if row.count != 1 || name.is_empty() {
            return None;
        }
        cmd_qty = cmd_qty.checked_add(u32::from(row.count))?;
        commander_names.push(name.to_owned());
        all_cards.push((name.to_owned(), row.count));
        cards.push(json!({"name": name, "quantity": row.count, "section": "commander"}));
    }
    for row in data.main_board {
        let name = row.name.trim();
        if row.count == 0 || name.is_empty() {
            return None;
        }
        main_qty = main_qty.checked_add(u32::from(row.count))?;
        all_cards.push((name.to_owned(), row.count));
        cards.push(json!({"name": name, "quantity": row.count, "section": "main"}));
    }
    for row in data.side_board {
        let name = row.name.trim();
        if row.count == 0 || name.is_empty() {
            return None;
        }
        side_qty = side_qty.checked_add(u32::from(row.count))?;
        all_cards.push((name.to_owned(), row.count));
        cards.push(json!({"name": name, "quantity": row.count, "section": "sideboard"}));
    }

    if format_key == "commander" {
        if !(1..=2).contains(&cmd_qty) || (cmd_qty + main_qty) != 100 || side_qty != 0 {
            return None;
        }
        let bracket = 2u8.max(rules.floor_for_cards(&all_cards));
        let tier = if bracket >= 3 {
            "competitive"
        } else {
            "starter"
        };
        let label = commander_names.join(" // ");
        return Some(json!({
            "formatKey": "commander",
            "name": truncate_title(&entry.name),
            "tier": tier,
            "commanderBracket": bracket,
            "commanderName": label,
            "commanderNames": commander_names,
            "archetypeTags": ["commander", "precon"],
            "sourceProvider": "mtgjson_precon",
            "sourceDeckRef": format!("mtgjson:{}", entry.file_name),
            "cards": cards
        }));
    }

    if cmd_qty != 0 || main_qty < 60 || side_qty > 15 {
        return None;
    }
    Some(json!({
        "formatKey": format_key,
        "name": truncate_title(&entry.name),
        "tier": "starter",
        "archetypeTags": [format_key, "starter", "precon"],
        "sourceProvider": "mtgjson_precon",
        "sourceDeckRef": format!("mtgjson:{}", entry.file_name),
        "cards": cards
    }))
}

fn mtgjson_precon_feed(client: &Client, rules: &BracketRules, out: &mut Vec<Value>) {
    let Ok(payload) = fetch_json(client, &format!("{MTGJSON}/DeckList.json")) else {
        return;
    };
    let Some(raw_entries) = payload.get("data").and_then(Value::as_array) else {
        return;
    };

    let mut by_format: BTreeMap<&'static str, Vec<MtgjsonDeckIndexEntry>> = BTreeMap::new();
    let mut pre_fire_entries: Vec<MtgjsonDeckIndexEntry> = Vec::new();
    for item in raw_entries {
        let Ok(entry) = serde_json::from_value::<MtgjsonDeckIndexEntry>(item.clone()) else {
            continue;
        };
        if !entry
            .file_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || entry.file_name.is_empty()
        {
            continue;
        }
        if let Some(fmt) = classify_mtgjson_format(entry.deck_type.trim()) {
            // Collect Pre-FIRE Modern candidates (8th Edition through RNA, 2003-07-28..=2019-01-25)
            // before slicing recent decks so historical Event/Challenger lists are reachable.
            if matches!(fmt, "standard" | "pioneer" | "modern")
                && entry.release_date.as_str() >= "2003-07-28"
                && entry.release_date.as_str() <= "2019-01-25"
            {
                pre_fire_entries.push(MtgjsonDeckIndexEntry {
                    file_name: entry.file_name.clone(),
                    name: entry.name.clone(),
                    deck_type: entry.deck_type.clone(),
                    release_date: entry.release_date.clone(),
                });
            }
            by_format.entry(fmt).or_default().push(entry);
        }
    }

    let slot = usize::try_from(chrono::Utc::now().timestamp().div_euclid(300)).unwrap_or(0);
    for (fmt, mut list) in by_format {
        // Prefer recent precons first (higher legality survival in Standard/Pioneer).
        list.sort_by(|a, b| {
            b.release_date
                .cmp(&a.release_date)
                .then_with(|| a.file_name.cmp(&b.file_name))
        });
        let cap = if rules.active_count(fmt, Some("starter"), None) < 10 {
            12
        } else {
            2
        };
        let window = list.len().min(80);
        if window == 0 {
            continue;
        }
        let offset = (slot * 5) % window;
        for entry in list[..window]
            .iter()
            .cycle()
            .skip(offset)
            .take(window.min(cap))
        {
            let url = format!("{MTGJSON}/decks/{}.json", entry.file_name);
            let Ok(deck_payload) = fetch_json(client, &url) else {
                continue;
            };
            let Some(data_val) = deck_payload.get("data") else {
                continue;
            };
            let Ok(deck_data) = serde_json::from_value::<MtgjsonDeckData>(data_val.clone()) else {
                continue;
            };
            if let Some(candidate) = parse_mtgjson_deck(entry, deck_data, fmt, rules) {
                out.push(candidate);
            }
        }
    }

    if rules.active_count("pre-fire-modern", None, None) < TARGET_DECKS_PER_FORMAT
        && !pre_fire_entries.is_empty()
    {
        pre_fire_entries.sort_by(|a, b| {
            b.release_date
                .cmp(&a.release_date)
                .then_with(|| a.file_name.cmp(&b.file_name))
        });
        let window = pre_fire_entries.len().min(80);
        let offset = (slot * 7) % window;
        for entry in pre_fire_entries[..window]
            .iter()
            .cycle()
            .skip(offset)
            .take(window.min(16))
        {
            let url = format!("{MTGJSON}/decks/{}.json", entry.file_name);
            let Ok(deck_payload) = fetch_json(client, &url) else {
                continue;
            };
            let Some(data_val) = deck_payload.get("data") else {
                continue;
            };
            let Ok(deck_data) = serde_json::from_value::<MtgjsonDeckData>(data_val.clone()) else {
                continue;
            };
            if let Some(pre_fire) = parse_mtgjson_deck(entry, deck_data, "pre-fire-modern", rules) {
                out.push(pre_fire);
            }
        }
    }
}

#[cfg(test)]
fn parse_archidekt_deck(
    deck_id: u64,
    format_key: &str,
    payload: &Value,
    rules: &BracketRules,
) -> Option<Value> {
    parse_archidekt_deck_for_bracket(deck_id, format_key, None, payload, rules)
}

fn parse_archidekt_deck_for_bracket(
    deck_id: u64,
    format_key: &str,
    expected_bracket: Option<u8>,
    payload: &Value,
    rules: &BracketRules,
) -> Option<Value> {
    let title = payload.get("name").and_then(Value::as_str)?.trim();
    let raw_cards = payload.get("cards").and_then(Value::as_array)?;

    // Respect excluded categories (e.g. Maybeboard).
    let mut excluded_cats = BTreeSet::new();
    if let Some(categories) = payload.get("categories").and_then(Value::as_array) {
        for cat in categories {
            if cat.get("includedInDeck").and_then(Value::as_bool) == Some(false)
                && let Some(name) = cat.get("name").and_then(Value::as_str)
            {
                excluded_cats.insert(name.to_ascii_lowercase());
            }
        }
    }

    let is_cmd = matches!(
        format_key,
        "commander" | "predh" | "paupercommander" | "duel" | "oathbreaker" | "tlr"
    );
    let mut cards = Vec::new();
    let mut all_cards: Vec<(String, u16)> = Vec::new();
    let mut commander_names = Vec::new();
    let (mut cmd_qty, mut main_qty, mut side_qty) = (0u32, 0u32, 0u32);

    for item in raw_cards {
        let qty = u16::try_from(item.get("quantity").and_then(Value::as_u64)?).ok()?;
        if qty == 0 {
            continue;
        }
        let name = item
            .pointer("/card/oracleCard/name")
            .and_then(Value::as_str)?
            .trim();
        if name.is_empty() {
            return None;
        }
        let cats: Vec<String> = item
            .get("categories")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default();

        if cats
            .iter()
            .any(|c| c == "maybeboard" || excluded_cats.contains(c))
        {
            continue;
        }
        // In Commander-family formats, Archidekt puts Companions outside the 100-card deck.
        if is_cmd && cats.iter().any(|c| c == "companion") && !cats.iter().any(|c| c == "commander")
        {
            continue;
        }
        let is_command_zone = cats.iter().any(|c| {
            c == "commander"
                || (format_key == "oathbreaker" && (c == "oathbreaker" || c == "signature spell"))
        });
        let section = if is_command_zone {
            if qty != 1 {
                return None;
            }
            cmd_qty = cmd_qty.checked_add(u32::from(qty))?;
            commander_names.push(name.to_owned());
            "commander"
        } else if cats.iter().any(|c| c == "sideboard" || c == "companion") {
            side_qty = side_qty.checked_add(u32::from(qty))?;
            "sideboard"
        } else {
            main_qty = main_qty.checked_add(u32::from(qty))?;
            "main"
        };
        all_cards.push((name.to_owned(), qty));
        cards.push(json!({"name": name, "quantity": qty, "section": section}));
    }

    if is_cmd {
        let valid_size = match format_key {
            "oathbreaker" => cmd_qty == 2 && (cmd_qty + main_qty) == 60 && side_qty == 0,
            "tlr" => (1..=2).contains(&cmd_qty) && (cmd_qty + main_qty) == 50 && side_qty <= 10,
            _ => (1..=2).contains(&cmd_qty) && (cmd_qty + main_qty) == 100 && side_qty == 0,
        };
        if !valid_size {
            return None;
        }
        let bracket = if format_key == "commander" {
            let declared = payload
                .get("edhBracket")
                .and_then(Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
                .filter(|b| (1..=5).contains(b))
                .or_else(|| expected_bracket.filter(|b| (1..=5).contains(b)))
                .unwrap_or(2);
            Some(declared.max(rules.floor_for_cards(&all_cards)))
        } else {
            None
        };
        let label = commander_names.join(" // ");
        return Some(json!({
            "formatKey": format_key,
            "name": truncate_title(title),
            "tier": if bracket.is_some_and(|b| b <= 2) { "starter" } else { "competitive" },
            "commanderBracket": bracket,
            "commanderName": label,
            "commanderNames": commander_names,
            "archetypeTags": [format_key, "community"],
            "sourceProvider": "archidekt",
            "sourceDeckRef": format!("archidekt:{deck_id}"),
            "cards": cards
        }));
    }

    if main_qty < 60 || side_qty > 15 {
        return None;
    }
    Some(json!({
        "formatKey": format_key,
        "name": truncate_title(title),
        "tier": "competitive",
        "archetypeTags": [format_key, "community"],
        "sourceProvider": "archidekt",
        "sourceDeckRef": format!("archidekt:{deck_id}"),
        "cards": cards
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ArchidektBackfillBucket {
    format_code: u8,
    name_query: &'static str,
    format_key: &'static str,
    commander_bracket: Option<u8>,
    active_count: u32,
}

fn archidekt_backfill_buckets(rules: &BracketRules) -> Vec<ArchidektBackfillBucket> {
    let mut buckets = Vec::new();
    for &(format_code, name_query, format_key) in ARCHIDEKT_EXTENDED_FORMATS {
        let active = rules.active_count(format_key, None, None);
        if active < ARCHIDEKT_WATERMARK {
            buckets.push(ArchidektBackfillBucket {
                format_code,
                name_query,
                format_key,
                commander_bracket: None,
                active_count: active,
            });
        }
    }
    for bracket in 1u8..=5 {
        let active = rules.active_count("commander", None, Some(bracket));
        if active < TARGET_DECKS_PER_BRACKET {
            buckets.push(ArchidektBackfillBucket {
                format_code: 3,
                name_query: "",
                format_key: "commander",
                commander_bracket: Some(bracket),
                active_count: active,
            });
        }
    }
    // Prioritize critically sparse Commander brackets (< 3 active decks) ahead of
    // extended formats so upstream 429s never starve Brackets 1-5 (especially B5 cEDH).
    buckets.sort_by_key(|b| {
        let urgent_commander = b.format_key == "commander" && b.active_count < 3;
        (
            !urgent_commander,
            b.active_count,
            b.format_key,
            b.commander_bracket,
        )
    });
    buckets
}

fn archidekt_search_url(bucket: &ArchidektBackfillBucket, page: usize) -> String {
    // Penny Dreadful rotates legality every season, so `-viewCount` serves retired lists
    // whose cards rotated out; `-updatedAt` targets current-season legal lists.
    let order_by = if bucket.format_key == "penny" {
        "-updatedAt"
    } else {
        "-viewCount"
    };
    let mut url = format!(
        "{ARCHIDEKT}/v3/?deckFormat={}&page={page}&pageSize=24&orderBy={order_by}",
        bucket.format_code
    );
    if let Some(bracket) = bucket.commander_bracket {
        url.push_str(&format!("&edhBracket={bracket}"));
    }
    if !bucket.name_query.is_empty() {
        url.push_str(&format!("&name={}", bucket.name_query));
    }
    url
}

/// Skip obviously incomplete Archidekt brews (e.g. 4-card sketches or 140-card piles) before
/// spending a rate-limited detail HTTP fetch. Fail-open when `size` is absent.
fn archidekt_listing_size_plausible(format_key: &str, size: Option<u64>) -> bool {
    let Some(s) = size else {
        return true;
    };
    match format_key {
        "commander" | "predh" | "paupercommander" | "duel" => (100..=105).contains(&s),
        "oathbreaker" => (60..=62).contains(&s),
        "tlr" => (50..=60).contains(&s),
        _ => (60..=80).contains(&s),
    }
}

fn fetch_archidekt_json_polite(client: &Client, url: &str) -> Result<Option<Value>, ()> {
    for attempt in 0..2 {
        std::thread::sleep(Duration::from_millis(ARCHIDEKT_PACE_MS));
        let Ok(resp) = client.get(url).header("Accept", "application/json").send() else {
            return Ok(None);
        };
        if resp.status().as_u16() == 429 {
            if attempt == 0 {
                tracing::info!("archidekt rate-limited (429); backing off 4s before single retry");
                std::thread::sleep(Duration::from_millis(ARCHIDEKT_RATE_LIMIT_BACKOFF_MS));
                continue;
            }
            tracing::info!("archidekt rate-limited (429) after retry; stopping backfill cleanly");
            return Err(());
        }
        if !resp.status().is_success() {
            return Ok(None);
        }
        return Ok(resp.json::<Value>().ok());
    }
    Ok(None)
}

fn archidekt_backfill_feed(client: &Client, rules: &BracketRules, out: &mut Vec<Value>) {
    let buckets = archidekt_backfill_buckets(rules);
    if buckets.is_empty() {
        return;
    }
    let slot = usize::try_from(chrono::Utc::now().timestamp().div_euclid(300)).unwrap_or(0);
    let mut seen_deck_ids = BTreeSet::new();
    let mut detail_fetches = 0usize;

    for bucket in buckets {
        if detail_fetches >= ARCHIDEKT_MAX_DETAIL_FETCHES_PER_RUN {
            break;
        }
        let per_bucket_budget = if bucket.active_count < 16 { 24 } else { 14 };
        // Penny Dreadful rotates every season, so only page 1 of `-updatedAt` reflects
        // current-season legality. Name-filtered searches (e.g. Pre-FIRE Modern, Old School)
        // have 1-3 pages total, while broad format/bracket searches have 10+ pages; always
        // fall back to page 1 on empty.
        let max_pages = if bucket.format_key == "penny" {
            1
        } else if !bucket.name_query.is_empty() {
            2
        } else {
            10
        };
        let preferred_page = (slot % max_pages) + 1;
        let search_url = archidekt_search_url(&bucket, preferred_page);
        let mut listing = match fetch_archidekt_json_polite(client, &search_url) {
            Ok(Some(json)) => json,
            Ok(None) => continue,
            Err(()) => return,
        };
        let has_results = listing
            .get("results")
            .and_then(Value::as_array)
            .is_some_and(|arr| !arr.is_empty());
        if !has_results && preferred_page > 1 {
            let fallback_url = archidekt_search_url(&bucket, 1);
            listing = match fetch_archidekt_json_polite(client, &fallback_url) {
                Ok(Some(json)) => json,
                Ok(None) => continue,
                Err(()) => return,
            };
        }
        let Some(results) = listing.get("results").and_then(Value::as_array) else {
            continue;
        };
        let offset = if results.is_empty() {
            0
        } else {
            (slot * 11) % results.len()
        };
        let mut bucket_fetches = 0usize;
        for item in results.iter().cycle().skip(offset).take(results.len()) {
            if bucket_fetches >= per_bucket_budget
                || detail_fetches >= ARCHIDEKT_MAX_DETAIL_FETCHES_PER_RUN
            {
                break;
            }
            let Some(deck_id) = item.get("id").and_then(Value::as_u64) else {
                continue;
            };
            if !archidekt_listing_size_plausible(
                bucket.format_key,
                item.get("size").and_then(Value::as_u64),
            ) {
                continue;
            }
            if !seen_deck_ids.insert(deck_id) {
                continue;
            }
            bucket_fetches += 1;
            detail_fetches += 1;
            let deck_url = format!("{ARCHIDEKT}/{deck_id}/");
            let deck_json = match fetch_archidekt_json_polite(client, &deck_url) {
                Ok(Some(json)) => json,
                Ok(None) => continue,
                Err(()) => return,
            };
            if let Some(candidate) = parse_archidekt_deck_for_bracket(
                deck_id,
                bucket.format_key,
                bucket.commander_bracket,
                &deck_json,
                rules,
            ) {
                out.push(candidate);
            }
        }
    }
}

fn crucible_curated_seed_feed(out: &mut Vec<Value>) {
    for deck in crate::crucible_format::curated_decks() {
        let cards: Vec<Value> = deck
            .cards
            .iter()
            .map(|c| {
                json!({
                    "name": c.name,
                    "quantity": c.quantity,
                    "section": c.section,
                })
            })
            .collect();
        out.push(json!({
            "formatKey": "crucible",
            "sourceProvider": "curated_seed",
            "sourceDeckRef": deck.source_deck_ref,
            "name": deck.name,
            "tier": deck.tier,
            "archetypeTags": deck.archetype_tags,
            "cards": cards,
        }));
    }
}

/// Postgres checkpoints pages privately and publishes only once all are ready.
/// A fresh invocation resumes the current generation from its durable cursor.
pub(super) fn reconcile(
    backend: &BackendClient,
    release: Option<&crate::native_game::CommanderRelease>,
    domain: &'static str,
) -> Result<(), String> {
    let mut after: Option<uuid::Uuid> = None;
    let mut limit = 32;
    loop {
        let page = backend.rpc_diagnostic::<Value>(
            "reconcile_ai_system_pool_legality_page",
            &json!({
                "p_commander_legality": release.map(|r| r.legality_revision_id),
                "p_after":after,"p_limit":limit,
            }),
        );
        match page {
            Ok(value) if value.get("nextCursor") == Some(&Value::Null) => {
                tracing::info!(domain, "reconciled ai_system_pool legality");
                return Ok(());
            }
            Ok(value) => {
                let cursor = value["nextCursor"]
                    .as_str()
                    .and_then(|s| s.parse::<uuid::Uuid>().ok());
                if cursor <= after {
                    return Err("invalid_pool_reconciliation_cursor".into());
                }
                after = cursor;
            }
            // A timed-out PostgreSQL statement rolls back the entire page.
            // Retry from the last committed cursor with less work.
            Err(crate::backend::RpcDiagnosticError::Http {
                pg_code: Some(code),
                ..
            }) if code == "57014" && limit > 1 => {
                limit /= 2;
            }
            Err(err) => {
                tracing::warn!(domain,reason=%err.safe_tag(),"reconcile_ai_system_pool_legality failed");
                return Err(format!("pool_reconciliation_incomplete:{}", err.safe_tag()));
            }
        }
    }
}

fn load_rules(backend: &BackendClient) -> Result<BracketRules, String> {
    backend
        .rpc_diagnostic("ai_pool_bracket_rules", &json!({}))
        .map_err(|err| {
            let reason = err.safe_tag();
            tracing::warn!(%reason, "ai_pool_bracket_rules failed");
            format!("ai_pool_bracket_rules_unavailable:{reason}")
        })
}

pub(super) fn sync(
    client: &Client,
    backend: &BackendClient,
    release: Option<&crate::native_game::CommanderRelease>,
) -> Result<Option<String>, String> {
    reconcile(backend, release, "ai_system_pool")?;
    let rules = load_rules(backend)?;
    let mut candidates = Vec::new();

    crucible_curated_seed_feed(&mut candidates);
    commander_feed(client, &rules, &mut candidates);
    mtgjson_precon_feed(client, &rules, &mut candidates);

    // Prioritize the most underrepresented MTGTop8 formats first (e.g., canadian-highlander
    // and duel at 0 decks) so upstream rate limits never starve sparse formats.
    let mut mtgtop8_order: Vec<(&str, &str)> = MTGTOP8_FORMATS.to_vec();
    mtgtop8_order.sort_by_key(|&(_, fmt)| rules.active_count(fmt, None, None));
    for (code, format) in mtgtop8_order {
        let _ = mtgtop8_feed(client, code, format, &rules, &mut candidates);
    }
    for &format in GOLDFISH_FORMATS {
        goldfish_feed(client, format, &rules, &mut candidates);
    }
    archidekt_backfill_feed(client, &rules, &mut candidates);

    let mut candidates_by_format: BTreeMap<String, usize> = BTreeMap::new();
    for candidate in &candidates {
        if let Some(fmt) = candidate.get("formatKey").and_then(Value::as_str) {
            *candidates_by_format.entry(fmt.to_owned()).or_default() += 1;
        }
    }
    tracing::info!(?candidates_by_format, "fetched ai_system_pool candidates");

    if candidates.is_empty() {
        return Err("ai_system_pool_upstream_empty".to_owned());
    }

    let mut admitted = 0usize;
    let mut rpc_errors = 0usize;
    let mut rejections_by_reason: BTreeMap<String, usize> = BTreeMap::new();
    let mut top_blockers: BTreeMap<String, usize> = BTreeMap::new();

    for candidate in &candidates {
        let is_commander = candidate.get("formatKey").and_then(Value::as_str) == Some("commander");
        let outcome = match backend.rpc_diagnostic::<ImportOutcome>(
            "import_ai_pool_deck_v2",
            &json!({
                "p_candidate": candidate,
                "p_release": if is_commander { release.map(|r| r.release_id) } else { None },
                "p_commander_legality": if is_commander { release.map(|r| r.legality_revision_id) } else { None },
            }),
        ) {
            Ok(outcome) => outcome,
            Err(err) => {
                rpc_errors += 1;
                *rejections_by_reason
                    .entry("rpc_error".to_owned())
                    .or_default() += 1;
                tracing::warn!(
                    reason = %err.safe_tag(),
                    "import_ai_pool_deck_v2 rpc failed; continuing remaining candidates"
                );
                continue;
            }
        };
        if outcome.admitted {
            admitted += 1;
        } else {
            let reason = outcome.reason.unwrap_or_else(|| "unknown".to_owned());
            *rejections_by_reason.entry(reason.clone()).or_default() += 1;
            if reason == "unsupported_engine_cards" {
                for card in outcome.offending_cards {
                    *top_blockers.entry(card).or_default() += 1;
                }
            }
        }
    }

    tracing::info!(
        admitted,
        rpc_errors,
        total_candidates = candidates.len(),
        ?rejections_by_reason,
        top_unsupported_cards = ?top_blockers.into_iter().take(10).collect::<Vec<_>>(),
        "ai_system_pool sync completed"
    );

    if rpc_errors == candidates.len() {
        return Err("ai_pool_import_failed".to_owned());
    }
    if admitted == 0 {
        return Err("ai_pool_no_eligible_decks".to_owned());
    }
    Ok(Some(format!(
        "ai-pool:admitted-{admitted}-of-{}",
        candidates.len()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backend::BackendConfig,
        test_http::{Mock, Step},
    };

    fn mock_backend(mock: &Mock) -> BackendClient {
        BackendClient::new(
            BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
            "ai-pool-test",
            Duration::from_secs(2),
        )
        .unwrap()
    }

    #[test]
    fn reconciliation_retries_timeout_at_same_cursor_with_smaller_page() {
        let path = "/rest/v1/rpc/reconcile_ai_system_pool_legality_page";
        let cursor = uuid::Uuid::new_v4();
        let mut timeout = Step::json(path, json!({"code":"57014"}));
        timeout.status = 500;
        let mock = Mock::new(vec![
            Step::json(path, json!({"nextCursor":cursor})),
            timeout,
            Step::json(path, json!({"nextCursor":null})),
        ]);
        reconcile(&mock_backend(&mock), None, "scryfall_catalog").unwrap();
        let calls = mock.finish();
        for (call, (after, limit)) in
            calls
                .iter()
                .zip([(None, 32), (Some(cursor), 32), (Some(cursor), 16)])
        {
            let payload: Value = serde_json::from_slice(&call.2).unwrap();
            assert_eq!(
                payload,
                json!({"p_after":after,"p_limit":limit,"p_commander_legality":null})
            );
        }
    }

    #[test]
    fn failed_page_stops_publication_and_retry_resumes_server_checkpoint() {
        let path = "/rest/v1/rpc/reconcile_ai_system_pool_legality_page";
        let mut failure = Step::json(path, json!({"code":"55P03","message":"private detail"}));
        failure.status = 500;
        let first = uuid::Uuid::new_v4();
        let mock = Mock::new(vec![
            Step::json(path, json!({"nextCursor":first})),
            failure,
            Step::json(path, json!({"nextCursor":null})),
        ]);
        let backend = mock_backend(&mock);
        assert_eq!(
            sync(&Client::new(), &backend, None).unwrap_err(),
            "pool_reconciliation_incomplete:http_500_pg_55P03"
        );
        reconcile(&backend, None, "ai_system_pool").unwrap();
        for (call, after) in mock.finish().iter().zip([None, Some(first), None]) {
            let payload: Value = serde_json::from_slice(&call.2).unwrap();
            assert_eq!(payload["p_after"], json!(after));
        }
    }

    #[test]
    fn invalid_reconciliation_cursor_is_not_completion() {
        let path = "/rest/v1/rpc/reconcile_ai_system_pool_legality_page";
        let mock = Mock::new(vec![Step::json(path, json!({}))]);
        assert!(reconcile(&mock_backend(&mock), None, "scryfall_catalog").is_err());
        mock.finish();
    }

    #[test]
    fn missing_publications_use_embedded_rules_but_malformed_rules_fail_closed() {
        let path = "/rest/v1/rpc/ai_pool_bracket_rules";
        let mock = Mock::new(vec![
            Step::json(
                path,
                json!({
                    "manifest": null, "gameChangers": ["example"],
                    "canlanderPoints": {}, "poolInventory": []
                }),
            ),
            Step::json(
                path,
                json!({"canlanderPoints": {"private card": "invalid"}}),
            ),
        ]);
        let backend = mock_backend(&mock);
        let rules = load_rules(&backend).unwrap();
        assert_eq!(rules.floor_for_cards(&[("Armageddon".into(), 1)]), 5);
        assert_eq!(rules.floor_for_cards(&[("Example".into(), 1)]), 3);
        assert_eq!(
            rules.canlander_points_total(&[("Black Lotus".into(), 1)]),
            7
        );
        assert_eq!(
            load_rules(&backend).err().unwrap(),
            "ai_pool_bracket_rules_unavailable:decode_json"
        );
        mock.finish();
    }

    #[test]
    fn consumes_canonical_counts_and_partner_commanders() {
        let mut data = json!({
            "deck": {
                "commander_v2": [["Kraum, Ludevic's Opus", 1], ["Tymna the Weaver", 1]],
                "cards": {"Land": [["Island", 49], ["Plains", 49]]}
            }
        });
        let list = commander_list(
            &data,
            "kraum-ludevics-opus-tymna-the-weaver",
            "cedh",
            5,
            &BracketRules::default(),
        )
        .unwrap();
        assert_eq!(
            list["commanderNames"],
            json!(["Kraum, Ludevic's Opus", "Tymna the Weaver"])
        );
        assert_eq!(list["cards"].as_array().unwrap().len(), 4);
        assert_eq!(list["commanderBracket"], 5);

        data["deck"]["cards"]["Land"][0][1] = json!(48);
        assert!(
            commander_list(
                &data,
                "kraum-ludevics-opus-tymna-the-weaver",
                "cedh",
                5,
                &BracketRules::default()
            )
            .is_none()
        );
    }

    #[test]
    fn raises_low_feed_labels_including_dfc_front_face_and_smart_quotes() {
        let mut rules = BracketRules::default();
        rules
            .game_changers
            .insert("tergrid, god of fright".to_owned());
        rules.game_changers.insert("bolas's citadel".to_owned());

        let dfc_data = json!({
            "deck": {
                "commander_v2": [["Example", 1]],
                "cards": {
                    "Land": [["Swamp", 98]],
                    "Creatures": [["Tergrid, God of Fright // Tergrid\u{2019}s Lantern", 1]]
                }
            }
        });
        let list = commander_list(&dfc_data, "example", "core", 2, &rules).unwrap();
        assert_eq!(list["commanderBracket"], 3);

        let quote_data = json!({
            "deck": {
                "commander_v2": [["Example", 1]],
                "cards": {
                    "Land": [["Swamp", 98]],
                    "Artifacts": [["Bolas\u{2019}s Citadel", 1]]
                }
            }
        });
        let quoted = commander_list(&quote_data, "example", "exhibition", 1, &rules).unwrap();
        assert_eq!(quoted["commanderBracket"], 3);
    }

    #[test]
    fn parses_mtgtop8_sixty_duel_and_canlander_exports() {
        let mut rules = BracketRules::default();
        rules.canlander_points.insert("black lotus".to_owned(), 7);
        rules
            .canlander_points
            .insert("ancestral recall".to_owned(), 7);

        let modern = tournament_list(
            "mtgtop8",
            "modern",
            "Boros Energy",
            "922199",
            "60 Mountain\nSideboard\n15 Plains",
            &rules,
        )
        .unwrap();
        assert_eq!(modern["formatKey"], "modern");
        assert_eq!(modern["cards"][1]["section"], "sideboard");

        let duel = tournament_list(
            "mtgtop8",
            "duel",
            "Duel Deck",
            "999",
            "99 Mountain\nSideboard\n1 Ragavan, Nimble Pilferer",
            &rules,
        )
        .unwrap();
        assert_eq!(duel["formatKey"], "duel");
        assert_eq!(duel["cards"][0]["section"], "commander");
        assert_eq!(duel["commanderNames"], json!(["Ragavan, Nimble Pilferer"]));

        // Over-pointed CanLander deck (7 + 7 = 14 > 10) is rejected before RPC.
        let illegal_canlander = tournament_list(
            "mtgtop8",
            "canadian-highlander",
            "Too Many Points",
            "100",
            "1 Black Lotus\n1 Ancestral Recall\n98 Island",
            &rules,
        );
        assert!(illegal_canlander.is_none());

        let legal_canlander = tournament_list(
            "mtgtop8",
            "canadian-highlander",
            "Valid CanLander",
            "101",
            "1 Black Lotus\n99 Island",
            &rules,
        )
        .unwrap();
        assert_eq!(legal_canlander["formatKey"], "canadian-highlander");
    }

    #[test]
    fn parses_mtgjson_and_archidekt_decks() {
        let rules = BracketRules::default();
        let entry = MtgjsonDeckIndexEntry {
            file_name: "StarterCommander_SCD".into(),
            name: "Token Triumph".into(),
            deck_type: "Commander Deck".into(),
            release_date: "2022-12-02".into(),
        };
        let deck = MtgjsonDeckData {
            commander: vec![MtgjsonCardRow {
                name: "Emmara, Soul of the Accord".into(),
                count: 1,
            }],
            main_board: vec![MtgjsonCardRow {
                name: "Forest".into(),
                count: 99,
            }],
            side_board: vec![],
        };
        let parsed = parse_mtgjson_deck(&entry, deck, "commander", &rules).unwrap();
        assert_eq!(parsed["tier"], "starter");
        assert_eq!(parsed["commanderBracket"], 2);
        assert_eq!(parsed["sourceProvider"], "mtgjson_precon");

        let arch = json!({
            "name": "Pauper EDH Test",
            "categories": [
                {"name": "Commander", "includedInDeck": true},
                {"name": "Maybeboard", "includedInDeck": false}
            ],
            "cards": [
                {"quantity": 1, "categories": ["Commander"], "card": {"oracleCard": {"name": "Tatyova, Benthic Druid"}}},
                {"quantity": 99, "categories": ["Land"], "card": {"oracleCard": {"name": "Forest"}}},
                {"quantity": 1, "categories": ["Maybeboard"], "card": {"oracleCard": {"name": "Sol Ring"}}}
            ]
        });
        let parsed_arch = parse_archidekt_deck(42, "paupercommander", &arch, &rules).unwrap();
        assert_eq!(parsed_arch["formatKey"], "paupercommander");
        assert_eq!(parsed_arch["cards"].as_array().unwrap().len(), 2);

        let tlr = json!({
            "name": "Tiny Phelia",
            "categories": [{"name": "Commander", "includedInDeck": true}],
            "cards": [
                {"quantity": 1, "categories": ["Commander"], "card": {"oracleCard": {"name": "Phelia, Exuberant Shepherd"}}},
                {"quantity": 49, "categories": ["Land"], "card": {"oracleCard": {"name": "Plains"}}},
                {"quantity": 10, "categories": ["Sideboard"], "card": {"oracleCard": {"name": "Swords to Plowshares"}}}
            ]
        });
        let parsed_tlr = parse_archidekt_deck(99, "tlr", &tlr, &rules).unwrap();
        assert_eq!(parsed_tlr["formatKey"], "tlr");
        assert_eq!(
            parsed_tlr["commanderNames"],
            json!(["Phelia, Exuberant Shepherd"])
        );

        let oldschool = json!({
            "name": "Old School 93/94 UW",
            "categories": [],
            "cards": [
                {"quantity": 60, "categories": ["Land"], "card": {"oracleCard": {"name": "Island"}}}
            ]
        });
        assert_eq!(
            parse_archidekt_deck(100, "oldschool", &oldschool, &rules).unwrap()["formatKey"],
            "oldschool"
        );
    }

    #[test]
    fn extracts_bounded_mtgtop8_and_goldfish_links() {
        let gf = r#"href="/archetype/legacy-a#paper" href="/archetype/modern-../x#paper" href="/archetype/modern-a#paper""#;
        assert_eq!(top_goldfish_archetypes(gf, "modern"), ["modern-a"]);

        let top8 = r#"<a href="archetype?a=193&amp;meta=54&amp;f=MO">Boros</a>"#;
        assert_eq!(
            mtgtop8_archetype_links(top8),
            vec!["archetype?a=193&meta=54&f=MO"]
        );
        let arch = r#"<a href="event?e=95173&amp;d=922199&amp;f=MO">Deck</a>"#;
        assert_eq!(mtgtop8_first_deck_id(arch).as_deref(), Some("922199"));
    }

    #[test]
    fn enforces_edge_cases_for_tournament_precon_canlander_and_archidekt_parsers() {
        // 1. CanLander fails closed using default points even when DB rules map is empty.
        let empty_rules = BracketRules::default();
        assert!(
            tournament_list(
                "mtgtop8",
                "canadian-highlander",
                "Over Pointed Default",
                "200",
                "1 Black Lotus\n1 Ancestral Recall\n98 Island",
                &empty_rules,
            )
            .is_none()
        );

        // 2. tournament_list handles blank lines inside maindeck, SB: prefix, Sideboard:, and single-slash split cards.
        let mtgo = tournament_list(
            "mtgtop8",
            "modern",
            "Izzet Tempo",
            "201",
            "4 Fire/Ice\n\n56 Island\nSideboard:\nSB: 2 Blood Moon\n13 Mountain",
            &empty_rules,
        )
        .expect("must parse blank maindeck separator, Sideboard:, SB:, and Fire/Ice");
        assert_eq!(mtgo["cards"][0]["name"], "Fire // Ice");
        assert_eq!(mtgo["cards"][1]["section"], "main");
        assert_eq!(mtgo["cards"][2]["section"], "sideboard");
        assert_eq!(mtgo["cards"][3]["section"], "sideboard");

        // 3. Duel Commander rejects duplicate commander names in Sideboard.
        assert!(
            tournament_list(
                "mtgtop8",
                "duel",
                "Dup Duel",
                "202",
                "98 Mountain\nSideboard\n1 Ragavan, Nimble Pilferer\n1 Ragavan, Nimble Pilferer",
                &empty_rules,
            )
            .is_none()
        );

        // 4. Precon promoted to Bracket >= 3 via Game Changer must become tier "competitive".
        let mut gc_rules = BracketRules::default();
        gc_rules
            .game_changers
            .insert("fierce guardianship".to_owned());
        let precon_entry = MtgjsonDeckIndexEntry {
            file_name: "TimelessWisdom_C20".into(),
            name: "Timeless Wisdom".into(),
            deck_type: "Commander Deck".into(),
            release_date: "2020-05-15".into(),
        };
        let precon_data = MtgjsonDeckData {
            commander: vec![MtgjsonCardRow {
                name: "Gavi, Nest Warden".into(),
                count: 1,
            }],
            main_board: vec![
                MtgjsonCardRow {
                    name: "Fierce Guardianship".into(),
                    count: 1,
                },
                MtgjsonCardRow {
                    name: "Island".into(),
                    count: 98,
                },
            ],
            side_board: vec![],
        };
        let precon = parse_mtgjson_deck(&precon_entry, precon_data, "commander", &gc_rules)
            .expect("must parse precon");
        assert_eq!(precon["commanderBracket"], 3);
        assert_eq!(precon["tier"], "competitive");

        // 5. Duel Decks classify as Legacy (not Modern).
        assert_eq!(classify_mtgjson_format("Duel Deck"), Some("legacy"));
        assert_eq!(classify_mtgjson_format("Event Deck"), Some("modern"));

        // 6. Archidekt ignores Companion outside Commander 100, rejects qty=2 commander,
        //    and ignores Signature Spell outside Oathbreaker.
        let arch_with_companion = json!({
            "name": "Companion EDH",
            "categories": [],
            "cards": [
                {"quantity": 1, "categories": ["Commander"], "card": {"oracleCard": {"name": "Ayli, Eternal Pilgrim"}}},
                {"quantity": 1, "categories": ["Companion"], "card": {"oracleCard": {"name": "Lurrus of the Dream-Den"}}},
                {"quantity": 99, "categories": ["Land"], "card": {"oracleCard": {"name": "Swamp"}}}
            ]
        });
        let parsed_comp =
            parse_archidekt_deck(500, "commander", &arch_with_companion, &empty_rules)
                .expect("companion outside 100 must not break commander size check");
        assert_eq!(parsed_comp["cards"].as_array().unwrap().len(), 2);

        let arch_two_qty_cmd = json!({
            "name": "Bad Qty Commander",
            "categories": [],
            "cards": [
                {"quantity": 2, "categories": ["Commander"], "card": {"oracleCard": {"name": "Cid, Timeless Artificer"}}},
                {"quantity": 98, "categories": ["Land"], "card": {"oracleCard": {"name": "Plains"}}}
            ]
        });
        assert!(parse_archidekt_deck(501, "commander", &arch_two_qty_cmd, &empty_rules).is_none());

        let arch_sig_in_edh = json!({
            "name": "Stray Signature Spell in EDH",
            "categories": [],
            "cards": [
                {"quantity": 1, "categories": ["Commander"], "card": {"oracleCard": {"name": "Krenko, Mob Boss"}}},
                {"quantity": 1, "categories": ["Signature Spell"], "card": {"oracleCard": {"name": "Lightning Bolt"}}},
                {"quantity": 98, "categories": ["Land"], "card": {"oracleCard": {"name": "Mountain"}}}
            ]
        });
        let parsed_sig = parse_archidekt_deck(502, "commander", &arch_sig_in_edh, &empty_rules)
            .expect("stray signature spell category in commander belongs in main");
        assert_eq!(parsed_sig["commanderNames"], json!(["Krenko, Mob Boss"]));
    }

    #[test]
    fn mtgtop8_event_links_and_deck_ids_extract_duel_commander_events() {
        let format_page = r#"
            <a href="event?e=94911&amp;f=EDH">Event 1</a>
            <a href="event?e=94911&amp;d=920194&amp;f=EDH">Deck 1</a>
            <a href="event?e=94910&amp;f=EDH">Event 2</a>
            <a href="event?e=94911&amp;f=EDH">Event 1 dup</a>
        "#;
        let events = mtgtop8_event_links(format_page);
        assert_eq!(events, vec!["event?e=94911&f=EDH", "event?e=94910&f=EDH"]);

        let event_page = r#"
            <a href="?e=94911&amp;d=920194&amp;f=EDH">1st</a>
            <a href=event?e=94911&d=920195&f=EDH>2nd</a>
            <a href="?e=94911&amp;d=920194&amp;f=EDH">1st dup</a>
            <a href="?e=94911&amp;d=920196&amp;f=EDH">3rd</a>
        "#;
        assert_eq!(
            mtgtop8_deck_ids(event_page, 2),
            vec!["920194".to_owned(), "920195".to_owned()]
        );
        assert!(slug_ok("duel_commander-phelia-exuberant-shepherd"));
        // Verify Latin-1 fallback preserves accented MTGTop8 card/player names instead of failing UTF-8.
        assert_eq!(
            decode_utf8_or_latin1(b"1 Lim-D\xfbl's Vault\r\n".to_vec()),
            "1 Lim-Dûl's Vault\r\n"
        );

        // Verify unified Archidekt priority queue targets < 32 per format & per Commander bracket,
        // placing the sparsest buckets (e.g. Pauper Commander and Bracket 1) first.
        let rules = BracketRules {
            pool_inventory: vec![
                PoolInventoryBucket {
                    format_key: "paupercommander".into(),
                    tier: "competitive".into(),
                    commander_bracket: None,
                    active_count: 1,
                },
                PoolInventoryBucket {
                    format_key: "oathbreaker".into(),
                    tier: "competitive".into(),
                    commander_bracket: None,
                    active_count: 35,
                },
                PoolInventoryBucket {
                    format_key: "commander".into(),
                    tier: "starter".into(),
                    commander_bracket: Some(1),
                    active_count: 1,
                },
                PoolInventoryBucket {
                    format_key: "commander".into(),
                    tier: "competitive".into(),
                    commander_bracket: Some(4),
                    active_count: 40,
                },
            ],
            ..BracketRules::default()
        };
        let buckets = archidekt_backfill_buckets(&rules);
        assert!(buckets.iter().all(|b| b.format_key != "oathbreaker"));
        assert!(
            buckets
                .iter()
                .all(|b| !(b.format_key == "commander" && b.commander_bracket == Some(4)))
        );
        let cmd_b1 = buckets
            .iter()
            .find(|b| b.format_key == "commander" && b.commander_bracket == Some(1))
            .expect("sparse Commander B1 must be queued");
        assert!(
            archidekt_search_url(cmd_b1, 2)
                .contains("deckFormat=3&page=2&pageSize=24&orderBy=-viewCount&edhBracket=1")
        );
        let penny_bucket = buckets
            .iter()
            .find(|b| b.format_key == "penny")
            .expect("sparse Penny Dreadful must be queued");
        assert!(
            archidekt_search_url(penny_bucket, 1)
                .contains("deckFormat=10&page=1&pageSize=24&orderBy=-updatedAt")
        );
        assert!(archidekt_listing_size_plausible("tlr", Some(50)));
        assert!(archidekt_listing_size_plausible("tlr", Some(60)));
        assert!(!archidekt_listing_size_plausible("tlr", Some(4)));
        assert!(!archidekt_listing_size_plausible("tlr", Some(93)));
        assert!(archidekt_listing_size_plausible("commander", Some(100)));
        assert!(!archidekt_listing_size_plausible("commander", Some(42)));
        assert!(archidekt_listing_size_plausible("penny", Some(75)));
        assert!(archidekt_listing_size_plausible("penny", None));
        // 0-count formats sort ahead of 1-count formats.
        assert_eq!(buckets[0].active_count, 0);
    }
}
