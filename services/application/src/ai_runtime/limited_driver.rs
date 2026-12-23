//! AI decision orchestration for Booster/Cube Draft, Sealed/Limited Deckbuilding,
//! and Best-of-3 Sideboarding.
//!
//! Dispatches structured requests with pure-Rust player-perspective visual
//! screenshots (`draft`, `deckbuild`, `sideboard`) through the configured
//! `AiDecisionProvider`, validates every returned pick/deck/sideboard
//! fail-closed against pool and deck-size invariants, and provides deterministic
//! rules-valid fallbacks so AI seats never stall an event or match.

use super::{
    provider::{AiDecisionProvider, AiModelImage, AiModelRequest, AiScreenshotMode},
    quota::AiTier,
    screenshot::{
        render_deckbuild_screenshot, render_draft_screenshot, render_sideboard_screenshot,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// Card entry inside a draft pack.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDraftPackCard {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub item_id: Uuid,
    pub slot_index: i16,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pub card_definition_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pub printing_id: Option<Uuid>,
    pub name: String,
    #[serde(default)]
    pub mana_cost: String,
    #[serde(default)]
    pub type_line: String,
    #[serde(default)]
    pub oracle_text: String,
    #[serde(default)]
    pub rarity: String,
}

/// Card entry inside a drafted/sealed pool or deck section.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPoolCard {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pub card_definition_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pub printing_id: Option<Uuid>,
    pub quantity: u32,
    pub name: String,
    #[serde(default)]
    pub mana_cost: String,
    #[serde(default)]
    pub type_line: String,
    #[serde(default)]
    pub oracle_text: String,
}

/// Pending AI draft pick item returned by `app.read_native_ai_draft_work`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDraftWorkItem {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub event_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub participant_id: Uuid,
    pub seat_index: i16,
    pub pod_index: i16,
    #[serde(default)]
    pub ai_tier: AiTier,
    pub card_source: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub pack_id: Uuid,
    pub pack_number: i16,
    pub pick_number: i16,
    #[serde(default = "default_pick_mode")]
    pub pick_mode: String,
    pub picks_required: i16,
    #[serde(default)]
    pub burn_required: bool,
    pub pass_direction: String,
    #[serde(default)]
    pub pack: Vec<AiDraftPackCard>,
    #[serde(default)]
    pub pool: Vec<AiPoolCard>,
}

/// Pending AI limited/sealed deckbuild item returned by `app.read_native_ai_deckbuild_work`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDeckbuildWorkItem {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub event_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub participant_id: Uuid,
    pub seat_index: i16,
    #[serde(default)]
    pub ai_tier: AiTier,
    pub card_source: String,
    pub format_key: String,
    pub min_deck_size: u32,
    #[serde(default)]
    pub pool: Vec<AiPoolCard>,
}

/// Pending AI Bo3 between-game sideboarding item returned by `app.read_native_ai_between_game_work`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiBetweenGameWorkItem {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub decision_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub match_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub after_game_id: Uuid,
    pub expected_revision: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub source_revision_id: Uuid,
    #[serde(default)]
    pub ai_tier: AiTier,
    pub format_key: String,
    pub is_limited: bool,
    pub min_deck_size: u32,
    #[serde(default)]
    pub mainboard: Vec<AiPoolCard>,
    #[serde(default)]
    pub sideboard: Vec<AiPoolCard>,
}

/// Validated card allocation entry for limited deckbuilding or sideboarding submission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckAllocationEntry {
    pub card_definition_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printing_id: Option<Uuid>,
    pub quantity: u32,
}

/// Validated draft pick selection ready for `app.submit_native_ai_draft_pick`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedDraftPick {
    pub pick_item_ids: Vec<Uuid>,
    pub burn_item_id: Option<Uuid>,
}

fn default_pick_mode() -> String {
    "one_pick".to_owned()
}

/// Validated limited deckbuild submission ready for `app.submit_native_ai_limited_deck`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedLimitedDeck {
    pub mainboard: Vec<DeckAllocationEntry>,
    pub sideboard: Vec<DeckAllocationEntry>,
    pub basics: BTreeMap<String, u32>,
}

/// Validated Bo3 sideboarding decision ready for `app.submit_native_ai_between_game_reply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedSideboardPlan {
    pub keep_deck: bool,
    pub mainboard: Vec<DeckAllocationEntry>,
    pub sideboard: Vec<DeckAllocationEntry>,
    pub basics: BTreeMap<String, u32>,
}

