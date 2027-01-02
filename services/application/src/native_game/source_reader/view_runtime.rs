//! Shared native resources for authenticated Views and explicitly owned commands.
//! Runtime/source configuration does not admit a release or activate a game writer.
use super::*;
use crate::{
    actor::RequestActor,
    player_wire::{PlayerSnapshot, PlayerViewRequest},
};
mod anti_rope;
pub(crate) use anti_rope::sweep_anti_rope_timeouts_with_runtime;
mod commander_opening;
mod commands;
pub use commander_opening::{CommanderWorker, ReleaseOpeningWorker, open_commander_game_from_env};
pub(crate) use commander_opening::{
    open_commander_game_with_runtime, sweep_due_response_clocks_with_runtime,
};
mod config;
mod controller;
pub(crate) use controller::ControllerStepPreview;
pub use controller::{
    NativeActingSeat, NativeControllerSnapshot, NativeControllerViewOutcome, NativeProbeOutcome,
    NativeScreenshotViewOutcome, probe_candidates_on_scope,
};
mod history;
mod live_session;
pub(crate) use live_session::RamCommandOutcome;
mod publication;
mod qualified_opening;
pub use qualified_opening::open_qualified_game_from_env;
pub(crate) use qualified_opening::{
    OpenGameOutcome, open_custom_playtest_game_with_runtime, open_qualified_game_with_runtime,
    open_reserved_game_with_runtime,
};
mod replay;
pub(crate) use history::NativeHistoryRead;
pub(crate) use replay::NativeReplayRead;
#[cfg(test)]
pub(in crate::native_game) use replay::select_replay_movement_batch;
#[cfg(test)]
type DeliveryHook = dyn Fn(
        &NativeSourceRepository,
        Option<&RecoveredNativeGame>,
        &NativeArtifactStore,
        &NativeProgramSource,
    ) + Send
    + Sync;
#[cfg(test)]
type CommandRecoveryHook = dyn Fn(&NativeSourceRepository) + Send + Sync;
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::native_game::source_reader) enum TestDeliveryStage {
    Issue,
    Refresh,
    CommandCommit,
    CommandReject,
    HistoryCompose,
    ArchiveHistoryCompose,
    LiveReplayCompose,
    ArchiveReplayCompose,
}

/// Expected delivery outcomes, separate from malformed sources and transport errors.
pub enum NativeViewOutcome {
    /// Original SQL-issued public projection, without its private handle registry.
    Snapshot(Box<PlayerSnapshot>),
    /// Session was revoked or expired before delivery.
    Unauthorized,
    /// No current participant disclosure exists for this game/context.
    Unavailable,
    /// The accepted cut changed while this read was being composed. Retry a read.
    Stale,
}
/// Crate-private composition result; never a generic public processing API.
pub(crate) enum NativeReadOutcome<T> {
    Ready(T),
    Refused(NativeReadRefusal),
}
/// Refusal carries no public snapshot or private retained source.
pub(crate) enum NativeReadRefusal {
    Unauthorized,
    Unavailable,
    Stale,
}
impl From<NativeReadRefusal> for NativeViewOutcome {
    fn from(value: NativeReadRefusal) -> Self {
        match value {
            NativeReadRefusal::Unauthorized => Self::Unauthorized,
            NativeReadRefusal::Unavailable => Self::Unavailable,
            NativeReadRefusal::Stale => Self::Stale,
        }
    }
}
/// Bounded in-process cache of verified `NativeHumanHistory` walks keyed by the exact
/// immutable source tuple + viewer seat + runtime program identity.
/// Every HTTP request still verifies `human_access` before lookup, re-checks
/// `access.matches_source` against the cached `RecoveredNativeGame`, and refreshes
/// SQL authority afterwards; hits only avoid re-walking the entire game and issuing
/// hundreds of redundant per-cut view lookups across paginated history reads.
struct VerifiedHistoryCache {
    entries: std::sync::Mutex<
        lru::LruCache<access::VerifiedHistoryCacheKey, std::sync::Arc<NativeHumanHistory>>,
    >,
}

