//! Caller-bound stored progression reads; no generation or scoring side effects.
use super::*;
use crate::actor::{OwnerPage, OwnerRead};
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
    if !seasons {
        return state
            .owner_read(
                token,
                OwnerRead::Page {
                    kind: OwnerPage::Quests,
                    after: query.after,
                    limit,
                },
            )
            .await;
    }
    let cache = state.read_cache.clone();
    let key = format!("seasons:{:?}:{limit}", query.after);
    if let Some(account_id) = cache.cached_account_id(&token)
        && let Some(mut cached) = cache.get_shared_json(&key)
    {
        cached["accountId"] = json!(account_id);
        return success(cached);
    }
    let Ok(permit) = cache.acquire_lobby_read_permit().await else {
        return unavailable();
    };
    state
        .blocking_lobby(permit, move |config| {
            if let Some(mut cached) = cache.get_shared_json(&key) {
                let account_id = match cache.verify_active_caller_account(config, &token) {
                    Ok(id) => id,
                    Err(resp) => return resp,
                };
                cached["accountId"] = json!(account_id);
                return success(cached);
            }
            let result = config
                .actor()
                .and_then(|c| c.seasons(&token, query.after, limit));
            if let Ok(ApiResponse::Success { ref data }) = result
                && let Ok(value) = serde_json::to_value(data)
            {
                cache.put_shared_json(key, value, Duration::from_secs(120));
            }
            economy_routes::projection(result, None)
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
    state
        .owner_read(
            token,
            OwnerRead::Page {
                kind: OwnerPage::Ranks {
                    format: query.format_id,
                    season: query.season_id,
                },
                after: query.after,
                limit,
            },
        )
        .await
}
