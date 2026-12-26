//! Original human intent only; trusted native resources and SQL own preparation.
use super::*;
use crate::{
    commands::CommandDisposition,
    native_game::{
        NativeGameRuntime, NativeHumanAccessOutcome, NativeReadOutcome, NativeSourceRepository,
        RamCommandOutcome, legal_surface::MAX_CAST_BATCH_TAPS,
    },
    player_wire::{
        MAX_PLAYER_WIRE_BYTES, PlayerBasis, PlayerCommand, PlayerCommandAck, PlayerReceipt,
        PlayerReceiptQuery, PlayerSnapshot, PlayerViewRequest,
    },
};
use std::collections::BTreeSet;

/// Opt-in `Accept` media type instructing command endpoints to attach the
/// viewer's post-command `PlayerSnapshot` alongside the accepted `PlayerCommandAck`.
/// Callers sending standard `Accept: application/json` receive exact `PlayerCommandAck`.
const COMMAND_VIEW_MEDIA_TYPE: &str = "application/vnd.spellwake.command-view+json";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlayerCastBatchRequest {
    commands: Vec<PlayerCommand>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayerCommandWithView {
    request_id: Uuid,
    actor_seat_id: Uuid,
    basis: PlayerBasis,
    snapshot: Box<PlayerSnapshot>,
}

fn wants_command_view(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| {
            value
                .split(',')
                .map(|item| item.split(';').next().unwrap_or("").trim())
                .any(|media| media.eq_ignore_ascii_case(COMMAND_VIEW_MEDIA_TYPE))
        })
}

