//! Event-driven live AI turn driver and background platform supervisor.
//!
//! Co-located with `NativeGameRuntime` and `AiControllerRegistry`, this driver:
//! 1. Provisions pending AI room/match bindings to authenticated `Ready` state.
//! 2. Submits AI opening play/draw choices for reserved games.
//! 3. Subscribes directly to `NativeGameRuntime::subscribe_game(game_id)` so AI
//!    seats wake in <1 ms on human moves, skip delegated priority windows with
//!    zero LLM calls, call Normal/Advanced models via `compact_v1`, and commit
//!    single actions or atomic `cast-batch` sequences back into the shared
//!    `CheckpointCache` (waking human SSE streams immediately).
use super::{
    affordances::{
        PriorityAffordances, auto_tap_plan_with_affordances, diagnose_rejection, mana_color_name,
    },
    chat_guard::{
        ChatGuard, MAX_RAW_CHAT_CHARS, MatchChatInbox, RawTableChatMessage, SanitizedChatEntry,
        layer0_hygiene,
    },
    compact::{
        AiActionPlan, QueuedFollowUp, compact_prompt_with_knowledge_and_chat,
        compact_reply_schema_for_boundary_with_chat, resolve_queued_follow_up,
    },
    knowledge::SeatKnowledgeView,
    langfuse::{AiGenerationRecord, LangfuseConfig, LangfuseLevel, LangfuseRecorder},
    lifecycle::{ActiveAiGameRow, ActiveAiSeatRow, AiControllerRegistry, AiLifecycleClient},
    limited_driver::{decide_draft_pick, decide_limited_deckbuild, decide_sideboarding},
    opening::forced_opening_command,
    provider::{
        AiDecisionProvider, AiModelImage, AiModelRequest, AiProviderError, AiScreenshotMode,
        AiTierCatalog,
    },
    quota::AiTier,
    scheduler::{AiScheduler, ScheduleDecision, StateSummary, WakeCondition},
    screenshot::render_board_screenshot,
    triage::{
        DecisionComplexity, JevTriageGate, TriageDecision, classify_boundary_complexity,
        dynamic_effort_enabled, effort_for_complexity,
    },
};
use crate::{
    ApiResponse,
    backend::{BackendClient, BackendConfig},
    native_game::{
        ControllerStepPreview, NativeControllerViewOutcome, NativeGameRuntime, NativeHostOwner,
        NativeSourceRepository,
    },
    player_wire::{
        DecisionKind, ManaColor, PlayerAction, PlayerChoice, PlayerCommand, PlayerDomain,
        PlayerPhase, PlayerSnapshot, PlayerViewRequest,
    },
    supervisor_lease::SupervisorLease,
};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, watch};
use uuid::Uuid;

const MAX_RETRIES_PER_BOUNDARY: usize = 3;
const MAX_OWN_RECENT: usize = 6;
const UNAVAILABLE_POLL: Duration = Duration::from_secs(15);

#[derive(Debug, Default, PartialEq, Eq)]
enum LimitedPoll {
    #[default]
    Idle,
    Unavailable,
    Progressed,
}

impl LimitedPoll {
    fn next_delay(&self, idle_streak: u32, base: Duration, idle: Duration) -> Duration {
        if *self == Self::Unavailable {
            base.max(UNAVAILABLE_POLL)
        } else if idle_streak >= 5 {
            idle
        } else {
            base.max(Duration::from_secs(1))
        }
    }

    fn decision<T>(
        &mut self,
        result: Result<T, AiProviderError>,
        id: Uuid,
        tier: AiTier,
        operation: &'static str,
    ) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                if *self == Self::Idle {
                    *self = Self::Unavailable;
                }
                // The provider logs once when entering cooldown.
                if !matches!(error, AiProviderError::QuotaCooldown) {
                    tracing::error!(%id, tier = tier.as_str(), operation, %error, "AI decision unavailable; no submission");
                }
                None
            }
        }
    }

    fn submitted(&mut self, response: &serde_json::Value) -> bool {
        if response["status"] != "success" {
            return false;
        }
        *self = Self::Progressed;
        true
    }
}

// A successful claim has at least 20 seconds remaining in Postgres. Count
// conservatively from before the network call, never from response delivery.
const LOCAL_DRIVER_WINDOW: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PollCapacity {
    Both,
    One(AiTier),
    Neither,
}

impl PollCapacity {
    fn of(provider: &dyn AiDecisionProvider) -> Self {
        Self::from_tiers(
            provider.ready_for_tier(AiTier::Normal),
            provider.ready_for_tier(AiTier::Advanced),
        )
    }

    fn from_tiers(normal: bool, advanced: bool) -> Self {
        match (normal, advanced) {
            (true, true) => Self::Both,
            (true, false) => Self::One(AiTier::Normal),
            (false, true) => Self::One(AiTier::Advanced),
            (false, false) => Self::Neither,
        }
    }

    fn supports(self, tier: AiTier) -> bool {
        self == Self::Both || self == Self::One(tier)
    }
}

struct TierLeases {
    normal: SupervisorLease,
    advanced: SupervisorLease,
}

impl TierLeases {
    fn new(normal: &'static str, advanced: &'static str) -> Self {
        Self {
            normal: SupervisorLease::new(normal),
            advanced: SupervisorLease::new(advanced),
        }
    }

    // An unavailable tier must yield immediately, even with a cached grant.
    fn claim(&self, eligible: PollCapacity, backend: &BackendClient) -> PollCapacity {
        PollCapacity::from_tiers(
            eligible.supports(AiTier::Normal) && self.normal.allows(backend),
            eligible.supports(AiTier::Advanced) && self.advanced.allows(backend),
        )
    }
}

struct AiPollLeases {
    discovery: SupervisorLease,
    binding: TierLeases,
    cleanup: TierLeases,
    limited: TierLeases,
}

impl AiPollLeases {
    fn new() -> Self {
        Self {
            discovery: SupervisorLease::new("ai_discovery"),
            binding: TierLeases::new("ai_binding_normal", "ai_binding_advanced"),
            cleanup: TierLeases::new("ai_cleanup_normal", "ai_cleanup_advanced"),
            limited: TierLeases::new("ai_limited_normal", "ai_limited_advanced"),
        }
    }

    fn poll_limited(
        &self,
        provider: &dyn AiDecisionProvider,
        backend: &BackendClient,
        lifecycle: &AiLifecycleClient,
        shutdown: &watch::Receiver<bool>,
    ) -> LimitedPoll {
        let granted = self.limited.claim(PollCapacity::of(provider), backend);
        if granted == PollCapacity::Neither {
            return LimitedPoll::Idle;
        }
        AiRuntimeService::reconcile_limited_and_sideboard(provider, lifecycle, shutdown, granted)
    }
}

// Only the primary does full discovery every tick. Followers periodically
// probe for abandoned games and otherwise request only their local drivers.
fn driver_poll_scope(
    primary: bool,
    next: &Mutex<Option<Instant>>,
    now: Instant,
    owned: impl FnOnce() -> Vec<Uuid>,
) -> Option<Vec<Uuid>> {
    if primary {
        return None;
    }
    if let Ok(mut due) = next.lock()
        && due.is_none_or(|at| now >= at)
    {
        *due = Some(now + Duration::from_secs(10));
        return None;
    }
    Some(owned())
}

struct DriverLease {
    game: ActiveAiGameRow,
    valid_until: Instant,
}

impl DriverLease {
    fn current(&self, context_id: Uuid, now: Instant) -> bool {
        self.valid_until > now && self.game.context_id == Some(context_id)
    }

    // Never revive a driver after a gap. Its pending model request and queued
    // actions belong to the old claim, even if this machine wins again later.
    fn renew(&mut self, game: &ActiveAiGameRow, now: Instant, valid_until: Instant) -> bool {
        if game.game_state != "active"
            || valid_until <= now
            || !game.context_id.is_some_and(|id| self.current(id, now))
        {
            return false;
        }
        self.game = game.clone();
        self.valid_until = valid_until;
        true
    }
}

/// Runtime configuration for the in-process Rust AI platform supervisor.
#[derive(Clone)]
pub struct AiRuntimeConfig {
    pub supabase_base: String,
    pub supabase_secret_key: String,
    pub host_owner: NativeHostOwner,
    pub runner_label: String,
    pub poll_interval: Duration,
}

/// Shared AI runtime service mounted inside `application_api` or `ai_runtime_worker`.
pub struct AiRuntimeService {
    polls: AiPollLeases,
    next_recovery: Mutex<Option<Instant>>,
    config: AiRuntimeConfig,
    runtime: Arc<NativeGameRuntime>,
    registry: Arc<AiControllerRegistry>,
    provider: Arc<dyn AiDecisionProvider>,
    triage_gate: Option<JevTriageGate>,
    chat_guard: Arc<ChatGuard>,
    match_chats: Mutex<HashMap<Uuid, MatchChatInbox>>,
    tier_catalog: AiTierCatalog,
    screenshot_mode: AiScreenshotMode,
    dynamic_effort: bool,
    lifecycle_backend: Option<BackendClient>,
    driver_backend: Option<BackendClient>,
    langfuse_config: Option<LangfuseConfig>,
    langfuse: OnceLock<Option<Arc<LangfuseRecorder>>>,
    worker_id: Uuid,
    active_tasks: Mutex<HashMap<Uuid, Option<DriverLease>>>,
    quarantined_games: Mutex<HashMap<Uuid, std::time::Instant>>,
    wake: Arc<Notify>,
}

impl AiRuntimeService {
    /// Construct a new AI runtime service sharing the host's `NativeGameRuntime`.
    pub fn new(
        config: AiRuntimeConfig,
        runtime: Arc<NativeGameRuntime>,
        registry: Arc<AiControllerRegistry>,
        provider: Arc<dyn AiDecisionProvider>,
    ) -> Self {
        let langfuse_config = LangfuseConfig::from_env(&config.runner_label);
        let triage_gate = JevTriageGate::from_env(Arc::clone(&provider));
        let chat_guard = Arc::new(ChatGuard::from_env(Some(Arc::clone(&provider))));
        let tier_catalog = AiTierCatalog::from_env();
        let screenshot_mode = AiScreenshotMode::from_env();
        let dynamic_effort = dynamic_effort_enabled();
        let backend_cfg =
            BackendConfig::new(&config.supabase_base, &config.supabase_secret_key).ok();
        let lifecycle_backend = backend_cfg.clone().and_then(|cfg| {
            BackendClient::new(cfg, "spellwake-ai-lifecycle", Duration::from_secs(30)).ok()
        });
        let driver_backend = backend_cfg.and_then(|cfg| {
            BackendClient::new(cfg, "spellwake-ai-driver", Duration::from_secs(60)).ok()
        });
        Self {
            polls: AiPollLeases::new(),
            next_recovery: Mutex::default(),
            config,
            runtime,
            registry,
            provider,
            triage_gate,
            chat_guard,
            match_chats: Mutex::new(HashMap::new()),
            tier_catalog,
            screenshot_mode,
            dynamic_effort,
            lifecycle_backend,
            driver_backend,
            langfuse_config,
            langfuse: OnceLock::new(),
            worker_id: Uuid::new_v4(),
            active_tasks: Mutex::new(HashMap::new()),
            quarantined_games: Mutex::new(HashMap::new()),
            wake: Arc::new(Notify::new()),
        }
    }