impl VerifiedHistoryCache {
    fn new() -> Self {
        let capacity = std::num::NonZeroUsize::new(4).expect("non-zero history cache capacity");
        Self {
            entries: std::sync::Mutex::new(lru::LruCache::new(capacity)),
        }
    }

    fn clear(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.clear();
        }
    }

    fn get(
        &self,
        key: &access::VerifiedHistoryCacheKey,
    ) -> Option<std::sync::Arc<NativeHumanHistory>> {
        self.entries
            .lock()
            .ok()
            .and_then(|mut guard| guard.get(key).cloned())
    }

    fn record(
        &self,
        key: access::VerifiedHistoryCacheKey,
        value: std::sync::Arc<NativeHumanHistory>,
    ) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.put(key, value);
        }
    }
}

type LiveGameSessions = std::sync::Arc<
    std::sync::Mutex<
        std::collections::HashMap<
            Uuid,
            std::sync::Arc<std::sync::Mutex<live_session::LiveGameSession>>,
        >,
    >,
>;

/// Server-owned frozen source and private Store shared by bounded View/command requests.
/// Deliberately neither Debug nor serializable; distributed clients never own it.
pub struct NativeGameRuntime {
    programs: NativeProgramSource,
    store: NativeArtifactStore,
    recovery: NativeRecoveryBudget,
    checkpoints: lifecycle::CheckpointCache,
    views: view::VerifiedViewCache,
    histories: VerifiedHistoryCache,
    movements: crate::native_game::movements::MovementContinuityTracker,
    ram_mode: bool,
    live_games: LiveGameSessions,
    replay_publications: publication::ReplayPublications,
    archive_worker: std::sync::OnceLock<replay::ArchiveWorker>,
    revisions: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<Uuid, tokio::sync::broadcast::Sender<u64>>>,
    >,
    #[cfg(test)]
    hook: Option<(TestDeliveryStage, std::sync::Arc<DeliveryHook>)>,
    #[cfg(test)]
    before_command_recovery: Option<std::sync::Arc<CommandRecoveryHook>>,
}
impl NativeGameRuntime {
    pub(crate) fn admission_programs(&self) -> &NativeProgramSource {
        &self.programs
    }

    /// Evict per-game cached checkpoints, views, and movement history once a game
    /// reaches a terminal state or leaves active RAM residency.
    pub(crate) fn evict_game_caches(&self, game_id: Uuid) {
        self.checkpoints.evict_game(game_id);
        self.views.evict_game(game_id);
        self.movements.evict_game(game_id);
    }

    /// Release all evictable in-process caches under memory pressure while leaving
    /// dirty RAM-authoritative live games intact.
    pub(crate) fn shed_caches(&self) {
        self.checkpoints.clear();
        self.views.clear();
        self.histories.clear();
        self.movements.clear();
        self.store.clear_cache();
        if let Ok(mut guard) = self.revisions.lock() {
            guard.retain(|_, tx| tx.receiver_count() > 0);
        }
    }

    /// Subscribe to live revision advancement notifications for one game.
    pub(crate) fn subscribe_game(&self, game_id: Uuid) -> tokio::sync::broadcast::Receiver<u64> {
        let Ok(mut guard) = self.revisions.lock() else {
            let (_, rx) = tokio::sync::broadcast::channel(16);
            return rx;
        };
        if guard.len() > 1024 {
            guard.retain(|_, tx| tx.receiver_count() > 0);
        }
        guard
            .entry(game_id)
            .or_insert_with(|| tokio::sync::broadcast::channel(32).0)
            .subscribe()
    }

    /// Broadcast a newly committed revision to all active stream subscribers for this game.
    pub(crate) fn notify_game(&self, game_id: Uuid, revision: u64) {
        if let Ok(mut guard) = self.revisions.lock()
            && let Some(tx) = guard.get(&game_id)
            && tx.send(revision).is_err()
        {
            guard.remove(&game_id);
        }
    }

    pub(crate) fn prepare_commander_room(
        &self,
        manifest: &crate::native_game::CommanderRelease,
        observation: &crate::native_game::preparation_source::NativeRoomSource,
        actor: Uuid,
        countdown: bool,
    ) -> Option<serde_json::Value> {
        manifest.prepare_room(&self.programs, observation, actor, countdown)
    }

