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
        AlertDispatcherConfig, AlertKind, AlertSeverity, OperatorAlert, dispatch_custom_html_email,
        dispatch_email_alert, ping_ops_heartbeat, sanitize_public_error_summary,
    },
    backend::BackendClient,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
    pub daily_digest_email_id: Option<String>,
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

fn escape_digest_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Format and dispatch the daily operator pulse email (platform growth & matches,
/// 24h + 7d scheduled event attendance including unfired/canceled slots, 7d economy/
/// anti-abuse telemetry, and 24h centralized ops log summary) via Resend with a
/// per-UTC-day idempotency fingerprint.
///
/// # Errors
/// Returns a safe error summary if Resend dispatch fails.
pub(crate) fn run_daily_ops_digest(backend: &BackendClient) -> Result<Option<String>, String> {
    let alert_cfg = AlertDispatcherConfig::from_env();
    if !alert_cfg.resend_configured() {
        tracing::warn!(
            "daily ops digest email skipped because RESEND_API_KEY or ALERT_EMAIL_TO is unset"
        );
        return Ok(None);
    }

    let now = Utc::now();
    let date_utc = now.format("%Y-%m-%d").to_string();
    let now_utc = now.format("%Y-%m-%dT%H:%M:%SZ").to_string();

    let activity_24h: Value = backend
        .rpc("read_platform_activity_report", &json!({ "p_days": 1 }))
        .map_err(|err| format!("read_platform_activity_report(1d) failed: {err}"))?;
    let activity_7d: Value = backend
        .rpc("read_platform_activity_report", &json!({ "p_days": 7 }))
        .map_err(|err| format!("read_platform_activity_report(7d) failed: {err}"))?;
    let attendance_24h: Value = backend
        .rpc("read_event_attendance_report", &json!({ "p_days": 1 }))
        .map_err(|err| format!("read_event_attendance_report(1d) failed: {err}"))?;
    let attendance_7d: Value = backend
        .rpc("read_event_attendance_report", &json!({ "p_days": 7 }))
        .map_err(|err| format!("read_event_attendance_report(7d) failed: {err}"))?;
    let economy_7d: Value = backend
        .rpc("read_economy_telemetry_report", &json!({ "p_days": 7 }))
        .map_err(|err| format!("read_economy_telemetry_report(7d) failed: {err}"))?;
    let log_feed_24h: Value = backend
        .rpc(
            "read_ops_log_feed",
            &json!({ "p_hours": 24, "p_limit": 20 }),
        )
        .map_err(|err| format!("read_ops_log_feed(24h) failed: {err}"))?;

    let (alert, html) = build_daily_digest_email(
        &date_utc,
        &now_utc,
        &activity_24h,
        &activity_7d,
        &attendance_24h,
        &attendance_7d,
        &economy_7d,
        &log_feed_24h,
    );
    dispatch_custom_html_email(&alert_cfg, &alert, &html).map_err(|err| err.to_string())
}

/// Build the `[Spellwake DAILY]` plain-text `OperatorAlert` and rich Obsidian-and-gold
/// HTML body from the daily telemetry RPC snapshots.
#[must_use]
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn build_daily_digest_email(
    date_utc: &str,
    now_utc: &str,
    activity_24h: &Value,
    activity_7d: &Value,
    attendance_24h: &Value,
    attendance_7d: &Value,
    economy_7d: &Value,
    log_feed_24h: &Value,
) -> (OperatorAlert, String) {
    let u64_at = |root: &Value, path: &[&str]| -> u64 {
        let mut cur = root;
        for key in path {
            cur = cur.get(*key).unwrap_or(&Value::Null);
        }
        cur.as_u64().unwrap_or(0)
    };
    let f64_at = |root: &Value, path: &[&str]| -> f64 {
        let mut cur = root;
        for key in path {
            cur = cur.get(*key).unwrap_or(&Value::Null);
        }
        cur.as_f64().unwrap_or(0.0)
    };

    let total_accounts = u64_at(activity_7d, &["totalActiveAccounts"]);
    let signups_24h = u64_at(activity_24h, &["newSignups"]);
    let signups_7d = u64_at(activity_7d, &["newSignups"]);
    let dau = u64_at(activity_24h, &["activeAccounts"]);
    let wau = u64_at(activity_7d, &["activeAccounts"]);
    let matches_24h = u64_at(activity_24h, &["completedMatches"]);
    let comp_matches_24h = u64_at(activity_24h, &["competitiveMatches"]);
    let matches_7d = u64_at(activity_7d, &["completedMatches"]);
    let comp_matches_7d = u64_at(activity_7d, &["competitiveMatches"]);

    let fired_24h = u64_at(attendance_24h, &["summary", "firedCount"]);
    let fired_organic_24h = u64_at(attendance_24h, &["summary", "firedOrganicCount"]);
    let fired_ai_24h = u64_at(attendance_24h, &["summary", "firedWithAiFillCount"]);
    let ai_bots_24h = u64_at(attendance_24h, &["summary", "totalSystemAiBotsFilled"]);
    let canceled_24h = u64_at(attendance_24h, &["summary", "canceledCount"]);
    let failed_zero_24h = if attendance_24h
        .pointer("/summary/failedZeroHumansCount")
        .is_some()
    {
        u64_at(attendance_24h, &["summary", "failedZeroHumansCount"])
    } else {
        canceled_24h
    };
    let entrants_24h = u64_at(attendance_24h, &["summary", "totalHumanEntrants"]);
    let uniques_24h = u64_at(attendance_24h, &["summary", "uniqueHumanAccounts"]);

    let fired_7d = u64_at(attendance_7d, &["summary", "firedCount"]);
    let fired_organic_7d = u64_at(attendance_7d, &["summary", "firedOrganicCount"]);
    let fired_ai_7d = u64_at(attendance_7d, &["summary", "firedWithAiFillCount"]);
    let ai_bots_7d = u64_at(attendance_7d, &["summary", "totalSystemAiBotsFilled"]);
    let kicked_7d = u64_at(attendance_7d, &["summary", "totalUnreadyKicked"]);
    let canceled_7d = u64_at(attendance_7d, &["summary", "canceledCount"]);
    let failed_zero_7d = if attendance_7d
        .pointer("/summary/failedZeroHumansCount")
        .is_some()
    {
        u64_at(attendance_7d, &["summary", "failedZeroHumansCount"])
    } else {
        canceled_7d
    };
    let entrants_7d = u64_at(attendance_7d, &["summary", "totalHumanEntrants"]);
    let uniques_7d = u64_at(attendance_7d, &["summary", "uniqueHumanAccounts"]);
    let avg_fired_7d = f64_at(attendance_7d, &["summary", "avgPlayersPerFired"]);

    let trade_funnels = u64_at(economy_7d, &["counts", "tradeFunnels"]);
    let thin_drains = u64_at(economy_7d, &["counts", "thinMarketDrains"]);
    let pred_funnels = u64_at(economy_7d, &["counts", "predictionFunnels"]);

    let critical_logs = u64_at(log_feed_24h, &["counts", "critical"]);
    let warning_logs = u64_at(log_feed_24h, &["counts", "warning"]);
    let bug_reports = u64_at(log_feed_24h, &["counts", "bugReports"]);
    let cron_failures = u64_at(log_feed_24h, &["counts", "cronFailures"]);

    let mut top_slots_md = String::new();
    let mut top_slots_rows = String::new();
    if let Some(slots) = attendance_7d.get("bySlot").and_then(Value::as_array) {
        for slot in slots.iter().take(8) {
            let key = slot
                .get("slotKey")
                .and_then(Value::as_str)
                .unwrap_or("slot");
            let title = slot.get("title").and_then(Value::as_str).unwrap_or(key);
            let time_et = slot.get("timeEt").and_then(Value::as_str).unwrap_or("");
            let fired = slot.get("fired").and_then(Value::as_u64).unwrap_or(0);
            let canceled = slot.get("canceled").and_then(Value::as_u64).unwrap_or(0);
            let total_players = slot
                .get("totalPlayers")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let avg_players = slot
                .get("avgPlayers")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            top_slots_md.push_str(&format!(
                "- {title} ({time_et}): {fired} fired / {canceled} canceled, {total_players} entrants (avg {avg_players:.1})\n"
            ));
            let safe_title = escape_digest_html(title);
            let safe_time = escape_digest_html(time_et);
            top_slots_rows.push_str(&format!(
                "<tr>\
                 <td style=\"padding:8px 10px;border-bottom:1px solid #262936;color:#f4f0e6;font-size:13px;\"><strong>{safe_title}</strong><br><span style=\"color:#9aa0b4;font-size:11px;\">{safe_time}</span></td>\
                 <td style=\"padding:8px 10px;border-bottom:1px solid #262936;text-align:right;color:#7bd88f;font-size:13px;font-variant-numeric:tabular-nums;\">{fired}</td>\
                 <td style=\"padding:8px 10px;border-bottom:1px solid #262936;text-align:right;color:#e07a7a;font-size:13px;font-variant-numeric:tabular-nums;\">{canceled}</td>\
                 <td style=\"padding:8px 10px;border-bottom:1px solid #262936;text-align:right;color:#f4f0e6;font-size:13px;font-variant-numeric:tabular-nums;\">{total_players}</td>\
                 <td style=\"padding:8px 10px;border-bottom:1px solid #262936;text-align:right;color:#c9c2b2;font-size:13px;font-variant-numeric:tabular-nums;\">{avg_players:.1}</td>\
                 </tr>"
            ));
        }
    }
    if top_slots_md.is_empty() {
        top_slots_md.push_str("- No scheduled events completed in the last 7 days.\n");
        top_slots_rows.push_str(
            "<tr><td colspan=\"5\" style=\"padding:12px 10px;color:#8b90a3;font-size:13px;\">No scheduled events in the last 7 days.</td></tr>",
        );
    }

    let mut unfired_md = String::new();
    let mut unfired_rows = String::new();
    if let Some(slots) = attendance_7d.get("unfiredSlots").and_then(Value::as_array) {
        for slot in slots.iter().take(8) {
            let key = slot
                .get("slotKey")
                .and_then(Value::as_str)
                .unwrap_or("slot");
            let title = slot.get("title").and_then(Value::as_str).unwrap_or(key);
            let time_et = slot.get("timeEt").and_then(Value::as_str).unwrap_or("");
            let canceled = slot.get("canceled").and_then(Value::as_u64).unwrap_or(0);
            let total_players = slot
                .get("totalPlayers")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            unfired_md.push_str(&format!(
                "- {title} ({time_et}): {canceled} canceled, {total_players} entrants\n"
            ));
            let safe_title = escape_digest_html(title);
            let safe_time = escape_digest_html(time_et);
            unfired_rows.push_str(&format!(
                "<tr>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;color:#e5dfd2;font-size:13px;\"><strong>{safe_title}</strong></td>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;color:#9aa0b4;font-size:12px;\">{safe_time}</td>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;text-align:right;color:#e07a7a;font-size:13px;font-variant-numeric:tabular-nums;\">{canceled}</td>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;text-align:right;color:#c9c2b2;font-size:13px;font-variant-numeric:tabular-nums;\">{total_players}</td>\
                 </tr>"
            ));
        }
    }
    if unfired_md.is_empty() {
        unfired_md.push_str("- Every scheduled slot fired cleanly in the last 7 days.\n");
        unfired_rows.push_str(
            "<tr><td colspan=\"4\" style=\"padding:12px 10px;color:#7bd88f;font-size:13px;\">Every scheduled slot fired cleanly in the last 7 days.</td></tr>",
        );
    }

    let mut ai_fill_md = String::new();
    let mut ai_fill_rows = String::new();
    if let Some(filled_events) = attendance_7d
        .get("aiFilledEvents")
        .and_then(Value::as_array)
    {
        for ev in filled_events.iter().take(25) {
            let title = ev
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Scheduled Event");
            let time_et = ev.get("timeEt").and_then(Value::as_str).unwrap_or("");
            let humans = ev.get("humanEntrants").and_then(Value::as_u64).unwrap_or(0);
            let min_seats = ev.get("minSeats").and_then(Value::as_u64).unwrap_or(0);
            let bots = ev.get("aiBotsFilled").and_then(Value::as_u64).unwrap_or(0);
            let kicked = ev.get("unreadyKicked").and_then(Value::as_u64).unwrap_or(0);
            ai_fill_md.push_str(&format!(
                "- {title} ({time_et}): {humans} human(s) + {bots} Advanced AI bot(s) to reach min {min_seats} ({kicked} unready booted)\n"
            ));
            let safe_title = escape_digest_html(title);
            let safe_time = escape_digest_html(time_et);
            ai_fill_rows.push_str(&format!(
                "<tr>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;color:#f4f0e6;font-size:13px;\"><strong>{safe_title}</strong><br><span style=\"color:#9aa0b4;font-size:11px;\">{safe_time}</span></td>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;text-align:right;color:#e5dfd2;font-size:13px;font-variant-numeric:tabular-nums;\">{humans}</td>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;text-align:right;color:#9aa0b4;font-size:13px;font-variant-numeric:tabular-nums;\">{min_seats}</td>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;text-align:right;color:#f2c97d;font-weight:700;font-size:13px;font-variant-numeric:tabular-nums;\">{bots}</td>\
                 <td style=\"padding:7px 10px;border-bottom:1px solid #262936;text-align:right;color:#c9c2b2;font-size:13px;font-variant-numeric:tabular-nums;\">{kicked}</td>\
                 </tr>"
            ));
        }
    }
    if ai_fill_md.is_empty() {
        ai_fill_md.push_str(
            "- No system-hosted events required Advanced AI seat backfill in the last 7 days.\n",
        );
        ai_fill_rows.push_str(
            "<tr><td colspan=\"5\" style=\"padding:12px 10px;color:#7bd88f;font-size:13px;\">No system events required Advanced AI backfill in the last 7 days.</td></tr>",
        );
    }

    let mut recent_logs_md = String::new();
    let mut recent_logs_html = String::new();
    if let Some(entries) = log_feed_24h.get("entries").and_then(Value::as_array) {
        for entry in entries.iter().take(10) {
            let sev = entry
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("info");
            if sev == "info" {
                continue;
            }
            let src = entry.get("source").and_then(Value::as_str).unwrap_or("ops");
            let title = entry.get("title").and_then(Value::as_str).unwrap_or("");
            let msg = entry.get("message").and_then(Value::as_str).unwrap_or("");
            recent_logs_md.push_str(&format!("- **[{sev}] `{src}`** {title}: {msg}\n"));
            let (badge_bg, badge_fg) = if sev == "critical" {
                ("#3b1d22", "#f58a8a")
            } else {
                ("#382c16", "#f2c97d")
            };
            let safe_sev = escape_digest_html(&sev.to_uppercase());
            let safe_src = escape_digest_html(src);
            let safe_title = escape_digest_html(title);
            let safe_msg = escape_digest_html(msg);
            recent_logs_html.push_str(&format!(
                "<div style=\"padding:9px 12px;margin-bottom:8px;background:#13151d;border:1px solid #262936;border-radius:8px;\">\
                 <span style=\"display:inline-block;padding:2px 7px;border-radius:999px;background:{badge_bg};color:{badge_fg};font-size:10px;font-weight:700;letter-spacing:0.04em;margin-right:6px;\">{safe_sev}</span>\
                 <span style=\"color:#9aa0b4;font-size:11px;font-family:monospace;\">{safe_src}</span>\
                 <div style=\"margin-top:4px;color:#f4f0e6;font-size:13px;font-weight:600;\">{safe_title}</div>\
                 <div style=\"margin-top:2px;color:#b8b2a4;font-size:12px;line-height:1.45;\">{safe_msg}</div>\
                 </div>"
            ));
        }
    }
    if recent_logs_md.is_empty() {
        recent_logs_md
            .push_str("- No critical/warning ops events or open bug reports in the last 24h.\n");
        recent_logs_html.push_str(
            "<div style=\"padding:10px 12px;background:#13151d;border:1px solid #262936;border-radius:8px;color:#7bd88f;font-size:13px;\">All clear — no critical/warning incidents or open bug reports in the last 24h.</div>",
        );
    }

    let has_warnings = critical_logs > 0 || trade_funnels > 0 || thin_drains > 0;
    let severity = if has_warnings {
        AlertSeverity::Warning
    } else {
        AlertSeverity::Info
    };
    let (status_pill_bg, status_pill_fg, status_pill_text) = if critical_logs > 0 {
        ("#3b1d22", "#f58a8a", "ATTENTION NEEDED")
    } else if has_warnings {
        ("#382c16", "#f2c97d", "WARNINGS PRESENT")
    } else {
        ("#183324", "#7bd88f", "ALL SYSTEMS NOMINAL")
    };

    let econ_color = |n: u64| if n > 0 { "#f2c97d" } else { "#7bd88f" };
    let safe_date = escape_digest_html(date_utc);
    let safe_now = escape_digest_html(now_utc);

    let html = format!(
        "<!doctype html><html><body style=\"margin:0;padding:24px;background:#0d0f15;color:#ece7dc;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;\">\
         <div style=\"max-width:680px;margin:0 auto;background:#161922;border:1px solid #2a2e3d;border-radius:12px;overflow:hidden;\">\
           <div style=\"padding:20px 24px;background:linear-gradient(180deg,#1d212e 0%,#161922 100%);border-bottom:1px solid #2a2e3d;\">\
             <div style=\"display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap;\">\
               <div>\
                 <div style=\"font-size:11px;letter-spacing:0.1em;text-transform:uppercase;color:#d6b36a;font-weight:700;\">Spellwake Daily Pulse</div>\
                 <h1 style=\"margin:4px 0 0 0;font-size:20px;color:#f6f1e6;\">{safe_date}</h1>\
               </div>\
               <span style=\"display:inline-block;padding:5px 11px;border-radius:999px;background:{status_pill_bg};color:{status_pill_fg};font-size:11px;font-weight:700;letter-spacing:0.05em;\">{status_pill_text}</span>\
             </div>\
             <div style=\"margin-top:6px;font-size:12px;color:#8b90a3;\">Generated {safe_now} &middot; {total_accounts} total active accounts</div>\
           </div>\
           <div style=\"padding:20px 24px;\">\
             <table role=\"presentation\" width=\"100%\" cellspacing=\"0\" cellpadding=\"0\" style=\"border-collapse:separate;border-spacing:8px 0;margin:0 -8px 20px -8px;\">\
               <tr>\
                 <td width=\"25%\" style=\"background:#11131b;border:1px solid #262936;border-radius:8px;padding:12px;\">\
                   <div style=\"font-size:11px;color:#8b90a3;text-transform:uppercase;letter-spacing:0.04em;\">New Signups</div>\
                   <div style=\"margin-top:4px;font-size:22px;font-weight:700;color:#f6f1e6;font-variant-numeric:tabular-nums;\">{signups_24h}</div>\
                   <div style=\"margin-top:2px;font-size:11px;color:#9aa0b4;\">24h &middot; {signups_7d} in 7d</div>\
                 </td>\
                 <td width=\"25%\" style=\"background:#11131b;border:1px solid #262936;border-radius:8px;padding:12px;\">\
                   <div style=\"font-size:11px;color:#8b90a3;text-transform:uppercase;letter-spacing:0.04em;\">Active Users</div>\
                   <div style=\"margin-top:4px;font-size:22px;font-weight:700;color:#f6f1e6;font-variant-numeric:tabular-nums;\">{dau}</div>\
                   <div style=\"margin-top:2px;font-size:11px;color:#9aa0b4;\">DAU &middot; {wau} WAU</div>\
                 </td>\
                 <td width=\"25%\" style=\"background:#11131b;border:1px solid #262936;border-radius:8px;padding:12px;\">\
                   <div style=\"font-size:11px;color:#8b90a3;text-transform:uppercase;letter-spacing:0.04em;\">Matches</div>\
                   <div style=\"margin-top:4px;font-size:22px;font-weight:700;color:#f6f1e6;font-variant-numeric:tabular-nums;\">{matches_24h}</div>\
                   <div style=\"margin-top:2px;font-size:11px;color:#9aa0b4;\">{comp_matches_24h} ranked &middot; {matches_7d} in 7d</div>\
                 </td>\
                 <td width=\"25%\" style=\"background:#11131b;border:1px solid #262936;border-radius:8px;padding:12px;\">\
                   <div style=\"font-size:11px;color:#8b90a3;text-transform:uppercase;letter-spacing:0.04em;\">Events Fired</div>\
                   <div style=\"margin-top:4px;font-size:22px;font-weight:700;color:#f3d28f;font-variant-numeric:tabular-nums;\">{fired_24h}<span style=\"font-size:13px;color:#8b90a3;font-weight:500;\">/{total_24h}</span></div>\
                   <div style=\"margin-top:2px;font-size:11px;color:#9aa0b4;\">24h &middot; {fired_7d} fired (7d)</div>\
                 </td>\
               </tr>\
             </table>\
             <h2 style=\"margin:0 0 8px 0;font-size:13px;letter-spacing:0.06em;text-transform:uppercase;color:#d6b36a;\">Scheduled Event Attendance</h2>\
             <div style=\"margin-bottom:12px;font-size:13px;color:#c9c2b2;\">24h: <strong style=\"color:#f6f1e6;\">{entrants_24h}</strong> entrants ({uniques_24h} unique) &middot; <strong style=\"color:#e07a7a;\">{failed_zero_24h}</strong> failed (0 humans) &middot; <strong style=\"color:#f2c97d;\">{fired_ai_24h}</strong> AI-filled ({ai_bots_24h} Advanced bots)<br>7d: <strong style=\"color:#f6f1e6;\">{entrants_7d}</strong> entrants ({uniques_7d} unique, avg <strong style=\"color:#f6f1e6;\">{avg_fired_7d:.1}</strong>/fired) &middot; {fired_organic_7d} organic / {fired_ai_7d} AI-filled ({ai_bots_7d} bots) / {failed_zero_7d} failed (0 humans)</div>\
             <table width=\"100%\" cellspacing=\"0\" cellpadding=\"0\" style=\"border-collapse:collapse;background:#11131b;border:1px solid #262936;border-radius:8px;overflow:hidden;margin-bottom:18px;\">\
               <thead><tr style=\"background:#1b1e2a;\">\
                 <th align=\"left\" style=\"padding:8px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Top Slots (7d)</th>\
                 <th align=\"right\" style=\"padding:8px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Fired</th>\
                 <th align=\"right\" style=\"padding:8px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Canc.</th>\
                 <th align=\"right\" style=\"padding:8px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Entrants</th>\
                 <th align=\"right\" style=\"padding:8px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Avg</th>\
               </tr></thead>\
               <tbody>{top_slots_rows}</tbody>\
             </table>\
             <h2 style=\"margin:0 0 8px 0;font-size:13px;letter-spacing:0.06em;text-transform:uppercase;color:#f2c97d;\">System Advanced AI Backfills (7d)</h2>\
             <div style=\"margin-bottom:10px;font-size:12px;color:#9aa0b4;\">24h: <strong style=\"color:#f2c97d;\">{fired_ai_24h}</strong> events ({ai_bots_24h} Advanced bots) &middot; 7d: <strong style=\"color:#f2c97d;\">{fired_ai_7d}</strong> events ({ai_bots_7d} Advanced bots) &middot; Failed (0 humans): <strong style=\"color:#e07a7a;\">{failed_zero_24h}</strong> (24h) / <strong style=\"color:#e07a7a;\">{failed_zero_7d}</strong> (7d) &middot; Unready booted (7d): <strong style=\"color:#f6f1e6;\">{kicked_7d}</strong></div>\
             <table width=\"100%\" cellspacing=\"0\" cellpadding=\"0\" style=\"border-collapse:collapse;background:#11131b;border:1px solid #262936;border-radius:8px;overflow:hidden;margin-bottom:20px;\">\
               <thead><tr style=\"background:#1b1e2a;\">\
                 <th align=\"left\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Event</th>\
                 <th align=\"right\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Humans</th>\
                 <th align=\"right\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Min</th>\
                 <th align=\"right\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">AI Bots</th>\
                 <th align=\"right\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Booted</th>\
               </tr></thead>\
               <tbody>{ai_fill_rows}</tbody>\
             </table>\
             <h2 style=\"margin:0 0 8px 0;font-size:13px;letter-spacing:0.06em;text-transform:uppercase;color:#e07a7a;\">Failed (0 Humans) / Canceled Slots (7d)</h2>\
             <table width=\"100%\" cellspacing=\"0\" cellpadding=\"0\" style=\"border-collapse:collapse;background:#11131b;border:1px solid #262936;border-radius:8px;overflow:hidden;margin-bottom:20px;\">\
               <thead><tr style=\"background:#1b1e2a;\">\
                 <th align=\"left\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Event</th>\
                 <th align=\"left\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Time (ET)</th>\
                 <th align=\"right\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Canceled</th>\
                 <th align=\"right\" style=\"padding:7px 10px;font-size:11px;text-transform:uppercase;letter-spacing:0.04em;color:#8b90a3;\">Entrants</th>\
               </tr></thead>\
               <tbody>{unfired_rows}</tbody>\
             </table>\
             <h2 style=\"margin:0 0 8px 0;font-size:13px;letter-spacing:0.06em;text-transform:uppercase;color:#d6b36a;\">Economy &amp; Anti-Abuse Telemetry (7d)</h2>\
             <table role=\"presentation\" width=\"100%\" cellspacing=\"0\" cellpadding=\"0\" style=\"border-collapse:separate;border-spacing:8px 0;margin:0 -8px 20px -8px;\">\
               <tr>\
                 <td width=\"33.3%\" style=\"background:#11131b;border:1px solid #262936;border-radius:8px;padding:10px 12px;\">\
                   <div style=\"font-size:11px;color:#8b90a3;\">Trade Funnels</div>\
                   <div style=\"margin-top:3px;font-size:18px;font-weight:700;color:{trade_col};\">{trade_funnels}</div>\
                 </td>\
                 <td width=\"33.3%\" style=\"background:#11131b;border:1px solid #262936;border-radius:8px;padding:10px 12px;\">\
                   <div style=\"font-size:11px;color:#8b90a3;\">Thin-Market Alt Drains</div>\
                   <div style=\"margin-top:3px;font-size:18px;font-weight:700;color:{thin_col};\">{thin_drains}</div>\
                 </td>\
                 <td width=\"33.3%\" style=\"background:#11131b;border:1px solid #262936;border-radius:8px;padding:10px 12px;\">\
                   <div style=\"font-size:11px;color:#8b90a3;\">Prediction Funnels</div>\
                   <div style=\"margin-top:3px;font-size:18px;font-weight:700;color:{pred_col};\">{pred_funnels}</div>\
                 </td>\
               </tr>\
             </table>\
             <h2 style=\"margin:0 0 8px 0;font-size:13px;letter-spacing:0.06em;text-transform:uppercase;color:#d6b36a;\">Centralized Ops Log Feed (24h)</h2>\
             <div style=\"margin-bottom:10px;font-size:12px;color:#9aa0b4;\">Critical: <strong style=\"color:#f6f1e6;\">{critical_logs}</strong> &middot; Warning: <strong style=\"color:#f6f1e6;\">{warning_logs}</strong> &middot; Cron failures: <strong style=\"color:#f6f1e6;\">{cron_failures}</strong> &middot; Bug reports: <strong style=\"color:#f6f1e6;\">{bug_reports}</strong></div>\
             {recent_logs_html}\
             <div style=\"margin-top:18px;padding-top:14px;border-top:1px solid #262936;font-size:11px;color:#7c8194;line-height:1.7;font-family:monospace;\">\
               SELECT app.read_ops_log_feed(24, 100);<br>\
               SELECT app.read_event_attendance_report(7);<br>\
               SELECT app.read_platform_activity_report(7);<br>\
               SELECT app.read_economy_telemetry_report(7);\
             </div>\
           </div>\
         </div></body></html>",
        total_24h = fired_24h + canceled_24h,
        trade_col = econ_color(trade_funnels),
        thin_col = econ_color(thin_drains),
        pred_col = econ_color(pred_funnels),
    );

    let alert = OperatorAlert {
        fingerprint: format!("ops:daily-digest:{date_utc}"),
        kind: AlertKind::OpsSyncFailure,
        severity,
        title: format!("[Spellwake DAILY] Ops, Attendance & Economy Pulse ({date_utc})"),
        summary: format!(
            "Signups: {signups_24h} (24h) / {signups_7d} (7d); DAU/WAU: {dau}/{wau}; \
             Matches: {matches_24h} ({comp_matches_24h} ranked); \
             Events: {fired_24h} fired ({fired_organic_24h} organic, {fired_ai_24h} AI-filled with {ai_bots_24h} Advanced bots) / {failed_zero_24h} failed with 0 humans ({entrants_24h} entrants); \
             Economy flags (7d): {trade_funnels} trade, {thin_drains} thin-market, {pred_funnels} prediction; \
             Ops (24h): {critical_logs} critical, {bug_reports} bugs."
        ),
        body_markdown: format!(
            "## Spellwake Daily Pulse ({date_utc})\n\n\
             - **Generated (UTC):** `{now_utc}`\n\
             - **Total active accounts:** {total_accounts}\n\n\
             ### Platform Growth & Matches\n\
             - **New signups:** {signups_24h} (24h) / {signups_7d} (7d)\n\
             - **Active accounts:** {dau} DAU / {wau} WAU\n\
             - **Completed matches:** {matches_24h} ({comp_matches_24h} ranked) in 24h / {matches_7d} ({comp_matches_7d} ranked) in 7d\n\n\
             ### Scheduled Event Attendance & System AI Backfill\n\
             - **Last 24h:** {fired_24h} fired ({fired_organic_24h} organic, {fired_ai_24h} with System AI fill using {ai_bots_24h} Advanced bots), {failed_zero_24h} failed with 0 humans ({canceled_24h} total canceled), {entrants_24h} entrants ({uniques_24h} unique accounts)\n\
             - **Last 7d:** {fired_7d} fired ({fired_organic_7d} organic, {fired_ai_7d} with System AI fill using {ai_bots_7d} Advanced bots), {failed_zero_7d} failed with 0 humans ({canceled_7d} total canceled), {kicked_7d} unready booted, {entrants_7d} entrants ({uniques_7d} unique accounts, avg {avg_fired_7d:.1}/fired)\n\n\
             **System Advanced AI Backfills (7d):**\n\
             {ai_fill_md}\n\
             **Top Slots (7d):**\n\
             {top_slots_md}\n\
             **Failed (0 Humans) / Canceled Slots (7d):**\n\
             {unfired_md}\n\
             ### Economy & Anti-Abuse Telemetry (7d)\n\
             - **Direct trade funnels flagged:** {trade_funnels}\n\
             - **Thin-market alt drains flagged:** {thin_drains}\n\
             - **Lopsided prediction funnels flagged:** {pred_funnels}\n\n\
             ### Centralized Ops Log Summary (24h)\n\
             - **Critical:** {critical_logs} | **Warning:** {warning_logs} | **Cron failures:** {cron_failures} | **Bug reports:** {bug_reports}\n\
             {recent_logs_md}"
        ),
    };

    (alert, html)
}

/// Run the scheduled 5-minute ops health sweep across sync domains, `pg_cron` jobs,
/// and active runtime incidents, optionally sending the daily pulse digest, then
/// ping `OPS_HEARTBEAT_URL` if configured.
///
/// # Errors
/// Returns a safe error summary if reading the health snapshot fails.
pub(crate) fn run_ops_health_sweep(
    backend: &BackendClient,
    test_email: bool,
    daily_digest: bool,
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

    if daily_digest {
        report.daily_digest_email_id = run_daily_ops_digest(backend)?;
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

    #[test]
    fn daily_digest_reports_zero_human_failures_and_system_ai_backfills() {
        let activity = json!({
            "totalActiveAccounts": 42,
            "newSignups": 3,
            "activeAccounts": 12,
            "completedMatches": 18,
            "competitiveMatches": 9
        });
        let attendance_24h = json!({
            "summary": {
                "firedCount": 3,
                "firedOrganicCount": 1,
                "firedWithAiFillCount": 2,
                "totalSystemAiBotsFilled": 9,
                "failedZeroHumansCount": 1,
                "canceledCount": 1,
                "totalHumanEntrants": 15,
                "uniqueHumanAccounts": 10
            }
        });
        let attendance_7d = json!({
            "summary": {
                "firedCount": 10,
                "firedOrganicCount": 7,
                "firedWithAiFillCount": 3,
                "totalSystemAiBotsFilled": 14,
                "totalUnreadyKicked": 4,
                "failedZeroHumansCount": 2,
                "canceledCount": 2,
                "totalHumanEntrants": 64,
                "uniqueHumanAccounts": 24,
                "avgPlayersPerFired": 6.4
            },
            "aiFilledEvents": [
                {
                    "title": "Friday Night Draft",
                    "timeEt": "Fri 7:00 PM ET",
                    "humanEntrants": 1,
                    "minSeats": 8,
                    "aiBotsFilled": 7,
                    "unreadyKicked": 0
                },
                {
                    "title": "Modern Showcase",
                    "timeEt": "Sat 2:00 PM ET",
                    "humanEntrants": 6,
                    "minSeats": 8,
                    "aiBotsFilled": 2,
                    "unreadyKicked": 4
                }
            ],
            "bySlot": [],
            "unfiredSlots": []
        });
        let economy = json!({ "counts": { "tradeFunnels": 0, "thinMarketDrains": 0, "predictionFunnels": 0 } });
        let logs = json!({ "counts": { "critical": 0, "warning": 0, "cronFailures": 0, "bugReports": 0 }, "entries": [] });

        let (alert, html) = build_daily_digest_email(
            "2026-12-12",
            "2026-12-12T13:00:00Z",
            &activity,
            &activity,
            &attendance_24h,
            &attendance_7d,
            &economy,
            &logs,
        );

        assert!(alert.summary.contains("2 AI-filled with 9 Advanced bots"));
        assert!(alert.summary.contains("1 failed with 0 humans"));
        assert!(alert.body_markdown.contains(
            "Friday Night Draft (Fri 7:00 PM ET): 1 human(s) + 7 Advanced AI bot(s) to reach min 8"
        ));
        assert!(
            alert
                .body_markdown
                .contains("Modern Showcase (Sat 2:00 PM ET): 6 human(s) + 2 Advanced AI bot(s) to reach min 8 (4 unready booted)")
        );
        assert!(html.contains("System Advanced AI Backfills (7d)"));
        assert!(html.contains("Friday Night Draft"));
        assert!(html.contains("Modern Showcase"));
    }
}
