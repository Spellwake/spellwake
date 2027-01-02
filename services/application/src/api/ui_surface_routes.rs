//! UI-surface completion routes covering rich card metadata, deck management,
//! cosmetic pricing & pets, profile badge & cross-device Patreon status, League
//! leaderboard & player summaries, searchable market & predictions, bilateral
//! live trade rooms, room game handoff & options, live limited draft, and DM cards.
use super::*;
use crate::commands::CommandAck;

pub(super) fn relay_rpc(
    result: Result<ApiResponse<Value>, ActorError>,
    not_found_keys: &[&str],
    success_status: StatusCode,
) -> Response {
    match result {
        Ok(ApiResponse::Success { data }) => {
            (success_status, Json(ApiResponse::Success { data })).into_response()
        }
        Ok(ApiResponse::Fail { data }) => {
            if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") {
                return fail(StatusCode::UNAUTHORIZED, "session", "unauthorized");
            }
            if data.len() == 1
                && not_found_keys
                    .iter()
                    .any(|key| data.get(*key).is_some_and(|v| v == "unavailable"))
            {
                return (
                    StatusCode::NOT_FOUND,
                    Json(ApiResponse::<Value>::Fail { data }),
                )
                    .into_response();
            }
            if data.len() == 1
                && data
                    .values()
                    .next()
                    .is_some_and(|v| matches!(v.as_str(), "invalid" | "unsupported"))
            {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<Value>::Fail { data }),
                )
                    .into_response();
            }
            (
                StatusCode::CONFLICT,
                Json(ApiResponse::<Value>::Fail { data }),
            )
                .into_response()
        }
        Ok(ApiResponse::Error { .. }) => unavailable(),
        Err(error) => actor_error(error),
    }
}

