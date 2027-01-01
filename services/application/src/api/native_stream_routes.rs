//! Demand-driven current snapshots. No publisher task, catch-up queue or gameplay writes.
use super::native_delivery_routes as delivery;
use super::*;
use crate::{
    cosmetics::AppearanceSelection,
    native_game::{
        IssuedNativeCursor, NativeHumanAccess, NativeHumanAccessOutcome, NativePresentationOutcome,
        NativeReadOutcome, NativeSourceRepository,
    },
    player_wire::{
        MAX_PLAYER_WIRE_BYTES, PlayerCursor, PlayerStreamFrame, PlayerStreamRequest,
        PlayerViewRequest,
    },
};
use axum::body::{Body, Bytes};
use futures::stream;
use std::{convert::Infallible, io::Write};
use tokio::sync::OwnedSemaphorePermit;

const MAX_FRAME_BYTES: usize = 2 * MAX_PLAYER_WIRE_BYTES;
type Failure = Box<Response>;
type Outcome<T> = Result<T, Failure>;

/// Constructed only from the actual scoped SQL-winning View or RAM-authoritative
/// live session. No borrowed native State escapes; public records cannot construct this proof.
struct Prepared {
    frame: PlayerStreamFrame,
    access: Option<NativeHumanAccess>,
    match_id: Uuid,
    seat_id: Uuid,
    roster: Vec<Uuid>,
    cursor: IssuedNativeCursor,
    actor: RequestActor,
}
struct Delivered {
    bytes: Bytes,
    cursor: IssuedNativeCursor,
    actor: RequestActor,
}
enum Previous {
    Requested(Option<PlayerCursor>),
    Yielded(IssuedNativeCursor),
}
struct StreamState {
    api: ApiState,
    token: String,
    scope: PlayerViewRequest,
    first: Option<Prepared>,
    previous: Option<IssuedNativeCursor>,
    last_actor: RequestActor,
    last_reconciled: std::time::Instant,
    updates: Option<tokio::sync::broadcast::Receiver<u64>>,
    shutdown: tokio::sync::watch::Receiver<bool>,
    started_at: std::time::Instant,
    // These belong to the body state, never to an uncancellable blocking closure.
    _lifetime: OwnedSemaphorePermit,
    _account_guard: super::AccountStreamGuard,
    _presence_guard: super::match_presence::MatchPresenceGuard,
}

const MAX_STREAM_LIFETIME: Duration = Duration::from_secs(7_200);

