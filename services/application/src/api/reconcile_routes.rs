//! Scale-to-zero background reconciler triggered by Supabase `pg_cron`:
//! - Transactional domains (`stripe`, `patreon`, `deletion`) run inline within a 20s budget.
//! - Native Rust external sync domains (`scryfall_catalog`, `mtgjson_sealed`, `sealed_msrp`,
//!   `commander_brackets`, `canlander_points`) acquire a single-flight
//!   Postgres lease (`acquire_automation_sync_lease`) and run inline within the bounded
//!   request so Fly scale-to-zero never suspends them mid-flight.
//! - Heavy syncs (`daily_prices`, `ai_system_pool`) acquire a process-local `Semaphore(1)` +
//!   Postgres lease and return `202 Accepted` while processing upstream feeds.
//! - Discord has its own per-announcement receipts and a dedicated, opt-in wake.
//! - Leased sync domains track consecutive failures in `app.automation_sync_state` and emit
//!   DB-deduplicated GitHub Issue + Resend email alerts on `>= 2` consecutive failures.
use super::*;
use crate::{
    alerts::{
        AlertDispatcherConfig, build_ops_sync_failure_alert, dispatch_operator_alert,
        should_alert_on_consecutive_failures,
    },
    automation_sync,
    deletion_delivery::{DeletionDelivery, DeliveryError},
    patreon::{PatreonRefreshService, intake::EvidenceService},
    stripe::service::StripeService,
};
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

const MAX_RECONCILE_BODY: usize = 1024;
const MAX_CRUCIBLE_RELEASE_BODY: usize = 65_536;
const MAX_BATCHES_PER_DOMAIN: usize = 20;
const RECONCILE_BUDGET: Duration = Duration::from_secs(20);
const SYNC_LEASE_SECONDS: i32 = 900;

const FAST_DOMAINS: &[&str] = &["stripe", "patreon", "deletion"];
const INLINE_SYNC_DOMAINS: &[&str] = &[
    "scryfall_catalog",
    "mtgjson_sealed",
    "sealed_msrp",
    "commander_brackets",
    "canlander_points",
];
const HEAVY_SYNC_DOMAINS: &[&str] = &["daily_prices", "ai_system_pool", "crucible_releases"];

fn heavy_sync_semaphore() -> &'static Arc<Semaphore> {
    static SEM: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SEM.get_or_init(|| Arc::new(Semaphore::new(1)))
}

fn constant_time_secret_eq(expected: &str, provided: &str) -> bool {
    let a = Sha256::digest(expected.as_bytes());
    let b = Sha256::digest(provided.as_bytes());
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0 && expected.len() == provided.len()
}