const BASIC_LAND_NAMES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// Build the `AiModelRequest` for a Booster/Cube Draft pick boundary.
#[must_use]
pub fn build_draft_pick_request(work: &AiDraftWorkItem) -> AiModelRequest {
    let picks_needed = work.picks_required.clamp(1, 2) as usize;
    let needs_burn =
        work.burn_required || (work.pick_mode == "pick_and_burn" && work.pack.len() >= 2);
    let pack_json: Vec<Value> = work
        .pack
        .iter()
        .map(|c| {
            json!({
                "id": c.item_id,
                "name": c.name,
                "manaCost": c.mana_cost,
                "typeLine": c.type_line,
                "oracleText": c.oracle_text,
                "rarity": c.rarity,
            })
        })
        .collect();
    let pool_json: Vec<Value> = work
        .pool
        .iter()
        .map(|c| {
            json!({
                "name": c.name,
                "manaCost": c.mana_cost,
                "typeLine": c.type_line,
                "quantity": c.quantity,
            })
        })
        .collect();

    let compact_state = json!({
        "boundary": "draft-pick",
        "eventId": work.event_id,
        "packNumber": work.pack_number,
        "pickNumber": work.pick_number,
        "pickMode": work.pick_mode,
        "picksRequired": picks_needed,
        "burnRequired": needs_burn,
        "passDirection": work.pass_direction,
        "cardSource": work.card_source,
        "pack": pack_json,
        "pool": pool_json,
    });

    let burn_guidance = if needs_burn {
        " This is a PICK-AND-BURN draft: in addition to `pickItemIds`, you MUST choose one distinct `burnItemId` from the remaining pack cards to burn (deny the strongest threat/bomb to your opponent)."
    } else {
        " Set `burnItemId` to null."
    };

    let prompt = format!(
        "SYSTEM:\nYou are drafting a Magic: The Gathering Limited deck. Prioritize bombs, efficient removal, evasion, solid 2-color mana curve, and open lane signals.{burn_guidance} A player-perspective visual draft screenshot is attached alongside this state when available.\n\nSTATE:\n{}",
        serde_json::to_string(&compact_state).unwrap_or_else(|_| "{}".to_owned())
    );

    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["pickItemIds", "burnItemId"],
        "properties": {
            "pickItemIds": {
                "type": "array",
                "minItems": picks_needed,
                "maxItems": picks_needed,
                "items": { "type": "string" }
            },
            "burnItemId": {
                "type": ["string", "null"]
            }
        }
    });

    let images = if AiScreenshotMode::from_env().should_attach_limited() {
        vec![AiModelImage::from_screenshot(render_draft_screenshot(
            &compact_state,
            None,
            None,
        ))]
    } else {
        Vec::new()
    };

    AiModelRequest {
        tier: work.ai_tier,
        game_id: work.event_id,
        seat_id: work.participant_id,
        basis: None,
        cache_key: format!("spellwake:draft:{}:{}", work.event_id, work.participant_id),
        prompt,
        schema,
        effort_override: None,
        model_override: None,
        images,
    }
}

/// Choose draft pick item UUIDs (plus optional distinct `burn_item_id` in
/// `pick_and_burn` drafts) via the configured provider, with deterministic
/// rules-valid fallback if the provider errors or returns an unavailable item.
#[must_use]
pub fn decide_draft_pick(
    provider: &dyn AiDecisionProvider,
    work: &AiDraftWorkItem,
) -> ValidatedDraftPick {
    let picks_needed = (work.picks_required.clamp(1, 2) as usize).min(work.pack.len());
    let needs_burn =
        (work.burn_required || work.pick_mode == "pick_and_burn") && work.pack.len() > picks_needed;
    if picks_needed == 0 {
        return ValidatedDraftPick {
            pick_item_ids: Vec::new(),
            burn_item_id: None,
        };
    }
    // 100% lossless fast-path: when the pack contains exactly as many cards as must be
    // picked and no burn choice exists (e.g. Pick 15), skip the LLM roundtrip.
    if !needs_burn && work.pack.len() == picks_needed {
        return ValidatedDraftPick {
            pick_item_ids: work.pack.iter().map(|c| c.item_id).collect(),
            burn_item_id: None,
        };
    }
    let available: HashSet<Uuid> = work.pack.iter().map(|c| c.item_id).collect();
    let req = build_draft_pick_request(work);

    if let Ok(resp) = provider.decide(&req)
        && let Ok(parsed) = serde_json::from_str::<Value>(&resp.raw_json)
        && let Some(ids) = parsed.get("pickItemIds").and_then(Value::as_array)
    {
        let mut chosen = Vec::with_capacity(picks_needed);
        for raw in ids {
            if let Some(s) = raw.as_str()
                && let Ok(id) = Uuid::parse_str(s)
                && available.contains(&id)
                && !chosen.contains(&id)
            {
                chosen.push(id);
                if chosen.len() == picks_needed {
                    break;
                }
            }
        }
        if chosen.len() == picks_needed {
            let burn = if needs_burn {
                parsed
                    .get("burnItemId")
                    .and_then(Value::as_str)
                    .and_then(|s| Uuid::parse_str(s).ok())
                    .filter(|id| available.contains(id) && !chosen.contains(id))
                    .or_else(|| fallback_burn_card(work, &chosen))
            } else {
                None
            };
            return ValidatedDraftPick {
                pick_item_ids: chosen,
                burn_item_id: burn,
            };
        }
    }

    let picks = fallback_draft_pick(work, picks_needed);
    let burn = if needs_burn {
        fallback_burn_card(work, &picks)
    } else {
        None
    };
    ValidatedDraftPick {
        pick_item_ids: picks,
        burn_item_id: burn,
    }
}

