//! Caller-only catalogue reads. These labels confer no inventory or rules support.
use super::*;
use crate::catalogue::{CardNameLookup, CatalogueLookup, PrintingFilter};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CardQuery {
    #[serde(default)]
    query: String,
    #[serde(default)]
    exact: bool,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct NamePrintingQuery {
    name: String,
    set_code: Option<String>,
    collector_number: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}
fn projection<T: Serialize>(result: Result<ApiResponse<T>, ActorError>) -> Response {
    match result {
        Ok(ApiResponse::Success { data }) => success(data),
        Ok(ApiResponse::Fail { .. }) => fail(StatusCode::CONFLICT, "account", "unavailable"),
        Ok(ApiResponse::Error { .. }) => unavailable(),
        Err(error) => actor_error(error),
    }
}
pub(super) async fn cards(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    let query = match Query::<CardQuery>::try_from_uri(request.uri()) {
        Ok(Query(query)) => query,
        _ => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if query.query.chars().count() > 1024
        || query.query.contains('\0')
        || !(1..=100).contains(&limit)
        || query.after.is_some_and(|id| id.is_nil())
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let cache_key = format!(
        "cards:{}:{}:{:?}:{limit}",
        query.query.trim().to_lowercase(),
        query.exact,
        query.after
    );
    let cache = state.read_cache.clone();
    if cache.cached_account_id(&token).is_some()
        && let Some(cached) = cache.get_shared_json(&cache_key)
    {
        return (StatusCode::OK, Json(ApiResponse::Success { data: cached })).into_response();
    }
    let lobby_permit = match cache.acquire_lobby_read_permit().await {
        Ok(permit) => permit,
        Err(()) => return unavailable(),
    };
    state
        .blocking(move |config| {
            let _lobby_permit = lobby_permit;
            if let Some(cached) = cache.get_shared_json(&cache_key) {
                if let Err(resp) = cache.verify_active_caller(config, &token) {
                    return resp;
                }
                return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                    .into_response();
            }
            let result = config.actor().and_then(|client| {
                client.cards(&token, &query.query, query.exact, query.after, limit)
            });
            if let Ok(ApiResponse::Success { ref data }) = result
                && !data
                    .items
                    .iter()
                    .any(|c| c.oracle_ref.starts_with("custom:"))
                && let Ok(value) = serde_json::to_value(data)
            {
                cache.put_shared_json(cache_key, value, Duration::from_secs(300));
            }
            projection(result)
        })
        .await
}
pub(super) async fn resolve_names(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let input: CardNameLookup = match to_bytes(request.into_body(), 65536)
        .await
        .ok()
        .and_then(|bytes| parse_object(&bytes).ok())
    {
        Some(input) => input,
        None => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if input.validate().is_err() {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .blocking(move |config| {
            projection(
                config
                    .actor()
                    .and_then(|client| client.resolve_card_names(&token, &input)),
            )
        })
        .await
}

pub(super) async fn printings(
    State(state): State<ApiState>,
    definition: IdentifierPath,
    request: Request,
) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    let definition = match identifier(definition) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "definition", "invalid"),
    };
    let query = match Query::<PageQuery>::try_from_uri(request.uri()) {
        Ok(Query(query)) => query,
        _ => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) || query.after.is_some_and(|id| id.is_nil()) {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let cache_key = format!("printings:def:{definition}:{:?}:{limit}", query.after);
    let cache = state.read_cache.clone();
    if cache.cached_account_id(&token).is_some()
        && let Some(cached) = cache.get_shared_json(&cache_key)
    {
        return (StatusCode::OK, Json(ApiResponse::Success { data: cached })).into_response();
    }
    let lobby_permit = match cache.acquire_lobby_read_permit().await {
        Ok(permit) => permit,
        Err(()) => return unavailable(),
    };
    state
        .blocking(move |config| {
            let _lobby_permit = lobby_permit;
            if let Some(cached) = cache.get_shared_json(&cache_key) {
                if let Err(resp) = cache.verify_active_caller(config, &token) {
                    return resp;
                }
                return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                    .into_response();
            }
            let result = config.actor().and_then(|client| {
                client.printings(
                    &token,
                    &PrintingFilter {
                        definition: Some(definition),
                        name: None,
                        set_code: None,
                        collector: None,
                    },
                    query.after,
                    limit,
                )
            });
            if let Ok(ApiResponse::Success { ref data }) = result
                && !data
                    .items
                    .iter()
                    .any(|p| p.external_printing_ref.starts_with("custom:"))
                && let Ok(value) = serde_json::to_value(data)
            {
                cache.put_shared_json(cache_key, value, Duration::from_secs(300));
            }
            projection(result)
        })
        .await
}
pub(super) async fn named_printings(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    let query = match Query::<NamePrintingQuery>::try_from_uri(request.uri()) {
        Ok(Query(query)) => query,
        _ => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    let filter = PrintingFilter {
        definition: None,
        name: Some(&query.name),
        set_code: query.set_code.as_deref(),
        collector: query.collector_number.as_deref(),
    };
    if filter.validate().is_err()
        || !(1..=100).contains(&limit)
        || query.after.is_some_and(|id| id.is_nil())
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let cache_key = format!(
        "printings:name:{}:{:?}:{:?}:{:?}:{limit}",
        query.name.trim().to_lowercase(),
        query.set_code.as_deref().map(str::to_lowercase),
        query.collector_number.as_deref().map(str::to_lowercase),
        query.after
    );
    let cache = state.read_cache.clone();
    if cache.cached_account_id(&token).is_some()
        && let Some(cached) = cache.get_shared_json(&cache_key)
    {
        return (StatusCode::OK, Json(ApiResponse::Success { data: cached })).into_response();
    }
    let lobby_permit = match cache.acquire_lobby_read_permit().await {
        Ok(permit) => permit,
        Err(()) => return unavailable(),
    };
    state
        .blocking(move |config| {
            let _lobby_permit = lobby_permit;
            if let Some(cached) = cache.get_shared_json(&cache_key) {
                if let Err(resp) = cache.verify_active_caller(config, &token) {
                    return resp;
                }
                return (StatusCode::OK, Json(ApiResponse::Success { data: cached }))
                    .into_response();
            }
            let result = config.actor().and_then(|client| {
                client.printings(
                    &token,
                    &PrintingFilter {
                        definition: None,
                        name: Some(&query.name),
                        set_code: query.set_code.as_deref(),
                        collector: query.collector_number.as_deref(),
                    },
                    query.after,
                    limit,
                )
            });
            if let Ok(ApiResponse::Success { ref data }) = result
                && !data
                    .items
                    .iter()
                    .any(|p| p.external_printing_ref.starts_with("custom:"))
                && let Ok(value) = serde_json::to_value(data)
            {
                cache.put_shared_json(cache_key, value, Duration::from_secs(300));
            }
            projection(result)
        })
        .await
}
pub(super) async fn resolve(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let input: CatalogueLookup = match to_bytes(request.into_body(), 16384)
        .await
        .ok()
        .and_then(|bytes| parse_object(&bytes).ok())
    {
        Some(input) => input,
        None => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if input.validate().is_err() {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let read_cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            if read_cache.is_enabled() {
                let (mut card_hits, missing_defs) =
                    read_cache.get_catalogue_cards(&input.definition_ids);
                let (mut printing_hits, missing_printings) =
                    read_cache.get_catalogue_printings(&input.printing_ids);
                if missing_defs.is_empty() && missing_printings.is_empty() {
                    if let Err(resp) = read_cache.verify_active_caller(config, &token) {
                        return resp;
                    }
                    card_hits.sort_by_key(|(id, _)| *id);
                    printing_hits.sort_by_key(|(id, _)| *id);
                    return success(crate::catalogue::CatalogueLabels {
                        cards: card_hits.into_iter().map(|(_, v)| v).collect(),
                        printings: printing_hits.into_iter().map(|(_, v)| v).collect(),
                    });
                }
                let miss_lookup = CatalogueLookup {
                    definition_ids: missing_defs,
                    printing_ids: missing_printings,
                };
                let result = config
                    .actor()
                    .and_then(|client| client.catalogue(&token, &miss_lookup));
                let fetched = match result {
                    Ok(ApiResponse::Success { data }) => data,
                    other => return projection(other),
                };
                let cacheable_cards: Vec<_> = fetched
                    .cards
                    .iter()
                    .filter(|card| !card.oracle_ref.starts_with("custom:"))
                    .map(|card| (card.id, card.clone()))
                    .collect();
                let cacheable_printings: Vec<_> = fetched
                    .printings
                    .iter()
                    .filter(|printing| !printing.external_printing_ref.starts_with("custom:"))
                    .map(|printing| (printing.id, printing.clone()))
                    .collect();
                read_cache.put_catalogue_cards(&cacheable_cards);
                read_cache.put_catalogue_printings(&cacheable_printings);
                if card_hits.is_empty() && printing_hits.is_empty() {
                    return success(fetched);
                }
                card_hits.extend(fetched.cards.into_iter().map(|card| (card.id, card)));
                card_hits.sort_by_key(|(id, _)| *id);
                printing_hits.extend(
                    fetched
                        .printings
                        .into_iter()
                        .map(|printing| (printing.id, printing)),
                );
                printing_hits.sort_by_key(|(id, _)| *id);
                return success(crate::catalogue::CatalogueLabels {
                    cards: card_hits.into_iter().map(|(_, v)| v).collect(),
                    printings: printing_hits.into_iter().map(|(_, v)| v).collect(),
                });
            }
            projection(
                config
                    .actor()
                    .and_then(|client| client.catalogue(&token, &input)),
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetQuery {
    #[serde(default)]
    query: String,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}
pub(super) async fn sets(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return super::command_routes::private(actor_error(error)),
    };
    let query = match Query::<SetQuery>::try_from_uri(request.uri()) {
        Ok(Query(query)) => query,
        _ => {
            return super::command_routes::private(fail(
                StatusCode::BAD_REQUEST,
                "query",
                "invalid",
            ));
        }
    };
    let limit = query.limit.unwrap_or(40);
    if query.query.chars().count() > 1024
        || query.query.contains('\0')
        || !(1..=100).contains(&limit)
        || query.after.is_some_and(|id| id.is_nil())
    {
        return super::command_routes::private(fail(StatusCode::BAD_REQUEST, "query", "invalid"));
    }
    let cache_key = format!(
        "sets:{}:{:?}:{limit}",
        query.query.trim().to_lowercase(),
        query.after
    );
    let cache = state.read_cache.clone();
    if cache.cached_account_id(&token).is_some()
        && let Some(cached) = cache.get_shared_json(&cache_key)
    {
        return super::command_routes::private(
            (StatusCode::OK, Json(ApiResponse::Success { data: cached })).into_response(),
        );
    }
    let lobby_permit = match cache.acquire_lobby_read_permit().await {
        Ok(permit) => permit,
        Err(()) => return super::command_routes::private(unavailable()),
    };
    state
        .blocking(move |config| {
            let _lobby_permit = lobby_permit;
            if let Some(cached) = cache.get_shared_json(&cache_key) {
                if let Err(resp) = cache.verify_active_caller(config, &token) {
                    return super::command_routes::private(resp);
                }
                return super::command_routes::private(
                    (StatusCode::OK, Json(ApiResponse::Success { data: cached })).into_response(),
                );
            }
            let result = config
                .actor()
                .and_then(|client| client.sets(&token, &query.query, query.after, limit));
            if let Ok(ApiResponse::Success { ref data }) = result
                && let Ok(value) = serde_json::to_value(data)
            {
                cache.put_shared_json(cache_key, value, Duration::from_secs(300));
            }
            super::command_routes::private(projection(result))
        })
        .await
}
