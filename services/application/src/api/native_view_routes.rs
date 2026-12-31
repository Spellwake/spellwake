//! Current participant delivery; never advances a move or accepts client artifacts.
use super::*;
use crate::{native_game::NativeReadOutcome, player_wire::PlayerViewRequest};
mod choice_page;
pub(super) mod combat;
pub(super) mod mana;
pub(super) mod prices;
pub(super) mod probe;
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
    participant(state, token, page.view(), Some(Page::Choices(page))).await
}

use crate::native_game::legal_surface::target_search::{Position, TargetPage};

enum Page {
    Choices(choice_page::Search),
    Targets(TargetRequest),
    Combat(combat::Query),
    Mana(mana::Query),
    Prices(prices::Query),
    Probe(probe::Query),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TargetRequest {
    basis: crate::player_wire::PlayerBasis,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    viewer_seat_id: uuid::Uuid,
    query: u32,
    cursor: Option<Position>,
    price: Option<prices::Selection>,
    prefix: Option<Vec<Vec<crate::player_wire::PlayerTarget>>>,
}

impl TargetRequest {
    fn issued(&self, snapshot: &crate::player_wire::PlayerSnapshot) -> bool {
        let key = Some(self.query);
        self.basis == snapshot.basis
            && self.viewer_seat_id == snapshot.viewer_seat_id
            && snapshot
                .cast_offers
                .iter()
                .flatten()
                .chain(
                    snapshot
                        .visible_objects
                        .iter()
                        .flat_map(|obj| obj.abilities.iter().filter_map(|a| a.activation.as_ref())),
                )
                .any(|offer| {
                    offer.target_query == key
                        || offer
                            .x_choices
                            .iter()
                            .flatten()
                            .any(|x| x.target_query == key)
                        || offer
                            .cost_options
                            .iter()
                            .flatten()
                            .any(|o| o.target_query == key)
                })
    }
}

pub(super) async fn target_page(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, page) =
        match native_delivery_routes::parse::<TargetRequest>(path, request, |q, game| {
            q.basis.game_id == game
                && PlayerViewRequest {
                    game_id: game,
                    context_id: q.basis.context_id,
                }
                .validate()
                .is_ok()
        })
        .await
        {
            Ok(parsed) => parsed,
            Err(response) => return *response,
        };
    let view = PlayerViewRequest {
        game_id: page.basis.game_id,
        context_id: page.basis.context_id,
    };
    participant(state, token, view, Some(Page::Targets(page))).await
}

