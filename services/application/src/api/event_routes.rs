//! Authenticated HTTP routes for Spellwake's Unified Event & Lobby System:
//! create/list/detail/join/leave/cancel/bots/start/drop + `/v1/me/active-session`.

use super::*;

const MAX_EVENT_BODY_BYTES: usize = 64 * 1024;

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

/// `GET /v1/events`: list visible public/joinable lobbies and scheduled events (RLS-scoped).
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
    state
        .blocking(move |config| {
            relay_event_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_tables_directory",
                        &json!({
                            "p_play_mode": query.play_mode,
                            "p_state": query.state,
                            "p_limit": limit,
                        }),
                    )
                }),
                &["event"],
                StatusCode::OK,
            )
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
            let verdict = crate::username_moderation::moderate_table_title(
                &title,
                config.backend_config().ok(),
            );
            if matches!(
                verdict,
                crate::username_moderation::UsernameModerationVerdict::Rejected(_)
            ) {
                return fail(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "title",
                    "Choose an appropriate table name.",
                );
            }
            let created = config.actor().and_then(|c| {
                let res = c.authenticated_rpc(
                    &token,
                    "create_event_lobby",
                    &json!({ "p_params": params }),
                )?;
                if has_variant_options
                    && let ApiResponse::Success { ref data } = res
                    && let Some(event_id) = data.get("eventId").and_then(Value::as_str)
                {
                    let _ = c.authenticated_rpc(
                        &token,
                        "set_event_variant_options",
                        &json!({
                            "p_event_id": event_id,
                            "p_conspiracy_enabled": conspiracy_enabled,
                            "p_pack_mix": pack_mix,
                            "p_pack_mix_label": pack_mix_label,
                        }),
                    );
                }
                Ok(res)
            });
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
    state
        .blocking(move |config| {
            let client = match config.actor() {
                Ok(c) => c,
                Err(e) => return actor_error(e),
            };
            let actor = match client.resolve(&token) {
                Ok(a) => a,
                Err(e) => return actor_error(e),
            };
            let events = match client.authenticated_table_get(
                &token,
                &format!(
                    "/rest/v1/event?id=eq.{event_id}&select=id,origin,host_account_id,host_is_spectator,play_mode,visibility,title,flight_label,card_source,tournament_structure,table_profile_revision_id,format_id,commander_bracket,cube_revision_id,limited_ownership,pack_funding_mode,required_sealed_product_id,required_product_qty,pack_mix_label,conspiracy_enabled,target_seats,min_seats,total_rounds,current_round,allow_ai_bots,allow_custom_cards,share_host_decks,planechase_enabled,range_of_influence,is_two_headed_giant,is_ranked,entry_product_unit_coins,prize_fee_per_player_coins,host_extra_fee_coins,spectator_delay_seconds,organizer_zero_delay,state,starts_at,lobby_expires_at,trophy_title,created_at,started_at,completed_at"
                ),
            ) {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            let Some(mut event_row) = events.as_array().and_then(|arr| arr.first()).cloned() else {
                return fail(StatusCode::NOT_FOUND, "event", "unavailable");
            };
            let mut participants = match client.authenticated_table_get(
                &token,
                &format!(
                    "/rest/v1/event_participant?event_id=eq.{event_id}&order=seat_index.asc&select=id,event_id,seat_index,pod_index,team_ref,account_id,controller_kind,sponsor_account_id,ai_tier,deck_revision_id,owned_packs_used,match_points,matches_played,game_wins,game_losses,consecutive_no_shows,auto_pick_mode,dropped,active_commitment,final_rank,joined_at"
                ),
            ) {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            // Enrich host & participant display handles while preserving blind-pod privacy.
            if let Ok(ApiResponse::Success { data: handle_data }) = client.authenticated_rpc(
                &token,
                "read_event_participant_handles",
                &json!({ "p_event_id": event_id }),
            ) {
                if let (Some(ev_obj), Some(host_name)) = (
                    event_row.as_object_mut(),
                    handle_data.get("hostUsername").cloned(),
                ) {
                    ev_obj.insert("host_username".to_owned(), host_name);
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
            // Redact other participants' deck_revision_id UUIDs; expose a boolean deckSubmitted flag instead.
            let caller_id = actor.account().map(|id| id.to_string());
            if let Some(rows) = participants.as_array_mut() {
                for row in rows {
                    if let Some(obj) = row.as_object_mut() {
                        let is_self = caller_id.as_deref().is_some()
                            && obj.get("account_id").and_then(Value::as_str)
                                == caller_id.as_deref();
                        let has_deck = obj
                            .get("deck_revision_id")
                            .is_some_and(|v| !v.is_null());
                        obj.insert("deckSubmitted".to_owned(), Value::Bool(has_deck));
                        if !is_self {
                            obj.insert("deck_revision_id".to_owned(), Value::Null);
                        }
                    }
                }
            }
            let prize_slots = match client.authenticated_table_get(
                &token,
                &format!(
                    "/rest/v1/event_prize_slot?event_id=eq.{event_id}&order=target_rank.asc&select=id,event_id,target_rank,source_kind,asset_definition_id,sealed_product_id,quantity,awarded_participant_id,disposition,created_at,resolved_at"
                ),
            ) {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            success(json!({
                "event": event_row,
                "participants": participants,
                "prizeSlots": prize_slots,
            }))
        })
        .await
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct JoinEventBody {
    #[serde(default)]
    team_ref: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    deck_revision_id: Option<Uuid>,
    #[serde(default)]
    owned_packs_to_use: i16,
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
    state
        .blocking(move |config| {
            relay_event_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "join_event_lobby",
                        &json!({
                            "p_event_id": event_id,
                            "p_team_ref": input.team_ref,
                            "p_deck_revision_id": input.deck_revision_id,
                            "p_owned_packs_to_use": input.owned_packs_to_use.max(0),
                            "p_pool_id": input.pool_id,
                            "p_invite_code": input.invite_code,
                        }),
                    )
                }),
                &["event"],
                StatusCode::OK,
            )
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
    state
        .blocking(move |config| {
            relay_event_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "leave_event_lobby",
                        &json!({ "p_event_id": event_id }),
                    )
                }),
                &["event"],
                StatusCode::OK,
            )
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
    state
        .blocking(move |config| {
            relay_event_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "cancel_event_lobby",
                        &json!({ "p_event_id": event_id }),
                    )
                }),
                &["event"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AddBotBody {
    #[serde(default = "default_ai_tier")]
    ai_tier: String,
    #[serde(default)]
    team_ref: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pool_id: Option<Uuid>,
}

fn default_ai_tier() -> String {
    "normal".to_owned()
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
    if !matches!(input.ai_tier.as_str(), "normal" | "advanced") {
        return fail(StatusCode::BAD_REQUEST, "aiTier", "invalid");
    }
    state
        .blocking(move |config| {
            relay_event_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "add_event_ai_bot_seat",
                        &json!({
                            "p_event_id": event_id,
                            "p_ai_tier": input.ai_tier,
                            "p_team_ref": input.team_ref,
                            "p_pool_id": input.pool_id,
                        }),
                    )
                }),
                &["event"],
                StatusCode::CREATED,
            )
        })
        .await
}

/// `POST /v1/events/{event}/start`: host starts a filled lobby atomically.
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
    state
        .blocking(move |config| {
            relay_event_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(&token, "start_event", &json!({ "p_event_id": event_id }))
                }),
                &["event"],
                StatusCode::OK,
            )
        })
        .await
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
    state
        .blocking(move |config| {
            relay_event_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "drop_from_event",
                        &json!({ "p_event_id": event_id }),
                    )
                }),
                &["event"],
                StatusCode::OK,
            )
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
            relay_event_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(&token, "read_my_active_session", &json!({}))
                }),
                &[],
                StatusCode::OK,
            )
        })
        .await
}
