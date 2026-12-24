//! Authenticated participant replay frames. Completed native games and
//! operational no-contest prefixes are read from the published portable
//! archive (archived and canonically published first when absent). A game in
//! progress serves only the caller's own historical seat from a fresh original
//! native walk and never publishes a manifest.
use super::*;
use crate::{
    native_game::source_reader::{
        cuts::{CutSource, HistoryCut},
        history_page::{PageScope, cut_event_facts},
        replay_archive::{REPLAY_SCHEMA, ReplayTarget},
    },
    player_wire::{
        PlayerHistoryFacts, PlayerMovementBatch, PlayerMovementContinuityMode, PlayerReplayFacts,
        PlayerReplayFrame, PlayerReplayMode, PlayerReplayRequest, PlayerReplaySchema,
        PlayerReplaySource,
    },
};

/// Replay-specific delivery result inside the common refusal envelope.
pub(crate) enum NativeReplayRead {
    /// Verified frame; the caller still renews the bearer before publication.
    Frame(Box<PlayerReplayFrame>),
    /// The mode or perspective is not permitted for this game's state.
    ModeUnavailable,
    /// The coordinate is not an accepted cut of this game.
    CoordinateUnavailable,
    /// Unknown, foreign, snapshot-purpose or other-disclosure history cursor.
    CursorUnavailable,
}
impl NativeHumanAccess {
    pub(crate) fn pending_archive(&self) -> Option<(Uuid, Uuid)> {
        if self.replay().0.is_some()
            || (self.completed_disclosure().is_none() && !self.operational_no_contest())
        {
            return None;
        }
        let basis = self.basis();
        Some((basis.game_id, basis.context_id))
    }
}

#[test]
fn only_unpublished_finished_views_start_private_archival() {
    assert!(
        NativeHumanAccess::fixture_for_outcome_test(1)
            .pending_archive()
            .is_none()
    );
    assert!(
        NativeHumanAccess::fixture_for_publication_test(1, false)
            .pending_archive()
            .is_some()
    );
    assert!(
        NativeHumanAccess::fixture_for_publication_test(1, true)
            .pending_archive()
            .is_none()
    );
}

enum ArchiveAttempt {
    Waiting,
    Finished,
}