async fn participant(
    state: ApiState,
    token: String,
    query: PlayerViewRequest,
    page: Option<Page>,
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
            let resolve_view_pages = |view: &crate::native_game::RestoredNativeView<'_>| {
                let mana = match &page {
                    Some(Page::Mana(request)) => request.resolve(view.snapshot(), view.scope()),
                    _ => Ok(None),
                };
                let combat = match &page {
                    Some(Page::Combat(q)) => q.resolve(view.snapshot(), view.scope()),
                    _ => Ok(None),
                };
                let prices = match (&page, view.legal_surface()) {
                    (Some(Page::Prices(request)), Some(surface)) => {
                        request.resolve(surface, view.scope(), view.snapshot())
                    }
                    _ => Ok(None),
                };
                let targets = match &page {
                    Some(Page::Targets(request)) if request.price.is_some() => {
                        let snapshot = view.snapshot();
                        if let (Some(selection), Some(surface)) =
                            (&request.price, view.legal_surface())
                            && request.basis == snapshot.basis
                            && request.viewer_seat_id == snapshot.viewer_seat_id
                        {
                            selection
                                .resolve(surface, view.scope(), snapshot)
                                .and_then(|page| {
                                    page.as_ref()
                                        .and_then(|p| p.targets(request.query))
                                        .map(|query| {
                                            query.page(
                                                view.scope(),
                                                request.cursor.as_ref(),
                                                request.prefix.as_deref(),
                                            )
                                        })
                                        .transpose()
                                        .map(Option::flatten)
                                })
                        } else {
                            Ok(None)
                        }
                    }
                    Some(Page::Targets(request)) if request.issued(view.snapshot()) => view
                        .legal_surface()
                        .and_then(|surface| surface.target_queries.get(request.query as usize))
                        .map(|query| {
                            query.page(
                                view.scope(),
                                request.cursor.as_ref(),
                                request.prefix.as_deref(),
                            )
                        })
                        .transpose()
                        .map(Option::flatten),
                    _ => Ok(None),
                };
                let probe = match &page {
                    Some(Page::Probe(request)) => {
                        request.resolve(view.snapshot(), view.scope(), view.legal_surface())
                    }
                    _ => Ok(None),
                };
                (targets, combat, mana, prices, probe)
            };
            let ram_outcome = if runtime.is_ram_live_enabled() {
                match runtime.with_ram_human_view(
                    &repository,
                    config.native_host_owner.as_ref(),
                    &actor,
                    query.game_id,
                    query.context_id,
                    |view| {
                        let (targets, combat, mana, prices, probe) = resolve_view_pages(view);
                        let mut snapshot = view.snapshot().clone();
                        if page.is_none() {
                            runtime.attach_movements_for_scope(
                                view.scope(),
                                &mut snapshot,
                                crate::native_game::NativeDisclosure::LiveParticipant,
                                None,
                                false,
                                crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                            );
                        }
                        Ok((snapshot, targets, combat, mana, prices, probe))
                    },
                ) {
                    Ok(Some((snapshot, targets, combat, mana, prices, probe))) => {
                        let fresh = actor.ensure_unexpired().map(|()| actor.clone());
                        Some(Ok(NativeReadOutcome::Ready((
                            snapshot, targets, combat, mana, prices, probe, fresh, None,
                        ))))
                    }
                    Ok(None) => None,
                    Err(error) => Some(Err(error)),
                }
            } else {
                None
            };
            let outcome = if let Some(ram_outcome) = ram_outcome {
                ram_outcome
            } else {
                runtime.with_human_view_options(
                    &repository,
                    &actor,
                    &query,
                    cache.is_enabled(),
                    |access, _, issued| {
                        let (targets, combat, mana, prices, probe) =
                            resolve_view_pages(issued.view());
                        // When the read cache is enabled, `read_native_human_access` inside
                        // `with_human_view_options` already verified live SQL auth for this request;
                        // avoid duplicating a second PostgREST `read_current_session` round-trip.
                        let fresh = if cache.is_enabled() {
                            actor.ensure_unexpired().map(|()| actor.clone())
                        } else {
                            config.actor().and_then(|auth| auth.resolve(&token))
                        };
                        let mut snapshot = issued.view().snapshot().clone();
                        if page.is_none() {
                            runtime.attach_movements_for_scope_deferred(
                                issued.view().scope(),
                                &mut snapshot,
                                crate::native_game::NativeDisclosure::LiveParticipant,
                                None,
                                false,
                                crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                            );
                        }
                        Ok((
                            snapshot,
                            targets,
                            combat,
                            mana,
                            prices,
                            probe,
                            fresh,
                            access.pending_archive(),
                        ))
                    },
                )
            };
            tracing::debug!(
                auth_ms = authorized.as_millis() as u64,
                view_ms = started.elapsed().saturating_sub(authorized).as_millis() as u64,
                "participant view timing"
            );
            match outcome {
                Ok(NativeReadOutcome::Ready((
                    snapshot,
                    targets,
                    combat,
                    mana,
                    prices,
                    probe,
                    fresh,
                    pending,
                ))) => {
                    #[derive(Serialize)]
                    struct View {
                        snapshot: Box<crate::player_wire::PlayerSnapshot>,
                    }
                    let response = match page {
                        Some(Page::Probe(_)) => match probe {
                            Ok(Some(result)) => success(result),
                            Ok(None) => fail(StatusCode::CONFLICT, "decision", "unavailable"),
                            Err(_) => unavailable(),
                        },
                        Some(Page::Prices(_)) => match prices {
                            Ok(Some(page)) => success(page),
                            Ok(None) => fail(StatusCode::CONFLICT, "decision", "unavailable"),
                            Err(_) => unavailable(),
                        },
                        Some(Page::Mana(_)) => match mana {
                            Ok(Some(result)) => success(result),
                            Ok(None) => fail(StatusCode::CONFLICT, "decision", "unavailable"),
                            Err(_) => unavailable(),
                        },
                        Some(Page::Combat(_)) => match combat {
                            Ok(Some(page)) => success(page),
                            Ok(None) => fail(StatusCode::CONFLICT, "decision", "unavailable"),
                            Err(_) => unavailable(),
                        },
                        Some(Page::Targets(request)) => match targets {
                            Err(_) => unavailable(),
                            Ok(Some(page)) => {
                                #[derive(Serialize)]
                                #[serde(rename_all = "camelCase")]
                                struct ResultPage {
                                    basis: crate::player_wire::PlayerBasis,
                                    viewer_seat_id: uuid::Uuid,
                                    query: u32,
                                    #[serde(skip_serializing_if = "Option::is_none")]
                                    price: Option<prices::Selection>,
                                    #[serde(flatten)]
                                    page: TargetPage,
                                }
                                success(ResultPage {
                                    basis: request.basis,
                                    viewer_seat_id: request.viewer_seat_id,
                                    query: request.query,
                                    price: request.price,
                                    page,
                                })
                            }
                            Ok(None) => fail(StatusCode::CONFLICT, "decision", "unavailable"),
                        },
                        Some(Page::Choices(search)) => match search.resolve(&snapshot) {
                            Some(result) => success(result),
                            None => fail(StatusCode::CONFLICT, "decision", "unavailable"),
                        },
                        None => success(View {
                            snapshot: Box::new(participant_snapshot(snapshot)),
                        }),
                    };
                    let guarded = native_delivery_routes::guard(&actor, fresh, response)?;
                    runtime.archive_after_delivery(repository, actor, pending);
                    Ok(guarded)
                }
                Ok(NativeReadOutcome::Refused(reason)) => {
                    Err(Box::new(native_delivery_routes::refusal(reason)))
                }
                Err(error) => Err(Box::new(native_delivery_routes::source_error(&error))),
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
                Err(error) => Err(Box::new(native_delivery_routes::source_error(&error))),
            }
        })
        .await;
    native_delivery_routes::publish(result)
}