pub(super) async fn read(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if *state.shutdown.borrow() {
        return unavailable();
    }
    let (token, query) = match delivery::parse::<PlayerStreamRequest>(path, request, |q, game| {
        q.game_id == game && scope(q).validate().is_ok()
    })
    .await
    {
        Ok(parsed) => parsed,
        Err(response) => return *response,
    };
    let Ok(lifetime) = state.stream_permits.clone().try_acquire_owned() else {
        return unavailable();
    };
    let selected = scope(&query);
    let work_scope = selected.clone();
    let work_token = token.clone();
    let work_cache = state.read_cache.clone();
    let first = match state
        .blocking_value(move |config| {
            prepare(
                config,
                &work_cache,
                &work_token,
                &work_scope,
                Previous::Requested(query.cursor),
            )
        })
        .await
    {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(response)) => return *response,
        Err(()) => return unavailable(),
    };
    // The completed worker may wait for this route to be polled. Expiry here
    // precedes headers and therefore remains an ordinary unauthorized JSON reply.
    if let Err(error) = first.actor.ensure_unexpired() {
        return actor_error(error);
    }
    let owner = first
        .actor
        .account()
        .unwrap_or_else(|| first.actor.subject());
    let Some(account_guard) = state.account_streams.try_acquire(owner) else {
        return fail(StatusCode::TOO_MANY_REQUESTS, "rate", "limited");
    };
    let presence_guard = state
        .match_presence
        .connect(first.match_id, first.seat_id, owner);
    let updates = state
        .config
        .native_views
        .as_ref()
        .map(|runtime| runtime.subscribe_game(selected.game_id));
    let now = std::time::Instant::now();
    let initial_actor = first.actor.clone();
    let shutdown = state.shutdown.clone();
    let body = StreamState {
        api: state,
        token,
        scope: selected,
        first: Some(first),
        previous: None,
        last_actor: initial_actor,
        last_reconciled: now,
        updates,
        shutdown,
        started_at: now,
        _lifetime: lifetime,
        _account_guard: account_guard,
        _presence_guard: presence_guard,
    };
    (
        [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Body::from_stream(stream::unfold(Some(body), next)),
    )
        .into_response()
}
fn scope(request: &PlayerStreamRequest) -> PlayerViewRequest {
    PlayerViewRequest {
        game_id: request.game_id,
        context_id: request.context_id,
    }
}
fn unavailable_failure() -> Failure {
    Box::new(unavailable())
}
fn cursor_failure() -> Failure {
    Box::new(fail(StatusCode::CONFLICT, "cursor", "unavailable"))
}
fn stale() -> Failure {
    Box::new(fail(StatusCode::CONFLICT, "basis", "stale"))
}
fn free(config: &ApiConfig) -> AppearanceSelection {
    AppearanceSelection {
        back_id: config.defaults[0],
        sleeve_id: Some(config.defaults[1]),
        dice_id: config.defaults[2],
        playmat_id: None,
        pet_id: None,
        card_effect_id: None,
        sleeve_effect_id: None,
        playmat_effect_id: None,
    }
}
fn fresh_actor(
    config: &ApiConfig,
    read_cache: &shared_read_cache::SharedReadCache,
    token: &str,
    previous: &RequestActor,
) -> Outcome<RequestActor> {
    delivery::verified_actor(previous, read_cache.resolve_actor_result(config, token))
        .map_err(|e| Box::new(actor_error(e)))
}
fn presentation(
    repository: &NativeSourceRepository,
    actor: &RequestActor,
    access: &NativeHumanAccess,
    roster: &[Uuid],
    configured_free: &AppearanceSelection,
) -> Outcome<crate::player_wire::PlayerPresentation> {
    let basis = access.basis();
    match repository
        .human_presentation(actor, basis.game_id, basis.context_id, configured_free)
        .map_err(|_| unavailable_failure())?
    {
        NativePresentationOutcome::Observed(observed) => {
            if !observed.matches_access(access) {
                return Err(stale());
            }
            observed
                .validate_against(access, roster)
                .map_err(|_| unavailable_failure())?;
            Ok(observed.presentation().clone())
        }
        NativePresentationOutcome::Unauthorized => {
            Err(Box::new(actor_error(ActorError::Unauthorized)))
        }
        NativePresentationOutcome::GameUnavailable => {
            Err(Box::new(fail(StatusCode::NOT_FOUND, "game", "unavailable")))
        }
        NativePresentationOutcome::PresentationUnavailable => Err(unavailable_failure()),
    }
}
fn previous(
    repository: &NativeSourceRepository,
    access: &NativeHumanAccess,
    previous: Previous,
) -> Outcome<Option<IssuedNativeCursor>> {
    let source = match previous {
        Previous::Requested(None) => return Ok(None),
        Previous::Requested(Some(requested)) => repository
            .read_human_cursor(access, &requested)
            .map_err(|_| unavailable_failure())?
            .ok_or_else(cursor_failure)?,
        Previous::Yielded(source) => source,
    };
    source
        .validate_current(access)
        .map_err(|_| cursor_failure())?;
    Ok(Some(source))
}
fn prepare(
    config: &ApiConfig,
    read_cache: &shared_read_cache::SharedReadCache,
    token: &str,
    scope: &PlayerViewRequest,
    prior: Previous,
) -> Outcome<Prepared> {
    let actor = read_cache
        .resolve_actor_result(config, token)
        .map_err(|e| Box::new(actor_error(e)))?;
    if actor.account().is_none() {
        return Err(Box::new(fail(
            StatusCode::CONFLICT,
            "account",
            "unavailable",
        )));
    }
    let runtime = config
        .native_views
        .as_ref()
        .ok_or_else(unavailable_failure)?;
    let update = matches!(&prior, Previous::Yielded(_));
    let repository = delivery::repository(config, "spellwake-native-stream")?;
    if runtime.is_ram_live_enabled() {
        let ram_reconnect_cursor = match &prior {
            Previous::Requested(Some(requested)) if requested.token.as_str().starts_with("n1.") => {
                Some(requested.clone())
            }
            Previous::Requested(Some(_)) => {
                // Non-RAM SQL cursor requires SQL cursor validation.
                runtime
                    .flush_live_game(&repository, scope.game_id)
                    .map_err(|error| Box::new(delivery::source_error(&error)))?;
                None
            }
            Previous::Requested(None) | Previous::Yielded(_) => None,
        };
        if !matches!(&prior, Previous::Requested(Some(_))) || ram_reconnect_cursor.is_some() {
            match runtime.ram_human_view(
                &repository,
                config.native_host_owner.as_ref(),
                &actor,
                scope.game_id,
                scope.context_id,
                update,
            ) {
                Ok(Some(ram)) => {
                    let cursor = IssuedNativeCursor::from_ram(
                        ram.snapshot.basis.clone(),
                        ram.viewer_seat_id,
                        ram.through_event_sequence.clone(),
                    );
                    let public = cursor.cursor();
                    if let Some(requested) = &ram_reconnect_cursor {
                        let expected = IssuedNativeCursor::from_ram(
                            requested.basis.clone(),
                            ram.viewer_seat_id,
                            requested.through_event_sequence.clone(),
                        )
                        .cursor();
                        if expected.token != requested.token
                            || requested.basis.game_id != public.basis.game_id
                            || requested.basis.context_id != public.basis.context_id
                            || requested.basis.epoch != public.basis.epoch
                            || public.validate_progress_from(requested).is_err()
                        {
                            return Err(cursor_failure());
                        }
                    } else if let Previous::Yielded(prev) = &prior {
                        public
                            .validate_progress_from(&prev.cursor())
                            .map_err(|_| cursor_failure())?;
                    }
                    let appearance = match read_cache
                        .get_match_presentation(ram.match_id, &ram.roster)
                    {
                        Some(cached) => cached,
                        None => {
                            let access = match repository
                                .human_access(&actor, scope.game_id, scope.context_id)
                                .map_err(|_| unavailable_failure())?
                            {
                                NativeHumanAccessOutcome::Granted(access) => access,
                                NativeHumanAccessOutcome::Unauthorized => {
                                    return Err(Box::new(actor_error(ActorError::Unauthorized)));
                                }
                                NativeHumanAccessOutcome::Unavailable => {
                                    return Err(Box::new(fail(
                                        StatusCode::NOT_FOUND,
                                        "game",
                                        "unavailable",
                                    )));
                                }
                            };
                            let fresh = presentation(
                                &repository,
                                &actor,
                                &access,
                                &ram.roster,
                                &free(config),
                            )?;
                            read_cache.put_match_presentation(
                                ram.match_id,
                                ram.roster.clone(),
                                fresh.clone(),
                            );
                            fresh
                        }
                    };
                    let mut frame = PlayerStreamFrame::Snapshot {
                        snapshot: Box::new(native_view_routes::participant_snapshot(ram.snapshot)),
                        cursor: public,
                        presentation: appearance,
                    };
                    if encode(&frame).is_err() {
                        if let PlayerStreamFrame::Snapshot { snapshot, .. } = &mut frame {
                            snapshot.movements =
                                Some(crate::native_game::movements::reset_movement_batch(
                                    snapshot.through_event_sequence.clone(),
                                    crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                                ));
                        }
                        encode(&frame)?;
                    }
                    actor
                        .ensure_unexpired()
                        .map_err(|e| Box::new(actor_error(e)))?;
                    return Ok(Prepared {
                        frame,
                        access: None,
                        match_id: ram.match_id,
                        seat_id: ram.viewer_seat_id,
                        roster: ram.roster,
                        cursor,
                        actor,
                    });
                }
                Ok(None) => {}
                Err(error) => return Err(Box::new(delivery::source_error(&error))),
            }
        }
    }
    let result = runtime
        .with_human_view_options(
            &repository,
            &actor,
            scope,
            read_cache.is_enabled(),
            |access, recovered, issued| {
                let composed = (|| {
                    let prior = previous(&repository, access, prior)?;
                    let cursor = repository
                        .issue_human_snapshot_cursor(&issued)
                        .map_err(|_| unavailable_failure())?;
                    cursor
                        .validate_current(access)
                        .map_err(|_| unavailable_failure())?;
                    let public = cursor.cursor();
                    if let Some(ref prior) = prior {
                        public
                            .validate_progress_from(&prior.cursor())
                            .map_err(|_| cursor_failure())?;
                    }
                    if public.basis != issued.view().snapshot().basis
                        || public.through_event_sequence
                            != issued.view().snapshot().through_event_sequence
                    {
                        return Err(unavailable_failure());
                    }
                    let roster: Vec<_> = recovered
                        .source()
                        .controllers()
                        .map(|(seat, _, _)| seat)
                        .collect();
                    // All expensive native/View/cursor IO precedes this coherent current observation.
                    let appearance = match read_cache
                        .get_match_presentation(access.match_id(), &roster)
                    {
                        Some(cached) => cached,
                        None => {
                            let fresh =
                                presentation(&repository, &actor, access, &roster, &free(config))?;
                            read_cache.put_match_presentation(
                                access.match_id(),
                                roster.clone(),
                                fresh.clone(),
                            );
                            fresh
                        }
                    };
                    let allow_forward = update || prior.is_some();
                    let mut snapshot =
                        native_view_routes::participant_snapshot(issued.view().snapshot().clone());
                    runtime.attach_movements_for_scope_deferred(
                        issued.view().scope(),
                        &mut snapshot,
                        crate::native_game::NativeDisclosure::LiveParticipant,
                        None,
                        allow_forward,
                        crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                    );
                    let mut frame = PlayerStreamFrame::Snapshot {
                        snapshot: Box::new(snapshot),
                        cursor: public,
                        presentation: appearance,
                    };
                    // Before headers, validate the actual complete record's serialized bound.
                    if encode(&frame).is_err() {
                        if let PlayerStreamFrame::Snapshot { snapshot, .. } = &mut frame {
                            snapshot.movements =
                                Some(crate::native_game::movements::reset_movement_batch(
                                    snapshot.through_event_sequence.clone(),
                                    crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                                ));
                        }
                        encode(&frame)?;
                    }
                    Ok((frame, access.clone(), roster, cursor))
                })();
                // Even a composition refusal renews the original bearer. The shared scope
                // performs complete native access renewal AFTER this real Auth observation.
                Ok((composed, fresh_actor(config, read_cache, token, &actor)))
            },
        )
        .map_err(|error| Box::new(delivery::source_error(&error)))?;
    match result {
        NativeReadOutcome::Refused(reason) => Err(Box::new(delivery::refusal(reason))),
        NativeReadOutcome::Ready((composed, fresh)) => {
            let fresh = fresh?;
            fresh
                .ensure_unexpired()
                .map_err(|e| Box::new(actor_error(e)))?;
            let (frame, access, roster, cursor) = composed?;
            let match_id = access.match_id();
            let seat_id = access.seat_id();
            if update {
                runtime.archive_after_delivery(repository, actor, access.pending_archive());
            }
            Ok(Prepared {
                frame,
                access: Some(access),
                match_id,
                seat_id,
                roster,
                cursor,
                actor: fresh,
            })
        }
    }
}
/// Reobserve appearance and authority for the exact prepared cut; never silently replace it.
fn renew(
    config: &ApiConfig,
    read_cache: &shared_read_cache::SharedReadCache,
    token: &str,
    mut prepared: Prepared,
) -> Outcome<Delivered> {
    let Some(access) = prepared.access.as_ref() else {
        let fresh = fresh_actor(config, read_cache, token, &prepared.actor)?;
        return finish(prepared.frame, prepared.cursor, fresh);
    };
    let repository = delivery::repository(config, "spellwake-native-stream-renew")?;
    let appearance = presentation(
        &repository,
        &prepared.actor,
        access,
        &prepared.roster,
        &free(config),
    );
    let fresh = fresh_actor(config, read_cache, token, &prepared.actor)?;
    let basis = access.basis();
    match repository
        .human_access(&fresh, basis.game_id, basis.context_id)
        .map_err(|_| unavailable_failure())?
    {
        NativeHumanAccessOutcome::Granted(current) if access.same_delivery_source(&current) => {}
        NativeHumanAccessOutcome::Granted(_) => return Err(stale()),
        NativeHumanAccessOutcome::Unauthorized => {
            return Err(Box::new(actor_error(ActorError::Unauthorized)));
        }
        NativeHumanAccessOutcome::Unavailable => {
            return Err(Box::new(fail(StatusCode::NOT_FOUND, "game", "unavailable")));
        }
    }
    let PlayerStreamFrame::Snapshot { presentation, .. } = &mut prepared.frame else {
        return Err(unavailable_failure());
    };
    *presentation = appearance?;
    if encode(&prepared.frame).is_err() {
        if let PlayerStreamFrame::Snapshot { snapshot, .. } = &mut prepared.frame {
            snapshot.movements = Some(crate::native_game::movements::reset_movement_batch(
                snapshot.through_event_sequence.clone(),
                crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
            ));
        }
        if encode(&prepared.frame).is_err()
            && let PlayerStreamFrame::Snapshot { snapshot, .. } = &mut prepared.frame
        {
            snapshot.movements = None;
        }
    }
    let delivered = finish(prepared.frame, prepared.cursor, fresh)?;
    if let Some(runtime) = &config.native_views {
        runtime.archive_after_delivery(
            repository,
            prepared.actor,
            prepared
                .access
                .as_ref()
                .and_then(|access| access.pending_archive()),
        );
    }
    Ok(delivered)
}
fn finish(
    frame: PlayerStreamFrame,
    cursor: IssuedNativeCursor,
    actor: RequestActor,
) -> Outcome<Delivered> {
    let bytes = encode(&frame)?;
    actor
        .ensure_unexpired()
        .map_err(|e| Box::new(actor_error(e)))?;
    Ok(Delivered {
        bytes,
        cursor,
        actor,
    })
}
/// Lightweight check whether the game's accepted cut has moved since `prior`.
/// Avoids running full projection and emitting duplicate 256 KiB frames when idle.
enum RevisionCheck {
    Unchanged(RequestActor),
    Changed,
}