    /// Screen an incoming human/peer table-chat message through Spellwake's two-stage
    /// `ChatGuard` (Layer 0 hygiene + `jev-1.16.0` classifier + quarantined `gemini-helium`
    /// sanitizer & Layer 2b second-order verifier) and deliver the sanitized entry to the
    /// match's AI inbox.
    pub fn ingest_match_chat(
        &self,
        match_id: Uuid,
        mut msg: RawTableChatMessage,
    ) -> SanitizedChatEntry {
        let sender = msg.sender.clone();
        if msg.recent_sender_history.is_empty()
            && let Ok(map) = self.match_chats.lock()
            && let Some(inbox) = map.get(&match_id)
        {
            msg.recent_sender_history = inbox.sender_history(&sender);
        }
        let normalized_raw = layer0_hygiene(&msg.body, MAX_RAW_CHAT_CHARS).normalized;
        let (verdict, entry) = self.chat_guard.process(&msg);
        tracing::info!(
            match_id = %match_id,
            sender = %sender,
            jev_flagged = verdict.flagged,
            category = verdict.category.as_str(),
            p_flagged = ?verdict.flagged_probability,
            jev_latency_ms = verdict.latency_ms,
            rewritten = entry.was_rewritten,
            second_order_blocked = entry.second_order_blocked,
            "Screened incoming table chat message for AI seats"
        );
        if let Ok(mut map) = self.match_chats.lock() {
            map.entry(match_id).or_default().record_screened(
                &sender,
                normalized_raw,
                entry.clone(),
            );
        }
        entry
    }

    /// Snapshot the current screened `table_chat` entries for `match_id`.
    #[must_use]
    pub fn recent_match_chat(&self, match_id: Uuid) -> Vec<SanitizedChatEntry> {
        self.match_chats
            .lock()
            .ok()
            .and_then(|map| map.get(&match_id).map(MatchChatInbox::recent_entries))
            .unwrap_or_default()
    }

    /// Borrow a cloneable wakeup handle that triggers an immediate reconcile pass.
    #[must_use]
    pub fn wake_handle(&self) -> Arc<Notify> {
        Arc::clone(&self.wake)
    }

