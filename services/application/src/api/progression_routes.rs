//! Caller-bound stored progression reads; no generation or scoring side effects.
use super::*;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RankQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    format_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    season_id: Option<Uuid>,
}
pub(super) async fn quests(State(state): State<ApiState>, request: Request) -> Response {
    read(state, request, false).await
}
pub(super) async fn seasons(State(state): State<ApiState>, request: Request) -> Response {
    read(state, request, true).await
}
async fn read(state: ApiState, request: Request, seasons: bool) -> Response {
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    let query = match Query::<PageQuery>::try_from_uri(request.uri()) {
        Ok(Query(value)) => value,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) || query.after.is_some_and(|id| id.is_nil()) {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let cache = state.read_cache.clone();
    if seasons {
        let cache_key = format!("seasons:{:?}:{limit}", query.after);
        if let Some(account_id) = cache.cached_account_id(&token)
            && let Some(mut cached) = cache.get_shared_json(&cache_key)
        {
            cached["accountId"] = json!(account_id);
            return (StatusCode::OK, Json(ApiResponse::Success { data: cached })).into_response();
        }
    } else {
        let cache_key = format!("quests:{:?}:{limit}", query.after);
        if let Some(account_id) = cache.cached_account_id(&token)
            && let Some(cached) = cache.get_account_json(account_id, &cache_key)
        {
            return (StatusCode::OK, Json(ApiResponse::Success { data: cached })).into_response();
        }
    }
    let lobby_permit = match cache.acquire_lobby_read_permit().await {
        Ok(permit) => permit,
        Err(()) => {
            if !seasons {
                let cache_key = format!("quests:{:?}:{limit}", query.after);
                if let Some(account_id) = cache.cached_account_id(&token)
                    && let Some(cached) = cache.get_account_json_any(account_id, &cache_key)
                {
                    return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                        .into_response();
                }
            }
            return unavailable();
        }
    };
    state
        .blocking(move |config| {
            let _lobby_permit = lobby_permit;
            if seasons {
                let cache_key = format!("seasons:{:?}:{limit}", query.after);
                if let Some(mut cached) = cache.get_shared_json(&cache_key) {
                    let account_id = match cache.verify_active_caller_account(config, &token) {
                        Ok(id) => id,
                        Err(resp) => return resp,
                    };
                    cached["accountId"] = json!(account_id);
                    return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                        .into_response();
                }
            }
            let cached_account = if !seasons && cache.is_enabled() {
                let cache_key = format!("quests:{:?}:{limit}", query.after);
                match cache.verify_active_caller_account(config, &token) {
                    Ok(account_id) => {
                        if let Some(cached) = cache.get_account_json(account_id, &cache_key) {
                            return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                                .into_response();
                        }
                        Some((account_id, cache_key))
                    }
                    Err(resp) => return resp,
                }
            } else {
                None
            };
            let client = match config.actor() {
                Ok(client) => client,
                Err(error) => return actor_error(error),
            };
            if seasons {
                let result = client.seasons(&token, query.after, limit);
                if let Ok(ApiResponse::Success { ref data }) = result
                    && let Ok(value) = serde_json::to_value(data)
                {
                    let cache_key = format!("seasons:{:?}:{limit}", query.after);
                    cache.put_shared_json(cache_key, value, Duration::from_secs(120));
                }
                economy_routes::projection(result, None)
            } else {
                let result = client.quests(&token, query.after, limit);
                if let Some((account_id, cache_key)) = cached_account
                    && let Ok(ApiResponse::Success { ref data }) = result
                    && let Ok(value) = serde_json::to_value(data)
                {
                    cache.put_account_json(account_id, cache_key, value, Duration::from_secs(120));
                }
                economy_routes::projection(result, None)
            }
        })
        .await
}
pub(super) async fn ranks(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    let query = match Query::<RankQuery>::try_from_uri(request.uri()) {
        Ok(Query(value)) => value,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit)
        || [query.after, query.format_id, query.season_id]
            .into_iter()
            .flatten()
            .any(|id| id.is_nil())
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let cache_key = format!(
        "ranks:{:?}:{limit}:{:?}:{:?}",
        query.after, query.format_id, query.season_id
    );
    let cache = state.read_cache.clone();
    if let Some(account_id) = cache.cached_account_id(&token)
        && let Some(cached) = cache.get_account_json(account_id, &cache_key)
    {
        return (StatusCode::OK, Json(ApiResponse::Success { data: cached })).into_response();
    }
    let lobby_permit = match cache.acquire_lobby_read_permit().await {
        Ok(permit) => permit,
        Err(()) => {
            if let Some(account_id) = cache.cached_account_id(&token)
                && let Some(cached) = cache.get_account_json_any(account_id, &cache_key)
            {
                return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                    .into_response();
            }
            return unavailable();
        }
    };
    state
        .blocking(move |config| {
            let _lobby_permit = lobby_permit;
            let cached_account = if cache.is_enabled() {
                match cache.verify_active_caller_account(config, &token) {
                    Ok(account_id) => {
                        if let Some(cached) = cache.get_account_json(account_id, &cache_key) {
                            return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                                .into_response();
                        }
                        Some(account_id)
                    }
                    Err(resp) => return resp,
                }
            } else {
                None
            };
            let result = config.actor().and_then(|client| {
                client.ranks(&token, query.after, limit, query.format_id, query.season_id)
            });
            if let Some(account_id) = cached_account
                && let Ok(ApiResponse::Success { ref data }) = result
                && let Ok(value) = serde_json::to_value(data)
            {
                cache.put_account_json(account_id, cache_key, value, Duration::from_secs(120));
            }
            economy_routes::projection(result, None)
        })
        .await
}