pub(super) async fn execute(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    let wants_view = wants_command_view(request.headers());
    let game = match identifier(path) {
        Ok(game) => game,
        Err(reason) => return fail(StatusCode::BAD_REQUEST, "game", reason),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let original: PlayerCommand = match to_bytes(request.into_body(), MAX_PLAYER_WIRE_BYTES)
        .await
        .ok()
        .and_then(|bytes| parse_object(&bytes).ok())
    {
        Some(command) => command,
        None => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if original.basis.game_id != game || original.validate().is_err() {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    let read_cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            #[cfg(debug_assertions)]
            if !config.developer_tools
                && matches!(
                    original.action,
                    crate::player_wire::PlayerAction::Developer { .. }
                )
            {
                return fail(StatusCode::FORBIDDEN, "action", "not permitted");
            }
            let actor = match read_cache.resolve_actor(config, &token) {
                Ok(actor) => actor,
                Err(resp) => return resp,
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let backend = match BackendConfig::new(&config.base, &config.secret_key).and_then(|c| {
                BackendClient::new(c, "spellwake-native-command", Duration::from_secs(60))
            }) {
                Ok(backend) => backend,
                Err(_) => return unavailable(),
            };
            let repository = NativeSourceRepository::new(backend.clone());
            if let (Some(runtime), Some(owner)) = (&config.native_views, &config.native_host_owner)
                && runtime.is_ram_live_enabled()
            {
                match runtime.ram_command_current(&repository, &actor, owner, &original, wants_view)
                {
                    Ok(RamCommandOutcome::Handled { response, snapshot }) => {
                        return reply_ram_command(response, snapshot);
                    }
                    Ok(RamCommandOutcome::Unavailable) => {
                        return fail(StatusCode::NOT_FOUND, "game", "unavailable");
                    }
                    Ok(RamCommandOutcome::NotRamEligible) => {}
                    Err(error) => {
                        tracing::warn!(game = %game, error = ?error, "ram_command_current failed");
                        return native_delivery_routes::source_error(&error);
                    }
                }
            }
            if !read_cache.is_enabled() {
                match repository.human_original(&actor, &original) {
                    Ok(Some(response)) => {
                        return reply_with_optional_view(
                            response,
                            wants_view,
                            config,
                            &read_cache,
                            config.native_views.as_ref(),
                            repository,
                            &actor,
                            &token,
                        );
                    }
                    Ok(None) => {}
                    Err(_) => return unavailable(),
                }
            }
            let access = match repository.human_access(
                &actor,
                original.basis.game_id,
                original.basis.context_id,
            ) {
                Ok(NativeHumanAccessOutcome::Granted(access)) => access,
                Ok(NativeHumanAccessOutcome::Unauthorized) => {
                    return fail(StatusCode::UNAUTHORIZED, "session", "unauthorized");
                }
                Ok(NativeHumanAccessOutcome::Unavailable) => {
                    return fail(StatusCode::NOT_FOUND, "game", "unavailable");
                }
                Err(_) => return unavailable(),
            };
            let current = access.basis();
            if original.basis.epoch != current.epoch || original.basis.revision > current.revision {
                // Invalid source is an admission refusal, not a fake stored rejection.
                return fail(StatusCode::CONFLICT, "basis", "invalid");
            }
            if original.basis != current || !access.active() {
                return match repository.submit_human_stale(&actor, &access, &original) {
                    Ok(response) => reply(response),
                    Err(_) => unavailable(),
                };
            }
            let (Some(runtime), Some(owner)) = (&config.native_views, &config.native_host_owner)
            else {
                return unavailable();
            };
            #[cfg(debug_assertions)]
            if let crate::player_wire::PlayerAction::Developer { change } = &original.action {
                match developer_routes::permitted(&backend, runtime, game, &actor, change) {
                    Ok(true) => {}
                    Ok(false) => return fail(StatusCode::FORBIDDEN, "action", "not permitted"),
                    Err(_) => return unavailable(),
                }
            }
            match runtime.command_current_checked(&repository, &actor, owner, &access, &original) {
                Ok(response) => reply_with_optional_view(
                    response,
                    wants_view,
                    config,
                    &read_cache,
                    Some(runtime),
                    repository,
                    &actor,
                    &token,
                ),
                Err(error) => {
                    tracing::warn!(game = %game, error = ?error, "command_current_checked failed");
                    native_delivery_routes::source_error(&error)
                }
            }
        })
        .await
}

/// `POST /v1/games/{game}/cast-batch`: atomically pre-validate 0..=64 own mana
/// activations followed by one cast/activation, committing in a single client roundtrip.
pub(super) async fn execute_batch(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(error) => return actor_error(error),
    };
    let wants_view = wants_command_view(request.headers());
    let game = match identifier(path) {
        Ok(game) => game,
        Err(reason) => return fail(StatusCode::BAD_REQUEST, "game", reason),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let batch: PlayerCastBatchRequest = match to_bytes(request.into_body(), MAX_PLAYER_WIRE_BYTES)
        .await
        .ok()
        .and_then(|bytes| parse_object(&bytes).ok())
    {
        Some(batch) => batch,
        None => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if !valid_cast_batch_request(&batch.commands, game) {
        return fail(StatusCode::BAD_REQUEST, "request", "invalid");
    }
    let commands = batch.commands;
    let read_cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let actor = match read_cache.resolve_actor(config, &token) {
                Ok(actor) => actor,
                Err(resp) => return resp,
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let backend = match BackendConfig::new(&config.base, &config.secret_key).and_then(|c| {
                BackendClient::new(c, "spellwake-native-cast-batch", Duration::from_secs(60))
            }) {
                Ok(backend) => backend,
                Err(_) => return unavailable(),
            };
            let repository = NativeSourceRepository::new(backend);
            if let (Some(runtime), Some(owner)) = (&config.native_views, &config.native_host_owner)
                && runtime.is_ram_live_enabled()
            {
                match runtime.ram_cast_batch(&repository, &actor, owner, &commands, wants_view) {
                    Ok(RamCommandOutcome::Handled { response, snapshot }) => {
                        return reply_ram_command(response, snapshot);
                    }
                    Ok(RamCommandOutcome::Unavailable) => {
                        return fail(StatusCode::NOT_FOUND, "game", "unavailable");
                    }
                    Ok(RamCommandOutcome::NotRamEligible) => {}
                    Err(error) => {
                        tracing::warn!(game = %game, error = ?error, "ram_cast_batch failed");
                        return native_delivery_routes::source_error(&error);
                    }
                }
            }
            let first = &commands[0];
            let Some(query) = cast_batch_receipt_query(&commands) else {
                return fail(StatusCode::BAD_REQUEST, "basis", "invalid");
            };
            match repository.read_human_receipts(&actor, &query) {
                Ok(ApiResponse::Success { data }) => {
                    if let Some(response) = cast_batch_receipt(data) {
                        return reply_with_optional_view(
                            response,
                            wants_view,
                            config,
                            &read_cache,
                            config.native_views.as_ref(),
                            repository,
                            &actor,
                            &token,
                        );
                    }
                }
                Ok(ApiResponse::Fail { data }) => return reply(ApiResponse::Fail { data }),
                Ok(ApiResponse::Error { .. }) => return unavailable(),
                Err(error) => {
                    tracing::warn!(game = %game, error = ?error, "cast-batch read_human_receipts failed");
                    return unavailable();
                }
            }
            let access = match repository.human_access(
                &actor,
                first.basis.game_id,
                first.basis.context_id,
            ) {
                Ok(NativeHumanAccessOutcome::Granted(access)) => access,
                Ok(NativeHumanAccessOutcome::Unauthorized) => {
                    return fail(StatusCode::UNAUTHORIZED, "session", "unauthorized");
                }
                Ok(NativeHumanAccessOutcome::Unavailable) => {
                    return fail(StatusCode::NOT_FOUND, "game", "unavailable");
                }
                Err(error) => {
                    tracing::warn!(game = %game, error = ?error, "cast-batch human_access failed");
                    return unavailable();
                }
            };
            let current = access.basis();
            if first.basis.epoch != current.epoch || first.basis.revision > current.revision {
                return fail(StatusCode::CONFLICT, "basis", "invalid");
            }
            if first.basis != current || !access.active() {
                return fail(StatusCode::CONFLICT, "basis", "stale");
            }
            let (Some(runtime), Some(owner)) = (&config.native_views, &config.native_host_owner)
            else {
                return unavailable();
            };
            match runtime.human_cast_batch_checked(&repository, &actor, owner, &access, &commands) {
                Ok(response) => reply_with_optional_view(
                    response,
                    wants_view,
                    config,
                    &read_cache,
                    Some(runtime),
                    repository,
                    &actor,
                    &token,
                ),
                Err(error) => {
                    tracing::warn!(game = %game, error = ?error, "cast-batch human_cast_batch_checked failed");
                    native_delivery_routes::source_error(&error)
                }
            }
        })
        .await
}

// The wire submits a single source basis. Durable receipts advance by one
// revision per accepted step, while retaining the original request and handles.
fn cast_batch_receipt_query(commands: &[PlayerCommand]) -> Option<PlayerReceiptQuery> {
    let first = commands.first()?;
    let mut outstanding = commands.to_vec();
    let mut revision = first.basis.revision.get();
    for command in &mut outstanding {
        command.basis.revision = revision.into();
        revision = revision.checked_add(1)?;
    }
    Some(PlayerReceiptQuery {
        game_id: first.basis.game_id,
        context_id: first.basis.context_id,
        outstanding,
    })
}

// SQL has already authenticated and correlated every original. Never execute
// a mixed retry or report the last command of a different batch as success.
fn cast_batch_receipt(receipts: Vec<PlayerReceipt>) -> Option<ApiResponse<PlayerCommandAck>> {
    if receipts
        .iter()
        .all(|receipt| matches!(receipt.disposition, CommandDisposition::Unknown))
    {
        return None;
    }
    let mut ack = None;
    for receipt in receipts {
        match receipt.disposition {
            CommandDisposition::Accepted { ack: accepted } => ack = Some(accepted),
            CommandDisposition::Rejected { errors } => {
                return Some(ApiResponse::Fail { data: errors });
            }
            CommandDisposition::Unknown | CommandDisposition::Pending => {
                return Some(ApiResponse::Fail {
                    data: std::collections::BTreeMap::from([(
                        "request".to_owned(),
                        "conflict".to_owned(),
                    )]),
                });
            }
        }
    }
    ack.map(|data| ApiResponse::Success { data })
}

fn valid_cast_batch_request(commands: &[PlayerCommand], game: Uuid) -> bool {
    let Some(first) = commands.first() else {
        return false;
    };
    if commands.len() > MAX_CAST_BATCH_TAPS + 1 {
        return false;
    }
    let mut requests = BTreeSet::new();
    for cmd in commands {
        if cmd.basis.game_id != game
            || cmd.basis != first.basis
            || cmd.validate().is_err()
            || !requests.insert(cmd.request_id)
        {
            return false;
        }
        #[cfg(debug_assertions)]
        if matches!(
            cmd.action,
            crate::player_wire::PlayerAction::Developer { .. }
        ) {
            return false;
        }
    }
    true
}

fn reply_ram_command(
    response: ApiResponse<PlayerCommandAck>,
    snapshot: Option<Box<PlayerSnapshot>>,
) -> Response {
    if let (ApiResponse::Success { data: ack }, Some(snapshot)) = (&response, snapshot) {
        let mut snap = native_view_routes::participant_snapshot(*snapshot);
        let mut payload = ApiResponse::Success {
            data: PlayerCommandWithView {
                request_id: ack.request_id,
                actor_seat_id: ack.actor_seat_id,
                basis: ack.basis.clone(),
                snapshot: Box::new(snap.clone()),
            },
        };
        let encoded = serde_json::to_vec(&payload).ok().and_then(|body| {
            if body.len() <= MAX_PLAYER_WIRE_BYTES {
                Some(body)
            } else {
                snap.movements = Some(crate::native_game::movements::reset_movement_batch(
                    snap.through_event_sequence.clone(),
                    crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                ));
                payload = ApiResponse::Success {
                    data: PlayerCommandWithView {
                        request_id: ack.request_id,
                        actor_seat_id: ack.actor_seat_id,
                        basis: ack.basis.clone(),
                        snapshot: Box::new(snap),
                    },
                };
                serde_json::to_vec(&payload)
                    .ok()
                    .filter(|fallback| fallback.len() <= MAX_PLAYER_WIRE_BYTES)
            }
        });
        if let Some(body) = encoded {
            return (
                StatusCode::ACCEPTED,
                [(header::CONTENT_TYPE, "application/json")],
                body,
            )
                .into_response();
        }
    }
    reply(response)
}

#[allow(clippy::too_many_arguments)]
fn reply_with_optional_view(
    response: ApiResponse<PlayerCommandAck>,
    wants_view: bool,
    config: &ApiConfig,
    read_cache: &shared_read_cache::SharedReadCache,
    runtime: Option<&std::sync::Arc<NativeGameRuntime>>,
    repository: NativeSourceRepository,
    actor: &RequestActor,
    token: &str,
) -> Response {
    if !wants_view {
        return reply(response);
    }
    let ApiResponse::Success { data: ack } = response else {
        return reply(response);
    };
    let Some(runtime) = runtime else {
        return reply(ApiResponse::Success { data: ack });
    };
    let query = PlayerViewRequest {
        game_id: ack.basis.game_id,
        context_id: ack.basis.context_id,
    };
    let outcome = runtime.with_human_view_options(
        &repository,
        actor,
        &query,
        read_cache.is_enabled(),
        |access, _, issued| {
            let mut snapshot =
                native_view_routes::participant_snapshot(issued.view().snapshot().clone());
            runtime.attach_movements_for_scope_deferred(
                issued.view().scope(),
                &mut snapshot,
                crate::native_game::NativeDisclosure::LiveParticipant,
                None,
                true,
                crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
            );
            let fresh = read_cache.resolve_actor_result(config, token);
            Ok((snapshot, fresh, access.pending_archive()))
        },
    );
    if let Ok(NativeReadOutcome::Ready((mut snapshot, fresh, pending))) = outcome
        && let Ok(verified) = native_delivery_routes::verified_actor(actor, fresh)
    {
        let mut payload = ApiResponse::Success {
            data: PlayerCommandWithView {
                request_id: ack.request_id,
                actor_seat_id: ack.actor_seat_id,
                basis: ack.basis.clone(),
                snapshot: Box::new(snapshot.clone()),
            },
        };
        let encoded = serde_json::to_vec(&payload).ok().and_then(|body| {
            if body.len() <= MAX_PLAYER_WIRE_BYTES {
                Some(body)
            } else {
                snapshot.movements = Some(crate::native_game::movements::reset_movement_batch(
                    snapshot.through_event_sequence.clone(),
                    crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                ));
                payload = ApiResponse::Success {
                    data: PlayerCommandWithView {
                        request_id: ack.request_id,
                        actor_seat_id: ack.actor_seat_id,
                        basis: ack.basis.clone(),
                        snapshot: Box::new(snapshot),
                    },
                };
                serde_json::to_vec(&payload)
                    .ok()
                    .filter(|fallback| fallback.len() <= MAX_PLAYER_WIRE_BYTES)
            }
        });
        if let Some(body) = encoded {
            runtime.archive_after_delivery(repository, verified, pending);
            return (
                StatusCode::ACCEPTED,
                [(header::CONTENT_TYPE, "application/json")],
                body,
            )
                .into_response();
        }
    }
    reply(ApiResponse::Success { data: ack })
}

fn reply(response: ApiResponse<PlayerCommandAck>) -> Response {
    match response {
        ApiResponse::Success { data } => {
            (StatusCode::ACCEPTED, Json(ApiResponse::Success { data })).into_response()
        }
        ApiResponse::Fail { data } => {
            let code =
                if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") {
                    StatusCode::UNAUTHORIZED
                } else if data.len() == 1
                    && (data.get("game").is_some_and(|v| v == "unavailable")
                        || data.get("actor").is_some_and(|v| v == "unavailable"))
                {
                    StatusCode::NOT_FOUND
                } else {
                    StatusCode::CONFLICT
                };
            (code, Json(ApiResponse::<PlayerCommandAck>::Fail { data })).into_response()
        }
        ApiResponse::Error { .. } => unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_wire::{NativeRevision, PlayerAction};

    #[test]
    fn command_view_opt_in_matches_exact_vendor_media_type() {
        let mut headers = axum::http::HeaderMap::new();
        assert!(!wants_command_view(&headers));

        headers.insert(header::ACCEPT, "application/json".parse().unwrap());
        assert!(!wants_command_view(&headers));

        headers.insert(
            header::ACCEPT,
            "application/vnd.spellwake.command-view+json; q=1.0, application/json"
                .parse()
                .unwrap(),
        );
        assert!(wants_command_view(&headers));
    }

    #[test]
    fn cast_batch_receipts_follow_each_tap_and_never_replay_a_partial_retry() {
        let basis = PlayerBasis {
            game_id: Uuid::from_u128(1),
            context_id: Uuid::from_u128(2),
            epoch: 0.into(),
            revision: 4.into(),
        };
        let mut commands: Vec<_> = (10..=12)
            .map(|id| PlayerCommand {
                request_id: Uuid::from_u128(id),
                basis: basis.clone(),
                action: PlayerAction::Pass {},
            })
            .collect();
        let query = cast_batch_receipt_query(&commands).unwrap();
        let actor_seat_id = Uuid::from_u128(100);
        let mut receipts: Vec<_> = query
            .outstanding
            .iter()
            .map(|original| PlayerReceipt {
                actor_seat_id,
                original: original.clone(),
                disposition: CommandDisposition::Unknown,
            })
            .collect();
        assert!(cast_batch_receipt(receipts.clone()).is_none());
        for (index, receipt) in receipts.iter_mut().enumerate() {
            assert_eq!(receipt.original.request_id, commands[index].request_id);
            assert_eq!(receipt.original.basis.revision.get(), 4 + index as u64);
            receipt.disposition = CommandDisposition::Accepted {
                ack: PlayerCommandAck {
                    request_id: receipt.original.request_id,
                    actor_seat_id,
                    basis: PlayerBasis {
                        revision: (5 + index as u64).into(),
                        ..basis.clone()
                    },
                },
            };
        }
        query.validate_receipts(&receipts, actor_seat_id).unwrap();
        assert!(
            matches!(cast_batch_receipt(receipts.clone()), Some(ApiResponse::Success { data }) if data.basis.revision.get() == 7 && data.request_id == commands[2].request_id)
        );
        receipts[1].disposition = CommandDisposition::Unknown;
        assert!(matches!(
            cast_batch_receipt(receipts),
            Some(ApiResponse::Fail { .. })
        ));
        commands[0].basis.revision = (u64::MAX - 2).into();
        assert!(cast_batch_receipt_query(&commands).is_none());
    }

    #[test]
    fn cast_batch_validation_enforces_same_basis_distinct_requests_and_bound() {
        let game = Uuid::from_u128(1);
        let basis = PlayerBasis {
            game_id: game,
            context_id: Uuid::from_u128(2),
            epoch: NativeRevision::from(1_u64),
            revision: NativeRevision::from(4_u64),
        };
        let cmd = |req: u128, basis: PlayerBasis| PlayerCommand {
            request_id: Uuid::from_u128(req),
            basis,
            action: PlayerAction::Pass {},
        };

        assert!(!valid_cast_batch_request(&[], game));
        assert!(valid_cast_batch_request(&[cmd(10, basis.clone())], game));
        // Duplicate request IDs are rejected.
        assert!(!valid_cast_batch_request(
            &[cmd(10, basis.clone()), cmd(10, basis.clone())],
            game
        ));
        // Mismatched basis revisions are rejected.
        let mut other_basis = basis.clone();
        other_basis.revision = NativeRevision::from(5_u64);
        assert!(!valid_cast_batch_request(
            &[cmd(10, basis.clone()), cmd(11, other_basis)],
            game
        ));
        // Wrong path game ID is rejected.
        assert!(!valid_cast_batch_request(
            &[cmd(10, basis.clone())],
            Uuid::from_u128(99)
        ));
        // Over-bound batches (> MAX_CAST_BATCH_TAPS + 1) are rejected.
        let oversized: Vec<_> = (1..=(MAX_CAST_BATCH_TAPS + 2))
            .map(|i| cmd(100 + i as u128, basis.clone()))
            .collect();
        assert!(!valid_cast_batch_request(&oversized, game));
    }
}
