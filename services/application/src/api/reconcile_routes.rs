//! Scale-to-zero background reconciler triggered by Supabase `pg_cron`:
//! - Transactional domains (`stripe`, `patreon`, `deletion`) run inline within a 20s budget.
//! - Native Rust external sync domains (`scryfall_catalog`, `mtgjson_sealed`, `sealed_msrp`,
//!   `commander_brackets`, `canlander_points`) acquire a single-flight
//!   Postgres lease (`acquire_automation_sync_lease`) and run inline within the bounded
//!   request so Fly scale-to-zero never suspends them mid-flight.
//! - Heavy syncs (`daily_prices`, `ai_system_pool`) acquire a process-local `Semaphore(1)` +
//!   Postgres lease and return `202 Accepted` while processing upstream feeds.
//! - Every domain tracks consecutive failures in `app.automation_sync_state` and emits
//!   DB-deduplicated GitHub Issue + Resend email alerts on `>= 2` consecutive failures.
use super::*;
use crate::{
    alerts::{
        AlertDispatcherConfig, build_ops_sync_failure_alert, dispatch_operator_alert,
        should_alert_on_consecutive_failures,
    },
    automation_sync,
    deletion_delivery::DeletionDelivery,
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
const HEAVY_SYNC_DOMAINS: &[&str] = &["daily_prices", "ai_system_pool"];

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
    let Some(expected_secret) = state.config.reconcile_secret.as_deref() else {
        return unavailable();
    };
    let mut headers = request.headers().get_all("x-spellwake-reconcile").iter();
    let provided = headers.next().and_then(|v| v.to_str().ok());
    if provided.is_none() || headers.next().is_some() {
        return fail(StatusCode::UNAUTHORIZED, "reconcile", "unauthorized");
    }
    if !constant_time_secret_eq(expected_secret, provided.unwrap_or("")) {
        return fail(StatusCode::UNAUTHORIZED, "reconcile", "unauthorized");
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

pub(super) async fn reconcile(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let Some(expected_secret) = state.config.reconcile_secret.as_deref() else {
        return unavailable();
    };
    let mut headers = request.headers().get_all("x-spellwake-reconcile").iter();
    let provided = headers.next().and_then(|v| v.to_str().ok());
    if provided.is_none() || headers.next().is_some() {
        return fail(StatusCode::UNAUTHORIZED, "reconcile", "unauthorized");
    }
    if !constant_time_secret_eq(expected_secret, provided.unwrap_or("")) {
        return fail(StatusCode::UNAUTHORIZED, "reconcile", "unauthorized");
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

    let heavy_dispatched = if !heavy_sync_domains.is_empty() {
        dispatch_bounded_heavy_syncs(state.config.clone(), heavy_sync_domains)
    } else {
        Vec::new()
    };

    if !heavy_dispatched.is_empty()
        && !run_stripe
        && !run_patreon
        && !run_deletion
        && inline_sync_domains.is_empty()
    {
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

    state
        .blocking(move |config| {
            let started = Instant::now();
            let stopped = Arc::new(AtomicBool::new(false));
            let backend_cfg = match config.backend_config() {
                Ok(cfg) => cfg,
                Err(_) => return unavailable(),
            };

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
                if let Ok(delivery) = DeletionDelivery::new(backend_cfg.clone()) {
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
                            Err(_) => {
                                deletion_errors += 1;
                                break;
                            }
                        }
                    }
                } else {
                    deletion_errors += 1;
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

            success(json!({
                "stripe": {
                    "configured": config.stripe.is_some(),
                    "completed": stripe_completed,
                    "errors": stripe_errors,
                },
                "patreon": {
                    "configured": config.patreon.is_some() || config.patreon_intake.is_some(),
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
        })
        .await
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
