//! Production overload, capacity, and game-state anomaly monitoring with structured
//! diagnostic logging and deduplicated Spellwake Resend email alerts.
//!
//! Tracks live process memory pressure (`/proc/meminfo` + `/proc/self/status` on Linux),
//! HTTP 5xx/503/429 spikes, slow requests, concurrency permit saturation, and RAM-authoritative
//! live-game flush / state anomalies. Sustains zero per-request heap allocation on the hot path.

use crate::{
    alerts::{
        AlertDispatcherConfig, AlertSeverity, build_system_overload_alert, dispatch_email_alert,
        sanitize_public_error_summary,
    },
    backend::{BackendClient, BackendConfig},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

const WATCHDOG_INTERVAL: Duration = Duration::from_secs(15);
const PERIODIC_TTL_PURGE_INTERVAL: Duration = Duration::from_secs(300);
const MEMORY_RELIEF_COOLDOWN: Duration = Duration::from_secs(60);
const DEFAULT_ALERT_COOLDOWN_SECS: u64 = 900;
const MAX_RECENT_ANOMALIES: usize = 16;
const SLOW_REQUEST_THRESHOLD_MS: u64 = 2_500;

const MEM_WARN_PCT: u64 = 78;
const MEM_CRIT_PCT: u64 = 88;
const CONCURRENCY_WARN_PCT: u64 = 80;
const CONCURRENCY_CRIT_PCT: u64 = 92;
const WINDOW_5XX_WARN: u64 = 15;
const WINDOW_503_WARN: u64 = 10;
const WINDOW_PERMIT_TIMEOUT_WARN: u64 = 5;
const WINDOW_SLOW_REQUESTS_WARN: u64 = 25;
const WINDOW_RAM_FLUSH_FAIL_WARN: u64 = 3;
const PENDING_RAM_STEPS_WARN: usize = 5_000;

struct TelemetryState {
    http_total: AtomicU64,
    http_5xx: AtomicU64,
    http_503: AtomicU64,
    http_429: AtomicU64,
    http_slow: AtomicU64,
    permit_timeouts: AtomicU64,
    ram_flush_failures: AtomicU64,
    game_state_errors: AtomicU64,
    recent_anomalies: Mutex<VecDeque<String>>,
}

impl TelemetryState {
    fn new() -> Self {
        Self {
            http_total: AtomicU64::new(0),
            http_5xx: AtomicU64::new(0),
            http_503: AtomicU64::new(0),
            http_429: AtomicU64::new(0),
            http_slow: AtomicU64::new(0),
            permit_timeouts: AtomicU64::new(0),
            ram_flush_failures: AtomicU64::new(0),
            game_state_errors: AtomicU64::new(0),
            recent_anomalies: Mutex::new(VecDeque::with_capacity(MAX_RECENT_ANOMALIES)),
        }
    }

    fn push_anomaly(&self, entry: String) {
        if let Ok(mut guard) = self.recent_anomalies.lock() {
            if guard.len() >= MAX_RECENT_ANOMALIES {
                guard.pop_front();
            }
            guard.push_back(entry);
        }
    }

    fn drain_window(&self) -> WindowSnapshot {
        let anomalies = self
            .recent_anomalies
            .lock()
            .map(|mut guard| guard.drain(..).collect::<Vec<_>>())
            .unwrap_or_default();
        WindowSnapshot {
            http_total: self.http_total.swap(0, Ordering::Relaxed),
            http_5xx: self.http_5xx.swap(0, Ordering::Relaxed),
            http_503: self.http_503.swap(0, Ordering::Relaxed),
            http_429: self.http_429.swap(0, Ordering::Relaxed),
            http_slow: self.http_slow.swap(0, Ordering::Relaxed),
            permit_timeouts: self.permit_timeouts.swap(0, Ordering::Relaxed),
            ram_flush_failures: self.ram_flush_failures.swap(0, Ordering::Relaxed),
            game_state_errors: self.game_state_errors.swap(0, Ordering::Relaxed),
            recent_anomalies: anomalies,
        }
    }
}

fn global_telemetry() -> &'static TelemetryState {
    static STATE: OnceLock<TelemetryState> = OnceLock::new();
    STATE.get_or_init(TelemetryState::new)
}