#[allow(
    clippy::result_large_err,
    reason = "Return the existing Axum rejection directly so route handlers preserve its response."
)]
pub(super) async fn parse_json_body<T: serde::de::DeserializeOwned>(
    request: Request,
    max_bytes: usize,
) -> Result<(String, T), Response> {
    if request.uri().query().is_some() {
        return Err(fail(StatusCode::BAD_REQUEST, "query", "unsupported"));
    }
    let token = bearer(request.headers()).map_err(actor_error)?;
    if !is_json_content_type(request.headers()) {
        return Err(fail(StatusCode::BAD_REQUEST, "body", "json_required"));
    }
    let bytes = to_bytes(request.into_body(), max_bytes)
        .await
        .map_err(|_| fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"))?;
    let parsed: T =
        parse_object(&bytes).map_err(|_| fail(StatusCode::BAD_REQUEST, "body", "invalid"))?;
    Ok((token, parsed))
}

// ---------------------------------------------------------------------------
// 1. Rich card metadata & searchable card catalogue
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CardMetadataRequest {
    #[serde(default)]
    printing_ids: Vec<Uuid>,
    #[serde(default)]
    definition_ids: Vec<Uuid>,
}

pub(super) async fn card_metadata(State(state): State<ApiState>, request: Request) -> Response {
    let (token, mut input) = match parse_json_body::<CardMetadataRequest>(request, 16384).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.printing_ids.len() > 100
        || input.definition_ids.len() > 100
        || (input.printing_ids.is_empty() && input.definition_ids.is_empty())
        || input.printing_ids.iter().any(Uuid::is_nil)
        || input.definition_ids.iter().any(Uuid::is_nil)
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let read_cache = state.read_cache.clone();
    let mut fill = None;
    if read_cache.is_enabled() {
        let actor = match state.live_caller(&token).await {
            Ok(actor) => actor,
            Err(e) => return session_error(e),
        };
        if actor.state() == ActorState::Active
            && actor.account().is_some()
            && let Some(formats) = actor.public_formats.clone()
        {
            for ids in [&mut input.printing_ids, &mut input.definition_ids] {
                ids.sort_unstable();
                ids.dedup();
            }
            let key = json!(["metadata", input.printing_ids, input.definition_ids]).to_string();
            let Ok(guard) = read_cache.acquire_fill(Uuid::nil(), &key).await else {
                return unavailable();
            };
            if let Err(e) = actor.ensure_unexpired() {
                return actor_error(e);
            }
            let printings = read_cache.get_metadata_printings(&input.printing_ids, &formats);
            let definitions = read_cache.get_metadata_definitions(&input.definition_ids, &formats);
            if printings.1.is_empty() && definitions.1.is_empty() {
                // A full hit does not queue behind unrelated database reads.
                let response = metadata_response(printings.0, definitions.0);
                return match actor.ensure_unexpired() {
                    Ok(()) => response,
                    Err(error) => actor_error(error),
                };
            }
            fill = Some((guard, actor, formats, printings, definitions));
        }
    }
    let Ok(permit) = read_cache.acquire_lobby_read_permit().await else {
        return unavailable();
    };
    state
        .blocking_lobby(permit, move |config| {
            if let Some((
                _fill,
                actor,
                formats,
                (mut printing_hits, missing_printings),
                (mut definition_hits, missing_definitions),
            )) = fill
            {
                if let Err(error) = actor.ensure_unexpired() {
                    return actor_error(error);
                }
                let result = config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_card_metadata",
                        &json!({
                            "p_printing_ids": missing_printings,
                            "p_definition_ids": missing_definitions,
                        }),
                    )
                });
                let data = match result {
                    Ok(ApiResponse::Success { data }) => data,
                    other => return relay_rpc(other, &[], StatusCode::OK),
                };
                let mut new_printings = Vec::new();
                if let Some(arr) = data.get("printings").and_then(Value::as_array) {
                    for entry in arr {
                        if let Some(id) = entry
                            .get("printingId")
                            .and_then(Value::as_str)
                            .and_then(|raw| Uuid::parse_str(raw).ok())
                        {
                            new_printings.push((id, entry.clone()));
                        }
                    }
                }
                let mut new_definitions = Vec::new();
                if let Some(arr) = data.get("definitions").and_then(Value::as_array) {
                    for entry in arr {
                        if let Some(id) = entry
                            .get("definitionId")
                            .and_then(Value::as_str)
                            .and_then(|raw| Uuid::parse_str(raw).ok())
                        {
                            new_definitions.push((id, entry.clone()));
                        }
                    }
                }
                // A custom or unreviewed item must neither enter the cache nor
                // disable caching for the rest of a mixed deck.
                if data.get("publicFormats") == Some(&json!(&*formats)) {
                    read_cache.put_metadata_printings(&public_metadata(&new_printings, &formats));
                    read_cache
                        .put_metadata_definitions(&public_metadata(&new_definitions, &formats));
                }
                printing_hits.extend(new_printings);
                definition_hits.extend(new_definitions);
                let response = metadata_response(printing_hits, definition_hits);
                return match actor.ensure_unexpired() {
                    Ok(()) => response,
                    Err(error) => actor_error(error),
                };
            }
            relay_catalogue_rpc(config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "read_card_metadata",
                    &json!({
                        "p_printing_ids": input.printing_ids,
                        "p_definition_ids": input.definition_ids,
                    }),
                )
            }))
        })
        .await
}

// Caller-scoped reads bypass cache admission. Keep the database's internal
// visibility witness out of the public response on those paths too.
fn relay_catalogue_rpc(mut result: Result<ApiResponse<Value>, ActorError>) -> Response {
    if let Ok(ApiResponse::Success {
        data: Value::Object(fields),
    }) = &mut result
    {
        fields.remove("publicFormats");
    }
    relay_rpc(result, &[], StatusCode::OK)
}

