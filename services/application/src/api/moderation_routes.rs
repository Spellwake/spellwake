//! Authenticated player-reporting, self-restriction/appeal, and staff moderation routes.
//!
//! Security boundary:
//! - Every route resolves the caller's live session via `ActorClient::resolve`.
//! - Player reports validate participation, human target identity, and message ownership
//!   server-side in PostgreSQL (`app.submit_player_report`).
//! - All `/v1/moderation/*` routes enforce `app.is_active_moderator` inside PostgreSQL
//!   and write tamper-resistant audit entries (`app.moderation_audit_log`).
//! - Never routes private reports or evidence through public bug reports or GitHub issues.
use super::*;
use axum::extract::Query;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SubmitReportBody {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    reported_account_id: Uuid,
    source_surface: String,
    reason: String,
    #[serde(default)]
    explanation: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    event_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    match_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    conversation_id: Option<Uuid>,
    #[serde(default)]
    message_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SubmitAppealBody {
    explanation: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AddNoteBody {
    body: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApplyDecisionBody {
    outcome: String,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    duration_minutes: Option<i32>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    resolution_note: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LiftRestrictionBody {
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DecideAppealBody {
    decision: String,
    #[serde(default)]
    review_note: Option<String>,
}

#[allow(
    clippy::result_large_err,
    reason = "Return the existing Axum rejection directly so route handlers preserve its response."
)]
fn resolve_actor_account(config: &ApiConfig, token: &str) -> Result<Uuid, Response> {
    let actor = config
        .actor()
        .and_then(|c| c.resolve(token))
        .map_err(actor_error)?;
    actor
        .account()
        .ok_or_else(|| fail(StatusCode::CONFLICT, "account", "unavailable"))
}

fn relay_moderation_rpc(
    result: Result<ApiResponse<Value>, crate::backend::BackendError>,
    success_status: StatusCode,
) -> Response {
    match result {
        Ok(ApiResponse::Success { data }) => {
            (success_status, Json(ApiResponse::Success { data })).into_response()
        }
        Ok(ApiResponse::Fail { data }) => {
            let status = if data.get("session").is_some_and(|v| v == "unauthorized") {
                StatusCode::UNAUTHORIZED
            } else if data.get("moderation").is_some_and(|v| v == "forbidden") {
                StatusCode::FORBIDDEN
            } else if data.values().any(|v| v == "not_found") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::CONFLICT
            };
            (status, Json(ApiResponse::<Value>::Fail { data })).into_response()
        }
        Ok(ApiResponse::Error { message, code, .. }) => {
            tracing::warn!(?code, %message, "moderation RPC error");
            unavailable()
        }
        Err(err) => {
            tracing::warn!(?err, "moderation backend call failed");
            unavailable()
        }
    }
}

#[allow(
    clippy::result_large_err,
    reason = "Return the existing Axum rejection directly so route handlers preserve its response."
)]
async fn parse_body<T: serde::de::DeserializeOwned>(
    request: Request,
    max_bytes: usize,
) -> Result<(String, T), Response> {
    if request.uri().query().is_some() {
        return Err(fail(StatusCode::BAD_REQUEST, "query", "unsupported"));
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return Err(actor_error(e)),
    };
    if !is_json_content_type(request.headers()) {
        return Err(fail(StatusCode::BAD_REQUEST, "body", "json_required"));
    }
    let bytes = match to_bytes(request.into_body(), max_bytes).await {
        Ok(b) => b,
        Err(_) => return Err(fail(StatusCode::PAYLOAD_TOO_LARGE, "body", "too_large")),
    };
    let parsed: T = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return Err(fail(StatusCode::BAD_REQUEST, "body", "invalid")),
    };
    Ok((token, parsed))
}

/// `POST /v1/reports`: submit a private player report.
pub(super) async fn submit_report(State(state): State<ApiState>, request: Request) -> Response {
    let (token, body): (String, SubmitReportBody) = match parse_body(request, 16 * 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if body.message_ids.len() > 10 {
        return fail(StatusCode::BAD_REQUEST, "messageIds", "too_many");
    }
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-player-reports") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "submit_player_report",
                    &json!({
                        "p_actor": actor_id,
                        "p_reported_account_id": body.reported_account_id,
                        "p_source_surface": body.source_surface,
                        "p_reason": body.reason,
                        "p_explanation": body.explanation,
                        "p_event_id": body.event_id,
                        "p_match_id": body.match_id,
                        "p_conversation_id": body.conversation_id,
                        "p_message_ids": body.message_ids,
                    }),
                ),
                StatusCode::CREATED,
            )
        })
        .await
}

/// `GET /v1/reports/mine`: read the caller's own submitted report receipts.
pub(super) async fn my_reports(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-player-reports") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc("read_my_player_reports", &json!({ "p_actor": actor_id })),
                StatusCode::OK,
            )
        })
        .await
}

