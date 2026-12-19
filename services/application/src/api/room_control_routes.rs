//! Daily Advanced AI quota reads; never exposes provider credentials.
use super::*;
use crate::ai_runtime::AiQuotaStatus;

/// `GET /v1/account/ai-quota`: caller's daily Advanced AI allowance and UTC reset instant.
pub(super) async fn ai_quota(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(t) => t,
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
            let Some(account_id) = actor.account() else {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            };
            let resp = match client.authenticated_rpc(&token, "read_my_ai_quota", &json!({})) {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            match resp {
                ApiResponse::Success { data } => {
                    match serde_json::from_value::<AiQuotaStatus>(data) {
                        Ok(quota) if quota.validate(account_id).is_ok() => {
                            (StatusCode::OK, Json(ApiResponse::Success { data: quota }))
                                .into_response()
                        }
                        _ => unavailable(),
                    }
                }
                ApiResponse::Fail { data } => {
                    let code = if data.get("session").is_some_and(|v| v == "unauthorized") {
                        StatusCode::UNAUTHORIZED
                    } else {
                        StatusCode::CONFLICT
                    };
                    (code, Json(ApiResponse::<AiQuotaStatus>::Fail { data })).into_response()
                }
                ApiResponse::Error { .. } => unavailable(),
            }
        })
        .await
}