fn is_expected_long_running_internal_route(path: &str) -> bool {
    path == "/v1/internal/reconcile" || path == "/v1/internal/ops-health"
}

/// Record one completed HTTP request for overload telemetry.
pub fn record_http_outcome(method: &str, path: &str, status: u16, latency_ms: u64) {
    let t = global_telemetry();
    t.http_total.fetch_add(1, Ordering::Relaxed);
    if status == 429 {
        t.http_429.fetch_add(1, Ordering::Relaxed);
    } else if status == 503 {
        t.http_503.fetch_add(1, Ordering::Relaxed);
        t.http_5xx.fetch_add(1, Ordering::Relaxed);
        t.push_anomaly(format!("HTTP 503 {method} {path} ({latency_ms}ms)"));
    } else if status >= 500 {
        t.http_5xx.fetch_add(1, Ordering::Relaxed);
        t.push_anomaly(format!("HTTP {status} {method} {path} ({latency_ms}ms)"));
    }
    if latency_ms >= SLOW_REQUEST_THRESHOLD_MS
        && !(status < 500 && is_expected_long_running_internal_route(path))
    {
        t.http_slow.fetch_add(1, Ordering::Relaxed);
        if status < 500 {
            t.push_anomaly(format!("SLOW {status} {method} {path} ({latency_ms}ms)"));
        }
    }
}

/// Record a concurrency permit wait timeout (`blocking_value` saturation).
pub fn record_permit_timeout() {
    let t = global_telemetry();
    t.permit_timeouts.fetch_add(1, Ordering::Relaxed);
    t.push_anomaly("blocking concurrency permit timeout (queue saturated)".to_owned());
}

/// Record a RAM live-game background or terminal flush failure.
pub fn record_ram_flush_failure(game_id: Uuid, pending_steps: usize, failures: u8, reason: &str) {
    let t = global_telemetry();
    t.ram_flush_failures.fetch_add(1, Ordering::Relaxed);
    let safe_reason = sanitize_public_error_summary(reason);
    t.push_anomaly(format!(
        "ram-flush-fail game={game_id} pending={pending_steps} failures={failures} reason={safe_reason}"
    ));
}

/// Record a game-state or native-runtime anomaly.
pub fn record_game_state_error(game_id: Uuid, route: &str, reason: &str) {
    let t = global_telemetry();
    t.game_state_errors.fetch_add(1, Ordering::Relaxed);
    let safe_reason = sanitize_public_error_summary(reason);
    t.push_anomaly(format!(
        "game-state-err game={game_id} route={route} reason={safe_reason}"
    ));
}

#[derive(Debug, Clone, Default)]
struct WindowSnapshot {
    http_total: u64,
    http_5xx: u64,
    http_503: u64,
    http_429: u64,
    http_slow: u64,
    permit_timeouts: u64,
    ram_flush_failures: u64,
    game_state_errors: u64,
    recent_anomalies: Vec<String>,
}

/// Live process & host memory reading (Linux `/proc`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemorySample {
    pub rss_mib: u64,
    pub mem_total_mib: u64,
    pub mem_available_mib: u64,
    pub mem_used_pct: u64,
}

/// Parse `/proc/meminfo` and `/proc/self/status` contents into a [`MemorySample`].
#[must_use]
pub fn parse_proc_memory(meminfo: &str, status: &str) -> Option<MemorySample> {
    let parse_kb = |src: &str, key: &str| -> Option<u64> {
        src.lines().find_map(|line| {
            let rest = line.strip_prefix(key)?;
            rest.split_whitespace().next()?.parse::<u64>().ok()
        })
    };
    let total_kb = parse_kb(meminfo, "MemTotal:")?;
    let avail_kb = parse_kb(meminfo, "MemAvailable:")?;
    let rss_kb = parse_kb(status, "VmRSS:").unwrap_or(0);
    if total_kb == 0 {
        return None;
    }
    let used_kb = total_kb.saturating_sub(avail_kb);
    let mem_used_pct = used_kb.saturating_mul(100) / total_kb;
    Some(MemorySample {
        rss_mib: rss_kb / 1024,
        mem_total_mib: total_kb / 1024,
        mem_available_mib: avail_kb / 1024,
        mem_used_pct,
    })
}