    pub(crate) fn prepare_commander_event_start(
        &self,
        manifest: &crate::native_game::CommanderRelease,
        observation: &crate::native_game::preparation_source::NativeRoomSource,
    ) -> Result<(String, serde_json::Value), crate::native_game::EventStartError> {
        manifest.prepare_event_start(&self.programs, observation)
    }

    /// Install already validated immutable inputs and an unused recovery limit template.
    /// This grants no source readiness, participant authority or database capability.
    pub fn new(
        programs: NativeProgramSource,
        store: NativeArtifactStore,
        recovery: NativeRecoveryBudget,
    ) -> Self {
        Self {
            programs,
            store,
            recovery,
            checkpoints: lifecycle::CheckpointCache::new(),
            views: view::VerifiedViewCache::new(),
            histories: VerifiedHistoryCache::new(),
            movements: crate::native_game::movements::MovementContinuityTracker::new(),
            ram_mode: false,
            live_games: std::sync::Arc::new(
                std::sync::Mutex::new(std::collections::HashMap::new()),
            ),
            replay_publications: publication::ReplayPublications::default(),
            archive_worker: std::sync::OnceLock::new(),
            revisions: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            #[cfg(test)]
            hook: None,
            #[cfg(test)]
            before_command_recovery: None,
        }
    }
    #[cfg(test)]
    pub(in crate::native_game::source_reader) fn with_before_command_recovery(
        mut self,
        hook: impl Fn(&NativeSourceRepository) + Send + Sync + 'static,
    ) -> Self {
        self.before_command_recovery = Some(std::sync::Arc::new(hook));
        self
    }
    #[cfg(test)]
    pub(in crate::native_game::source_reader) fn with_test_recovery(
        mut self,
        budget: NativeRecoveryBudget,
    ) -> Self {
        self.recovery = budget;
        self
    }
    #[cfg(test)]
    pub(in crate::native_game::source_reader) fn with_test_store(
        mut self,
        store: NativeArtifactStore,
    ) -> Self {
        self.store = store;
        self
    }
    #[cfg(test)]
    pub(in crate::native_game::source_reader) fn with_delivery_hook(
        self,
        stage: TestDeliveryStage,
        hook: impl Fn(
            &NativeSourceRepository,
            &RecoveredNativeGame,
            &NativeArtifactStore,
            &NativeProgramSource,
        ) + Send
        + Sync
        + 'static,
    ) -> Self {
        self.with_read_delivery_hook(stage, move |repository, recovered, store, programs| {
            hook(
                repository,
                recovered.expect("recovered delivery stage"),
                store,
                programs,
            );
        })
    }
    #[cfg(test)]
    pub(in crate::native_game::source_reader) fn with_read_delivery_hook(
        mut self,
        stage: TestDeliveryStage,
        hook: impl Fn(
            &NativeSourceRepository,
            Option<&RecoveredNativeGame>,
            &NativeArtifactStore,
            &NativeProgramSource,
        ) + Send
        + Sync
        + 'static,
    ) -> Self {
        self.hook = Some((stage, std::sync::Arc::new(hook)));
        self
    }
    #[cfg(test)]
    fn observe_delivery(
        &self,
        stage: TestDeliveryStage,
        repository: &NativeSourceRepository,
        recovered: &RecoveredNativeGame,
    ) {
        self.observe_read_delivery(stage, repository, Some(recovered));
    }
    #[cfg(test)]
    fn observe_read_delivery(
        &self,
        stage: TestDeliveryStage,
        repository: &NativeSourceRepository,
        recovered: Option<&RecoveredNativeGame>,
    ) {
        if let Some((selected, hook)) = &self.hook
            && *selected == stage
        {
            hook(repository, recovered, &self.store, &self.programs);
        }
    }
    fn refresh(
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        request: &PlayerViewRequest,
        previous: &NativeHumanAccess,
        recovered: Option<&RecoveredNativeGame>,
    ) -> Result<Option<NativeReadRefusal>, NativeSourceError> {
        let current = repository.human_access(actor, request.game_id, request.context_id)?;
        classify_refresh(current, previous, recovered)
    }
    /// Deliver only an SQL-issued live participant snapshot with fresh access checks.
    /// Client fields select a game/context only, never viewer, artifact or disclosure.
    /// Cold recovery replays accepted history. No new gameplay input is accepted;
    /// no lease, result, entropy or gameplay clock is written by this delivery.
    ///
    /// # Errors
    /// Rejects invalid request scope, malformed/unavailable source artifacts, foreign
    /// runtime/package, recovery exhaustion, missing provenance or inconsistent Views.
    pub fn view(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        request: &PlayerViewRequest,
    ) -> Result<NativeViewOutcome, NativeSourceError> {
        match self.with_human_view(repository, actor, request, |_, _, issued| {
            Ok(issued.into_snapshot())
        })? {
            NativeReadOutcome::Ready(snapshot) => {
                Ok(NativeViewOutcome::Snapshot(Box::new(snapshot)))
            }
            NativeReadOutcome::Refused(refusal) => Ok(refusal.into()),
        }
    }
    /// Record an authoritative committed step for live viewer-safe movement continuity.
    pub(super) fn record_movement_step(
        &self,
        game_id: Uuid,
        context_id: Uuid,
        from_event_sequence: Amount,
        event_sequence: Amount,
        prior: &NativeCheckpoint,
        next: &NativeCheckpoint,
    ) {
        self.movements.record_step(
            game_id,
            context_id,
            crate::native_game::movements::RetainedMovementStep {
                from_event_sequence,
                event_sequence,
                before: prior.candidate_arc(),
                after: next.candidate_arc(),
            },
        );
    }