    /// Trigger an immediate supervisor reconcile pass for newly provisioned bots.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    fn langfuse(&self) -> Option<&Arc<LangfuseRecorder>> {
        let cfg = self.langfuse_config.as_ref()?;
        if tokio::runtime::Handle::try_current().is_err() {
            return None;
        }
        self.langfuse
            .get_or_init(|| match LangfuseRecorder::spawn(cfg.clone()) {
                Ok(recorder) => {
                    tracing::info!(
                        runner = %self.config.runner_label,
                        "Langfuse AI telemetry enabled"
                    );
                    Some(Arc::new(recorder))
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to start Langfuse AI telemetry");
                    None
                }
            })
            .as_ref()
    }

    /// Construct a standalone `AiRuntimeService` from environment variables.
    /// # Errors
    /// Returns a safe message if required Supabase, native runtime, or AI provider
    /// environment variables are missing or invalid.
    pub fn from_env() -> Result<Arc<Self>, String> {
        let base = std::env::var("SPELLWAKE_SUPABASE_URL")
            .map_err(|_| "SPELLWAKE_SUPABASE_URL is required".to_owned())?;
        let secret = std::env::var("SPELLWAKE_SUPABASE_SECRET_KEY")
            .map_err(|_| "SPELLWAKE_SUPABASE_SECRET_KEY is required".to_owned())?;
        let host_owner_raw = std::env::var("SPELLWAKE_NATIVE_HOST_OWNER")
            .unwrap_or_else(|_| "spellwake-ai-runtime".to_owned());
        let host_owner = NativeHostOwner::new(&host_owner_raw)
            .map_err(|_| "SPELLWAKE_NATIVE_HOST_OWNER is invalid".to_owned())?;
        let runner_label = std::env::var("SPELLWAKE_AI_RUNNER_LABEL")
            .unwrap_or_else(|_| "spellwake-rust-ai-v1".to_owned());

        let native_runtime = NativeGameRuntime::from_env(&base, &secret)
            .map_err(|_| "native game runtime configuration is invalid".to_owned())?
            .ok_or_else(|| "native game runtime environment variables are required".to_owned())?;
        let provider = super::provider::provider_from_env()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| {
                "AI runtime provider not configured (set SPELLWAKE_AI_PROVIDER=hybrid|chatgpt|antigravity|openai|gemini|codex)"
                    .to_owned()
            })?;

        let config = AiRuntimeConfig {
            supabase_base: base,
            supabase_secret_key: secret,
            host_owner,
            runner_label,
            poll_interval: Duration::from_millis(750),
        };
        let registry = Arc::new(AiControllerRegistry::new(Arc::new(
            crate::controller_possession::ControllerSecretStore::default(),
        )));
        Ok(Arc::new(Self::new(
            config,
            Arc::new(native_runtime),
            registry,
            provider,
        )))
    }

    /// Borrow the controller secret registry.
    pub fn registry(&self) -> &Arc<AiControllerRegistry> {
        &self.registry
    }

    /// Restore an account's reserved daily Advanced AI quota when Spellwake fails
    /// to open a reserved match.
    /// # Errors
    /// Returns an error if the Supabase RPC fails.
    pub fn restore_quota_for_failed_match(&self, match_id: Uuid) -> Result<(), &'static str> {
        let backend_cfg =
            BackendConfig::new(&self.config.supabase_base, &self.config.supabase_secret_key)
                .map_err(|_| "backend config invalid")?;
        let backend = BackendClient::new(
            backend_cfg,
            "spellwake-ai-quota-restore",
            Duration::from_secs(30),
        )
        .map_err(|_| "backend client failed")?;
        let lifecycle = AiLifecycleClient::new(backend, self.config.runner_label.clone());
        lifecycle
            .restore_ai_quota_on_failure(match_id)
            .map(|_| ())
            .map_err(|_| "quota restore RPC failed")
    }

    /// Execute one synchronous provisioning and active-game discovery pass.
    /// Useful for both the background supervisor loop and integration tests.
    pub fn reconcile_once(self: &Arc<Self>, shutdown: &watch::Receiver<bool>) {
        let _ = self.reconcile_once_inner(shutdown, true);
    }

    fn reconcile_once_inner(
        self: &Arc<Self>,
        shutdown: &watch::Receiver<bool>,
        include_limited_and_sideboard: bool,
    ) -> bool {
        let Some(backend) = self.lifecycle_backend.clone() else {
            return false;
        };
        let capacity = PollCapacity::of(self.provider.as_ref());
        let binding = self.polls.binding.claim(capacity, &backend);
        // Existing match grants and stop acknowledgements need no model. A
        // cleanup grant is subordinate only to its own tier's binding worker.
        let cleanup = self.polls.cleanup.claim(
            PollCapacity::from_tiers(
                !capacity.supports(AiTier::Normal),
                !capacity.supports(AiTier::Advanced),
            ),
            &backend,
        );
        // Global active-game discovery and the all-tier availability heartbeat
        // are independent of which machines won the two binding elections.
        let primary = capacity == PollCapacity::Both && self.polls.discovery.allows(&backend);
        let poll_bindings =
            primary || binding != PollCapacity::Neither || cleanup != PollCapacity::Neither;
        let lifecycle = AiLifecycleClient::new(backend.clone(), self.config.runner_label.clone());
        let mut had_work = false;

        let mut bindings = if poll_bindings {
            lifecycle.read_binding_work(None, 50)
        } else {
            Ok(Vec::new())
        };
        if let Ok(items) = &mut bindings {
            items.retain(|item| {
                (binding.supports(item.ai_tier)
                    && (item.has_pending_stops || item.can_provision(self.provider.as_ref())))
                    || (cleanup.supports(item.ai_tier)
                        && (item.has_pending_stops || item.match_seat_id.is_some()))
            });
        }
        let discovered = bindings.is_ok();
        match bindings {
            Ok(items) if items.len() > 1 => {
                had_work = true;
                // Reconcile pending bots concurrently in bounded batches so a 4-player
                // pod does not serialize 12+ sequential RPC round-trips on one thread.
                for batch in items.chunks(6) {
                    if *shutdown.borrow() {
                        return had_work;
                    }
                    std::thread::scope(|scope| {
                        for item in batch {
                            let lifecycle_ref = &lifecycle;
                            let registry_ref = &self.registry;
                            scope.spawn(move || {
                                if *shutdown.borrow() {
                                    return;
                                }
                                if let Err(err) = lifecycle_ref.reconcile_binding(
                                    item,
                                    registry_ref,
                                    self.provider.as_ref(),
                                    binding.supports(item.ai_tier),
                                ) {
                                    tracing::warn!(
                                        binding = %item.id,
                                        error = %err,
                                        "AI binding reconcile failed"
                                    );
                                }
                            });
                        }
                    });
                }
            }
            Ok(items) => {
                if !items.is_empty() {
                    had_work = true;
                }
                for item in &items {
                    if *shutdown.borrow() {
                        return had_work;
                    }
                    if let Err(err) = lifecycle.reconcile_binding(
                        item,
                        &self.registry,
                        self.provider.as_ref(),
                        binding.supports(item.ai_tier),
                    ) {
                        tracing::warn!(binding = %item.id, error = %err, "AI binding reconcile failed");
                    }
                }
            }
            Err(err) => {
                tracing::debug!(error = %err, "AI binding discovery unavailable");
            }
        }

        // Reconcile AI Booster/Cube Draft picks, Sealed/Limited deckbuilding,
        // and Best-of-3 sideboarding decisions when invoked synchronously (e.g.
        // integration tests). In `run_supervisor`, limited/sideboard LLM work
        // runs on its own background task so slow LLM calls never block seat
        // binding or wakeups.
        if include_limited_and_sideboard
            && self
                .polls
                .poll_limited(self.provider.as_ref(), &backend, &lifecycle, shutdown)
                == LimitedPoll::Progressed
        {
            had_work = true;
        }

        // A binding election never fences a game driver. Idle followers
        // periodically look for expired/quarantined work, while a driver
        // refreshes its own seats and lease at the normal cadence.
        let scope = driver_poll_scope(primary, &self.next_recovery, Instant::now(), || {
            self.active_tasks
                .lock()
                .map(|tasks| tasks.keys().copied().collect())
                .unwrap_or_default()
        });
        if scope.as_ref().is_some_and(Vec::is_empty) {
            return had_work;
        }
        let Ok(mut games) = lifecycle.read_active_ai_games(self.worker_id, scope.as_deref(), 50)
        else {
            return had_work;
        };
        if let Ok(mut quarantined) = self.quarantined_games.lock() {
            let now = Instant::now();
            quarantined.retain(|_, until| *until > now);
            games.retain(|game| !quarantined.contains_key(&game.id));
        }
        let candidates: Vec<_> = games
            .iter()
            .filter(|game| {
                !game.ai_seats.is_empty()
                    && game
                        .ai_seats
                        .iter()
                        .all(|seat| !self.provider.quota_exhausted(seat.ai_tier, None))
            })
            .map(|game| game.id)
            .collect();
        let valid_until = Instant::now() + LOCAL_DRIVER_WINDOW;
        let mut owned = BTreeSet::new();
        for batch in candidates.chunks(100) {
            let Ok(claims) = lifecycle.claim_game_drivers(self.worker_id, batch) else {
                // An outage must not silently turn every replica into a driver.
                tracing::warn!("AI driver lease refresh unavailable");
                return had_work;
            };
            owned.extend(claims);
        }
        games.retain(|game| owned.contains(&game.id));
        if !games.is_empty() {
            had_work = true;
        }
        // Renew only after both discovery paths completed. A stalled worker
        // cannot keep advertising seats from an independent timer.
        if primary && discovered && !*shutdown.borrow() && self.provider.ready_for_new_seats() {
            lifecycle.report_progress();
        }
        // Keep the task's slot occupied until it exits, even on loss of ownership.
        if let Ok(mut tasks) = self.active_tasks.lock() {
            let current: HashMap<_, _> = games.iter().map(|game| (game.id, game)).collect();
            let now = Instant::now();
            for (id, task) in tasks.iter_mut() {
                if let Some(lease) = task
                    && !current
                        .get(id)
                        .is_some_and(|game| lease.renew(game, now, valid_until))
                {
                    *task = None;
                }
            }
        }
        for game in games {
            if *shutdown.borrow() || Instant::now() >= valid_until {
                return had_work;
            }
            if game.game_state == "reserved" {
                for seat in &game.ai_seats {
                    if Instant::now() >= valid_until {
                        return had_work;
                    }
                    let _ = self.registry.ensure_possessed(
                        seat.grant_id,
                        seat.binding_id,
                        &seat.epoch,
                        &seat.secret_ref,
                    );
                    let _ = lifecycle.submit_opening_choice(seat, game.id);
                }
                continue;
            }
            if game.game_state == "active" && game.context_id.is_some() && !game.ai_seats.is_empty()
            {
                self.ensure_game_driver(game, valid_until, shutdown.clone());
            }
        }
        had_work
    }

    fn reconcile_limited_and_sideboard(
        provider: &dyn AiDecisionProvider,
        lifecycle: &AiLifecycleClient,
        shutdown: &watch::Receiver<bool>,
        capacity: PollCapacity,
    ) -> LimitedPoll {
        let mut poll = LimitedPoll::Idle;
        // These RPCs expose a bounded first page with no tier filter. Look
        // past unavailable seats on a mixed page, keeping the same work budget.
        let limit = if capacity == PollCapacity::Both {
            32
        } else {
            100
        };
        if let Ok(draft_items) = lifecycle.read_draft_work(limit) {
            for item in draft_items
                .iter()
                .filter(|item| capacity.supports(item.ai_tier))
                .take(32)
            {
                if *shutdown.borrow() {
                    return poll;
                }
                let Some(selection) = poll.decision(
                    decide_draft_pick(provider, item),
                    item.event_id,
                    item.ai_tier,
                    "draft",
                ) else {
                    continue;
                };
                if selection.pick_item_ids.is_empty() {
                    continue;
                }
                match lifecycle.submit_draft_pick(
                    item.event_id,
                    item.participant_id,
                    &selection.pick_item_ids,
                    selection.burn_item_id,
                ) {
                    Err(err) => tracing::warn!(
                        event = %item.event_id,
                        participant = %item.participant_id,
                        error = %err,
                        "AI draft pick submission failed"
                    ),
                    Ok(response) => {
                        if poll.submitted(&response) {
                            crate::api::EventChange::event(item.event_id).publish();
                        }
                    }
                }
            }
        }

        if let Ok(deck_items) = lifecycle.read_deckbuild_work(limit) {
            for item in deck_items
                .iter()
                .filter(|item| capacity.supports(item.ai_tier))
                .take(32)
            {
                if *shutdown.borrow() {
                    return poll;
                }
                let Some(deck) = poll.decision(
                    decide_limited_deckbuild(provider, item),
                    item.event_id,
                    item.ai_tier,
                    "deckbuild",
                ) else {
                    continue;
                };
                match lifecycle.submit_limited_deck(item.event_id, item.participant_id, &deck) {
                    Err(err) => tracing::warn!(
                        event = %item.event_id,
                        participant = %item.participant_id,
                        error = %err,
                        "AI limited deckbuild submission failed"
                    ),
                    Ok(response) => {
                        if poll.submitted(&response) {
                            crate::api::EventChange::event(item.event_id).publish();
                        }
                    }
                }
            }
        }

        if let Ok(sb_items) = lifecycle.read_between_game_work(limit) {
            for item in sb_items
                .iter()
                .filter(|item| capacity.supports(item.ai_tier))
                .take(32)
            {
                if *shutdown.borrow() {
                    return poll;
                }
                let Some(plan) = poll.decision(
                    decide_sideboarding(provider, item),
                    item.match_id,
                    item.ai_tier,
                    "sideboard",
                ) else {
                    continue;
                };
                match lifecycle.submit_between_game_reply(item, &plan) {
                    Ok(response) => {
                        poll.submitted(&response);
                    }
                    Err(err) => tracing::warn!(
                        decision = %item.decision_id,
                        match_id = %item.match_id,
                        error = %err,
                        "AI sideboard submission failed"
                    ),
                }
            }
        }
        poll
    }

    /// Run the background supervisor loop until `shutdown` signals `true`.
    pub async fn run_supervisor(self: Arc<Self>, mut shutdown: watch::Receiver<bool>) {
        let base_interval = self.config.poll_interval;
        let idle_interval = base_interval
            .saturating_mul(6)
            .min(Duration::from_secs(5))
            .max(base_interval);
        tracing::info!(
            runner = %self.config.runner_label,
            poll_ms = base_interval.as_millis() as u64,
            idle_poll_ms = idle_interval.as_millis() as u64,
            "AI runtime supervisor started"
        );
        // Run limited/sideboard LLM decisions on an independent loop so slow
        // draft/deckbuild/sideboard model calls never stall fast binding wakes
        // or active game discovery.
        let limited_svc = Arc::clone(&self);
        let mut limited_shutdown = shutdown.clone();
        let limited_handle = tokio::spawn(async move {
            let mut limited_idle: u32 = 0;
            let mut delay = base_interval.max(Duration::from_secs(1));
            loop {
                tokio::select! {
                    _ = limited_shutdown.changed() => {
                        if *limited_shutdown.borrow() {
                            break;
                        }
                    }
                    () = tokio::time::sleep(delay) => {
                        let svc = Arc::clone(&limited_svc);
                        let sd = limited_shutdown.clone();
                        let poll = tokio::task::spawn_blocking(move || {
                            let Some(backend) = svc.lifecycle_backend.clone() else {
                                return LimitedPoll::Idle;
                            };
                            let lifecycle = AiLifecycleClient::new(
                                backend.clone(),
                                svc.config.runner_label.clone(),
                            );
                            svc.polls.poll_limited(svc.provider.as_ref(), &backend, &lifecycle, &sd)
                        })
                        .await
                        .unwrap_or_default();
                        if poll == LimitedPoll::Progressed {
                            limited_idle = 0;
                        } else {
                            limited_idle = limited_idle.saturating_add(1);
                        }
                        delay = poll.next_delay(limited_idle, base_interval, idle_interval);
                    }
                }
            }
        });

        let mut idle_streak: u32 = 0;
        loop {
            let delay = if idle_streak >= 5 {
                idle_interval
            } else {
                base_interval
            };
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                () = tokio::time::sleep(delay) => {
                    let svc = self.clone();
                    let sd = shutdown.clone();
                    let had_work = tokio::task::spawn_blocking(move || svc.reconcile_once_inner(&sd, false))
                        .await
                        .unwrap_or(false);
                    if had_work {
                        idle_streak = 0;
                    } else {
                        idle_streak = idle_streak.saturating_add(1);
                    }
                }
                _ = self.wake.notified() => {
                    idle_streak = 0;
                    let svc = self.clone();
                    let sd = shutdown.clone();
                    let _ = tokio::task::spawn_blocking(move || svc.reconcile_once_inner(&sd, false)).await;
                }
            }
        }
        let _ = limited_handle.await;
        tracing::info!(runner = %self.config.runner_label, "AI runtime supervisor stopped");
    }

    fn ensure_game_driver(
        self: &Arc<Self>,
        game: ActiveAiGameRow,
        valid_until: Instant,
        shutdown: watch::Receiver<bool>,
    ) {
        let Ok(mut guard) = self.active_tasks.lock() else {
            return;
        };
        if guard.contains_key(&game.id) {
            return;
        }
        guard.insert(
            game.id,
            Some(DriverLease {
                game: game.clone(),
                valid_until,
            }),
        );
        drop(guard);

        let svc = self.clone();
        let game_id = game.id;
        tokio::spawn(async move {
            svc.clone().drive_game(game, shutdown).await;
            if let Ok(mut guard) = svc.active_tasks.lock() {
                guard.remove(&game_id);
            }
        });
    }

    fn owns_game(&self, game_id: Uuid, context_id: Uuid) -> bool {
        self.active_tasks.lock().is_ok_and(|tasks| {
            tasks
                .get(&game_id)
                .and_then(Option::as_ref)
                .is_some_and(|lease| lease.current(context_id, Instant::now()))
        })
    }

    async fn drive_game(
        self: Arc<Self>,
        game: ActiveAiGameRow,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let Some(context_id) = game.context_id else {
            return;
        };
        let mut updates = self.runtime.subscribe_game(game.id);
        let schedulers: Arc<Mutex<HashMap<Uuid, SeatDriverState>>> =
            Arc::new(Mutex::new(HashMap::new()));

        tracing::info!(game = %game.id, ai_seats = game.ai_seats.len(), "AI game driver attached");

        let mut consecutive_failures: u32 = 0;

        while !*shutdown.borrow() {
            // Late deliveries and controller rebinds may change grants in place.
            let Some(seats) = self.active_tasks.lock().ok().and_then(|tasks| {
                let current = tasks.get(&game.id)?.as_ref()?;
                current
                    .current(context_id, Instant::now())
                    .then(|| current.game.ai_seats.clone())
            }) else {
                break;
            };
            let svc = self.clone();
            let state_map = schedulers.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                svc.step_game_seats(game.match_id, game.id, context_id, &seats, &state_map)
            })
            .await;

            let sleep_duration = match outcome {
                Ok(DriverStep::Finished) => {
                    if let Ok(mut chats) = self.match_chats.lock() {
                        chats.remove(&game.match_id);
                    }
                    tracing::info!(game = %game.id, "AI game driver finished");
                    break;
                }
                Ok(DriverStep::Progressed) => {
                    consecutive_failures = 0;
                    // Immediately check again in case the same or another AI seat now has priority.
                    continue;
                }
                Ok(DriverStep::WaitingForOther) => {
                    consecutive_failures = 0;
                    Duration::from_secs(2)
                }
                Ok(step @ (DriverStep::ModelUnavailable | DriverStep::QuotaCooldown)) => {
                    // Stream activity must not turn an outage into a tight retry loop.
                    consecutive_failures = 0;
                    let delay = if step == DriverStep::QuotaCooldown {
                        UNAVAILABLE_POLL
                    } else {
                        Duration::from_secs(5)
                    };
                    tokio::select! {
                        _ = shutdown.changed() => break,
                        () = tokio::time::sleep(delay) => continue,
                    }
                }
                Ok(DriverStep::TransientFailure) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    if consecutive_failures >= 8 {
                        if let Ok(mut quarantined) = self.quarantined_games.lock() {
                            quarantined.insert(
                                game.id,
                                std::time::Instant::now() + Duration::from_secs(600),
                            );
                        }
                        tracing::warn!(
                            game = %game.id,
                            failures = consecutive_failures,
                            "AI game driver detaching after repeated unrecoverable controller_view failures"
                        );
                        break;
                    }
                    let shift = consecutive_failures.saturating_sub(1).min(5);
                    Duration::from_secs((2u64 << shift).min(60))
                }
                Err(_) => break,
            };

            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                recv = updates.recv() => {
                    match recv {
                        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = tokio::time::sleep(sleep_duration) => {}
            }
        }
    }

    fn step_game_seats(
        &self,
        match_id: Uuid,
        game_id: Uuid,
        context_id: Uuid,
        seats: &[ActiveAiSeatRow],
        state_map: &Mutex<HashMap<Uuid, SeatDriverState>>,
    ) -> DriverStep {
        if !self.owns_game(game_id, context_id) {
            return DriverStep::Finished;
        }
        let Some(backend) = self.driver_backend.clone() else {
            return DriverStep::Finished;
        };
        let repository = NativeSourceRepository::new(backend);
        let view_req = PlayerViewRequest {
            game_id,
            context_id,
        };

        // Cheap cached checkpoint check before projecting full controller views:
        // on a human player's turn (or another bot's turn), skip projecting views
        // and writing Storage artifacts for idle bot seats.
        let (target_seat, mut observed) = match self
            .runtime
            .acting_seat_for_step(&repository, game_id)
        {
            Ok((crate::native_game::NativeActingSeat::Terminal, _)) => return DriverStep::Finished,
            Ok((crate::native_game::NativeActingSeat::Blocked, _)) => {
                return DriverStep::WaitingForOther;
            }
            Ok((crate::native_game::NativeActingSeat::Seat(seat_id), source)) => {
                if !seats.iter().any(|s| s.seat_id == seat_id) {
                    return DriverStep::WaitingForOther;
                }
                (Some(seat_id), source)
            }
            Ok((crate::native_game::NativeActingSeat::Unavailable, _)) | Err(_) => (None, None),
        };

        // Stage 1 — Scheduler-before-probing + Zero-View-Upload fast-pass:
        // project a lightweight in-memory snapshot (ZERO Storage View upload, ZERO
        // `publish_native_view_source` DB RPC) to handle bot-only concedes, model-granted
        // delegated passes, and sound zero-play fast-passes before ever publishing a View.
        let mut preview_seat_match = None;
        for seat in seats
            .iter()
            .filter(|seat| target_seat.is_none_or(|id| seat.seat_id == id))
        {
            let Some(proof) = self.registry.ensure_possessed(
                seat.grant_id,
                seat.binding_id,
                &seat.epoch,
                &seat.secret_ref,
            ) else {
                continue;
            };
            let should_skip_probe = |snap: &PlayerSnapshot| {
                let had_human = snap
                    .players
                    .iter()
                    .any(|p| !seats.iter().any(|s| s.seat_id == p.seat_id));
                let any_human_alive = snap
                    .players
                    .iter()
                    .any(|p| !p.eliminated && !seats.iter().any(|s| s.seat_id == p.seat_id));
                if had_human && !any_human_alive {
                    return true;
                }
                state_map.lock().ok().is_some_and(|map| {
                    map.get(&seat.seat_id).is_some_and(|st| {
                        matches!(st.scheduler.evaluate(snap), ScheduleDecision::DelegatePass)
                    })
                })
            };
            if let Ok(Some(outcome)) = self.runtime.controller_step_preview(
                &repository,
                self.registry.secrets(),
                &proof,
                &view_req,
                observed.take(),
                should_skip_probe,
            ) {
                match outcome {
                    ControllerStepPreview::FastPass(preview) => {
                        let cmd = PlayerCommand {
                            request_id: Uuid::new_v4(),
                            basis: preview.basis.clone(),
                            action: PlayerAction::Pass {},
                        };
                        if let Ok(ApiResponse::Success { .. }) =
                            self.runtime.controller_command_viewless(
                                &repository,
                                self.registry.secrets(),
                                &proof,
                                &self.config.host_owner,
                                &cmd,
                            )
                        {
                            return DriverStep::Progressed;
                        }
                        return DriverStep::WaitingForOther;
                    }
                    ControllerStepPreview::Active(preview, cut) => {
                        preview_seat_match = Some((seat, proof, preview, cut));
                        break;
                    }
                }
            }
        }

        if let Some((seat, proof, preview, cut)) = preview_seat_match {
            let had_human_player = preview
                .players
                .iter()
                .any(|p| !seats.iter().any(|s| s.seat_id == p.seat_id));
            let any_human_alive = preview
                .players
                .iter()
                .any(|p| !p.eliminated && !seats.iter().any(|s| s.seat_id == p.seat_id));
            if had_human_player && !any_human_alive {
                let cmd = PlayerCommand {
                    request_id: Uuid::new_v4(),
                    basis: preview.basis.clone(),
                    action: PlayerAction::Concede {},
                };
                return match self.runtime.controller_command_viewless(
                    &repository,
                    self.registry.secrets(),
                    &proof,
                    &self.config.host_owner,
                    &cmd,
                ) {
                    Ok(ApiResponse::Success { .. }) => {
                        tracing::info!(
                            game = %game_id,
                            seat = %seat.seat_id,
                            "AI conceded bot-only match after all humans departed"
                        );
                        DriverStep::Progressed
                    }
                    _ => DriverStep::WaitingForOther,
                };
            }

            // Check model-authored pass delegation BEFORE running `probe_legal_surface`!
            // `WakeCondition` inspects only turn/stack/board/hand/life/sequence on the
            // lightweight snapshot — zero legal probing and zero View Storage writes needed.
            if preview.decisions.is_empty() {
                let decision = {
                    let mut map = match state_map.lock() {
                        Ok(m) => m,
                        Err(_) => return DriverStep::Finished,
                    };
                    map.entry(seat.seat_id)
                        .or_default()
                        .scheduler
                        .evaluate(&preview)
                };
                if matches!(decision, ScheduleDecision::DelegatePass) {
                    let cmd = PlayerCommand {
                        request_id: Uuid::new_v4(),
                        basis: preview.basis.clone(),
                        action: PlayerAction::Pass {},
                    };
                    return match self.runtime.controller_command_viewless(
                        &repository,
                        self.registry.secrets(),
                        &proof,
                        &self.config.host_owner,
                        &cmd,
                    ) {
                        Ok(ApiResponse::Success { .. }) => {
                            if let Ok(mut map) = state_map.lock()
                                && let Some(st) = map.get_mut(&seat.seat_id)
                            {
                                st.scheduler.record_delegated_pass();
                            }
                            DriverStep::Progressed
                        }
                        _ => {
                            if let Ok(mut map) = state_map.lock()
                                && let Some(st) = map.get_mut(&seat.seat_id)
                            {
                                st.scheduler.revoke();
                            }
                            DriverStep::Progressed
                        }
                    };
                }
            }

            // Stage 2 — Waking the seat (or required decision): issue verified live View +
            // legal affordances using the exact same recovered cut (zero re-recovery).
            let view = match self.runtime.controller_view_for_step(
                &repository,
                self.registry.secrets(),
                &proof,
                &view_req,
                Some(cut),
            ) {
                Ok(NativeControllerViewOutcome::Snapshot(v)) => v,
                Ok(NativeControllerViewOutcome::Stale) => return DriverStep::Progressed,
                Ok(NativeControllerViewOutcome::Unavailable) => return DriverStep::WaitingForOther,
                Err(err) => {
                    tracing::warn!(game = %game_id, seat = %seat.seat_id, error = ?err, "AI controller_view failed");
                    return DriverStep::TransientFailure;
                }
            };
            let snapshot = &view.snapshot;

            // Only an opening without a choice can bypass the model.
            if let Some(command) = forced_opening_command(snapshot) {
                return match self.runtime.controller_command_fresh(
                    &repository,
                    self.registry.secrets(),
                    &proof,
                    &self.config.host_owner,
                    &command,
                ) {
                    Ok(ApiResponse::Success { .. }) => DriverStep::Progressed,
                    _ => {
                        tracing::warn!(game = %game_id, seat = %seat.seat_id, "AI opening command not confirmed");
                        DriverStep::WaitingForOther
                    }
                };
            }

            // Deterministically resolve a pending `ManaColor` decision from an auto-tapped
            // `ChooseColor` mana source (dual land, Snarl, Command Tower, Exotic Orchard, etc.)
            // without wasting an extra LLM round-trip.
            let pending_color = state_map
                .lock()
                .ok()
                .and_then(|mut map| map.get_mut(&seat.seat_id)?.pending_mana_color.take());
            if let Some(color) = pending_color
                && let Some(command) = pending_mana_color_command(snapshot, color)
                && let Ok(ApiResponse::Success { .. }) = self.runtime.controller_command_fresh(
                    &repository,
                    self.registry.secrets(),
                    &proof,
                    &self.config.host_owner,
                    &command,
                )
            {
                return DriverStep::Progressed;
            }

            // Sound deterministic <1 ms fast-pass: gated by `LegalActionSurface::has_any_legal_non_pass`
            // so we NEVER silently skip any legal land play, spell from any zone, activated ability,
            // or special action. Commits viewlessly.
            if snapshot.decisions.is_empty() && !view.affordances.has_non_pass_play() {
                if let Ok(mut map) = state_map.lock()
                    && let Some(st) = map.get_mut(&seat.seat_id)
                {
                    st.clear_queue();
                }
                let cmd = PlayerCommand {
                    request_id: Uuid::new_v4(),
                    basis: snapshot.basis.clone(),
                    action: PlayerAction::Pass {},
                };
                if let Ok(ApiResponse::Success { .. }) = self.runtime.controller_command_viewless(
                    &repository,
                    self.registry.secrets(),
                    &proof,
                    &self.config.host_owner,
                    &cmd,
                ) {
                    return DriverStep::Progressed;
                }
            }

            // Interruptible main-phase follow-up queue: if the AI previously authored a
            // multi-step main-phase sequence and the turn, main phase, stack, and opponent
            // state are completely unchanged, execute the next verified step with 0 LLM calls.
            if let Some(step) = self.try_execute_queued_follow_up(
                &repository,
                &proof,
                seat,
                snapshot,
                &view.affordances,
                &view_req,
                state_map,
            ) {
                return step;
            }

            // An unavailable classifier cannot authorize any move.
            let complexity_hint = if let Some(gate) = &self.triage_gate
                && JevTriageGate::is_eligible(snapshot, &view.affordances)
            {
                if !self.owns_game(game_id, context_id) {
                    return DriverStep::Finished;
                }
                let decision = gate.evaluate(snapshot, &view.affordances);
                if !self.owns_game(game_id, context_id) {
                    return DriverStep::Finished;
                }
                match decision {
                    TriageDecision::Unavailable => {
                        if gate.quota_exhausted() {
                            return DriverStep::QuotaCooldown;
                        }
                        tracing::error!(game = %game_id, seat = %seat.seat_id, "AI triage unavailable; no command submitted");
                        return DriverStep::ModelUnavailable;
                    }
                    TriageDecision::Pass => {
                        let cmd = PlayerCommand {
                            request_id: Uuid::new_v4(),
                            basis: snapshot.basis.clone(),
                            action: PlayerAction::Pass {},
                        };
                        if let Ok(ApiResponse::Success { .. }) =
                            self.runtime.controller_command_viewless(
                                &repository,
                                self.registry.secrets(),
                                &proof,
                                &self.config.host_owner,
                                &cmd,
                            )
                        {
                            tracing::debug!(
                                game = %game_id,
                                seat = %seat.seat_id,
                                triage_model = gate.model(),
                                "Jev triage gate passed priority window"
                            );
                            return DriverStep::Progressed;
                        }
                        None
                    }
                    TriageDecision::Wake(complexity) => Some(complexity),
                }
            } else {
                None
            };

            let own_recent = state_map
                .lock()
                .ok()
                .and_then(|m| {
                    m.get(&seat.seat_id)
                        .map(|s| s.recent.iter().cloned().collect::<Vec<_>>())
                })
                .unwrap_or_default();

            return self.execute_model_turn(
                match_id,
                &repository,
                &proof,
                seat,
                snapshot,
                &view.affordances,
                &view.knowledge,
                &own_recent,
                &view_req,
                complexity_hint,
                state_map,
            );
        }

        let mut saw_view_error = false;
        let views = seats
            .iter()
            .filter(|seat| target_seat.is_none_or(|id| seat.seat_id == id))
            .filter_map(|seat| {
                let proof = self.registry.ensure_possessed(
                    seat.grant_id,
                    seat.binding_id,
                    &seat.epoch,
                    &seat.secret_ref,
                )?;
                let view = match self.runtime.controller_view_for_step(
                    &repository,
                    self.registry.secrets(),
                    &proof,
                    &view_req,
                    observed.take(),
                ) {
                    Ok(NativeControllerViewOutcome::Snapshot(v)) => v,
                    Ok(NativeControllerViewOutcome::Stale) => return Some(Err(DriverStep::Progressed)),
                    Ok(NativeControllerViewOutcome::Unavailable) => return None,
                    Err(err) => {
                        if !saw_view_error {
                            tracing::warn!(game = %game_id, seat = %seat.seat_id, error = ?err, "AI controller_view failed");
                        } else {
                            tracing::debug!(game = %game_id, seat = %seat.seat_id, error = ?err, "AI controller_view failed");
                        }
                        saw_view_error = true;
                        return None;
                    }
                };
                Some(Ok((seat, proof, view)))
            });
        let (seat, proof, view) = match first_acting_view(views, |(_, _, view)| &view.snapshot) {
            Ok(acting) => acting,
            Err(DriverStep::WaitingForOther) if saw_view_error => {
                return DriverStep::TransientFailure;
            }
            Err(step) => return step,
        };
        let snapshot = &view.snapshot;

        // Use the authoritative controller view when the preview lacks an acting seat.
        let had_human_player = snapshot
            .players
            .iter()
            .any(|p| !seats.iter().any(|s| s.seat_id == p.seat_id));
        let any_human_alive = snapshot
            .players
            .iter()
            .any(|p| !p.eliminated && !seats.iter().any(|s| s.seat_id == p.seat_id));
        if had_human_player && !any_human_alive {
            let cmd = PlayerCommand {
                request_id: Uuid::new_v4(),
                basis: snapshot.basis.clone(),
                action: PlayerAction::Concede {},
            };
            return match self.runtime.controller_command_viewless(
                &repository,
                self.registry.secrets(),
                &proof,
                &self.config.host_owner,
                &cmd,
            ) {
                Ok(ApiResponse::Success { .. }) => {
                    tracing::info!(
                        game = %game_id,
                        seat = %seat.seat_id,
                        "AI conceded bot-only match after all humans departed"
                    );
                    DriverStep::Progressed
                }
                _ => DriverStep::WaitingForOther,
            };
        }

        if let Some(command) = forced_opening_command(snapshot) {
            return match self.runtime.controller_command_fresh(
                &repository,
                self.registry.secrets(),
                &proof,
                &self.config.host_owner,
                &command,
            ) {
                Ok(ApiResponse::Success { .. }) => DriverStep::Progressed,
                _ => {
                    tracing::warn!(game = %game_id, seat = %seat.seat_id, "AI opening command not confirmed");
                    DriverStep::WaitingForOther
                }
            };
        }

        if snapshot.decisions.is_empty() && !view.affordances.has_non_pass_play() {
            let cmd = PlayerCommand {
                request_id: Uuid::new_v4(),
                basis: snapshot.basis.clone(),
                action: PlayerAction::Pass {},
            };
            if let Ok(ApiResponse::Success { .. }) = self.runtime.controller_command_viewless(
                &repository,
                self.registry.secrets(),
                &proof,
                &self.config.host_owner,
                &cmd,
            ) {
                return DriverStep::Progressed;
            }
        }

        let decision = {
            let mut map = match state_map.lock() {
                Ok(m) => m,
                Err(_) => return DriverStep::Finished,
            };
            map.entry(seat.seat_id)
                .or_default()
                .scheduler
                .evaluate(snapshot)
        };

        match decision {
            ScheduleDecision::DelegatePass => {
                let cmd = PlayerCommand {
                    request_id: Uuid::new_v4(),
                    basis: snapshot.basis.clone(),
                    action: PlayerAction::Pass {},
                };
                match self.runtime.controller_command_viewless(
                    &repository,
                    self.registry.secrets(),
                    &proof,
                    &self.config.host_owner,
                    &cmd,
                ) {
                    Ok(ApiResponse::Success { .. }) => {
                        if let Ok(mut map) = state_map.lock()
                            && let Some(st) = map.get_mut(&seat.seat_id)
                        {
                            st.scheduler.record_delegated_pass();
                        }
                        DriverStep::Progressed
                    }
                    _ => {
                        if let Ok(mut map) = state_map.lock()
                            && let Some(st) = map.get_mut(&seat.seat_id)
                        {
                            st.scheduler.revoke();
                        }
                        DriverStep::Progressed
                    }
                }
            }
            ScheduleDecision::CallModel(_reason) => {
                let own_recent = state_map
                    .lock()
                    .ok()
                    .and_then(|m| {
                        m.get(&seat.seat_id)
                            .map(|s| s.recent.iter().cloned().collect::<Vec<_>>())
                    })
                    .unwrap_or_default();

                self.execute_model_turn(
                    match_id,
                    &repository,
                    &proof,
                    seat,
                    snapshot,
                    &view.affordances,
                    &view.knowledge,
                    &own_recent,
                    &view_req,
                    None,
                    state_map,
                )
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_execute_queued_follow_up(
        &self,
        repository: &NativeSourceRepository,
        proof: &crate::controller_possession::PossessedController,
        seat: &ActiveAiSeatRow,
        snapshot: &PlayerSnapshot,
        affordances: &PriorityAffordances,
        view_req: &PlayerViewRequest,
        state_map: &Mutex<HashMap<Uuid, SeatDriverState>>,
    ) -> Option<DriverStep> {
        let next_step = {
            let mut map = state_map.lock().ok()?;
            let st = map.get_mut(&seat.seat_id)?;
            if st.follow_up.is_empty() {
                return None;
            }
            if !st.queue_still_safe(snapshot) {
                st.clear_queue();
                return None;
            }
            st.follow_up.pop_front()?
        };

        let Some(cmd) = resolve_queued_follow_up(&next_step, snapshot, affordances) else {
            if let Ok(mut map) = state_map.lock()
                && let Some(st) = map.get_mut(&seat.seat_id)
            {
                st.clear_queue();
            }
            return None;
        };

        let (plan, pending_color) = auto_tap_plan_with_affordances(
            AiActionPlan::Single(Box::new(cmd)),
            snapshot,
            affordances,
            &snapshot.basis,
        );
        let action_summary = summarize_plan(&plan);
        let commit_result = match &plan {
            AiActionPlan::Single(c) => self.runtime.controller_command_fresh(
                repository,
                self.registry.secrets(),
                proof,
                &self.config.host_owner,
                c,
            ),
            AiActionPlan::CastBatch(cmds) => self.runtime.controller_cast_batch(
                repository,
                self.registry.secrets(),
                proof,
                &self.config.host_owner,
                cmds,
            ),
        };

        match commit_result {
            Ok(ApiResponse::Success { .. }) => {
                let (queue_finished, deferred_grant) = if let Ok(mut map) = state_map.lock() {
                    let st = map.entry(seat.seat_id).or_default();
                    st.pending_mana_color = pending_color;
                    st.push_recent(format!("queued:{action_summary}"));
                    let empty = st.follow_up.is_empty();
                    let grant = if empty {
                        st.deferred_pass_grant.take()
                    } else {
                        None
                    };
                    (empty, grant)
                } else {
                    (true, None)
                };

                if queue_finished {
                    if let Some((wake, max_skips)) = deferred_grant {
                        let post_snap = self
                            .runtime
                            .controller_lightweight_snapshot(
                                repository,
                                self.registry.secrets(),
                                proof,
                                view_req,
                            )
                            .ok()
                            .flatten();
                        if let Ok(mut map) = state_map.lock()
                            && let Some(st) = map.get_mut(&seat.seat_id)
                        {
                            if let Some(post) = post_snap {
                                st.scheduler
                                    .record_model_acceptance(true, wake, max_skips, &post);
                            } else {
                                st.scheduler.revoke();
                            }
                        }
                    }
                } else if let Some(post) = self
                    .runtime
                    .controller_lightweight_snapshot(
                        repository,
                        self.registry.secrets(),
                        proof,
                        view_req,
                    )
                    .ok()
                    .flatten()
                    && let Ok(mut map) = state_map.lock()
                    && let Some(st) = map.get_mut(&seat.seat_id)
                {
                    st.update_queue_baseline(&post);
                }
                Some(DriverStep::Progressed)
            }
            _ => {
                if let Ok(mut map) = state_map.lock()
                    && let Some(st) = map.get_mut(&seat.seat_id)
                {
                    st.clear_queue();
                }
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_model_turn(
        &self,
        match_id: Uuid,
        repository: &NativeSourceRepository,
        proof: &crate::controller_possession::PossessedController,
        seat: &ActiveAiSeatRow,
        snapshot: &PlayerSnapshot,
        affordances: &PriorityAffordances,
        knowledge: &SeatKnowledgeView,
        own_recent: &[String],
        view_req: &PlayerViewRequest,
        complexity_hint: Option<DecisionComplexity>,
        state_map: &Mutex<HashMap<Uuid, SeatDriverState>>,
    ) -> DriverStep {
        let table_chat = self.recent_match_chat(match_id);
        let schema = compact_reply_schema_for_boundary_with_chat(
            snapshot,
            affordances,
            !table_chat.is_empty(),
        );
        let cache_key = format!(
            "spellwake:{}:{}:{}",
            seat.ai_tier.as_str(),
            snapshot.basis.game_id,
            seat.seat_id
        );
        let boundary = if !snapshot.decisions.is_empty() {
            "required_decision"
        } else {
            "priority"
        };
        let turn_number = snapshot
            .turn
            .as_ref()
            .and_then(|t| String::from(t.number.clone()).parse::<u64>().ok());
        let phase = snapshot.turn.as_ref().map(|t| match t.phase {
            PlayerPhase::Beginning => "beginning".to_owned(),
            PlayerPhase::PrecombatMain => "precombat-main".to_owned(),
            PlayerPhase::Combat => "combat".to_owned(),
            PlayerPhase::PostcombatMain => "postcombat-main".to_owned(),
            PlayerPhase::Ending => "ending".to_owned(),
        });
        let langfuse = self.langfuse();
        let mut feedback: Option<String> = None;

        let base_effort = self.tier_catalog.for_tier(seat.ai_tier).effort;
        let boundary_complexity =
            complexity_hint.unwrap_or_else(|| classify_boundary_complexity(snapshot, affordances));
        let effective_effort = if self.dynamic_effort {
            Some(effort_for_complexity(
                seat.ai_tier,
                base_effort,
                boundary_complexity,
            ))
        } else {
            None
        };
        let mut cached_board_image: Option<AiModelImage> = None;

        let boundary_started = std::time::Instant::now();
        let mut cooling_down = false;
        for attempt in 0..MAX_RETRIES_PER_BOUNDARY {
            if self.provider.quota_exhausted(seat.ai_tier, None) {
                cooling_down = true;
                break;
            }
            let Ok((prompt, codec)) = compact_prompt_with_knowledge_and_chat(
                snapshot,
                affordances,
                Some(knowledge),
                own_recent,
                &table_chat,
                feedback.as_deref(),
            ) else {
                return DriverStep::WaitingForOther;
            };
            let logged_prompt = langfuse.is_some().then(|| prompt.clone());
            // On retries after rejection, escalate back to full tier effort.
            let attempt_effort = if attempt == 0 {
                effective_effort
            } else {
                Some(base_effort)
            };
            let images = if self
                .screenshot_mode
                .should_attach_gameplay(boundary_complexity, attempt)
            {
                let img = cached_board_image.get_or_insert_with(|| {
                    AiModelImage::from_screenshot(render_board_screenshot(
                        snapshot,
                        knowledge,
                        None,
                        snapshot.players.len() > 2,
                        None,
                        None,
                    ))
                });
                vec![img.clone()]
            } else {
                Vec::new()
            };
            let req = AiModelRequest {
                tier: seat.ai_tier,
                game_id: snapshot.basis.game_id,
                seat_id: seat.seat_id,
                basis: Some(snapshot.basis.clone()),
                prompt,
                schema: schema.clone(),
                cache_key: cache_key.clone(),
                effort_override: attempt_effort,
                model_override: None,
                images,
            };
            if !self.owns_game(view_req.game_id, view_req.context_id) {
                return DriverStep::WaitingForOther;
            }
            let decision = self.provider.decide(&req);
            // A provider call can outlive the worker's claim. Discard that
            // response before any message or command is committed.
            if !self.owns_game(view_req.game_id, view_req.context_id) {
                return DriverStep::WaitingForOther;
            }
            let response = match decision {
                Ok(resp) => resp,
                Err(AiProviderError::QuotaCooldown) => {
                    cooling_down = true;
                    break;
                }
                Err(err) => {
                    tracing::warn!(
                        game = %snapshot.basis.game_id,
                        seat = %seat.seat_id,
                        tier = seat.ai_tier.as_str(),
                        attempt,
                        error = %err,
                        "AI model call failed"
                    );
                    if let Some(lf) = langfuse {
                        lf.record_generation(AiGenerationRecord {
                            game_id: snapshot.basis.game_id,
                            seat_id: seat.seat_id,
                            tier: seat.ai_tier.as_str(),
                            model: "provider-error".to_owned(),
                            attempt,
                            boundary,
                            turn_number,
                            phase: phase.clone(),
                            latency_ms: 0,
                            input_tokens: 0,
                            cached_input_tokens: 0,
                            output_tokens: 0,
                            prompt: logged_prompt.unwrap_or_default(),
                            output_text: String::new(),
                            level: LangfuseLevel::Error,
                            status_message: Some(err.to_string()),
                            committed_action: None,
                            delegate_pass: None,
                        });
                    }
                    // Never retry a long timeout past the multiplayer turn response budget
                    // (e.g. a 105s Advanced timeout x 3 retries would stall for >5 minutes).
                    if !err.is_retryable()
                        || (matches!(err, AiProviderError::Timeout)
                            && boundary_started.elapsed() >= std::time::Duration::from_secs(60))
                    {
                        break;
                    }
                    continue;
                }
            };
            tracing::info!(
                game = %snapshot.basis.game_id,
                seat = %seat.seat_id,
                tier = seat.ai_tier.as_str(),
                model = %response.model,
                latency_ms = response.latency_ms,
                input_tokens = response.usage.input_tokens,
                cached_tokens = response.usage.cached_input_tokens,
                output_tokens = response.usage.output_tokens,
                "AI decision completed"
            );

            let expanded = match codec.expand_reply(&response.raw_json, &snapshot.basis) {
                Ok(exp) => exp,
                Err(err) => {
                    tracing::warn!(
                        game = %snapshot.basis.game_id,
                        seat = %seat.seat_id,
                        attempt,
                        error = %err,
                        "AI reply codec expansion rejected"
                    );
                    if let Some(lf) = langfuse {
                        lf.record_generation(AiGenerationRecord {
                            game_id: snapshot.basis.game_id,
                            seat_id: seat.seat_id,
                            tier: seat.ai_tier.as_str(),
                            model: response.model.clone(),
                            attempt,
                            boundary,
                            turn_number,
                            phase: phase.clone(),
                            latency_ms: response.latency_ms,
                            input_tokens: response.usage.input_tokens,
                            cached_input_tokens: response.usage.cached_input_tokens,
                            output_tokens: response.usage.output_tokens,
                            prompt: logged_prompt.unwrap_or_default(),
                            output_text: response.raw_json.clone(),
                            level: LangfuseLevel::Warning,
                            status_message: Some(format!("codec_rejected: {err}")),
                            committed_action: None,
                            delegate_pass: None,
                        });
                    }
                    feedback = Some(format!("previous reply rejected before commit: {err}"));
                    continue;
                }
            };

            let (plan, pending_color) = auto_tap_plan_with_affordances(
                expanded.plan,
                snapshot,
                affordances,
                &snapshot.basis,
            );
            if matches!(
                &plan,
                AiActionPlan::Single(cmd) if matches!(cmd.action, PlayerAction::Concede {})
            ) {
                feedback = Some(
                    "Conceding is not allowed while opponents remain; choose a legal play or pass."
                        .to_owned(),
                );
                continue;
            }
            let action_summary = summarize_plan(&plan);

            let commit_result = match &plan {
                AiActionPlan::Single(cmd) => self.runtime.controller_command_fresh(
                    repository,
                    self.registry.secrets(),
                    proof,
                    &self.config.host_owner,
                    cmd,
                ),
                AiActionPlan::CastBatch(cmds) => self.runtime.controller_cast_batch(
                    repository,
                    self.registry.secrets(),
                    proof,
                    &self.config.host_owner,
                    cmds,
                ),
            };

            match commit_result {
                Ok(ApiResponse::Success { .. }) => {
                    if let Some(lf) = langfuse {
                        lf.record_generation(AiGenerationRecord {
                            game_id: snapshot.basis.game_id,
                            seat_id: seat.seat_id,
                            tier: seat.ai_tier.as_str(),
                            model: response.model.clone(),
                            attempt,
                            boundary,
                            turn_number,
                            phase: phase.clone(),
                            latency_ms: response.latency_ms,
                            input_tokens: response.usage.input_tokens,
                            cached_input_tokens: response.usage.cached_input_tokens,
                            output_tokens: response.usage.output_tokens,
                            prompt: logged_prompt.unwrap_or_default(),
                            output_text: response.raw_json.clone(),
                            level: LangfuseLevel::Default,
                            status_message: None,
                            committed_action: Some(action_summary.clone()),
                            delegate_pass: Some(expanded.delegate_pass),
                        });
                    }
                    if let Some(reply) = expanded.chat_reply.as_deref() {
                        tracing::info!(
                            match_id = %match_id,
                            game = %snapshot.basis.game_id,
                            seat = %seat.seat_id,
                            chat_reply = %reply,
                            "AI seat emitted table chat reply"
                        );
                        if let Ok(mut chats) = self.match_chats.lock() {
                            chats.entry(match_id).or_default().record_ai_reply(
                                format!("seat-{}", seat.seat_id),
                                turn_number.and_then(|t| u32::try_from(t).ok()),
                                reply.to_owned(),
                            );
                        }
                        if let Some(backend) = self.lifecycle_backend.clone() {
                            let seat_id = seat.seat_id;
                            let body = reply.to_owned();
                            let runner_label = self.config.runner_label.clone();
                            std::thread::spawn(move || {
                                let client = AiLifecycleClient::new(backend, runner_label);
                                if let Err(err) =
                                    client.send_ai_game_message(match_id, seat_id, &body)
                                {
                                    tracing::debug!(
                                        match_id = %match_id,
                                        seat = %seat_id,
                                        error = ?err,
                                        "Failed to persist AI game chat reply"
                                    );
                                }
                            });
                        }
                    }
                    let has_follow_up = !expanded.follow_up.is_empty();
                    let need_post_snap =
                        has_follow_up || (expanded.delegate_pass && expanded.max_skips > 0);
                    // Zero-Storage lightweight in-memory snapshot instead of full `controller_view`.
                    let post_snap = if need_post_snap {
                        self.runtime
                            .controller_lightweight_snapshot(
                                repository,
                                self.registry.secrets(),
                                proof,
                                view_req,
                            )
                            .ok()
                            .flatten()
                    } else {
                        None
                    };
                    if let Ok(mut map) = state_map.lock() {
                        let st = map.entry(seat.seat_id).or_default();
                        st.pending_mana_color = pending_color;
                        st.push_recent(action_summary);
                        if has_follow_up {
                            if let Some(post) = post_snap {
                                st.install_queue(
                                    expanded.follow_up,
                                    &post,
                                    if expanded.delegate_pass && expanded.max_skips > 0 {
                                        Some((expanded.wake, expanded.max_skips))
                                    } else {
                                        None
                                    },
                                );
                            } else {
                                st.clear_queue();
                            }
                            st.scheduler.revoke();
                        } else {
                            st.clear_queue();
                            if !expanded.delegate_pass || expanded.max_skips == 0 {
                                st.scheduler.revoke();
                            } else if let Some(post) = post_snap {
                                st.scheduler.record_model_acceptance(
                                    expanded.delegate_pass,
                                    expanded.wake,
                                    expanded.max_skips,
                                    &post,
                                );
                            } else {
                                st.scheduler.revoke();
                            }
                        }
                    }
                    return DriverStep::Progressed;
                }
                Ok(ApiResponse::Fail { data }) => {
                    let msg = data
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join("; ");
                    if let Some(lf) = langfuse {
                        lf.record_generation(AiGenerationRecord {
                            game_id: snapshot.basis.game_id,
                            seat_id: seat.seat_id,
                            tier: seat.ai_tier.as_str(),
                            model: response.model.clone(),
                            attempt,
                            boundary,
                            turn_number,
                            phase: phase.clone(),
                            latency_ms: response.latency_ms,
                            input_tokens: response.usage.input_tokens,
                            cached_input_tokens: response.usage.cached_input_tokens,
                            output_tokens: response.usage.output_tokens,
                            prompt: logged_prompt.unwrap_or_default(),
                            output_text: response.raw_json.clone(),
                            level: LangfuseLevel::Warning,
                            status_message: Some(format!("engine_rejected: {msg}")),
                            committed_action: Some(action_summary),
                            delegate_pass: Some(expanded.delegate_pass),
                        });
                    }
                    if msg.contains("stale") {
                        return DriverStep::Progressed;
                    }
                    tracing::warn!(
                        game = %snapshot.basis.game_id,
                        seat = %seat.seat_id,
                        attempt,
                        rejection = %msg,
                        "AI action rejected by native engine"
                    );
                    feedback = Some(diagnose_rejection(&plan, affordances, &codec, &msg));
                }
                Ok(ApiResponse::Error { .. }) | Err(_) => {
                    return DriverStep::WaitingForOther;
                }
            }
        }

        // An exhausted boundary cannot authorize a pass or a prompt reply.
        // Drop any previous delegation before re-reading the authoritative view.
        if let Ok(mut map) = state_map.lock() {
            let state = map.entry(seat.seat_id).or_default();
            state.scheduler.revoke();
            state.clear_queue();
            state.pending_mana_color = None;
        }
        if cooling_down {
            return DriverStep::QuotaCooldown;
        }
        tracing::error!(
            game = %snapshot.basis.game_id,
            seat = %seat.seat_id,
            tier = seat.ai_tier.as_str(),
            boundary,
            "AI decision unavailable; no command submitted"
        );
        DriverStep::ModelUnavailable
    }
}

#[derive(Default)]
struct SeatDriverState {
    scheduler: AiScheduler,
    recent: VecDeque<String>,
    pending_mana_color: Option<ManaColor>,
    follow_up: VecDeque<QueuedFollowUp>,
    queue_baseline: Option<StateSummary>,
    deferred_pass_grant: Option<(BTreeSet<WakeCondition>, u32)>,
}

impl SeatDriverState {
    fn clear_queue(&mut self) {
        self.follow_up.clear();
        self.queue_baseline = None;
        self.deferred_pass_grant = None;
    }

    fn install_queue(
        &mut self,
        steps: Vec<QueuedFollowUp>,
        post_snap: &PlayerSnapshot,
        deferred_grant: Option<(BTreeSet<WakeCondition>, u32)>,
    ) {
        self.follow_up = steps.into();
        self.queue_baseline = Some(StateSummary::from_snapshot(post_snap));
        self.deferred_pass_grant = deferred_grant;
    }

    fn update_queue_baseline(&mut self, post_snap: &PlayerSnapshot) {
        self.queue_baseline = Some(StateSummary::from_snapshot(post_snap));
    }

    /// Guardrail verifying that nothing unexpected changed between queued main-phase plays.
    fn queue_still_safe(&self, snapshot: &PlayerSnapshot) -> bool {
        if !snapshot.decisions.is_empty() || !snapshot.stack.is_empty() {
            return false;
        }
        let Some(base) = &self.queue_baseline else {
            return false;
        };
        let Some(turn) = &snapshot.turn else {
            return false;
        };
        if !turn.active_seat_ids.contains(&snapshot.viewer_seat_id)
            || !matches!(
                turn.phase,
                PlayerPhase::PrecombatMain | PlayerPhase::PostcombatMain
            )
        {
            return false;
        }
        let current = StateSummary::from_snapshot(snapshot);
        current.turn_number == base.turn_number
            && current.phase == base.phase
            && current.life_sig == base.life_sig
            && current.board_sig == base.board_sig
            && current.hand_sig == base.hand_sig
    }
}

fn pending_mana_color_command(
    snapshot: &PlayerSnapshot,
    desired: ManaColor,
) -> Option<PlayerCommand> {
    let decision = snapshot.decisions.first()?;
    if decision.kind != DecisionKind::ManaColor {
        return None;
    }
    let PlayerDomain::Options { options, .. } = &decision.domain else {
        return None;
    };
    let target = mana_color_name(desired);
    let opt = options.iter().find(|o| {
        let lower = o.label.to_ascii_lowercase();
        lower == target || (desired == ManaColor::Colourless && lower == "colorless")
    })?;
    Some(PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: snapshot.basis.clone(),
        action: PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::Option {
                option: opt.handle.clone(),
            },
        },
    })
}

impl SeatDriverState {
    fn push_recent(&mut self, summary: String) {
        if self.recent.len() >= MAX_OWN_RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back(summary);
    }
}

/// An idle private view during mulligans says nothing about later seats.
/// Stop on a changed revision, or after finding one actionable snapshot.
pub(super) fn first_acting_view<T>(
    views: impl Iterator<Item = Result<T, DriverStep>>,
    snapshot: impl Fn(&T) -> &PlayerSnapshot,
) -> Result<T, DriverStep> {
    for view in views {
        let view = view?;
        if seat_must_act(snapshot(&view)) {
            return Ok(view);
        }
    }
    Err(DriverStep::WaitingForOther)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DriverStep {
    Progressed,
    WaitingForOther,
    TransientFailure,
    ModelUnavailable,
    QuotaCooldown,
    Finished,
}

/// Returns true when the seat owning `snapshot` currently has a required decision
/// or holds priority.
pub fn seat_must_act(snapshot: &PlayerSnapshot) -> bool {
    if !snapshot.decisions.is_empty() {
        return true;
    }
    snapshot
        .turn
        .as_ref()
        .is_some_and(|t| t.priority_seat_ids.contains(&snapshot.viewer_seat_id))
}

fn summarize_action(action: &PlayerAction) -> String {
    match action {
        PlayerAction::Pass {} => "pass".to_owned(),
        PlayerAction::PlayLand { .. }
        | PlayerAction::PlayLandWithEntryColor { .. }
        | PlayerAction::PlayLandWithEntryReveal { .. } => "play-land".to_owned(),
        PlayerAction::ActivateMana { .. }
        | PlayerAction::ActivateManaWithCostObjects { .. }
        | PlayerAction::ActivateManaForPlayer { .. }
        | PlayerAction::ActivateManaWithPayment { .. }
        | PlayerAction::ActivateHybridMana { .. }
        | PlayerAction::ActivateManaWithBundle { .. } => "activate-mana".to_owned(),
        PlayerAction::CastUntargeted { .. } => "cast-untargeted".to_owned(),
        PlayerAction::CastTargeted { .. } => "cast-targeted".to_owned(),
        PlayerAction::CastWithResources { .. } => "cast-with-resources".to_owned(),
        PlayerAction::CastFaceDown { .. } => "cast-face-down".to_owned(),
        PlayerAction::TurnFaceUp { .. } => "turn-face-up".to_owned(),
        PlayerAction::Plot { .. } => "plot".to_owned(),
        PlayerAction::Foretell { .. } => "foretell".to_owned(),
        PlayerAction::Suspend { .. } => "suspend".to_owned(),
        PlayerAction::Cycle { .. } => "cycle".to_owned(),
        PlayerAction::Ninjutsu { .. } => "ninjutsu".to_owned(),
        PlayerAction::Transmute { .. } => "transmute".to_owned(),
        PlayerAction::RollPlanarDie {} => "roll-planar-die".to_owned(),
        PlayerAction::DiscardSpecialAction { .. } => "discard-special-action".to_owned(),
        PlayerAction::PayToIgnoreStatic { .. } => "pay-to-ignore-static".to_owned(),
        PlayerAction::RevealCompanion { .. } => "reveal-companion".to_owned(),
        PlayerAction::CompanionPutIntoHand { .. } => "companion-put-into-hand".to_owned(),
        PlayerAction::Augment { .. } => "augment".to_owned(),
        PlayerAction::ActivateAbility { .. }
        | PlayerAction::ActivateUntargetedAbility { .. }
        | PlayerAction::ActivateWithCreatures { .. }
        | PlayerAction::ActivateWithCostObjects { .. }
        | PlayerAction::ActivateEmblem { .. }
        | PlayerAction::ActivatePermanentTargets { .. }
        | PlayerAction::ActivateUntargetedX { .. }
        | PlayerAction::ActivateLoyaltyX { .. }
        | PlayerAction::ActivateModalAbility { .. } => "activate-ability".to_owned(),
        PlayerAction::Choose { .. } => "choose".to_owned(),
        #[cfg(debug_assertions)]
        PlayerAction::Developer { .. } => "developer".to_owned(),
        PlayerAction::Concede {} => "concede".to_owned(),
    }
}

fn summarize_plan(plan: &AiActionPlan) -> String {
    match plan {
        AiActionPlan::Single(cmd) => summarize_action(&cmd.action),
        AiActionPlan::CastBatch(cmds) => format!("cast-batch({} steps)", cmds.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_http::{Mock, Step};
    use serde_json::json;

    struct Exhausted;
    impl AiDecisionProvider for Exhausted {
        fn quota_exhausted(&self, tier: AiTier, _: Option<&str>) -> bool {
            tier == AiTier::Advanced
        }

        fn decide(
            &self,
            _: &AiModelRequest,
        ) -> Result<crate::ai_runtime::AiModelResponse, AiProviderError> {
            Err(AiProviderError::QuotaCooldown)
        }
    }

    #[test]
    fn cooldown_defers_only_new_bindings_on_the_exhausted_tier() {
        let mut binding: crate::ai_runtime::lifecycle::AiBindingWorkItem =
            serde_json::from_value(json!({
                "id": Uuid::new_v4(), "epoch":"1", "aiTier":"advanced",
                "desiredState":"running", "observedState":"pending", "hasPendingStops":false
            }))
            .unwrap();
        assert!(!binding.can_provision(&Exhausted));
        binding.ai_tier = AiTier::Normal;
        assert!(binding.can_provision(&Exhausted));
        binding.ai_tier = AiTier::Advanced;
        binding.match_seat_id = Some(Uuid::new_v4());
        assert!(binding.can_provision(&Exhausted));
    }

    #[test]
    fn limited_cooldown_backs_off_without_submitting_any_decisions() {
        let id = Uuid::new_v4();
        let draft = json!({
            "eventId": id, "participantId": id, "seatIndex": 0, "podIndex": 0,
            "aiTier": "advanced", "cardSource": "booster_draft", "packId": id,
            "packNumber": 1, "pickNumber": 1, "picksRequired": 1, "passDirection": "left",
            "pack": [{"itemId": id, "slotIndex": 0, "name":"A"},
                     {"itemId": Uuid::new_v4(), "slotIndex": 1, "name":"B"}]
        });
        let deck = json!({
            "eventId": id, "participantId": id, "seatIndex": 0, "cardSource": "sealed",
            "formatKey": "sealed", "minDeckSize": 40
        });
        let sideboard = json!({
            "decisionId": id, "matchId": id, "seatId": id, "afterGameId": id,
            "expectedRevision": "1", "sourceRevisionId": id, "formatKey": "sealed",
            "isLimited": true, "minDeckSize": 40
        });
        // Exercise each queue in isolation so a skipped or undecodable page fails the test.
        for (queue, item) in [draft, deck, sideboard].into_iter().enumerate() {
            let mock = Mock::new(
                ["draft", "deckbuild", "between_game"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let items = if i == queue { json!([item]) } else { json!([]) };
                        Step::json(
                            &format!("/rest/v1/rpc/read_native_ai_{name}_work"),
                            json!({"status":"success","data":{"items":items}}),
                        )
                    })
                    .collect(),
            );
            let backend = BackendClient::new(
                BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
                "ai-poll-test",
                Duration::from_secs(2),
            )
            .unwrap();
            let lifecycle = AiLifecycleClient::new(backend, "test".into());
            let poll = AiRuntimeService::reconcile_limited_and_sideboard(
                &Exhausted,
                &lifecycle,
                &watch::channel(false).1,
                PollCapacity::Both,
            );
            assert_eq!(poll, LimitedPoll::Unavailable);
            assert_eq!(
                poll.next_delay(1, Duration::from_millis(750), Duration::from_secs(5)),
                UNAVAILABLE_POLL
            );
            assert_eq!(mock.finish().len(), 3);
        }
    }

    #[test]
    fn limited_progress_requires_acceptance_and_survives_a_sibling_cooldown() {
        let mut poll = LimitedPoll::Idle;
        assert!(!poll.submitted(&json!({"status":"fail"})));
        assert_eq!(poll, LimitedPoll::Idle);
        assert!(poll.submitted(&json!({"status":"success"})));
        assert!(
            poll.decision::<()>(
                Err(AiProviderError::QuotaCooldown),
                Uuid::nil(),
                AiTier::Advanced,
                "draft"
            )
            .is_none()
        );
        assert_eq!(poll, LimitedPoll::Progressed);
        assert_eq!(
            poll.next_delay(0, Duration::from_millis(750), Duration::from_secs(5)),
            Duration::from_secs(1)
        );
    }

    struct Offline;

    impl AiDecisionProvider for Offline {
        fn ready_for_new_seats(&self) -> bool {
            false
        }

        fn quota_exhausted(&self, _: AiTier, _: Option<&str>) -> bool {
            true
        }

        fn decide(
            &self,
            _: &AiModelRequest,
        ) -> Result<crate::ai_runtime::AiModelResponse, AiProviderError> {
            panic!("unavailable tier received a decision")
        }
    }

    #[test]
    fn normal_limited_work_progresses_without_a_binding_grant_during_advanced_cooldown() {
        use crate::ai_runtime::provider::{
            AiProviderKind, HybridTierProvider, StaticScriptedProvider,
        };
        let id = Uuid::new_v4();
        let provider = HybridTierProvider::new(
            AiProviderKind::ChatGpt,
            Arc::new(StaticScriptedProvider::new(vec![
                json!({"pickItemIds":[id],"burnItemId":null}).to_string(),
                json!({"mainboard":[],"sideboard":[],"basics":{"Island":40,"Plains":0,"Mountain":0,"Swamp":0,"Forest":0}}).to_string(),
                json!({"keepDeck":true}).to_string(),
            ], String::new())),
            AiProviderKind::Antigravity,
            Arc::new(Offline),
            AiTierCatalog::default(),
        );
        assert!(!provider.ready_for_new_seats());
        let capacity = PollCapacity::of(&provider);
        assert_eq!(capacity, PollCapacity::One(AiTier::Normal));
        let draft = json!({
            "eventId":id,"participantId":id,"seatIndex":0,"podIndex":0,
            "aiTier":"normal","cardSource":"booster_draft","packId":id,
            "packNumber":1,"pickNumber":1,"picksRequired":1,"passDirection":"left",
            "pack":[{"itemId":id,"slotIndex":0,"name":"A"},
                    {"itemId":Uuid::new_v4(),"slotIndex":1,"name":"B"}]
        });
        let mut unavailable = draft.clone();
        unavailable["aiTier"] = json!("advanced");
        // Even an automatic final pick belongs to the other tier.
        unavailable["pack"].as_array_mut().unwrap().pop();
        let deck = json!({"eventId":id,"participantId":id,"seatIndex":0,
            "aiTier":"normal","cardSource":"sealed","formatKey":"sealed","minDeckSize":40});
        let sideboard = json!({"decisionId":id,"matchId":id,"seatId":id,"afterGameId":id,
            "expectedRevision":"1","sourceRevisionId":id,"formatKey":"sealed",
            "aiTier":"normal","isLimited":true,"minDeckSize":40});
        let read = |queue: &str, items: serde_json::Value| {
            Step::json(
                &format!("/rest/v1/rpc/read_native_ai_{queue}_work"),
                json!({"status":"success","data":{"items":items}}),
            )
        };
        let submit = |name: &str| {
            Step::json(
                &format!("/rest/v1/rpc/submit_native_ai_{name}"),
                json!({"status":"success"}),
            )
        };
        let mock = Mock::new(vec![
            Step::json("/rest/v1/rpc/claim_supervisor_lease", json!(true)),
            read("draft", json!([unavailable, draft])),
            submit("draft_pick"),
            read("deckbuild", json!([deck])),
            submit("limited_deck"),
            read("between_game", json!([sideboard])),
            submit("between_game_reply"),
        ]);
        let backend = BackendClient::new(
            BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
            "ai-poll-test",
            Duration::from_secs(2),
        )
        .unwrap();
        let leases = AiPollLeases::new();
        let lifecycle = AiLifecycleClient::new(backend.clone(), "test".into());
        let shutdown = watch::channel(false).1;
        assert_eq!(
            leases.poll_limited(&provider, &backend, &lifecycle, &shutdown),
            LimitedPoll::Progressed
        );
        assert_eq!(
            leases.poll_limited(&Offline, &backend, &lifecycle, &shutdown),
            LimitedPoll::Idle
        );
        let requests = mock.finish();
        assert_eq!(requests.len(), 7);
        let claim: serde_json::Value = serde_json::from_slice(&requests[0].2).unwrap();
        assert_eq!(claim["p_domain"], "ai_limited_normal");
    }

    fn poll_backend(mock: &Mock) -> BackendClient {
        BackendClient::new(
            BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
            "ai-poll-test",
            Duration::from_secs(2),
        )
        .unwrap()
    }

    fn claimed_domains(mock: Mock) -> Vec<String> {
        mock.finish()
            .iter()
            .filter_map(|request| {
                let body: serde_json::Value = serde_json::from_slice(&request.2).unwrap();
                body["p_domain"].as_str().map(str::to_owned)
            })
            .collect()
    }

    #[test]
    fn stalled_limited_loop_can_fail_over_while_binding_keeps_its_grant() {
        let claim = "/rest/v1/rpc/claim_supervisor_lease";
        let mock = Mock::new(vec![
            Step::json(claim, json!(true)),
            Step::json(claim, json!(true)),
            Step::json(claim, json!(false)),
            // The peer can take the expired Limited lease without the binding lease.
            Step::json(claim, json!(true)),
        ]);
        let backend = poll_backend(&mock);
        let primary = AiPollLeases::new();
        let peer = AiPollLeases::new();
        let normal = PollCapacity::of(&Exhausted);
        assert_eq!(primary.binding.claim(normal, &backend), normal);
        assert_eq!(primary.limited.claim(normal, &backend), normal);
        assert_eq!(peer.binding.claim(normal, &backend), PollCapacity::Neither);
        assert_eq!(peer.limited.claim(normal, &backend), normal);
        assert_eq!(primary.binding.claim(normal, &backend), normal);
        assert_eq!(
            claimed_domains(mock),
            [
                "ai_binding_normal",
                "ai_limited_normal",
                "ai_binding_normal",
                "ai_limited_normal"
            ]
        );
    }

    #[test]
    fn complementary_workers_claim_their_own_binding_and_limited_tiers() {
        use crate::ai_runtime::provider::{
            AiProviderKind, HybridTierProvider, StaticScriptedProvider,
        };
        let advanced = HybridTierProvider::new(
            AiProviderKind::ChatGpt,
            Arc::new(Offline),
            AiProviderKind::Antigravity,
            Arc::new(StaticScriptedProvider::new(
                vec![],
                json!({"keepDeck":true}).to_string(),
            )),
            AiTierCatalog::default(),
        );
        let id = Uuid::new_v4();
        let empty = json!({"status":"success","data":{"items":[]}});
        let claim = "/rest/v1/rpc/claim_supervisor_lease";
        let mock = Mock::new(vec![
            Step::json(claim, json!(true)),
            Step::json(claim, json!(true)),
            Step::json(claim, json!(true)),
            Step::json(claim, json!(true)),
            Step::json("/rest/v1/rpc/read_native_ai_draft_work", empty.clone()),
            Step::json("/rest/v1/rpc/read_native_ai_deckbuild_work", empty),
            Step::json(
                "/rest/v1/rpc/read_native_ai_between_game_work",
                json!({"status":"success","data":{"items":[{
                    "decisionId":id,"matchId":id,"seatId":id,"afterGameId":id,
                    "expectedRevision":"1","sourceRevisionId":id,"formatKey":"sealed",
                    "aiTier":"advanced","isLimited":true,"minDeckSize":40
                }]}}),
            ),
            Step::json(
                "/rest/v1/rpc/submit_native_ai_between_game_reply",
                json!({"status":"success"}),
            ),
        ]);
        let backend = poll_backend(&mock);
        let lifecycle = AiLifecycleClient::new(backend.clone(), "test".into());
        let a = AiPollLeases::new();
        let b = AiPollLeases::new();
        let normal = PollCapacity::of(&Exhausted);
        let other = PollCapacity::of(&advanced);
        assert_eq!(normal, PollCapacity::One(AiTier::Normal));
        assert_eq!(other, PollCapacity::One(AiTier::Advanced));
        assert_eq!(a.binding.claim(normal, &backend), normal);
        assert_eq!(b.binding.claim(other, &backend), other);
        assert_eq!(a.limited.claim(normal, &backend), normal);
        let shutdown = watch::channel(false).1;
        assert_eq!(
            b.poll_limited(&advanced, &backend, &lifecycle, &shutdown),
            LimitedPoll::Progressed
        );
        assert_eq!(
            b.poll_limited(&Offline, &backend, &lifecycle, &shutdown),
            LimitedPoll::Idle
        );
        assert_eq!(
            claimed_domains(mock),
            [
                "ai_binding_normal",
                "ai_binding_advanced",
                "ai_limited_normal",
                "ai_limited_advanced"
            ]
        );
    }

    #[test]
    fn fully_capable_worker_processes_only_the_tier_it_won() {
        let claim = "/rest/v1/rpc/claim_supervisor_lease";
        let mock = Mock::new(vec![
            Step::json(claim, json!(false)),
            Step::json(claim, json!(true)),
            Step::json(claim, json!(true)),
            Step::json(claim, json!(false)),
        ]);
        let backend = poll_backend(&mock);
        let polls = AiPollLeases::new();
        assert_eq!(
            polls.binding.claim(PollCapacity::Both, &backend),
            PollCapacity::One(AiTier::Advanced)
        );
        assert_eq!(
            polls.limited.claim(PollCapacity::Both, &backend),
            PollCapacity::One(AiTier::Normal)
        );
        assert_eq!(
            polls.limited.claim(PollCapacity::Neither, &backend),
            PollCapacity::Neither
        );
        assert_eq!(
            claimed_domains(mock),
            [
                "ai_binding_normal",
                "ai_binding_advanced",
                "ai_limited_normal",
                "ai_limited_advanced"
            ]
        );
    }

    #[test]
    fn follower_renews_drivers_and_periodically_recovers_quarantined_work() {
        let start = Instant::now();
        let next = Mutex::default();
        let id = Uuid::new_v4();
        let tick = |seconds, games: Vec<Uuid>| {
            driver_poll_scope(false, &next, start + Duration::from_secs(seconds), || games)
        };
        assert_eq!(tick(0, vec![]), None);
        assert_eq!(tick(1, vec![]), Some(vec![]));
        assert_eq!(tick(1, vec![id]), Some(vec![id]));
        assert_eq!(tick(10, vec![]), None);
        assert_eq!(
            PollCapacity::of(&Exhausted),
            PollCapacity::One(AiTier::Normal)
        );
    }

    #[test]
    fn slow_discovery_and_late_model_results_cannot_revive_a_lost_driver() {
        let start = Instant::now();
        let deadline = start + LOCAL_DRIVER_WINDOW;
        let context = Uuid::new_v4();
        let game = ActiveAiGameRow {
            id: Uuid::new_v4(),
            match_id: Uuid::new_v4(),
            game_state: "active".into(),
            accepted_revision: 1u64.into(),
            context_id: Some(context),
            ai_seats: vec![],
        };
        let mut lease = DriverLease {
            game: game.clone(),
            valid_until: deadline,
        };
        assert!(lease.current(context, start));
        assert!(!lease.current(Uuid::new_v4(), start));
        assert!(!lease.renew(&game, start, start));
        let next = deadline + Duration::from_secs(5);
        assert!(lease.renew(&game, start + Duration::from_secs(5), next));
        assert!(lease.current(context, deadline));
        assert!(!lease.current(context, next));
        assert!(!lease.renew(&game, next, next + LOCAL_DRIVER_WINDOW));
    }
}