/// Deterministic hate-draft burn fallback: burns the highest-threat card remaining
/// in the pack (rarity + removal power) that was not picked.
fn fallback_burn_card(work: &AiDraftWorkItem, picked: &[Uuid]) -> Option<Uuid> {
    let mut candidates: Vec<(i32, Uuid)> = work
        .pack
        .iter()
        .filter(|c| !picked.contains(&c.item_id))
        .map(|card| {
            let mut threat = match card.rarity.to_ascii_lowercase().as_str() {
                "mythic" => 60,
                "rare" => 50,
                "uncommon" => 25,
                _ => 10,
            };
            let oracle = card.oracle_text.to_ascii_lowercase();
            if oracle.contains("destroy target")
                || oracle.contains("exile target")
                || oracle.contains("deals ")
            {
                threat += 20;
            }
            (threat, card.item_id)
        })
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates.first().map(|(_, id)| *id)
}

/// Deterministic heuristic draft pick fallback (rarity + removal + color synergy).
#[must_use]
pub fn fallback_draft_pick(work: &AiDraftWorkItem, picks_needed: usize) -> Vec<Uuid> {
    let mut color_counts = [0i32; 5]; // W U B R G
    for card in &work.pool {
        count_mana_pips(&card.mana_cost, &mut color_counts, card.quantity as i32);
    }

    let mut scored: Vec<(i32, Uuid)> = work
        .pack
        .iter()
        .map(|card| {
            let mut score = match card.rarity.to_ascii_lowercase().as_str() {
                "mythic" => 55,
                "rare" => 45,
                "uncommon" => 25,
                _ => 12,
            };
            let oracle = card.oracle_text.to_ascii_lowercase();
            if oracle.contains("destroy target")
                || oracle.contains("exile target")
                || oracle.contains("deals ")
            {
                score += 18;
            }
            if card.type_line.to_ascii_lowercase().contains("creature") {
                score += 8;
            }
            let mut pips = [0i32; 5];
            count_mana_pips(&card.mana_cost, &mut pips, 1);
            for i in 0..5 {
                if pips[i] > 0 {
                    score += color_counts[i].min(12) * 2;
                }
            }
            (score, card.item_id)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(picks_needed)
        .map(|(_, id)| id)
        .collect()
}

/// Build the `AiModelRequest` for a Sealed/Limited Deckbuilding boundary.
#[must_use]
pub fn build_limited_deckbuild_request(work: &AiDeckbuildWorkItem) -> AiModelRequest {
    let min_size = work.min_deck_size.max(40);
    let pool_json: Vec<Value> = work
        .pool
        .iter()
        .filter_map(|c| {
            let def_id = c.card_definition_id?;
            Some(json!({
                "cardDefinitionId": def_id,
                "printingId": c.printing_id,
                "quantity": c.quantity,
                "name": c.name,
                "manaCost": c.mana_cost,
                "typeLine": c.type_line,
                "oracleText": c.oracle_text,
            }))
        })
        .collect();

    let compact_state = json!({
        "boundary": "limited-deckbuild",
        "eventId": work.event_id,
        "formatKey": work.format_key,
        "cardSource": work.card_source,
        "minDeckSize": min_size,
        "pool": pool_json,
        "unlimitedBasics": BASIC_LAND_NAMES,
    });

    let prompt = format!(
        "SYSTEM:\nBuild an optimal {min_size}-card Limited deck (typically 23 spells + 17 lands for 40-card Limited) from your card pool plus unlimited basic lands (Plains, Island, Swamp, Mountain, Forest). Every cardDefinitionId quantity across mainboard+sideboard must not exceed its pool quantity. A player-perspective visual deckbuild screenshot is attached alongside this state when available.\n\nSTATE:\n{}",
        serde_json::to_string(&compact_state).unwrap_or_else(|_| "{}".to_owned())
    );

    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["mainboard", "sideboard", "basics"],
        "properties": {
            "mainboard": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["cardDefinitionId", "quantity"],
                    "properties": {
                        "cardDefinitionId": { "type": "string" },
                        "quantity": { "type": "integer", "minimum": 1 }
                    }
                }
            },
            "sideboard": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["cardDefinitionId", "quantity"],
                    "properties": {
                        "cardDefinitionId": { "type": "string" },
                        "quantity": { "type": "integer", "minimum": 1 }
                    }
                }
            },
            "basics": {
                "type": "object",
                "additionalProperties": false,
                "required": ["Plains", "Island", "Swamp", "Mountain", "Forest"],
                "properties": {
                    "Plains": { "type": "integer", "minimum": 0, "maximum": 40 },
                    "Island": { "type": "integer", "minimum": 0, "maximum": 40 },
                    "Swamp": { "type": "integer", "minimum": 0, "maximum": 40 },
                    "Mountain": { "type": "integer", "minimum": 0, "maximum": 40 },
                    "Forest": { "type": "integer", "minimum": 0, "maximum": 40 }
                }
            }
        }
    });

    let images = if AiScreenshotMode::from_env().should_attach_limited() {
        vec![AiModelImage::from_screenshot(render_deckbuild_screenshot(
            &compact_state,
            None,
            None,
        ))]
    } else {
        Vec::new()
    };

    AiModelRequest {
        tier: work.ai_tier,
        game_id: work.event_id,
        seat_id: work.participant_id,
        basis: None,
        cache_key: format!(
            "spellwake:deckbuild:{}:{}",
            work.event_id, work.participant_id
        ),
        prompt,
        schema,
        effort_override: None,
        model_override: None,
        images,
    }
}

