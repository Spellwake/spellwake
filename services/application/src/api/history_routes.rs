//! Stored participant/owner metadata. None of these reads starts work or returns a native view.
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
struct CreditQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    format_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    season_id: Option<Uuid>,
}
#[derive(Clone, Copy)]
enum OwnKind {
    Matches,
    Competitive,
    DailyWins,
}
pub(super) async fn matches(State(s): State<ApiState>, r: Request) -> Response {
    own(s, r, OwnKind::Matches).await
}
pub(super) async fn competitive(State(s): State<ApiState>, r: Request) -> Response {
    own(s, r, OwnKind::Competitive).await
}
pub(super) async fn daily_wins(State(s): State<ApiState>, r: Request) -> Response {
    own(s, r, OwnKind::DailyWins).await
}
async fn own(state: ApiState, request: Request, kind: OwnKind) -> Response {
    let token = match bearer(request.headers()) {
        Ok(t) => t,
        Err(e) => return actor_error(e),
    };
    let (after, limit, format, season) = if matches!(kind, OwnKind::Competitive) {
        let q = match Query::<CreditQuery>::try_from_uri(request.uri()) {
            Ok(Query(q)) => q,
            Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
        };
        (q.after, q.limit.unwrap_or(50), q.format_id, q.season_id)
    } else {
        let q = match Query::<PageQuery>::try_from_uri(request.uri()) {
            Ok(Query(q)) => q,
            Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
        };
        (q.after, q.limit.unwrap_or(50), None, None)
    };
    if !(1..=100).contains(&limit)
        || [after, format, season]
            .into_iter()
            .flatten()
            .any(|id| id.is_nil())
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let cache_key = match kind {
        OwnKind::Matches => format!("matches:{after:?}:{limit}"),
        OwnKind::Competitive => {
            format!("competitive:{after:?}:{limit}:{format:?}:{season:?}")
        }
        OwnKind::DailyWins => format!("daily_wins:{after:?}:{limit}"),
    };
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
            match kind {
                OwnKind::Matches => {
                    let result = config
                        .actor()
                        .and_then(|c| c.match_list(&token, after, limit));
                    if let Some(account_id) = cached_account
                        && let Ok(ApiResponse::Success { ref data }) = result
                        && let Ok(value) = serde_json::to_value(data)
                    {
                        cache.put_account_json(
                            account_id,
                            cache_key,
                            value,
                            Duration::from_secs(60),
                        );
                    }
                    economy_routes::projection(result, None)
                }
                OwnKind::Competitive => {
                    let result = config
                        .actor()
                        .and_then(|c| c.competitive_results(&token, after, limit, format, season));
                    if let Some(account_id) = cached_account
                        && let Ok(ApiResponse::Success { ref data }) = result
                        && let Ok(value) = serde_json::to_value(data)
                    {
                        cache.put_account_json(
                            account_id,
                            cache_key,
                            value,
                            Duration::from_secs(60),
                        );
                    }
                    economy_routes::projection(result, None)
                }
                OwnKind::DailyWins => {
                    let result = config
                        .actor()
                        .and_then(|c| c.daily_wins(&token, after, limit));
                    if let Some(account_id) = cached_account
                        && let Ok(ApiResponse::Success { ref data }) = result
                        && let Ok(value) = serde_json::to_value(data)
                    {
                        cache.put_account_json(
                            account_id,
                            cache_key,
                            value,
                            Duration::from_secs(60),
                        );
                    }
                    economy_routes::projection(result, None)
                }
            }
        })
        .await
}
#[derive(Clone, Copy)]
enum TargetKind {
    Detail,
    Games,
    Seats,
    Decisions,
    Ballot,
}
impl TargetKind {
    fn field(self) -> &'static str {
        match self {
            Self::Ballot => "season",
            _ => "match",
        }
    }
    fn paged(self) -> bool {
        !matches!(self, Self::Detail)
    }
}
pub(super) async fn detail(State(s): State<ApiState>, p: IdentifierPath, r: Request) -> Response {
    target(s, p, r, TargetKind::Detail).await
}
pub(super) async fn games(State(s): State<ApiState>, p: IdentifierPath, r: Request) -> Response {
    target(s, p, r, TargetKind::Games).await
}
pub(super) async fn seats(State(s): State<ApiState>, p: IdentifierPath, r: Request) -> Response {
    target(s, p, r, TargetKind::Seats).await
}
pub(super) async fn decisions(
    State(s): State<ApiState>,
    p: IdentifierPath,
    r: Request,
) -> Response {
    target(s, p, r, TargetKind::Decisions).await
}
pub(super) async fn ballot(State(s): State<ApiState>, p: IdentifierPath, r: Request) -> Response {
    target(s, p, r, TargetKind::Ballot).await
}
async fn target(
    state: ApiState,
    path: IdentifierPath,
    request: Request,
    kind: TargetKind,
) -> Response {
    let id = match identifier(path) {
        Ok(id) => id,
        Err(reason) => return fail(StatusCode::BAD_REQUEST, kind.field(), reason),
    };
    let token = match bearer(request.headers()) {
        Ok(t) => t,
        Err(e) => return actor_error(e),
    };
    let (after, limit) = if kind.paged() {
        let q = match Query::<PageQuery>::try_from_uri(request.uri()) {
            Ok(Query(q)) => q,
            Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
        };
        (q.after, q.limit.unwrap_or(50))
    } else {
        if request.uri().query().is_some() {
            return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
        }
        (None, 50)
    };
    if !(1..=100).contains(&limit) || after.is_some_and(|id| id.is_nil()) {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .blocking(move |config| match kind {
            TargetKind::Detail => economy_routes::projection(
                config.actor().and_then(|c| c.match_detail(&token, id)),
                Some("match"),
            ),
            TargetKind::Games => economy_routes::projection(
                config
                    .actor()
                    .and_then(|c| c.match_games(&token, id, after, limit)),
                Some("match"),
            ),
            TargetKind::Seats => economy_routes::projection(
                config
                    .actor()
                    .and_then(|c| c.match_seats(&token, id, after, limit)),
                Some("match"),
            ),
            TargetKind::Decisions => economy_routes::projection(
                config
                    .actor()
                    .and_then(|c| c.match_decisions(&token, id, after, limit)),
                Some("match"),
            ),
            TargetKind::Ballot => economy_routes::projection(
                config
                    .actor()
                    .and_then(|c| c.ballot(&token, id, after, limit)),
                Some("ballot"),
            ),
        })
        .await
}
