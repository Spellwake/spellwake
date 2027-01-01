//! AI decision orchestration for Booster/Cube Draft, Sealed/Limited Deckbuilding,
//! and Best-of-3 Sideboarding.
//!
//! Dispatches structured requests with pure-Rust player-perspective visual
//! screenshots (`draft`, `deckbuild`, `sideboard`) through the configured
//! `AiDecisionProvider`, validates every returned pick/deck/sideboard
//! against pool and deck-size invariants and leaves rejected decisions pending.

use super::{
    provider::{
        AiDecisionProvider, AiModelImage, AiModelRequest, AiProviderError, AiScreenshotMode,
    },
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

fn draft_pick_requirements(work: &AiDraftWorkItem) -> (usize, bool) {
    let picks_needed = (work.picks_required.clamp(1, 2) as usize).min(work.pack.len());
    let needs_burn =
        (work.burn_required || work.pick_mode == "pick_and_burn") && work.pack.len() > picks_needed;
    (picks_needed, needs_burn)
}

/// Build the `AiModelRequest` for a Booster/Cube Draft pick boundary.
#[must_use]
pub fn build_draft_pick_request(work: &AiDraftWorkItem) -> AiModelRequest {
    let (picks_needed, needs_burn) = draft_pick_requirements(work);
    let schema_picks = picks_needed.max(1);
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
        "picksRequired": schema_picks,
        "burnRequired": needs_burn,
        "passDirection": work.pass_direction,
        "cardSource": work.card_source,
        "pack": pack_json,
        "pool": pool_json,
    });

    let burn_guidance = if needs_burn {
        format!(
            " This is a PICK-AND-BURN draft: reply ONLY with JSON {{\"pickItemIds\":[...],\"burnItemId\":\"<uuid>\"}} containing exactly {schema_picks} pack card `id` UUID(s) in `pickItemIds` and one distinct remaining pack card `id` UUID in `burnItemId` to burn (deny the strongest threat/bomb to your opponent)."
        )
    } else {
        format!(
            " Reply ONLY with JSON {{\"pickItemIds\":[...],\"burnItemId\":null}} containing exactly {schema_picks} pack card `id` UUID(s) copied verbatim from `STATE.pack[].id` and `burnItemId` set to null."
        )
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
                "minItems": schema_picks,
                "maxItems": schema_picks,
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

fn extract_json_object_str(raw: &str) -> &str {
    let trimmed = raw.trim();
    let unfenced = if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.split_once('\n').map_or(rest, |(_, body)| body);
        after_lang
            .trim()
            .strip_suffix("```")
            .unwrap_or(after_lang)
            .trim()
    } else {
        trimmed
    };
    if unfenced.starts_with('{') && unfenced.ends_with('}') {
        return unfenced;
    }
    if let (Some(start), Some(end)) = (unfenced.find('{'), unfenced.rfind('}'))
        && start < end
    {
        return &unfenced[start..=end];
    }
    unfenced
}

fn model_reply(
    provider: &dyn AiDecisionProvider,
    request: &AiModelRequest,
) -> Result<Value, AiProviderError> {
    let reply = provider.decide(request)?;
    let slice = extract_json_object_str(&reply.raw_json);
    serde_json::from_str(slice)
        .map_err(|_| AiProviderError::MalformedResponse("invalid decision JSON"))
}

fn resolve_pack_item_from_value(
    value: &Value,
    pack: &[AiDraftPackCard],
    available: &HashSet<Uuid>,
) -> Option<Uuid> {
    if let Some(raw) = value.as_str() {
        return resolve_pack_item_from_str(raw, pack, available);
    }
    if let Some(obj) = value.as_object() {
        for key in ["id", "itemId", "item_id", "cardDefinitionId", "printingId"] {
            if let Some(raw) = obj.get(key).and_then(Value::as_str)
                && let Some(found) = resolve_pack_item_from_str(raw, pack, available)
            {
                return Some(found);
            }
        }
        if let Some(name) = obj.get("name").and_then(Value::as_str)
            && let Some(found) = resolve_pack_item_from_str(name, pack, available)
        {
            return Some(found);
        }
        if let Some(slot) = obj
            .get("slotIndex")
            .or_else(|| obj.get("slot_index"))
            .and_then(Value::as_i64)
            && let Ok(slot_i16) = i16::try_from(slot)
            && let Some(card) = pack
                .iter()
                .find(|c| c.slot_index == slot_i16 && available.contains(&c.item_id))
        {
            return Some(card.item_id);
        }
    }
    None
}