fn metadata_response(
    mut printings: Vec<(Uuid, Value)>,
    mut definitions: Vec<(Uuid, Value)>,
) -> Response {
    printings.sort_by_key(|(id, _)| *id);
    definitions.sort_by_key(|(id, _)| *id);
    success(json!({
        "printings": printings.into_iter().map(|(_, row)| row).collect::<Vec<_>>(),
        "definitions": definitions.into_iter().map(|(_, row)| row).collect::<Vec<_>>(),
    }))
}

// Check every key again at fill time. A grant could have changed between
// the live session snapshot and the caller-scoped metadata query.
fn public_metadata(
    rows: &[(Uuid, Value)],
    formats: &Arc<[String]>,
) -> Vec<(Uuid, shared_read_cache::MetadataEntry)> {
    rows.iter()
        .filter(|(_, row)| public_rich_card(row, formats))
        .map(|(id, row)| (*id, (formats.clone(), row.clone())))
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RichCardSearchQuery {
    #[serde(default)]
    query: String,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    format_id: Option<Uuid>,
    rarity: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    set_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
    #[serde(default)]
    unique_cards: bool,
}

pub(super) async fn search_cards_rich(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<RichCardSearchQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if query.query.chars().count() > 256
        || query
            .rarity
            .as_ref()
            .is_some_and(|r| r.len() > 64 || r.contains('\0'))
        || query.query.contains('\0')
        || !(1..=100).contains(&limit)
        || [query.format_id, query.set_id, query.after]
            .into_iter()
            .flatten()
            .any(|id| id.is_nil())
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    // Rarity is an exact SQL equality, unlike the case-insensitive name.
    let key = json!([
        "rich",
        catalogue_routes::normalized(&query.query),
        query.format_id,
        query.rarity,
        query.set_id,
        query.after,
        limit,
        query.unique_cards
    ])
    .to_string();
    let args = json!({
        "p_query": query.query, "p_format": query.format_id, "p_rarity": query.rarity,
        "p_set_id": query.set_id, "p_after": query.after, "p_limit": limit,
        "p_unique_cards": query.unique_cards,
    });
    // Format grants may be revoked independently of a catalogue release.
    // Run one caller-scoped query, without waiting on a public fill lock.
    if query.format_id.is_some() {
        let Ok(permit) = state.read_cache.acquire_lobby_read_permit().await else {
            return unavailable();
        };
        return state
            .blocking_lobby(permit, move |config| {
                relay_catalogue_rpc(config.actor().and_then(|client| {
                    client.authenticated_rpc(&token, "search_cards_rich", &args)
                }))
            })
            .await;
    }
    state
        .catalogue_read(
            token,
            key,
            shared_read_cache::CATALOGUE_TTL,
            move |client, token| client.authenticated_rpc(token, "search_cards_rich", &args),
            shared_read_cache::CataloguePolicy::ByFormat(public_rich_page),
            |result| relay_rpc(result, &[], StatusCode::OK),
        )
        .await
}

// Unlike the typed catalogue pages, this RPC returns arbitrary JSON. Only
// share reviewed public fields from card_printing_rich_json. Unknown fields
// still reach the original caller, but never enter the shared cache.
fn public_rich_page(page: &mut Value, formats: Option<&[String]>) -> bool {
    let Some(fields) = page.as_object_mut() else {
        return false;
    };
    let observed = fields.remove("publicFormats");
    let Some(formats) = formats else {
        return false;
    };
    if observed != Some(json!(formats)) {
        return false;
    }
    fields.len() == 2
        && fields
            .get("nextCursor")
            .is_some_and(|cursor| cursor.is_null() || cursor.is_string())
        && page["items"]
            .as_array()
            .is_some_and(|items| items.iter().all(|card| public_rich_card(card, formats)))
}

fn public_rich_card(item: &Value, formats: &[String]) -> bool {
    let Some(fields) = item.as_object() else {
        return false;
    };
    if !["oracleRef", "externalPrintingRef"].iter().all(|key| {
        fields.get(*key).and_then(Value::as_str).is_some_and(|s| {
            crate::catalogue::reference(s, 128) && !s.to_ascii_lowercase().starts_with("custom:")
        })
    }) {
        return false;
    }
    fields.iter().all(|(key, value)| match key.as_str() {
        "oracleRef" | "externalPrintingRef" => true,
        "printingId" | "definitionId" | "name" | "flavorName" | "rarity" | "finish" | "layout"
        | "isUniversesBeyond" | "isGameChanger" | "imageUrl" | "setId" | "setName" | "setCode"
        | "rulesTextRef" => !value.is_array() && !value.is_object(),
        "faces" => value
            .as_array()
            .is_some_and(|faces| faces.iter().all(public_face)),
        "legalities" => value.as_object().is_some_and(|map| {
            map.iter()
                .all(|(key, status)| formats.contains(key) && status.is_string())
        }),
        _ => false,
    })
}

fn public_face(face: &Value) -> bool {
    let Some(fields) = face.as_object() else {
        return false;
    };
    fields.iter().all(|(name, value)| {
        matches!(name.as_str(), "faceIndex" | "name" | "characteristicsRef")
            && !value.is_array()
            && !value.is_object()
    })
}

// ---------------------------------------------------------------------------
// 2. Deck delete & duplicate
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeleteDeckQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    request_id: Option<Uuid>,
}