fn check_revision_changed(
    config: &ApiConfig,
    read_cache: &shared_read_cache::SharedReadCache,
    token: &str,
    scope: &PlayerViewRequest,
    prior: &IssuedNativeCursor,
) -> Outcome<RevisionCheck> {
    let actor = read_cache
        .resolve_actor_result(config, token)
        .map_err(|e| Box::new(actor_error(e)))?;
    if actor.account().is_none() {
        return Err(Box::new(fail(
            StatusCode::CONFLICT,
            "account",
            "unavailable",
        )));
    }
    if let Some(runtime) = &config.native_views
        && let Some(ram_rev) = runtime.ram_current_revision(scope.game_id)
    {
        if ram_rev == prior.cursor().basis.revision.get() {
            return Ok(RevisionCheck::Unchanged(actor));
        }
        return Ok(RevisionCheck::Changed);
    }
    let repository = delivery::repository(config, "spellwake-native-stream-check")?;
    match repository
        .human_access(&actor, scope.game_id, scope.context_id)
        .map_err(|_| unavailable_failure())?
    {
        NativeHumanAccessOutcome::Granted(current) => {
            if current.basis() == prior.cursor().basis {
                Ok(RevisionCheck::Unchanged(actor))
            } else {
                Ok(RevisionCheck::Changed)
            }
        }
        NativeHumanAccessOutcome::Unauthorized => {
            Err(Box::new(actor_error(ActorError::Unauthorized)))
        }
        NativeHumanAccessOutcome::Unavailable => {
            Err(Box::new(fail(StatusCode::NOT_FOUND, "game", "unavailable")))
        }
    }
}

