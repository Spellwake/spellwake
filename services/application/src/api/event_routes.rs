//! Authenticated HTTP routes for Spellwake's Unified Event & Lobby System:
//! create/list/detail/join/leave/cancel/bots/start/drop + `/v1/me/active-session`.

use super::shared_read_cache::SharedReadCache;
use super::*;

const MAX_EVENT_BODY_BYTES: usize = 64 * 1024;
const EVENT_DETAIL_IDLE_LOBBY_TTL: Duration = Duration::from_secs(8);
const EVENT_DETAIL_ACTIVE_TTL: Duration = Duration::from_secs(5);
const EVENT_DETAIL_TERMINAL_TTL: Duration = Duration::from_secs(60);

fn event_detail_ttl(payload: &Value) -> Duration {
    let event = &payload["event"];
    match event["state"].as_str() {
        Some("completed" | "canceled") => EVENT_DETAIL_TERMINAL_TTL,
        // Only extend idle player lobbies. Scheduled deadlines, ready votes,
        // spectator hosts and match launches have faster client polling.
        Some("lobby")
            if event["origin"] == "player"
                && event["countdown_ends_at"].is_null()
                && event["host_is_spectator"] != true
                && event["allReady"] != true
                && payload["participants"]
                    .as_array()
                    .is_some_and(|seats| seats.iter().all(|seat| seat["is_ready"] != true)) =>
        {
            EVENT_DETAIL_IDLE_LOBBY_TTL
        }
        _ => EVENT_DETAIL_ACTIVE_TTL,
    }
}

// The event and participant embeds use separate caller-scoped snapshots.
// Never publish a personal response if membership changes during the fill.
fn public_lobby_payload(payload: &Value, id: Uuid) -> bool {
    let event = &payload["event"];
    event["id"] == json!(id)
        && event["visibility"] == "open"
        && event["state"] == "lobby"
        && event["card_source"] == "constructed"
        && event["allow_custom_cards"] == false
        && event["cube_revision_id"].is_null()
        && event["card_pool_revision_id"].is_null()
        && ["limitedDeck", "phantom", "ownPodSeats", "allReady"]
            .iter()
            .all(|k| event[k].is_null())
        && ["messages", "myDeck", "lentDecks", "pairings", "podSeats"]
            .iter()
            .all(|k| payload[k].as_array().is_some_and(Vec::is_empty))
        && payload["participants"].as_array().is_some_and(|rows| {
            rows.iter()
                .all(|row| row["is_self"] != true && row["deck_revision_id"].is_null())
        })
}

fn event_detail_cache_key(event_id: Uuid) -> String {
    format!("event:{event_id}")
}

