//! Authenticated onboarding, Pick-2-of-5 Foundations Welcome Half-Deck claim,
//! Welcome Milestone progress, and daily quest synchronization routes.
use super::*;
use crate::onboarding::FoundationsHalfDeckColor;

fn relay_onboarding_rpc(
    result: Result<ApiResponse<Value>, ActorError>,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ClaimStarterDeckRequest {
    colors: Vec<FoundationsHalfDeckColor>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveReferralRequest {
    #[serde(default)]
    how_heard: Option<String>,
    #[serde(default)]
    detail: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SyncQuestsQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}

const fn color_key(color: FoundationsHalfDeckColor) -> &'static str {
    match color {
        FoundationsHalfDeckColor::White => "white",
        FoundationsHalfDeckColor::Blue => "blue",
        FoundationsHalfDeckColor::Black => "black",
        FoundationsHalfDeckColor::Red => "red",
        FoundationsHalfDeckColor::Green => "green",
    }
}

const ALLOWED_HOW_HEARD: &[&str] = &[
    "friend", "reddit", "youtube", "discord", "twitch", "search", "other",
];

/// `GET /v1/onboarding`: read onboarding completion, starter deck claim,
/// referral source, and Welcome Milestone progress (also syncs quests & milestones).
pub(super) async fn read(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    state
        .blocking(move |config| {
            relay_onboarding_rpc(
                config
                    .actor()
                    .and_then(|c| c.authenticated_rpc(&token, "read_my_onboarding", &json!({}))),
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/onboarding/starter-deck`: claim 2 of 5 Foundations Welcome Half-Decks.
pub(super) async fn claim_starter_deck(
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
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), 4096).await {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: ClaimStarterDeckRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if input.colors.len() != 2 || input.colors[0] == input.colors[1] {
        return fail(
            StatusCode::BAD_REQUEST,
            "colors",
            "select exactly two distinct colors",
        );
    }
    let colors = [color_key(input.colors[0]), color_key(input.colors[1])];
    state
        .blocking(move |config| {
            relay_onboarding_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "claim_starter_welcome_decks",
                        &json!({ "p_colors": colors }),
                    )
                }),
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/onboarding/referral`: save optional referral answer and complete onboarding.
pub(super) async fn save_referral(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), 4096).await {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: SaveReferralRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    let how_heard = input
        .how_heard
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(ref value) = how_heard
        && !ALLOWED_HOW_HEARD.contains(&value.as_str())
    {
        return fail(StatusCode::BAD_REQUEST, "howHeard", "invalid");
    }
    let detail = input
        .detail
        .map(|s| s.trim().chars().take(160).collect::<String>())
        .filter(|s| !s.is_empty());
    state
        .blocking(move |config| {
            relay_onboarding_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "save_onboarding_referral",
                        &json!({
                            "p_how_heard": how_heard,
                            "p_detail": detail,
                        }),
                    )
                }),
                StatusCode::OK,
            )
        })
        .await
}

/// `POST /v1/quests/sync`: ensure starter/daily quests exist, drain completed
/// Collection Play game activity, and return the caller's QuestPage.
pub(super) async fn sync_quests(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    let query = match Query::<SyncQuestsQuery>::try_from_uri(request.uri()) {
        Ok(Query(value)) => value,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) || query.after.is_some_and(|id| id.is_nil()) {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .blocking(move |config| {
            relay_onboarding_rpc(
                config.actor().and_then(|c| {
                    c.authenticated_rpc(
                        &token,
                        "sync_and_read_my_quests",
                        &json!({
                            "p_after": query.after,
                            "p_limit": limit,
                        }),
                    )
                }),
                StatusCode::OK,
            )
        })
        .await
}
