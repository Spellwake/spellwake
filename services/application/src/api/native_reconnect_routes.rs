//! Independently observed issued snapshot/cursor and original receipts, never a resubmission.
use super::native_delivery_routes as delivery;
use super::*;
use crate::{
    native_game::NativeReadOutcome,
    player_wire::{PlayerReconnect, PlayerReconnectRequest, PlayerViewRequest},
};

pub(super) async fn read(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, query) =
        match delivery::parse::<PlayerReconnectRequest>(path, request, |q, game| {
            q.receipts.game_id == game && q.receipts.validate().is_ok()
        })
        .await
        {
            Ok(parsed) => parsed,
            Err(response) => return *response,
        };
    let cache = state.read_cache.clone();
    let result = state
        .blocking_value(move |config| {
            let ram_fast_eligible = config
                .native_views
                .as_ref()
                .is_some_and(|runtime| runtime.is_ram_live_enabled())
                && query.receipts.outstanding.is_empty()
                && query
                    .cursor
                    .as_ref()
                    .is_none_or(|cursor| cursor.token.as_str().starts_with("n1."));
            let actor = if ram_fast_eligible {
                cache
                    .resolve_actor_result(config, &token)
                    .map_err(|e| Box::new(actor_error(e)))?
            } else {
                let auth = match config.actor() {
                    Ok(auth) => auth,
                    Err(e) => return Err(Box::new(actor_error(e))),
                };
                match auth.resolve(&token) {
                    Ok(actor) => actor,
                    Err(e) => return Err(Box::new(actor_error(e))),
                }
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
            let repository = match delivery::repository(config, "spellwake-native-reconnect") {
                Ok(repo) => repo,
                Err(response) => return Err(response),
            };
            if ram_fast_eligible {
                match runtime.ram_human_view(
                    &repository,
                    config.native_host_owner.as_ref(),
                    &actor,
                    query.receipts.game_id,
                    query.receipts.context_id,
                    false,
                ) {
                    Ok(Some(ram)) => {
                        let public = crate::native_game::IssuedNativeCursor::from_ram(
                            ram.snapshot.basis.clone(),
                            ram.viewer_seat_id,
                            ram.through_event_sequence.clone(),
                        )
                        .cursor();
                        let previous_public = match &query.cursor {
                            None => None,
                            Some(requested) => {
                                let expected = crate::native_game::IssuedNativeCursor::from_ram(
                                    requested.basis.clone(),
                                    ram.viewer_seat_id,
                                    requested.through_event_sequence.clone(),
                                )
                                .cursor();
                                if expected.token == requested.token
                                    && requested.basis.game_id == public.basis.game_id
                                    && requested.basis.context_id == public.basis.context_id
                                    && requested.basis.epoch == public.basis.epoch
                                {
                                    Some(expected)
                                } else {
                                    let fresh = actor.ensure_unexpired().map(|()| actor.clone());
                                    return delivery::guard(
                                        &actor,
                                        fresh,
                                        fail(StatusCode::CONFLICT, "cursor", "unavailable"),
                                    );
                                }
                            }
                        };
                        let response = if query
                            .validate(ram.viewer_seat_id, previous_public.as_ref())
                            .is_err()
                            || public.basis != ram.snapshot.basis
                            || public.through_event_sequence != ram.snapshot.through_event_sequence
                        {
                            unavailable()
                        } else if previous_public.as_ref().is_some_and(|previous| {
                            public.validate_progress_from(previous).is_err()
                        }) {
                            fail(StatusCode::CONFLICT, "cursor", "unavailable")
                        } else {
                            let snapshot = native_view_routes::participant_snapshot(ram.snapshot);
                            success(PlayerReconnect {
                                snapshot,
                                cursor: public,
                                receipts: Vec::new(),
                            })
                        };
                        let fresh = actor.ensure_unexpired().map(|()| actor.clone());
                        return delivery::guard(&actor, fresh, response);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let fresh = actor.ensure_unexpired().map(|()| actor.clone());
                        return delivery::guard(&actor, fresh, delivery::source_error(&error));
                    }
                }
            }
            let auth = match config.actor() {
                Ok(auth) => auth,
                Err(e) => return Err(Box::new(actor_error(e))),
            };
            if let Err(error) = runtime.flush_live_game(&repository, query.receipts.game_id) {
                return delivery::guard(
                    &actor,
                    auth.resolve(&token),
                    delivery::source_error(&error),
                );
            }
            let scope = PlayerViewRequest {
                game_id: query.receipts.game_id,
                context_id: query.receipts.context_id,
            };
            let mut pending = None;
            match runtime.with_human_view(&repository, &actor, &scope, |access, _, issued| {
                let previous_public = match &query.cursor {
                    None => None,
                    Some(requested) => match repository.read_human_cursor(access, requested)? {
                        Some(previous) => Some(previous.cursor()),
                        None if runtime.is_ram_live_enabled()
                            && requested.token.as_str().starts_with("n1.") =>
                        {
                            let expected = crate::native_game::IssuedNativeCursor::from_ram(
                                requested.basis.clone(),
                                access.viewer_seat_id(),
                                requested.through_event_sequence.clone(),
                            );
                            let expected_public = expected.cursor();
                            if expected_public.token == requested.token
                                && requested.basis.game_id == access.basis().game_id
                                && requested.basis.context_id == access.basis().context_id
                                && requested.basis.epoch == access.basis().epoch
                            {
                                Some(expected_public)
                            } else {
                                return Ok((
                                    fail(StatusCode::CONFLICT, "cursor", "unavailable"),
                                    auth.resolve(&token),
                                ));
                            }
                        }
                        None => {
                            return Ok((
                                fail(StatusCode::CONFLICT, "cursor", "unavailable"),
                                auth.resolve(&token),
                            ));
                        }
                    },
                };
                if query
                    .validate(access.viewer_seat_id(), previous_public.as_ref())
                    .is_err()
                {
                    return Ok((unavailable(), auth.resolve(&token)));
                }
                let cursor = repository.issue_human_snapshot_cursor(&issued)?;
                cursor.validate_current(access)?;
                let public = cursor.cursor();
                if previous_public
                    .as_ref()
                    .is_some_and(|previous| public.validate_progress_from(previous).is_err())
                {
                    return Ok((
                        fail(StatusCode::CONFLICT, "cursor", "unavailable"),
                        auth.resolve(&token),
                    ));
                }
                let response = match repository.read_human_receipts(&actor, &query.receipts)? {
                    ApiResponse::Success { data } => {
                        if query
                            .receipts
                            .validate_receipts(&data, access.viewer_seat_id())
                            .is_err()
                            || public.basis != issued.view().snapshot().basis
                            || public.through_event_sequence
                                != issued.view().snapshot().through_event_sequence
                        {
                            unavailable()
                        } else {
                            // The owned snapshot is moved ONLY from the sealed actual SQL-winning
                            // View. Its loader already checked native projection/registry facts;
                            // never manufacture PlayerProjectionFacts from response/request copies.
                            pending = access.pending_archive();
                            let mut snapshot = native_view_routes::participant_snapshot(
                                issued.view().snapshot().clone(),
                            );
                            runtime.attach_movements_for_scope_deferred(
                                issued.view().scope(),
                                &mut snapshot,
                                crate::native_game::NativeDisclosure::LiveParticipant,
                                None,
                                false,
                                crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                            );
                            success(PlayerReconnect {
                                snapshot,
                                cursor: public,
                                receipts: data,
                            })
                        }
                    }
                    ApiResponse::Fail { data } => receipt_failure(data),
                    ApiResponse::Error { .. } => unavailable(),
                };
                // The common View scope renews the complete native source AFTER this
                // Auth call, including error branches. No cursor becomes authority.
                Ok((response, auth.resolve(&token)))
            }) {
                Ok(NativeReadOutcome::Ready((response, fresh))) => {
                    let guarded = delivery::guard(&actor, fresh, response)?;
                    runtime.archive_after_delivery(repository, actor, pending);
                    Ok(guarded)
                }
                Ok(NativeReadOutcome::Refused(reason)) => Err(Box::new(delivery::refusal(reason))),
                Err(error) => Err(Box::new(delivery::source_error(&error))),
            }
        })
        .await;
    delivery::publish(result)
}

fn receipt_failure(data: BTreeMap<String, String>) -> Response {
    if data.len() != 1 {
        return unavailable();
    }
    let Some((field, reason)) = data.iter().next() else {
        return unavailable();
    };
    let status = match (field.as_str(), reason.as_str()) {
        ("session", "unauthorized") => StatusCode::UNAUTHORIZED,
        ("game", "unavailable") => StatusCode::NOT_FOUND,
        ("request", "conflict") => StatusCode::CONFLICT,
        ("request", "invalid") => StatusCode::BAD_REQUEST,
        _ => return unavailable(),
    };
    (status, Json(ApiResponse::<Value>::Fail { data })).into_response()
}