pub(super) async fn delete_deck(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let deck = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "deck", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<DeleteDeckQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let request_id = query.request_id.unwrap_or_else(Uuid::new_v4);
    if deck.is_nil() || request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "deck", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let backend = match config.backend("spellwake-deck-delete") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<CommandAck>, _> = backend.rpc(
                "delete_deck_command",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_request": request_id,
                    "p_deck": deck,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => success(data),
                Ok(ApiResponse::Fail { data }) => {
                    if data.get("session").is_some_and(|v| v == "unauthorized") {
                        fail(StatusCode::UNAUTHORIZED, "session", "unauthorized")
                    } else if data.get("deck").is_some_and(|v| v == "deck unavailable") {
                        fail(StatusCode::NOT_FOUND, "deck", "unavailable")
                    } else {
                        (
                            StatusCode::CONFLICT,
                            Json(ApiResponse::<Value>::Fail { data }),
                        )
                            .into_response()
                    }
                }
                _ => unavailable(),
            }
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DuplicateDeckRequest {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    request_id: Option<Uuid>,
    name: Option<String>,
}

pub(super) async fn duplicate_deck(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let deck = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "deck", "invalid"),
    };
    let (token, input) = match parse_json_body::<DuplicateDeckRequest>(request, 4096).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let request_id = input.request_id.unwrap_or_else(Uuid::new_v4);
    if deck.is_nil()
        || request_id.is_nil()
        || input
            .name
            .as_ref()
            .is_some_and(|n| n.trim().is_empty() || n.chars().count() > 64 || n.contains('\0'))
    {
        return fail(StatusCode::BAD_REQUEST, "deck", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let backend = match config.backend("spellwake-deck-duplicate") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<Value>, _> = backend.rpc(
                "duplicate_deck_command",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_request": request_id,
                    "p_source_deck": deck,
                    "p_name": input.name,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => {
                    (StatusCode::CREATED, Json(ApiResponse::Success { data })).into_response()
                }
                Ok(ApiResponse::Fail { data }) => {
                    if data.get("session").is_some_and(|v| v == "unauthorized") {
                        fail(StatusCode::UNAUTHORIZED, "session", "unauthorized")
                    } else if data.get("deck").is_some_and(|v| v == "deck unavailable") {
                        fail(StatusCode::NOT_FOUND, "deck", "unavailable")
                    } else {
                        (
                            StatusCode::CONFLICT,
                            Json(ApiResponse::<Value>::Fail { data }),
                        )
                            .into_response()
                    }
                }
                _ => unavailable(),
            }
        })
        .await
}