fn read_linux_memory_sample() -> Option<MemorySample> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    parse_proc_memory(&meminfo, &status)
}

/// Live API capacity snapshot supplied to the overload watchdog.
#[derive(Debug, Clone, Copy, Default)]
pub struct CapacitySnapshot {
    pub active_requests: usize,
    pub max_requests: usize,
    pub active_streams: usize,
    pub max_streams: usize,
    pub active_ram_games: usize,
    pub pending_ram_steps: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OverloadCondition {
    category: &'static str,
    severity: AlertSeverity,
    headline: String,
    immediate: bool,
}

fn evaluate_overload(
    mem: Option<MemorySample>,
    cap: CapacitySnapshot,
    win: &WindowSnapshot,
) -> Vec<OverloadCondition> {
    let mut out = Vec::new();
    if let Some(m) = mem {
        if m.mem_used_pct >= MEM_CRIT_PCT {
            out.push(OverloadCondition {
                category: "memory-pressure",
                severity: AlertSeverity::Critical,
                headline: format!(
                    "CRITICAL memory pressure: {}% used (RSS {} MiB, {} MiB / {} MiB free)",
                    m.mem_used_pct, m.rss_mib, m.mem_available_mib, m.mem_total_mib
                ),
                immediate: true,
            });
        } else if m.mem_used_pct >= MEM_WARN_PCT {
            out.push(OverloadCondition {
                category: "memory-pressure",
                severity: AlertSeverity::Warning,
                headline: format!(
                    "High memory pressure: {}% used (RSS {} MiB, {} MiB / {} MiB free)",
                    m.mem_used_pct, m.rss_mib, m.mem_available_mib, m.mem_total_mib
                ),
                immediate: false,
            });
        }
    }

    let req_pct = if cap.max_requests > 0 {
        (cap.active_requests as u64).saturating_mul(100) / (cap.max_requests as u64)
    } else {
        0
    };
    let stream_pct = if cap.max_streams > 0 {
        (cap.active_streams as u64).saturating_mul(100) / (cap.max_streams as u64)
    } else {
        0
    };
    if req_pct >= CONCURRENCY_CRIT_PCT
        || stream_pct >= CONCURRENCY_CRIT_PCT
        || win.permit_timeouts >= WINDOW_PERMIT_TIMEOUT_WARN
    {
        out.push(OverloadCondition {
            category: "concurrency-saturation",
            severity: AlertSeverity::Critical,
            headline: format!(
                "API concurrency saturated: requests {}/{} ({req_pct}%), streams {}/{} ({stream_pct}%), permit timeouts {}",
                cap.active_requests,
                cap.max_requests,
                cap.active_streams,
                cap.max_streams,
                win.permit_timeouts
            ),
            immediate: win.permit_timeouts >= WINDOW_PERMIT_TIMEOUT_WARN,
        });
    } else if req_pct >= CONCURRENCY_WARN_PCT || stream_pct >= CONCURRENCY_WARN_PCT {
        out.push(OverloadCondition {
            category: "concurrency-saturation",
            severity: AlertSeverity::Warning,
            headline: format!(
                "High API concurrency: requests {}/{} ({req_pct}%), streams {}/{} ({stream_pct}%)",
                cap.active_requests, cap.max_requests, cap.active_streams, cap.max_streams
            ),
            immediate: false,
        });
    }

    if win.http_503 >= WINDOW_503_WARN || win.http_5xx >= WINDOW_5XX_WARN {
        out.push(OverloadCondition {
            category: "http-5xx-spike",
            severity: AlertSeverity::Critical,
            headline: format!(
                "Elevated server errors: {} 5xx ({} 503 unavailable) in 15s window across {} requests",
                win.http_5xx, win.http_503, win.http_total
            ),
            immediate: true,
        });
    } else if win.http_slow >= WINDOW_SLOW_REQUESTS_WARN {
        out.push(OverloadCondition {
            category: "latency-degradation",
            severity: AlertSeverity::Warning,
            headline: format!(
                "Sustained slow responses: {} requests >= {SLOW_REQUEST_THRESHOLD_MS}ms in 15s window",
                win.http_slow
            ),
            immediate: false,
        });
    }

    if win.ram_flush_failures >= WINDOW_RAM_FLUSH_FAIL_WARN
        || cap.pending_ram_steps >= PENDING_RAM_STEPS_WARN
    {
        out.push(OverloadCondition {
            category: "game-state-flush",
            severity: AlertSeverity::Critical,
            headline: format!(
                "Live game-state flush anomaly: {} flush failures in 15s, {} active RAM games, {} pending steps",
                win.ram_flush_failures, cap.active_ram_games, cap.pending_ram_steps
            ),
            immediate: win.ram_flush_failures >= WINDOW_RAM_FLUSH_FAIL_WARN,
        });
    }

    out
}

/// Handle spawned alongside the HTTP server to monitor live health and dispatch
/// deduplicated Resend overload alerts when sustained saturation or anomalies occur.
pub struct OverloadWatchdog {
    sampler: Arc<dyn Fn() -> CapacitySnapshot + Send + Sync>,
    memory_relief: Option<Arc<dyn Fn(bool) + Send + Sync>>,
    backend: Option<BackendConfig>,
    machine_id: String,
    region: String,
    cooldown: Duration,
    alerts_disabled: bool,
}

impl OverloadWatchdog {
    /// Construct a new watchdog reading Fly machine metadata and cooldown config from env.
    #[must_use]
    pub fn new(sampler: Arc<dyn Fn() -> CapacitySnapshot + Send + Sync>) -> Self {
        let machine_id = std::env::var("FLY_MACHINE_ID")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "local".to_owned());
        let region = std::env::var("FLY_REGION")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "local".to_owned());
        let cooldown_secs = std::env::var("SPELLWAKE_OVERLOAD_ALERT_COOLDOWN_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(DEFAULT_ALERT_COOLDOWN_SECS)
            .max(60);
        let alerts_disabled = std::env::var("SPELLWAKE_DISABLE_OVERLOAD_ALERTS")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE"));
        Self {
            sampler,
            memory_relief: None,
            backend: None,
            machine_id,
            region,
            cooldown: Duration::from_secs(cooldown_secs),
            alerts_disabled,
        }
    }