    /// Attach a viewer-safe `PlayerMovementBatch` to an outgoing `PlayerSnapshot`
    /// using the authoritative `NativeScope` handle registry AND commit the viewer's
    /// handle baseline (use only when authorization is already finalized, e.g. RAM path).
    pub(crate) fn attach_movements_for_scope(
        &self,
        scope: &NativeScope<'_>,
        snapshot: &mut PlayerSnapshot,
        disclosure: NativeDisclosure,
        spectator: Option<bool>,
        allow_forward: bool,
        fallback_mode: crate::player_wire::PlayerMovementContinuityMode,
    ) {
        let after = crate::native_game::movements::ViewerHandleSnapshot::from_scope(
            scope, snapshot, disclosure, spectator,
        );
        let batch = self.movements.attach_for_delivery(
            &scope.binding.seats,
            after,
            allow_forward,
            fallback_mode,
        );
        snapshot.movements = Some(batch);
    }

    /// Project a viewer-safe `PlayerMovementBatch` WITHOUT mutating the tracker's
    /// viewer handle cache (used inside `with_human_view_options`, which commits the
    /// baseline strictly after post-refresh authorization succeeds).
    pub(crate) fn attach_movements_for_scope_deferred(
        &self,
        scope: &NativeScope<'_>,
        snapshot: &mut PlayerSnapshot,
        disclosure: NativeDisclosure,
        spectator: Option<bool>,
        allow_forward: bool,
        fallback_mode: crate::player_wire::PlayerMovementContinuityMode,
    ) {
        let after = crate::native_game::movements::ViewerHandleSnapshot::from_scope(
            scope, snapshot, disclosure, spectator,
        );
        let batch = self.movements.project_for_delivery(
            &scope.binding.seats,
            &after,
            allow_forward,
            fallback_mode,
        );
        snapshot.movements = Some(batch);
    }