async fn wait_for_shutdown(rx: &mut tokio::sync::watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
    std::future::pending::<()>().await;
}

#[derive(Debug, PartialEq, Eq)]
enum StreamEvent {
    Shutdown,
    Update,
    Keepalive,
}

async fn wait_for_stream_event(
    updates: &mut Option<tokio::sync::broadcast::Receiver<u64>>,
    shutdown: &mut tokio::sync::watch::Receiver<bool>,
) -> StreamEvent {
    // Match clients drop a silent stream after 15s (three missed heartbeats).
    const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);
    tokio::select! {
        biased;
        _ = wait_for_shutdown(shutdown) => StreamEvent::Shutdown,
        received = async {
            match updates.as_mut() {
                Some(rx) => rx.recv().await,
                None => std::future::pending().await,
            }
        } => match received {
            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => StreamEvent::Update,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                *updates = None;
                StreamEvent::Keepalive
            }
        },
        _ = tokio::time::sleep(KEEPALIVE_INTERVAL) => StreamEvent::Keepalive,
    }
}

async fn next(
    state: Option<StreamState>,
) -> Option<(Result<Bytes, Infallible>, Option<StreamState>)> {
    let mut state = state?;
    if *state.shutdown.borrow() {
        return None;
    }
    let token = state.token.clone();
    if let Some(first) = state.first.take() {
        let delivered = if state.api.read_cache.is_enabled() {
            // The initial frame was just prepared and verified immediately before headers.
            // Skip duplicate presentation + access re-query on the hot path while still
            // re-verifying token expiry before yielding bytes.
            match finish(first.frame, first.cursor, first.actor) {
                Ok(delivered) => delivered,
                Err(failure) => return Some((Ok(terminal(*failure).await), None)),
            }
        } else {
            // Deferred until the FIRST body poll, even after a successful preflight.
            let renew_cache = state.api.read_cache.clone();
            let delivery = state
                .api
                .blocking_value(move |config| renew(config, &renew_cache, &token, first))
                .await;
            match delivery {
                Ok(Ok(delivered)) => delivered,
                Ok(Err(failure)) => return Some((Ok(terminal(*failure).await), None)),
                Err(()) => return Some((Ok(terminal(unavailable()).await), None)),
            }
        };
        if let Err(error) = delivered.actor.ensure_unexpired() {
            return Some((Ok(terminal(actor_error(error)).await), None));
        }
        state.last_actor = delivered.actor;
        state.last_reconciled = std::time::Instant::now();
        state.previous = Some(delivered.cursor);
        return Some((Ok(delivered.bytes), Some(state)));
    }

    if state.started_at.elapsed() >= MAX_STREAM_LIFETIME || *state.shutdown.borrow() {
        return None;
    }

    // Keep the idle database check independent of the wire heartbeat.
    const IDLE_RECONCILE_INTERVAL: Duration = Duration::from_secs(120);
    let pushed = match wait_for_stream_event(&mut state.updates, &mut state.shutdown).await {
        StreamEvent::Shutdown => return None,
        StreamEvent::Update => true,
        StreamEvent::Keepalive => false,
    };
    let prior = state.previous.take()?;
    if !pushed {
        if state.api.read_cache.is_enabled()
            && state.last_reconciled.elapsed() < IDLE_RECONCILE_INTERVAL
        {
            if let Err(error) = state.last_actor.ensure_unexpired() {
                return Some((Ok(terminal(actor_error(error)).await), None));
            }
            state.previous = Some(prior);
            return Some((Ok(Bytes::from_static(b": keepalive\n\n")), Some(state)));
        }
        let check_token = token.clone();
        let check_scope = state.scope.clone();
        let check_prior = prior.clone();
        let check_cache = state.api.read_cache.clone();
        match state
            .api
            .blocking_value(move |config| {
                check_revision_changed(
                    config,
                    &check_cache,
                    &check_token,
                    &check_scope,
                    &check_prior,
                )
            })
            .await
        {
            Ok(Ok(RevisionCheck::Unchanged(actor))) => {
                if let Err(error) = actor.ensure_unexpired() {
                    return Some((Ok(terminal(actor_error(error)).await), None));
                }
                state.last_actor = actor;
                state.last_reconciled = std::time::Instant::now();
                state.previous = Some(prior);
                return Some((Ok(Bytes::from_static(b": keepalive\n\n")), Some(state)));
            }
            Ok(Ok(RevisionCheck::Changed)) => {}
            Ok(Err(failure)) => return Some((Ok(terminal(*failure).await), None)),
            Err(()) => return Some((Ok(terminal(unavailable()).await), None)),
        }
    }

    let scope = state.scope.clone();
    let prep_cache = state.api.read_cache.clone();
    let delivery = state
        .api
        .blocking_value(move |config| {
            let prepared = prepare(
                config,
                &prep_cache,
                &token,
                &scope,
                Previous::Yielded(prior),
            )?;
            finish(prepared.frame, prepared.cursor, prepared.actor)
        })
        .await;
    let delivered = match delivery {
        Ok(Ok(delivered)) => delivered,
        Ok(Err(failure)) => return Some((Ok(terminal(*failure).await), None)),
        Err(()) => return Some((Ok(terminal(unavailable()).await), None)),
    };
    // A blocking result may wait to be polled. Check again after that scheduling
    // delay, immediately before server application yield, without another await.
    if let Err(error) = delivered.actor.ensure_unexpired() {
        return Some((Ok(terminal(actor_error(error)).await), None));
    }
    state.last_actor = delivered.actor;
    state.last_reconciled = std::time::Instant::now();
    state.previous = Some(delivered.cursor);
    Some((Ok(delivered.bytes), Some(state)))
}
struct BoundedBytes(Vec<u8>);
impl Write for BoundedBytes {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_FRAME_BYTES.saturating_sub(self.0.len()) {
            return Err(std::io::Error::other("stream record limit"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn encode(frame: &PlayerStreamFrame) -> Outcome<Bytes> {
    let mut bytes = BoundedBytes(Vec::new());
    serde_json::to_writer(&mut bytes, &ApiResponse::Success { data: frame })
        .map_err(|_| unavailable_failure())?;
    Ok(sse(&bytes.0))
}
fn sse(json: &[u8]) -> Bytes {
    let mut bytes = Vec::with_capacity(json.len() + 8);
    bytes.extend_from_slice(b"data: ");
    bytes.extend_from_slice(json);
    bytes.extend_from_slice(b"\n\n");
    bytes.into()
}
async fn terminal(response: Response) -> Bytes {
    // Only this module's already-safe ordinary API responses enter this adapter.
    match to_bytes(response.into_body(), MAX_FRAME_BYTES).await {
        Ok(bytes) => sse(&bytes),
        Err(_) => sse(br#"{"status":"error","message":"Application service is temporarily unavailable","code":"unavailable"}"#),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serialization_limit_is_atomic_and_sse_uses_only_a_data_record() {
        let mut writer = BoundedBytes(Vec::new());
        writer.write_all(&vec![b'x'; MAX_FRAME_BYTES]).unwrap();
        assert!(writer.write_all(b"y").is_err());
        assert_eq!(writer.0.len(), MAX_FRAME_BYTES);
        let json = br#"{"status":"fail","data":{"session":"unauthorized"}}"#;
        let record = sse(json);
        assert_eq!(&record[..6], b"data: ");
        assert_eq!(&record[6..record.len() - 2], json);
        assert_eq!(&record[record.len() - 2..], b"\n\n");
    }
    #[tokio::test]
    async fn terminal_preserves_the_safe_api_envelope() {
        let record = terminal(fail(StatusCode::CONFLICT, "basis", "stale")).await;
        let value: Value = serde_json::from_slice(&record[6..record.len() - 2]).unwrap();
        assert_eq!(value, json!({"status":"fail","data":{"basis":"stale"}}));
    }

    #[tokio::test]
    async fn idle_stream_keeps_both_kinds_of_waiter_ahead_of_the_player_watchdog() {
        let (shutdown, mut first) = tokio::sync::watch::channel(false);
        let mut second = first.clone();
        let (updates, rx) = tokio::sync::broadcast::channel(1);
        let mut subscribed = Some(rx);
        let mut idle = None;
        // Even one missed tick must leave time to recover before the 15s watchdog.
        let ticks = tokio::time::timeout(Duration::from_millis(7500), async {
            tokio::join!(
                wait_for_stream_event(&mut subscribed, &mut first),
                wait_for_stream_event(&mut idle, &mut second)
            )
        })
        .await
        .expect("live clients will abort a quiet stream before its next heartbeat");
        assert_eq!(ticks, (StreamEvent::Keepalive, StreamEvent::Keepalive));
        updates.send(1).unwrap();
        assert_eq!(
            wait_for_stream_event(&mut subscribed, &mut first).await,
            StreamEvent::Update
        );
        updates.send(2).unwrap();
        shutdown.send(true).unwrap();
        assert_eq!(
            wait_for_stream_event(&mut subscribed, &mut first).await,
            StreamEvent::Shutdown
        );
    }

    #[tokio::test]
    async fn wait_for_shutdown_resolves_immediately_when_signaled() {
        let (tx, mut rx) = tokio::sync::watch::channel(false);
        let waiter = tokio::spawn(async move {
            wait_for_shutdown(&mut rx).await;
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiter.is_finished());
        tx.send(true).expect("send shutdown");
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("shutdown waiter resolves promptly")
            .expect("waiter task ok");
    }

    #[tokio::test]
    async fn wait_for_shutdown_stays_pending_when_sender_dropped_without_true() {
        let (tx, mut rx) = tokio::sync::watch::channel(false);
        drop(tx);
        let timed_out =
            tokio::time::timeout(Duration::from_millis(30), wait_for_shutdown(&mut rx)).await;
        assert!(timed_out.is_err());
    }
}
