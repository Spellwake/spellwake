//! Current participant delivery; never advances a move or accepts client artifacts.
use super::*;
use crate::{native_game::NativeReadOutcome, player_wire::PlayerViewRequest};
mod choice_page;
pub(super) use choice_page::participant_snapshot;

pub(super) async fn read(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, query) =
        match native_delivery_routes::parse::<PlayerViewRequest>(path, request, |q, game| {
            q.game_id == game && q.validate().is_ok()
        })
        .await
        {
            Ok(parsed) => parsed,
            Err(response) => return *response,
        };
    participant(state, token, query, None).await
}

pub(super) async fn choices(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, page) =
        match native_delivery_routes::parse::<choice_page::Search>(path, request, |q, game| {
            q.valid(game)
        })
        .await
        {
            Ok(parsed) => parsed,
            Err(response) => return *response,
        };
    participant(state, token, page.view(), Some(page)).await
}

async fn participant(
    state: ApiState,
    token: String,
    query: PlayerViewRequest,
    page: Option<choice_page::Search>,
) -> Response {
    let cache = state.read_cache.clone();
    let result = state
        .blocking_value(move |config| {
            let started = std::time::Instant::now();
            let actor = match cache.resolve_actor(config, &token) {
                Ok(actor) => actor,
                Err(response) => return Err(Box::new(response)),
            };
            if actor.account().is_none() {
                return Err(Box::new(fail(
                    StatusCode::CONFLICT,
                    "account",
                    "unavailable",
                )));
            }
            let Some(runtime) = &config.native_views else {
                return Err(Box::new(unavailable()));
            };
            let repository = match native_delivery_routes::repository(
                config,
                "spellwake-native-view-delivery",
            ) {
                Ok(repo) => repo,
                Err(response) => return Err(response),
            };
            let authorized = started.elapsed();
            if runtime.is_ram_live_enabled()
                && let Ok(Some(ram)) = runtime.ram_human_view(
                    &repository,
                    config.native_host_owner.as_ref(),
                    &actor,
                    query.game_id,
                    query.context_id,
                )
            {
                #[derive(Serialize)]
                struct View {
                    snapshot: Box<crate::player_wire::PlayerSnapshot>,
                }
                let response = match page {
                    Some(search) => match search.resolve(&ram.snapshot) {
                        Some(result) => success(result),
                        None => fail(StatusCode::CONFLICT, "decision", "unavailable"),
                    },
                    None => success(View {
                        snapshot: Box::new(participant_snapshot(ram.snapshot)),
                    }),
                };
                let fresh = actor.ensure_unexpired().map(|()| actor.clone());
                return native_delivery_routes::guard(&actor, fresh, response);
            }
            let outcome = runtime.with_human_view_options(
                &repository,
                &actor,
                &query,
                cache.is_enabled(),
                |_, _, issued| {
                    // When the read cache is enabled, `read_native_human_access` inside
                    // `with_human_view_options` already verified live SQL auth for this request;
                    // avoid duplicating a second PostgREST `read_current_session` round-trip.
                    let fresh = if cache.is_enabled() {
                        actor.ensure_unexpired().map(|()| actor.clone())
                    } else {
                        config.actor().and_then(|auth| auth.resolve(&token))
                    };
                    Ok((issued.into_snapshot(), fresh))
                },
            );
            tracing::debug!(
                auth_ms = authorized.as_millis() as u64,
                view_ms = started.elapsed().saturating_sub(authorized).as_millis() as u64,
                "participant view timing"
            );
            match outcome {
                Ok(NativeReadOutcome::Ready((snapshot, fresh))) => {
                    #[derive(Serialize)]
                    struct View {
                        snapshot: Box<crate::player_wire::PlayerSnapshot>,
                    }
                    let response = match page {
                        Some(search) => match search.resolve(&snapshot) {
                            Some(result) => success(result),
                            None => fail(StatusCode::CONFLICT, "decision", "unavailable"),
                        },
                        None => success(View {
                            snapshot: Box::new(participant_snapshot(snapshot)),
                        }),
                    };
                    native_delivery_routes::guard(&actor, fresh, response)
                }
                Ok(NativeReadOutcome::Refused(reason)) => {
                    Err(Box::new(native_delivery_routes::refusal(reason)))
                }
                Err(_) => Err(Box::new(unavailable())),
            }
        })
        .await;
    native_delivery_routes::publish(result)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SpectatorViewRequest {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    context_id: Uuid,
    #[serde(default)]
    every_hand: bool,
}

/// `POST /v1/games/{game}/spectator-view`: live read-only table snapshot for
/// authorized spectators (including event Spectator Hosts).
pub(super) async fn read_spectator(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, query) =
        match native_delivery_routes::parse::<SpectatorViewRequest>(path, request, |q, game| {
            q.game_id == game && !q.context_id.is_nil()
        })
        .await
        {
            Ok(parsed) => parsed,
            Err(response) => return *response,
        };
    let view_req = PlayerViewRequest {
        game_id: query.game_id,
        context_id: query.context_id,
    };
    let every_hand = query.every_hand;
    let cache = state.read_cache.clone();
    let result = state
        .blocking_value(move |config| {
            let actor = match cache.resolve_actor(config, &token) {
                Ok(actor) => actor,
                Err(response) => return Err(Box::new(response)),
            };
            if actor.account().is_none() {
                return Err(Box::new(fail(
                    StatusCode::CONFLICT,
                    "account",
                    "unavailable",
                )));
            }
            let Some(runtime) = &config.native_views else {
                return Err(Box::new(unavailable()));
            };
            let repository = match native_delivery_routes::repository(
                config,
                "spellwake-native-spectator-delivery",
            ) {
                Ok(repo) => repo,
                Err(response) => return Err(response),
            };
            match runtime.with_spectator_view(&repository, &actor, &view_req, every_hand, |snap| {
                let fresh = if cache.is_enabled() {
                    actor.ensure_unexpired().map(|()| actor.clone())
                } else {
                    config.actor().and_then(|auth| auth.resolve(&token))
                };
                Ok((snap, fresh))
            }) {
                Ok(NativeReadOutcome::Ready((snapshot, fresh))) => {
                    #[derive(Serialize)]
                    struct View {
                        snapshot: Box<crate::player_wire::PlayerSnapshot>,
                    }
                    let response = success(View {
                        snapshot: Box::new(snapshot),
                    });
                    native_delivery_routes::guard(&actor, fresh, response)
                }
                Ok(NativeReadOutcome::Refused(reason)) => {
                    Err(Box::new(native_delivery_routes::refusal(reason)))
                }
                Err(_) => Err(Box::new(unavailable())),
            }
        })
        .await;
    native_delivery_routes::publish(result)
}
