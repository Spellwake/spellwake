//! HTTP routes exposing the newer SQL/Rust backend feature systems:
//! sealed product catalog, Commander deck bracket badges, commit-reveal entropy
//! proofs, Collection event calendar, blind Limited pod rosters, Limited/Swiss
//! enrollment & hold cancellation, delayed spectator stream window, account
//! trophies, partial-lot listing purchases, and marketplace buy orders.
use super::*;
use crate::actor::RequestActor;
use base64::Engine as _;
use sha2::{Digest, Sha256};

fn relay_rpc_value(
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
                    data.get(*key).is_some_and(|v| {
                        v == "unavailable"
                            || v == "not_assessed"
                            || v == "commitment unavailable"
                            || v == "limited event not found"
                    })
                })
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
fn service_backend(config: &ApiConfig) -> Result<BackendClient, Response> {
    BackendConfig::new(&config.base, &config.secret_key)
        .and_then(|cfg| BackendClient::new(cfg, "spellwake-features", Duration::from_secs(30)))
        .map_err(|_| unavailable())
}

#[allow(
    clippy::result_large_err,
    reason = "Return the existing Axum rejection directly so route handlers preserve its response."
)]
fn resolve_actor(config: &ApiConfig, token: &str) -> Result<RequestActor, Response> {
    config
        .actor()
        .and_then(|client| client.resolve(token))
        .map_err(actor_error)
}

fn call_service_rpc(
    config: &ApiConfig,
    function: &str,
    params: &Value,
    not_found_keys: &[&str],
    success_status: StatusCode,
) -> Response {
    let backend = match service_backend(config) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let outcome: Result<ApiResponse<Value>, _> = backend.rpc(function, params);
    match outcome {
        Ok(api_resp) => relay_rpc_value(Ok(api_resp), not_found_keys, success_status),
        Err(_) => unavailable(),
    }
}