pub(super) struct ArchiveWorker {
    runtime: std::sync::Weak<NativeGameRuntime>,
    permit: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl NativeGameRuntime {
    /// Enable background work on a server runtime, including a replacement router.
    pub(crate) fn enable_archive_worker(self: &std::sync::Arc<Self>) {
        self.archive_worker.get_or_init(|| ArchiveWorker {
            runtime: std::sync::Arc::downgrade(self),
            permit: Default::default(),
        });
    }

    // The final result can reach every participant before any of them
    // requests a terminal snapshot. A successful human commit is enough
    // to schedule a check. Only freshly verified SQL access can publish.
    pub(super) fn archive_after_commit(
        &self,
        repository: &NativeSourceRepository,
        authority: crate::native_game::source_reader::command::NativePlayerAuthority<'_>,
        terminal: bool,
    ) {
        use crate::native_game::source_reader::command::NativePlayerAuthority;
        if terminal
            && let NativePlayerAuthority::Human(actor, access) = authority
            && let Some(runtime) = self.archive_worker.get().and_then(|w| w.runtime.upgrade())
        {
            let basis = access.basis();
            tracing::info!(game = %basis.game_id, "terminal human command committed");
            runtime.archive_after_delivery(
                NativeSourceRepository::new(repository.backend.clone()),
                actor.clone(),
                Some((basis.game_id, basis.context_id)),
            );
        }
    }

    /// Start portable retention while the exact source is still installed.
    /// No delivery or disclosure occurs here. A replay read remains able to
    /// publish synchronously after a restart, overload, or failed attempt.
    pub(crate) fn archive_after_delivery(
        self: &std::sync::Arc<Self>,
        repository: NativeSourceRepository,
        actor: RequestActor,
        pending: Option<(Uuid, Uuid)>,
    ) {
        let Some((game, context)) = pending else {
            return;
        };
        let Some(worker) = self.archive_worker.get().map(|w| w.permit.clone()) else {
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            tracing::warn!(%game, "no runtime for replay retention");
            return;
        };
        let key = (game.as_u128(), context.as_u128());
        let Some(job) = self
            .replay_publications
            .reserve(key.0, key.1, actor.retention_key())
        else {
            return;
        };
        let runtime = self.clone();
        tracing::info!(%game, "queued background replay");
        handle.spawn(async move {
            let _reservation = job;
            // Game and match results arrive in separate transactions. Wait
            // outside the permit and never infer disclosure from elapsed time.
            for delay in [1, 2, 4, 8, 16] {
                tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
                let permit = worker.clone().lock_owned().await;
                let client = NativeSourceRepository::new(repository.backend.clone());
                let viewer = actor.clone();
                let server = runtime.clone();
                let result = tokio::task::spawn_blocking(move || {
                    let _guard = permit;
                    server.retain_completed_replay(&client, &viewer, game, context)
                })
                .await;
                match result {
                    Ok(Ok(ArchiveAttempt::Waiting)) => {
                        tracing::info!(%game, "awaiting terminal replay disclosure");
                    }
                    Ok(Ok(ArchiveAttempt::Finished)) => return,
                    Ok(Err(error)) => {
                        tracing::warn!(%game, ?error, "background replay publication failed");
                        return;
                    }
                    Err(_) => {
                        tracing::warn!(%game, "background replay worker stopped");
                        return;
                    }
                }
            }
            tracing::warn!(%game, "terminal replay disclosure still pending");
        });
    }

    fn retain_completed_replay(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        game: Uuid,
        context: Uuid,
    ) -> Result<ArchiveAttempt, NativeSourceError> {
        use ArchiveAttempt::{Finished, Waiting};
        if actor.ensure_unexpired().is_err() {
            tracing::info!(%game, "replay retention session expired");
            return Ok(Finished);
        }
        let NativeHumanAccessOutcome::Granted(access) =
            repository.human_access(actor, game, context)?
        else {
            tracing::info!(%game, "replay retention access unavailable");
            return Ok(Finished);
        };
        if access.replay().0.is_some() || actor.ensure_unexpired().is_err() {
            return Ok(Finished);
        }
        if access.pending_archive() != Some((game, context)) {
            return Ok(Waiting);
        }
        // Recheck after claiming. A foreground reader may have published
        // between the access check and the claim.
        let Some(mut publisher) = self
            .replay_publications
            .background_claim((game.as_u128(), context.as_u128()))
        else {
            return Ok(Waiting);
        };
        publisher.abandoned_background = true;
        let NativeHumanAccessOutcome::Granted(current) =
            repository.human_access(actor, game, context)?
        else {
            return Ok(Finished);
        };
        if !access.same_delivery_source(&current) || actor.ensure_unexpired().is_err() {
            return Ok(Finished);
        }
        repository
            .publish_portable_replay_cached(
                &self.store,
                &self.programs,
                &access,
                &self.recovery,
                Some((&self.views, self.programs.identity().hex())),
            )?
            .ok_or_else(invalid)?;
        publisher.abandoned_background = false;
        Ok(Finished)
    }

    /// Compose one replay frame: the exact snapshot at the requested coordinate
    /// plus a history page that never scans past it. Historical-seat mode is the
    /// caller's own seat; completed-full-information may select any retained
    /// seat only after actual native and SQL completion. An operational
    /// no-contest allows only its own-seat published prefix; a game in progress
    /// only its own-seat live history. Access is renewed after composition; the
    /// HTTP caller renews the bearer afterwards.
    ///
    /// # Errors
    /// Build/publication, manifest/archive verification, release drift, native
    /// walk, scan/cursor/page and frame validation failures. No partial frame.
    pub(crate) fn replay_frame(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        request: &PlayerReplayRequest,
    ) -> Result<NativeReadOutcome<NativeReplayRead>, NativeSourceError> {
        let scope = PlayerViewRequest {
            game_id: request.game_id,
            context_id: request.context_id,
        };
        scope.validate().map_err(|_| invalid())?;
        let account = actor.account().ok_or_else(invalid)?;
        let refused = |reason| Ok(NativeReadOutcome::Refused(reason));
        let read_access = || -> Result<_, NativeSourceError> {
            Ok(
                match repository.human_access(actor, scope.game_id, scope.context_id)? {
                    NativeHumanAccessOutcome::Granted(access) => NativeReadOutcome::Ready(access),
                    NativeHumanAccessOutcome::Unauthorized => {
                        NativeReadOutcome::Refused(NativeReadRefusal::Unauthorized)
                    }
                    NativeHumanAccessOutcome::Unavailable => {
                        NativeReadOutcome::Refused(NativeReadRefusal::Unavailable)
                    }
                },
            )
        };
        let mut access = match read_access()? {
            NativeReadOutcome::Ready(access) => access,
            NativeReadOutcome::Refused(reason) => return refused(reason),
        };
        let full = request.mode == PlayerReplayMode::CompletedFullInformation;
        let completed = access.completed_disclosure().is_some();
        let own = request.perspective_seat_id == access.viewer_seat_id();
        if full && !completed || !full && !own {
            if let Some(outcome) = Self::refresh(repository, actor, &scope, &access, None)? {
                return refused(outcome);
            }
            return Ok(NativeReadOutcome::Ready(NativeReplayRead::ModeUnavailable));
        }
        if !completed && !access.operational_no_contest() {
            return self.live_replay_frame(repository, actor, &scope, &access, request, account);
        }
        let manifest = match access.replay().0 {
            Some(manifest) => manifest,
            None => {
                let mut publisher = self
                    .replay_publications
                    .enter(scope.game_id.as_u128(), scope.context_id.as_u128());
                // Mark as abandoned until `publish_portable_replay_cached` is actually
                // entered so a healthy concurrent waiter takes over if this caller
                // loses auth during the post-claim access check.
                if let Some(claim) = publisher.as_mut() {
                    claim.abandoned_background = true;
                }
                // Renew every waiter's own authority. Even a publisher may
                // have raced a completed publication since the first read.
                let mut renewed = match read_access()? {
                    NativeReadOutcome::Ready(current) => current,
                    NativeReadOutcome::Refused(reason) => return refused(reason),
                };
                if access.same_delivery_source(&renewed) {
                    // No manifest after waiting: the prior publisher failed operationally
                    // while this caller still has unchanged Granted access. Surface 503
                    // rather than misclassifying the operational failure as 404.
                    let Some(mut publisher) = publisher else {
                        return Err(invalid());
                    };
                    publisher.abandoned_background = false;
                    let published = match repository.publish_portable_replay_cached(
                        &self.store,
                        &self.programs,
                        &access,
                        &self.recovery,
                        Some((&self.views, self.programs.identity().hex())),
                    ) {
                        Ok(Some(manifest)) => manifest,
                        Ok(None) => return refused(NativeReadRefusal::Unavailable),
                        Err(error) => {
                            if let Some(outcome) =
                                Self::refresh(repository, actor, &scope, &access, None)?
                            {
                                return refused(outcome);
                            }
                            return Err(error);
                        }
                    };
                    renewed = match read_access()? {
                        NativeReadOutcome::Ready(current) => current,
                        NativeReadOutcome::Refused(reason) => return refused(reason),
                    };
                    if renewed.replay().0 != Some(published) {
                        return refused(NativeReadRefusal::Stale);
                    }
                }
                if !access.same_except_publication(&renewed) {
                    return refused(NativeReadRefusal::Stale);
                }
                access = renewed;
                access.replay().0.ok_or_else(invalid)?
            }
        };
        let disclosure = if full {
            NativeDisclosure::CompletedParticipant
        } else {
            NativeDisclosure::LiveParticipant
        };
        let mut budget = self.recovery.clone();
        let composed = (|| {
            let Some(archive) = repository.read_portable_selection(
                &self.store,
                ReplayTarget {
                    game: scope.game_id,
                    context: scope.context_id,
                    manifest,
                },
                request.perspective_seat_id,
                disclosure,
                Some(&request.at_event_sequence),
                Some(&request.history),
                &mut budget,
            )?
            else {
                return Ok(NativeReplayRead::ModeUnavailable);
            };
            let release = current_release(repository, &scope)?;
            if archive.manifest_id() != manifest || archive.release_id() != release {
                return Err(invalid());
            }
            compose_frame(
                repository,
                &archive.cut_source(),
                FrameScope {
                    release,
                    access: None,
                    completed,
                    account,
                    own_seat: own,
                },
                request,
                &mut budget,
            )
        })();
        #[cfg(test)]
        self.observe_read_delivery(TestDeliveryStage::ArchiveReplayCompose, repository, None);
        if let Some(outcome) = Self::refresh(repository, actor, &scope, &access, None)? {
            return refused(outcome);
        }
        composed.map(NativeReadOutcome::Ready)
    }
    /// Own-seat frame of a game still in progress, from the same fresh original
    /// native walk and live cursors as participant history pages.
    fn live_replay_frame(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        scope: &PlayerViewRequest,
        access: &NativeHumanAccess,
        request: &PlayerReplayRequest,
        account: Uuid,
    ) -> Result<NativeReadOutcome<NativeReplayRead>, NativeSourceError> {
        let history = match repository.project_human_history_cached(
            &self.store,
            &self.programs,
            access,
            self.recovery.clone(),
            Some((&self.views, self.programs.identity().hex())),
        ) {
            Ok(Some(history)) => history,
            Ok(None) => return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Unavailable)),
            Err(error) => {
                #[cfg(test)]
                self.observe_read_delivery(TestDeliveryStage::LiveReplayCompose, repository, None);
                if let Some(outcome) = Self::refresh(repository, actor, scope, access, None)? {
                    return Ok(NativeReadOutcome::Refused(outcome));
                }
                return Err(error);
            }
        };
        let composed = (|| {
            let mut budget = history.remaining_budget();
            compose_frame(
                repository,
                &history.cut_source(),
                FrameScope {
                    release: current_release(repository, scope)?,
                    access: Some(access),
                    completed: false,
                    account,
                    own_seat: true,
                },
                request,
                &mut budget,
            )
        })();
        #[cfg(test)]
        self.observe_read_delivery(
            TestDeliveryStage::LiveReplayCompose,
            repository,
            Some(history.recovered()),
        );
        if let Some(outcome) =
            Self::refresh(repository, actor, scope, access, Some(history.recovered()))?
        {
            return Ok(NativeReadOutcome::Refused(outcome));
        }
        composed.map(NativeReadOutcome::Ready)
    }
}
/// The game's current release, read for its exact context.
pub(super) fn current_release(
    repository: &NativeSourceRepository,
    scope: &PlayerViewRequest,
) -> Result<Uuid, NativeSourceError> {
    let game = repository.read(scope.game_id)?.ok_or_else(invalid)?;
    if game.context_ids().0 != scope.context_id {
        return Err(invalid());
    }
    Ok(game.context_ids().1)
}
/// Authority facts for one frame over an already authorized cut source.
struct FrameScope<'a> {
    release: Uuid,
    /// Live participant access whose cursors must also bind; None for archives.
    access: Option<&'a NativeHumanAccess>,
    completed: bool,
    account: Uuid,
    /// Whether the requested perspective is the requester's own seat.
    own_seat: bool,
}
/// Select the authoritative movement batch for one replay frame.
///
/// Only a strict adjacent forward single step (`from_event_sequence + 1 == to_event_sequence`)
/// with a validated viewer-safe `Forward` batch projected under this exact perspective and
/// disclosure emits `continuity_mode: Forward`. Initial loads (`None`), backward seeks
/// (`from >= to`), non-adjacent jumps (`from + 1 != to`), disclosure toggles, and legacy
/// archives without pre-projected batches always emit `ReplaySeek` with `events: []`.
pub(in crate::native_game) fn select_replay_movement_batch(
    snapshot: &PlayerSnapshot,
    from_event_sequence: Option<&Amount>,
    forward_movements: Option<&PlayerMovementBatch>,
) -> PlayerMovementBatch {
    if let (Some(from), Some(batch)) = (from_event_sequence, forward_movements)
        && from.checked_add(&Amount::from(1)).ok().as_ref()
            == Some(&snapshot.through_event_sequence)
        && batch.continuity_mode == PlayerMovementContinuityMode::Forward
        && batch.from_event_sequence == *from
        && batch.to_event_sequence == snapshot.through_event_sequence
    {
        let current_objects: std::collections::BTreeSet<_> = snapshot
            .visible_objects
            .iter()
            .map(|o| o.handle.clone())
            .collect();
        let current_stack: std::collections::BTreeSet<_> =
            snapshot.stack.iter().map(|s| s.handle.clone()).collect();
        let seats: Vec<Uuid> = snapshot.players.iter().map(|p| p.seat_id).collect();
        if batch.valid(
            &snapshot.through_event_sequence,
            &current_objects,
            &current_stack,
            &seats,
        ) {
            return batch.clone();
        }
    }
    crate::native_game::movements::reset_movement_batch(
        snapshot.through_event_sequence.clone(),
        PlayerMovementContinuityMode::ReplaySeek,
    )
}