// ---------------------------------------------------------------------------
// 3. Rich cosmetics catalogue (prices, preview art, pet slot)
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CosmeticsRichQuery {
    kind: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}

pub(super) async fn cosmetics_rich(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<CosmeticsRichQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit)
        || query.after.is_some_and(|id| id.is_nil())
        || query.kind.as_deref().is_some_and(|k| {
            !matches!(
                k,
                "back"
                    | "sleeve"
                    | "dice"
                    | "playmat"
                    | "pet"
                    | "card_effect"
                    | "sleeve_effect"
                    | "playmat_effect"
            )
        })
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .blocking(move |config| {
            let mut result: Result<ApiResponse<Value>, ActorError> = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "read_cosmetic_catalogue_rich",
                    &json!({
                        "p_kind": query.kind,
                        "p_after": query.after,
                        "p_limit": limit,
                    }),
                )
            });
            if let Ok(ApiResponse::Success { data }) = &mut result
                && let Some(items) = data.get_mut("items").and_then(Value::as_array_mut)
            {
                for item in items {
                    let missing = match item.pointer("/offer/kind").and_then(Value::as_str) {
                        Some("kofi") => config.kofi.is_none(),
                        Some("stripe") => config.stripe.is_none(),
                        _ => false,
                    };
                    if missing {
                        item["offer"] = Value::Null;
                        item["priceCents"] = Value::Null;
                    }
                }
            }
            relay_rpc(result, &[], StatusCode::OK)
        })
        .await
}

// ---------------------------------------------------------------------------
// 4. Profile badge, cross-device Patreon status & Stripe billing portal
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetBadgeRequest {
    badge: Option<String>,
}

pub(super) async fn set_profile_badge(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input) = match parse_json_body::<SetBadgeRequest>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input
        .badge
        .as_ref()
        .is_some_and(|b| b.chars().count() > 64 || b.contains('\0'))
    {
        return fail(StatusCode::BAD_REQUEST, "badge", "invalid");
    }
    state
        .blocking(move |config| {
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "set_my_profile_badge",
                    &json!({ "p_badge": input.badge }),
                )
            });
            if let Ok(ApiResponse::Success { data }) = &result
                && let Some(id) = data["accountId"].as_str().and_then(|id| id.parse().ok())
            {
                EventChange::Player(id).publish();
            }
            relay_rpc(result, &[], StatusCode::OK)
        })
        .await
}

pub(super) async fn patreon_account_status(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(&token, "read_my_patreon_status", &json!({}))
                }),
                &[],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BillingPortalRequest {
    return_url: String,
}

pub(super) async fn billing_portal(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input) = match parse_json_body::<BillingPortalRequest>(request, 2048).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let parsed_url = match reqwest::Url::parse(&input.return_url) {
        Ok(u)
            if matches!(u.scheme(), "https" | "http")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none() =>
        {
            u
        }
        _ => return fail(StatusCode::BAD_REQUEST, "returnUrl", "invalid"),
    };
    let origin = parsed_url.origin().ascii_serialization();
    let origin_allowed = state
        .config
        .origins
        .iter()
        .any(|allowed| allowed.to_str().ok() == Some(origin.as_str()));
    if !origin_allowed {
        return fail(StatusCode::BAD_REQUEST, "returnUrl", "invalid");
    }
    let return_url = parsed_url.to_string();
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let Some(stripe_cfg) = config.stripe.clone() else {
                return fail(StatusCode::CONFLICT, "billing", "unavailable");
            };
            let customer_resp = match config
                .actor()
                .and_then(|c| c.authenticated_rpc(&token, "read_my_stripe_customer", &json!({})))
            {
                Ok(ApiResponse::Success { data }) => data,
                Ok(ApiResponse::Fail { data }) => {
                    return (
                        StatusCode::CONFLICT,
                        Json(ApiResponse::<Value>::Fail { data }),
                    )
                        .into_response();
                }
                Ok(ApiResponse::Error { .. }) => return unavailable(),
                Err(error) => return actor_error(error),
            };
            let Some(customer_id) = customer_resp
                .get("stripeCustomerId")
                .and_then(Value::as_str)
                .filter(|id| id.starts_with("cus_"))
            else {
                return fail(StatusCode::CONFLICT, "billing", "no_customer");
            };
            match crate::stripe::client::create_billing_portal_session(
                stripe_cfg,
                customer_id,
                &return_url,
            ) {
                Ok(url) => success(json!({ "url": url })),
                Err(_) => unavailable(),
            }
        })
        .await
}