#[allow(
    clippy::result_large_err,
    reason = "Return the existing Axum rejection directly so route handlers preserve its response."
)]
async fn parse_json_body<T: serde::de::DeserializeOwned>(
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

fn is_positive_integer_string(value: &str) -> bool {
    let bytes = value.as_bytes();
    (1..=78).contains(&bytes.len())
        && (b'1'..=b'9').contains(&bytes[0])
        && bytes.iter().all(u8::is_ascii_digit)
}

// ---------------------------------------------------------------------------
// 1. Sealed Product Full-Coverage Catalog
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SealedCatalogQuery {
    set_code: Option<String>,
    product_line: Option<String>,
}

pub(super) async fn sealed_product_catalog(
    State(state): State<ApiState>,
    query: Result<Query<SealedCatalogQuery>, axum::extract::rejection::QueryRejection>,
    request: Request,
) -> Response {
    let Query(query) = match query {
        Ok(q) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    if query
        .set_code
        .as_ref()
        .is_some_and(|s| s.len() > 16 || s.contains('\0'))
        || query
            .product_line
            .as_ref()
            .is_some_and(|s| s.len() > 48 || s.contains('\0'))
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc_value(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_sealed_product_catalog",
                        &json!({
                            "p_set_code": query.set_code,
                            "p_product_line": query.product_line,
                        }),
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
pub(super) struct SupplyShopQuery {
    set_code: Option<String>,
}

pub(super) async fn set_supply_shop(
    State(state): State<ApiState>,
    query: Result<Query<SupplyShopQuery>, axum::extract::rejection::QueryRejection>,
    request: Request,
) -> Response {
    let Query(query) = match query {
        Ok(q) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    if query
        .set_code
        .as_ref()
        .is_some_and(|s| s.len() > 16 || s.contains('\0'))
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc_value(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_set_supply_shop",
                        &json!({
                            "p_set_code": query.set_code,
                        }),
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
pub(super) struct SealedProductQuoteQuery {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pool_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    sealed_product_id: Uuid,
    quantity: i32,
}

pub(super) async fn sealed_product_quote(
    State(state): State<ApiState>,
    query: Result<Query<SealedProductQuoteQuery>, axum::extract::rejection::QueryRejection>,
    request: Request,
) -> Response {
    let Query(query) = match query {
        Ok(q) => q,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    if query.pool_id.is_nil()
        || query.sealed_product_id.is_nil()
        || query.quantity <= 0
        || query.quantity > 1000
    {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc_value(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_sealed_product_quote",
                        &json!({
                            "p_pool_id": query.pool_id,
                            "p_sealed_product_id": query.sealed_product_id,
                            "p_quantity": query.quantity,
                        }),
                    )
                }),
                &["pool", "product"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BuySealedProductBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pool_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    sealed_product_id: Uuid,
    quantity: i32,
    max_total_coins: String,
}

impl BuySealedProductBody {
    fn invalid(&self) -> bool {
        self.request_id.is_nil()
            || self.pool_id.is_nil()
            || self.sealed_product_id.is_nil()
            || self.quantity <= 0
            || self.quantity > 1000
            || self.max_total_coins.is_empty()
            || self.max_total_coins.len() > 78
            || !self.max_total_coins.bytes().all(|b| b.is_ascii_digit())
    }
}

pub(super) async fn sealed_purchase_receipt(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    let (token, body) = match parse_json_body::<BuySealedProductBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if body.invalid() {
        return fail(StatusCode::BAD_REQUEST, "body", "invalid");
    }
    state.blocking(move |config| {
        let actor = match resolve_actor(config, &token) {
            Ok(actor) if actor.account().is_some() => actor,
            Ok(_) => return fail(StatusCode::CONFLICT, "account", "unavailable"),
            Err(response) => return response,
        };
        call_service_rpc(config, "read_sealed_purchase_receipt", &json!({
            "p_subject": actor.subject(), "p_session": actor.session(), "p_request": body.request_id,
            "p_pool_id": body.pool_id, "p_sealed_product_id": body.sealed_product_id,
            "p_quantity": body.quantity, "p_max_total_coins": body.max_total_coins,
        }), &[], StatusCode::OK)
    }).await
}

pub(super) async fn buy_sealed_product(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    let (token, body) = match parse_json_body::<BuySealedProductBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if body.invalid() {
        return fail(StatusCode::BAD_REQUEST, "body", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let actor_id = match actor.account() {
                Some(id) if actor.state() == crate::actor::ActorState::Active => id,
                _ => return fail(StatusCode::CONFLICT, "account", "unavailable"),
            };
            call_service_rpc(
                config,
                "buy_sealed_product",
                &json!({
                    "p_actor": actor_id,
                    "p_pool_id": body.pool_id,
                    "p_sealed_product_id": body.sealed_product_id,
                    "p_quantity": body.quantity,
                    "p_max_total_coins": body.max_total_coins,
                    "p_request": body.request_id,
                }),
                &["pool", "product"],
                StatusCode::OK,
            )
        })
        .await
}

// ---------------------------------------------------------------------------
// 2. Commander Deck Bracket Badge
// ---------------------------------------------------------------------------
pub(super) async fn deck_bracket_badge(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let revision = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "revision", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc_value(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_deck_bracket_badge",
                        &json!({ "p_deck_revision": revision }),
                    )
                }),
                &["bracket"],
                StatusCode::OK,
            )
        })
        .await
}

// ---------------------------------------------------------------------------
// 3. Commit-Reveal Shuffle & Opening D20 Entropy Proofs
// ---------------------------------------------------------------------------
pub(super) async fn game_entropy_commitment(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let game = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "game", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            call_service_rpc(
                config,
                "read_game_entropy_commitment",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_game": game,
                }),
                &["game"],
                StatusCode::OK,
            )
        })
        .await
}

pub(super) async fn game_entropy_reveal(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let game = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "game", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            call_service_rpc(
                config,
                "read_match_entropy_reveal",
                &json!({
                    "p_subject": actor.subject(),
                    "p_session": actor.session(),
                    "p_game": game,
                }),
                &["game"],
                StatusCode::OK,
            )
        })
        .await
}