    /// Only the permitted checkpoint can supply spectator-visible state.
    pub(crate) fn with_spectator_view<T>(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        request: &PlayerViewRequest,
        every_hand: bool,
        compose: impl FnOnce(crate::player_wire::PlayerSnapshot) -> Result<T, NativeSourceError>,
    ) -> Result<NativeReadOutcome<T>, NativeSourceError> {
        request.validate().map_err(|_| invalid())?;
        let access =
            match repository.spectator_access(actor, request.game_id, request.context_id)? {
                NativeReadOutcome::Ready(access) => access,
                NativeReadOutcome::Refused(reason) => {
                    return Ok(NativeReadOutcome::Refused(reason));
                }
            };
        let project =
            |checkpoint: &NativeCheckpoint,
             observed_steps: &[crate::native_game::movements::RetainedMovementStep]| {
                let provenance = checkpoint.provenance().ok_or_else(invalid)?;
                let display = NativeImmutableDisplay::new(&self.programs, provenance)
                    .map_err(|error| NativeSourceError(Failure::Initial(error)))?;
                let binding = checkpoint
                    .binding(access.seat())
                    .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
                let (mut snapshot, handles) = NativeScope::new(checkpoint.state(), binding)
                    .map_err(|error| NativeSourceError(Failure::Bridge(error)))?
                    .project_spectator_with_handles(
                        access.through.clone(),
                        &display,
                        access.hands(every_hand),
                    )
                    .map_err(cuts::projection_error)?;
                let handles = handles.with_principal(access.account_id());
                let batch = self.movements.project_for_delivery_with_steps(
                    &checkpoint.roster,
                    &handles,
                    true,
                    crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                    observed_steps,
                );
                snapshot.movements = Some(batch);
                Ok((snapshot, handles))
            };
        let mut delayed = None;
        let recovered = if access.at_tip() {
            repository.recover_cached(
                request.game_id,
                &self.store,
                &self.programs,
                self.recovery.clone(),
                &self.checkpoints,
            )?
        } else {
            // Observe the verified walk without issuing or storing any seat views,
            // capturing bounded observed transition steps up to `access.through` so
            // delayed spectators stepping forward receive continuous forward batches.
            let mut prev_observed: Option<(
                Amount,
                std::sync::Arc<crate::native_game::NativeCandidate>,
            )> = None;
            let mut observed_steps: std::collections::VecDeque<
                crate::native_game::movements::RetainedMovementStep,
            > = std::collections::VecDeque::with_capacity(16);
            repository.recover_observed(
                request.game_id,
                &self.store,
                &self.programs,
                &mut self.recovery.clone(),
                &mut |_, _, group, checkpoint, _| {
                    let [event] = group.events.as_slice() else {
                        return Err(invalid());
                    };
                    if event.sequence <= access.through {
                        if let Some((prev_seq, prev_cand)) = prev_observed.take()
                            && event.sequence > prev_seq
                        {
                            if observed_steps.len() >= 64 {
                                observed_steps.pop_front();
                            }
                            observed_steps.push_back(
                                crate::native_game::movements::RetainedMovementStep {
                                    from_event_sequence: prev_seq,
                                    event_sequence: event.sequence.clone(),
                                    before: prev_cand,
                                    after: checkpoint.candidate_arc(),
                                },
                            );
                        }
                        prev_observed = Some((event.sequence.clone(), checkpoint.candidate_arc()));
                    }
                    if event.sequence == access.through {
                        if delayed.is_some()
                            || group.state_ref != *checkpoint.reference()
                            || group.accepted_revision != checkpoint.basis().revision
                        {
                            return Err(invalid());
                        }
                        let slice: Vec<_> = observed_steps.iter().cloned().collect();
                        delayed = Some(project(checkpoint, &slice)?);
                    }
                    Ok(())
                },
            )?
        };
        let Some(recovered) = recovered else {
            return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Unavailable));
        };
        if !access.matches(&recovered) {
            return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Stale));
        }
        let (snapshot, pending_handles) = if access.at_tip() {
            project(recovered.checkpoint(), &[])?
        } else {
            delayed.ok_or_else(invalid)?
        };
        let value = compose(snapshot)?;
        match repository.spectator_access(actor, request.game_id, request.context_id)? {
            NativeReadOutcome::Ready(fresh) if fresh.still_permits(&access) => {
                self.movements.commit_viewer_handles(pending_handles);
                Ok(NativeReadOutcome::Ready(value))
            }
            NativeReadOutcome::Ready(_) => Ok(NativeReadOutcome::Refused(NativeReadRefusal::Stale)),
            NativeReadOutcome::Refused(reason) => Ok(NativeReadOutcome::Refused(reason)),
        }
    }

    /// Compose only within the actual recovered/SQL-issued View scope. The result
    /// is owned; borrowed native state/registry cannot escape this callback.
    /// Refresh complete access after composition, including on composition errors.
    pub(crate) fn with_human_view<T>(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        request: &PlayerViewRequest,
        compose: impl FnOnce(
            &NativeHumanAccess,
            &RecoveredNativeGame,
            IssuedNativeHumanView<'_>,
        ) -> Result<T, NativeSourceError>,
    ) -> Result<NativeReadOutcome<T>, NativeSourceError> {
        self.with_human_view_options(repository, actor, request, false, compose)
    }

    pub(crate) fn with_human_view_options<T>(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        request: &PlayerViewRequest,
        skip_post_refresh: bool,
        compose: impl FnOnce(
            &NativeHumanAccess,
            &RecoveredNativeGame,
            IssuedNativeHumanView<'_>,
        ) -> Result<T, NativeSourceError>,
    ) -> Result<NativeReadOutcome<T>, NativeSourceError> {
        request.validate().map_err(|_| invalid())?;
        let access = match repository.human_access(actor, request.game_id, request.context_id)? {
            NativeHumanAccessOutcome::Granted(access) => access,
            NativeHumanAccessOutcome::Unauthorized => {
                return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Unauthorized));
            }
            NativeHumanAccessOutcome::Unavailable => {
                return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Unavailable));
            }
        };
        let recovered = match repository.recover_cached(
            request.game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            &self.checkpoints,
        ) {
            Ok(Some(recovered)) => recovered,
            Ok(None) => return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Unavailable)),
            Err(error) => {
                if let Some(outcome) = Self::refresh(repository, actor, request, &access, None)? {
                    return Ok(NativeReadOutcome::Refused(outcome));
                }
                return Err(error);
            }
        };
        if !access.matches_source(&recovered) {
            return Ok(NativeReadOutcome::Refused(NativeReadRefusal::Stale));
        }
        let provenance = recovered.checkpoint().provenance().ok_or_else(invalid)?;
        let display = NativeImmutableDisplay::new(&self.programs, provenance)
            .map_err(|error| NativeSourceError(Failure::Initial(error)))?;
        let metadata = NativeProjectionMetadata {
            through_event_sequence: recovered.source().last_event_sequence().clone(),
            // Current native source has overall-bank clocks, not an independently
            // qualified per-decision deadline. Never invent one from wall time.
            deadline_at: None,
            disclosure: NativeDisclosure::LiveParticipant,
        };
        #[cfg(test)]
        self.observe_delivery(TestDeliveryStage::Issue, repository, &recovered);
        let issued = match repository.issue_human_view_cached(
            &self.store,
            &access,
            &recovered,
            &metadata,
            &display,
            Some((&self.views, self.programs.identity().hex())),
        ) {
            Ok(issued) => issued,
            Err(error) => {
                if let Some(outcome) =
                    Self::refresh(repository, actor, request, &access, Some(&recovered))?
                {
                    return Ok(NativeReadOutcome::Refused(outcome));
                }
                return Err(error);
            }
        };
        let revealed_custom_ids = collect_revealed_custom_card_ids(issued.view().snapshot());
        let pending_viewer_handles =
            crate::native_game::movements::ViewerHandleSnapshot::from_scope(
                issued.view().scope(),
                issued.view().snapshot(),
                NativeDisclosure::LiveParticipant,
                None,
            );
        let viewer_seat_index = recovered.source().seat_index(access.viewer_seat_id());
        let composed = compose(&access, &recovered, issued);
        #[cfg(test)]
        self.observe_delivery(TestDeliveryStage::Refresh, repository, &recovered);
        // Issuance/cache is not an authorization lease. When post-refresh is enabled
        // (default for strict delivery verification), recheck live SQL access after
        // artifact reads and projection before returning any public snapshot.
        if !skip_post_refresh
            && let Some(outcome) =
                Self::refresh(repository, actor, request, &access, Some(&recovered))?
        {
            return Ok(NativeReadOutcome::Refused(outcome));
        }
        if composed.is_ok() {
            self.movements.commit_viewer_handles(pending_viewer_handles);
        }
        // Commit revealed custom-card proofs strictly after fresh access confirmation
        // and strictly before returning any snapshot referencing `customCardRevisionId`.
        if !revealed_custom_ids.is_empty()
            && let Some(seat_idx) = viewer_seat_index
        {
            let _: serde_json::Value = repository.native_record(
                "record_revealed_custom_cards",
                &serde_json::json!({
                    "p_game_id": request.game_id,
                    "p_context_id": request.context_id,
                    "p_seat_index": seat_idx,
                    "p_revision_ids": revealed_custom_ids,
                }),
                None,
            )?;
        }
        composed.map(NativeReadOutcome::Ready)
    }
}

