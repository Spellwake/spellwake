//! Session-bound facades over the canonical social writers and exact receipts.
use super::command_routes::private;
use super::*;
use crate::social::{DIRECT_MESSAGE_PAGE_LIMIT, MessageCursor, PresenceStatus};
use chrono::{DateTime, Utc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PeopleQuery {
    query: Option<String>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StatusQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    person_id: Option<Uuid>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MessageQuery {
    before_at: Option<DateTime<Utc>>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    before_id: Option<Uuid>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PresenceBody {
    status: PresenceStatus,
}

fn projection<T: Serialize>(result: Result<ApiResponse<T>, ActorError>) -> Response {
    private(match result {
        Ok(ApiResponse::Success { data }) => success(data),
        Ok(ApiResponse::Fail { data }) if data.contains_key("conversation") => {
            fail(StatusCode::NOT_FOUND, "conversation", "unavailable")
        }
        Ok(ApiResponse::Fail { .. }) => fail(StatusCode::CONFLICT, "account", "unavailable"),
        Ok(ApiResponse::Error { .. }) => unavailable(),
        Err(error) => actor_error(error),
    })
}

pub(super) async fn people(State(state): State<ApiState>, input: Request) -> Response {
    read_people(state, input, false).await
}
pub(super) async fn status(State(state): State<ApiState>, input: Request) -> Response {
    let token = match bearer(input.headers()) {
        Ok(token) => token,
        Err(error) => return private(actor_error(error)),
    };
    let query = match Query::<StatusQuery>::try_from_uri(input.uri()) {
        Ok(Query(query)) if !query.person_id.is_some_and(|id| id.is_nil()) => query,
        _ => return private(fail(StatusCode::BAD_REQUEST, "query", "invalid")),
    };
    state
        .blocking(move |config| {
            let mut result = config
                .actor()
                .and_then(|client| client.social_status(&token, query.person_id));
            if let Some(batch) = &config.presence
                && let Ok(ApiResponse::Success { data }) = &mut result
                && let Some(person) = &mut data.person
            {
                batch.overlay(data.account_id, std::slice::from_mut(person));
            }
            projection(result)
        })
        .await
}
pub(super) async fn threads(State(state): State<ApiState>, input: Request) -> Response {
    read_people(state, input, true).await
}
pub(super) async fn presence(State(state): State<ApiState>, input: Request) -> Response {
    if input.uri().query().is_some() {
        return private(fail(StatusCode::BAD_REQUEST, "query", "unsupported"));
    }
    let token = match bearer(input.headers()) {
        Ok(token) => token,
        Err(error) => return private(actor_error(error)),
    };
    if !is_json_content_type(input.headers()) {
        return private(fail(StatusCode::BAD_REQUEST, "body", "json_required"));
    }
    let bytes = match to_bytes(input.into_body(), 256).await {
        Ok(bytes) => bytes,
        Err(_) => return private(fail(StatusCode::BAD_REQUEST, "body", "invalid")),
    };
    let body: PresenceBody = match parse_object(&bytes) {
        Ok(body) => body,
        Err(_) => return private(fail(StatusCode::BAD_REQUEST, "body", "invalid")),
    };
    let Ok(permit) = state.read_cache.acquire_lobby_read_permit().await else {
        return private(unavailable());
    };
    state
        .blocking_lobby(permit, move |config| {
            let Some(batch) = &config.presence else {
                return projection(
                    config
                        .actor()
                        .and_then(|c| c.report_presence(&token, body.status)),
                );
            };
            let (actor, observed_at) = match config
                .actor()
                .and_then(|c| c.check_presence(&token, body.status == PresenceStatus::Offline))
            {
                Ok(value) => value,
                Err(e) => return private(actor_error(e)),
            };
            let Some(account_id) = actor.account() else {
                return private(fail(StatusCode::CONFLICT, "account", "unavailable"));
            };
            if actor.state() != ActorState::Active && body.status != PresenceStatus::Offline {
                return private(fail(StatusCode::CONFLICT, "account", "unavailable"));
            }
            if !batch.record(&actor, body.status, observed_at) {
                return private(unavailable());
            }
            private(success(crate::social::PresenceAck {
                account_id,
                status: body.status,
            }))
        })
        .await
}
async fn read_people(state: ApiState, input: Request, threads: bool) -> Response {
    let token = match bearer(input.headers()) {
        Ok(token) => token,
        Err(error) => return private(actor_error(error)),
    };
    let query = match Query::<PeopleQuery>::try_from_uri(input.uri()) {
        Ok(Query(query)) => query,
        _ => return private(fail(StatusCode::BAD_REQUEST, "query", "invalid")),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit)
        || query.after.is_some_and(|id| id.is_nil())
        || threads == query.query.is_some()
        || query.query.as_ref().is_some_and(|query| {
            query.contains('\0') || !(1..=64).contains(&query.trim_matches(' ').chars().count())
        })
    {
        return private(fail(StatusCode::BAD_REQUEST, "query", "invalid"));
    }
    state
        .blocking(move |config| {
            let mut result = config.actor().and_then(|client| {
                client.social_people(&token, query.query.as_deref(), query.after, limit)
            });
            if let Some(batch) = &config.presence
                && let Ok(ApiResponse::Success { data }) = &mut result
            {
                batch.overlay(data.account_id, &mut data.items);
            }
            projection(result)
        })
        .await
}

pub(super) async fn messages(
    State(state): State<ApiState>,
    conversation: IdentifierPath,
    input: Request,
) -> Response {
    let token = match bearer(input.headers()) {
        Ok(token) => token,
        Err(error) => return private(actor_error(error)),
    };
    let conversation = match identifier(conversation) {
        Ok(id) => id,
        Err(_) => return private(fail(StatusCode::BAD_REQUEST, "conversation", "invalid")),
    };
    let query = match Query::<MessageQuery>::try_from_uri(input.uri()) {
        Ok(Query(query)) => query,
        _ => return private(fail(StatusCode::BAD_REQUEST, "query", "invalid")),
    };
    let limit = query.limit.unwrap_or(DIRECT_MESSAGE_PAGE_LIMIT);
    if !(1..=DIRECT_MESSAGE_PAGE_LIMIT).contains(&limit)
        || query.before_at.is_some() != query.before_id.is_some()
        || query.before_id.is_some_and(|id| id.is_nil())
    {
        return private(fail(StatusCode::BAD_REQUEST, "query", "invalid"));
    }
    let before = query
        .before_at
        .zip(query.before_id)
        .map(|(sent_at, id)| MessageCursor { sent_at, id });
    state
        .blocking(move |config| {
            let mut result = config.actor().and_then(|client| {
                client.direct_messages(&token, conversation, before.as_ref(), limit)
            });
            if let Some(batch) = &config.presence
                && let Ok(ApiResponse::Success { data }) = &mut result
            {
                batch.overlay(data.account_id, std::slice::from_mut(&mut data.person));
            }
            projection(result)
        })
        .await
}
