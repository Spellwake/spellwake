//! Unified background lifecycle supervisor for native games, ranked matchmaking
//! countdowns, durable match/rank settlement handoffs, and browserless scheduled
//! system event deadlines.
//!
//! Runs co-located with `application_api` and shares its live `NativeGameRuntime`
//! so every opened game warms `CheckpointCache` in-process and every terminal game
//! settles into `app.match_result`, `app.rank`, and competitive rewards within ~1s.
use crate::{
    ApiResponse,
    amount::Amount,
    backend::{BackendClient, BackendConfig},
    decks::PlayMode,
    native_game::{
        AdmissionManifest, CommanderRelease, EventStartError, NativeGameRuntime, NativeHostOwner,
        OpenGameOutcome, open_commander_game_with_runtime, open_qualified_game_with_runtime,
        preparation_source::{NativePreparationRepository, NativeRoomSource},
        sweep_anti_rope_timeouts_with_runtime, sweep_due_response_clocks_with_runtime,
    },
    rooms::configuration::MatchStructure,
    supervisor_lease::SupervisorLease,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;
use uuid::Uuid;

const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(1);
const SCHEDULED_EVENT_SWEEP_INTERVAL: Duration = Duration::from_secs(15);
const IDLE_BACKOFF_TICKS: u32 = 5;
const MAX_IDLE_POLL_INTERVAL: Duration = Duration::from_secs(4);
const PAGE_LIMIT: i32 = 128;

/// Configuration for the co-located native lifecycle supervisor.
pub struct NativeLifecycleSupervisorConfig {
    pub supabase_base: String,
    pub supabase_secret_key: String,
    pub native_views: Option<Arc<NativeGameRuntime>>,
    pub(crate) commander_admission: Option<Arc<CommanderRelease>>,
    pub(crate) admission: Option<Arc<AdmissionManifest>>,
    pub host_owner: Option<NativeHostOwner>,
    pub poll_interval: Duration,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DueCountdownItem {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    room_id: Uuid,
    revision: Amount,
    #[serde(default)]
    receipt_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DueCountdownPage {
    items: Vec<DueCountdownItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PendingOpeningItem {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    game_id: Uuid,
    format_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingOpeningPage {
    items: Vec<PendingOpeningItem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingHandoffPage {
    items: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandoffDelivery {
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PendingEventPairingItem {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    event_id: Uuid,
    #[serde(default)]
    pairing_id: Option<Uuid>,
    #[serde(default)]
    pod_number: Option<i16>,
    round_number: i16,
    format_key: String,
    play_mode: String,
    origin: String,
    is_ranked: bool,
    #[serde(default)]
    has_ai: bool,
    #[serde(default)]
    profile_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingEventPairingPage {
    items: Vec<PendingEventPairingItem>,
}

// Pod numbers are reused each round. A failure must never delay another table.
type PairingKey = (Uuid, i16, Option<Uuid>, Option<i16>);

impl PendingEventPairingItem {
    fn key(&self) -> PairingKey {
        (
            self.event_id,
            self.round_number,
            self.pairing_id,
            self.pod_number,
        )
    }
}

#[derive(Default)]
struct Retries<K>(HashMap<K, (Instant, Duration)>);

impl<K: Eq + std::hash::Hash> Retries<K> {
    // A limited page can temporarily omit a pending item. Never lose a live
    // deadline on page churn, but expire abandoned entries after a retry window.
    fn prune(&mut self, now: Instant) {
        self.0
            .retain(|_, (next, _)| now.saturating_duration_since(*next) < MAX_RETRY);
    }

    fn due(&self, key: K, now: Instant) -> bool {
        self.0.get(&key).is_none_or(|(next, _)| now >= *next)
    }

    fn defer(&mut self, key: K, now: Instant, transient: bool) -> Duration {
        let initial = Duration::from_secs(if transient { 5 } else { 120 });
        let delay = self
            .0
            .get(&key)
            .map_or(initial, |(_, last)| (*last * 2).clamp(initial, MAX_RETRY));
        self.0.insert(key, (now + delay, delay));
        delay
    }
}

const MAX_RETRY: Duration = Duration::from_secs(900);

struct PairingPlan {
    profile: Option<Uuid>,
    legality: Uuid,
    release: Uuid,
    structure: &'static str,
}

#[derive(Debug)]
struct LaunchFailure {
    stage: &'static str,
    reason: String,
    transient: bool,
    room_id: Option<Uuid>,
}

impl LaunchFailure {
    fn rejected(stage: &'static str, reason: &'static str) -> Self {
        Self {
            stage,
            reason: reason.into(),
            transient: false,
            room_id: None,
        }
    }

    fn source(
        stage: &'static str,
        error: crate::native_game::preparation_source::NativePreparationError,
    ) -> Self {
        // NativePreparationError's Debug implementation only exposes redacted categories.
        Self {
            stage,
            reason: format!("{error:?}"),
            transient: true,
            room_id: None,
        }
    }

    fn admission(error: EventStartError) -> Self {
        match error {
            EventStartError::Rejected(reason) => Self::rejected("prepare_event_start", reason),
            EventStartError::Source(error) => Self::source("prepare_event_start", error),
        }
    }
}

fn pairing_rpc<T: serde::de::DeserializeOwned>(
    backend: &BackendClient,
    stage: &'static str,
    payload: Value,
) -> Result<T, LaunchFailure> {
    match backend.rpc_diagnostic::<ApiResponse<T>>(stage, &payload) {
        Ok(ApiResponse::Success { data }) => Ok(data),
        Ok(ApiResponse::Fail { data }) => {
            let reason = if data.contains_key("deck") || data.contains_key("botDeck") {
                "deck_rejected"
            } else {
                "rejected"
            };
            Err(LaunchFailure::rejected(stage, reason))
        }
        Ok(ApiResponse::Error { .. }) => Err(LaunchFailure {
            transient: true,
            ..LaunchFailure::rejected(stage, "rpc_error")
        }),
        Err(error) => Err(LaunchFailure {
            stage,
            reason: error.safe_tag(),
            transient: error.is_retryable(),
            room_id: None,
        }),
    }
}

#[derive(Debug, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "phase"
)]
enum TournamentPairingRoom {
    Preparing,
    AllAi,
    Completed,
    Ready { room_id: Uuid, revision: Amount },
    Reserved { match_id: Uuid, game_id: Uuid },
    Active { match_id: Uuid, game_id: Uuid },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TournamentReservation {
    resource_id: Uuid,
    game_id: Uuid,
}

/// Summary of one synchronous lifecycle reconciliation tick.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NativeLifecycleTickSummary {
    pub countdowns_started: usize,
    pub games_opened: usize,
    pub response_clocks_expired: usize,
    pub anti_rope_timeouts_applied: usize,
    pub between_game_deadlines_swept: usize,
    pub stale_matches_retired: usize,
    pub handoffs_delivered: usize,
    pub tournament_matches_launched: usize,
    pub scheduled_swept: bool,
}

impl NativeLifecycleTickSummary {
    fn has_activity(&self) -> bool {
        self.countdowns_started > 0
            || self.games_opened > 0
            || self.response_clocks_expired > 0
            || self.anti_rope_timeouts_applied > 0
            || self.between_game_deadlines_swept > 0
            || self.stale_matches_retired > 0
            || self.handoffs_delivered > 0
            || self.tournament_matches_launched > 0
    }
}

/// Durable, idempotent background supervisor for validated room countdowns,
/// reserved game openings, match/rank settlement handoffs, and scheduled events.
pub struct NativeLifecycleSupervisor {
    lifecycle: SupervisorLease,
    scheduled: SupervisorLease,
    clocks: Option<SupervisorLease>,
    config: NativeLifecycleSupervisorConfig,
    pairing_retries: Mutex<Retries<PairingKey>>,
    opening_retries: Mutex<Retries<Uuid>>,
}

impl NativeLifecycleSupervisor {
    #[must_use]
    pub fn new(config: NativeLifecycleSupervisorConfig) -> Self {
        Self {
            lifecycle: SupervisorLease::new("lifecycle"),
            scheduled: SupervisorLease::new("scheduled"),
            clocks: config
                .host_owner
                .as_ref()
                .map(|owner| SupervisorLease::new(format!("clocks:{}", owner.as_str()))),
            config,
            pairing_retries: Mutex::default(),
            opening_retries: Mutex::default(),
        }
    }

    /// Run one synchronous sweep of due countdowns, openings, handoffs, and
    /// optionally scheduled event deadlines.
    pub fn tick_once(&self, run_scheduled_sweep: bool) -> NativeLifecycleTickSummary {
        let mut summary = NativeLifecycleTickSummary::default();
        let Ok(backend_cfg) =
            BackendConfig::new(&self.config.supabase_base, &self.config.supabase_secret_key)
        else {
            return summary;
        };
        let Ok(backend) = BackendClient::new(
            backend_cfg,
            "spellwake-native-lifecycle",
            Duration::from_secs(30),
        ) else {
            return summary;
        };

        // Clock queries filter by native owner. Distinct owners must each run,
        // but replicas configured with the same owner share one poller.
        if let (Some(runtime), Some(clocks)) = (&self.config.native_views, &self.clocks) {
            runtime.flush_before_idle_sweep(backend.clone());
            if clocks.allows(&backend) && crate::supervisor_lease::ram_handoff_ready(&backend) {
                summary.response_clocks_expired = self.sweep_due_response_clocks(&backend);
                summary.anti_rope_timeouts_applied = self.sweep_anti_rope_timeouts(&backend);
            }
        }
        if run_scheduled_sweep && self.scheduled.allows(&backend) {
            summary.scheduled_swept = self.sweep_scheduled_events(&backend);
            summary.stale_matches_retired = self.sweep_stale_active_matches(&backend);
        }
        if !self.lifecycle.allows(&backend) {
            return summary;
        }
        summary.countdowns_started = self.sweep_due_countdowns(&backend);
        summary.games_opened = self.sweep_pending_openings(&backend);
        summary.between_game_deadlines_swept = self.sweep_between_game_deadlines(&backend);
        summary.handoffs_delivered = self.sweep_pending_handoffs(&backend);
        // Match lifecycle RPCs report counts, not event IDs. These transitions
        // can change active_match_id or the pairing's current/reserved game.
        if summary.games_opened > 0
            || summary.between_game_deadlines_swept > 0
            || summary.handoffs_delivered > 0
        {
            crate::api::EventChange::Running.publish();
        }
        if !run_scheduled_sweep && summary.handoffs_delivered > 0 {
            let _ = backend.rpc::<Value>("sweep_tournament_lifecycle", &json!({}));
            crate::api::EventChange::Running.publish();
        }
        if self.lifecycle.allows(&backend) {
            summary.tournament_matches_launched = self.sweep_tournament_matches(&backend);
        }
        summary
    }

    fn sweep_due_countdowns(&self, backend: &BackendClient) -> usize {
        let page: DueCountdownPage = match backend.rpc(
            "read_due_validated_countdowns",
            &json!({ "p_limit": PAGE_LIMIT }),
        ) {
            Ok(page) => page,
            Err(err) => {
                tracing::warn!(?err, "read_due_validated_countdowns unavailable");
                return 0;
            }
        };
        let mut started = 0usize;
        for item in page.items {
            match backend.rpc::<ApiResponse<Value>>(
                "start_validated_countdown",
                &json!({
                    "p_room": item.room_id,
                    "p_expected": item.revision.to_string(),
                    "p_request": item.receipt_id.unwrap_or_else(Uuid::new_v4),
                }),
            ) {
                Ok(ApiResponse::Success { .. }) => {
                    started += 1;
                    tracing::info!(
                        room_id = %item.room_id,
                        revision = %item.revision,
                        "validated room countdown started match"
                    );
                }
                Ok(ApiResponse::Fail { data }) => {
                    tracing::debug!(
                        room_id = %item.room_id,
                        ?data,
                        "validated countdown skipped or superseded"
                    );
                }
                Ok(ApiResponse::Error { message, .. }) => {
                    tracing::warn!(
                        room_id = %item.room_id,
                        message = %message,
                        "start_validated_countdown returned error"
                    );
                }
                Err(err) => {
                    tracing::warn!(
                        room_id = %item.room_id,
                        ?err,
                        "start_validated_countdown RPC failed"
                    );
                }
            }
        }
        started
    }

    fn active_release_ids(&self) -> Vec<Uuid> {
        let mut releases = Vec::with_capacity(2);
        if let Some(commander) = &self.config.commander_admission {
            releases.push(commander.release_id);
        }
        if let Some(admission) = &self.config.admission {
            let id = admission.release_id();
            if !releases.contains(&id) {
                releases.push(id);
            }
        }
        releases
    }

    fn sweep_anti_rope_timeouts(&self, backend: &BackendClient) -> usize {
        let (Some(runtime), Some(owner)) = (&self.config.native_views, &self.config.host_owner)
        else {
            return 0;
        };
        let active_releases = self.active_release_ids();
        if active_releases.is_empty() {
            return 0;
        }
        sweep_anti_rope_timeouts_with_runtime(backend.clone(), runtime, &active_releases, owner)
    }

    fn sweep_between_game_deadlines(&self, backend: &BackendClient) -> usize {
        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct BetweenSweepAck {
            scheduled: usize,
            expired: usize,
        }
        match backend.rpc::<ApiResponse<BetweenSweepAck>>(
            "sweep_between_game_deadlines",
            &json!({
                "p_seconds": 180,
                "p_limit": 32,
            }),
        ) {
            Ok(ApiResponse::Success { data }) => {
                if data.scheduled > 0 || data.expired > 0 {
                    tracing::info!(
                        scheduled = data.scheduled,
                        expired = data.expired,
                        "swept BO3 between-game sideboard deadlines"
                    );
                }
                data.scheduled.saturating_add(data.expired)
            }
            Ok(other) => {
                tracing::debug!(?other, "sweep_between_game_deadlines non-success");
                0
            }
            Err(err) => {
                tracing::debug!(?err, "sweep_between_game_deadlines unavailable");
                0
            }
        }
    }

    fn sweep_stale_active_matches(&self, backend: &BackendClient) -> usize {
        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct StaleSweepAck {
            retired: usize,
        }
        let active_releases = self.active_release_ids();
        if active_releases.is_empty() {
            return 0;
        }
        match backend.rpc::<ApiResponse<StaleSweepAck>>(
            "sweep_stale_active_matches",
            &json!({
                "p_active_releases": active_releases,
                "p_superseded_idle_seconds": 900,
                "p_abandoned_idle_seconds": 1800,
                "p_limit": 16,
            }),
        ) {
            Ok(ApiResponse::Success { data }) => {
                if data.retired > 0 {
                    crate::api::EventChange::Running.publish();
                    tracing::info!(
                        retired = data.retired,
                        "retired stale or superseded active matches"
                    );
                }
                data.retired
            }
            Ok(other) => {
                tracing::debug!(?other, "sweep_stale_active_matches non-success");
                0
            }
            Err(err) => {
                tracing::warn!(?err, "sweep_stale_active_matches unavailable");
                0
            }
        }
    }

    fn sweep_due_response_clocks(&self, backend: &BackendClient) -> usize {
        let (Some(runtime), Some(owner)) = (&self.config.native_views, &self.config.host_owner)
        else {
            return 0;
        };
        let mut expired = 0usize;
        if let Some(commander) = &self.config.commander_admission {
            expired += sweep_due_response_clocks_with_runtime(
                backend.clone(),
                runtime,
                commander.release_id,
                "read_commander_clock_page",
                owner,
            );
        }
        if let Some(admission) = &self.config.admission {
            expired += sweep_due_response_clocks_with_runtime(
                backend.clone(),
                runtime,
                admission.release_id(),
                "read_private_pilot_clock_page",
                owner,
            );
        }
        expired
    }

    fn sweep_pending_openings(&self, backend: &BackendClient) -> usize {
        let Some(runtime) = &self.config.native_views else {
            return 0;
        };
        let page: PendingOpeningPage = match backend.rpc(
            "read_pending_native_openings",
            &json!({ "p_limit": PAGE_LIMIT }),
        ) {
            Ok(page) => page,
            Err(err) => {
                tracing::warn!(?err, "read_pending_native_openings unavailable");
                return 0;
            }
        };
        self.opening_retries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .prune(Instant::now());
        let mut opened = 0usize;
        for item in page.items {
            match self.open_game(backend, runtime, item.game_id, &item.format_key, true) {
                Ok(Some(OpenGameOutcome::Opened { context_id })) => {
                    opened += 1;
                    tracing::info!(game_id = %item.game_id, %context_id, "lifecycle supervisor opened reserved game");
                }
                Err(error) => {
                    tracing::warn!(game_id = %item.game_id, reason = %error.reason, "lifecycle supervisor failed to open reserved game");
                }
                _ => {}
            }
        }
        opened
    }

    fn open_game(
        &self,
        backend: &BackendClient,
        runtime: &NativeGameRuntime,
        game_id: Uuid,
        format: &str,
        starter_selected: bool,
    ) -> Result<Option<OpenGameOutcome>, LaunchFailure> {
        self.try_open(game_id, starter_selected, || {
            if format == "commander" {
                let manifest = self
                    .config
                    .commander_admission
                    .as_deref()
                    .ok_or("missing_commander_release")?;
                open_commander_game_with_runtime(backend.clone(), runtime, manifest, game_id)
            } else {
                let manifest = self.config.admission.as_deref().ok_or("missing_manifest")?;
                let owner = self.config.host_owner.as_ref().ok_or("missing_owner")?;
                open_qualified_game_with_runtime(backend.clone(), runtime, manifest, owner, game_id)
            }
        })
    }

    // Finalization removes the pairing from the launch page. Carry failed
    // hydration forward by game ID into the independent opening sweep.
    fn try_open(
        &self,
        game_id: Uuid,
        starter_selected: bool,
        open: impl FnOnce() -> Result<OpenGameOutcome, Box<dyn std::error::Error>>,
    ) -> Result<Option<OpenGameOutcome>, LaunchFailure> {
        let retries = || {
            self.opening_retries
                .lock()
                .unwrap_or_else(|e| e.into_inner())
        };
        if !retries().due(game_id, Instant::now()) {
            return Ok(None);
        }
        let reason = match open() {
            // Only the pending-openings RPC guarantees a chosen starter.
            Ok(OpenGameOutcome::PendingStarter) if starter_selected => "opening_unavailable",
            Ok(outcome) => {
                retries().0.remove(&game_id);
                return Ok(Some(outcome));
            }
            Err(_) => "hydration_failed",
        };
        retries().defer(game_id, Instant::now(), true);
        Err(LaunchFailure {
            transient: true,
            ..LaunchFailure::rejected("open_game", reason)
        })
    }

    fn sweep_pending_handoffs(&self, backend: &BackendClient) -> usize {
        let mut delivered = 0usize;
        // Run up to two passes so a terminal `game_outcome` that enqueues a
        // `match_outcome` rank-settlement handoff finishes in the same tick.
        for _pass in 0..2 {
            let page: PendingHandoffPage = match backend.rpc(
                "read_pending_native_handoffs",
                &json!({ "p_limit": PAGE_LIMIT }),
            ) {
                Ok(page) => page,
                Err(err) => {
                    tracing::warn!(?err, "read_pending_native_handoffs unavailable");
                    return delivered;
                }
            };
            if page.items.is_empty() {
                break;
            }
            let mut pass_delivered = 0usize;
            for handoff_id in page.items {
                match backend.rpc::<HandoffDelivery>(
                    "deliver_native_match_handoff",
                    &json!({ "p_handoff": handoff_id }),
                ) {
                    Ok(delivery) if delivery.status == "accepted" => {
                        // The settlement acknowledgment has no account IDs.
                        crate::api::EventChange::Ranks.publish();
                        pass_delivered += 1;
                        delivered += 1;
                    }
                    Ok(delivery) => {
                        tracing::debug!(
                            %handoff_id,
                            status = %delivery.status,
                            "deliver_native_match_handoff waiting"
                        );
                    }
                    Err(err) => {
                        tracing::warn!(
                            %handoff_id,
                            ?err,
                            "deliver_native_match_handoff RPC failed"
                        );
                    }
                }
            }
            if pass_delivered == 0 {
                break;
            }
        }
        delivered
    }

    fn sweep_scheduled_events(&self, backend: &BackendClient) -> bool {
        let (release_id, legality_id) = match &self.config.commander_admission {
            Some(manifest) => (
                Some(manifest.release_id),
                Some(manifest.legality_revision_id),
            ),
            None => (None, None),
        };
        match backend.rpc::<ApiResponse<Value>>(
            "sweep_scheduled_events_service",
            &json!({
                "p_commander_release": release_id,
                "p_commander_legality": legality_id,
            }),
        ) {
            Ok(ApiResponse::Success { data }) => {
                crate::api::EventChange::Sweep {
                    scheduled: data["collection"].as_object().is_none_or(|counts| {
                        counts.values().any(|count| count.as_u64() != Some(0))
                    }),
                    expired: data["unified"].as_u64() != Some(0),
                }
                .publish();
                true
            }
            Ok(other) => {
                tracing::debug!(?other, "sweep_scheduled_events_service non-success");
                false
            }
            Err(err) => {
                tracing::warn!(?err, "sweep_scheduled_events_service unavailable");
                false
            }
        }
    }

    fn sweep_tournament_matches(&self, backend: &BackendClient) -> usize {
        let Some(runtime) = &self.config.native_views else {
            return 0;
        };
        let page: PendingEventPairingPage = match backend.rpc(
            "read_pending_event_pairings_to_launch",
            &json!({ "p_limit": PAGE_LIMIT }),
        ) {
            Ok(page) => page,
            Err(err) => {
                tracing::warn!(?err, "read_pending_event_pairings_to_launch unavailable");
                return 0;
            }
        };
        self.pairing_retries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .prune(Instant::now());
        page.items
            .iter()
            .filter(|item| {
                self.reconcile_pairing(item, || {
                    self.launch_tournament_pairing(backend, runtime, item)
                })
            })
            .count()
    }

    fn reconcile_pairing(
        &self,
        item: &PendingEventPairingItem,
        launch: impl FnOnce() -> Result<bool, LaunchFailure>,
    ) -> bool {
        let key = item.key();
        let retries = || {
            self.pairing_retries
                .lock()
                .unwrap_or_else(|e| e.into_inner())
        };
        if !retries().due(key, Instant::now()) {
            return false;
        }
        let result = launch();
        // Provisioning may commit before a subsequent launch step fails.
        crate::api::EventChange::event(item.event_id).publish();
        match result {
            Ok(true) => {
                retries().0.remove(&key);
                true
            }
            Ok(false) => {
                // An AI seat or a locked event may still be preparing. Avoid
                // polling indefinitely or clearing a previous failure on this step.
                retries().defer(key, Instant::now(), true);
                false
            }
            Err(error) => {
                let delay = retries().defer(key, Instant::now(), error.transient);
                tracing::warn!(
                    event_id = %item.event_id, round = item.round_number,
                    pairing_id = ?item.pairing_id, pod = item.pod_number,
                    room_id = ?error.room_id, stage = error.stage, reason = %error.reason,
                    retry_after_secs = delay.as_secs(), "tournament pairing launch deferred"
                );
                false
            }
        }
    }

    fn launch_tournament_pairing(
        &self,
        backend: &BackendClient,
        runtime: &NativeGameRuntime,
        item: &PendingEventPairingItem,
    ) -> Result<bool, LaunchFailure> {
        let competitive = item.origin == "system_scheduled"
            && item.play_mode == "collection"
            && item.is_ranked
            && !item.has_ai;
        let reservation = if item.format_key == "commander" {
            let manifest =
                self.config.commander_admission.as_deref().ok_or_else(|| {
                    LaunchFailure::rejected("profile", "missing_commander_release")
                })?;
            let plan = PairingPlan {
                profile: if competitive {
                    None
                } else {
                    manifest.event_profile(item.profile_key.as_deref(), None)
                },
                legality: manifest.legality_revision_id,
                release: manifest.release_id,
                structure: "bo1",
            };
            Self::reserve_pairing(backend, item, plan, |_, observation| {
                runtime
                    .prepare_commander_event_start(manifest, observation)
                    .ok_or_else(|| {
                        LaunchFailure::rejected("prepare_commander_event_start", "rejected")
                    })
            })?
        } else {
            let (Some(manifest), Some(_)) = (&self.config.admission, &self.config.host_owner)
            else {
                return Err(LaunchFailure::rejected(
                    "profile",
                    "missing_manifest_or_owner",
                ));
            };
            let play_mode = PlayMode::try_from(item.play_mode.clone())
                .map_err(|_| LaunchFailure::rejected("profile", "unknown_play_mode"))?;
            let (profile, structure) = manifest
                .select_profile_for_event_with_variant(
                    &item.format_key,
                    play_mode,
                    competitive,
                    item.has_ai,
                    item.profile_key.as_deref(),
                )
                .ok_or_else(|| LaunchFailure::rejected("profile", "no_matching_profile"))?;
            let plan = PairingPlan {
                profile: Some(profile),
                legality: manifest.legality_revision_id(),
                release: manifest.release_id(),
                structure: match structure {
                    MatchStructure::Bo1 => "bo1",
                    MatchStructure::Bo3 => "bo3",
                },
            };
            Self::reserve_pairing(backend, item, plan, |repo, observation| {
                manifest
                    .prepare_event_start_diagnostic(
                        repo,
                        runtime.admission_programs(),
                        observation,
                        None,
                    )
                    .map_err(LaunchFailure::admission)
            })?
        };
        let Some(TournamentReservation {
            resource_id: match_id,
            game_id,
        }) = reservation
        else {
            return Ok(false);
        };
        pairing_rpc::<Value>(
            backend,
            "finalize_event_pairing_match",
            json!({
                "p_event_id": item.event_id,
                "p_match_id": match_id,
                "p_game_id": game_id,
                "p_pairing_id": item.pairing_id,
                "p_pod_number": item.pod_number,
            }),
        )?;
        if self
            .open_game(backend, runtime, game_id, &item.format_key, false)?
            .is_none()
        {
            return Ok(false);
        }
        tracing::info!(event_id = %item.event_id, round = item.round_number, %match_id, %game_id,
            "launched tournament match");
        Ok(true)
    }

    fn reserve_pairing(
        backend: &BackendClient,
        item: &PendingEventPairingItem,
        plan: PairingPlan,
        prepare: impl FnOnce(
            &NativePreparationRepository,
            &NativeRoomSource,
        ) -> Result<(String, Value), LaunchFailure>,
    ) -> Result<Option<TournamentReservation>, LaunchFailure> {
        let room = pairing_rpc(
            backend,
            "provision_event_pairing_room",
            json!({
                "p_event_id": item.event_id,
                "p_pairing_id": item.pairing_id,
                "p_pod_number": item.pod_number,
                "p_profile_id": plan.profile,
                "p_legality": plan.legality,
                "p_release": plan.release,
                "p_structure": plan.structure,
            }),
        )?;
        let (room_id, revision) = match room {
            TournamentPairingRoom::Preparing
            | TournamentPairingRoom::AllAi
            | TournamentPairingRoom::Completed => return Ok(None),
            TournamentPairingRoom::Active { match_id, game_id }
            | TournamentPairingRoom::Reserved { match_id, game_id } => {
                return Ok(Some(TournamentReservation {
                    resource_id: match_id,
                    game_id,
                }));
            }
            TournamentPairingRoom::Ready { room_id, revision } => (room_id, revision),
        };
        let repo = NativePreparationRepository::new(backend.clone());
        let with_room = |error| LaunchFailure {
            room_id: Some(room_id),
            ..error
        };
        let observation = repo
            .room(room_id, &revision, plan.release, plan.legality)
            .map_err(|error| with_room(LaunchFailure::source("read_native_room_source", error)))?
            .ok_or_else(|| {
                with_room(LaunchFailure::rejected(
                    "read_native_room_source",
                    "source_unavailable",
                ))
            })?;
        let (qualification, inputs) = prepare(&repo, &observation).map_err(with_room)?;
        pairing_rpc(
            backend,
            "start_room_match",
            json!({
                "p_room": room_id,
                "p_expected": revision.to_string(),
                "p_release": plan.release,
                "p_legality": plan.legality,
                "p_qualification": qualification,
                "p_inputs": inputs,
                "p_request": Uuid::new_v4(),
            }),
        )
        .map(Some)
        .map_err(with_room)
    }

    /// Run the background supervisor loop until `shutdown` signals `true`.
    pub async fn run_supervisor(self: Arc<Self>, mut shutdown: watch::Receiver<bool>) {
        let interval = if self.config.poll_interval.is_zero() {
            DEFAULT_POLL_INTERVAL
        } else {
            self.config.poll_interval
        };
        let idle_interval = interval
            .saturating_mul(4)
            .min(MAX_IDLE_POLL_INTERVAL)
            .max(interval);
        tracing::info!(
            poll_ms = interval.as_millis() as u64,
            idle_poll_ms = idle_interval.as_millis() as u64,
            "native lifecycle supervisor started"
        );
        // Run scheduled event sweeps on an independent background task so a slow
        // scheduled draft/tournament sweep can never freeze live match countdowns,
        // reserved game openings, or match-result handoffs.
        let scheduled_svc = Arc::clone(&self);
        let mut scheduled_shutdown = shutdown.clone();
        let scheduled_handle = tokio::spawn(async move {
            loop {
                let svc = Arc::clone(&scheduled_svc);
                let _ = tokio::task::spawn_blocking(move || {
                    let Ok(backend_cfg) = BackendConfig::new(
                        &svc.config.supabase_base,
                        &svc.config.supabase_secret_key,
                    ) else {
                        return;
                    };
                    let Ok(backend) = BackendClient::new(
                        backend_cfg,
                        "spellwake-scheduled-sweep",
                        Duration::from_secs(30),
                    ) else {
                        return;
                    };
                    if svc.scheduled.allows(&backend) {
                        let _ = svc.sweep_scheduled_events(&backend);
                        let _ = svc.sweep_stale_active_matches(&backend);
                    }
                })
                .await;
                tokio::select! {
                    _ = scheduled_shutdown.changed() => {
                        if *scheduled_shutdown.borrow() {
                            break;
                        }
                    }
                    () = tokio::time::sleep(SCHEDULED_EVENT_SWEEP_INTERVAL) => {}
                }
            }
        });

        let mut idle_streak: u32 = 0;
        loop {
            let delay = if idle_streak >= IDLE_BACKOFF_TICKS {
                idle_interval
            } else {
                interval
            };
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                () = tokio::time::sleep(delay) => {
                    let svc = Arc::clone(&self);
                    let had_activity = tokio::task::spawn_blocking(move || svc.tick_once(false))
                        .await
                        .is_ok_and(|summary| summary.has_activity());
                    if had_activity {
                        idle_streak = 0;
                    } else {
                        idle_streak = idle_streak.saturating_add(1);
                    }
                }
            }
        }
        let _ = scheduled_handle.await;
        tracing::info!("native lifecycle supervisor stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_http::{Mock, Step};

    #[test]
    fn follower_skips_live_and_scheduled_sweeps_across_ticks() {
        let mock = Mock::new(vec![
            Step::json("/rest/v1/rpc/claim_supervisor_lease", json!(false)),
            Step::json("/rest/v1/rpc/claim_supervisor_lease", json!(false)),
        ]);
        let (supervisor, _) = setup(&mock);
        assert!(!supervisor.tick_once(true).has_activity());
        assert!(!supervisor.tick_once(false).has_activity());
        let requests = mock.finish();
        let claim: Value = serde_json::from_slice(&requests[0].2).unwrap();
        assert_eq!(claim["p_domain"], "scheduled");
        let claim: Value = serde_json::from_slice(&requests[1].2).unwrap();
        assert_eq!(claim["p_domain"], "lifecycle");
    }

    #[test]
    fn retries_are_bounded_and_isolated_by_pairing_pod_and_round() {
        let mut retries = Retries::<PairingKey>::default();
        let now = Instant::now();
        let event = Uuid::new_v4();
        let pod = (event, 1, None, Some(1));
        assert_eq!(retries.defer(pod, now, true), Duration::from_secs(5));
        assert!(!retries.due(pod, now + Duration::from_secs(4)));
        assert!(retries.due(pod, now + Duration::from_secs(5)));
        assert!(retries.due((event, 2, None, Some(1)), now));
        assert!(retries.due((event, 1, None, Some(2)), now));
        assert!(retries.due((event, 1, Some(Uuid::new_v4()), None), now));
        for _ in 0..20 {
            retries.defer(pod, now, true);
        }
        assert_eq!(retries.defer(pod, now, true), Duration::from_secs(900));
    }

    fn setup(mock: &Mock) -> (NativeLifecycleSupervisor, BackendClient) {
        let backend = BackendClient::new(
            BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
            "pairing-test",
            Duration::from_secs(2),
        )
        .unwrap();
        let supervisor = NativeLifecycleSupervisor::new(NativeLifecycleSupervisorConfig {
            supabase_base: mock.base.clone(),
            supabase_secret_key: "sb_secret_test_only".into(),
            native_views: None,
            commander_admission: None,
            admission: None,
            host_owner: None,
            poll_interval: DEFAULT_POLL_INTERVAL,
        });
        (supervisor, backend)
    }

    fn pairing(event: Uuid) -> PendingEventPairingItem {
        PendingEventPairingItem {
            event_id: event,
            pairing_id: Some(Uuid::new_v4()),
            pod_number: None,
            round_number: 1,
            format_key: "pauper".into(),
            play_mode: "collection".into(),
            origin: "system_scheduled".into(),
            is_ranked: true,
            has_ai: true,
            profile_key: None,
        }
    }

    fn plan() -> PairingPlan {
        PairingPlan {
            profile: Some(Uuid::from_u128(4)),
            release: Uuid::from_u128(6),
            legality: Uuid::from_u128(7),
            structure: "bo1",
        }
    }

    #[test]
    fn provisioning_defers_timeouts_and_deck_rejections_and_resets_after_recovery() {
        let path = "/rest/v1/rpc/provision_event_pairing_room";
        let mut timeout = Step::json(path, json!({"code":"57014","message":"private detail"}));
        timeout.status = 500;
        let mock = Mock::new(vec![
            timeout,
            Step::json(path, json!({"status":"fail","data":{"deck":"unavailable"}})),
            Step::json(
                path,
                json!({"status":"success","data":{"phase":"preparing"}}),
            ),
            Step::json(
                path,
                json!({"status":"success","data":{
                    "phase":"reserved","matchId":Uuid::new_v4(),"gameId":Uuid::new_v4()
                }}),
            ),
        ]);
        let (supervisor, backend) = setup(&mock);
        let event = Uuid::new_v4();
        let first = pairing(event);
        let second = pairing(event);
        let provision = |item| {
            supervisor.reconcile_pairing(item, || {
                NativeLifecycleSupervisor::reserve_pairing(
                    &backend,
                    item,
                    plan(),
                    |_, _| unreachable!(),
                )
                .map(|r| r.is_some())
            })
        };
        assert!(!provision(&first));
        assert!(!provision(&first));
        assert!(!provision(&second));
        {
            let mut retries = supervisor.pairing_retries.lock().unwrap();
            assert_eq!(retries.0[&first.key()].1, Duration::from_secs(5));
            assert!(!retries.due(second.key(), Instant::now() + Duration::from_secs(60)));
            retries.0.get_mut(&first.key()).unwrap().0 = Instant::now();
        }
        assert!(!provision(&first));
        {
            let mut retries = supervisor.pairing_retries.lock().unwrap();
            assert_eq!(retries.0[&first.key()].1, Duration::from_secs(10));
            retries.0.get_mut(&first.key()).unwrap().0 = Instant::now();
        }
        assert!(provision(&first));
        assert!(
            !supervisor
                .pairing_retries
                .lock()
                .unwrap()
                .0
                .contains_key(&first.key())
        );
        let seen = mock.finish();
        assert_eq!(seen.len(), 4);
        let payload: Value = serde_json::from_slice(&seen[1].2).unwrap();
        assert_eq!(payload["p_pairing_id"], json!(second.pairing_id));
        assert_eq!(payload["p_pod_number"], Value::Null);
    }

    #[test]
    fn ready_room_failures_back_off_across_successful_provisioning_and_recover() {
        use crate::native_game::preparation_source::room_fixture;
        let ready = || {
            Step::json(
                "/rest/v1/rpc/provision_event_pairing_room",
                json!({"status":"success","data":{"phase":"ready","roomId":Uuid::from_u128(1),"revision":"0"}}),
            )
        };
        let room = |data| Step::json("/rest/v1/rpc/read_native_room_source", data);
        let start = "/rest/v1/rpc/start_room_match";
        let mock = Mock::new(vec![
            ready(),
            room(json!({"status":"fail","data":{"source":"unavailable"}})),
            ready(),
            room(room_fixture()),
            ready(),
            room(room_fixture()),
            ready(),
            room(room_fixture()),
            Step::json(
                start,
                json!({"status":"fail","data":{"deck":"private detail"}}),
            ),
            ready(),
            room(room_fixture()),
            Step::json(
                start,
                json!({"status":"success","data":{"resourceId":Uuid::new_v4(),"gameId":Uuid::new_v4()}}),
            ),
        ]);
        let (supervisor, backend) = setup(&mock);
        let item = pairing(Uuid::new_v4());
        let tick = |attempt| {
            supervisor.reconcile_pairing(&item, || {
                let result =
                    NativeLifecycleSupervisor::reserve_pairing(&backend, &item, plan(), |_, _| {
                        match attempt {
                            1 => Err(LaunchFailure::admission(EventStartError::Rejected(
                                "ai_deck_unavailable",
                            ))),
                            2 => {
                                let error = NativePreparationRepository::parse_room_source(
                                    json!({"private":"private detail"}),
                                    Uuid::new_v4(),
                                    &Amount::from(0),
                                    Uuid::new_v4(),
                                    Uuid::new_v4(),
                                )
                                .err()
                                .unwrap();
                                Err(LaunchFailure::admission(EventStartError::Source(error)))
                            }
                            3 | 4 => Ok(("qualification".into(), json!([]))),
                            _ => panic!("unexpected admission attempt"),
                        }
                    });
                if let Err(error) = &result {
                    assert_eq!(error.room_id, Some(Uuid::from_u128(1)));
                    assert!(!error.reason.contains("private detail"));
                    assert_eq!(
                        error.stage,
                        [
                            "read_native_room_source",
                            "prepare_event_start",
                            "prepare_event_start",
                            "start_room_match"
                        ][attempt]
                    );
                }
                result.map(|reservation| reservation.is_some())
            })
        };
        for (attempt, seconds) in [120, 240, 480, 900].into_iter().enumerate() {
            assert!(!tick(attempt));
            assert!(!supervisor.reconcile_pairing(&item, || panic!("retry before deadline")));
            let mut retries = supervisor.pairing_retries.lock().unwrap();
            retries.prune(Instant::now() + Duration::from_secs(4));
            assert_eq!(retries.0[&item.key()].1, Duration::from_secs(seconds));
            retries.0.get_mut(&item.key()).unwrap().0 = Instant::now();
        }
        assert!(tick(4));
        assert!(supervisor.pairing_retries.lock().unwrap().0.is_empty());
        assert_eq!(mock.finish().len(), 12);
    }

    #[test]
    fn failed_pairing_hydration_is_deferred_in_the_opening_sweep() {
        let mock = Mock::new(vec![]);
        let (supervisor, _) = setup(&mock);
        let game = Uuid::new_v4();
        let item = pairing(Uuid::new_v4());
        assert!(!supervisor.reconcile_pairing(&item, || {
            supervisor
                .try_open(game, false, || Err("private detail".into()))
                .map(|_| true)
        }));
        assert!(
            supervisor
                .pairing_retries
                .lock()
                .unwrap()
                .0
                .contains_key(&item.key())
        );
        assert!(
            supervisor
                .try_open(game, true, || panic!("early opening"))
                .unwrap()
                .is_none()
        );
        supervisor
            .opening_retries
            .lock()
            .unwrap()
            .0
            .get_mut(&game)
            .unwrap()
            .0 = Instant::now();
        assert!(
            supervisor
                .try_open(game, true, || Ok(OpenGameOutcome::PendingStarter))
                .is_err()
        );
        assert_eq!(
            supervisor.opening_retries.lock().unwrap().0[&game].1,
            Duration::from_secs(10)
        );
        let other = Uuid::new_v4();
        assert!(
            supervisor
                .try_open(other, false, || Ok(OpenGameOutcome::PendingStarter))
                .is_ok()
        );
        assert!(
            !supervisor
                .opening_retries
                .lock()
                .unwrap()
                .0
                .contains_key(&other)
        );
        assert!(mock.finish().is_empty());
    }
}