fn invalidate_event_detail_on_reply(
    cache: &SharedReadCache,
    event_id: Uuid,
    res: &Result<ApiResponse<Value>, ActorError>,
) {
    let should_invalidate = match res {
        Ok(ApiResponse::Success { .. }) => true,
        Ok(ApiResponse::Fail { data }) => {
            !(data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized"))
        }
        _ => false,
    };
    if should_invalidate {
        cache.invalidate_all_accounts_key(&event_detail_cache_key(event_id));
    }
}

// Older clients have no request ID. Only identified writes are safe to replay.
fn event_write(
    client: &ActorClient,
    token: &str,
    request: Option<Uuid>,
    name: &str,
    args: &Value,
) -> Result<ApiResponse<Value>, ActorError> {
    match request {
        Some(id) => client.authenticated_rpc(
            token,
            "execute_event_write",
            &json!({
                "p_request": id, "p_action": name, "p_args": args,
            }),
        ),
        None => client.authenticated_rpc(token, name, args),
    }
}

fn relay_event_rpc(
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
                && not_found_keys.iter().any(|key| {
                    data.get(*key)
                        .is_some_and(|v| v.contains("unavailable") || v.contains("not found"))
                })
            {
                return (
                    StatusCode::NOT_FOUND,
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
async fn parse_event_body<T: serde::de::DeserializeOwned>(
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ListEventsQuery {
    play_mode: Option<String>,
    state: Option<String>,
    limit: Option<usize>,
}

/// `GET /v1/events`: list visible unstarted lobbies by default, or filter by explicit `state` (RLS-scoped).
pub(super) async fn list(
    State(state): State<ApiState>,
    query: Result<Query<ListEventsQuery>, axum::extract::rejection::QueryRejection>,
    request: Request,
) -> Response {
    let Query(query) = match query {
        Ok(q) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    if let Some(ref mode) = query.play_mode
        && !matches!(mode.as_str(), "open" | "collection")
    {
        return fail(StatusCode::BAD_REQUEST, "playMode", "invalid");
    }
    if let Some(ref st) = query.state
        && !matches!(
            st.as_str(),
            "scheduled" | "lobby" | "drafting" | "deckbuilding" | "running" | "completed"
        )
    {
        return fail(StatusCode::BAD_REQUEST, "state", "invalid");
    }
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    // Even open tables contain viewer-specific flags and blind draft redactions.
    let read = shared_read_cache::LobbyRead::Directory {
        play_mode: query.play_mode,
        state: query.state,
        limit,
    };
    relay_event_rpc(
        state.lobby_rpc(token, read).await,
        &["event"],
        StatusCode::OK,
    )
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct PublicFormatQuery {
    #[serde(default)]
    version: Option<i32>,
    #[serde(default)]
    offset: Option<i32>,
}

/// `GET /v1/formats/custom/{code}`: public unauthenticated read of a shared
/// Open Play format by code. A code grants read-only access to the format's
/// rules, revision history, and optional paginated eligible card list.
pub(super) async fn public_format(
    State(state): State<ApiState>,
    Path(code): Path<String>,
    Query(query): Query<PublicFormatQuery>,
) -> Response {
    let trimmed = code.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return fail(StatusCode::BAD_REQUEST, "code", "invalid");
    }
    if let Some(version) = query.version
        && version <= 0
    {
        return fail(StatusCode::BAD_REQUEST, "version", "invalid");
    }
    if let Some(offset) = query.offset
        && offset < 0
    {
        return fail(StatusCode::BAD_REQUEST, "offset", "invalid");
    }
    let normalized = trimmed.to_ascii_uppercase();
    let version = query.version;
    let offset = query.offset;
    state
        .blocking(move |config| {
            let Ok(backend_cfg) = config.backend_config() else {
                return unavailable();
            };
            let Ok(client) = BackendClient::new(
                backend_cfg,
                "spellwake-public-format",
                Duration::from_secs(10),
            ) else {
                return unavailable();
            };
            let result: Result<Value, _> = client.rpc(
                "lookup_format",
                &json!({
                    "code": normalized,
                    "version_number": version,
                    "card_offset": offset,
                }),
            );
            match result {
                Ok(Value::Null) => fail(StatusCode::NOT_FOUND, "format", "not_found"),
                Ok(data) => {
                    let mut response =
                        (StatusCode::OK, Json(ApiResponse::Success { data })).into_response();
                    response.headers_mut().insert(
                        header::CACHE_CONTROL,
                        HeaderValue::from_static("public, max-age=30"),
                    );
                    response
                }
                Err(_) => unavailable(),
            }
        })
        .await
}

fn card_pool_action(params: &Value) -> &str {
    match params.get("action").and_then(Value::as_str) {
        Some(
            action @ ("list" | "remember" | "browse" | "archive" | "read" | "search" | "check"
            | "outside" | "preview" | "save"),
        ) => action,
        _ => "unknown",
    }
}

fn card_pool_failure(
    result: &Result<ApiResponse<Value>, ActorError>,
) -> Option<(&'static str, Option<u16>)> {
    match result {
        Err(ActorError::Configuration) => Some(("configuration", None)),
        Err(ActorError::UnavailableCause { source }) => {
            if let Some(http) = source.downcast_ref::<crate::actor::RpcHttpFailure>() {
                let stage = if http.query_canceled {
                    "query_canceled"
                } else {
                    "http"
                };
                Some((stage, Some(http.status)))
            } else if let Some(err) = source.downcast_ref::<reqwest::Error>() {
                Some((
                    if err.is_timeout() {
                        "timeout"
                    } else {
                        "transport"
                    },
                    None,
                ))
            } else {
                Some(("decode", None))
            }
        }
        Err(ActorError::Unavailable) => Some(("rpc", None)),
        Ok(ApiResponse::Error { .. }) => Some(("envelope", None)),
        Err(ActorError::Unauthorized) | Ok(_) => None,
    }
}

pub(super) async fn card_pools(State(state): State<ApiState>, request: Request) -> Response {
    let (token, params): (String, Value) = match parse_event_body(request, 32 * 1024).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    state
        .blocking(move |config| {
            let started = Instant::now();
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc(&token, "card_pools", &json!({ "p_params": params }))
            });
            if let Some((stage, status)) = card_pool_failure(&result) {
                tracing::warn!(
                    code = "unavailable",
                    action = card_pool_action(&params),
                    stage,
                    upstream_status = status,
                    latency_ms = started.elapsed().as_millis() as u64,
                    "card_pools RPC failed"
                );
                return unavailable_response();
            }
            relay_event_rpc(result, &[], StatusCode::OK)
        })
        .await
}

/// `POST /v1/events`: create a new unified player-hosted event lobby via `app.create_event_lobby`.
pub(super) async fn create(State(state): State<ApiState>, request: Request) -> Response {
    let (token, params): (String, Value) =
        match parse_event_body(request, MAX_EVENT_BODY_BYTES).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    if !params.is_object() {
        return fail(StatusCode::BAD_REQUEST, "body", "invalid");
    }
    let (request_id, params) = if let Some(raw) = params.get("requestId") {
        let Some(id) = raw.as_str().and_then(|value| Uuid::parse_str(value).ok()) else {
            return fail(StatusCode::BAD_REQUEST, "requestId", "invalid");
        };
        (
            Some(id),
            params.get("params").cloned().unwrap_or(Value::Null),
        )
    } else {
        (None, params)
    };
    let title = params
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    if title.is_empty() {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "title", "required");
    }
    let conspiracy_enabled = params
        .get("conspiracyEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let pack_mix = params
        .get("packMix")
        .filter(|v| v.is_array())
        .cloned()
        .unwrap_or_else(|| json!([]));
    let pack_mix_label = params
        .get("packMixLabel")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let has_variant_options = conspiracy_enabled
        || pack_mix_label.is_some()
        || pack_mix.as_array().is_some_and(|a| !a.is_empty());

    state
        .blocking(move |config| {
            match crate::username_moderation::moderate_table_title(
                &title,
                config.moderation.as_ref(),
                config
                    .moderation_alerts
                    .then(|| config.backend_config().ok())
                    .flatten(),
            ) {
                crate::username_moderation::UsernameModerationVerdict::Allowed => {}
                crate::username_moderation::UsernameModerationVerdict::Rejected(_) => {
                    return fail(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "title",
                        "Choose an appropriate table name.",
                    );
                }
                crate::username_moderation::UsernameModerationVerdict::Unavailable => {
                    return unavailable();
                }
            }
            let created = config.actor().and_then(|c| {
                if request_id.is_some() {
                    return event_write(
                        &c,
                        &token,
                        request_id,
                        "create_event_lobby",
                        &json!({ "p_params": params }),
                    );
                }
                let res = c.authenticated_rpc(
                    &token,
                    "create_event_lobby",
                    &json!({ "p_params": params }),
                )?;
                if has_variant_options
                    && let ApiResponse::Success { ref data } = res
                    && let Some(event_id) = data.get("eventId").and_then(Value::as_str)
                    && let Err(err) = c.authenticated_rpc(
                        &token,
                        "set_event_variant_options",
                        &json!({
                            "p_event_id": event_id,
                            "p_conspiracy_enabled": conspiracy_enabled,
                            "p_pack_mix": pack_mix,
                            "p_pack_mix_label": pack_mix_label,
                        }),
                    )
                {
                    tracing::warn!(
                        event_id = %event_id,
                        error = ?err,
                        "set_event_variant_options failed after event creation"
                    );
                }
                Ok(res)
            });
            if matches!(created, Ok(ApiResponse::Success { .. })) {
                EventChange::Directory.publish();
            }
            relay_event_rpc(created, &["event"], StatusCode::CREATED)
        })
        .await
}

/// `GET /v1/events/{event}`: read one event with its RLS-scoped participants and prize slots.
pub(super) async fn detail(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    const RPC: &str = "read_my_event_projection";
    let cache = state.read_cache.clone();
    let mut fill = None;
    if cache.is_enabled() {
        let checked = match state
            .lobby_check(&token, RPC, json!({"p_event_id":event_id,"p_fill":false}))
            .await
        {
            Ok(ApiResponse::Success { data }) => data,
            Ok(ApiResponse::Fail { data }) => {
                return relay_event_rpc(Ok(ApiResponse::Fail { data }), &["event"], StatusCode::OK);
            }
            Err(e) => return actor_error(e),
            _ => return unavailable(),
        };
        if checked.actor.state() == ActorState::Active
            && let Some(account) = checked.actor.account()
        {
            let viewer = account;
            let account = if checked.shared { Uuid::nil() } else { viewer };
            let key = format!("{}:{}", event_detail_cache_key(event_id), checked.version);
            let mut hit = cache.get_account_json(account, &key);
            if hit.is_none() {
                let Ok(guard) = cache.acquire_event_fill(account, &key).await else {
                    return unavailable();
                };
                hit = cache.get_account_json(account, &key);
                fill = Some((guard, account, viewer, checked.version, checked.shared));
            }
            if let Err(e) = checked.actor.ensure_unexpired() {
                return actor_error(e);
            }
            if let Some(data) = hit {
                return success(data);
            }
        }
    }
    let Ok(lobby_permit) = cache.acquire_event_detail_permit().await else {
        return unavailable();
    };
    state
        .blocking_lobby(lobby_permit, move |config| {
            let client = match config.actor() {
                Ok(c) => c.with_lobby_pins(config.commander_admission.as_deref(), config.admission.as_deref()),
                Err(e) => return actor_error(e),
            };
            // Wave 1 (3 concurrent reads == EVENT_DETAIL_PEAK): participant handles,
            // event + embedded prizes/messages, and all participants (dropped rows are
            // filtered in Rust for lobby state to avoid a sequential second round-trip).
            let event_url = format!(
                concat!(
                    "/rest/v1/event?id=eq.{event_id}&select=id,origin,host_account_id,host_is_spectator,play_mode,visibility,title,flight_label,card_source,tournament_structure,table_profile_revision_id,table_profile:table_profile_revision_id(key),format_id,commander_bracket,cube_revision_id,cube_revision:cube_revision_id(card_count,cube:cube_id(name,is_commander_cube,default_pack_count,default_pack_size,default_picks_per_pass,min_deck_size,starting_life)),limited_ownership,pack_funding_mode,required_sealed_product_id,required_product:required_sealed_product_id(set_code,title,product_line,physical_model_kind,pack_equivalent_units,set:set_id(name)),required_product_qty,pack_mix,pack_mix_label,conspiracy_enabled,target_seats,min_seats,total_rounds,current_round,allow_ai_bots,allow_custom_cards,share_host_decks,planechase_enabled,range_of_influence,is_two_headed_giant,is_ranked,entry_product_unit_coins,prize_fee_per_player_coins,host_extra_fee_coins,system_entry_coins,system_burn_coins,system_house_bonus_coins,system_house_bonus_max_players,spectator_delay_seconds,organizer_zero_delay,state,starts_at,lobby_expires_at,countdown_ends_at,trophy_title,created_at,started_at,completed_at",
                    ",prizes:event_prize_slot!event_id(id,event_id,target_rank,source_kind,asset_definition_id,sealed_product_id,quantity,awarded_participant_id,disposition,created_at,resolved_at,sealed_product:sealed_product_id(id,set_code,title,product_line,physical_model_kind,set:set_id(name)),asset_definition:asset_definition_id(id,kind,sealed_product:sealed_product_id(id,set_code,title,product_line,physical_model_kind,set:set_id(name)),printing:printing_id(id,finish,promo_types,frame_effects,border_color,full_art,square_corners,external_printing_ref,set:set_id(code,name),definition:definition_id(name))))",
                    ",messages:event_chat_message!event_id(id,sender_account_id,kind,body,created_at)",
                    "&prizes.order=target_rank.asc&messages.order=created_at.desc,id.desc&messages.limit=100",
                ),
                event_id = event_id,
            );
            let participants_url = format!(
                "/rest/v1/event_participant?event_id=eq.{event_id}&order=seat_index.asc&select=id,event_id,seat_index,pod_index,team_ref,is_emperor,account_id,controller_kind,sponsor_account_id,ai_tier,deck_revision_id,is_ready,owned_packs_used,match_points,matches_played,game_wins,game_losses,consecutive_no_shows,auto_pick_mode,dropped,active_commitment,final_rank,joined_at"
            );
            let (handle_res, events_res, participants_res) = std::thread::scope(|s| {
                let h = s.spawn(|| {
                    client.lobby_projection(&token, RPC, &json!({"p_event_id": event_id, "p_fill": true}))
                });
                let e = s.spawn(|| client.authenticated_table_get(&token, &event_url));
                let p = client.authenticated_table_get(&token, &participants_url);
                (
                    h.join().unwrap_or(Err(ActorError::Unavailable)),
                    e.join().unwrap_or(Err(ActorError::Unavailable)),
                    p,
                )
            });
            let observed = match handle_res {
                Ok(ApiResponse::Success { data }) => data,
                Ok(ApiResponse::Fail { data }) => {
                    return relay_event_rpc(Ok(ApiResponse::Fail { data }), &["event"], StatusCode::OK);
                }
                Err(e) => return actor_error(e),
                _ => return unavailable(),
            };
            let actor = observed.actor;
            let handle_data = &observed.projection["handles"];
            let lent_decks = &observed.projection["lent"];
            if !handle_data["participants"].is_object() || !lent_decks.is_array() {
                return unavailable();
            }
            let events = match events_res {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            let Some(mut event_row) = events.as_array().and_then(|arr| arr.first()).cloned() else {
                return fail(StatusCode::NOT_FOUND, "event", "unavailable");
            };
            if let Some(ev_obj) = event_row.as_object_mut() {
                if !config.event_bots {
                    ev_obj.insert("allow_ai_bots".to_owned(), Value::Bool(false));
                }
                if let Some(key) = ev_obj
                    .get("table_profile")
                    .and_then(|v| v.get("key"))
                    .cloned()
                {
                    ev_obj.insert("table_profile_key".to_owned(), key);
                }
                if let Some(req_prod) = ev_obj.get("required_product").cloned() {
                    if let Some(code) = req_prod.get("set_code").cloned() {
                        ev_obj.insert("set_code".to_owned(), code);
                    }
                    if let Some(name) = req_prod
                        .get("set")
                        .and_then(|s| s.get("name"))
                        .cloned()
                    {
                        ev_obj.insert("set_name".to_owned(), name);
                    }
                    if let Some(title) = req_prod.get("title").cloned() {
                        ev_obj.insert("required_product_title".to_owned(), title);
                    }
                    if let Some(line) = req_prod.get("product_line").cloned() {
                        ev_obj.insert("required_product_line".to_owned(), line);
                    }
                    if let Some(kind) = req_prod.get("physical_model_kind").cloned() {
                        ev_obj.insert("required_product_model_kind".to_owned(), kind);
                    }
                    if let Some(eq) = req_prod.get("pack_equivalent_units").cloned() {
                        ev_obj.insert("required_product_pack_equivalent".to_owned(), eq);
                    }
                }
                if let Some(cube_rev) = ev_obj.get("cube_revision").cloned() {
                    if let Some(cc) = cube_rev.get("card_count").cloned() {
                        ev_obj.insert("cube_card_count".to_owned(), cc);
                    }
                    if let Some(cube) = cube_rev.get("cube") {
                        if let Some(cname) = cube.get("name").cloned() {
                            ev_obj.insert("cube_name".to_owned(), cname);
                        }
                        if let Some(is_cmdr) = cube.get("is_commander_cube").cloned() {
                            ev_obj.insert("is_commander_cube".to_owned(), is_cmdr);
                        }
                        if let Some(pack_count) = cube.get("default_pack_count").cloned() {
                            ev_obj.insert("cube_pack_count".to_owned(), pack_count);
                        }
                        if let Some(pack_size) = cube.get("default_pack_size").cloned() {
                            ev_obj.insert("cube_pack_size".to_owned(), pack_size);
                        }
                        if let Some(picks) = cube.get("default_picks_per_pass").cloned() {
                            ev_obj.insert("cube_picks_per_pass".to_owned(), picks);
                        }
                        if let Some(min_deck) = cube.get("min_deck_size").cloned() {
                            ev_obj.insert("cube_min_deck_size".to_owned(), min_deck);
                        }
                        if let Some(life) = cube.get("starting_life").cloned() {
                            ev_obj.insert("cube_starting_life".to_owned(), life);
                        }
                    }
                }
            }
            let ev_state = event_row
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("lobby")
                .to_owned();
            let is_lobby = ev_state == "lobby";
            let Some((prize_slots, messages)) = take_event_collections(&mut event_row) else {
                return unavailable();
            };
            let match_url = format!(
                "/rest/v1/match?event_id=eq.{event_id}&order=started_at.desc.nullslast,id.desc&limit=200&select=id,state,event_pairing_id,current_game_id,reserved_game_id"
            );
            let pairings_url = format!(
                "/rest/v1/event_pairing?event_id=eq.{event_id}&order=round_number.asc,table_number.asc&select=id,event_id,round_number,table_number,participant_a_id,participant_b_id,team_a_ref,team_b_ref,is_bye,match_id,state,winner_participant_id,a_game_wins,b_game_wins,is_draw,created_at,completed_at"
            );
            let pod_seats_url = format!(
                "/rest/v1/event_pod_seat?event_id=eq.{event_id}&order=round_number.asc,pod_number.asc,seat_position.asc&select=id,event_id,round_number,pod_number,seat_position,participant_id,match_id,points_awarded,is_final_pod,state,winner_participant_id,is_draw,created_at,completed_at"
            );
            let mut participants = match participants_res {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            if is_lobby && let Some(rows) = participants.as_array_mut() {
                rows.retain(|row| row.get("dropped").and_then(Value::as_bool) != Some(true));
            }
            // Both enrichments carry the same viewer, roster and loan snapshot.
            {
                for key in ["card_pool_revision_id", "card_pool_name"] {
                    if let Some(value) = handle_data.get(key).filter(|v| v.is_string()) {
                        event_row[key] = value.clone();
                    }
                }
                if handle_data.get("botsOnline") == Some(&Value::Bool(false)) {
                    event_row["allow_ai_bots"] = Value::Bool(false);
                }
                if let (Some(row), Some(deck)) = (
                    event_row.as_object_mut(),
                    handle_data.get("limitedDeck").filter(|v| v.is_object()),
                ) {
                    row.insert("limitedDeck".to_owned(), deck.clone());
                }
                if let (Some(row), Some(view)) = (
                    event_row.as_object_mut(),
                    handle_data.get("phantom").filter(|v| v.is_object()),
                ) {
                    row.insert("phantom".to_owned(), view.clone());
                }
                if let (Some(ev_obj), Some(host_name)) = (
                    event_row.as_object_mut(),
                    handle_data.get("hostUsername").cloned(),
                ) {
                    ev_obj.insert("host_username".to_owned(), host_name);
                    for field in ["occupiedSeats", "ownPodSeats"] {
                        if let Some(indices) = handle_data.get(field).filter(|v| v.is_array()) {
                            ev_obj.insert(field.to_owned(), indices.clone());
                        }
                    }
                }
                // Blind lobbies expose one readiness flag and the host's own bots.
                if let (Some(ev), Some(ready)) = (
                    event_row.as_object_mut(),
                    handle_data.get("allReady").and_then(Value::as_bool),
                ) {
                    ev.insert("allReady".to_owned(), Value::Bool(ready));
                }
                if let (Some(rows), Some(bots)) = (
                    participants.as_array_mut(),
                    handle_data.get("sponsoredBots").and_then(Value::as_array),
                ) {
                    rows.extend_from_slice(bots);
                }
                if let (Some(rows), Some(part_map)) = (
                    participants.as_array_mut(),
                    handle_data.get("participants").and_then(Value::as_object),
                ) {
                    for row in rows {
                        if let Some(obj) = row.as_object_mut()
                            && let Some(pid) = obj.get("id").and_then(Value::as_str)
                            && let Some(info) = part_map.get(pid).and_then(Value::as_object)
                        {
                            if let Some(uname) = info.get("username").cloned() {
                                obj.insert("username".to_owned(), uname);
                            }
                            if let Some(is_self) = info.get("is_self").cloned() {
                                obj.insert("is_self".to_owned(), is_self);
                            }
                        }
                    }
                }
            }
            // Redact other participants' deck_revision_id UUIDs; expose a boolean deck_submitted flag instead.
            let caller_id = actor.account().map(|id| id.to_string());
            let mut self_deck_revision_id: Option<String> = None;
            if let Some(rows) = participants.as_array_mut() {
                for row in rows {
                    if let Some(obj) = row.as_object_mut() {
                        let is_self = caller_id.as_deref().is_some()
                            && obj.get("account_id").and_then(Value::as_str)
                                == caller_id.as_deref();
                        let has_deck = obj
                            .get("deck_revision_id")
                            .is_some_and(|v| !v.is_null());
                        obj.insert("deck_submitted".to_owned(), Value::Bool(has_deck));
                        obj.insert("deckSubmitted".to_owned(), Value::Bool(has_deck));
                        if is_self {
                            if let Some(rev) =
                                obj.get("deck_revision_id").and_then(Value::as_str)
                            {
                                self_deck_revision_id = Some(rev.to_owned());
                            }
                        } else {
                            obj.insert("deck_revision_id".to_owned(), Value::Null);
                        }
                    }
                }
            }
            // Do not spawn three idle threads for a lobby poll. Once the table
            // starts, finish the previous pair before issuing this group of three.
            let (match_rows_res, pairings_res, pod_seats_res) = if is_lobby {
                (Ok(json!([])), json!([]), json!([]))
            } else {
                std::thread::scope(|s| {
                    let matches = s.spawn(|| client.authenticated_table_get(&token, &match_url));
                    let pairings = s.spawn(|| client.authenticated_table_get(&token, &pairings_url));
                    let pods = client.authenticated_table_get(&token, &pod_seats_url);
                    (
                        matches.join().unwrap_or(Err(ActorError::Unavailable)),
                        pairings.join().ok().and_then(Result::ok).unwrap_or_else(|| json!([])),
                        pods.unwrap_or_else(|_| json!([])),
                    )
                })
            };
            let match_rows = match match_rows_res {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            let mut match_by_id: HashMap<String, (String, Option<String>)> = HashMap::new();
            if let Some(arr) = match_rows.as_array() {
                for row in arr {
                    if let Some(mid) = row.get("id").and_then(Value::as_str) {
                        let st = row
                            .get("state")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let game_id = row
                            .get("current_game_id")
                            .and_then(Value::as_str)
                            .or_else(|| row.get("reserved_game_id").and_then(Value::as_str))
                            .map(str::to_owned);
                        match_by_id.insert(mid.to_owned(), (st, game_id));
                    }
                }
            }
            let mut pairings = pairings_res;
            let mut pod_seats = pod_seats_res;
            if let Some(rows) = pairings.as_array_mut() {
                for row in rows {
                    if let Some(obj) = row.as_object_mut()
                        && let Some(mid) = obj.get("match_id").and_then(Value::as_str)
                        && let Some((st, gid)) = match_by_id.get(mid)
                    {
                        obj.insert("match_state".to_owned(), Value::String(st.clone()));
                        obj.insert(
                            "game_id".to_owned(),
                            gid.as_ref().map_or(Value::Null, |g| Value::String(g.clone())),
                        );
                    }
                }
            }
            if let Some(rows) = pod_seats.as_array_mut() {
                for row in rows {
                    if let Some(obj) = row.as_object_mut()
                        && let Some(mid) = obj.get("match_id").and_then(Value::as_str)
                        && let Some((st, gid)) = match_by_id.get(mid)
                    {
                        obj.insert("match_state".to_owned(), Value::String(st.clone()));
                        obj.insert(
                            "game_id".to_owned(),
                            gid.as_ref().map_or(Value::Null, |g| Value::String(g.clone())),
                        );
                    }
                }
            }
            enrich_tournament_standings(&mut participants, &pairings, &pod_seats, &ev_state);
            let my_deck = if let Some(cards) = event_row
                .get_mut("limitedDeck")
                .and_then(Value::as_object_mut)
                .and_then(|deck| deck.remove("cards"))
                .filter(Value::is_array)
            {
                cards
            } else if matches!(ev_state.as_str(), "running" | "completed")
                && let Some(ref rev_id) = self_deck_revision_id
            {
                client
                    .authenticated_table_get(
                        &token,
                        &format!(
                            "/rest/v1/deck_entry?revision_id=eq.{rev_id}&section=in.(commander,main,sideboard)&order=section.asc,id.asc&select=id,section,quantity,definition:definition_id(name,mana_cost,mana_value,colors,type_line),printing:printing_id(external_printing_ref,rarity)"
                        ),
                    )
                    .ok()
                    .filter(|v| v.is_array())
                    .unwrap_or_else(|| json!([]))
            } else {
                json!([])
            };
            let active_match_id = match_rows
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|row| {
                    let st = row.get("state").and_then(Value::as_str).unwrap_or("");
                    if matches!(st, "completed" | "canceled" | "abandoned" | "voided")
                        || (st == "ready" && event_row.get("tournament_structure").and_then(Value::as_str) == Some("single_match"))
                    {
                        None
                    } else {
                        row.get("id").and_then(Value::as_str).map(str::to_owned)
                    }
                });
            if let Some(ev_obj) = event_row.as_object_mut() {
                ev_obj.insert(
                    "active_match_id".to_owned(),
                    active_match_id.map_or(Value::Null, Value::String),
                );
            }
            let payload = json!({
                "event": event_row,
                "participants": participants,
                "prizeSlots": prize_slots,
                "lentDecks": lent_decks,
                "messages": messages,
                "pairings": pairings,
                "podSeats": pod_seats,
                "myDeck": my_deck,
            });
            if let Err(e) = actor.ensure_unexpired() {
                return actor_error(e);
            }
            if let Some((fill, account_id, viewer, version, shared)) = fill
                && actor.account() == Some(viewer)
                && observed.shared == shared
                && (!shared || public_lobby_payload(&payload, event_id))
                && actor.state() == ActorState::Active
                && observed.version == version
            {
                cache.put_event_detail(fill, account_id, payload.clone(), event_detail_ttl(&payload));
            }
            success(payload)
        })
        .await
}

// Return only the newest 100 messages (selected in SQL), in reading order.
// Missing embeds indicate an invalid upstream response, not an empty lobby.
fn take_event_collections(event: &mut Value) -> Option<(Value, Value)> {
    let row = event.as_object_mut()?;
    let prizes = row.remove("prizes").filter(Value::is_array)?;
    let mut messages = row.remove("messages")?;
    messages.as_array_mut()?.reverse();
    Some((prizes, messages))
}

#[cfg(test)]
mod event_collections_tests {
    use super::*;

    #[test]
    fn public_fill_rejects_personal_embeds_and_lobby_transitions() {
        let id = Uuid::new_v4();
        let view = json!({"event":{"id":id,"state":"lobby","visibility":"open","card_source":"constructed","allow_custom_cards":false},
            "participants":[{"is_self":false,"deck_revision_id":null}],
            "messages":[],"myDeck":[],"lentDecks":[],"pairings":[],"podSeats":[]});
        assert!(public_lobby_payload(&view, id));
        for (path, value) in [
            ("/event/visibility", json!("invite_only")),
            ("/event/state", json!("running")),
            ("/event/allow_custom_cards", json!(true)),
            ("/participants/0/is_self", json!(true)),
            ("/participants/0/deck_revision_id", json!(Uuid::new_v4())),
            ("/messages", json!([{"body":"members only"}])),
            ("/myDeck", json!([{}])),
            ("/lentDecks", json!([{}])),
        ] {
            let mut raced = view.clone();
            *raced.pointer_mut(path).unwrap() = value;
            assert!(!public_lobby_payload(&raced, id), "{path}");
        }
    }

    #[test]
    fn event_ttl_only_extends_idle_player_lobbies() {
        let mut payload = json!({"event":{"state":"lobby","origin":"player"},
            "participants":[{"is_ready":false}]});
        assert_eq!(event_detail_ttl(&payload), Duration::from_secs(8));
        payload["participants"][0]["is_ready"] = json!(true);
        assert_eq!(event_detail_ttl(&payload), Duration::from_secs(5));
        payload["participants"][0]["is_ready"] = json!(false);
        for event in [
            json!({"state":"lobby","origin":"player","countdown_ends_at":"soon"}),
            json!({"state":"lobby","origin":"player","host_is_spectator":true}),
            json!({"state":"lobby","origin":"system_scheduled"}),
            json!({"state":"drafting"}),
            json!({"state":"running"}),
        ] {
            payload["event"] = event;
            assert_eq!(event_detail_ttl(&payload), Duration::from_secs(5));
        }
        payload["event"]["state"] = json!("completed");
        assert_eq!(event_detail_ttl(&payload), Duration::from_secs(60));
    }

    #[test]
    fn embedded_collections_keep_the_public_shape_and_chat_order() {
        let mut event = json!({
            "id": "test", "prizes": [{"target_rank": 1}, {"target_rank": 2}],
            "messages": [{"body": "new"}, {"body": "old"}]
        });
        let (prizes, messages) = take_event_collections(&mut event).unwrap();
        assert_eq!(event, json!({"id": "test"}));
        assert_eq!(prizes, json!([{"target_rank": 1}, {"target_rank": 2}]));
        assert_eq!(messages, json!([{"body": "old"}, {"body": "new"}]));
        assert!(take_event_collections(&mut json!({"messages": []})).is_none());
        assert!(take_event_collections(&mut json!({"prizes": [], "messages": null})).is_none());
        assert!(take_event_collections(&mut json!({"prizes": [], "messages": []})).is_some());
    }
}

fn enrich_tournament_standings(
    participants: &mut Value,
    pairings: &Value,
    pod_seats: &Value,
    ev_state: &str,
) {
    let Some(rows) = participants.as_array_mut() else {
        return;
    };
    if !matches!(ev_state, "running" | "completed") || rows.is_empty() {
        return;
    }
    let mut wins: HashMap<String, i64> = HashMap::new();
    let mut losses: HashMap<String, i64> = HashMap::new();
    let mut draws: HashMap<String, i64> = HashMap::new();
    let mut opponents: HashMap<String, Vec<String>> = HashMap::new();

    if let Some(pair_arr) = pairings.as_array() {
        for p in pair_arr {
            if p.get("state").and_then(Value::as_str) != Some("completed") {
                continue;
            }
            let pa = p.get("participant_a_id").and_then(Value::as_str);
            let pb = p.get("participant_b_id").and_then(Value::as_str);
            let is_bye = p.get("is_bye").and_then(Value::as_bool).unwrap_or(false);
            let is_draw = p.get("is_draw").and_then(Value::as_bool).unwrap_or(false);
            let winner = p.get("winner_participant_id").and_then(Value::as_str);
            if is_bye {
                if let Some(a) = pa {
                    *wins.entry(a.to_owned()).or_insert(0) += 1;
                }
                continue;
            }
            if let (Some(a), Some(b)) = (pa, pb) {
                opponents
                    .entry(a.to_owned())
                    .or_default()
                    .push(b.to_owned());
                opponents
                    .entry(b.to_owned())
                    .or_default()
                    .push(a.to_owned());
                if is_draw {
                    *draws.entry(a.to_owned()).or_insert(0) += 1;
                    *draws.entry(b.to_owned()).or_insert(0) += 1;
                } else if winner == Some(a) {
                    *wins.entry(a.to_owned()).or_insert(0) += 1;
                    *losses.entry(b.to_owned()).or_insert(0) += 1;
                } else if winner == Some(b) {
                    *wins.entry(b.to_owned()).or_insert(0) += 1;
                    *losses.entry(a.to_owned()).or_insert(0) += 1;
                }
            }
        }
    }

    if let Some(pod_arr) = pod_seats.as_array() {
        for s in pod_arr {
            if s.get("state").and_then(Value::as_str) != Some("completed") {
                continue;
            }
            let Some(pid) = s.get("participant_id").and_then(Value::as_str) else {
                continue;
            };
            let is_draw = s.get("is_draw").and_then(Value::as_bool).unwrap_or(false);
            let winner = s.get("winner_participant_id").and_then(Value::as_str);
            if is_draw {
                *draws.entry(pid.to_owned()).or_insert(0) += 1;
            } else if winner == Some(pid) {
                *wins.entry(pid.to_owned()).or_insert(0) += 1;
            } else {
                *losses.entry(pid.to_owned()).or_insert(0) += 1;
            }
        }
    }

    // Compute per-player MWP (floored at 0.3333 per MTR) for OMW%.
    let mut mwp_by_id: HashMap<String, f64> = HashMap::new();
    for row in rows.iter() {
        if let Some(pid) = row.get("id").and_then(Value::as_str) {
            let mp = row.get("match_points").and_then(Value::as_i64).unwrap_or(0);
            let played = row
                .get("matches_played")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let mwp = if played > 0 {
                (mp as f64 / (played as f64 * 3.0)).max(1.0 / 3.0)
            } else {
                1.0 / 3.0
            };
            mwp_by_id.insert(pid.to_owned(), mwp);
        }
    }

    struct StandingOrderKey {
        idx: usize,
        final_rank: Option<i64>,
        dropped: bool,
        match_points: i64,
        omw_tenths: i64,
        game_wins: i64,
        game_losses: i64,
        seat_index: i64,
    }

    let mut order_keys: Vec<StandingOrderKey> = Vec::with_capacity(rows.len());
    for (idx, row) in rows.iter_mut().enumerate() {
        let Some(obj) = row.as_object_mut() else {
            continue;
        };
        let pid = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let w = *wins.get(&pid).unwrap_or(&0);
        let l = *losses.get(&pid).unwrap_or(&0);
        let d = *draws.get(&pid).unwrap_or(&0);
        let mp = obj.get("match_points").and_then(Value::as_i64).unwrap_or(0);
        let gw = obj.get("game_wins").and_then(Value::as_i64).unwrap_or(0);
        let gl = obj.get("game_losses").and_then(Value::as_i64).unwrap_or(0);
        let seat = obj.get("seat_index").and_then(Value::as_i64).unwrap_or(0);
        let dropped = obj.get("dropped").and_then(Value::as_bool).unwrap_or(false);
        let final_rank = obj.get("final_rank").and_then(Value::as_i64);
        let omw_pct: Option<f64> = opponents.get(&pid).filter(|v| !v.is_empty()).map(|opps| {
            let sum: f64 = opps
                .iter()
                .map(|oid| mwp_by_id.get(oid).copied().unwrap_or(1.0 / 3.0))
                .sum();
            ((sum / opps.len() as f64) * 1000.0).round() / 10.0
        });
        obj.insert("wins".to_owned(), json!(w));
        obj.insert("losses".to_owned(), json!(l));
        obj.insert("draws".to_owned(), json!(d));
        if let Some(omw) = omw_pct {
            obj.insert("omw_pct".to_owned(), json!(omw));
        }
        let omw_tenths = (omw_pct.unwrap_or(33.3) * 10.0).round() as i64;
        order_keys.push(StandingOrderKey {
            idx,
            final_rank,
            dropped,
            match_points: mp,
            omw_tenths,
            game_wins: gw,
            game_losses: gl,
            seat_index: seat,
        });
    }

    order_keys.sort_by(|a, b| match (a.final_rank, b.final_rank) {
        (Some(ra), Some(rb)) => ra.cmp(&rb),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a
            .dropped
            .cmp(&b.dropped)
            .then_with(|| b.match_points.cmp(&a.match_points))
            .then_with(|| b.omw_tenths.cmp(&a.omw_tenths))
            .then_with(|| b.game_wins.cmp(&a.game_wins))
            .then_with(|| a.game_losses.cmp(&b.game_losses))
            .then_with(|| a.seat_index.cmp(&b.seat_index)),
    });

    for (pos, key) in order_keys.iter().enumerate() {
        if let Some(obj) = rows.get_mut(key.idx).and_then(Value::as_object_mut) {
            let computed_rank = key.final_rank.unwrap_or((pos + 1) as i64);
            obj.insert("rank".to_owned(), json!(computed_rank));
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct JoinEventBody {
    request_id: Option<Uuid>,
    #[serde(default)]
    team_ref: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    deck_revision_id: Option<Uuid>,
    #[serde(default)]
    owned_packs_to_use: i16,
    #[serde(default)]
    owned_pack_mix: Option<Value>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pool_id: Option<Uuid>,
    #[serde(default)]
    invite_code: Option<String>,
}

/// `POST /v1/events/{event}/join`: join an open/friends/invite event lobby via `app.join_event_lobby`.
pub(super) async fn join(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, JoinEventBody) = match parse_event_body(request, 8 * 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                event_write(
                    &c.with_lobby_pins(
                        config.commander_admission.as_deref(),
                        config.admission.as_deref(),
                    ),
                    &token,
                    input.request_id,
                    "join_event_lobby",
                    &json!({
                        "p_event_id": event_id,
                        "p_team_ref": input.team_ref,
                        "p_deck_revision_id": input.deck_revision_id,
                        "p_owned_packs_to_use": input.owned_packs_to_use.max(0),
                        "p_pool_id": input.pool_id,
                        "p_invite_code": input.invite_code,
                        "p_owned_pack_mix": input.owned_pack_mix,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

/// `POST /v1/events/{event}/leave`: leave a lobby pre-start and release holds.
pub(super) async fn leave(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.with_lobby_pins(
                    config.commander_admission.as_deref(),
                    config.admission.as_deref(),
                )
                .authenticated_rpc(
                    &token,
                    "leave_event_lobby",
                    &json!({ "p_event_id": event_id }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

/// `POST /v1/events/{event}/cancel`: host cancels a lobby pre-start and releases all holds.
pub(super) async fn cancel(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "cancel_event_lobby",
                    &json!({ "p_event_id": event_id }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AddBotBody {
    #[serde(default)]
    seat_index: Option<u8>,
    #[serde(default)]
    ai_tier: crate::ai_runtime::AiTier,
    #[serde(default)]
    team_ref: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pool_id: Option<Uuid>,
}

/// `POST /v1/events/{event}/bots`: host adds an AI bot seat (paying refundable hold for packs/prize share).
pub(super) async fn add_bot(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, AddBotBody) = match parse_event_body(request, 4096).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.seat_index.is_some_and(|index| index >= 128) {
        return fail(StatusCode::BAD_REQUEST, "seatIndex", "invalid");
    }
    if !state.config.event_bots {
        return fail(
            StatusCode::CONFLICT,
            "event",
            "Bots are unavailable on this server.",
        );
    }
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.with_lobby_pins(
                    config.commander_admission.as_deref(),
                    config.admission.as_deref(),
                )
                .authenticated_rpc(
                    &token,
                    "add_event_ai_bot_seat",
                    &json!({
                        "p_event_id": event_id,
                        "p_ai_tier": input.ai_tier,
                        "p_seat_index": input.seat_index,
                        "p_team_ref": input.team_ref,
                        "p_pool_id": input.pool_id,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::CREATED)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetBotTierBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    participant_id: Uuid,
    ai_tier: crate::ai_runtime::AiTier,
}

/// Changes a sponsored event bot in place, preserving its seat, loans and entry hold.
/// Invalid identifiers or tiers return 400. The authenticated RPC checks host and lobby state.
pub(super) async fn set_bot_tier(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, SetBotTierBody) = match parse_event_body(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.with_lobby_pins(
                    config.commander_admission.as_deref(),
                    config.admission.as_deref(),
                )
                .authenticated_rpc(
                    &token,
                    "set_event_ai_bot_tier",
                    &json!({
                        "p_event_id": event_id,
                        "p_participant_id": input.participant_id,
                        "p_ai_tier": input.ai_tier,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event", "participant"], StatusCode::OK)
        })
        .await
}

/// The authenticated session reports only live commitments, excluding dropped
/// seats. Lobby commands still go through their own role and state checks.
fn continuing_tournament(config: &ApiConfig, token: &str, event_id: Uuid) -> bool {
    let Ok(ApiResponse::Success { data }) = config
        .actor()
        .and_then(|client| client.authenticated_rpc(token, "read_my_active_session", &json!({})))
    else {
        return false;
    };
    let event = &data["activeSyncEvent"];
    let id = |key: &str| event[key].as_str().and_then(|v| Uuid::parse_str(v).ok());
    id("eventId") == Some(event_id)
        && matches!(
            event["state"].as_str(),
            Some("lobby" | "drafting" | "deckbuilding" | "running")
        )
        && matches!(
            event["tournamentStructure"].as_str(),
            Some("swiss" | "single_elimination" | "round_robin" | "multiplayer_pods")
        )
        && (id("participantId").is_some()
            || (event["isHost"] == true && event["hostIsSpectator"] == true))
}

/// `POST /v1/events/{event}/start`: host starts a filled lobby atomically.
/// For constructed single matches, the server selects a pinned profile,
/// provisions a backing room, admits the seated decks, links `app.match.event_id`,
/// and opens Game 1 immediately.
pub(super) async fn start(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let outdated = client_version::outdated(state.config.min_play_version, request.headers());
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            if outdated && !continuing_tournament(config, &token, event_id) {
                return client_version::reject();
            }
            let start_lock = event_start_lock(event_id);
            let _serial = start_lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let started = std::time::Instant::now();
            let start_result = config.actor().and_then(|c| {
                c.with_lobby_pins(
                    config.commander_admission.as_deref(),
                    config.admission.as_deref(),
                )
                .authenticated_rpc(
                    &token,
                    "start_event",
                    &json!({ "p_event_id": event_id }),
                )
            });
            let start_rpc_ms = started.elapsed().as_millis() as u64;
            tracing::info!(%event_id, start_rpc_ms, "lobby start_event RPC timing");
            invalidate_event_detail_on_reply(&cache, event_id, &start_result);
            let mut data = match start_result {
                Ok(ApiResponse::Success { data }) => {
                    if let Some(account_id) = cache.cached_account_id(&token) {
                        cache.invalidate_account_prefix(account_id, "matches:");
                    }
                    data
                }
                other => return relay_event_rpc(other, &["event"], StatusCode::OK),
            };

            if !matches!(
                data.get("state").and_then(Value::as_str),
                Some("running" | "preparing")
            ) || data.get("singleMatch").and_then(Value::as_bool) != Some(true)
            {
                return success(data);
            }
            if !config.event_bots
                && data.get("state").and_then(Value::as_str) == Some("preparing")
                && data.get("hasAi").and_then(Value::as_bool) == Some(true)
            {
                return fail(
                    StatusCode::CONFLICT,
                    "event",
                    "Bots are unavailable on this server.",
                );
            }
            let Some(format_key) = data
                .get("formatKey")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                tracing::warn!(%event_id, "start_event response missing formatKey");
                return unavailable();
            };
            let Ok(backend) = config.backend_config().and_then(|cfg| {
                BackendClient::new(cfg, "spellwake-event-start", Duration::from_secs(60))
            }) else {
                return unavailable();
            };

            let Some(runtime) = &config.native_views else {
                return unavailable();
            };
            let Some(manifest) = SingleAdmission::select(config, format_key, &data) else {
                tracing::warn!(%event_id, %format_key, "no eligible single-match profile");
                return fail(
                    StatusCode::CONFLICT,
                    "event",
                    "This table configuration is not available on this server.",
                );
            };
            let admission = std::time::Instant::now();
            let launch =
                admit_and_open_single_match(&backend, config, runtime, &manifest, event_id);
            cache.invalidate_all_accounts_key(&event_detail_cache_key(event_id));
            tracing::info!(
                %event_id,
                admission_ms = admission.elapsed().as_millis() as u64,
                total_ms = started.elapsed().as_millis() as u64,
                outcome = ?launch,
                %format_key, "single match launch timing"
            );
            match launch {
                Ok(Launch::Preparing) => {
                    data["preparing"] = json!(true);
                    (StatusCode::ACCEPTED, Json(ApiResponse::Success { data })).into_response()
                }
                Ok(Launch::Opened {
                    match_id,
                    game_id,
                    context_id,
                }) => {
                    data["state"] = json!("running");
                    data["matchId"] = json!(match_id);
                    data["gameId"] = json!(game_id);
                    if let Some(ctx) = context_id {
                        data["contextId"] = json!(ctx);
                    }
                    success(data)
                }
                Err(error) => {
                    tracing::warn!(%event_id, ?error, "single match launch failed");
                    error.response()
                }
            }
        })
        .await
}

fn event_start_lock(event_id: Uuid) -> Arc<std::sync::Mutex<()>> {
    static LOCKS: std::sync::OnceLock<std::sync::Mutex<HashMap<Uuid, Arc<std::sync::Mutex<()>>>>> =
        std::sync::OnceLock::new();
    let table = LOCKS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut guard = table
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.len() > 256 {
        guard.retain(|_, lock| Arc::strong_count(lock) > 1);
    }
    Arc::clone(
        guard
            .entry(event_id)
            .or_insert_with(|| Arc::new(std::sync::Mutex::new(()))),
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Launch {
    Preparing,
    Opened {
        match_id: Uuid,
        game_id: Uuid,
        context_id: Option<Uuid>,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum LaunchError {
    Unavailable,
    Deck,
    Cards,
    NoBotDeck,
    Quota,
    BasicQuota,
    ActiveMatch,
    Opening,
}

#[cfg(test)]
pub(crate) fn event_admission_status(error: crate::native_game::EventStartError) -> StatusCode {
    LaunchError::admission(error).response().status()
}

impl LaunchError {
    fn response(&self) -> Response {
        if matches!(self, Self::Unavailable | Self::Opening) {
            return unavailable_response();
        }
        fail(StatusCode::CONFLICT, "event", self.message())
    }

    fn admission(error: crate::native_game::EventStartError) -> Self {
        use crate::native_game::EventStartError::Rejected;
        match error {
            Rejected("human_cards_rejected") => Self::Cards,
            Rejected("human_deck_rejected") => Self::Deck,
            _ => Self::Unavailable,
        }
    }

    fn rejection(data: &std::collections::BTreeMap<String, String>) -> Self {
        let mut fields = data.iter();
        let (Some((key, value)), None) = (fields.next(), fields.next()) else {
            return Self::Unavailable;
        };
        match (key.as_str(), value.as_str()) {
            ("cards", "unsupported or not legal in accepted revision") => Self::Cards,
            (
                "aiQuota",
                "daily advanced AI limit reached"
                | "Daily limit reached. Switch to Basic Bots to start.",
            ) => Self::Quota,
            ("basicAiQuota", "Basic Bots are cooling down. Try again tomorrow.") => {
                Self::BasicQuota
            }
            ("match", "already in an active match") => Self::ActiveMatch,
            ("botDeck", "invalid loan" | "unavailable") => Self::NoBotDeck,
            ("collection", "not enough available copies" | "limited pool proof required")
            | (
                "deck",
                "unavailable or incompatible"
                | "qualified selected revision required"
                | "unavailable selected revision"
                | "selected revision changed"
                | "a deck is unavailable or does not match the table"
                | "canadian highlander allows main deck cards only"
                | "canadian highlander requires at least 100 main deck cards"
                | "canadian highlander singleton rule violated"
                | "canadian highlander 10-point budget exceeded"
                | "duel commander allows commander and main deck cards only"
                | "duel commander requires 1-2 distinct commanders and 100 total cards"
                | "tiny leaders reborn allows commander, main, and sideboard sections only"
                | "tiny leaders reborn allows mana value 3 or less only"
                | "tiny leaders reborn requires 1-2 distinct commanders, 50 main+commander cards, and at most 10 sideboard cards",
            ) => Self::Deck,
            _ => Self::Unavailable,
        }
    }

    fn message(&self) -> &'static str {
        match self {
            Self::Cards => {
                "A selected deck contains unsupported cards or cards that are illegal in this format. Update the deck and try again."
            }
            Self::Deck => "A selected deck couldn't be admitted to this table.",
            Self::NoBotDeck => "No eligible bot deck is available for this table.",
            Self::Quota => "Daily Advanced Bot limit reached.",
            Self::BasicQuota => "Basic Bots are cooling down. Try again tomorrow.",
            Self::ActiveMatch => "Finish your active match before starting another.",
            Self::Opening => "The match is reserved but the game couldn't open.",
            Self::Unavailable => "The table couldn't start.",
        }
    }
}

#[derive(Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "phase"
)]
enum EventRoom {
    Preparing,
    Ready {
        room_id: Uuid,
        revision: crate::amount::Amount,
        #[serde(default)]
        room_source: Option<Value>,
    },
    Reserved {
        match_id: Uuid,
        game_id: Uuid,
    },
    Active {
        match_id: Uuid,
        game_id: Uuid,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartAndFinalizeOutcome {
    resource_id: Uuid,
    game_id: Uuid,
    #[serde(default)]
    pending_starter: bool,
}

fn is_missing_rpc(err: &crate::backend::RpcDiagnosticError) -> bool {
    matches!(
        err,
        crate::backend::RpcDiagnosticError::Http { status: 404, .. }
    ) || matches!(
        err,
        crate::backend::RpcDiagnosticError::Http {
            pg_code: Some(code),
            ..
        } if code == "PGRST202"
    )
}

enum SingleAdmission<'a> {
    Commander {
        release: &'a crate::native_game::CommanderRelease,
        profile_id: Uuid,
    },
    Constructed {
        manifest: &'a crate::native_game::AdmissionManifest,
        owner: &'a crate::native_game::NativeHostOwner,
        profile_id: Uuid,
    },
}

impl<'a> SingleAdmission<'a> {
    fn select(config: &'a ApiConfig, format_key: &str, event: &Value) -> Option<Self> {
        let profile_key = event.get("profileKey").and_then(Value::as_str);
        if format_key == "commander" {
            let release = config.commander_admission.as_deref()?;
            let profile_id = release
                .event_profile(profile_key, event.get("seatCount").and_then(Value::as_u64))?;
            return Some(Self::Commander {
                release,
                profile_id,
            });
        }
        let manifest = config.admission.as_deref()?;
        let mode =
            crate::decks::PlayMode::try_from(event.get("playMode")?.as_str()?.to_owned()).ok()?;
        // Before the seat-count migration, a true flag only qualifies a mixed roster.
        let has_ai = event.get("hasAi")?.as_bool()?;
        let ai_count = match event.get("aiSeatCount") {
            Some(count) => u8::try_from(count.as_u64()?).ok()?,
            None => u8::from(has_ai),
        };
        if has_ai != (ai_count > 0) {
            return None;
        }
        let seat_count = match event.get("seatCount") {
            Some(count) => u8::try_from(count.as_u64()?).ok()?,
            None => 2,
        };
        let profile_id = manifest.single_match_profile_for_table(
            format_key,
            mode,
            ai_count,
            seat_count,
            profile_key,
        )?;
        Some(Self::Constructed {
            manifest,
            owner: config.native_host_owner.as_ref()?,
            profile_id,
        })
    }

    fn pins(&self) -> (Uuid, Uuid, Uuid) {
        match self {
            Self::Commander {
                release,
                profile_id,
            } => (
                *profile_id,
                release.legality_revision_id,
                release.release_id,
            ),
            Self::Constructed {
                manifest,
                profile_id,
                ..
            } => (
                *profile_id,
                manifest.legality_revision_id(),
                manifest.release_id(),
            ),
        }
    }
}

fn provision_event_room_with_ai_wake(
    backend: &BackendClient,
    config: &ApiConfig,
    event_id: Uuid,
    payload: &Value,
) -> Result<EventRoom, LaunchError> {
    // Allow up to 4 MiB so embedded Commander `roomSource` payloads never truncate.
    const MAX_PROVISION_BYTES: u64 = 4 * 1024 * 1024;
    let mut woke = false;
    for attempt in 0..10 {
        let provision: ApiResponse<EventRoom> = match backend.rpc_bounded_diagnostic(
            "provision_and_read_event_room",
            payload,
            MAX_PROVISION_BYTES,
        ) {
            Ok(resp) => resp,
            Err(err) if is_missing_rpc(&err) => backend
                .rpc("provision_event_backing_room", payload)
                .map_err(|legacy_err| {
                    tracing::warn!(%event_id, ?legacy_err, "provision_event_backing_room failed");
                    LaunchError::Unavailable
                })?,
            Err(err) => {
                tracing::warn!(%event_id, tag = %err.safe_tag(), "provision_and_read_event_room failed");
                return Err(LaunchError::Unavailable);
            }
        };
        let room = match provision {
            ApiResponse::Success { data } => data,
            ApiResponse::Fail { data } => return Err(LaunchError::rejection(&data)),
            _ => return Err(LaunchError::Unavailable),
        };
        if !matches!(room, EventRoom::Preparing) {
            return Ok(room);
        }
        if !woke {
            woke = config.wake_ai_runtime();
        }
        if !woke || attempt == 9 {
            return Ok(EventRoom::Preparing);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Ok(EventRoom::Preparing)
}

struct ReservedSingleMatch {
    match_id: Uuid,
    game_id: Uuid,
    already_finalized: bool,
    pending_starter: bool,
}

fn admit_and_open_single_match(
    backend: &BackendClient,
    config: &ApiConfig,
    runtime: &crate::native_game::NativeGameRuntime,
    manifest: &SingleAdmission<'_>,
    event_id: Uuid,
) -> Result<Launch, LaunchError> {
    let t_provision = std::time::Instant::now();
    let (profile, legality, release) = manifest.pins();
    let payload = json!({
        "p_event_id": event_id, "p_profile_id": profile,
        "p_legality": legality, "p_release": release,
    });
    let room = provision_event_room_with_ai_wake(backend, config, event_id, &payload)?;
    let provision_ms = t_provision.elapsed().as_millis() as u64;
    let t_reserve = std::time::Instant::now();
    let reserved = match room {
        EventRoom::Preparing => return Ok(Launch::Preparing),
        EventRoom::Active { match_id, game_id } => {
            let repo = crate::native_game::NativeSourceRepository::new(backend.clone());
            let context_id = repo
                .read(game_id)
                .ok()
                .flatten()
                .map(|src| src.context_ids().0);
            return Ok(Launch::Opened {
                match_id,
                game_id,
                context_id,
            });
        }
        EventRoom::Reserved { match_id, game_id } => ReservedSingleMatch {
            match_id,
            game_id,
            already_finalized: false,
            pending_starter: false,
        },
        EventRoom::Ready {
            room_id,
            revision,
            room_source,
        } => {
            match reserve_event_match(
                backend,
                runtime,
                manifest,
                event_id,
                room_id,
                &revision,
                room_source,
            ) {
                Ok(res) => res,
                Err(LaunchError::Unavailable) => {
                    // One fresh re-read recovers cleanly from transient room revision drift.
                    match provision_event_room_with_ai_wake(backend, config, event_id, &payload)? {
                        EventRoom::Reserved { match_id, game_id } => ReservedSingleMatch {
                            match_id,
                            game_id,
                            already_finalized: false,
                            pending_starter: false,
                        },
                        EventRoom::Ready {
                            room_id: next_room,
                            revision: next_rev,
                            room_source: next_source,
                        } => reserve_event_match(
                            backend,
                            runtime,
                            manifest,
                            event_id,
                            next_room,
                            &next_rev,
                            next_source,
                        )?,
                        EventRoom::Active { match_id, game_id } => {
                            let repo =
                                crate::native_game::NativeSourceRepository::new(backend.clone());
                            let context_id = repo
                                .read(game_id)
                                .ok()
                                .flatten()
                                .map(|src| src.context_ids().0);
                            return Ok(Launch::Opened {
                                match_id,
                                game_id,
                                context_id,
                            });
                        }
                        EventRoom::Preparing => return Ok(Launch::Preparing),
                    }
                }
                Err(err) => return Err(err),
            }
        }
    };
    let match_id = reserved.match_id;
    let game_id = reserved.game_id;
    let reserve_ms = t_reserve.elapsed().as_millis() as u64;
    let t_finalize = std::time::Instant::now();
    if !reserved.already_finalized {
        let finalized: ApiResponse<Value> = backend
            .rpc(
                "finalize_event_single_match",
                &json!({"p_event_id": event_id, "p_match_id": match_id, "p_game_id": game_id}),
            )
            .map_err(|_| LaunchError::Unavailable)?;
        if !matches!(finalized, ApiResponse::Success { .. }) {
            return Err(LaunchError::Unavailable);
        }
    }
    let finalize_ms = t_finalize.elapsed().as_millis() as u64;
    if reserved.pending_starter {
        tracing::info!(
            %event_id,
            %match_id,
            %game_id,
            provision_ms,
            reserve_ms,
            finalize_ms,
            open_ms = 0u64,
            "single match awaiting starter choice (2-RPC fast path)"
        );
        return Ok(Launch::Preparing);
    }
    let t_open = std::time::Instant::now();
    let opened = match manifest {
        SingleAdmission::Commander {
            release: commander, ..
        } => crate::native_game::open_commander_game_with_runtime(
            backend.clone(),
            runtime,
            commander,
            game_id,
        ),
        SingleAdmission::Constructed {
            manifest, owner, ..
        } => crate::native_game::open_qualified_game_with_runtime(
            backend.clone(),
            runtime,
            manifest,
            owner,
            game_id,
        ),
    };
    match opened {
        Ok(
            crate::native_game::OpenGameOutcome::Opened { context_id }
            | crate::native_game::OpenGameOutcome::AlreadyActive { context_id },
        ) => {
            tracing::info!(
                %event_id,
                %match_id,
                %game_id,
                provision_ms,
                reserve_ms,
                finalize_ms,
                open_ms = t_open.elapsed().as_millis() as u64,
                "single match opened"
            );
            Ok(Launch::Opened {
                match_id,
                game_id,
                context_id: Some(context_id),
            })
        }
        Ok(crate::native_game::OpenGameOutcome::PendingStarter) => {
            tracing::info!(
                %event_id,
                %match_id,
                %game_id,
                provision_ms,
                reserve_ms,
                finalize_ms,
                open_ms = t_open.elapsed().as_millis() as u64,
                "single match awaiting starter choice"
            );
            Ok(Launch::Preparing)
        }
        Err(err) => {
            tracing::warn!(%event_id, %match_id, %game_id, ?err, "single match opening failed");
            Err(LaunchError::Opening)
        }
    }
}

fn reserve_event_match(
    backend: &BackendClient,
    runtime: &crate::native_game::NativeGameRuntime,
    manifest: &SingleAdmission<'_>,
    event_id: Uuid,
    room_id: Uuid,
    revision: &crate::amount::Amount,
    embedded_room_source: Option<Value>,
) -> Result<ReservedSingleMatch, LaunchError> {
    let repo =
        crate::native_game::preparation_source::NativePreparationRepository::new(backend.clone());
    let (_, legality, release) = manifest.pins();
    let observation = match embedded_room_source {
        Some(raw) => {
            match crate::native_game::preparation_source::NativePreparationRepository::parse_room_source(
                raw, room_id, revision, release, legality,
            ) {
                Ok(obs) => obs,
                Err(err) => {
                    tracing::warn!(%room_id, ?err, "embedded roomSource invariant failed; falling back to read_native_room_source");
                    repo.room(room_id, revision, release, legality)
                        .map_err(|err| {
                            tracing::warn!(%room_id, ?err, "read_native_room_source failed");
                            LaunchError::Unavailable
                        })?
                        .ok_or(LaunchError::Unavailable)?
                }
            }
        }
        None => repo
            .room(room_id, revision, release, legality)
            .map_err(|err| {
                tracing::warn!(%room_id, ?err, "read_native_room_source failed");
                LaunchError::Unavailable
            })?
            .ok_or(LaunchError::Unavailable)?,
    };
    let (qualification, inputs) = match manifest {
        SingleAdmission::Commander {
            release: commander, ..
        } => runtime.prepare_commander_event_start(commander, &observation),
        SingleAdmission::Constructed { manifest, .. } => {
            manifest.prepare_event_start(&repo, runtime.admission_programs(), &observation)
        }
    }
    .map_err(|err| {
        tracing::warn!(%room_id, ?err, "room qualification failed");
        LaunchError::admission(err)
    })?;
    let request_id = Uuid::new_v4();
    let combined_payload = json!({
        "p_event_id": event_id,
        "p_room": room_id, "p_expected": revision.to_string(),
        "p_release": release, "p_legality": legality,
        "p_qualification": qualification, "p_inputs": inputs, "p_request": request_id,
    });
    let (started, already_finalized): (ApiResponse<StartAndFinalizeOutcome>, bool) = match backend
        .rpc_diagnostic("start_and_finalize_event_match", &combined_payload)
    {
        Ok(resp) => (resp, true),
        Err(err) if is_missing_rpc(&err) => {
            let legacy = backend
                .rpc(
                    "start_room_match",
                    &json!({
                        "p_room": room_id, "p_expected": revision.to_string(),
                        "p_release": release, "p_legality": legality,
                        "p_qualification": qualification, "p_inputs": inputs, "p_request": request_id,
                    }),
                )
                .map_err(|legacy_err| {
                    tracing::warn!(%room_id, ?legacy_err, "start_room_match failed");
                    LaunchError::Unavailable
                })?;
            (legacy, false)
        }
        Err(err) => {
            tracing::warn!(%room_id, tag = %err.safe_tag(), "start_and_finalize_event_match failed");
            return Err(LaunchError::Unavailable);
        }
    };
    match started {
        ApiResponse::Success { data } => Ok(ReservedSingleMatch {
            match_id: data.resource_id,
            game_id: data.game_id,
            already_finalized,
            pending_starter: already_finalized && data.pending_starter,
        }),
        ApiResponse::Fail { data } => Err(LaunchError::rejection(&data)),
        ApiResponse::Error { .. } => Err(LaunchError::Unavailable),
    }
}

/// `POST /v1/events/{event}/drop`: drop from a running event (forfeits remaining rounds, frees commitment).
pub(super) async fn drop_participant(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "drop_from_event",
                    &json!({ "p_event_id": event_id }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

/// `GET /v1/me/system-announcements`: read unread system announcements for the authenticated account.
pub(super) async fn system_announcements(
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
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc_json(&token, "read_my_system_announcements", &json!({}))
                    .map(|data| ApiResponse::Success { data })
            });
            relay_event_rpc(result, &["account"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum TableInvitation {
    Preview {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        event_id: Uuid,
        invite_code: Option<String>,
    },
    Send {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        event_id: Uuid,
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        recipient_id: Uuid,
    },
}

pub(super) async fn table_invitation(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input) = match parse_event_body::<TableInvitation>(request, 1024).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (name, args) = match input {
        TableInvitation::Preview {
            event_id,
            invite_code,
        } => {
            if invite_code.as_ref().is_some_and(|code| {
                !(6..=64).contains(&code.len())
                    || !code
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            }) {
                return fail(StatusCode::BAD_REQUEST, "invite", "invalid");
            }
            (
                "read_event_invitation",
                json!({"p_event_id":event_id,"p_invite_code":invite_code}),
            )
        }
        TableInvitation::Send {
            event_id,
            recipient_id,
        } => (
            "invite_event_friend",
            json!({"p_event_id":event_id,"p_recipient_id":recipient_id}),
        ),
    };
    state
        .blocking(move |config| {
            let result = config.actor().and_then(|client| {
                client
                    .authenticated_rpc_json(&token, name, &args)
                    .map(|data| ApiResponse::Success { data })
            });
            relay_event_rpc(result, &[], StatusCode::OK)
        })
        .await
}

/// `GET /v1/social/event-invitations/{friend}`: list table invitations shared with a friend.
pub(super) async fn friend_event_invitations(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let friend_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "friend", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc_json(
                    &token,
                    "list_friend_event_invitations",
                    &json!({ "p_friend_id": friend_id }),
                )
                .map(|data| ApiResponse::Success { data })
            });
            relay_event_rpc(result, &["friend"], StatusCode::OK)
        })
        .await
}

/// `GET /v1/me/active-session`: session persistence recovery (active match + active sync event).
pub(super) async fn active_session(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let result = config.actor().and_then(|c| {
                let mut reply = c.authenticated_rpc(&token, "read_my_active_session", &json!({}))?;
                if let ApiResponse::Success { ref mut data } = reply
                    && let Some(runtime) = &config.native_views
                    && data
                        .get("activeMatch")
                        .and_then(|m| m.get("state"))
                        .and_then(Value::as_str)
                        == Some("active")
                    && let Some(match_id) = data
                        .get("activeMatch")
                        .and_then(|m| m.get("matchId"))
                        .and_then(Value::as_str)
                        .and_then(|s| Uuid::parse_str(s).ok())
                    && let Ok(actor) = c.resolve(&token)
                    && let Some(account_id) = actor.account()
                    && let Ok(rows) = c.authenticated_table_get(
                        &token,
                        &format!(
                            "/rest/v1/match?id=eq.{match_id}&select=current_game_id,match_seat(id,account_id,controller_kind)&limit=1"
                        ),
                    )
                    && let Some(row) = rows.as_array().and_then(|arr| arr.first())
                    && let Some(game_id) = row
                        .get("current_game_id")
                        .and_then(Value::as_str)
                        .and_then(|s| Uuid::parse_str(s).ok())
                    && let Some(seat_id) = row
                        .get("match_seat")
                        .and_then(Value::as_array)
                        .and_then(|seats| {
                            seats.iter().find_map(|s| {
                                let acct = s
                                    .get("account_id")
                                    .and_then(Value::as_str)
                                    .and_then(|v| Uuid::parse_str(v).ok())?;
                                let kind = s.get("controller_kind").and_then(Value::as_str)?;
                                (acct == account_id && kind == "human")
                                    .then(|| {
                                        s.get("id")
                                            .and_then(Value::as_str)
                                            .and_then(|v| Uuid::parse_str(v).ok())
                                    })
                                    .flatten()
                            })
                        })
                    && let Ok(backend) = config.backend("spellwake-active-session")
                {
                    let repo =
                        crate::native_game::NativeSourceRepository::new(backend);
                    if runtime.is_seat_eliminated(&repo, game_id, seat_id) == Some(true) {
                        let match_event_id = data
                            .get("activeMatch")
                            .and_then(|m| m.get("eventId"))
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        data["activeMatch"] = Value::Null;
                        if match_event_id.is_some()
                            && data
                                .get("activeSyncEvent")
                                .and_then(|ev| ev.get("eventId"))
                                .and_then(Value::as_str)
                                == match_event_id.as_deref()
                            && data
                                .get("activeSyncEvent")
                                .and_then(|ev| ev.get("tournamentStructure"))
                                .and_then(Value::as_str)
                                == Some("single_match")
                        {
                            data["activeSyncEvent"] = Value::Null;
                        }
                    }
                }
                Ok(reply)
            });
            relay_event_rpc(result, &[], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateVisibilityBody {
    visibility: String,
}

/// `POST /v1/events/{event}/visibility`: host updates table visibility live in lobby.
pub(super) async fn update_visibility(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, UpdateVisibilityBody) = match parse_event_body(request, 1024).await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if !matches!(
        input.visibility.as_str(),
        "open" | "friends_only" | "invite_only"
    ) {
        return fail(StatusCode::BAD_REQUEST, "visibility", "invalid");
    }
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "update_event_visibility",
                    &json!({
                        "p_event_id": event_id,
                        "p_visibility": input.visibility,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TournamentDeck {
    request_id: Option<Uuid>,
    round: u16,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    revision_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid_list")]
    main: Vec<Uuid>,
    basics: std::collections::BTreeMap<String, u8>,
    side_basics: std::collections::BTreeMap<String, u8>,
}

/// Save the caller's registered pool for the next tournament round.
pub(super) async fn submit_tournament_deck(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, TournamentDeck) = match parse_event_body(request, 16384).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.round == 0 || input.main.len() > 256 {
        return fail(StatusCode::BAD_REQUEST, "deck", "invalid");
    }
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                event_write(
                    &c,
                    &token,
                    input.request_id,
                    "submit_tournament_deck",
                    &json!({
                        "p_event_id": event_id,
                        "p_round": input.round,
                        "p_expected": input.revision_id,
                        "p_main": input.main,
                        "p_basics": input.basics,
                        "p_side_basics": input.side_basics,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PhantomAction {
    request_id: Option<Uuid>,
    #[serde(deserialize_with = "crate::identifiers::uuid_list")]
    item_ids: Vec<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    burn_item_id: Option<Uuid>,
    basics: Option<std::collections::BTreeMap<String, u8>>,
}

impl PhantomAction {
    fn valid_selection(&self) -> bool {
        if self.basics.is_some() {
            // Pool rows may represent multiple copies. The database checks ownership and quantity.
            return self.burn_item_id.is_none() && self.item_ids.len() <= 256;
        }
        // The locked pack determines the exact number to take and whether to burn.
        (1..=2).contains(&self.item_ids.len())
            && (self.item_ids.len() == 1 || self.item_ids[0] != self.item_ids[1])
            && self
                .burn_item_id
                .is_none_or(|id| !self.item_ids.contains(&id))
    }
}

pub(super) async fn submit_phantom(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, PhantomAction) = match parse_event_body(request, 16384).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if !input.valid_selection() {
        return fail(StatusCode::BAD_REQUEST, "itemIds", "invalid");
    }
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                event_write(
                    &c,
                    &token,
                    input.request_id,
                    "submit_phantom_action",
                    &json!({
                        "p_event_id": event_id,
                        "p_item_ids": input.item_ids,
                        "p_basics": input.basics,
                        "p_burn_item_id": input.burn_item_id,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelectDeckBody {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    deck_revision_id: Option<Uuid>,
}

/// `POST /v1/events/{event}/deck`: seated player selects their own or a host-lent deck.
pub(super) async fn select_deck(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, SelectDeckBody) = match parse_event_body(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.with_lobby_pins(
                    config.commander_admission.as_deref(),
                    config.admission.as_deref(),
                )
                .authenticated_rpc(
                    &token,
                    "select_event_deck",
                    &json!({
                        "p_event_id": event_id,
                        "p_deck_revision_id": input.deck_revision_id,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetReadyBody {
    ready: bool,
    failed_deadline: Option<String>,
}

/// `POST /v1/events/{event}/ready`: seated player toggles Ready state (starts the countdown when enough players are seated and all are ready).
pub(super) async fn set_ready(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let outdated = client_version::outdated(state.config.min_play_version, request.headers());
    let (token, input): (String, SetReadyBody) = match parse_event_body(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            if input.ready && input.failed_deadline.is_some() {
                return fail(StatusCode::BAD_REQUEST, "ready", "invalid");
            }
            if input.ready && outdated && !continuing_tournament(config, &token, event_id) {
                return client_version::reject();
            }
            let res = config.actor().and_then(|c| {
                if let Some(deadline) = input.failed_deadline {
                    return c.authenticated_rpc(
                        &token,
                        "release_failed_event_ready",
                        &json!({ "p_event_id": event_id, "p_deadline": deadline }),
                    );
                }
                c.with_lobby_pins(
                    config.commander_admission.as_deref(),
                    config.admission.as_deref(),
                )
                .authenticated_rpc(
                    &token,
                    "set_event_ready",
                    &json!({
                        "p_event_id": event_id,
                        "p_ready": input.ready,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KickBody {
    participant_id: Uuid,
}

/// `POST /v1/events/{event}/kick`: host removes a seated player or AI bot and releases holds.
pub(super) async fn kick(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, KickBody) = match parse_event_body(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.with_lobby_pins(
                    config.commander_admission.as_deref(),
                    config.admission.as_deref(),
                )
                .authenticated_rpc(
                    &token,
                    "kick_event_participant",
                    &json!({
                        "p_event_id": event_id,
                        "p_participant_id": input.participant_id,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SwitchTeamBody {
    team_ref: String,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    participant_id: Option<Uuid>,
}

/// `POST /v1/events/{event}/team`: switch a participant's team in lobby.
pub(super) async fn switch_team(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, SwitchTeamBody) = match parse_event_body(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "switch_event_team",
                    &json!({
                        "p_event_id": event_id,
                        "p_team_ref": input.team_ref,
                        "p_participant_id": input.participant_id,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DesignateEmperorBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    participant_id: Uuid,
}

/// `POST /v1/events/{event}/emperor`: select a team leader in the lobby.
pub(super) async fn designate_emperor(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, DesignateEmperorBody) = match parse_event_body(request, 1024).await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "designate_event_emperor",
                    &json!({
                        "p_event_id": event_id,
                        "p_participant_id": input.participant_id,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetLentDecksBody {
    participant_id: Uuid,
    deck_ids: Vec<Uuid>,
}

/// `POST /v1/events/{event}/lent-decks`: offer Open Play decks to a guest or bot.
pub(super) async fn set_lent_decks(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, SetLentDecksBody) =
        match parse_event_body(request, 256 * 1024).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                c.with_lobby_pins(
                    config.commander_admission.as_deref(),
                    config.admission.as_deref(),
                )
                .authenticated_rpc(
                    &token,
                    "set_event_lent_decks",
                    &json!({
                        "p_event_id": event_id,
                        "p_participant_id": input.participant_id,
                        "p_deck_ids": input.deck_ids,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::OK)
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SendMessageBody {
    request_id: Option<Uuid>,
    body: String,
}

/// `POST /v1/events/{event}/messages`: send a persisted table chat message.
pub(super) async fn send_message(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input): (String, SendMessageBody) = match parse_event_body(request, 4096).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let res = config.actor().and_then(|c| {
                event_write(
                    &c,
                    &token,
                    input.request_id,
                    "send_event_chat_message",
                    &json!({
                        "p_event_id": event_id,
                        "p_body": input.body,
                    }),
                )
            });
            invalidate_event_detail_on_reply(&cache, event_id, &res);
            relay_event_rpc(res, &["event"], StatusCode::CREATED)
        })
        .await
}

#[cfg(test)]
#[test]
fn card_pool_diagnostics_only_admit_known_actions_and_failure_classes() {
    assert_eq!(card_pool_action(&json!({"action":"preview"})), "preview");
    assert_eq!(
        card_pool_action(&json!({"action":"private input"})),
        "unknown"
    );
    assert_eq!(card_pool_failure(&Err(ActorError::Unauthorized)), None);
    let failure = ActorError::UnavailableCause {
        source: Arc::new(crate::actor::RpcHttpFailure {
            status: 500,
            query_canceled: true,
        }),
    };
    assert_eq!(
        card_pool_failure(&Err(failure)),
        Some(("query_canceled", Some(500)))
    );
}

#[cfg(test)]
mod phantom_action_tests {
    use super::*;

    #[test]
    fn draft_items_are_distinct_but_pool_copies_can_repeat() {
        let a = "51264d13-d16d-4dbe-8674-4336a642db8d";
        let b = "938c9651-ef7e-4999-a689-fed41fc8032c";
        let c = "b7b2aa77-652e-4d81-a267-aacd67ddcdf8";
        let valid = |body| {
            serde_json::from_value::<PhantomAction>(body).is_ok_and(|input| input.valid_selection())
        };
        assert!(valid(json!({ "itemIds": [a] })));
        assert!(valid(json!({ "itemIds": [a, b] })));
        assert!(valid(json!({ "itemIds": [b, a], "burnItemId": c })));
        assert!(!valid(json!({ "itemIds": [] })));
        assert!(!valid(json!({ "itemIds": [a, b, c] })));
        assert!(!valid(json!({ "itemIds": [a, a] })));
        assert!(!valid(json!({ "itemIds": [a, b], "burnItemId": b })));
        assert!(!valid(json!({ "itemIds": [a], "burnItemId": "bad" })));
        assert!(valid(json!({ "itemIds": [a, a], "basics": {} })));
        assert!(!valid(
            json!({ "itemIds": [a], "basics": {}, "burnItemId": c })
        ));
        assert!(!valid(json!({ "itemIds": vec![a; 257], "basics": {} })));
    }

    #[test]
    fn admission_errors_distinguish_legality_from_unavailability() {
        let cards = LaunchError::rejection(
            &[(
                "cards".into(),
                "unsupported or not legal in accepted revision".into(),
            )]
            .into(),
        );
        assert_eq!(cards, LaunchError::Cards);
        assert!(cards.message().contains("unsupported cards"));
        assert_eq!(cards.response().status(), StatusCode::CONFLICT);
        use crate::native_game::EventStartError::Rejected;
        let rejection =
            |key: &str, reason: &str| LaunchError::rejection(&[(key.into(), reason.into())].into());
        for conflict in [
            rejection("deck", "canadian highlander 10-point budget exceeded"),
            rejection("collection", "not enough available copies"),
            LaunchError::admission(Rejected("human_deck_rejected")),
            LaunchError::admission(Rejected("human_cards_rejected")),
        ] {
            assert_eq!(conflict.response().status(), StatusCode::CONFLICT);
        }
        for failure in [
            rejection("deck", "canadian highlander points schedule unavailable"),
            rejection("collection", "database unavailable"),
            rejection("deck", "unexpected"),
            LaunchError::admission(Rejected("profile_or_release_mismatch")),
            LaunchError::admission(Rejected("legality_mismatch")),
            LaunchError::admission(Rejected("room_not_ready")),
            LaunchError::admission(Rejected("deck_source_mismatch")),
            LaunchError::admission(Rejected("release_content_mismatch")),
            LaunchError::Unavailable,
            LaunchError::Opening,
            LaunchError::rejection(&[("cards".into(), "provider timeout".into())].into()),
        ] {
            assert_eq!(failure.response().status(), StatusCode::SERVICE_UNAVAILABLE);
        }
    }

    #[test]
    fn combined_event_launch_envelopes_and_missing_rpc_fallback() {
        let room_id = Uuid::new_v4();
        let ready_without_source: EventRoom = serde_json::from_value(json!({
            "phase": "ready",
            "roomId": room_id,
            "revision": "2"
        }))
        .expect("legacy EventRoom::Ready parses");
        assert!(matches!(
            ready_without_source,
            EventRoom::Ready {
                room_source: None,
                ..
            }
        ));

        let ready_with_source: EventRoom = serde_json::from_value(json!({
            "phase": "ready",
            "roomId": room_id,
            "revision": "2",
            "roomSource": { "sourceHash": "abc" }
        }))
        .expect("combined EventRoom::Ready parses");
        assert!(matches!(
            ready_with_source,
            EventRoom::Ready {
                room_source: Some(_),
                ..
            }
        ));

        let out: StartAndFinalizeOutcome = serde_json::from_value(json!({
            "resourceId": Uuid::new_v4(),
            "gameId": Uuid::new_v4(),
            "pendingStarter": true
        }))
        .expect("StartAndFinalizeOutcome parses");
        assert!(out.pending_starter);

        assert!(is_missing_rpc(&crate::backend::RpcDiagnosticError::Http {
            status: 404,
            pg_code: None,
        }));
        assert!(is_missing_rpc(&crate::backend::RpcDiagnosticError::Http {
            status: 400,
            pg_code: Some("PGRST202".to_owned()),
        }));
        assert!(!is_missing_rpc(&crate::backend::RpcDiagnosticError::Http {
            status: 503,
            pg_code: Some("PGRST003".to_owned()),
        }));
    }
}