/// `GET /v1/account/restrictions`: read active notices/restrictions & appeal status for self.
pub(super) async fn my_restrictions(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-player-restrictions") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "read_account_restrictions_for_player",
                    &json!({ "p_actor": actor_id }),
                ),
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/account/restrictions/{restriction}/appeal`: submit an appeal while restricted.
pub(super) async fn submit_appeal(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let restriction_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "restriction", "invalid"),
    };
    let (token, body): (String, SubmitAppealBody) = match parse_body(request, 8192).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-player-restrictions") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "submit_restriction_appeal",
                    &json!({
                        "p_actor": actor_id,
                        "p_restriction_id": restriction_id,
                        "p_explanation": body.explanation,
                    }),
                ),
                StatusCode::CREATED,
            )
        })
        .await
}

/// `GET /v1/moderation/me`: check whether the caller holds an active moderation role.
pub(super) async fn moderator_me(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            match backend.rpc::<bool>("is_active_moderator", &json!({ "p_account": actor_id })) {
                Ok(allowed) => success(json!({ "isModerator": allowed })),
                Err(err) => {
                    tracing::warn!(?err, "is_active_moderator RPC failed");
                    unavailable()
                }
            }
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ListReportsQuery {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    q: Option<String>,
}

/// `GET /v1/moderation/reports`: list/filter/search moderation reports.
pub(super) async fn list_reports(
    State(state): State<ApiState>,
    Query(query): Query<ListReportsQuery>,
    headers: HeaderMap,
) -> Response {
    let token = match bearer(&headers) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let status_filter = query.status.filter(|v| !v.is_empty());
    let search_filter = query.q.filter(|v| !v.is_empty());
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_list_reports",
                    &json!({
                        "p_moderator": actor_id,
                        "p_status": status_filter,
                        "p_search": search_filter,
                        "p_limit": 50,
                    }),
                ),
                StatusCode::OK,
            )
        })
        .await
}

/// `GET /v1/moderation/reports/{report}`: read full case detail, evidence, and lobby timeline.
pub(super) async fn case_detail(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let report_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "report", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_read_case_detail",
                    &json!({ "p_moderator": actor_id, "p_report_id": report_id }),
                ),
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/moderation/reports/{report}/assign`: assign a report to the current moderator.
pub(super) async fn assign_case(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let report_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "report", "invalid"),
    };
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_assign_case",
                    &json!({ "p_moderator": actor_id, "p_report_id": report_id }),
                ),
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/moderation/reports/{report}/notes`: record an internal moderator note.
pub(super) async fn add_note(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let report_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "report", "invalid"),
    };
    let (token, body): (String, AddNoteBody) = match parse_body(request, 8192).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_add_case_note",
                    &json!({
                        "p_moderator": actor_id,
                        "p_report_id": report_id,
                        "p_body": body.body,
                    }),
                ),
                StatusCode::CREATED,
            )
        })
        .await
}

/// `POST /v1/moderation/reports/{report}/resolve`: dismiss, warn, or apply a temporary ban.
pub(super) async fn resolve_case(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let report_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "report", "invalid"),
    };
    let (token, body): (String, ApplyDecisionBody) = match parse_body(request, 8192).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_apply_decision",
                    &json!({
                        "p_moderator": actor_id,
                        "p_report_id": report_id,
                        "p_outcome": body.outcome,
                        "p_scope": body.scope,
                        "p_duration_minutes": body.duration_minutes,
                        "p_reason": body.reason,
                        "p_resolution_note": body.resolution_note,
                    }),
                ),
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/moderation/restrictions/{restriction}/lift`: lift a restriction early.
pub(super) async fn lift_restriction(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let restriction_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "restriction", "invalid"),
    };
    let (token, body): (String, LiftRestrictionBody) = match parse_body(request, 4096).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_lift_restriction",
                    &json!({
                        "p_moderator": actor_id,
                        "p_restriction_id": restriction_id,
                        "p_reason": body.reason,
                    }),
                ),
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ListAppealsQuery {
    #[serde(default)]
    status: Option<String>,
}

/// `GET /v1/moderation/appeals`: list restriction appeals.
pub(super) async fn list_appeals(
    State(state): State<ApiState>,
    Query(query): Query<ListAppealsQuery>,
    headers: HeaderMap,
) -> Response {
    let token = match bearer(&headers) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let status_filter = query.status.filter(|v| !v.is_empty());
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_list_appeals",
                    &json!({
                        "p_moderator": actor_id,
                        "p_status": status_filter,
                        "p_limit": 50,
                    }),
                ),
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/moderation/appeals/{appeal}/decide`: uphold or reverse an appeal.
pub(super) async fn decide_appeal(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let appeal_id = match identifier(path) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "appeal", "invalid"),
    };
    let (token, body): (String, DecideAppealBody) = match parse_body(request, 8192).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_decide_appeal",
                    &json!({
                        "p_moderator": actor_id,
                        "p_appeal_id": appeal_id,
                        "p_decision": body.decision,
                        "p_review_note": body.review_note,
                    }),
                ),
                StatusCode::OK,
            )
        })
        .await
}

/// `GET /v1/moderation/audit`: read tamper-resistant moderation audit trail.
pub(super) async fn audit_log(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            let actor_id = match resolve_actor_account(config, &token) {
                Ok(id) => id,
                Err(resp) => return resp,
            };
            let Ok(backend) = config.backend("spellwake-moderation") else {
                return unavailable();
            };
            relay_moderation_rpc(
                backend.rpc(
                    "moderation_read_audit",
                    &json!({ "p_moderator": actor_id, "p_limit": 100 }),
                ),
                StatusCode::OK,
            )
        })
        .await
}
