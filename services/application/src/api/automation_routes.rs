//! Public Crucible schedule and authenticated manifest and calendar reads.
//! The public endpoint never calls the account-specific calendar RPC.
use super::*;
use chrono::DateTime;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CalendarQuery {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    until: Option<String>,
}

fn relay_authenticated_rpc(result: Result<ApiResponse<Value>, ActorError>) -> Response {
    match result {
        Ok(ApiResponse::Success { data }) => {
            (StatusCode::OK, Json(ApiResponse::Success { data })).into_response()
        }
        Ok(ApiResponse::Fail { data }) => {
            if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") {
                return fail(StatusCode::UNAUTHORIZED, "session", "unauthorized");
            }
            if data.len() == 1 && data.get("account").is_some_and(|v| v == "unavailable") {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<Value>::Fail { data }),
            )
                .into_response()
        }
        Ok(ApiResponse::Error { .. }) => unavailable(),
        Err(error) => actor_error(error),
    }
}

fn crucible_manifest_response(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(ApiResponse::Success { data })).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=60"),
    );
    response
}

/// `GET /v1/formats/crucible`: public unauthenticated Crucible format manifest.
/// Served from a bounded in-process cache (60s fresh TTL, 10m stale-on-error fallback,
/// single-flight refresh) with `Cache-Control: public, max-age=60`.
pub(super) async fn crucible_manifest(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if let shared_read_cache::CrucibleManifestLookup::Fresh(cached) =
        state.read_cache.lookup_crucible_manifest()
    {
        return crucible_manifest_response(cached);
    }

    let config = state.config.clone();
    let cache = state.read_cache.clone();
    let Ok(data) = tokio::task::spawn_blocking(move || {
        let fill_lock = cache.crucible_manifest_fill_lock();
        let _fill_guard = fill_lock.lock();
        let stale = match cache.lookup_crucible_manifest() {
            shared_read_cache::CrucibleManifestLookup::Fresh(cached) => return cached,
            shared_read_cache::CrucibleManifestLookup::Stale(stale) => Some(stale),
            shared_read_cache::CrucibleManifestLookup::Miss => None,
        };

        let fetched = config
            .backend_config()
            .map_err(|err| format!("backend_config_unavailable:{err}"))
            .and_then(|cfg| {
                BackendClient::new(cfg, "spellwake-crucible-manifest", Duration::from_secs(5))
                    .map_err(|err| format!("backend_client_init_failed:{err}"))
            })
            .and_then(|client| crate::crucible_format::fetch_public_manifest_json(&client));

        match fetched {
            Ok(data) => {
                cache.put_crucible_manifest(data.clone());
                data
            }
            Err(err) => {
                tracing::warn!(
                    %err,
                    serving_stale = stale.is_some(),
                    "crucible manifest refresh failed"
                );
                stale.unwrap_or_else(|| crate::crucible_format::public_manifest_json(None))
            }
        }
    })
    .await
    else {
        return unavailable();
    };
    crucible_manifest_response(data)
}

/// `GET /v1/formats/canadian-highlander/points`: latest synced CanLander points manifest.
pub(super) async fn canlander_points(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(t) => t,
        Err(e) => return actor_error(e),
    };
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let cache_key = "canlander-points";
            if let Some(cached) = cache.get_shared_json(cache_key) {
                if let Err(resp) = cache.verify_active_caller(config, &token) {
                    return resp;
                }
                return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                    .into_response();
            }
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc(&token, "read_active_canlander_points", &json!({}))
            });
            if let Ok(ApiResponse::Success { ref data }) = result {
                cache.put_shared_json(cache_key.to_owned(), data.clone(), Duration::from_secs(300));
            }
            relay_authenticated_rpc(result)
        })
        .await
}

/// `GET /v1/formats/commander/brackets-manifest`: latest synced Commander Brackets manifest.
pub(super) async fn commander_brackets_manifest(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    let token = match bearer(request.headers()) {
        Ok(t) => t,
        Err(e) => return actor_error(e),
    };
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let cache_key = "commander-brackets-manifest";
            if let Some(cached) = cache.get_shared_json(cache_key) {
                if let Err(resp) = cache.verify_active_caller(config, &token) {
                    return resp;
                }
                return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                    .into_response();
            }
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc(&token, "read_active_commander_bracket_manifest", &json!({}))
            });
            if let Ok(ApiResponse::Success { ref data }) = result {
                cache.put_shared_json(cache_key.to_owned(), data.clone(), Duration::from_secs(300));
            }
            relay_authenticated_rpc(result)
        })
        .await
}

/// `GET /v1/events/calendar`: upcoming materialized Collection Play event calendar occurrences.
pub(super) async fn event_calendar(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(t) => t,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<CalendarQuery>::try_from_uri(request.uri()) {
        Ok(Query(q)) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let validate_ts = |raw: Option<String>| -> Result<Option<String>, ()> {
        match raw {
            None => Ok(None),
            Some(s) => {
                let parsed = DateTime::parse_from_rfc3339(s.trim()).map_err(|_| ())?;
                Ok(Some(parsed.to_rfc3339()))
            }
        }
    };
    let from = match validate_ts(query.from) {
        Ok(v) => v,
        Err(()) => return fail(StatusCode::BAD_REQUEST, "from", "invalid"),
    };
    let until = match validate_ts(query.until) {
        Ok(v) => v,
        Err(()) => return fail(StatusCode::BAD_REQUEST, "until", "invalid"),
    };
    state
        .blocking(move |config| {
            relay_authenticated_rpc(config.actor().and_then(|c| {
                c.authenticated_rpc(
                    &token,
                    "read_collection_event_calendar",
                    &json!({
                        "p_from": from,
                        "p_until": until,
                    }),
                )
            }))
        })
        .await
}
