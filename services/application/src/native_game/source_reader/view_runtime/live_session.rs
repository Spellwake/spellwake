//! RAM-authoritative live match sessions for high-concurrency human-vs-human play.
//!
//! Active human-vs-human matches execute moves, cast-batches, view projections, and
//! SSE frame notifications in RAM. The first move in each dirty batch reserves the
//! SQL checkpoint against remote clock commits. Pending transitions are flushed via
//! `app.commit_native_ram_batch` on:
//! - terminal game completion / concession (synchronously, before returning the ack),
//! - periodic background checkpoints (every 30s, 32 moves, or 20s idle),
//! - graceful `SIGTERM` shutdown (all dirty games drained before exit), and
//! - explicit durability barriers (`/reconnect`, `/history`, response-clock sweeps).
use super::*;
use crate::{
    native_game::{
        input_codec::{CachedVerifiedView, prepare_ram_view},
        source_reader::rule_rejection::RuleRejection,
    },
    player_wire::{PlayerCommand, PlayerCommandAck, PlayerSnapshot},
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const ENTROPY_REFILL_THRESHOLD: usize = 256;
const RAM_FLUSH_INTERVAL: Duration = Duration::from_secs(120);
const RAM_FLUSH_IDLE: Duration = Duration::from_secs(45);
const RAM_FLUSH_RETRY_BACKOFF: Duration = Duration::from_secs(5);
const RAM_FLUSH_STEP_THRESHOLD: usize = 128;
const RAM_MAX_PENDING_STEPS_BEFORE_BACKPRESSURE: usize = 256;
const RAM_BACKPRESSURE_FAILURE_THRESHOLD: u8 = 3;
const RAM_SHUTDOWN_FLUSH_ATTEMPTS: usize = 3;
const RAM_EVICT_IDLE: Duration = Duration::from_secs(600);
const RAM_MAX_BATCH_CHUNK: usize = 128;
const RAM_MAX_RECEIPTS_PER_GAME: usize = 512;

enum FlushError {
    /// Transient transport, Storage, timeout, or Postgres overload failure.
    /// Pending ACK'd steps MUST remain resident in RAM and retry without eviction.
    Transient(NativeSourceError),
    /// Postgres authoritatively confirmed this host lost the fence epoch or the
    /// game is no longer active/available, so further commits on this fence are impossible.
    OwnershipLost(NativeSourceError),
}

fn is_ownership_lost_fail(data: &BTreeMap<String, String>) -> bool {
    data.contains_key("fence") || data.get("game").map(String::as_str) == Some("unavailable")
}

fn should_apply_backpressure_for(pending_len: usize, flush_failures: u8) -> bool {
    pending_len > 0
        && (pending_len >= RAM_MAX_PENDING_STEPS_BEFORE_BACKPRESSURE
            || flush_failures >= RAM_BACKPRESSURE_FAILURE_THRESHOLD)
}

fn refusal(field: &str, reason: &str) -> ApiResponse<PlayerCommandAck> {
    ApiResponse::Fail {
        data: BTreeMap::from([(field.to_owned(), reason.to_owned())]),
    }
}

struct PendingRamStep {
    actor_seat_id: Uuid,
    account_id: Uuid,
    original: PlayerCommand,
    input_bytes: Vec<u8>,
    input_ref: NativeArtifactRef,
    prior_checkpoint: NativeCheckpoint,
    next_checkpoint: NativeCheckpoint,
}

pub(super) struct LiveGameSession {
    game_id: Uuid,
    match_id: Uuid,
    context_id: Uuid,
    recovered_base: RecoveredNativeGame,
    /// `account_id -> seat_id` for every human seat in this match.
    human_seats: HashMap<Uuid, Uuid>,
    roster: Vec<Uuid>,
    checkpoint: NativeCheckpoint,
    last_event_sequence: Amount,
    flushed_revision: u64,
    last_flushed_paused: Option<BTreeMap<Uuid, bool>>,
    flush_failures: u8,
    last_flush_error_tag: Option<String>,
    last_flush_attempt_at: Option<Instant>,
    pending_entropy_refill: Option<(Uuid, NativeHostOwner)>,
    pending: Vec<PendingRamStep>,
    writer: Uuid,
    flush_uncertain: bool,
    reservation_uncertain: bool,
    receipts: HashMap<Uuid, (PlayerCommand, ApiResponse<PlayerCommandAck>)>,
    /// Cached views for the current `checkpoint.basis().revision` keyed by `viewer_seat_id`.
    views_revision: u64,
    views: HashMap<Uuid, CachedVerifiedView>,
    last_flushed_at: Instant,
    last_activity_at: Instant,
}

impl LiveGameSession {
    fn from_recovered(recovered: RecoveredNativeGame) -> Option<Self> {
        if recovered.checkpoint().state().outcome().is_some()
            || recovered.source().match_availability() != Availability::Available
        {
            return None;
        }
        let mut human_seats = HashMap::new();
        let mut roster = Vec::new();
        for (seat_id, account_id, kind) in recovered.source().controllers() {
            if kind != ControllerKind::Human {
                return None;
            }
            let account = account_id?;
            human_seats.insert(account, seat_id);
            roster.push(seat_id);
        }
        if human_seats.is_empty() {
            return None;
        }
        let game_id = recovered.source().game_id();
        let match_id = recovered.source().match_id();
        let context_id = recovered.source().context_ids().0;
        let checkpoint = recovered.checkpoint().clone();
        let last_event_sequence = recovered.source().last_event_sequence().clone();
        let flushed_revision = checkpoint.basis().revision.get();
        let now = Instant::now();
        Some(Self {
            game_id,
            match_id,
            context_id,
            recovered_base: recovered,
            human_seats,
            roster,
            checkpoint,
            last_event_sequence,
            flushed_revision,
            last_flushed_paused: None,
            flush_failures: 0,
            last_flush_error_tag: None,
            last_flush_attempt_at: None,
            pending_entropy_refill: None,
            pending: Vec::new(),
            writer: Uuid::new_v4(),
            flush_uncertain: false,
            reservation_uncertain: false,
            receipts: HashMap::new(),
            views_revision: flushed_revision,
            views: HashMap::new(),
            last_flushed_at: now,
            last_activity_at: now,
        })
    }

    fn seat_for_account(&self, account_id: Uuid, context_id: Uuid) -> Option<Uuid> {
        if self.context_id != context_id {
            return None;
        }
        self.human_seats.get(&account_id).copied()
    }

    fn get_or_build_view(
        &mut self,
        programs: &NativeProgramSource,
        viewer_seat_id: Uuid,
    ) -> Result<&CachedVerifiedView, NativeSourceError> {
        let rev = self.checkpoint.basis().revision.get();
        if self.views_revision != rev {
            self.views.clear();
            self.views_revision = rev;
        }
        if !self.views.contains_key(&viewer_seat_id) {
            let provenance = self.checkpoint.provenance().ok_or_else(invalid)?;
            let display = NativeImmutableDisplay::new(programs, provenance)
                .map_err(|error| NativeSourceError(Failure::Initial(error)))?;
            let binding = self
                .checkpoint
                .binding(viewer_seat_id)
                .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            let metadata = NativeProjectionMetadata {
                through_event_sequence: self.last_event_sequence.clone(),
                deadline_at: None,
                disclosure: NativeDisclosure::LiveParticipant,
            };
            let cached = prepare_ram_view(self.checkpoint.state(), binding, &metadata, &display)
                .map_err(|error| NativeSourceError(Failure::View(error)))?;
            self.views.insert(viewer_seat_id, cached);
        }
        self.views.get(&viewer_seat_id).ok_or_else(invalid)
    }

    fn record_receipt(&mut self, original: PlayerCommand, response: ApiResponse<PlayerCommandAck>) {
        if self.receipts.len() >= RAM_MAX_RECEIPTS_PER_GAME {
            self.receipts.clear();
        }
        self.receipts
            .insert(original.request_id, (original, response));
    }

    fn needs_background_flush(&self) -> bool {
        if self.pending.is_empty() {
            return self.reservation_uncertain;
        }
        if self.checkpoint.state().outcome().is_some()
            || self.pending_entropy_refill.is_some()
            || self.flush_failures > 0
        {
            return self
                .last_flush_attempt_at
                .is_none_or(|at| at.elapsed() >= RAM_FLUSH_RETRY_BACKOFF);
        }
        // Deterministic per-game jitter (0..59s) spreads background SQL flushes evenly
        // instead of creating synchronized 60s checkpoint bursts on small Postgres tiers.
        let jitter = Duration::from_secs((self.game_id.as_u128() % 60) as u64);
        self.pending.len() >= RAM_FLUSH_STEP_THRESHOLD
            || self.last_flushed_at.elapsed() >= RAM_FLUSH_INTERVAL + jitter
            || self.last_activity_at.elapsed() >= RAM_FLUSH_IDLE
    }

    fn cancel_uncertain_reservation(
        &mut self,
        repository: &NativeSourceRepository,
    ) -> Result<(), NativeSourceError> {
        if !self.reservation_uncertain {
            return Ok(());
        }
        let (_, fence, _, _, _) = self.recovered_base.source().operational_basis();
        let released: bool = repository
            .backend
            .rpc(
                "cancel_native_ram_reservation",
                &json!({
                    "p_game":self.game_id, "p_epoch":fence, "p_writer":self.writer,
                }),
            )
            .map_err(|error| NativeSourceError(Failure::Backend(error)))?;
        if !released {
            return Err(invalid());
        }
        self.reservation_uncertain = false;
        self.writer = Uuid::new_v4();
        Ok(())
    }

    fn reserve_batch(
        &mut self,
        repository: &NativeSourceRepository,
    ) -> Result<bool, NativeSourceError> {
        if !self.pending.is_empty() {
            return Ok(true);
        }
        self.cancel_uncertain_reservation(repository)?;
        self.reservation_uncertain = true;
        let (owner, fence, _, _, _) = self.recovered_base.source().operational_basis();
        let reserved = repository
            .backend
            .rpc(
                "reserve_native_ram_batch",
                &json!({
                    "p_game": self.game_id, "p_owner": owner, "p_epoch": fence,
                    "p_revision": self.flushed_revision.to_string(), "p_writer": self.writer,
                    "p_deployment": crate::supervisor_lease::ram_handoff_id(),
                }),
            )
            .map_err(|error| NativeSourceError(Failure::Backend(error)));
        if reserved.is_err() {
            // Try to free the game immediately. If the network is still down,
            // the same token survives for the background and shutdown drains.
            let _ = self.cancel_uncertain_reservation(repository);
        } else {
            self.reservation_uncertain = false;
        }
        reserved
    }

    fn should_apply_backpressure(&self) -> bool {
        // A lost final response may already have released our SQL reservation.
        // Resolve that exact batch before accepting any more RAM moves.
        self.flush_uncertain
            || should_apply_backpressure_for(self.pending.len(), self.flush_failures)
    }

    fn is_evictable(&self) -> bool {
        self.pending.is_empty()
            && !self.reservation_uncertain
            && self.pending_entropy_refill.is_none()
            && self.last_activity_at.elapsed() >= RAM_EVICT_IDLE
    }

    fn record_flush_failure(&mut self, pending_count: usize, err: &NativeSourceError) {
        self.flush_failures = self.flush_failures.saturating_add(1);
        self.last_flush_attempt_at = Some(Instant::now());
        let reason = self
            .last_flush_error_tag
            .clone()
            .unwrap_or_else(|| err.to_string());
        crate::overload_monitor::record_ram_flush_failure(
            self.game_id,
            pending_count,
            self.flush_failures,
            &reason,
        );
    }
}

pub(crate) struct RamLiveView {
    pub(crate) match_id: Uuid,
    pub(crate) viewer_seat_id: Uuid,
    pub(crate) roster: Vec<Uuid>,
    pub(crate) snapshot: PlayerSnapshot,
    pub(crate) through_event_sequence: Amount,
}

pub(crate) enum RamCommandOutcome {
    /// Game is not running in RAM mode; fall back to synchronous Postgres path.
    NotRamEligible,
    /// Caller is not a seated human participant in this game/context.
    Unavailable,
    /// Executed in RAM (with optional immediate post-command snapshot).
    Handled {
        response: ApiResponse<PlayerCommandAck>,
        snapshot: Option<Box<PlayerSnapshot>>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RamBatchAck {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    game_id: Uuid,
    accepted_revision: Amount,
    committed_steps: u64,
}

fn live_session_load_lock(game_id: Uuid) -> Arc<Mutex<()>> {
    static LOCKS: std::sync::OnceLock<Mutex<HashMap<Uuid, Arc<Mutex<()>>>>> =
        std::sync::OnceLock::new();
    let table = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = table
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.len() > 512 {
        guard.retain(|_, lock| Arc::strong_count(lock) > 1);
    }
    Arc::clone(
        guard
            .entry(game_id)
            .or_insert_with(|| Arc::new(Mutex::new(()))),
    )
}

impl NativeGameRuntime {
    pub(crate) fn is_ram_live_enabled(&self) -> bool {
        self.ram_mode
    }

    /// Enable or disable RAM-authoritative live human-vs-human match sessions.
    #[must_use]
    pub fn with_ram_live_games(mut self, enabled: bool) -> Self {
        self.ram_mode = enabled;
        self
    }

    fn get_live_session(&self, game_id: Uuid) -> Option<Arc<Mutex<LiveGameSession>>> {
        self.live_games
            .lock()
            .ok()
            .and_then(|guard| guard.get(&game_id).cloned())
    }

    fn remove_live_session(&self, game_id: Uuid) {
        if let Ok(mut guard) = self.live_games.lock() {
            guard.remove(&game_id);
        }
        self.evict_game_caches(game_id);
    }

    /// Evict any cached RAM live-game session after an out-of-band host commit
    /// (such as an anti-rope timeout) advances the authoritative SQL frontier.
    /// Preserves `self.movements` history and viewer baselines so the caller can
    /// record the authoritative transition step without forcing a snapshot reset.
    /// Refuses to drop a session that still holds un-flushed ACK'd pending moves.
    pub(super) fn invalidate_live_session_for_transition(&self, game_id: Uuid) {
        if let Ok(mut guard) = self.live_games.lock() {
            if let Some(existing) = guard.get(&game_id)
                && let Ok(session) = existing.lock()
                && (!session.pending.is_empty() || session.reservation_uncertain)
            {
                tracing::error!(
                    game_id = %game_id,
                    pending_steps = session.pending.len(),
                    "refusing to invalidate RAM live session with un-flushed pending moves"
                );
                return;
            }
            guard.remove(&game_id);
        }
        self.checkpoints.evict_game(game_id);
        self.views.evict_game(game_id);
    }

    /// Evict any cached RAM live-game session and all associated caches.
    /// Refuses to drop a session that still holds un-flushed ACK'd pending moves.
    #[allow(dead_code)]
    pub(super) fn evict_live_session(&self, game_id: Uuid) {
        if let Ok(mut guard) = self.live_games.lock() {
            if let Some(existing) = guard.get(&game_id)
                && let Ok(session) = existing.lock()
                && (!session.pending.is_empty() || session.reservation_uncertain)
            {
                tracing::error!(
                    game_id = %game_id,
                    pending_steps = session.pending.len(),
                    "refusing to evict RAM live session with un-flushed pending moves"
                );
                return;
            }
            guard.remove(&game_id);
        }
        self.evict_game_caches(game_id);
    }

    fn finish_post_flush_action(
        &self,
        repository: &NativeSourceRepository,
        game_id: Uuid,
        action: Option<FlushReason>,
    ) {
        let Some(reason) = action else {
            return;
        };
        match reason {
            FlushReason::Terminal | FlushReason::OwnershipLost => {
                self.remove_live_session(game_id);
            }
            FlushReason::EntropyLow { viewer, owner } => {
                if let Err(err) =
                    self.refill_entropy_best_effort(repository, &owner, viewer, game_id)
                {
                    tracing::warn!(
                        game_id = %game_id,
                        error = %err,
                        "best-effort mid-game entropy refill failed after RAM flush"
                    );
                }
                self.remove_live_session(game_id);
            }
        }
    }

    /// Flush every dirty RAM session that has been idle for at least `min_idle`
    /// so Postgres sees the latest accepted frontier before anti-rope timeout checks.
    pub(super) fn flush_idle_live_games(
        &self,
        repository: &NativeSourceRepository,
        min_idle: Duration,
    ) {
        if !self.ram_mode {
            return;
        }
        let candidates: Vec<(Uuid, Arc<Mutex<LiveGameSession>>)> = {
            let Ok(guard) = self.live_games.lock() else {
                return;
            };
            guard
                .iter()
                .map(|(id, arc)| (*id, Arc::clone(arc)))
                .collect()
        };
        let mut evict_lost = Vec::new();
        for (game_id, session_arc) in candidates {
            let Ok(mut session) = session_arc.lock() else {
                continue;
            };
            if session.pending.is_empty() || session.last_activity_at.elapsed() < min_idle {
                continue;
            }
            let pending_count = session.pending.len();
            match self.flush_locked_session(repository, &mut session) {
                Ok(()) => {}
                Err(FlushError::Transient(err)) => {
                    session.record_flush_failure(pending_count, &err);
                    tracing::warn!(
                        game_id = %game_id,
                        pending_steps = pending_count,
                        failures = session.flush_failures,
                        error = %err,
                        "idle RAM live-game flush failed before anti-rope sweep; retaining pending moves"
                    );
                }
                Err(FlushError::OwnershipLost(err)) => {
                    session.record_flush_failure(pending_count, &err);
                    tracing::warn!(
                        game_id = %game_id,
                        pending_steps = pending_count,
                        error = %err,
                        "idle RAM live-game flush lost host ownership; evicting stale session"
                    );
                    evict_lost.push(game_id);
                }
            }
        }
        for game_id in evict_lost {
            self.remove_live_session(game_id);
        }
    }

    /// Snapshot live RAM session metrics for overload monitoring and diagnostics.
    pub(crate) fn ram_live_metrics(&self) -> (usize, usize) {
        let Ok(guard) = self.live_games.lock() else {
            return (0, 0);
        };
        let games = guard.len();
        let mut pending_steps = 0usize;
        for session_arc in guard.values() {
            if let Ok(session) = session_arc.try_lock() {
                pending_steps = pending_steps.saturating_add(session.pending.len());
            }
        }
        (games, pending_steps)
    }

    /// Return an existing warm `LiveGameSession` or lazily load an eligible active
    /// human-vs-human game under the trusted host owner. Returns `Ok(None)` if the
    /// game is ineligible (e.g. has AI seats, already finished, or not owned here).
    fn get_or_load_live_session(
        &self,
        repository: &NativeSourceRepository,
        owner: &NativeHostOwner,
        game_id: Uuid,
    ) -> Result<Option<Arc<Mutex<LiveGameSession>>>, NativeSourceError> {
        if !self.ram_mode {
            return Ok(None);
        }
        if let Some(existing) = self.get_live_session(game_id) {
            return Ok(Some(existing));
        }
        if !crate::supervisor_lease::ram_handoff_ready(&repository.backend) {
            // Return an unavailable response, never fall through to the SQL writer.
            return Err(invalid());
        }
        // Single-flight per-game load so simultaneous host+guest `/stream` opens
        // only hit Postgres once instead of stampeding duplicate cold recoveries.
        let load_lock = live_session_load_lock(game_id);
        let _serial = load_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = self.get_live_session(game_id) {
            return Ok(Some(existing));
        }
        let Some(recovered) = repository.recover_owned_history_cached(
            game_id,
            &self.store,
            &self.programs,
            self.recovery.clone(),
            owner,
            &self.checkpoints,
        )?
        else {
            return Ok(None);
        };
        let Some(session) = LiveGameSession::from_recovered(recovered) else {
            return Ok(None);
        };
        let Ok(mut guard) = self.live_games.lock() else {
            return Ok(None);
        };
        let entry = guard
            .entry(game_id)
            .or_insert_with(|| Arc::new(Mutex::new(session)));
        Ok(Some(Arc::clone(entry)))
    }

    /// Read a human viewer's current live snapshot directly from RAM if the game is
    /// resident (or eligible to load in RAM mode). Zero Postgres/Storage I/O when warm.
    pub(crate) fn ram_human_view(
        &self,
        repository: &NativeSourceRepository,
        owner: Option<&NativeHostOwner>,
        actor: &RequestActor,
        game_id: Uuid,
        context_id: Uuid,
        allow_forward_movements: bool,
    ) -> Result<Option<RamLiveView>, NativeSourceError> {
        if !self.ram_mode {
            return Ok(None);
        }
        let Some(account_id) = actor.account() else {
            return Ok(None);
        };
        let session_arc = match self.get_live_session(game_id) {
            Some(arc) => arc,
            None => {
                let Some(owner) = owner else {
                    return Ok(None);
                };
                match self.get_or_load_live_session(repository, owner, game_id)? {
                    Some(arc) => arc,
                    None => return Ok(None),
                }
            }
        };
        let mut post_flush = None;
        let result = {
            let Ok(mut session) = session_arc.lock() else {
                return Ok(None);
            };
            if session.checkpoint.state().outcome().is_some() {
                if !session.pending.is_empty() {
                    let pending_count = session.pending.len();
                    match self.flush_locked_session(repository, &mut session) {
                        Ok(()) => {
                            post_flush = Some(FlushReason::Terminal);
                            Ok(None)
                        }
                        Err(FlushError::OwnershipLost(_)) => {
                            post_flush = Some(FlushReason::OwnershipLost);
                            Ok(None)
                        }
                        Err(FlushError::Transient(err)) => {
                            session.record_flush_failure(pending_count, &err);
                            Err(err)
                        }
                    }
                } else {
                    Ok(None)
                }
            } else {
                let Some(viewer_seat_id) = session.seat_for_account(account_id, context_id) else {
                    return Ok(None);
                };
                session.last_activity_at = Instant::now();
                let match_id = session.match_id;
                let roster = session.roster.clone();
                let through_event_sequence = session.last_event_sequence.clone();
                let cached = session
                    .get_or_build_view(&self.programs, viewer_seat_id)?
                    .clone();
                let binding = session
                    .checkpoint
                    .binding(viewer_seat_id)
                    .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
                let restored = crate::native_game::input_codec::RestoredNativeView::from_cached(
                    session.checkpoint.state(),
                    binding,
                    cached.reference.clone(),
                    cached,
                )
                .map_err(|error| NativeSourceError(Failure::View(error)))?;
                let mut snapshot = restored.snapshot().clone();
                self.attach_movements_for_scope(
                    restored.scope(),
                    &mut snapshot,
                    NativeDisclosure::LiveParticipant,
                    None,
                    allow_forward_movements,
                    crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                );
                Ok(Some(RamLiveView {
                    match_id,
                    viewer_seat_id,
                    roster,
                    snapshot,
                    through_event_sequence,
                }))
            }
        };
        self.finish_post_flush_action(repository, game_id, post_flush);
        result
    }

    /// Evaluate a read-only view closure directly against the resident RAM session
    /// (with full `RestoredNativeView` scope + legal surface) when warm in RAM.
    pub(crate) fn with_ram_human_view<T>(
        &self,
        repository: &NativeSourceRepository,
        owner: Option<&NativeHostOwner>,
        actor: &RequestActor,
        game_id: Uuid,
        context_id: Uuid,
        compose: impl FnOnce(
            &crate::native_game::input_codec::RestoredNativeView<'_>,
        ) -> Result<T, NativeSourceError>,
    ) -> Result<Option<T>, NativeSourceError> {
        if !self.ram_mode {
            return Ok(None);
        }
        let Some(account_id) = actor.account() else {
            return Ok(None);
        };
        let session_arc = match self.get_live_session(game_id) {
            Some(arc) => arc,
            None => {
                let Some(owner) = owner else {
                    return Ok(None);
                };
                match self.get_or_load_live_session(repository, owner, game_id)? {
                    Some(arc) => arc,
                    None => return Ok(None),
                }
            }
        };
        let mut post_flush = None;
        let result = {
            let Ok(mut session) = session_arc.lock() else {
                return Ok(None);
            };
            if session.checkpoint.state().outcome().is_some() {
                if !session.pending.is_empty() {
                    let pending_count = session.pending.len();
                    match self.flush_locked_session(repository, &mut session) {
                        Ok(()) => {
                            post_flush = Some(FlushReason::Terminal);
                            Ok(None)
                        }
                        Err(FlushError::OwnershipLost(_)) => {
                            post_flush = Some(FlushReason::OwnershipLost);
                            Ok(None)
                        }
                        Err(FlushError::Transient(err)) => {
                            session.record_flush_failure(pending_count, &err);
                            Err(err)
                        }
                    }
                } else {
                    Ok(None)
                }
            } else {
                let Some(viewer_seat_id) = session.seat_for_account(account_id, context_id) else {
                    return Ok(None);
                };
                session.last_activity_at = Instant::now();
                let cached = session
                    .get_or_build_view(&self.programs, viewer_seat_id)?
                    .clone();
                let binding = session
                    .checkpoint
                    .binding(viewer_seat_id)
                    .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
                let view = crate::native_game::input_codec::RestoredNativeView::from_cached(
                    session.checkpoint.state(),
                    binding,
                    cached.reference.clone(),
                    cached,
                )
                .map_err(|error| NativeSourceError(Failure::View(error)))?;
                Ok(Some(compose(&view)?))
            }
        };
        self.finish_post_flush_action(repository, game_id, post_flush);
        result
    }

    /// Check if `game_id` is currently warm in RAM and return its current revision
    /// without hitting Postgres (for SSE idle reconciliation).
    pub(crate) fn ram_current_revision(&self, game_id: Uuid) -> Option<u64> {
        let session_arc = self.get_live_session(game_id)?;
        let session = session_arc.lock().ok()?;
        Some(session.checkpoint.basis().revision.get())
    }

    /// Execute a single human command in RAM when `ram_mode` is enabled and the game
    /// is an eligible active human-vs-human match. Flushes synchronously on terminal
    /// outcome or low entropy; otherwise returns immediately with zero DB/Storage I/O.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ram_command_current(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        owner: &NativeHostOwner,
        original: &PlayerCommand,
        wants_view: bool,
    ) -> Result<RamCommandOutcome, NativeSourceError> {
        if !self.ram_mode {
            return Ok(RamCommandOutcome::NotRamEligible);
        }
        #[cfg(debug_assertions)]
        if matches!(
            original.action,
            crate::player_wire::PlayerAction::Developer { .. }
        ) {
            // Flush any pending RAM moves durably before developer adjustments drop RAM state.
            self.flush_live_game(repository, original.basis.game_id)?;
            self.remove_live_session(original.basis.game_id);
            return Ok(RamCommandOutcome::NotRamEligible);
        }
        let Some(account_id) = actor.account() else {
            return Ok(RamCommandOutcome::NotRamEligible);
        };
        let Some(session_arc) =
            self.get_or_load_live_session(repository, owner, original.basis.game_id)?
        else {
            return Ok(RamCommandOutcome::NotRamEligible);
        };
        let mut flush_reason: Option<FlushReason> = None;
        let outcome: Result<RamCommandOutcome, NativeSourceError> = (|| {
            let Ok(mut session) = session_arc.lock() else {
                return Err(invalid());
            };
            let Some(seat_id) = session.seat_for_account(account_id, original.basis.context_id)
            else {
                return Ok(RamCommandOutcome::Unavailable);
            };
            if let Some((prior_cmd, prior_resp)) =
                session.receipts.get(&original.request_id).cloned()
            {
                let response = if prior_cmd == *original {
                    prior_resp
                } else {
                    refusal("request", "conflict")
                };
                // Never return a cached Success ACK for a terminal or entropy-low transition
                // while its pending flush is still un-committed in Postgres.
                if matches!(response, ApiResponse::Success { .. })
                    && !session.pending.is_empty()
                    && (session.checkpoint.state().outcome().is_some()
                        || session.pending_entropy_refill.is_some())
                {
                    let pending_count = session.pending.len();
                    match self.flush_locked_session(repository, &mut session) {
                        Ok(()) => {
                            let rev = session.checkpoint.basis().revision.get();
                            if session.checkpoint.state().outcome().is_some() {
                                flush_reason = Some(FlushReason::Terminal);
                            } else if let Some((viewer, refill_owner)) =
                                session.pending_entropy_refill.take()
                            {
                                flush_reason = Some(FlushReason::EntropyLow {
                                    viewer,
                                    owner: refill_owner,
                                });
                            }
                            self.notify_game(original.basis.game_id, rev);
                        }
                        Err(FlushError::Transient(err)) => {
                            session.record_flush_failure(pending_count, &err);
                            return Err(err);
                        }
                        Err(FlushError::OwnershipLost(err)) => {
                            session.record_flush_failure(pending_count, &err);
                            flush_reason = Some(FlushReason::OwnershipLost);
                            return Err(err);
                        }
                    }
                }
                let snapshot = if wants_view && matches!(response, ApiResponse::Success { .. }) {
                    session
                        .get_or_build_view(&self.programs, seat_id)
                        .ok()
                        .map(|v| Box::new(v.projection.snapshot().clone()))
                } else {
                    None
                };
                return Ok(RamCommandOutcome::Handled { response, snapshot });
            }
            if session.pending_entropy_refill.is_some() || session.should_apply_backpressure() {
                let pending_count = session.pending.len();
                match self.flush_locked_session(repository, &mut session) {
                    Ok(()) => {
                        if let Some((viewer, refill_owner)) = session.pending_entropy_refill.take()
                        {
                            flush_reason = Some(FlushReason::EntropyLow {
                                viewer,
                                owner: refill_owner,
                            });
                            return Ok(RamCommandOutcome::NotRamEligible);
                        }
                    }
                    Err(FlushError::Transient(err)) => {
                        session.record_flush_failure(pending_count, &err);
                        return Err(err);
                    }
                    Err(FlushError::OwnershipLost(err)) => {
                        session.record_flush_failure(pending_count, &err);
                        flush_reason = Some(FlushReason::OwnershipLost);
                        return Err(err);
                    }
                }
            }
            let current = session.checkpoint.basis().clone();
            if original.basis.game_id != current.game_id
                || original.basis.context_id != current.context_id
                || original.basis.epoch != current.epoch
                || original.basis.revision > current.revision
            {
                return Ok(RamCommandOutcome::Handled {
                    response: refusal("basis", "invalid"),
                    snapshot: None,
                });
            }
            if original.basis != current || session.checkpoint.state().outcome().is_some() {
                return Ok(RamCommandOutcome::Handled {
                    response: refusal("basis", "stale"),
                    snapshot: None,
                });
            }

            let encoded = if matches!(
                original.action,
                crate::player_wire::PlayerAction::Pass {}
                    | crate::player_wire::PlayerAction::Concede {}
            ) {
                let binding = session
                    .checkpoint
                    .binding(seat_id)
                    .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
                let scope = NativeScope::new(session.checkpoint.state(), binding)
                    .map_err(|error| NativeSourceError(Failure::Bridge(error)))?;
                match scope.propose(original) {
                    Ok(proposal) => scope
                        .encode_input(&proposal)
                        .map_err(|error| NativeSourceError(Failure::Input(error)))?,
                    Err(error) => {
                        let Some(rejection) = RuleRejection::from_bridge(&error) else {
                            return Err(NativeSourceError(Failure::Bridge(error)));
                        };
                        let resp = ApiResponse::Fail {
                            data: rejection.errors().clone(),
                        };
                        session.record_receipt(original.clone(), resp.clone());
                        return Ok(RamCommandOutcome::Handled {
                            response: resp,
                            snapshot: None,
                        });
                    }
                }
            } else {
                let cached = session.get_or_build_view(&self.programs, seat_id)?.clone();
                let binding = session
                    .checkpoint
                    .binding(seat_id)
                    .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
                let restored = RestoredNativeView::from_cached(
                    session.checkpoint.state(),
                    binding,
                    cached.reference.clone(),
                    cached,
                )
                .map_err(|error| NativeSourceError(Failure::View(error)))?;
                match restored.scope().propose(original) {
                    Ok(proposal) => restored
                        .scope()
                        .encode_input(&proposal)
                        .map_err(|error| NativeSourceError(Failure::Input(error)))?,
                    Err(error) => {
                        let Some(rejection) = RuleRejection::from_bridge(&error) else {
                            return Err(NativeSourceError(Failure::Bridge(error)));
                        };
                        let resp = ApiResponse::Fail {
                            data: rejection.errors().clone(),
                        };
                        session.record_receipt(original.clone(), resp.clone());
                        return Ok(RamCommandOutcome::Handled {
                            response: resp,
                            snapshot: None,
                        });
                    }
                }
            };

            let prior_checkpoint = session.checkpoint.clone();
            let prior_seq = session.last_event_sequence.clone();
            let (input_ref, next_checkpoint) = prior_checkpoint
                .append_in_memory(&encoded, NativeCheckpointInput::Player, seat_id)
                .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            let next_basis = next_checkpoint.basis().clone();
            let next_rev = next_basis.revision.get();
            if !session.reserve_batch(repository)? {
                flush_reason = Some(FlushReason::OwnershipLost);
                return Err(invalid());
            }
            session.checkpoint = next_checkpoint.clone();
            session.last_event_sequence = session
                .last_event_sequence
                .checked_add(&Amount::from(1))
                .map_err(|_| invalid())?;
            self.record_movement_step(
                original.basis.game_id,
                original.basis.context_id,
                prior_seq,
                session.last_event_sequence.clone(),
                &prior_checkpoint,
                &next_checkpoint,
            );
            session.views.clear();
            session.views_revision = next_rev;
            session.last_activity_at = Instant::now();
            session.pending.push(PendingRamStep {
                actor_seat_id: seat_id,
                account_id,
                original: original.clone(),
                input_bytes: encoded,
                input_ref,
                prior_checkpoint,
                next_checkpoint: next_checkpoint.clone(),
            });

            let ack = PlayerCommandAck {
                request_id: original.request_id,
                actor_seat_id: seat_id,
                basis: next_basis,
            };
            let response = ApiResponse::Success { data: ack };
            session.record_receipt(original.clone(), response.clone());
            let snapshot = if wants_view {
                session
                    .get_or_build_view(&self.programs, seat_id)
                    .ok()
                    .cloned()
                    .and_then(|cached| {
                        let binding = session.checkpoint.binding(seat_id).ok()?;
                        let restored =
                            crate::native_game::input_codec::RestoredNativeView::from_cached(
                                session.checkpoint.state(),
                                binding,
                                cached.reference.clone(),
                                cached,
                            )
                            .ok()?;
                        let mut snap = restored.snapshot().clone();
                        self.attach_movements_for_scope(
                            restored.scope(),
                            &mut snap,
                            NativeDisclosure::LiveParticipant,
                            None,
                            true,
                            crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                        );
                        Some(Box::new(snap))
                    })
            } else {
                None
            };

            if next_checkpoint.state().outcome().is_some() {
                flush_reason = Some(FlushReason::Terminal);
            } else if next_checkpoint
                .state()
                .entropy()
                .is_some_and(|tape| tape.remaining() < ENTROPY_REFILL_THRESHOLD)
            {
                session.pending_entropy_refill = Some((seat_id, owner.clone()));
                flush_reason = Some(FlushReason::EntropyLow {
                    viewer: seat_id,
                    owner: owner.clone(),
                });
            }

            if flush_reason.is_some() {
                let pending_count = session.pending.len();
                match self.flush_locked_session(repository, &mut session) {
                    Ok(()) => {
                        session.pending_entropy_refill = None;
                    }
                    Err(FlushError::Transient(err)) => {
                        // Keep pending moves and receipt intact so idempotent retry or the
                        // background sweeper commits cleanly once Postgres/Storage recovers.
                        session.record_flush_failure(pending_count, &err);
                        flush_reason = None;
                        return Err(err);
                    }
                    Err(FlushError::OwnershipLost(err)) => {
                        session.record_flush_failure(pending_count, &err);
                        flush_reason = Some(FlushReason::OwnershipLost);
                        return Err(err);
                    }
                }
            }

            self.notify_game(original.basis.game_id, next_rev);
            Ok(RamCommandOutcome::Handled { response, snapshot })
        })();

        self.finish_post_flush_action(repository, original.basis.game_id, flush_reason);
        outcome
    }

    /// Execute a human mana-and-cast batch (0..=32 mana activations + 1 cast/activation)
    /// atomically in RAM when `ram_mode` is enabled and the game is eligible.
    pub(crate) fn ram_cast_batch(
        &self,
        repository: &NativeSourceRepository,
        actor: &RequestActor,
        owner: &NativeHostOwner,
        originals: &[PlayerCommand],
        wants_view: bool,
    ) -> Result<RamCommandOutcome, NativeSourceError> {
        if !self.ram_mode {
            return Ok(RamCommandOutcome::NotRamEligible);
        }
        let Some(first) = originals.first() else {
            return Ok(RamCommandOutcome::Handled {
                response: refusal("batch", "invalid mana-and-cast batch"),
                snapshot: None,
            });
        };
        let Some(account_id) = actor.account() else {
            return Ok(RamCommandOutcome::NotRamEligible);
        };
        let Some(session_arc) =
            self.get_or_load_live_session(repository, owner, first.basis.game_id)?
        else {
            return Ok(RamCommandOutcome::NotRamEligible);
        };
        let mut flush_reason: Option<FlushReason> = None;
        let outcome: Result<RamCommandOutcome, NativeSourceError> = (|| {
            let Ok(mut session) = session_arc.lock() else {
                return Err(invalid());
            };
            let Some(seat_id) = session.seat_for_account(account_id, first.basis.context_id) else {
                return Ok(RamCommandOutcome::Unavailable);
            };
            // Check if the batch was already accepted/rejected in RAM (retry idempotency).
            if let Some(last) = originals.last()
                && let Some((prior_cmd, prior_resp)) =
                    session.receipts.get(&last.request_id).cloned()
            {
                let response = if prior_cmd.action == last.action {
                    prior_resp
                } else {
                    refusal("request", "conflict")
                };
                if matches!(response, ApiResponse::Success { .. })
                    && !session.pending.is_empty()
                    && (session.checkpoint.state().outcome().is_some()
                        || session.pending_entropy_refill.is_some())
                {
                    let pending_count = session.pending.len();
                    match self.flush_locked_session(repository, &mut session) {
                        Ok(()) => {
                            let rev = session.checkpoint.basis().revision.get();
                            if session.checkpoint.state().outcome().is_some() {
                                flush_reason = Some(FlushReason::Terminal);
                            } else if let Some((viewer, refill_owner)) =
                                session.pending_entropy_refill.take()
                            {
                                flush_reason = Some(FlushReason::EntropyLow {
                                    viewer,
                                    owner: refill_owner,
                                });
                            }
                            self.notify_game(first.basis.game_id, rev);
                        }
                        Err(FlushError::Transient(err)) => {
                            session.record_flush_failure(pending_count, &err);
                            return Err(err);
                        }
                        Err(FlushError::OwnershipLost(err)) => {
                            session.record_flush_failure(pending_count, &err);
                            flush_reason = Some(FlushReason::OwnershipLost);
                            return Err(err);
                        }
                    }
                }
                let snapshot = if wants_view && matches!(response, ApiResponse::Success { .. }) {
                    session
                        .get_or_build_view(&self.programs, seat_id)
                        .ok()
                        .map(|v| Box::new(v.projection.snapshot().clone()))
                } else {
                    None
                };
                return Ok(RamCommandOutcome::Handled { response, snapshot });
            }
            if session.pending_entropy_refill.is_some() || session.should_apply_backpressure() {
                let pending_count = session.pending.len();
                match self.flush_locked_session(repository, &mut session) {
                    Ok(()) => {
                        if let Some((viewer, refill_owner)) = session.pending_entropy_refill.take()
                        {
                            flush_reason = Some(FlushReason::EntropyLow {
                                viewer,
                                owner: refill_owner,
                            });
                            return Ok(RamCommandOutcome::NotRamEligible);
                        }
                    }
                    Err(FlushError::Transient(err)) => {
                        session.record_flush_failure(pending_count, &err);
                        return Err(err);
                    }
                    Err(FlushError::OwnershipLost(err)) => {
                        session.record_flush_failure(pending_count, &err);
                        flush_reason = Some(FlushReason::OwnershipLost);
                        return Err(err);
                    }
                }
            }
            let current = session.checkpoint.basis().clone();
            if first.basis.epoch != current.epoch || first.basis.revision > current.revision {
                return Ok(RamCommandOutcome::Handled {
                    response: refusal("basis", "invalid"),
                    snapshot: None,
                });
            }
            if first.basis != current || session.checkpoint.state().outcome().is_some() {
                return Ok(RamCommandOutcome::Handled {
                    response: refusal("basis", "stale"),
                    snapshot: None,
                });
            }

            let cached = session.get_or_build_view(&self.programs, seat_id)?.clone();
            let binding = session
                .checkpoint
                .binding(seat_id)
                .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
            let restored = RestoredNativeView::from_cached(
                session.checkpoint.state(),
                binding,
                cached.reference.clone(),
                cached,
            )
            .map_err(|error| NativeSourceError(Failure::View(error)))?;
            let batch = match restored.scope().prepare_cast_batch(originals) {
                Ok(batch) => batch,
                Err(error) => {
                    return Ok(RamCommandOutcome::Handled {
                        response: refusal("batch", &error.to_string()),
                        snapshot: None,
                    });
                }
            };

            let mut staged_steps = Vec::with_capacity(originals.len());
            let mut running = session.checkpoint.clone();
            for (intent, step) in originals.iter().zip(batch.steps()) {
                let mut step_cmd = intent.clone();
                step_cmd.basis = running.basis().clone();
                let input_bytes = step.record().to_vec();
                let (input_ref, next_checkpoint) = running
                    .append_in_memory(&input_bytes, NativeCheckpointInput::Player, seat_id)
                    .map_err(|error| NativeSourceError(Failure::Checkpoint(error)))?;
                if next_checkpoint.candidate() != step.candidate() {
                    return Err(invalid());
                }
                staged_steps.push(PendingRamStep {
                    actor_seat_id: seat_id,
                    account_id,
                    original: step_cmd,
                    input_bytes,
                    input_ref,
                    prior_checkpoint: running,
                    next_checkpoint: next_checkpoint.clone(),
                });
                running = next_checkpoint;
            }

            let delta = u64::try_from(staged_steps.len()).unwrap_or(1);
            let final_step = staged_steps.last().ok_or_else(invalid)?;
            let final_basis = final_step.next_checkpoint.basis().clone();
            let final_rev = final_basis.revision.get();
            let final_request_id = final_step.original.request_id;
            let final_original = final_step.original.clone();
            let is_terminal = final_step.next_checkpoint.state().outcome().is_some();
            let low_entropy = !is_terminal
                && final_step
                    .next_checkpoint
                    .state()
                    .entropy()
                    .is_some_and(|tape| tape.remaining() < ENTROPY_REFILL_THRESHOLD);

            if !session.reserve_batch(repository)? {
                flush_reason = Some(FlushReason::OwnershipLost);
                return Err(invalid());
            }
            let mut step_seq = session.last_event_sequence.clone();
            for step in &staged_steps {
                let next_step_seq = step_seq
                    .checked_add(&Amount::from(1))
                    .map_err(|_| invalid())?;
                self.record_movement_step(
                    first.basis.game_id,
                    first.basis.context_id,
                    step_seq,
                    next_step_seq.clone(),
                    &step.prior_checkpoint,
                    &step.next_checkpoint,
                );
                step_seq = next_step_seq;
                let ack = PlayerCommandAck {
                    request_id: step.original.request_id,
                    actor_seat_id: seat_id,
                    basis: step.next_checkpoint.basis().clone(),
                };
                session.record_receipt(step.original.clone(), ApiResponse::Success { data: ack });
            }
            session.pending.extend(staged_steps);
            session.checkpoint = running;
            session.last_event_sequence = session
                .last_event_sequence
                .checked_add(&Amount::from(delta))
                .map_err(|_| invalid())?;
            session.views.clear();
            session.views_revision = final_rev;
            session.last_activity_at = Instant::now();

            let response = ApiResponse::Success {
                data: PlayerCommandAck {
                    request_id: final_request_id,
                    actor_seat_id: seat_id,
                    basis: final_basis,
                },
            };
            let _ = final_original;
            let snapshot = if wants_view {
                session
                    .get_or_build_view(&self.programs, seat_id)
                    .ok()
                    .cloned()
                    .and_then(|cached| {
                        let binding = session.checkpoint.binding(seat_id).ok()?;
                        let restored =
                            crate::native_game::input_codec::RestoredNativeView::from_cached(
                                session.checkpoint.state(),
                                binding,
                                cached.reference.clone(),
                                cached,
                            )
                            .ok()?;
                        let mut snap = restored.snapshot().clone();
                        self.attach_movements_for_scope(
                            restored.scope(),
                            &mut snap,
                            NativeDisclosure::LiveParticipant,
                            None,
                            true,
                            crate::player_wire::PlayerMovementContinuityMode::SnapshotReset,
                        );
                        Some(Box::new(snap))
                    })
            } else {
                None
            };

            if is_terminal {
                flush_reason = Some(FlushReason::Terminal);
            } else if low_entropy {
                session.pending_entropy_refill = Some((seat_id, owner.clone()));
                flush_reason = Some(FlushReason::EntropyLow {
                    viewer: seat_id,
                    owner: owner.clone(),
                });
            }
            if flush_reason.is_some() {
                let pending_count = session.pending.len();
                match self.flush_locked_session(repository, &mut session) {
                    Ok(()) => {
                        session.pending_entropy_refill = None;
                    }
                    Err(FlushError::Transient(err)) => {
                        session.record_flush_failure(pending_count, &err);
                        flush_reason = None;
                        return Err(err);
                    }
                    Err(FlushError::OwnershipLost(err)) => {
                        session.record_flush_failure(pending_count, &err);
                        flush_reason = Some(FlushReason::OwnershipLost);
                        return Err(err);
                    }
                }
            }

            self.notify_game(first.basis.game_id, final_rev);
            Ok(RamCommandOutcome::Handled { response, snapshot })
        })();

        self.finish_post_flush_action(repository, first.basis.game_id, flush_reason);
        outcome
    }

    /// Flush all pending transitions for one game durably to Storage and Postgres.
    /// Safe to call even if the game is not in RAM or already clean.
    /// Never evicts un-flushed ACK'd moves on transient failures.
    pub(crate) fn flush_live_game(
        &self,
        repository: &NativeSourceRepository,
        game_id: Uuid,
    ) -> Result<(), NativeSourceError> {
        let Some(session_arc) = self.get_live_session(game_id) else {
            return Ok(());
        };
        let mut post_flush = None;
        let res = {
            let Ok(mut session) = session_arc.lock() else {
                return Err(invalid());
            };
            let pending_count = session.pending.len();
            match self.flush_locked_session(repository, &mut session) {
                Ok(()) => {
                    if let Some((viewer, owner)) = session.pending_entropy_refill.take() {
                        post_flush = Some(FlushReason::EntropyLow { viewer, owner });
                    } else if session.checkpoint.state().outcome().is_some()
                        && session.pending.is_empty()
                    {
                        post_flush = Some(FlushReason::Terminal);
                    }
                    Ok(())
                }
                Err(FlushError::Transient(err)) => {
                    session.record_flush_failure(pending_count, &err);
                    tracing::warn!(
                        game_id = %game_id,
                        pending_steps = pending_count,
                        failures = session.flush_failures,
                        error = %err,
                        "on-demand RAM live-game flush failed transiently; preserving pending moves"
                    );
                    Err(err)
                }
                Err(FlushError::OwnershipLost(err)) => {
                    session.record_flush_failure(pending_count, &err);
                    tracing::warn!(
                        game_id = %game_id,
                        pending_steps = pending_count,
                        error = %err,
                        "on-demand RAM live-game flush lost host ownership; evicting stale session"
                    );
                    post_flush = Some(FlushReason::OwnershipLost);
                    Err(err)
                }
            }
        };
        self.finish_post_flush_action(repository, game_id, post_flush);
        res
    }

    // Cross-machine commits have no local broadcast. Check resident clean
    // games in bounded batches on the existing flusher, never per SSE client.
    fn reconcile_clean_sessions(
        &self,
        repository: &NativeSourceRepository,
        candidates: &[(Uuid, Arc<Mutex<LiveGameSession>>)],
    ) {
        let clean: Vec<_> = candidates
            .iter()
            .filter_map(|(id, candidate)| {
                let session = candidate.try_lock().ok()?;
                (session.pending.is_empty() && !session.reservation_uncertain).then_some(*id)
            })
            .collect();
        for ids in clean.chunks(512) {
            let Ok(frontiers) = repository.backend.rpc::<BTreeMap<Uuid, String>>(
                "read_native_ram_frontiers",
                &json!({"p_games":ids}),
            ) else {
                continue;
            };
            for (game_id, rev) in frontiers {
                let Ok(observed) = rev.parse::<u64>() else {
                    continue;
                };
                let Ok(mut games) = self.live_games.lock() else {
                    return;
                };
                // The map and per-game state may have changed during the RPC.
                if games.get(&game_id).is_some_and(|arc| {
                    arc.try_lock().is_ok_and(|session| {
                        remote_revision_advanced(
                            session.flushed_revision,
                            observed,
                            session.pending.len(),
                            session.reservation_uncertain,
                        )
                    })
                }) {
                    games.remove(&game_id);
                    self.evict_game_caches(game_id);
                    drop(games);
                    self.notify_game(game_id, observed);
                }
            }
        }
    }

    /// Periodic background sweep: flush dirty sessions that exceeded age/step/idle
    /// thresholds and evict clean sessions idle for >10 minutes.
    /// Never evicts a session with un-flushed ACK'd moves on transient failures.
    pub(crate) fn flush_due_live_games(&self, repository: &NativeSourceRepository) {
        if !self.ram_mode {
            return;
        }
        let candidates: Vec<(Uuid, Arc<Mutex<LiveGameSession>>)> = {
            let Ok(guard) = self.live_games.lock() else {
                return;
            };
            guard
                .iter()
                .map(|(id, arc)| (*id, Arc::clone(arc)))
                .collect()
        };
        self.reconcile_clean_sessions(repository, &candidates);
        let to_evict: Mutex<Vec<Uuid>> = Mutex::new(Vec::new());
        let to_refill: Mutex<Vec<(Uuid, Uuid, NativeHostOwner)>> = Mutex::new(Vec::new());
        // Bound background SQL batch flush concurrency to 2 per VM so checkpoints never
        // starve foreground interactive RPCs on small Postgres tiers.
        let worker_count = candidates.len().clamp(1, 2);
        let chunk_size = candidates.len().div_ceil(worker_count).max(1);
        std::thread::scope(|scope| {
            let evict_ref = &to_evict;
            let refill_ref = &to_refill;
            for chunk in candidates.chunks(chunk_size) {
                scope.spawn(move || {
                    for (game_id, session_arc) in chunk {
                        let Ok(mut session) = session_arc.lock() else {
                            continue;
                        };
                        if session.is_evictable() {
                            if let Ok(mut list) = evict_ref.lock() {
                                list.push(*game_id);
                            }
                            continue;
                        }
                        if !session.needs_background_flush() {
                            continue;
                        }
                        let pending_count = session.pending.len();
                        match self.flush_locked_session(repository, &mut session) {
                            Ok(()) => {
                                if let Some((viewer, owner)) = session.pending_entropy_refill.take()
                                    && let Ok(mut list) = refill_ref.lock()
                                {
                                    list.push((*game_id, viewer, owner));
                                } else if session.checkpoint.state().outcome().is_some()
                                    && session.pending.is_empty()
                                {
                                    self.notify_game(
                                        *game_id,
                                        session.checkpoint.basis().revision.get(),
                                    );
                                    if let Ok(mut list) = evict_ref.lock() {
                                        list.push(*game_id);
                                    }
                                }
                            }
                            Err(FlushError::Transient(err)) => {
                                session.record_flush_failure(pending_count, &err);
                                let reason = session
                                    .last_flush_error_tag
                                    .clone()
                                    .unwrap_or_else(|| err.to_string());
                                tracing::warn!(
                                    game_id = %game_id,
                                    pending_steps = pending_count,
                                    failures = session.flush_failures,
                                    rpc_error = %reason,
                                    error = %err,
                                    "background RAM live-game flush failed transiently; retaining pending moves for retry"
                                );
                            }
                            Err(FlushError::OwnershipLost(err)) => {
                                session.record_flush_failure(pending_count, &err);
                                let reason = session
                                    .last_flush_error_tag
                                    .clone()
                                    .unwrap_or_else(|| err.to_string());
                                tracing::error!(
                                    game_id = %game_id,
                                    pending_steps = pending_count,
                                    rpc_error = %reason,
                                    error = %err,
                                    "background RAM live-game flush lost host ownership; evicting stale session"
                                );
                                if let Ok(mut list) = evict_ref.lock() {
                                    list.push(*game_id);
                                }
                            }
                        }
                    }
                });
            }
        });
        let refill_list = to_refill.into_inner().unwrap_or_default();
        for (game_id, viewer, owner) in refill_list {
            self.finish_post_flush_action(
                repository,
                game_id,
                Some(FlushReason::EntropyLow { viewer, owner }),
            );
        }
        let evict_list = to_evict.into_inner().unwrap_or_default();
        if !evict_list.is_empty() {
            if let Ok(mut guard) = self.live_games.lock() {
                for game_id in &evict_list {
                    if guard.get(game_id).is_some_and(|arc| {
                        arc.try_lock().is_ok_and(|session| {
                            !session.reservation_uncertain && session.pending.is_empty()
                        })
                    }) {
                        guard.remove(game_id);
                    }
                }
            }
            for game_id in evict_list {
                self.evict_game_caches(game_id);
            }
        }
    }

    /// Graceful `SIGTERM` drain: flush every dirty RAM live-game session concurrently
    /// with bounded retries before process exit so Fly deploys never lose active match progress.
    pub(crate) fn flush_all_live_games(&self, repository: &NativeSourceRepository) -> usize {
        if !self.ram_mode {
            return 0;
        }
        let mut remaining: Vec<(Uuid, Arc<Mutex<LiveGameSession>>)> = {
            let Ok(guard) = self.live_games.lock() else {
                return 0;
            };
            guard
                .iter()
                .map(|(id, arc)| (*id, Arc::clone(arc)))
                .collect()
        };
        if remaining.is_empty() {
            return 0;
        }
        let flushed = std::sync::atomic::AtomicUsize::new(0);
        for attempt in 1..=RAM_SHUTDOWN_FLUSH_ATTEMPTS {
            let retry_next: Mutex<Vec<(Uuid, Arc<Mutex<LiveGameSession>>)>> =
                Mutex::new(Vec::new());
            // Cap shutdown flush workers at 8 so draining many dirty RAM games does not
            // exhaust PostgREST's connection pool on small Postgres instances.
            let chunk_size = remaining.len().div_ceil(8).max(1);
            std::thread::scope(|scope| {
                for chunk in remaining.chunks(chunk_size) {
                    let flushed_ref = &flushed;
                    let retry_ref = &retry_next;
                    scope.spawn(move || {
                        for (game_id, session_arc) in chunk {
                            let Ok(mut session) = session_arc.lock() else {
                                continue;
                            };
                            if session.pending.is_empty() && !session.reservation_uncertain {
                                continue;
                            }
                            let pending_count = session.pending.len();
                            match self.flush_locked_session(repository, &mut session) {
                                Ok(()) => {
                                    flushed_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                }
                                Err(FlushError::Transient(err)) => {
                                    session.record_flush_failure(pending_count, &err);
                                    tracing::warn!(
                                        game_id = %game_id,
                                        attempt,
                                        pending_steps = pending_count,
                                        error = %err,
                                        "shutdown RAM live-game flush failed transiently"
                                    );
                                    if let Ok(mut list) = retry_ref.lock() {
                                        list.push((*game_id, Arc::clone(session_arc)));
                                    }
                                }
                                Err(FlushError::OwnershipLost(err)) => {
                                    session.record_flush_failure(pending_count, &err);
                                    tracing::warn!(
                                        game_id = %game_id,
                                        attempt,
                                        pending_steps = pending_count,
                                        error = %err,
                                        "shutdown RAM live-game flush lost host ownership"
                                    );
                                }
                            }
                        }
                    });
                }
            });
            remaining = retry_next.into_inner().unwrap_or_default();
            if remaining.is_empty() {
                break;
            }
            if attempt < RAM_SHUTDOWN_FLUSH_ATTEMPTS {
                std::thread::sleep(Duration::from_millis(
                    400 * u64::try_from(attempt).unwrap_or(1),
                ));
            }
        }
        if !remaining.is_empty() {
            for (game_id, session_arc) in &remaining {
                let pending_steps = session_arc
                    .lock()
                    .map(|session| session.pending.len())
                    .unwrap_or(0);
                tracing::error!(
                    game_id = %game_id,
                    pending_steps,
                    "shutdown RAM live-game flush exhausted retries with un-flushed moves"
                );
            }
        }
        if let Ok(mut guard) = self.live_games.lock() {
            guard.retain(|_, arc| {
                !arc.try_lock().is_ok_and(|session| {
                    session.pending.is_empty() && !session.reservation_uncertain
                })
            });
        }
        flushed.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn flush_locked_session(
        &self,
        repository: &NativeSourceRepository,
        session: &mut LiveGameSession,
    ) -> Result<(), FlushError> {
        if session.pending.is_empty() {
            return session
                .cancel_uncertain_reservation(repository)
                .map_err(FlushError::Transient);
        }
        session.last_flush_attempt_at = Some(Instant::now());
        let (op_owner, fence, _, _, _) = session.recovered_base.source().operational_basis();
        let op_owner = op_owner.to_owned();
        let fence = fence.clone();
        let runtime_id = session.recovered_base.opening().runtime_id().to_owned();
        let program_source_id = session
            .recovered_base
            .opening()
            .program_source_id()
            .to_owned();
        let initial_ref = session.checkpoint.initial_reference().as_str().to_owned();

        // Flush in chunks of at most RAM_MAX_BATCH_CHUNK (128) steps per SQL transaction.
        while !session.pending.is_empty() {
            let take = session.pending.len().min(RAM_MAX_BATCH_CHUNK);
            let batch_slice = &session.pending[..take];

            // Prepare all Storage artifacts (Input, State, Event, Results) and upload
            // concurrently with fast 2xx retention (up to 8 parallel upload threads).
            let mut uploads: Vec<(Uuid, Uuid, NativeArtifactRole, Vec<u8>)> =
                Vec::with_capacity(batch_slice.len() * 4);
            let mut step_payloads: Vec<serde_json::Value> = Vec::with_capacity(batch_slice.len());
            let mut prior_paused: Option<BTreeMap<Uuid, bool>> =
                session.last_flushed_paused.clone();

            for step in batch_slice {
                let event_proof =
                    step.next_checkpoint
                        .prepare_activity_event()
                        .map_err(|error| {
                            FlushError::Transient(NativeSourceError(Failure::Checkpoint(error)))
                        })?;
                let results_proof =
                    step.next_checkpoint
                        .prepare_activity_results()
                        .map_err(|error| {
                            FlushError::Transient(NativeSourceError(Failure::Checkpoint(error)))
                        })?;
                uploads.push((
                    step.original.basis.game_id,
                    step.original.basis.context_id,
                    NativeArtifactRole::Input,
                    step.input_bytes.clone(),
                ));
                uploads.push((
                    step.original.basis.game_id,
                    step.original.basis.context_id,
                    NativeArtifactRole::State,
                    step.next_checkpoint.original_bytes().to_vec(),
                ));
                uploads.push((
                    step.original.basis.game_id,
                    step.original.basis.context_id,
                    NativeArtifactRole::Event,
                    event_proof.original_bytes().to_vec(),
                ));
                uploads.push((
                    step.original.basis.game_id,
                    step.original.basis.context_id,
                    NativeArtifactRole::Facts,
                    results_proof.original_bytes().to_vec(),
                ));

                let (candidate, next_paused) = session
                    .recovered_base
                    .prepare_activity_candidate_between(
                        &step.prior_checkpoint,
                        &step.next_checkpoint,
                        prior_paused.as_ref(),
                    )
                    .map_err(FlushError::Transient)?;
                let raw_candidate: &serde_json::value::RawValue =
                    serde_json::from_str(candidate.original_json()).map_err(|error| {
                        FlushError::Transient(NativeSourceError(Failure::Backend(
                            BackendError::caused("candidate", error),
                        )))
                    })?;
                let prepared = json!({
                    "version": "native-player-accept-v1",
                    "basis": step.original.basis,
                    "actorSeatId": step.actor_seat_id,
                    "ramAuthoritative": true,
                    "runtimeId": runtime_id,
                    "programSourceId": program_source_id,
                    "owner": op_owner,
                    "fenceEpoch": fence,
                    "inputRef": step.input_ref,
                    "candidate": raw_candidate,
                });
                step_payloads.push(json!({
                    "actorSeatId": step.actor_seat_id,
                    "accountId": step.account_id,
                    "original": step.original,
                    "prepared": prepared,
                }));
                prior_paused = Some(next_paused);
            }

            // Concurrent bounded Storage uploads (max 8 threads per flush).
            let worker_count = uploads.len().clamp(1, 8);
            let chunk_len = uploads.len().div_ceil(worker_count);
            let upload_error: Mutex<Option<NativeSourceError>> = Mutex::new(None);
            std::thread::scope(|scope| {
                let store = &self.store;
                let err_slot = &upload_error;
                for slice in uploads.chunks(chunk_len) {
                    scope.spawn(move || {
                        for (g, c, role, bytes) in slice {
                            if err_slot.lock().is_ok_and(|g| g.is_some()) {
                                return;
                            }
                            if let Err(error) = store.retain_new_fast(*g, *c, *role, bytes)
                                && let Ok(mut slot) = err_slot.lock()
                                && slot.is_none()
                            {
                                *slot = Some(NativeSourceError(Failure::Artifact(error)));
                            }
                        }
                    });
                }
            });
            if let Ok(mut slot) = upload_error.lock()
                && let Some(err) = slot.take()
            {
                return Err(FlushError::Transient(err));
            }

            step_payloads[0]["writerId"] = json!(session.writer);
            step_payloads[0]["finalChunk"] = json!(take == session.pending.len());
            session.flush_uncertain = true;
            let response: ObjectResponse<RamBatchAck> = match repository.backend.rpc_diagnostic(
                "commit_native_ram_batch",
                &json!({
                    "p_game": session.game_id,
                    "p_owner": op_owner,
                    "p_epoch": fence,
                    "p_steps": step_payloads,
                }),
            ) {
                Ok(resp) => resp,
                Err(diag) => {
                    let safe_tag = diag.safe_tag();
                    tracing::warn!(
                        game_id = %session.game_id,
                        flushed_revision = session.flushed_revision,
                        batch_steps = take,
                        rpc_error = %safe_tag,
                        "commit_native_ram_batch RPC failed"
                    );
                    session.last_flush_error_tag = Some(safe_tag);
                    return Err(FlushError::Transient(NativeSourceError(Failure::Backend(
                        crate::backend::BackendError::Request,
                    ))));
                }
            };

            match response.0 {
                ApiResponse::Success { data } if data.game_id == session.game_id => {
                    let last_step = &session.pending[take - 1];
                    let committed_rev = last_step.next_checkpoint.basis().revision.get();
                    let committed_cp = last_step.next_checkpoint.clone();
                    let next_evidence = match session.recovered_base.history_evidence() {
                        NativeHistoryEvidence::HistoricalUnqualified => {
                            NativeHistoryEvidence::HistoricalUnqualified
                        }
                        _ => NativeHistoryEvidence::ActivityTransitionsV1,
                    };
                    self.checkpoints.record(
                        session.game_id,
                        &initial_ref,
                        self.programs.identity().hex(),
                        committed_cp,
                        Some((next_evidence, session.last_event_sequence.clone())),
                    );
                    session.pending.drain(..take);
                    session.flush_uncertain = false;
                    if session.pending.is_empty() {
                        session.writer = Uuid::new_v4();
                    }
                    session.flushed_revision = committed_rev;
                    session.last_flushed_paused = prior_paused;
                    session.flush_failures = 0;
                    session.last_flush_error_tag = None;
                    session.last_flush_attempt_at = None;
                    session.last_flushed_at = Instant::now();
                    let _ = (data.accepted_revision, data.committed_steps);
                }
                ApiResponse::Fail { data } => {
                    let ownership_lost = is_ownership_lost_fail(&data);
                    let tag = if ownership_lost {
                        "rpc_fail_ownership_lost".to_owned()
                    } else {
                        format!("rpc_fail_{}", data.len())
                    };
                    tracing::warn!(
                        game_id = %session.game_id,
                        flushed_revision = session.flushed_revision,
                        batch_steps = take,
                        ownership_lost,
                        fail_data = ?data,
                        "commit_native_ram_batch rejected batch with Fail response"
                    );
                    session.last_flush_error_tag = Some(tag);
                    return Err(if ownership_lost {
                        FlushError::OwnershipLost(invalid())
                    } else {
                        FlushError::Transient(invalid())
                    });
                }
                ApiResponse::Error { message, code } => {
                    let tag = format!("rpc_err_{code}");
                    tracing::warn!(
                        game_id = %session.game_id,
                        flushed_revision = session.flushed_revision,
                        batch_steps = take,
                        error_code = %code,
                        error_message = %message,
                        "commit_native_ram_batch rejected batch with Error response"
                    );
                    session.last_flush_error_tag = Some(tag);
                    return Err(FlushError::Transient(invalid()));
                }
                ApiResponse::Success { data } => {
                    tracing::warn!(
                        game_id = %session.game_id,
                        returned_game_id = %data.game_id,
                        "commit_native_ram_batch returned mismatched game_id"
                    );
                    session.last_flush_error_tag = Some("rpc_game_id_mismatch".to_owned());
                    return Err(FlushError::Transient(invalid()));
                }
            }
        }
        Ok(())
    }
}

fn remote_revision_advanced(local: u64, observed: u64, pending: usize, uncertain: bool) -> bool {
    observed > local && pending == 0 && !uncertain
}

enum FlushReason {
    Terminal,
    OwnershipLost,
    EntropyLow {
        viewer: Uuid,
        owner: NativeHostOwner,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_wire::{NativeRevision, PlayerBasis};

    #[test]
    fn remote_clock_refresh_invalidates_only_clean_older_follower_sessions() {
        assert!(remote_revision_advanced(4, 5, 0, false));
        assert!(!remote_revision_advanced(5, 5, 0, false));
        assert!(!remote_revision_advanced(6, 5, 0, false));
        assert!(!remote_revision_advanced(4, 5, 1, false));
        assert!(!remote_revision_advanced(4, 5, 0, true));
    }

    #[test]
    fn ram_cursor_progresses_monotonically_and_rejects_regression() {
        let game_id = Uuid::from_u128(0x101);
        let context_id = Uuid::from_u128(0x202);
        let seat_id = Uuid::from_u128(0x303);
        let basis_0 = PlayerBasis {
            game_id,
            context_id,
            epoch: NativeRevision::from(0_u64),
            revision: NativeRevision::from(0_u64),
        };
        let basis_1 = PlayerBasis {
            revision: NativeRevision::from(1_u64),
            ..basis_0.clone()
        };
        let c0 = IssuedNativeCursor::from_ram(basis_0.clone(), seat_id, Amount::from(0));
        let c0_again = IssuedNativeCursor::from_ram(basis_0, seat_id, Amount::from(0));
        let c1 = IssuedNativeCursor::from_ram(basis_1, seat_id, Amount::from(1));

        assert!(c0.cursor().token.as_str().starts_with("n1."));
        assert!(c1.cursor().token.as_str().starts_with("n1."));
        assert_eq!(c0.cursor().token.as_str(), c0_again.cursor().token.as_str());
        assert_ne!(c0.cursor().token.as_str(), c1.cursor().token.as_str());
        assert!(c1.cursor().validate_progress_from(&c0.cursor()).is_ok());
        assert!(c0.cursor().validate_progress_from(&c1.cursor()).is_err());
    }

    #[test]
    fn ownership_lost_classification_is_strictly_scoped() {
        let fence_fail = BTreeMap::from([("fence".to_owned(), "stale or unavailable".to_owned())]);
        let game_gone = BTreeMap::from([("game".to_owned(), "unavailable".to_owned())]);
        let transient_batch = BTreeMap::from([("batch".to_owned(), "rejected".to_owned())]);
        let conflict = BTreeMap::from([("request".to_owned(), "conflict".to_owned())]);

        assert!(is_ownership_lost_fail(&fence_fail));
        assert!(is_ownership_lost_fail(&game_gone));
        assert!(!is_ownership_lost_fail(&transient_batch));
        assert!(!is_ownership_lost_fail(&conflict));
    }

    #[test]
    fn backpressure_and_retry_thresholds_protect_unflushed_batches() {
        const {
            assert!(RAM_BACKPRESSURE_FAILURE_THRESHOLD == 3);
            assert!(RAM_MAX_PENDING_STEPS_BEFORE_BACKPRESSURE == 256);
            assert!(RAM_SHUTDOWN_FLUSH_ATTEMPTS >= 3);
        }
        assert!(RAM_FLUSH_RETRY_BACKOFF < RAM_FLUSH_IDLE);
        assert!(!should_apply_backpressure_for(0, 10));
        assert!(!should_apply_backpressure_for(1, 0));
        assert!(!should_apply_backpressure_for(255, 2));
        assert!(should_apply_backpressure_for(1, 3));
        assert!(should_apply_backpressure_for(256, 0));
    }
}