fn resolve_pack_item_from_str(
    raw: &str,
    pack: &[AiDraftPackCard],
    available: &HashSet<Uuid>,
) -> Option<Uuid> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(uuid) = Uuid::parse_str(trimmed) {
        if available.contains(&uuid) {
            return Some(uuid);
        }
        if let Some(card) = pack
            .iter()
            .find(|c| available.contains(&c.item_id) && c.card_definition_id == Some(uuid))
        {
            return Some(card.item_id);
        }
        if let Some(card) = pack
            .iter()
            .find(|c| available.contains(&c.item_id) && c.printing_id == Some(uuid))
        {
            return Some(card.item_id);
        }
        return None;
    }
    let normalized = trimmed.to_ascii_lowercase();
    pack.iter()
        .find(|c| {
            available.contains(&c.item_id) && c.name.trim().to_ascii_lowercase() == normalized
        })
        .map(|c| c.item_id)
}

fn is_empty_burn_sentinel(val: &Value) -> bool {
    match val {
        Value::Null => true,
        Value::String(s) => {
            let t = s.trim();
            t.is_empty() || t.eq_ignore_ascii_case("null") || t.eq_ignore_ascii_case("none")
        }
        Value::Array(arr) => arr.is_empty(),
        _ => false,
    }
}

fn parse_and_validate_draft_pick(
    parsed: &Value,
    work: &AiDraftWorkItem,
    picks_needed: usize,
    needs_burn: bool,
) -> Result<ValidatedDraftPick, AiProviderError> {
    let invalid = || AiProviderError::MalformedResponse("invalid draft choice");
    let obj = parsed.as_object().ok_or_else(invalid)?;

    let raw_picks_val = [
        "pickItemIds",
        "pick_item_ids",
        "pickItemId",
        "pick_item_id",
        "picks",
        "pick",
        "selectedItemIds",
        "selectedIds",
    ]
    .iter()
    .find_map(|key| obj.get(*key))
    .ok_or_else(invalid)?;

    let pick_entries: Vec<&Value> = match raw_picks_val {
        Value::Array(arr) => arr.iter().collect(),
        single @ (Value::String(_) | Value::Object(_)) => vec![single],
        _ => return Err(invalid()),
    };
    if pick_entries.len() != picks_needed {
        return Err(invalid());
    }

    let mut available: HashSet<Uuid> = work.pack.iter().map(|card| card.item_id).collect();
    let mut picks = Vec::with_capacity(picks_needed);
    for entry in pick_entries {
        let resolved =
            resolve_pack_item_from_value(entry, &work.pack, &available).ok_or_else(invalid)?;
        if !available.remove(&resolved) {
            return Err(invalid());
        }
        picks.push(resolved);
    }

    let raw_burn_val = ["burnItemId", "burn_item_id", "burnId", "burn"]
        .iter()
        .find_map(|key| obj.get(*key));

    let burn = match raw_burn_val {
        None => None,
        Some(v) if is_empty_burn_sentinel(v) => None,
        Some(Value::Array(arr)) if arr.len() == 1 => Some(
            resolve_pack_item_from_value(&arr[0], &work.pack, &available).ok_or_else(invalid)?,
        ),
        Some(v) => {
            Some(resolve_pack_item_from_value(v, &work.pack, &available).ok_or_else(invalid)?)
        }
    };

    if burn.is_some() != needs_burn || burn.is_some_and(|id| !available.contains(&id)) {
        return Err(invalid());
    }

    Ok(ValidatedDraftPick {
        pick_item_ids: picks,
        burn_item_id: burn,
    })
}