fn is_valid_domain(domain: &str) -> bool {
    FAST_DOMAINS.contains(&domain)
        || INLINE_SYNC_DOMAINS.contains(&domain)
        || HEAVY_SYNC_DOMAINS.contains(&domain)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReconcileRequest {
    #[serde(default)]
    domains: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpsHealthRequest {
    #[serde(default)]
    test: bool,
    #[serde(default)]
    daily_digest: bool,
}

pub(super) async fn ops_health(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if let Some(resp) = reconcile_rejection(&state, request.headers()) {
        return resp;
    }
    let (test_email, daily_digest) = if is_json_content_type(request.headers()) {
        match to_bytes(request.into_body(), MAX_RECONCILE_BODY).await {
            Ok(bytes) if !bytes.is_empty() => match parse_object::<OpsHealthRequest>(&bytes) {
                Ok(parsed) => (parsed.test, parsed.daily_digest),
                Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
            },
            Ok(_) => (false, false),
            Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
        }
    } else {
        (false, false)
    };

    state
        .blocking(move |config| {
            let Ok(backend_cfg) = config.backend_config() else {
                return unavailable();
            };
            let Ok(backend) =
                BackendClient::new(backend_cfg, "spellwake-ops-health", Duration::from_secs(20))
            else {
                return unavailable();
            };
            match crate::ops_health::run_ops_health_sweep(&backend, test_email, daily_digest) {
                Ok(report) => success(report),
                Err(err) => {
                    tracing::error!(error = %err, "ops health sweep failed");
                    unavailable()
                }
            }
        })
        .await
}

/// The deployment helper confirms that every legacy machine has drained.
/// Bind this acknowledgement to the receiving deployment, never a caller-selected future release.
pub(super) async fn ram_handoff(
    State(state): State<ApiState>,
    axum::extract::Path(deployment): axum::extract::Path<Uuid>,
    request: Request,
) -> Response {
    if let Some(resp) = reconcile_rejection(&state, request.headers()) {
        return resp;
    }
    if deployment.is_nil() || crate::supervisor_lease::ram_handoff_id() != Some(deployment) {
        return fail(StatusCode::CONFLICT, "deployment", "mismatch");
    }
    state
        .blocking(move |config| {
            let Ok(backend) = config.backend("spellwake-ram-handoff") else {
                return unavailable();
            };
            match backend.rpc::<bool>(
                "native_ram_handoff",
                &json!({"p_deployment": deployment, "p_complete":true}),
            ) {
                Ok(true) => success(json!({"deployment":deployment})),
                _ => unavailable(),
            }
        })
        .await
}

pub(super) async fn reconcile(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if let Some(resp) = reconcile_rejection(&state, request.headers()) {
        return resp;
    }
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_RECONCILE_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let parsed: ReconcileRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    let raw_domains: Vec<String> = parsed
        .domains
        .unwrap_or_else(|| vec!["stripe".into(), "patreon".into(), "deletion".into()]);
    // The webhook has its own timeout and must never run on a default maintenance wake.
    if raw_domains == ["discord_announcements"] {
        return state.blocking(discord_announcements::reconcile).await;
    }
    if raw_domains.len() > 12 || raw_domains.iter().any(|d| !is_valid_domain(d)) {
        return fail(StatusCode::BAD_REQUEST, "domains", "invalid");
    }

    // Deduplicate requested domains while preserving deterministic order.
    let mut seen = BTreeSet::new();
    let domains: Vec<String> = raw_domains
        .into_iter()
        .filter(|d| seen.insert(d.clone()))
        .collect();

    let run_stripe = domains.iter().any(|d| d == "stripe");
    let run_patreon = domains.iter().any(|d| d == "patreon");
    let run_deletion = domains.iter().any(|d| d == "deletion");
    let inline_sync_domains: Vec<String> = domains
        .iter()
        .filter(|d| INLINE_SYNC_DOMAINS.contains(&d.as_str()))
        .cloned()
        .collect();
    let heavy_sync_domains: Vec<String> = domains
        .iter()
        .filter(|d| HEAVY_SYNC_DOMAINS.contains(&d.as_str()))
        .cloned()
        .collect();

    let has_inline_work =
        run_stripe || run_patreon || run_deletion || !inline_sync_domains.is_empty();

    // When only heavy sync domains are requested, dispatch immediately and return 202 Accepted.
    // When inline domains (e.g. `canlander_points`, `commander_brackets`) are also present,
    // wait for all inline domains to finish publishing BEFORE dispatching heavy syncs such as
    // `ai_system_pool` so downstream deck validation always observes the freshly published rules.
    if !heavy_sync_domains.is_empty() && !has_inline_work {
        let heavy_dispatched =
            dispatch_bounded_heavy_syncs(state.config.clone(), heavy_sync_domains);
        if !heavy_dispatched.is_empty() {
            return (
                StatusCode::ACCEPTED,
                Json(ApiResponse::Success {
                    data: json!({
                        "accepted": true,
                        "domains": heavy_dispatched,
                    }),
                }),
            )
                .into_response();
        }
        return success(json!({
            "stripe": {
                "configured": state.config.stripe.is_some(),
                "completed": 0,
                "errors": 0,
            },
            "patreon": {
                "configured": state.config.patreon.is_some() || state.config.patreon_intake.is_some(),
                "evidenceCompleted": 0,
                "refreshesCompleted": 0,
                "errors": 0,
            },
            "deletion": {
                "acknowledged": 0,
                "errors": 0,
            },
            "syncResults": serde_json::Map::new(),
            "heavySyncDispatched": heavy_dispatched,
        }));
    }

    let inline_result = state
        .blocking_value(move |config| {
            let started = Instant::now();
            let stopped = Arc::new(AtomicBool::new(false));
            let backend_cfg = config.backend_config().ok()?;

            let mut stripe_completed: u64 = 0;
            let mut stripe_errors: u64 = 0;
            if run_stripe
                && let Some(stripe_cfg) = config.stripe.clone()
                && started.elapsed() < RECONCILE_BUDGET
            {
                if let Ok(service) = StripeService::new(backend_cfg.clone(), stripe_cfg) {
                    for kind in ["purchase", "event", "evidence"] {
                        let mut cursor = None;
                        for _ in 0..MAX_BATCHES_PER_DOMAIN {
                            if started.elapsed() >= RECONCILE_BUDGET {
                                stopped.store(true, Ordering::Release);
                                break;
                            }
                            match service.work(kind, cursor) {
                                Ok(batch) => {
                                    stripe_completed += u64::from(batch.completed);
                                    if batch.tail || batch.cursor.is_none() {
                                        break;
                                    }
                                    cursor = batch.cursor;
                                }
                                Err(_) => {
                                    stripe_errors += 1;
                                    break;
                                }
                            }
                        }
                    }
                } else {
                    stripe_errors += 1;
                }
            }

            let mut patreon_evidence_completed: u64 = 0;
            let mut patreon_refreshes_completed: u64 = 0;
            let mut patreon_errors: u64 = 0;
            if run_patreon && started.elapsed() < RECONCILE_BUDGET {
                if let Some(intake) = &config.patreon_intake {
                    if let Ok(evidence) = EvidenceService::new(
                        backend_cfg.clone(),
                        intake.bucket().to_owned(),
                        stopped.clone(),
                    ) {
                        let mut after = None;
                        for _ in 0..MAX_BATCHES_PER_DOMAIN {
                            if started.elapsed() >= RECONCILE_BUDGET {
                                stopped.store(true, Ordering::Release);
                                break;
                            }
                            match evidence.work(after) {
                                Ok(Some(next)) => {
                                    patreon_evidence_completed += 1;
                                    after = Some(next);
                                }
                                Ok(None) => break,
                                Err(_) => {
                                    patreon_errors += 1;
                                    break;
                                }
                            }
                        }
                    } else {
                        patreon_errors += 1;
                    }
                }
                if let Some(oauth) = &config.patreon
                    && started.elapsed() < RECONCILE_BUDGET
                {
                    if let Ok(refresh) =
                        PatreonRefreshService::new(backend_cfg.clone(), oauth.source().clone())
                    {
                        let refresh = refresh.with_stop(stopped.clone());
                        let mut after = None;
                        for _ in 0..MAX_BATCHES_PER_DOMAIN {
                            if started.elapsed() >= RECONCILE_BUDGET {
                                stopped.store(true, Ordering::Release);
                                break;
                            }
                            match refresh.discover(after) {
                                Ok(Some(task)) => {
                                    let assoc = task.association_id();
                                    match refresh.observe(assoc) {
                                        Ok(Some(attempt)) => {
                                            if refresh.commit(&attempt).is_ok() {
                                                patreon_refreshes_completed += 1;
                                            } else {
                                                patreon_errors += 1;
                                            }
                                        }
                                        Ok(None) => {}
                                        Err(_) => patreon_errors += 1,
                                    }
                                    after = Some(assoc);
                                }
                                Ok(None) => break,
                                Err(_) => {
                                    patreon_errors += 1;
                                    break;
                                }
                            }
                        }
                    } else {
                        patreon_errors += 1;
                    }
                }
            }

            let mut deletion_acknowledged: u64 = 0;
            let mut deletion_errors: u64 = 0;
            if run_deletion && started.elapsed() < RECONCILE_BUDGET {
                let remaining_timeout = RECONCILE_BUDGET
                    .saturating_sub(started.elapsed())
                    .clamp(Duration::from_secs(5), Duration::from_secs(15));
                match DeletionDelivery::with_timeout(backend_cfg.clone(), remaining_timeout) {
                    Ok(delivery) => {
                        let mut after = None;
                        for _ in 0..MAX_BATCHES_PER_DOMAIN {
                            if started.elapsed() >= RECONCILE_BUDGET {
                                stopped.store(true, Ordering::Release);
                                break;
                            }
                            match delivery.deliver_cancellable(after, &stopped) {
                                Ok(batch) => {
                                    deletion_acknowledged += u64::from(batch.acknowledged);
                                    if !batch.more || batch.next_cursor.is_none() {
                                        break;
                                    }
                                    after = batch.next_cursor;
                                }
                                Err(DeliveryError::Canceled) => {
                                    break;
                                }
                                Err(err) => {
                                    tracing::warn!(
                                        stage = err.diagnostic_stage(),
                                        has_cursor = after.is_some(),
                                        error = %err,
                                        "background deletion reconcile batch failed"
                                    );
                                    deletion_errors += 1;
                                    break;
                                }
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            stage = err.diagnostic_stage(),
                            error = %err,
                            "background deletion reconcile client init failed"
                        );
                        deletion_errors += 1;
                    }
                }
            }

            let mut sync_results = serde_json::Map::new();
            if !inline_sync_domains.is_empty()
                && let Ok(backend) = BackendClient::new(
                    backend_cfg,
                    "spellwake-automation-sync",
                    Duration::from_secs(60),
                )
            {
                for domain in &inline_sync_domains {
                    let outcome = execute_leased_sync_domain(
                        &backend,
                        domain,
                        config.commander_admission.as_deref(),
                    );
                    sync_results.insert(domain.clone(), outcome);
                }
            }

            tracing::info!(
                stripe_completed,
                stripe_errors,
                patreon_evidence_completed,
                patreon_refreshes_completed,
                patreon_errors,
                deletion_acknowledged,
                deletion_errors,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "background reconcile sweep finished"
            );

            Some((
                config.stripe.is_some(),
                stripe_completed,
                stripe_errors,
                config.patreon.is_some() || config.patreon_intake.is_some(),
                patreon_evidence_completed,
                patreon_refreshes_completed,
                patreon_errors,
                deletion_acknowledged,
                deletion_errors,
                sync_results,
            ))
        })
        .await;

    let Ok(Some((
        stripe_configured,
        stripe_completed,
        stripe_errors,
        patreon_configured,
        patreon_evidence_completed,
        patreon_refreshes_completed,
        patreon_errors,
        deletion_acknowledged,
        deletion_errors,
        sync_results,
    ))) = inline_result
    else {
        return unavailable();
    };

    let heavy_dispatched = if !heavy_sync_domains.is_empty() {
        dispatch_bounded_heavy_syncs(state.config.clone(), heavy_sync_domains)
    } else {
        Vec::new()
    };

    success(json!({
        "stripe": {
            "configured": stripe_configured,
            "completed": stripe_completed,
            "errors": stripe_errors,
        },
        "patreon": {
            "configured": patreon_configured,
            "evidenceCompleted": patreon_evidence_completed,
            "refreshesCompleted": patreon_refreshes_completed,
            "errors": patreon_errors,
        },
        "deletion": {
            "acknowledged": deletion_acknowledged,
            "errors": deletion_errors,
        },
        "syncResults": sync_results,
        "heavySyncDispatched": heavy_dispatched,
    }))
}

fn dispatch_bounded_heavy_syncs(config: Arc<ApiConfig>, domains: Vec<String>) -> Vec<String> {
    let Ok(permit) = heavy_sync_semaphore().clone().try_acquire_owned() else {
        tracing::info!("heavy automation sync already in progress; skipping duplicate wake");
        return Vec::new();
    };
    let dispatched = domains.clone();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let Ok(backend_cfg) = config.backend_config() else {
            tracing::error!("heavy automation sync skipped: backend config unavailable");
            return;
        };
        let Ok(backend) = BackendClient::new(
            backend_cfg,
            "spellwake-automation-heavy-sync",
            Duration::from_secs(600),
        ) else {
            tracing::error!("heavy automation sync skipped: backend client init failed");
            return;
        };
        for domain in &domains {
            let _ =
                execute_leased_sync_domain(&backend, domain, config.commander_admission.as_deref());
        }
    });
    dispatched
}

fn execute_leased_sync_domain(
    backend: &BackendClient,
    domain: &str,
    release: Option<&crate::native_game::CommanderRelease>,
) -> Value {
    let owner = format!("fly-reconcile-{}", Uuid::new_v4());
    let acquired = match backend.rpc::<bool>(
        "acquire_automation_sync_lease",
        &json!({
            "p_domain": domain,
            "p_owner": owner,
            "p_lease_seconds": SYNC_LEASE_SECONDS,
        }),
    ) {
        Ok(acquired) => acquired,
        Err(err) => {
            tracing::error!(%domain, %err, "acquire_automation_sync_lease RPC failed");
            return json!({ "status": "lease_rpc_error" });
        }
    };
    if !acquired {
        tracing::info!(%domain, "automation sync lease already held; skipping");
        return json!({ "status": "skipped_lease_held" });
    }

    let (ok, revision, err_text) = match automation_sync::run_domain_sync(backend, domain, release)
    {
        Ok(rev) => (true, rev, None),
        Err(msg) => (false, None, Some(msg)),
    };

    let consecutive_failures: Option<u32> = match backend.rpc::<i32>(
        "finish_automation_sync_lease",
        &json!({
            "p_domain": domain,
            "p_owner": owner,
            "p_ok": ok,
            "p_remote_etag": Value::Null,
            "p_remote_updated_at": revision,
            "p_error": err_text,
        }),
    ) {
        Ok(n) => Some(u32::try_from(n.max(0)).unwrap_or(0)),
        Err(err) => {
            tracing::error!(%domain, %err, "finish_automation_sync_lease RPC failed");
            None
        }
    };

    if !ok && consecutive_failures.is_none_or(should_alert_on_consecutive_failures) {
        let utc_day = Utc::now().format("%Y-%m-%d").to_string();
        let alert = build_ops_sync_failure_alert(
            domain,
            consecutive_failures.unwrap_or(1),
            &utc_day,
            err_text.as_deref().unwrap_or("sync_failed"),
        );
        let alert_cfg = AlertDispatcherConfig::from_env();
        match dispatch_operator_alert(&alert_cfg, &alert) {
            Ok(receipt) => {
                let _ = backend.rpc::<bool>(
                    "record_automation_alert",
                    &json!({
                        "p_fingerprint": receipt.fingerprint,
                        "p_alert_kind": "ops_sync_failure",
                        "p_severity": "critical",
                        "p_title": alert.title,
                        "p_details": json!({ "domain": domain, "consecutiveFailures": consecutive_failures }),
                        "p_github_issue_number": receipt.github_issue_number.and_then(|n| i32::try_from(n).ok()),
                        "p_resend_email_id": receipt.resend_email_id,
                    }),
                );
            }
            Err(alert_err) => {
                tracing::error!(%domain, %alert_err, "failed to dispatch operator alert");
            }
        }
    }

    json!({
        "ok": ok,
        "revision": revision,
        "consecutiveFailures": consecutive_failures,
    })
}

fn reconcile_rejection(state: &ApiState, headers: &HeaderMap) -> Option<Response> {
    let Some(expected_secret) = state.config.reconcile_secret.as_deref() else {
        return Some(unavailable());
    };
    let mut values = headers.get_all("x-spellwake-reconcile").iter();
    let provided = values.next().and_then(|v| v.to_str().ok());
    if values.next().is_some()
        || !provided.is_some_and(|value| constant_time_secret_eq(expected_secret, value))
    {
        return Some(fail(StatusCode::UNAUTHORIZED, "reconcile", "unauthorized"));
    }
    None
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpsertCrucibleReleaseRequest {
    release_key: String,
    kind: String,
    title: String,
    summary: String,
    #[serde(default)]
    printing_id: Option<Uuid>,
    publish_at: String,
    #[serde(default)]
    effective_at: Option<String>,
    #[serde(default)]
    payload: Option<Value>,
    #[serde(default)]
    notify_players: Option<bool>,
}

/// `GET /v1/internal/crucible/releases`: list all scheduled & published Crucible releases
/// (including unpublished embargoed entries; gated by `x-spellwake-reconcile`).
pub(super) async fn list_crucible_releases(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    if let Some(resp) = reconcile_rejection(&state, request.headers()) {
        return resp;
    }
    let include_canceled = request
        .uri()
        .query()
        .is_some_and(|q| q == "includeCanceled=true");
    if request.uri().query().is_some() && !include_canceled {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }

    state
        .blocking(move |config| {
            let Ok(backend_cfg) = config.backend_config() else {
                return unavailable();
            };
            let Ok(backend) = BackendClient::new(
                backend_cfg,
                "spellwake-crucible-admin",
                Duration::from_secs(15),
            ) else {
                return unavailable();
            };
            match backend.rpc::<Value>(
                "list_crucible_scheduled_releases",
                &json!({ "p_include_canceled": include_canceled }),
            ) {
                Ok(releases) => success(json!({ "releases": releases })),
                Err(err) => {
                    tracing::error!(error = %err, "list_crucible_scheduled_releases failed");
                    unavailable()
                }
            }
        })
        .await
}

/// `POST /v1/internal/crucible/releases`: schedule or update a private Crucible release
/// (B&R drop, watchlist update, season reveal, or announcement). When `publishAt <= now`,
/// immediately publishes legality, reconciles AI decks, and notifies players in one flow.
///
/// Operator convention for `season_reveal`: always schedule future rotation announcements here
/// (never by editing `formats/crucible/manifest.json` directly) with `effectiveAt` on a UTC
/// quarter start (`YYYY-{01,04,07,10}-01T00:00:00Z`) and `publishAt <= QuarterStart + 7d 00:00 UTC`
/// of the preceding quarter so the automated Supply Ballot excludes incoming Crucible sets cleanly.
pub(super) async fn upsert_crucible_release(
    State(state): State<ApiState>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if let Some(resp) = reconcile_rejection(&state, request.headers()) {
        return resp;
    }
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_CRUCIBLE_RELEASE_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let parsed: UpsertCrucibleReleaseRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };

    let Ok(publish_at) = chrono::DateTime::parse_from_rfc3339(&parsed.publish_at) else {
        return fail(StatusCode::BAD_REQUEST, "publishAt", "invalid_rfc3339");
    };
    let effective_at = match parsed.effective_at.as_deref() {
        Some(raw) => match chrono::DateTime::parse_from_rfc3339(raw) {
            Ok(dt) => dt,
            Err(_) => return fail(StatusCode::BAD_REQUEST, "effectiveAt", "invalid_rfc3339"),
        },
        None => publish_at,
    };
    if effective_at < publish_at {
        return fail(
            StatusCode::BAD_REQUEST,
            "effectiveAt",
            "must_not_precede_publish_at",
        );
    }

    let publish_utc = publish_at.with_timezone(&Utc);
    let effective_utc = effective_at.with_timezone(&Utc);
    if parsed.kind == "season_reveal" {
        use chrono::{Datelike, Timelike};
        let is_quarter_start = matches!(effective_utc.month(), 1 | 4 | 7 | 10)
            && effective_utc.day() == 1
            && effective_utc.hour() == 0
            && effective_utc.minute() == 0
            && effective_utc.second() == 0;
        if !is_quarter_start {
            tracing::warn!(
                release_key = %parsed.release_key,
                effective_at = %effective_utc.to_rfc3339(),
                "season_reveal effectiveAt is not a UTC quarter boundary (YYYY-{{01,04,07,10}}-01T00:00:00Z)"
            );
        } else if let Some(prev_quarter_start) =
            effective_utc.checked_sub_months(chrono::Months::new(3))
        {
            let recommended_publish = prev_quarter_start + chrono::Duration::days(7);
            if publish_utc > recommended_publish {
                tracing::warn!(
                    release_key = %parsed.release_key,
                    publish_at = %publish_utc.to_rfc3339(),
                    recommended_publish_at = %recommended_publish.to_rfc3339(),
                    "season_reveal publishAt is after Day +7 00:00 UTC supply ballot opening; ballot will include these sets until reveal publishes"
                );
            }
        }
    }
    let payload = parsed.payload.unwrap_or_else(|| json!({}));
    if !payload.is_object() {
        return fail(StatusCode::BAD_REQUEST, "payload", "must_be_object");
    }
    let notify_players = parsed.notify_players.unwrap_or(true);
    let is_immediate_drop = publish_utc <= Utc::now();

    let saved_res = state
        .blocking_value(move |config| {
            let backend_cfg = config.backend_config().ok()?;
            let backend = BackendClient::new(
                backend_cfg,
                "spellwake-crucible-admin",
                Duration::from_secs(30),
            )
            .ok()?;
            match backend.rpc::<Value>(
                "upsert_crucible_scheduled_release",
                &json!({
                    "p_release_key": parsed.release_key,
                    "p_kind": parsed.kind,
                    "p_title": parsed.title,
                    "p_summary": parsed.summary,
                    "p_printing_id": parsed.printing_id,
                    "p_publish_at": publish_utc.to_rfc3339(),
                    "p_effective_at": effective_utc.to_rfc3339(),
                    "p_payload": payload,
                    "p_notify_players": notify_players,
                }),
            ) {
                Ok(val) => Some(val),
                Err(err) => {
                    tracing::error!(error = %err, "upsert_crucible_scheduled_release failed");
                    None
                }
            }
        })
        .await;

    let Ok(Some(saved)) = saved_res else {
        return unavailable();
    };

    if saved.get("status").and_then(Value::as_str) == Some("fail") {
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::<Value>::Fail {
                data: saved
                    .get("data")
                    .and_then(Value::as_object)
                    .map(|obj| {
                        obj.iter()
                            .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("invalid").to_owned()))
                            .collect()
                    })
                    .unwrap_or_default(),
            }),
        )
            .into_response();
    }

    crate::crucible_format::invalidate_published_overlays();
    state.read_cache.invalidate_crucible_manifest();
    let sync_dispatched = if is_immediate_drop {
        dispatch_bounded_heavy_syncs(state.config.clone(), vec!["crucible_releases".to_owned()])
    } else {
        Vec::new()
    };

    success(json!({
        "release": saved.get("data").cloned().unwrap_or(Value::Null),
        "syncDispatched": sync_dispatched,
    }))
}

