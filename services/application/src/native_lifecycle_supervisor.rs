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
    native_game::{
        AdmissionManifest, CommanderRelease, NativeGameRuntime, NativeHostOwner,
        open_commander_game_with_runtime, open_qualified_game_with_runtime,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::watch;
use uuid::Uuid;

const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(1);
const SCHEDULED_EVENT_SWEEP_INTERVAL: Duration = Duration::from_secs(5);
const PAGE_LIMIT: i32 = 32;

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

/// Summary of one synchronous lifecycle reconciliation tick.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NativeLifecycleTickSummary {
    pub countdowns_started: usize,
    pub games_opened: usize,
    pub handoffs_delivered: usize,
    pub scheduled_swept: bool,
}

/// Durable, idempotent background supervisor for validated room countdowns,
/// reserved game openings, match/rank settlement handoffs, and scheduled events.
pub struct NativeLifecycleSupervisor {
    config: NativeLifecycleSupervisorConfig,
}

impl NativeLifecycleSupervisor {
    #[must_use]
    pub fn new(config: NativeLifecycleSupervisorConfig) -> Self {
        Self { config }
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

        summary.countdowns_started = self.sweep_due_countdowns(&backend);
        summary.games_opened = self.sweep_pending_openings(&backend);
        summary.handoffs_delivered = self.sweep_pending_handoffs(&backend);
        if run_scheduled_sweep {
            summary.scheduled_swept = self.sweep_scheduled_events(&backend);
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
        let mut opened = 0usize;
        for item in page.items {
            let result = if item.format_key == "commander" {
                let Some(manifest) = &self.config.commander_admission else {
                    continue;
                };
                open_commander_game_with_runtime(backend.clone(), runtime, manifest, item.game_id)
            } else {
                let (Some(manifest), Some(owner)) =
                    (&self.config.admission, &self.config.host_owner)
                else {
                    continue;
                };
                open_qualified_game_with_runtime(
                    backend.clone(),
                    runtime,
                    manifest,
                    owner,
                    item.game_id,
                )
            };
            match result {
                Ok(crate::native_game::OpenGameOutcome::Opened { context_id }) => {
                    opened += 1;
                    tracing::info!(
                        game_id = %item.game_id,
                        format = %item.format_key,
                        %context_id,
                        "lifecycle supervisor opened reserved game"
                    );
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(
                        game_id = %item.game_id,
                        format = %item.format_key,
                        ?err,
                        "lifecycle supervisor failed to open reserved game"
                    );
                }
            }
        }
        opened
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
            Ok(ApiResponse::Success { .. }) => true,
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

    /// Run the background supervisor loop until `shutdown` signals `true`.
    pub async fn run_supervisor(self: Arc<Self>, mut shutdown: watch::Receiver<bool>) {
        let interval = if self.config.poll_interval.is_zero() {
            DEFAULT_POLL_INTERVAL
        } else {
            self.config.poll_interval
        };
        tracing::info!(
            poll_ms = interval.as_millis() as u64,
            "native lifecycle supervisor started"
        );
        let mut ticker = tokio::time::interval(interval);
        let mut last_scheduled: Option<Instant> = None;
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                _ = ticker.tick() => {
                    let run_scheduled = last_scheduled
                        .is_none_or(|prev| prev.elapsed() >= SCHEDULED_EVENT_SWEEP_INTERVAL);
                    if run_scheduled {
                        last_scheduled = Some(Instant::now());
                    }
                    let svc = Arc::clone(&self);
                    let _ = tokio::task::spawn_blocking(move || svc.tick_once(run_scheduled)).await;
                }
            }
        }
        tracing::info!("native lifecycle supervisor stopped");
    }
}