/// Build a validated Limited/Sealed deck via the configured provider, with a
/// deterministic 2-color mana-curve fallback if the model output is unavailable
/// or violates pool/size invariants.
#[must_use]
pub fn decide_limited_deckbuild(
    provider: &dyn AiDecisionProvider,
    work: &AiDeckbuildWorkItem,
) -> ValidatedLimitedDeck {
    let min_size = work.min_deck_size.max(40);
    let req = build_limited_deckbuild_request(work);

    if let Ok(resp) = provider.decide(&req)
        && let Ok(parsed) = serde_json::from_str::<Value>(&resp.raw_json)
        && let Some(validated) = parse_and_validate_limited_deck(&parsed, &work.pool, min_size)
    {
        return validated;
    }

    fallback_limited_deckbuild(&work.pool, min_size)
}

fn parse_and_validate_limited_deck(
    value: &Value,
    pool: &[AiPoolCard],
    min_size: u32,
) -> Option<ValidatedLimitedDeck> {
    let mut pool_limits: HashMap<Uuid, (u32, Option<Uuid>)> = HashMap::new();
    for card in pool {
        if let Some(def_id) = card.card_definition_id {
            let entry = pool_limits.entry(def_id).or_insert((0, card.printing_id));
            entry.0 = entry.0.saturating_add(card.quantity);
        }
    }

    let mut used: BTreeMap<Uuid, (u32, Option<Uuid>)> = BTreeMap::new();
    let mut main_total = 0u32;

    for raw in value.get("mainboard")?.as_array()? {
        let def_id = Uuid::parse_str(raw.get("cardDefinitionId")?.as_str()?).ok()?;
        let qty = u32::try_from(raw.get("quantity")?.as_u64()?).ok()?;
        if qty == 0 {
            continue;
        }
        let &(max_qty, print_id) = pool_limits.get(&def_id)?;
        let prev_used = used.get(&def_id).map(|(q, _)| *q).unwrap_or(0);
        let next_used = prev_used.checked_add(qty)?;
        if next_used > max_qty {
            return None;
        }
        used.insert(def_id, (next_used, print_id));
        main_total = main_total.checked_add(qty)?;
    }

    let mainboard: Vec<DeckAllocationEntry> = used
        .iter()
        .map(|(&def_id, &(qty, print_id))| DeckAllocationEntry {
            card_definition_id: def_id,
            printing_id: print_id,
            quantity: qty,
        })
        .collect();

    let mut basics = BTreeMap::new();
    if let Some(obj) = value.get("basics").and_then(Value::as_object) {
        for name in BASIC_LAND_NAMES {
            if let Some(cnt) = obj.get(name).and_then(Value::as_u64) {
                let qty = u32::try_from(cnt).ok()?;
                if qty > 40 {
                    return None;
                }
                if qty > 0 {
                    basics.insert(name.to_owned(), qty);
                    main_total = main_total.checked_add(qty)?;
                }
            }
        }
    }

    if main_total < min_size {
        return None;
    }

    // Place all remaining unused pool cards into the sideboard.
    let mut sideboard = Vec::new();
    for (def_id, (max_qty, print_id)) in &pool_limits {
        let rem = max_qty.saturating_sub(used.get(def_id).map(|(q, _)| *q).unwrap_or(0));
        if rem > 0 {
            sideboard.push(DeckAllocationEntry {
                card_definition_id: *def_id,
                printing_id: *print_id,
                quantity: rem,
            });
        }
    }

    Some(ValidatedLimitedDeck {
        mainboard,
        sideboard,
        basics,
    })
}