/// `DELETE /v1/internal/crucible/releases/{release_key}`: cancel an unpublished scheduled release.
pub(super) async fn cancel_crucible_release(
    State(state): State<ApiState>,
    Path(release_key): Path<String>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    if let Some(resp) = reconcile_rejection(&state, request.headers()) {
        return resp;
    }

    let read_cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let Ok(backend_cfg) = config.backend_config() else {
                return unavailable();
            };
            let Ok(backend) = BackendClient::new(
                backend_cfg,
                "spellwake-crucible-admin",
                Duration::from_secs(15),
            ) else {
                return unavailable();
            };
            let res = match backend.rpc::<Value>(
                "cancel_crucible_scheduled_release",
                &json!({ "p_release_key": release_key }),
            ) {
                Ok(val) => val,
                Err(err) => {
                    tracing::error!(error = %err, "cancel_crucible_scheduled_release failed");
                    return unavailable();
                }
            };

            if res.get("status").and_then(Value::as_str) == Some("fail") {
                let code = if res
                    .get("data")
                    .and_then(|d| d.get("releaseKey"))
                    .and_then(Value::as_str)
                    == Some("not_found")
                {
                    StatusCode::NOT_FOUND
                } else {
                    StatusCode::CONFLICT
                };
                return (
                    code,
                    Json(ApiResponse::<Value>::Fail {
                        data: res
                            .get("data")
                            .and_then(Value::as_object)
                            .map(|obj| {
                                obj.iter()
                                    .map(|(k, v)| {
                                        (k.clone(), v.as_str().unwrap_or("invalid").to_owned())
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    }),
                )
                    .into_response();
            }

            crate::crucible_format::invalidate_published_overlays();
            read_cache.invalidate_crucible_manifest();
            success(res.get("data").cloned().unwrap_or(Value::Null))
        })
        .await
}