// ---------------------------------------------------------------------------
// 5. League leaderboard & public player summary (profile + ranks + W-L-D)
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LeaderboardQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    format_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    season_id: Option<Uuid>,
    offset: Option<usize>,
    limit: Option<usize>,
}

pub(super) async fn league_leaderboard(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<LeaderboardQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    let offset = query.offset.unwrap_or(0);
    if !(1..=100).contains(&limit)
        || offset > 10_000
        || [query.format_id, query.season_id]
            .into_iter()
            .flatten()
            .any(|id| id.is_nil())
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_league_leaderboard",
                        &json!({
                            "p_format": query.format_id,
                            "p_season": query.season_id,
                            "p_offset": offset,
                            "p_limit": limit,
                        }),
                    )
                }),
                &[],
                StatusCode::OK,
            )
        })
        .await
}

pub(super) async fn player_public_summary(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let player = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "player", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let read = shared_read_cache::LobbyRead::PlayerSummary(player);
    relay_rpc(
        state.lobby_rpc(token, read).await,
        &["player"],
        StatusCode::OK,
    )
}

// ---------------------------------------------------------------------------
// 7. Bilateral live editable trade rooms
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TradeSessionsListQuery {
    state: Option<String>,
    limit: Option<usize>,
}

pub(super) async fn trade_sessions_list(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<TradeSessionsListQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(20);
    if !(1..=50).contains(&limit)
        || query
            .state
            .as_deref()
            .is_some_and(|s| !matches!(s, "active" | "completed" | "canceled"))
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "list_my_trade_sessions",
                        &json!({ "p_state": query.state, "p_limit": limit }),
                    )
                }),
                &[],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateTradeSessionRequest {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    counterparty_id: Uuid,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    request_id: Option<Uuid>,
}

pub(super) async fn trade_session_create(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    let (token, input) = match parse_json_body::<CreateTradeSessionRequest>(request, 2048).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let request_id = input.request_id.unwrap_or_else(Uuid::new_v4);
    if input.counterparty_id.is_nil() || request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "counterparty", "invalid");
    }
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "create_trade_session",
                        &json!({
                            "p_counterparty": input.counterparty_id,
                            "p_request": request_id,
                        }),
                    )
                }),
                &["counterparty"],
                StatusCode::CREATED,
            )
        })
        .await
}