    /// Attach a cache-relief callback invoked with `aggressive = false` on periodic
    /// maintenance ticks (expired TTL purge) and `aggressive = true` when memory
    /// crosses `MEM_WARN_PCT` (full shedding of evictable caches).
    #[must_use]
    pub fn with_memory_relief(mut self, relief: Arc<dyn Fn(bool) + Send + Sync>) -> Self {
        self.memory_relief = Some(relief);
        self
    }

    /// Attach a Supabase backend config so fired overload alerts are persisted to
    /// `app.automation_alert_log` and visible in `app.read_ops_log_feed`.
    #[must_use]
    pub fn with_backend(mut self, backend: Option<BackendConfig>) -> Self {
        self.backend = backend;
        self
    }

    /// Run the periodic 15-second overload watchdog until `shutdown_rx` signals `true`.
    pub async fn run(self, mut shutdown_rx: tokio::sync::watch::Receiver<bool>) {
        let mut ticker = tokio::time::interval(WATCHDOG_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut consecutive_hits: HashMap<&'static str, u32> = HashMap::new();
        let mut last_sent: HashMap<&'static str, Instant> = HashMap::new();
        let mut last_ttl_purge = Instant::now();
        let mut last_aggressive_relief: Option<Instant> = None;
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    let mut mem = read_linux_memory_sample();
                    if let Some(relief) = &self.memory_relief {
                        let now = Instant::now();
                        if mem.is_some_and(|m| m.mem_used_pct >= MEM_WARN_PCT)
                            && last_aggressive_relief
                                .is_none_or(|prev| now.saturating_duration_since(prev) >= MEMORY_RELIEF_COOLDOWN)
                        {
                            last_aggressive_relief = Some(now);
                            last_ttl_purge = now;
                            let before_rss = mem.map_or(0, |m| m.rss_mib);
                            let before_pct = mem.map_or(0, |m| m.mem_used_pct);
                            relief(true);
                            mem = read_linux_memory_sample();
                            tracing::info!(
                                fly.machine_id = %self.machine_id,
                                mem.before_rss_mib = before_rss,
                                mem.before_used_pct = before_pct,
                                mem.after_rss_mib = mem.map_or(0, |m| m.rss_mib),
                                mem.after_used_pct = mem.map_or(0, |m| m.mem_used_pct),
                                "shed evictable in-process caches under memory pressure"
                            );
                        } else if now.saturating_duration_since(last_ttl_purge) >= PERIODIC_TTL_PURGE_INTERVAL {
                            last_ttl_purge = now;
                            relief(false);
                        }
                    }
                    let cap = (self.sampler)();
                    let win = global_telemetry().drain_window();
                    let triggered = evaluate_overload(mem, cap, &win);
                    let active_cats: std::collections::HashSet<&'static str> =
                        triggered.iter().map(|c| c.category).collect();
                    consecutive_hits.retain(|k, _| active_cats.contains(k));

                    if triggered.is_empty() {
                        continue;
                    }

                    let now = Instant::now();
                    for cond in triggered {
                        let streak = consecutive_hits.entry(cond.category).or_insert(0);
                        *streak = streak.saturating_add(1);
                        let should_log_error = cond.immediate || *streak >= 2;
                        let rss_mib = mem.map_or(0, |m| m.rss_mib);
                        let mem_avail_mib = mem.map_or(0, |m| m.mem_available_mib);
                        let mem_used_pct = mem.map_or(0, |m| m.mem_used_pct);

                        if should_log_error {
                            tracing::error!(
                                overload.category = cond.category,
                                overload.streak = *streak,
                                fly.machine_id = %self.machine_id,
                                fly.region = %self.region,
                                mem.rss_mib = rss_mib,
                                mem.available_mib = mem_avail_mib,
                                mem.used_pct = mem_used_pct,
                                api.active_requests = cap.active_requests,
                                api.max_requests = cap.max_requests,
                                api.active_streams = cap.active_streams,
                                api.max_streams = cap.max_streams,
                                ram.active_games = cap.active_ram_games,
                                ram.pending_steps = cap.pending_ram_steps,
                                window.http_total = win.http_total,
                                window.http_5xx = win.http_5xx,
                                window.http_503 = win.http_503,
                                window.http_429 = win.http_429,
                                window.http_slow = win.http_slow,
                                window.permit_timeouts = win.permit_timeouts,
                                window.ram_flush_failures = win.ram_flush_failures,
                                window.game_state_errors = win.game_state_errors,
                                recent_anomalies = ?win.recent_anomalies,
                                "production overload condition detected: {}",
                                cond.headline
                            );
                        } else {
                            tracing::warn!(
                                overload.category = cond.category,
                                overload.streak = *streak,
                                fly.machine_id = %self.machine_id,
                                mem.rss_mib = rss_mib,
                                mem.used_pct = mem_used_pct,
                                "transient overload warning: {}",
                                cond.headline
                            );
                            continue;
                        }

                        if self.alerts_disabled {
                            continue;
                        }
                        let cooled_down = last_sent
                            .get(cond.category)
                            .is_none_or(|prev| now.saturating_duration_since(*prev) >= self.cooldown);
                        if !cooled_down {
                            continue;
                        }
                        let alert_cfg = AlertDispatcherConfig::from_env();
                        if !alert_cfg.resend_configured() && self.backend.is_none() {
                            continue;
                        }
                        last_sent.insert(cond.category, now);

                        let mut diag = format!(
                            "- **Process RSS:** `{rss_mib} MiB` (`{mem_used_pct}%` host RAM used, `{mem_avail_mib} MiB` free)\n\
                             - **HTTP concurrency:** `{}/{}` active requests, `{}/{}` active SSE streams\n\
                             - **RAM live matches:** `{}` active games, `{}` pending flush steps\n\
                             - **15s window:** `{}` total reqs, `{}` 5xx (`{}` 503), `{}` 429 rate-limited, `{}` slow (>={}ms), `{}` permit timeouts\n\
                             - **Game-state anomalies (15s):** `{}` RAM flush failures, `{}` state errors\n",
                            cap.active_requests,
                            cap.max_requests,
                            cap.active_streams,
                            cap.max_streams,
                            cap.active_ram_games,
                            cap.pending_ram_steps,
                            win.http_total,
                            win.http_5xx,
                            win.http_503,
                            win.http_429,
                            win.http_slow,
                            SLOW_REQUEST_THRESHOLD_MS,
                            win.permit_timeouts,
                            win.ram_flush_failures,
                            win.game_state_errors
                        );
                        let sanitized_anomalies: Vec<String> = win
                            .recent_anomalies
                            .iter()
                            .map(|item| sanitize_public_error_summary(item))
                            .collect();
                        if !sanitized_anomalies.is_empty() {
                            diag.push_str("\n### Recent Anomalies\n");
                            for item in &sanitized_anomalies {
                                diag.push_str("- `");
                                diag.push_str(item);
                                diag.push_str("`\n");
                            }
                        }
                        let bucket_key = chrono::Utc::now().format("%Y-%m-%dT%H:%M").to_string();
                        let alert = build_system_overload_alert(
                            cond.category,
                            cond.severity,
                            &self.machine_id,
                            &self.region,
                            &bucket_key,
                            &cond.headline,
                            &diag,
                        );
                        let severity_str = match cond.severity {
                            AlertSeverity::Critical => "critical",
                            AlertSeverity::Warning => "warning",
                            AlertSeverity::Info => "info",
                        };
                        let details = serde_json::json!({
                            "summary": alert.summary,
                            "category": cond.category,
                            "machineId": self.machine_id,
                            "region": self.region,
                            "rssMib": rss_mib,
                            "memUsedPct": mem_used_pct,
                            "memAvailableMib": mem_avail_mib,
                            "activeRequests": cap.active_requests,
                            "maxRequests": cap.max_requests,
                            "activeStreams": cap.active_streams,
                            "maxStreams": cap.max_streams,
                            "activeRamGames": cap.active_ram_games,
                            "pendingRamSteps": cap.pending_ram_steps,
                            "httpTotal": win.http_total,
                            "http5xx": win.http_5xx,
                            "http503": win.http_503,
                            "http429": win.http_429,
                            "httpSlow": win.http_slow,
                            "permitTimeouts": win.permit_timeouts,
                            "ramFlushFailures": win.ram_flush_failures,
                            "gameStateErrors": win.game_state_errors,
                            "recentAnomalies": sanitized_anomalies,
                        });
                        let category = cond.category;
                        let machine_id = self.machine_id.clone();
                        let backend_cfg = self.backend.clone();
                        tokio::task::spawn_blocking(move || {
                            let resend_email_id = if alert_cfg.resend_configured() {
                                match dispatch_email_alert(&alert_cfg, &alert) {
                                    Ok(Some(email_id)) => {
                                        tracing::info!(
                                            overload.category = category,
                                            fly.machine_id = %machine_id,
                                            resend_email_id = %email_id,
                                            "dispatched Spellwake overload alert email"
                                        );
                                        Some(email_id)
                                    }
                                    Ok(None) => None,
                                    Err(err) => {
                                        tracing::warn!(
                                            overload.category = category,
                                            fly.machine_id = %machine_id,
                                            error = %err,
                                            "failed to dispatch Spellwake overload alert email"
                                        );
                                        None
                                    }
                                }
                            } else {
                                None
                            };
                            if let Some(cfg) = backend_cfg
                                && let Ok(client) = BackendClient::new(
                                    cfg,
                                    "spellwake-overload-monitor",
                                    Duration::from_secs(10),
                                )
                                && let Err(err) = client.rpc::<bool>(
                                    "record_automation_alert",
                                    &serde_json::json!({
                                        "p_fingerprint": alert.fingerprint,
                                        "p_alert_kind": "system_overload",
                                        "p_severity": severity_str,
                                        "p_title": alert.title,
                                        "p_details": details,
                                        "p_github_issue_number": serde_json::Value::Null,
                                        "p_resend_email_id": resend_email_id,
                                    }),
                                )
                            {
                                tracing::warn!(
                                    overload.category = category,
                                    fly.machine_id = %machine_id,
                                    error = %err,
                                    "failed to persist Spellwake overload alert to automation_alert_log"
                                );
                            }
                        });
                    }
                }
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_proc_memory_accurately() {
        let meminfo = "MemTotal:       16384000 kB\nMemFree:          512000 kB\nMemAvailable:    1638400 kB\n";
        let status = "Name:\tapplication_api\nVmRSS:\t 12288000 kB\n";
        let sample = parse_proc_memory(meminfo, status).expect("valid proc memory");
        assert_eq!(sample.mem_total_mib, 16_000);
        assert_eq!(sample.mem_available_mib, 1_600);
        assert_eq!(sample.rss_mib, 12_000);
        assert_eq!(sample.mem_used_pct, 90);
    }

    #[test]
    fn flags_memory_concurrency_5xx_and_flush_anomalies() {
        let mem = Some(MemorySample {
            rss_mib: 14_500,
            mem_total_mib: 16_000,
            mem_available_mib: 1_200,
            mem_used_pct: 92,
        });
        let cap = CapacitySnapshot {
            active_requests: 950,
            max_requests: 1_000,
            active_streams: 100,
            max_streams: 10_000,
            active_ram_games: 1_200,
            pending_ram_steps: 6_000,
        };
        let win = WindowSnapshot {
            http_total: 400,
            http_5xx: 20,
            http_503: 12,
            http_429: 0,
            http_slow: 5,
            permit_timeouts: 6,
            ram_flush_failures: 4,
            game_state_errors: 0,
            recent_anomalies: vec!["HTTP 503 POST /v1/games/x/commands (4100ms)".into()],
        };
        let conds = evaluate_overload(mem, cap, &win);
        let cats: Vec<&str> = conds.iter().map(|c| c.category).collect();
        assert!(cats.contains(&"memory-pressure"));
        assert!(cats.contains(&"concurrency-saturation"));
        assert!(cats.contains(&"http-5xx-spike"));
        assert!(cats.contains(&"game-state-flush"));
    }

    #[test]
    fn healthy_system_triggers_zero_overload_alerts() {
        let mem = Some(MemorySample {
            rss_mib: 900,
            mem_total_mib: 8_192,
            mem_available_mib: 7_000,
            mem_used_pct: 14,
        });
        let cap = CapacitySnapshot {
            active_requests: 12,
            max_requests: 1_000,
            active_streams: 200,
            max_streams: 10_000,
            active_ram_games: 100,
            pending_ram_steps: 320,
        };
        let win = WindowSnapshot {
            http_total: 500,
            http_5xx: 0,
            http_503: 0,
            http_429: 2,
            http_slow: 1,
            permit_timeouts: 0,
            ram_flush_failures: 0,
            game_state_errors: 0,
            recent_anomalies: Vec::new(),
        };
        assert!(evaluate_overload(mem, cap, &win).is_empty());
    }

    #[test]
    fn internal_cron_routes_are_exempt_from_slow_anomalies_but_not_5xx() {
        assert!(is_expected_long_running_internal_route(
            "/v1/internal/reconcile"
        ));
        assert!(is_expected_long_running_internal_route(
            "/v1/internal/ops-health"
        ));
        assert!(!is_expected_long_running_internal_route(
            "/v1/games/abc/commands"
        ));
    }
}