/// Deterministic 2-color Limited deckbuilder fallback (23 playables + 17 basics for 40-card).
#[must_use]
pub fn fallback_limited_deckbuild(pool: &[AiPoolCard], min_size: u32) -> ValidatedLimitedDeck {
    let target_spells = ((min_size * 23) / 40).max(1);
    let mut color_totals = [0i32; 5];
    for c in pool {
        if !c.type_line.to_ascii_lowercase().contains("land") {
            count_mana_pips(&c.mana_cost, &mut color_totals, c.quantity as i32);
        }
    }

    let mut ranked_colors: Vec<(usize, i32)> = color_totals.iter().copied().enumerate().collect();
    ranked_colors.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let primary_c = ranked_colors[0].0;
    let secondary_c = ranked_colors[1].0;

    let mut candidates: Vec<(i32, &AiPoolCard)> = pool
        .iter()
        .filter(|c| c.card_definition_id.is_some() && c.quantity > 0)
        .map(|c| {
            let mut pips = [0i32; 5];
            count_mana_pips(&c.mana_cost, &mut pips, 1);
            let total_pips: i32 = pips.iter().sum();
            let on_color = pips[primary_c] + pips[secondary_c];
            let mut score = if total_pips == 0 {
                20 // colorless / land
            } else if on_color == total_pips {
                40 + on_color * 3
            } else {
                5
            };
            if c.type_line.to_ascii_lowercase().contains("creature") {
                score += 10;
            }
            (score, c)
        })
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));

    let mut mainboard = Vec::new();
    let mut sideboard = Vec::new();
    let mut main_nonbasic = 0u32;
    let mut used_pips = [0u32; 5];

    for (_, card) in candidates {
        let Some(def_id) = card.card_definition_id else {
            continue;
        };
        let take = card
            .quantity
            .min(target_spells.saturating_sub(main_nonbasic));
        if take > 0 {
            mainboard.push(DeckAllocationEntry {
                card_definition_id: def_id,
                printing_id: card.printing_id,
                quantity: take,
            });
            main_nonbasic += take;
            let mut p = [0i32; 5];
            count_mana_pips(&card.mana_cost, &mut p, take as i32);
            for i in 0..5 {
                used_pips[i] = used_pips[i].saturating_add(p[i].max(0) as u32);
            }
        }
        let rem = card.quantity.saturating_sub(take);
        if rem > 0 {
            sideboard.push(DeckAllocationEntry {
                card_definition_id: def_id,
                printing_id: card.printing_id,
                quantity: rem,
            });
        }
    }

    let lands_needed = min_size.saturating_sub(main_nonbasic);
    let mut basics = BTreeMap::new();
    if lands_needed > 0 {
        let p1 = used_pips[primary_c].max(1);
        let p2 = used_pips[secondary_c];
        let total = p1 + p2;
        let primary_lands = ((lands_needed * p1) / total).clamp(1, lands_needed);
        let secondary_lands = lands_needed.saturating_sub(primary_lands);
        basics.insert(BASIC_LAND_NAMES[primary_c].to_owned(), primary_lands);
        if secondary_lands > 0 {
            basics.insert(BASIC_LAND_NAMES[secondary_c].to_owned(), secondary_lands);
        }
    }

    ValidatedLimitedDeck {
        mainboard,
        sideboard,
        basics,
    }
}

/// Build the `AiModelRequest` for a Best-of-3 Sideboarding boundary.
#[must_use]
pub fn build_sideboard_request(work: &AiBetweenGameWorkItem) -> AiModelRequest {
    let compact_state = json!({
        "boundary": "sideboard",
        "matchId": work.match_id,
        "formatKey": work.format_key,
        "isLimited": work.is_limited,
        "minDeckSize": work.min_deck_size,
        "mainboard": work.mainboard,
        "sideboard": work.sideboard,
    });

    let limited_note = if work.is_limited {
        "This is a Limited Bo3 match: you may also adjust unlimited basic lands (Plains, Island, Swamp, Mountain, Forest) in `basics`."
    } else {
        "This is a Constructed Bo3 match: the combined mainboard + sideboard card multiset MUST remain identical to the original registered decklist."
    };

    let prompt = format!(
        "SYSTEM:\nYou are sideboarding between Best-of-3 games in Magic: The Gathering. {limited_note} A player-perspective visual sideboard layout screenshot is attached alongside this state when available. Set keepDeck=true to keep your current 60/40 unchanged, or keepDeck=false with full updated mainboard and sideboard arrays.\n\nSTATE:\n{}",
        serde_json::to_string(&compact_state).unwrap_or_else(|_| "{}".to_owned())
    );

    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["keepDeck", "mainboard", "sideboard", "basics"],
        "properties": {
            "keepDeck": { "type": "boolean" },
            "mainboard": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["cardDefinitionId", "quantity"],
                    "properties": {
                        "cardDefinitionId": { "type": "string" },
                        "quantity": { "type": "integer", "minimum": 1 }
                    }
                }
            },
            "sideboard": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["cardDefinitionId", "quantity"],
                    "properties": {
                        "cardDefinitionId": { "type": "string" },
                        "quantity": { "type": "integer", "minimum": 1 }
                    }
                }
            },
            "basics": {
                "type": "object",
                "additionalProperties": false,
                "required": ["Plains", "Island", "Swamp", "Mountain", "Forest"],
                "properties": {
                    "Plains": { "type": "integer", "minimum": 0, "maximum": 40 },
                    "Island": { "type": "integer", "minimum": 0, "maximum": 40 },
                    "Swamp": { "type": "integer", "minimum": 0, "maximum": 40 },
                    "Mountain": { "type": "integer", "minimum": 0, "maximum": 40 },
                    "Forest": { "type": "integer", "minimum": 0, "maximum": 40 }
                }
            }
        }
    });

    let images = if AiScreenshotMode::from_env().should_attach_limited() {
        vec![AiModelImage::from_screenshot(render_sideboard_screenshot(
            &compact_state,
            None,
            None,
        ))]
    } else {
        Vec::new()
    };

    AiModelRequest {
        tier: work.ai_tier,
        game_id: work.match_id,
        seat_id: work.seat_id,
        basis: None,
        cache_key: format!("spellwake:sideboard:{}:{}", work.match_id, work.seat_id),
        prompt,
        schema,
        effort_override: None,
        model_override: None,
        images,
    }
}