pub(super) async fn trade_session_detail(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let session = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "session", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_my_trade_session",
                        &json!({ "p_session": session }),
                    )
                }),
                &["session"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TradeSessionItemInput {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    asset_id: Uuid,
    quantity: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateTradeOfferRequest {
    expected_revision: i64,
    coins: u64,
    #[serde(default)]
    items: Vec<TradeSessionItemInput>,
}

pub(super) async fn trade_session_offer(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let session = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "session", "invalid"),
    };
    let (token, input) = match parse_json_body::<UpdateTradeOfferRequest>(request, 32768).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.expected_revision < 1
        || input.items.len() > 100
        || input
            .items
            .iter()
            .any(|i| i.asset_id.is_nil() || i.quantity == 0)
    {
        return fail(StatusCode::BAD_REQUEST, "offer", "invalid");
    }
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "update_trade_session_offer",
                        &json!({
                            "p_session": session,
                            "p_expected_revision": input.expected_revision,
                            "p_coins": input.coins,
                            "p_items": input.items,
                        }),
                    )
                }),
                &["session"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TradeReadyRequest {
    expected_revision: i64,
    ready: bool,
}

pub(super) async fn trade_session_ready(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let session = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "session", "invalid"),
    };
    let (token, input) = match parse_json_body::<TradeReadyRequest>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.expected_revision < 1 {
        return fail(StatusCode::BAD_REQUEST, "revision", "invalid");
    }
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "set_trade_session_ready",
                        &json!({
                            "p_session": session,
                            "p_expected_revision": input.expected_revision,
                            "p_ready": input.ready,
                        }),
                    )
                }),
                &["session"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TradeConfirmRequest {
    expected_revision: i64,
}

pub(super) async fn trade_session_confirm(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let session = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "session", "invalid"),
    };
    let (token, input) = match parse_json_body::<TradeConfirmRequest>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.expected_revision < 1 {
        return fail(StatusCode::BAD_REQUEST, "revision", "invalid");
    }
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "confirm_trade_session",
                        &json!({
                            "p_session": session,
                            "p_expected_revision": input.expected_revision,
                        }),
                    )
                }),
                &["session"],
                StatusCode::OK,
            )
        })
        .await
}

pub(super) async fn trade_session_cancel(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let session = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "session", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "cancel_trade_session",
                        &json!({ "p_session": session }),
                    )
                }),
                &["session"],
                StatusCode::OK,
            )
        })
        .await
}

// ---------------------------------------------------------------------------
// 8. Predictions one-bet execution
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OneBetRequest {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
    side: String,
    limit_cost_coins: u64,
    quantity: u64,
}

pub(super) async fn prediction_bet(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let market_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "market", "invalid"),
    };
    let (token, input) = match parse_json_body::<OneBetRequest>(request, 4096).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if market_id.is_nil()
        || input.request_id.is_nil()
        || !matches!(input.side.as_str(), "yes" | "no")
        || !(1..=99).contains(&input.limit_cost_coins)
        || input.quantity == 0
    {
        return fail(StatusCode::BAD_REQUEST, "bet", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|c| c.resolve(&token)) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let backend = match config.backend("spellwake-prediction-bet") {
                Ok(b) => b,
                Err(_) => return unavailable(),
            };
            let result: Result<ApiResponse<Value>, _> = backend.rpc(
                "execute_prediction_command",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_input": {
                        "kind": "place_order",
                        "command": {
                            "marketId": market_id,
                            "side": input.side,
                            "limitCost": input.limit_cost_coins.to_string(),
                            "quantity": input.quantity.to_string(),
                            "requestId": input.request_id,
                        }
                    },
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => {
                    (StatusCode::ACCEPTED, Json(ApiResponse::Success { data })).into_response()
                }
                Ok(ApiResponse::Fail { data }) => {
                    if data.get("session").is_some_and(|v| v == "unauthorized") {
                        fail(StatusCode::UNAUTHORIZED, "session", "unauthorized")
                    } else {
                        (
                            StatusCode::CONFLICT,
                            Json(ApiResponse::<Value>::Fail { data }),
                        )
                            .into_response()
                    }
                }
                _ => unavailable(),
            }
        })
        .await
}

// ---------------------------------------------------------------------------
// 9. Lobby / Room game handoff, enriched detail, options & named invites
// ---------------------------------------------------------------------------
pub(super) async fn room_game(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let room = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "room", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(&token, "read_room_game", &json!({ "p_room": room }))
                }),
                &["room"],
                StatusCode::OK,
            )
        })
        .await
}

pub(super) async fn room_enriched(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let room = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "room", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(&token, "read_room_enriched", &json!({ "p_room": room }))
                }),
                &["room"],
                StatusCode::OK,
            )
        })
        .await
}