// ---------------------------------------------------------------------------
// 4. Blind Limited Pods, Swiss & Trophies
// ---------------------------------------------------------------------------
pub(super) async fn limited_pod_roster(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let event = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc_value(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_limited_pod_roster",
                        &json!({ "p_event": event }),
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
struct RequestIdOnlyBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

pub(super) async fn enroll_limited_event(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let event = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "event", "invalid"),
    };
    let (token, input) = match parse_json_body::<RequestIdOnlyBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "enroll_limited_event",
                &json!({
                    "p_actor": account_id,
                    "p_event": event,
                    "p_request": input.request_id,
                }),
                &["event"],
                StatusCode::CREATED,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RegisterSwissBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    deck_revision_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

pub(super) async fn register_swiss_tournament(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let tournament = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "tournament", "invalid"),
    };
    let (token, input) = match parse_json_body::<RegisterSwissBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.deck_revision_id.is_nil() || input.request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "register_swiss_tournament",
                &json!({
                    "p_actor": account_id,
                    "p_tournament": tournament,
                    "p_deck_revision": input.deck_revision_id,
                    "p_request": input.request_id,
                }),
                &["tournament"],
                StatusCode::CREATED,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CancelEventHoldBody {
    kind: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    target_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

pub(super) async fn cancel_event_entry_hold(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    let (token, input) = match parse_json_body::<CancelEventHoldBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.target_id.is_nil() || input.request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    if !matches!(
        input.kind.as_str(),
        "limited_enrollment" | "swiss_registration"
    ) {
        return fail(StatusCode::BAD_REQUEST, "kind", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "cancel_event_entry_hold",
                &json!({
                    "p_actor": account_id,
                    "p_kind": input.kind,
                    "p_target": input.target_id,
                    "p_request": input.request_id,
                }),
                &["enrollment", "registration"],
                StatusCode::OK,
            )
        })
        .await
}

pub(super) async fn account_trophies(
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
    state
        .blocking(move |config| {
            relay_rpc_value(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_account_trophies",
                        &json!({ "p_account": player }),
                    )
                }),
                &[],
                StatusCode::OK,
            )
        })
        .await
}

// ---------------------------------------------------------------------------
// 5. Anti-Snipe Delayed Spectator Stream Window
// ---------------------------------------------------------------------------
pub(super) async fn spectator_stream_window(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let match_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "match", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            relay_rpc_value(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "read_spectator_stream_window",
                        &json!({ "p_match": match_id }),
                    )
                }),
                &["match"],
                StatusCode::OK,
            )
        })
        .await
}

// ---------------------------------------------------------------------------
// 6. Marketplace Partial-Lot Fills & Buy Orders
// ---------------------------------------------------------------------------
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BuyListingPartialBody {
    quantity: String,
    expected_revision: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

pub(super) async fn buy_listing_partial(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let listing = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "listing", "invalid"),
    };
    let (token, input) = match parse_json_body::<BuyListingPartialBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.request_id.is_nil()
        || !is_positive_integer_string(&input.quantity)
        || !is_positive_integer_string(&input.expected_revision)
    {
        return fail(StatusCode::BAD_REQUEST, "order", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "buy_listing_partial",
                &json!({
                    "p_actor": account_id,
                    "p_listing": listing,
                    "p_quantity": input.quantity,
                    "p_revision": input.expected_revision,
                    "p_request": input.request_id,
                }),
                &["listing"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlaceBuyOrderByAssetBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    asset_id: Uuid,
    quantity: String,
    unit_price_coins: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlaceBuyOrderByPrintingBody {
    external_printing_ref: String,
    finish: String,
    quantity: String,
    unit_price_coins: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PlaceBuyOrderBody {
    ByAsset(PlaceBuyOrderByAssetBody),
    ByPrinting(PlaceBuyOrderByPrintingBody),
}

pub(super) async fn list_buy_orders(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "read_market_buy_orders",
                &json!({ "p_actor": account_id }),
                &[],
                StatusCode::OK,
            )
        })
        .await
}

pub(super) async fn place_buy_order(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input) = match parse_json_body::<PlaceBuyOrderBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let (asset_id, external_printing_ref, finish, quantity, unit_price_coins, request_id) =
        match input {
            PlaceBuyOrderBody::ByAsset(body) => (
                Some(body.asset_id),
                None,
                None,
                body.quantity,
                body.unit_price_coins,
                body.request_id,
            ),
            PlaceBuyOrderBody::ByPrinting(body) => (
                None,
                Some(body.external_printing_ref),
                Some(body.finish),
                body.quantity,
                body.unit_price_coins,
                body.request_id,
            ),
        };
    let valid_target = match (
        asset_id,
        external_printing_ref.as_deref(),
        finish.as_deref(),
    ) {
        (Some(id), None, None) => !id.is_nil(),
        (None, Some(r), Some(f)) => {
            !r.is_empty()
                && r.len() <= 128
                && r.bytes().all(|b| b.is_ascii_graphic())
                && matches!(f, "nonfoil" | "foil" | "etched")
        }
        _ => false,
    };
    if !valid_target
        || request_id.is_nil()
        || !is_positive_integer_string(&quantity)
        || !is_positive_integer_string(&unit_price_coins)
    {
        return fail(StatusCode::BAD_REQUEST, "order", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let resolved_asset_id = if let Some(id) = asset_id {
                id
            } else {
                let backend = match service_backend(config) {
                    Ok(b) => b,
                    Err(resp) => return resp,
                };
                let outcome: Result<ApiResponse<Value>, _> = backend.rpc(
                    "resolve_or_ensure_card_asset",
                    &json!({
                        "p_external_printing_ref": external_printing_ref,
                        "p_finish": finish,
                    }),
                );
                match outcome {
                    Ok(ApiResponse::Success { data }) => {
                        match data
                            .get("assetId")
                            .and_then(Value::as_str)
                            .and_then(|s| Uuid::parse_str(s).ok())
                        {
                            Some(id) if !id.is_nil() => id,
                            _ => return unavailable(),
                        }
                    }
                    Ok(ApiResponse::Fail { data }) => {
                        return relay_rpc_value(
                            Ok(ApiResponse::Fail { data }),
                            &["asset"],
                            StatusCode::OK,
                        );
                    }
                    Ok(ApiResponse::Error { .. }) | Err(_) => return unavailable(),
                }
            };
            call_service_rpc(
                config,
                "place_buy_order",
                &json!({
                    "p_actor": account_id,
                    "p_asset": resolved_asset_id,
                    "p_quantity": quantity,
                    "p_unit_price": unit_price_coins,
                    "p_request": request_id,
                }),
                &[],
                StatusCode::CREATED,
            )
        })
        .await
}