/// Decide Bo3 sideboarding via the configured provider, falling back cleanly to
/// `keep_deck: true` if the model fails or submits an illegal swap.
#[must_use]
pub fn decide_sideboarding(
    provider: &dyn AiDecisionProvider,
    work: &AiBetweenGameWorkItem,
) -> ValidatedSideboardPlan {
    let keep = ValidatedSideboardPlan {
        keep_deck: true,
        mainboard: Vec::new(),
        sideboard: Vec::new(),
        basics: BTreeMap::new(),
    };

    let req = build_sideboard_request(work);
    let Ok(resp) = provider.decide(&req) else {
        return keep;
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&resp.raw_json) else {
        return keep;
    };
    if parsed.get("keepDeck").and_then(Value::as_bool) != Some(false) {
        return keep;
    }

    let mut combined_pool: Vec<AiPoolCard> =
        Vec::with_capacity(work.mainboard.len() + work.sideboard.len());
    for card in work.mainboard.iter().chain(work.sideboard.iter()) {
        // In Limited Bo3, basic lands are chosen fresh via `basics`; exclude prior-game
        // basic lands from the pool so unused Game-1 basics never bloat into `sideboard`.
        if work.is_limited && BASIC_LAND_NAMES.contains(&card.name.as_str()) {
            continue;
        }
        combined_pool.push(card.clone());
    }

    let Some(validated) =
        parse_and_validate_limited_deck(&parsed, &combined_pool, work.min_deck_size.max(40))
    else {
        return keep;
    };

    // For Constructed Bo3, ensure no extra basics were invented beyond the registered pool.
    if !work.is_limited && !validated.basics.is_empty() {
        return keep;
    }

    ValidatedSideboardPlan {
        keep_deck: false,
        mainboard: validated.mainboard,
        sideboard: validated.sideboard,
        basics: validated.basics,
    }
}