/// Validate both the pick and the burn before submitting either.
/// # Errors
/// Returns the provider failure or a rejected draft decision.
pub fn decide_draft_pick(
    provider: &dyn AiDecisionProvider,
    work: &AiDraftWorkItem,
) -> Result<ValidatedDraftPick, AiProviderError> {
    let invalid = || AiProviderError::MalformedResponse("invalid draft choice");
    let (picks_needed, needs_burn) = draft_pick_requirements(work);
    if picks_needed == 0 {
        return Err(invalid());
    }
    // No choice exists when every remaining card must be taken.
    if work.pack.len() == picks_needed {
        return Ok(ValidatedDraftPick {
            pick_item_ids: work.pack.iter().map(|c| c.item_id).collect(),
            burn_item_id: None,
        });
    }
    if provider.quota_exhausted(work.ai_tier, None) {
        return Err(AiProviderError::QuotaCooldown);
    }
    let request = build_draft_pick_request(work);
    let first_err = match model_reply(provider, &request)
        .and_then(|parsed| parse_and_validate_draft_pick(&parsed, work, picks_needed, needs_burn))
    {
        Ok(valid) => return Ok(valid),
        Err(err @ AiProviderError::MalformedResponse(_)) => err,
        Err(other) => return Err(other),
    };

    tracing::warn!(
        event_id = %work.event_id,
        tier = work.ai_tier.as_str(),
        pack_len = work.pack.len(),
        picks_needed,
        needs_burn,
        error = %first_err,
        "AI draft pick response rejected on attempt 1; retrying once with explicit schema reminder"
    );

    let mut retry_req = request;
    let valid_ids: Vec<String> = work.pack.iter().map(|c| c.item_id.to_string()).collect();
    let burn_hint = if needs_burn {
        "and `burnItemId` set to one DIFFERENT UUID from the list above"
    } else {
        "and `burnItemId` set to null"
    };
    retry_req.prompt.push_str(&format!(
        "\n\nRETRY CORRECTION: Your previous reply was rejected. Output ONLY a single minified JSON object {{\"pickItemIds\":[...],\"burnItemId\":...}} with exactly {picks_needed} distinct UUID(s) from [{}] {burn_hint}.",
        valid_ids.join(", ")
    ));
    let parsed = model_reply(provider, &retry_req)?;
    parse_and_validate_draft_pick(&parsed, work, picks_needed, needs_burn)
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

/// # Errors
/// Returns the provider failure or an invalid allocation without creating a replacement deck.
pub fn decide_limited_deckbuild(
    provider: &dyn AiDecisionProvider,
    work: &AiDeckbuildWorkItem,
) -> Result<ValidatedLimitedDeck, AiProviderError> {
    if provider.quota_exhausted(work.ai_tier, None) {
        return Err(AiProviderError::QuotaCooldown);
    }
    let parsed = model_reply(provider, &build_limited_deckbuild_request(work))?;
    parse_and_validate_limited_deck(&parsed, &work.pool, work.min_deck_size.max(40))
        .ok_or(AiProviderError::MalformedResponse("invalid Limited deck"))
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
            return None;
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
    let obj = value.get("basics")?.as_object()?;
    if obj.len() != BASIC_LAND_NAMES.len() {
        return None;
    }
    for name in BASIC_LAND_NAMES {
        let qty = u32::try_from(obj.get(name)?.as_u64()?).ok()?;
        if qty > 40 {
            return None;
        }
        if qty > 0 {
            basics.insert(name.to_owned(), qty);
            main_total = main_total.checked_add(qty)?;
        }
    }
    if main_total < min_size {
        return None;
    }

    // Accept only the submitted sideboard, with the exact remaining pool quantities.
    let mut sideboard = Vec::new();
    for raw in value.get("sideboard")?.as_array()? {
        let def_id = Uuid::parse_str(raw.get("cardDefinitionId")?.as_str()?).ok()?;
        let qty = u32::try_from(raw.get("quantity")?.as_u64()?).ok()?;
        if qty == 0 {
            return None;
        }
        let &(max_qty, printing_id) = pool_limits.get(&def_id)?;
        let total = used.entry(def_id).or_insert((0, printing_id));
        total.0 = total.0.checked_add(qty)?;
        if total.0 > max_qty {
            return None;
        }
        sideboard.push(DeckAllocationEntry {
            card_definition_id: def_id,
            printing_id,
            quantity: qty,
        });
    }
    if pool_limits
        .iter()
        .any(|(id, limit)| used.get(id) != Some(limit))
    {
        return None;
    }
    Some(ValidatedLimitedDeck {
        mainboard,
        sideboard,
        basics,
    })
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

/// # Errors
/// Keeping a deck requires an affirmative model decision. Transport and validation errors propagate.
pub fn decide_sideboarding(
    provider: &dyn AiDecisionProvider,
    work: &AiBetweenGameWorkItem,
) -> Result<ValidatedSideboardPlan, AiProviderError> {
    if provider.quota_exhausted(work.ai_tier, None) {
        return Err(AiProviderError::QuotaCooldown);
    }
    let parsed = model_reply(provider, &build_sideboard_request(work))?;
    let invalid = || AiProviderError::MalformedResponse("invalid sideboard choice");
    if parsed
        .get("keepDeck")
        .and_then(Value::as_bool)
        .ok_or_else(invalid)?
    {
        return Ok(ValidatedSideboardPlan {
            keep_deck: true,
            mainboard: Vec::new(),
            sideboard: Vec::new(),
            basics: BTreeMap::new(),
        });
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
        return Err(invalid());
    };

    // For Constructed Bo3, ensure no extra basics were invented beyond the registered pool.
    if !work.is_limited && !validated.basics.is_empty() {
        return Err(invalid());
    }

    Ok(ValidatedSideboardPlan {
        keep_deck: false,
        mainboard: validated.mainboard,
        sideboard: validated.sideboard,
        basics: validated.basics,
    })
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
    fn draft_pick_requires_valid_pick_and_distinct_burn() {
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
            decide_draft_pick(&good_provider, &work).unwrap(),
            ValidatedDraftPick {
                pick_item_ids: vec![bear_id],
                burn_item_id: None,
            }
        );

        let bad_provider = StaticScriptedProvider::new(
            vec![
                json!({ "pickItemIds": [Uuid::from_u128(0xDEAD)], "burnItemId": null }).to_string(),
            ],
            "{}".to_owned(),
        );
        assert!(decide_draft_pick(&bad_provider, &work).is_err());
        assert!(matches!(
            decide_draft_pick(&Offline, &work),
            Err(AiProviderError::Timeout)
        ));

        // Pick-and-burn mode: picks 1 card and burns 1 distinct threat card
        let mut burn_work = work;
        burn_work.pick_mode = "pick_and_burn".to_owned();
        burn_work.burn_required = true;
        let burn_provider = StaticScriptedProvider::new(
            vec![json!({ "pickItemIds": [bear_id], "burnItemId": bolt_id }).to_string()],
            "{}".to_owned(),
        );
        assert_eq!(
            decide_draft_pick(&burn_provider, &burn_work).unwrap(),
            ValidatedDraftPick {
                pick_item_ids: vec![bear_id],
                burn_item_id: Some(bolt_id),
            }
        );

        let same_burn_provider = StaticScriptedProvider::new(
            vec![json!({ "pickItemIds": [bear_id], "burnItemId": bear_id }).to_string()],
            "{}".to_owned(),
        );
        assert!(decide_draft_pick(&same_burn_provider, &burn_work).is_err());
        assert!(decide_draft_pick(&good_provider, &burn_work).is_err());
    }

    #[test]
    fn draft_pick_tolerates_valid_model_variants_and_retries_once_on_malformed() {
        let bolt_id = Uuid::from_u128(0xAAAA);
        let bear_id = Uuid::from_u128(0xBBBB);
        let bolt_def = Uuid::from_u128(0x1111);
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
                    card_definition_id: Some(Uuid::from_u128(0x1010)),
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
                    card_definition_id: Some(bolt_def),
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

        // Prompt explicitly mentions pickItemIds even when burn is not required.
        let req = build_draft_pick_request(&work);
        assert!(req.prompt.contains("pickItemIds"));
        assert!(req.prompt.contains("burnItemId"));

        // Omitted burnItemId, empty string burnItemId, singular pickItemId, snake_case,
        // markdown-fenced JSON, cardDefinitionId, and exact card name all resolve cleanly.
        for reply in [
            json!({ "pickItemIds": [bolt_id] }).to_string(),
            json!({ "pickItemIds": [bolt_id], "burnItemId": "" }).to_string(),
            json!({ "pickItemIds": [bolt_id], "burnItemId": "null" }).to_string(),
            json!({ "pickItemId": bolt_id, "burnItemId": null }).to_string(),
            json!({ "pick_item_ids": [bolt_id], "burn_item_id": null }).to_string(),
            format!(
                "```json\n{}\n```",
                json!({ "pickItemIds": [bolt_id], "burnItemId": null })
            ),
            json!({ "pickItemIds": [bolt_def], "burnItemId": null }).to_string(),
            json!({ "pickItemIds": ["Lightning Bolt"], "burnItemId": null }).to_string(),
            json!({ "picks": [{ "id": bolt_id }] }).to_string(),
        ] {
            let provider = StaticScriptedProvider::new(vec![reply], "{}".to_owned());
            assert_eq!(
                decide_draft_pick(&provider, &work).expect("valid variant"),
                ValidatedDraftPick {
                    pick_item_ids: vec![bolt_id],
                    burn_item_id: None,
                }
            );
        }

        // First malformed reply triggers one corrective retry and succeeds on attempt 2.
        let retry_provider = StaticScriptedProvider::new(
            vec![
                "not json at all".to_owned(),
                json!({ "pickItemIds": [bear_id], "burnItemId": null }).to_string(),
            ],
            "{}".to_owned(),
        );
        assert_eq!(
            decide_draft_pick(&retry_provider, &work).expect("retry recovers"),
            ValidatedDraftPick {
                pick_item_ids: vec![bear_id],
                burn_item_id: None,
            }
        );
    }

    struct Offline;
    impl AiDecisionProvider for Offline {
        fn decide(
            &self,
            _: &AiModelRequest,
        ) -> Result<crate::ai_runtime::AiModelResponse, AiProviderError> {
            Err(AiProviderError::Timeout)
        }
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

        let row = |c: &AiPoolCard| json!({"cardDefinitionId":c.card_definition_id, "quantity":1});
        let reply = json!({
            "mainboard": pool[..23].iter().map(row).collect::<Vec<_>>(),
            "sideboard": pool[23..].iter().map(row).collect::<Vec<_>>(),
            "basics": {"Plains":0,"Island":0,"Swamp":0,"Mountain":9,"Forest":8}
        });
        let work = AiDeckbuildWorkItem {
            event_id: Uuid::from_u128(1),
            participant_id: Uuid::from_u128(2),
            seat_index: 0,
            ai_tier: AiTier::Advanced,
            card_source: "sealed".into(),
            format_key: "sealed".into(),
            min_deck_size: 40,
            pool,
        };
        let provider = StaticScriptedProvider::new(vec![reply.to_string()], "{}".into());
        let deck = decide_limited_deckbuild(&provider, &work).unwrap();
        assert!(decide_limited_deckbuild(&provider, &work).is_err());
        assert!(matches!(
            decide_limited_deckbuild(&Offline, &work),
            Err(AiProviderError::Timeout)
        ));
        let mut invalid = reply;
        invalid["sideboard"] = json!([]);
        assert!(parse_and_validate_limited_deck(&invalid, &work.pool, 40).is_none());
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

        let plan = decide_sideboarding(&provider, &work_limited).unwrap();
        assert!(decide_sideboarding(&provider, &work_limited).is_err());
        assert!(matches!(
            decide_sideboarding(&Offline, &work_limited),
            Err(AiProviderError::Timeout)
        ));
        let keep =
            StaticScriptedProvider::new(vec![json!({"keepDeck":true}).to_string()], "{}".into());
        assert!(decide_sideboarding(&keep, &work_limited).unwrap().keep_deck);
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
        assert!(decide_sideboarding(&constructed_provider, &work_constructed).is_err());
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