pub(super) async fn cancel_buy_order(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let order = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "order", "invalid"),
    };
    let (token, input) = match parse_json_body::<RequestIdOnlyBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "cancel_buy_order",
                &json!({
                    "p_actor": account_id,
                    "p_order": order,
                    "p_request": input.request_id,
                }),
                &["order"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FillBuyOrderBody {
    quantity: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

pub(super) async fn fill_buy_order(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let order = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "order", "invalid"),
    };
    let (token, input) = match parse_json_body::<FillBuyOrderBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.request_id.is_nil() || !is_positive_integer_string(&input.quantity) {
        return fail(StatusCode::BAD_REQUEST, "order", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "fill_buy_order",
                &json!({
                    "p_actor": account_id,
                    "p_order": order,
                    "p_quantity": input.quantity,
                    "p_request": input.request_id,
                }),
                &["order"],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartMilestoneBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    offer_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AbandonMilestoneBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
}

/// `GET /v1/league/milestones`: sync active milestones, drain pending Collection Play
/// activity, ensure today's 3 daily offers, and return the caller's milestone state.
pub(super) async fn read_league_milestones(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    state
        .blocking(move |config| {
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc(&token, "sync_and_read_my_milestones", &json!({}))
            });
            match result {
                Ok(ApiResponse::Success { data }) => {
                    (StatusCode::OK, Json(ApiResponse::Success { data })).into_response()
                }
                Ok(ApiResponse::Fail { data }) => {
                    if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") {
                        return fail(StatusCode::UNAUTHORIZED, "session", "unauthorized");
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
        })
        .await
}

/// `POST /v1/league/milestones/start`: start one of today's server-rolled daily
/// offers, debiting its canonical buy-in atomically from the caller's coin wallet.
pub(super) async fn start_milestone_questline(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    let (token, input) = match parse_json_body::<StartMilestoneBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.offer_id.is_nil() || input.request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "milestone", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "start_milestone_questline",
                &json!({
                    "p_actor": account_id,
                    "p_offer_id": input.offer_id,
                    "p_request": input.request_id,
                }),
                &["milestone", "offer"],
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/league/milestones/{milestone}/abandon`: abandon an active milestone
/// track while preserving any already-earned step payouts.
pub(super) async fn abandon_milestone_questline(
    State(state): State<ApiState>,
    Path(milestone_id): Path<String>,
    request: Request,
) -> Response {
    let Ok(milestone_uuid) = Uuid::parse_str(milestone_id.trim()) else {
        return fail(StatusCode::BAD_REQUEST, "milestone", "invalid");
    };
    let (token, input) = match parse_json_body::<AbandonMilestoneBody>(request, 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if input.request_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "milestone", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            call_service_rpc(
                config,
                "abandon_milestone_questline",
                &json!({
                    "p_actor": account_id,
                    "p_milestone_id": milestone_uuid,
                    "p_request": input.request_id,
                }),
                &["milestone"],
                StatusCode::OK,
            )
        })
        .await
}

// ---------------------------------------------------------------------------
// Sealed Product Cached 2D Still Thumbnails
// ---------------------------------------------------------------------------

/// Maximum decoded binary size for a cached 240x240 sealed product still (256 KiB).
const MAX_SEALED_STILL_BYTES: usize = 256 * 1024;
/// Maximum JSON request body size for uploading a base64-encoded still (384 KiB).
const MAX_SEALED_STILL_BODY_BYTES: usize = 384 * 1024;
/// Minimum and maximum allowed pixel dimensions for cached sealed product stills.
const MIN_SEALED_STILL_DIM: u32 = 64;
const MAX_SEALED_STILL_DIM: u32 = 512;
/// Shared public cache header for sealed product stills (revalidates cleanly via ETag).
const PUBLIC_STILL_CACHE: &str = "public, max-age=86400, stale-while-revalidate=604800";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SealedStillRow {
    mime_type: String,
    art_sha256: String,
    art_base64: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PutSealedStillBody {
    mime_type: String,
    image_base64: String,
}

struct ValidatedSealedStill {
    mime_type: String,
    image_base64: String,
    image_sha256: String,
    bytes: Vec<u8>,
}

fn is_valid_still_key(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn hex_lower_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 {
        return None;
    }
    if bytes[0..8] != [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return None;
    }
    if &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((width, height))
}

fn parse_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 25 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    match &bytes[12..16] {
        b"VP8X" => {
            if bytes.len() < 30 {
                return None;
            }
            let width = 1
                + (u32::from(bytes[24])
                    | (u32::from(bytes[25]) << 8)
                    | (u32::from(bytes[26]) << 16));
            let height = 1
                + (u32::from(bytes[27])
                    | (u32::from(bytes[28]) << 8)
                    | (u32::from(bytes[29]) << 16));
            Some((width, height))
        }
        b"VP8 " => {
            if bytes.len() < 30 || bytes[23..26] != [0x9D, 0x01, 0x2A] {
                return None;
            }
            let width = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF);
            let height = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF);
            Some((width, height))
        }
        b"VP8L" => {
            if bytes.len() < 25 || bytes[20] != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let width = (bits & 0x3FFF) + 1;
            let height = ((bits >> 14) & 0x3FFF) + 1;
            Some((width, height))
        }
        _ => None,
    }
}

fn validate_sealed_still_payload(
    input: &PutSealedStillBody,
) -> Result<ValidatedSealedStill, &'static str> {
    let mime = input.mime_type.as_str();
    if !matches!(mime, "image/webp" | "image/png") {
        return Err("still must be image/webp or image/png");
    }
    let cleaned: String = input
        .image_base64
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() || cleaned.len() > ((MAX_SEALED_STILL_BYTES * 4) / 3 + 16) {
        return Err("still payload empty or exceeds 256 KiB limit");
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&cleaned)
        .map_err(|_| "still base64 invalid")?;
    if bytes.is_empty() || bytes.len() > MAX_SEALED_STILL_BYTES {
        return Err("still decoded size exceeds 256 KiB limit");
    }
    let dims = match mime {
        "image/png" => parse_png_dimensions(&bytes),
        "image/webp" => parse_webp_dimensions(&bytes),
        _ => None,
    };
    let Some((width, height)) = dims else {
        return Err("still binary header does not match declared mime type");
    };
    if !(MIN_SEALED_STILL_DIM..=MAX_SEALED_STILL_DIM).contains(&width)
        || !(MIN_SEALED_STILL_DIM..=MAX_SEALED_STILL_DIM).contains(&height)
    {
        return Err("still pixel dimensions out of allowed range");
    }
    Ok(ValidatedSealedStill {
        mime_type: mime.to_owned(),
        image_base64: cleaned,
        image_sha256: hex_lower_sha256(&bytes),
        bytes,
    })
}

fn etag_matches(if_none_match: Option<&str>, sha256: &str) -> bool {
    let Some(header_val) = if_none_match else {
        return false;
    };
    let expected = format!("\"{sha256}\"");
    header_val.split(',').any(|token| {
        let trimmed = token.trim();
        let unweak = trimmed.strip_prefix("W/").unwrap_or(trimmed);
        trimmed == "*" || unweak == expected
    })
}

fn build_still_response(still: &super::CachedSealedStill, if_none_match: Option<&str>) -> Response {
    let etag_value = HeaderValue::from_str(&format!("\"{}\"", still.sha256)).ok();
    if etag_matches(if_none_match, &still.sha256) {
        let mut resp = StatusCode::NOT_MODIFIED.into_response();
        let headers = resp.headers_mut();
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static(PUBLIC_STILL_CACHE),
        );
        if let Some(etag) = etag_value {
            headers.insert(header::ETAG, etag);
        }
        return resp;
    }
    let Ok(content_type) = HeaderValue::from_str(&still.mime_type) else {
        return unavailable();
    };
    let mut resp = (StatusCode::OK, still.bytes.clone()).into_response();
    let headers = resp.headers_mut();
    headers.insert(header::CONTENT_TYPE, content_type);
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(PUBLIC_STILL_CACHE),
    );
    if let Some(etag) = etag_value {
        headers.insert(header::ETAG, etag);
    }
    resp
}

/// `GET /v1/sealed/stills/{still_key}`: return a cached 2D WebP/PNG still for a
/// canonical sealed product SKU with ETag revalidation and in-memory LRU caching.
pub(super) async fn sealed_product_still_get(
    State(state): State<ApiState>,
    Path(still_key): Path<String>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if !is_valid_still_key(&still_key) {
        return fail(StatusCode::BAD_REQUEST, "still", "invalid");
    }
    let if_none_match = request
        .headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if let Some(cached) = state.sealed_stills.get(&still_key) {
        return build_still_response(&cached, if_none_match.as_deref());
    }
    let cache = state.sealed_stills.clone();
    state
        .blocking(move |config| {
            let backend = match service_backend(config) {
                Ok(b) => b,
                Err(resp) => return resp,
            };
            let result: Result<ApiResponse<SealedStillRow>, _> = backend.rpc(
                "read_sealed_product_still",
                &json!({ "p_still_key": still_key }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => {
                    if !matches!(data.mime_type.as_str(), "image/webp" | "image/png") {
                        return unavailable();
                    }
                    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(
                        data.art_base64
                            .chars()
                            .filter(|c| !c.is_ascii_whitespace())
                            .collect::<String>(),
                    ) else {
                        return unavailable();
                    };
                    let entry = super::CachedSealedStill {
                        mime_type: data.mime_type,
                        sha256: data.art_sha256,
                        bytes,
                    };
                    cache.insert(still_key, entry.clone());
                    build_still_response(&entry, if_none_match.as_deref())
                }
                Ok(ApiResponse::Fail { data })
                    if data.get("still").is_some_and(|v| v == "not_found") =>
                {
                    fail(StatusCode::NOT_FOUND, "still", "not_found")
                }
                Ok(ApiResponse::Fail { data }) => (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<Value>::Fail { data }),
                )
                    .into_response(),
                _ => unavailable(),
            }
        })
        .await
}

/// `PUT /v1/sealed/stills/{still_key}`: populate a missing server-side sealed
/// product still thumbnail (authenticated active accounts; first writer wins).
pub(super) async fn sealed_product_still_put(
    State(state): State<ApiState>,
    Path(still_key): Path<String>,
    request: Request,
) -> Response {
    if !is_valid_still_key(&still_key) {
        return fail(StatusCode::BAD_REQUEST, "still", "invalid");
    }
    let (token, input) =
        match parse_json_body::<PutSealedStillBody>(request, MAX_SEALED_STILL_BODY_BYTES).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
    let validated = match validate_sealed_still_payload(&input) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "still", "invalid"),
    };
    let cache = state.sealed_stills.clone();
    state
        .blocking(move |config| {
            let actor = match resolve_actor(config, &token) {
                Ok(a) => a,
                Err(resp) => return resp,
            };
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let backend = match service_backend(config) {
                Ok(b) => b,
                Err(resp) => return resp,
            };
            let result: Result<ApiResponse<Value>, _> = backend.rpc(
                "upsert_sealed_product_still",
                &json!({
                    "p_actor": account_id,
                    "p_still_key": still_key,
                    "p_mime_type": validated.mime_type,
                    "p_image_base64": validated.image_base64,
                    "p_image_sha256": validated.image_sha256,
                }),
            );
            match result {
                Ok(ApiResponse::Success { data }) => {
                    if data
                        .get("inserted")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        cache.insert(
                            still_key,
                            super::CachedSealedStill {
                                mime_type: validated.mime_type,
                                sha256: validated.image_sha256,
                                bytes: validated.bytes,
                            },
                        );
                    }
                    (StatusCode::OK, Json(ApiResponse::Success { data })).into_response()
                }
                Ok(ApiResponse::Fail { data }) => {
                    let status = if data.get("still").is_some_and(|v| v == "rate_limited") {
                        StatusCode::TOO_MANY_REQUESTS
                    } else if data.get("still").is_some_and(|v| v == "capacity_reached") {
                        StatusCode::INSUFFICIENT_STORAGE
                    } else {
                        StatusCode::BAD_REQUEST
                    };
                    (status, Json(ApiResponse::<Value>::Fail { data })).into_response()
                }
                _ => unavailable(),
            }
        })
        .await
}

#[cfg(test)]
mod sealed_still_tests {
    use super::*;

    fn make_webp_vp8x(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0u8; 30];
        bytes[0..4].copy_from_slice(b"RIFF");
        bytes[4..8].copy_from_slice(&22u32.to_le_bytes());
        bytes[8..12].copy_from_slice(b"WEBP");
        bytes[12..16].copy_from_slice(b"VP8X");
        bytes[16..20].copy_from_slice(&10u32.to_le_bytes());
        let w = width.saturating_sub(1);
        let h = height.saturating_sub(1);
        bytes[24] = (w & 0xFF) as u8;
        bytes[25] = ((w >> 8) & 0xFF) as u8;
        bytes[26] = ((w >> 16) & 0xFF) as u8;
        bytes[27] = (h & 0xFF) as u8;
        bytes[28] = ((h >> 8) & 0xFF) as u8;
        bytes[29] = ((h >> 16) & 0xFF) as u8;
        bytes
    }

    fn make_png_ihdr(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0u8; 24];
        bytes[0..8].copy_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
        bytes[8..12].copy_from_slice(&13u32.to_be_bytes());
        bytes[12..16].copy_from_slice(b"IHDR");
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        bytes
    }

    #[test]
    fn validates_still_keys_magic_bytes_and_dimensions() {
        assert!(is_valid_still_key(&"a".repeat(64)));
        assert!(!is_valid_still_key(&"A".repeat(64)));
        assert!(!is_valid_still_key("short"));

        let webp_req = PutSealedStillBody {
            mime_type: "image/webp".to_owned(),
            image_base64: base64::engine::general_purpose::STANDARD
                .encode(make_webp_vp8x(240, 240)),
        };
        let ok = validate_sealed_still_payload(&webp_req).expect("valid 240x240 webp passes");
        assert_eq!(ok.mime_type, "image/webp");
        assert_eq!(ok.image_sha256.len(), 64);

        let png_req = PutSealedStillBody {
            mime_type: "image/png".to_owned(),
            image_base64: base64::engine::general_purpose::STANDARD.encode(make_png_ihdr(240, 240)),
        };
        assert!(validate_sealed_still_payload(&png_req).is_ok());

        let tiny_req = PutSealedStillBody {
            mime_type: "image/webp".to_owned(),
            image_base64: base64::engine::general_purpose::STANDARD.encode(make_webp_vp8x(1, 1)),
        };
        assert!(validate_sealed_still_payload(&tiny_req).is_err());

        let bomb_req = PutSealedStillBody {
            mime_type: "image/png".to_owned(),
            image_base64: base64::engine::general_purpose::STANDARD
                .encode(make_png_ihdr(4096, 4096)),
        };
        assert!(validate_sealed_still_payload(&bomb_req).is_err());

        let mismatch = PutSealedStillBody {
            mime_type: "image/png".to_owned(),
            image_base64: webp_req.image_base64.clone(),
        };
        assert!(validate_sealed_still_payload(&mismatch).is_err());
    }
}