fn collect_revealed_custom_card_ids(snapshot: &PlayerSnapshot) -> Vec<Uuid> {
    let mut ids = std::collections::BTreeSet::new();
    for obj in &snapshot.visible_objects {
        if let crate::player_wire::PlayerObjectIdentity::Known {
            custom_card_revision_id: Some(rev_id),
            ..
        } = &obj.identity
        {
            ids.insert(*rev_id);
        }
    }
    ids.into_iter().collect()
}
fn classify_refresh(
    current: NativeHumanAccessOutcome,
    previous: &NativeHumanAccess,
    recovered: Option<&RecoveredNativeGame>,
) -> Result<Option<NativeReadRefusal>, NativeSourceError> {
    match current {
        NativeHumanAccessOutcome::Unauthorized => Ok(Some(NativeReadRefusal::Unauthorized)),
        NativeHumanAccessOutcome::Unavailable => Ok(Some(NativeReadRefusal::Unavailable)),
        NativeHumanAccessOutcome::Granted(current) => {
            // A replay manifest published meanwhile changes no game state the
            // composed response depends on; any other change is stale.
            if !previous.same_delivery_source(&current)
                && !previous.same_except_publication(&current)
            {
                return Ok(Some(NativeReadRefusal::Stale));
            }
            if let Some(recovered) = recovered {
                current.bind(recovered)?;
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_classifies_synthetic_policy_outcomes_without_delivering_old_views() {
        // Contract classification only; actual Auth and cut interleavings have
        // separate owned HTTP controls. These are not source-qualified states.
        let previous = NativeHumanAccess::fixture_for_outcome_test(0);
        assert!(matches!(
            classify_refresh(NativeHumanAccessOutcome::Unauthorized, &previous, None).unwrap(),
            Some(NativeReadRefusal::Unauthorized)
        ));
        assert!(matches!(
            classify_refresh(NativeHumanAccessOutcome::Unavailable, &previous, None).unwrap(),
            Some(NativeReadRefusal::Unavailable)
        ));
        assert!(matches!(
            classify_refresh(
                NativeHumanAccessOutcome::Granted(NativeHumanAccess::fixture_for_outcome_test(1)),
                &previous,
                None
            )
            .unwrap(),
            Some(NativeReadRefusal::Stale)
        ));
        assert!(
            classify_refresh(
                NativeHumanAccessOutcome::Granted(NativeHumanAccess::fixture_for_outcome_test(0)),
                &previous,
                None
            )
            .unwrap()
            .is_none()
        );
        // A replay manifest published between the observations is not stale;
        // the same publication plus a revision change is.
        let completed = NativeHumanAccess::fixture_for_publication_test(0, false);
        assert!(
            classify_refresh(
                NativeHumanAccessOutcome::Granted(NativeHumanAccess::fixture_for_publication_test(
                    0, true
                )),
                &completed,
                None
            )
            .unwrap()
            .is_none()
        );
        assert!(matches!(
            classify_refresh(
                NativeHumanAccessOutcome::Granted(NativeHumanAccess::fixture_for_publication_test(
                    1, true
                )),
                &completed,
                None
            )
            .unwrap(),
            Some(NativeReadRefusal::Stale)
        ));
    }
}