fn count_mana_pips(mana_cost: &str, out: &mut [i32; 5], weight: i32) {
    for (idx, sym) in ["{W}", "{U}", "{B}", "{R}", "{G}"].iter().enumerate() {
        let count = mana_cost.matches(sym).count() as i32;
        out[idx] = out[idx].saturating_add(count * weight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_runtime::provider::StaticScriptedProvider;

    fn sample_pool_cards(count: usize, color_sym: &str) -> Vec<AiPoolCard> {
        (0..count)
            .map(|i| AiPoolCard {
                card_definition_id: Some(Uuid::from_u128(0x1000 + i as u128)),
                printing_id: Some(Uuid::from_u128(0x2000 + i as u128)),
                quantity: 1,
                name: format!("Test Spell {i}"),
                mana_cost: format!("{{1}}{color_sym}"),
                type_line: "Creature - Wizard".to_owned(),
                oracle_text: String::new(),
            })
            .collect()
    }

    #[test]
    fn draft_pick_accepts_valid_worker_pick_and_falls_back_on_invalid_id() {
        let bolt_id = Uuid::from_u128(0xAAAA);
        let bear_id = Uuid::from_u128(0xBBBB);
        let work = AiDraftWorkItem {
            event_id: Uuid::from_u128(1),
            participant_id: Uuid::from_u128(2),
            seat_index: 0,
            pod_index: 0,
            ai_tier: AiTier::Advanced,
            card_source: "booster_draft".to_owned(),
            pack_id: Uuid::from_u128(3),
            pack_number: 1,
            pick_number: 1,
            pick_mode: "one_pick".to_owned(),
            picks_required: 1,
            burn_required: false,
            pass_direction: "left".to_owned(),
            pack: vec![
                AiDraftPackCard {
                    item_id: bear_id,
                    slot_index: 0,
                    card_definition_id: Some(Uuid::from_u128(10)),
                    printing_id: None,
                    name: "Grizzly Bears".to_owned(),
                    mana_cost: "{1}{G}".to_owned(),
                    type_line: "Creature - Bear".to_owned(),
                    oracle_text: String::new(),
                    rarity: "common".to_owned(),
                },
                AiDraftPackCard {
                    item_id: bolt_id,
                    slot_index: 1,
                    card_definition_id: Some(Uuid::from_u128(11)),
                    printing_id: None,
                    name: "Lightning Bolt".to_owned(),
                    mana_cost: "{R}".to_owned(),
                    type_line: "Instant".to_owned(),
                    oracle_text: "Lightning Bolt deals 3 damage to any target.".to_owned(),
                    rarity: "rare".to_owned(),
                },
            ],
            pool: vec![],
        };

        let good_provider = StaticScriptedProvider::new(
            vec![json!({ "pickItemIds": [bear_id], "burnItemId": null }).to_string()],
            "{}".to_owned(),
        );
        assert_eq!(
            decide_draft_pick(&good_provider, &work),
            ValidatedDraftPick {
                pick_item_ids: vec![bear_id],
                burn_item_id: None,
            }
        );

        // Bogus UUID triggers deterministic heuristic fallback -> picks rare Lightning Bolt
        let bad_provider = StaticScriptedProvider::new(
            vec![
                json!({ "pickItemIds": [Uuid::from_u128(0xDEAD)], "burnItemId": null }).to_string(),
            ],
            "{}".to_owned(),
        );
        assert_eq!(
            decide_draft_pick(&bad_provider, &work),
            ValidatedDraftPick {
                pick_item_ids: vec![bolt_id],
                burn_item_id: None,
            }
        );

        // Pick-and-burn mode: picks 1 card and burns 1 distinct threat card
        let mut burn_work = work;
        burn_work.pick_mode = "pick_and_burn".to_owned();
        burn_work.burn_required = true;
        let burn_provider = StaticScriptedProvider::new(
            vec![json!({ "pickItemIds": [bear_id], "burnItemId": bolt_id }).to_string()],
            "{}".to_owned(),
        );
        assert_eq!(
            decide_draft_pick(&burn_provider, &burn_work),
            ValidatedDraftPick {
                pick_item_ids: vec![bear_id],
                burn_item_id: Some(bolt_id),
            }
        );

        // If model tries to burn the same card it picked, fallback picks a distinct burn target
        let same_burn_provider = StaticScriptedProvider::new(
            vec![json!({ "pickItemIds": [bear_id], "burnItemId": bear_id }).to_string()],
            "{}".to_owned(),
        );
        assert_eq!(
            decide_draft_pick(&same_burn_provider, &burn_work),
            ValidatedDraftPick {
                pick_item_ids: vec![bear_id],
                burn_item_id: Some(bolt_id),
            }
        );
    }

    #[test]
    fn limited_deckbuild_produces_valid_40_card_deck_with_basics() {
        let mut pool = sample_pool_cards(14, "{R}");
        pool.extend((0..14).map(|i| AiPoolCard {
            card_definition_id: Some(Uuid::from_u128(0x3000 + i as u128)),
            printing_id: Some(Uuid::from_u128(0x4000 + i as u128)),
            quantity: 1,
            name: format!("Green Creature {i}"),
            mana_cost: "{2}{G}".to_owned(),
            type_line: "Creature - Beast".to_owned(),
            oracle_text: String::new(),
        }));

        let deck = fallback_limited_deckbuild(&pool, 40);
        let spell_total: u32 = deck.mainboard.iter().map(|e| e.quantity).sum();
        let basic_total: u32 = deck.basics.values().sum();
        assert_eq!(spell_total + basic_total, 40);
        assert_eq!(spell_total, 23);
        assert_eq!(basic_total, 17);
        assert!(deck.basics.contains_key("Mountain"));
        assert!(deck.basics.contains_key("Forest"));
    }

    #[test]
    fn sideboarding_accepts_legal_limited_swap_and_guards_constructed_basics() {
        let main = sample_pool_cards(23, "{R}");
        let side = vec![AiPoolCard {
            card_definition_id: Some(Uuid::from_u128(0x9999)),
            printing_id: Some(Uuid::from_u128(0x999A)),
            quantity: 1,
            name: "Naturalize".to_owned(),
            mana_cost: "{1}{G}".to_owned(),
            type_line: "Instant".to_owned(),
            oracle_text: "Destroy target artifact or enchantment.".to_owned(),
        }];

        let mut main_with_basics = main.clone();
        main_with_basics.push(AiPoolCard {
            card_definition_id: Some(Uuid::from_u128(0x8888)),
            printing_id: Some(Uuid::from_u128(0x8889)),
            quantity: 17,
            name: "Mountain".to_owned(),
            mana_cost: String::new(),
            type_line: "Basic Land — Mountain".to_owned(),
            oracle_text: String::new(),
        });

        let work_limited = AiBetweenGameWorkItem {
            decision_id: Uuid::from_u128(100),
            match_id: Uuid::from_u128(101),
            seat_id: Uuid::from_u128(102),
            after_game_id: Uuid::from_u128(103),
            expected_revision: "3".to_owned(),
            source_revision_id: Uuid::from_u128(104),
            ai_tier: AiTier::Advanced,
            format_key: "draft".to_owned(),
            is_limited: true,
            min_deck_size: 40,
            mainboard: main_with_basics,
            sideboard: side.clone(),
        };

        let mut swapped_main: Vec<Value> = main[..22]
            .iter()
            .map(|c| json!({ "cardDefinitionId": c.card_definition_id.unwrap(), "quantity": 1 }))
            .collect();
        swapped_main.push(
            json!({ "cardDefinitionId": side[0].card_definition_id.unwrap(), "quantity": 1 }),
        );

        let provider = StaticScriptedProvider::new(
            vec![
                json!({
                    "keepDeck": false,
                    "mainboard": swapped_main,
                    "sideboard": [{ "cardDefinitionId": main[22].card_definition_id.unwrap(), "quantity": 1 }],
                    "basics": { "Plains": 0, "Island": 0, "Swamp": 0, "Mountain": 15, "Forest": 2 }
                })
                .to_string(),
            ],
            "{}".to_owned(),
        );

        let plan = decide_sideboarding(&provider, &work_limited);
        assert!(!plan.keep_deck);
        assert_eq!(plan.mainboard.len(), 23);
        assert_eq!(
            plan.sideboard.len(),
            1,
            "Game-1 basic lands must never spill into Limited sideboard"
        );
        assert_eq!(plan.basics.get("Mountain"), Some(&15));
        assert_eq!(plan.basics.get("Forest"), Some(&2));

        // Constructed Bo3 MUST reject any plan that attempts to inject extra basic lands.
        let mut work_constructed = work_limited.clone();
        work_constructed.format_key = "standard".to_owned();
        work_constructed.is_limited = false;
        work_constructed.min_deck_size = 60;
        let constructed_provider = StaticScriptedProvider::new(
            vec![
                json!({
                    "keepDeck": false,
                    "mainboard": swapped_main,
                    "sideboard": [{ "cardDefinitionId": main[22].card_definition_id.unwrap(), "quantity": 1 }],
                    "basics": { "Mountain": 40 }
                })
                .to_string(),
            ],
            "{}".to_owned(),
        );
        let constructed_plan = decide_sideboarding(&constructed_provider, &work_constructed);
        assert!(
            constructed_plan.keep_deck,
            "Constructed Bo3 must reject extra basic land injection and fall back to keep_deck"
        );
    }

    #[test]
    fn limited_requests_attach_player_perspective_png_screenshots() {
        let draft_work = AiDraftWorkItem {
            event_id: Uuid::from_u128(1),
            participant_id: Uuid::from_u128(2),
            seat_index: 0,
            pod_index: 0,
            ai_tier: AiTier::Advanced,
            card_source: "booster_draft".to_owned(),
            pack_id: Uuid::from_u128(3),
            pack_number: 1,
            pick_number: 1,
            pick_mode: "one_pick".to_owned(),
            picks_required: 1,
            burn_required: false,
            pass_direction: "left".to_owned(),
            pack: vec![AiDraftPackCard {
                item_id: Uuid::from_u128(10),
                slot_index: 0,
                card_definition_id: Some(Uuid::from_u128(11)),
                printing_id: None,
                name: "Lightning Bolt".to_owned(),
                mana_cost: "{R}".to_owned(),
                type_line: "Instant".to_owned(),
                rarity: "uncommon".to_owned(),
                oracle_text: "Lightning Bolt deals 3 damage to any target.".to_owned(),
            }],
            pool: Vec::new(),
        };
        let draft_req = build_draft_pick_request(&draft_work);
        assert_eq!(draft_req.images.len(), 1);
        assert_eq!(draft_req.images[0].mime_type, "image/png");
        assert!(draft_req.images[0].bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let deck_work = AiDeckbuildWorkItem {
            event_id: Uuid::from_u128(1),
            participant_id: Uuid::from_u128(2),
            seat_index: 0,
            ai_tier: AiTier::Normal,
            format_key: "sealed".to_owned(),
            card_source: "official".to_owned(),
            min_deck_size: 40,
            pool: sample_pool_cards(6, "{R}"),
        };
        let deck_req = build_limited_deckbuild_request(&deck_work);
        assert_eq!(deck_req.images.len(), 1);
        assert!(deck_req.images[0].bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let sb_work = AiBetweenGameWorkItem {
            decision_id: Uuid::from_u128(100),
            match_id: Uuid::from_u128(3),
            seat_id: Uuid::from_u128(4),
            after_game_id: Uuid::from_u128(101),
            expected_revision: "1".to_owned(),
            source_revision_id: Uuid::from_u128(102),
            ai_tier: AiTier::Advanced,
            format_key: "standard".to_owned(),
            is_limited: false,
            min_deck_size: 60,
            mainboard: sample_pool_cards(4, "{R}"),
            sideboard: sample_pool_cards(2, "{G}"),
        };
        let sb_req = build_sideboard_request(&sb_work);
        assert_eq!(sb_req.images.len(), 1);
        assert!(sb_req.images[0].bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
