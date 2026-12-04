//! Castable/StopDot-style production ops health monitor and incident email lifecycle.
//!
//! Every monitored component (`username_moderation_llm`, `sync:*`, `cron:*`) records
//! healthy/failing signals in `app.ops_incident_state` and emits deduplicated Resend
//! emails across three lifecycle states:
//! - `[Spellwake ALERT]` when an incident opens
//! - `[Spellwake STILL FAILING]` every 6 hours while the failure persists
//! - `[Spellwake RECOVERED]` once an emailed incident returns to healthy

use crate::{
    alerts::{
        AlertDispatcherConfig, AlertKind, AlertSeverity, OperatorAlert, dispatch_email_alert,
        ping_ops_heartbeat, sanitize_public_error_summary,
    },
    backend::BackendClient,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Default reminder cadence in hours while an incident remains active.
pub const DEFAULT_REMINDER_HOURS: i32 = 6;

/// Signal reported for a single monitored component.
#[derive(Debug, Clone)]
pub struct ComponentSignal {
    pub component_key: String,
    pub ok: bool,
    pub severity: AlertSeverity,
    pub title: String,
    pub error: Option<String>,
    pub min_failures: i32,
    pub reminder_hours: i32,
}

/// Atomic state transition returned by `app.record_ops_component_signal`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncidentTransition {
    pub action: String,
    pub fingerprint: String,
    pub component_key: String,
    pub severity: String,
    pub title: String,
    pub error: Option<String>,
    pub consecutive_failures: i32,
    pub opened_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpsHealthSnapshot {
    #[serde(default)]
    sync_domains: Vec<SyncDomainHealth>,
    #[serde(default)]
    cron_jobs: Vec<CronJobHealth>,
    #[serde(default)]
    incidents: Vec<StoredIncident>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncDomainHealth {
    domain: String,
    consecutive_failures: i32,
    last_error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CronJobHealth {
    job_name: String,
    status: String,
    return_message: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredIncident {
    component_key: String,
    status: String,
    severity: String,
    title: String,
    last_error: Option<String>,
    emailed: bool,
}

/// Summary returned by `POST /v1/internal/ops-health`.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsHealthSweepReport {
    pub checked_sync_domains: usize,
    pub checked_cron_jobs: usize,
    pub active_incidents: usize,
    pub alerts_sent: usize,
    pub reminders_sent: usize,
    pub recoveries_sent: usize,
    pub test_email_id: Option<String>,
    pub heartbeat_sent: bool,
}

/// Build the `[Spellwake ALERT]`, `[Spellwake STILL FAILING]`, or `[Spellwake RECOVERED]`
/// email payload for an incident lifecycle transition.
#[must_use]
pub fn build_lifecycle_alert(transition: &IncidentTransition) -> OperatorAlert {
    let prefix = match transition.action.as_str() {
        "reminder" => "[Spellwake STILL FAILING]",
        "recovered" => "[Spellwake RECOVERED]",
        _ => "[Spellwake ALERT]",
    };
    let severity = match transition.severity.as_str() {
        "critical" => AlertSeverity::Critical,
        "info" => AlertSeverity::Info,
        _ => AlertSeverity::Warning,
    };
    let display_title = if transition.title.trim().is_empty() {
        transition.component_key.as_str()
    } else {
        transition.title.trim()
    };
    let title = format!("{prefix} {display_title}");
    let safe_error = transition
        .error
        .as_deref()
        .map(sanitize_public_error_summary)
        .unwrap_or_else(|| "none".to_owned());
    let opened = transition.opened_at.as_deref().unwrap_or("unknown");

    let (summary, body_markdown) = match transition.action.as_str() {
        "recovered" => (
            format!(
                "Component `{}` has returned to healthy.",
                transition.component_key
            ),
            format!(
                "## Component Recovered\n\n\
                 - **Component:** `{}`\n\
                 - **Incident opened:** `{opened}`\n\
                 - **Status:** `healthy`\n",
                transition.component_key
            ),
        ),
        "reminder" => (
            format!(
                "Component `{}` is still failing ({} consecutive failures).",
                transition.component_key, transition.consecutive_failures
            ),
            format!(
                "## Ongoing Incident Reminder\n\n\
                 - **Component:** `{}`\n\
                 - **Consecutive failures:** `{}`\n\
                 - **Opened at:** `{opened}`\n\
                 - **Latest error:** `{safe_error}`\n",
                transition.component_key, transition.consecutive_failures
            ),
        ),
        _ => (
            format!(
                "Component `{}` failed ({} consecutive failures).",
                transition.component_key, transition.consecutive_failures
            ),
            format!(
                "## Incident Opened\n\n\
                 - **Component:** `{}`\n\
                 - **Consecutive failures:** `{}`\n\
                 - **Opened at:** `{opened}`\n\
                 - **Error:** `{safe_error}`\n",
                transition.component_key, transition.consecutive_failures
            ),
        ),
    };

    OperatorAlert {
        fingerprint: transition.fingerprint.clone(),
        kind: AlertKind::OpsSyncFailure,
        severity,
        title,
        summary,
        body_markdown,
    }
}

/// Record a component signal in Postgres and dispatch a lifecycle email if required.
///
/// Returns `Ok(Some(action))` when an email was successfully sent (`"alert"`, `"reminder"`,
/// or `"recovered"`), or `Ok(None)` when no email was needed.
///
/// # Errors
/// Returns a safe error summary if the RPC or Resend delivery fails.
pub(crate) fn report_component_signal(
    backend: &BackendClient,
    signal: &ComponentSignal,
) -> Result<Option<String>, String> {
    let severity = match signal.severity {
        AlertSeverity::Info => "info",
        AlertSeverity::Warning => "warning",
        AlertSeverity::Critical => "critical",
    };
    let transition: IncidentTransition = backend
        .rpc(
            "record_ops_component_signal",
            &json!({
                "p_component_key": signal.component_key,
                "p_ok": signal.ok,
                "p_severity": severity,
                "p_title": signal.title,
                "p_error": signal.error,
                "p_min_failures": signal.min_failures,
                "p_reminder_hours": signal.reminder_hours,
            }),
        )
        .map_err(|_| "record_ops_component_signal_rpc_failed".to_owned())?;

    if transition.action == "none" {
        return Ok(None);
    }

    let alert_cfg = AlertDispatcherConfig::from_env();
    if !alert_cfg.resend_configured() {
        tracing::warn!(
            component = %transition.component_key,
            action = %transition.action,
            "ops alert email skipped because RESEND_API_KEY or ALERT_EMAIL_TO is unset"
        );
        return Ok(None);
    }

    let alert = build_lifecycle_alert(&transition);
    dispatch_email_alert(&alert_cfg, &alert).map_err(|err| err.to_string())?;

    let _ = backend.rpc::<bool>(
        "mark_ops_incident_emailed",
        &json!({
            "p_component_key": transition.component_key,
            "p_emailed_kind": transition.action,
        }),
    );

    Ok(Some(transition.action))
}

/// Run the scheduled 5-minute ops health sweep across sync domains, `pg_cron` jobs,
/// and active runtime incidents, then ping `OPS_HEARTBEAT_URL` if configured.
///
/// # Errors
/// Returns a safe error summary if reading the health snapshot fails.
pub(crate) fn run_ops_health_sweep(
    backend: &BackendClient,
    test_email: bool,
) -> Result<OpsHealthSweepReport, String> {
    let mut report = OpsHealthSweepReport::default();

    if test_email {
        let alert_cfg = AlertDispatcherConfig::from_env();
        let now_utc = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let test_alert = OperatorAlert {
            fingerprint: format!("ops:test:{now_utc}"),
            kind: AlertKind::OpsSyncFailure,
            severity: AlertSeverity::Info,
            title: "[Spellwake TEST] Ops email alerting verification".to_owned(),
            summary: "End-to-end verification of Spellwake Resend operator email delivery."
                .to_owned(),
            body_markdown: format!(
                "## Test Alert Delivered\n\n\
                 - **Timestamp (UTC):** `{now_utc}`\n\
                 - **Route:** `POST /v1/internal/ops-health` (`test: true`)\n"
            ),
        };
        report.test_email_id =
            dispatch_email_alert(&alert_cfg, &test_alert).map_err(|err| err.to_string())?;
    }

    let snapshot: OpsHealthSnapshot = backend
        .rpc("read_ops_health_snapshot", &json!({}))
        .map_err(|_| "read_ops_health_snapshot_rpc_failed".to_owned())?;

    report.checked_sync_domains = snapshot.sync_domains.len();
    report.checked_cron_jobs = snapshot.cron_jobs.len();

    let mut tally = |action: Option<String>| match action.as_deref() {
        Some("alert") => report.alerts_sent += 1,
        Some("reminder") => report.reminders_sent += 1,
        Some("recovered") => report.recoveries_sent += 1,
        _ => {}
    };

    for sync in &snapshot.sync_domains {
        let ok = sync.consecutive_failures < 2;
        let signal = ComponentSignal {
            component_key: format!("sync:{}", sync.domain),
            ok,
            severity: AlertSeverity::Critical,
            title: format!("Automation sync `{}` failed", sync.domain),
            error: if ok { None } else { sync.last_error.clone() },
            min_failures: 1,
            reminder_hours: DEFAULT_REMINDER_HOURS,
        };
        if let Ok(sent) = report_component_signal(backend, &signal) {
            tally(sent);
        }
    }

    for cron in &snapshot.cron_jobs {
        let ok = cron.status.eq_ignore_ascii_case("succeeded");
        let signal = ComponentSignal {
            component_key: format!("cron:{}", cron.job_name),
            ok,
            severity: AlertSeverity::Critical,
            title: format!("Scheduled job `{}` failed", cron.job_name),
            error: if ok {
                None
            } else {
                Some(cron.return_message.clone())
            },
            min_failures: 1,
            reminder_hours: DEFAULT_REMINDER_HOURS,
        };
        if let Ok(sent) = report_component_signal(backend, &signal) {
            tally(sent);
        }
    }

    // Re-check any active runtime incidents (such as `username_moderation_llm`) so
    // 6-hour `[Spellwake STILL FAILING]` reminders fire even during low-traffic hours.
    for incident in &snapshot.incidents {
        if incident.status == "failing" {
            report.active_incidents += 1;
            if incident.emailed
                && !incident.component_key.starts_with("sync:")
                && !incident.component_key.starts_with("cron:")
            {
                let severity = match incident.severity.as_str() {
                    "critical" => AlertSeverity::Critical,
                    "info" => AlertSeverity::Info,
                    _ => AlertSeverity::Warning,
                };
                let signal = ComponentSignal {
                    component_key: incident.component_key.clone(),
                    ok: false,
                    severity,
                    title: incident.title.clone(),
                    error: incident.last_error.clone(),
                    min_failures: 1,
                    reminder_hours: DEFAULT_REMINDER_HOURS,
                };
                if let Ok(sent) = report_component_signal(backend, &signal) {
                    tally(sent);
                }
            }
        }
    }

    report.heartbeat_sent = ping_ops_heartbeat();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_alert_reminder_and_recovery_subjects() {
        let base = IncidentTransition {
            action: "alert".to_owned(),
            fingerprint: "ops:username_moderation_llm:alert:2026-12-03T19:00:00Z".to_owned(),
            component_key: "username_moderation_llm".to_owned(),
            severity: "warning".to_owned(),
            title: "Username LLM moderation failed".to_owned(),
            error: Some("OpenAI username moderation returned HTTP 503".to_owned()),
            consecutive_failures: 1,
            opened_at: Some("2026-12-03T19:00:00Z".to_owned()),
        };
        assert_eq!(
            build_lifecycle_alert(&base).title,
            "[Spellwake ALERT] Username LLM moderation failed"
        );

        let reminder = IncidentTransition {
            action: "reminder".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            build_lifecycle_alert(&reminder).title,
            "[Spellwake STILL FAILING] Username LLM moderation failed"
        );

        let recovered = IncidentTransition {
            action: "recovered".to_owned(),
            error: None,
            consecutive_failures: 0,
            ..base
        };
        let recovered_alert = build_lifecycle_alert(&recovered);
        assert_eq!(
            recovered_alert.title,
            "[Spellwake RECOVERED] Username LLM moderation failed"
        );
        assert!(recovered_alert.body_markdown.contains("healthy"));
    }
}