fn compose_frame<C: HistoryCut>(
    repository: &NativeSourceRepository,
    source: &CutSource<'_, C>,
    scope: FrameScope<'_>,
    request: &PlayerReplayRequest,
    budget: &mut NativeRecoveryBudget,
) -> Result<NativeReplayRead, NativeSourceError> {
    let Some(at_index) = source.index_of(&request.at_event_sequence) else {
        return Ok(NativeReplayRead::CoordinateUnavailable);
    };
    let previous = match &request.history.cursor {
        None => None,
        Some(requested) => match repository.read_cut_history_cursor(
            source,
            at_index,
            requested,
            Some(&mut *budget),
        )? {
            Some(previous) => Some(previous),
            None => return Ok(NativeReplayRead::CursorUnavailable),
        },
    };
    let previous_public = previous.as_ref().map(IssuedNativeCursor::cursor);
    request
        .validate(previous_public.as_ref())
        .map_err(|_| invalid())?;
    let cut = source.cuts.get(at_index).ok_or_else(invalid)?;
    let mut snapshot = cut.snapshot().clone();
    snapshot.movements = Some(select_replay_movement_batch(
        &snapshot,
        request.from_event_sequence.as_ref(),
        cut.forward_movements(),
    ));
    let snapshot_limit = match source.disclosure {
        NativeDisclosure::LiveParticipant => {
            crate::player_wire::MAX_PLAYER_WIRE_BYTES.saturating_sub(8_192)
        }
        NativeDisclosure::CompletedParticipant => crate::player_wire::MAX_COMPLETED_REPLAY_BYTES,
    };
    let mut reserved = serde_json::to_vec(&snapshot)
        .map_err(|error| NativeSourceError(Failure::Backend(BackendError::caused("json", error))))?
        .len();
    if reserved > snapshot_limit {
        snapshot.movements = None;
        reserved = serde_json::to_vec(&snapshot)
            .map_err(|error| {
                NativeSourceError(Failure::Backend(BackendError::caused("json", error)))
            })?
            .len();
    }
    let (history, indexes) = repository.compose_cut_page(
        source,
        PageScope {
            at_index,
            access: scope.access,
            reserved,
        },
        &request.history,
        previous.as_ref(),
        budget,
    )?;
    let schema = PlayerReplaySchema::try_from(REPLAY_SCHEMA.to_owned()).map_err(|_| invalid())?;
    let frame = PlayerReplayFrame {
        request: request.clone(),
        release_id: scope.release,
        schema_revision: schema.clone(),
        snapshot: Box::new(snapshot),
        history,
    };
    let events = indexes
        .iter()
        .map(|&index| cut_event_facts(source, index))
        .collect::<Result<Vec<_>, _>>()?;
    // Only the requester's own participation is asserted; other participants'
    // accounts are not needed to authorize this frame.
    let participants = [scope.account];
    frame
        .validate(
            request,
            &PlayerReplayFacts {
                requester_account_id: scope.account,
                participant_account_ids: &participants,
                historical_seat_id: request.perspective_seat_id,
                historical_seat_owner: scope.own_seat.then_some(scope.account),
                completed: scope.completed,
                full_information_eligible: scope.completed,
                source: PlayerReplaySource {
                    game_id: request.game_id,
                    context_id: request.context_id,
                    release_id: scope.release,
                    schema_revision: &schema,
                },
                projection: cut.cut_facts(source.vocabulary)?,
                history: PlayerHistoryFacts {
                    viewer: request.perspective_seat_id,
                    requested_cursor: previous_public.as_ref(),
                    scanned_cursor: &frame.history.scanned_through,
                    has_more: frame.history.has_more,
                    events: &events,
                },
            },
        )
        .map_err(|_| invalid())?;
    Ok(NativeReplayRead::Frame(Box::new(frame)))
}
