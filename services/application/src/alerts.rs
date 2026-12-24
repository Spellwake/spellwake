//! Deduplicated operational & WotC-drift alerting via Resend email and GitHub Issues.
//!
//! Follows the shared Quzzar Resend convention (`RESEND_API_KEY`, `EMAIL_FROM`,
//! `EMAIL_REPLY_TO`, `ALERT_EMAIL_TO`, `Idempotency-Key` header) so every alert
//! fingerprint opens at most one GitHub Issue and delivers at most one Resend email.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::Duration;

/// Number of consecutive live sync failures before triggering an ops alert.
pub const OPS_FAILURE_ALERT_THRESHOLD: u32 = 2;

/// Default Resend endpoint.
pub const RESEND_API_URL: &str = "https://api.resend.com/emails";

/// Default sender address when `EMAIL_FROM` is unset.
pub const DEFAULT_ALERT_EMAIL_FROM: &str = "Spellwake Alerts <spellwake@notifs.aaroncassar.com>";

/// Classification of an automated operator alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    WotcDrift,
    OpsSyncFailure,
    SystemOverload,
}

impl AlertKind {
    /// GitHub Issue label assigned to alerts of this kind.
    #[must_use]
    pub const fn github_label(self) -> &'static str {
        match self {
            Self::WotcDrift => "wotc-drift",
            Self::OpsSyncFailure | Self::SystemOverload => "ops-alert",
        }
    }
}

/// Severity tag for an operator alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

/// Structured operator alert payload ready for deduplicated dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperatorAlert {
    /// Stable deduplication key (e.g. `ops-sync:scryfall_catalog:2026-11-29` or `wotc-drift:keyword:warp`).
    pub fingerprint: String,
    pub kind: AlertKind,
    pub severity: AlertSeverity,
    pub title: String,
    pub summary: String,
    pub body_markdown: String,
}

/// Environment-loaded credentials for Resend email & GitHub Issue creation.
/// Deliberately does not implement `Debug` or `Serialize` to keep secrets out of logs.
#[derive(Clone)]
pub struct AlertDispatcherConfig {
    resend_api_key: Option<String>,
    email_from: String,
    email_reply_to: Option<String>,
    alert_email_to: Option<String>,
    github_token: Option<String>,
    github_repository: Option<String>,
}

impl AlertDispatcherConfig {
    /// Load optional Resend and GitHub alerting credentials from environment variables.
    #[must_use]
    pub fn from_env() -> Self {
        let non_empty = |key: &str| {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        Self {
            resend_api_key: non_empty("RESEND_API_KEY"),
            email_from: non_empty("EMAIL_FROM")
                .unwrap_or_else(|| DEFAULT_ALERT_EMAIL_FROM.to_owned()),
            email_reply_to: non_empty("EMAIL_REPLY_TO"),
            alert_email_to: non_empty("ALERT_EMAIL_TO"),
            github_token: non_empty("GITHUB_TOKEN").or_else(|| non_empty("SPELLWAKE_GITHUB_TOKEN")),
            github_repository: non_empty("GITHUB_REPOSITORY")
                .or_else(|| Some("Spellwake/spellwake".to_owned())),
        }
    }

    /// Returns `true` when Resend email delivery is configured.
    #[must_use]
    pub fn resend_configured(&self) -> bool {
        self.resend_api_key.is_some() && self.alert_email_to.is_some()
    }

    /// Returns `true` when GitHub Issue dispatch is configured.
    #[must_use]
    pub fn github_configured(&self) -> bool {
        self.github_token.is_some() && self.github_repository.is_some()
    }
}

/// Outcome of dispatching a deduplicated operator alert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertDispatchReceipt {
    pub fingerprint: String,
    pub github_issue_number: Option<u64>,
    pub github_issue_url: Option<String>,
    pub github_issue_created: bool,
    pub resend_email_id: Option<String>,
}

/// Typed alert delivery error (exposes only safe status/reason text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertError {
    InvalidPayload(&'static str),
    Transport(&'static str),
    UpstreamStatus { provider: &'static str, status: u16 },
    InvalidResponse(&'static str),
}

impl fmt::Display for AlertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPayload(reason) => write!(f, "invalid alert payload: {reason}"),
            Self::Transport(reason) => write!(f, "alert transport error: {reason}"),
            Self::UpstreamStatus { provider, status } => {
                write!(f, "{provider} rejected alert request with HTTP {status}")
            }
            Self::InvalidResponse(reason) => write!(f, "invalid alert provider response: {reason}"),
        }
    }
}

impl std::error::Error for AlertError {}

/// Canonical HTML comment marker embedded in GitHub Issues for exact-match deduplication.
#[must_use]
pub fn alert_fingerprint_marker(fingerprint: &str) -> String {
    format!("<!-- spellwake-alert:{fingerprint} -->")
}

/// Compute a stable Resend `Idempotency-Key` header from an alert fingerprint.
#[must_use]
pub fn resend_idempotency_key(fingerprint: &str) -> String {
    let digest = Sha256::digest(fingerprint.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    format!("spellwake-alert-{}", &hex[..32])
}

/// Returns `true` when a sync domain has reached or crossed the consecutive-failure alert threshold.
#[must_use]
pub const fn should_alert_on_consecutive_failures(consecutive_failures: u32) -> bool {
    consecutive_failures >= OPS_FAILURE_ALERT_THRESHOLD
}

/// Redact URLs, bearer tokens, and verbose internals before posting an error summary to public GitHub.
#[must_use]
pub fn sanitize_public_error_summary(raw: &str) -> String {
    let first_line = raw.lines().next().unwrap_or("sync failed").trim();
    let mut cleaned = String::with_capacity(first_line.len().min(180));
    for token in first_line.split_whitespace() {
        if !cleaned.is_empty() {
            cleaned.push(' ');
        }
        if token.contains("://")
            || token.starts_with("sb_secret_")
            || token.starts_with("re_")
            || token.starts_with("ghp_")
            || token.starts_with("github_pat_")
        {
            cleaned.push_str("[redacted]");
        } else {
            cleaned.push_str(token);
        }
        if cleaned.len() >= 180 {
            break;
        }
    }
    if cleaned.is_empty() {
        "automated sync failure".to_owned()
    } else {
        cleaned.chars().take(180).collect()
    }
}

/// Build an `OperatorAlert` for a live sync domain failing consecutively.
#[must_use]
pub fn build_ops_sync_failure_alert(
    domain: &str,
    consecutive_failures: u32,
    utc_day: &str,
    error_summary: &str,
) -> OperatorAlert {
    let safe_error = sanitize_public_error_summary(error_summary);
    let fingerprint = format!("ops-sync:{domain}:{utc_day}");
    let marker = alert_fingerprint_marker(&fingerprint);
    let title = format!("[Spellwake Ops] Live sync `{domain}` failed ({utc_day})");
    let summary = format!(
        "Automated sync domain `{domain}` reached {consecutive_failures} consecutive failures."
    );
    let body_markdown = format!(
        "## Spellwake Live Automation Sync Failure\n\n\
         - **Domain:** `{domain}`\n\
         - **Consecutive failures:** `{consecutive_failures}`\n\
         - **Safe summary:** `{safe_error}`\n\n\
         ### Next Steps\n\
         1. Inspect private `app.automation_sync_state` and Fly logs for domain `{domain}`.\n\
         2. Confirm upstream API availability and credentials.\n\
         3. Once fixed, close this issue; the next successful sync automatically resets `consecutive_failures` to `0`.\n\n\
         {marker}\n"
    );
    OperatorAlert {
        fingerprint,
        kind: AlertKind::OpsSyncFailure,
        severity: AlertSeverity::Critical,
        title,
        summary,
        body_markdown,
    }
}

/// Build an `OperatorAlert` for a live production overload or game-state anomaly.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_system_overload_alert(
    category: &str,
    severity: AlertSeverity,
    machine_id: &str,
    region: &str,
    bucket_key: &str,
    headline: &str,
    diagnostics_markdown: &str,
) -> OperatorAlert {
    let safe_headline = sanitize_public_error_summary(headline);
    let fingerprint = format!("sys-overload:{category}:{machine_id}:{bucket_key}");
    let marker = alert_fingerprint_marker(&fingerprint);
    let sev_label = match severity {
        AlertSeverity::Critical => "CRITICAL",
        AlertSeverity::Warning => "WARNING",
        AlertSeverity::Info => "INFO",
    };
    let title =
        format!("[Spellwake {sev_label}] Prod overload ({category}) on {machine_id} ({region})");
    let summary = format!("{safe_headline} on machine `{machine_id}` (`{region}`).");
    let body_markdown = format!(
        "## Spellwake Production Overload Alert\n\n\
         - **Severity:** `{sev_label}`\n\
         - **Category:** `{category}`\n\
         - **Machine:** `{machine_id}` (`{region}`)\n\
         - **Summary:** {safe_headline}\n\n\
         ### Live Diagnostics\n\
         {diagnostics_markdown}\n\n\
         ### Next Steps\n\
         1. Inspect Fly logs for machine `{machine_id}` (`flyctl logs -a spellwake-api --instance {machine_id}`).\n\
         2. Check Supabase `Small` CPU / connection activity and Fly active machine count.\n\
         3. Review the recent failing routes and game-state error details logged above.\n\n\
         {marker}\n"
    );
    OperatorAlert {
        fingerprint,
        kind: AlertKind::SystemOverload,
        severity,
        title,
        summary,
        body_markdown,
    }
}

/// Render minimal clean HTML for Resend alert emails.
#[must_use]
pub fn render_alert_email_html(alert: &OperatorAlert, issue_url: Option<&str>) -> String {
    let escaped_title = escape_html(&alert.title);
    let escaped_summary = escape_html(&alert.summary);
    let escaped_body = escape_html(&alert.body_markdown);
    let issue_block = match issue_url {
        Some(url) => {
            let safe_url = escape_html(url);
            format!(
                "<p style=\"margin:16px 0;\"><a href=\"{safe_url}\" style=\"display:inline-block;padding:10px 16px;background:#c89f53;color:#111;text-decoration:none;font-weight:600;border-radius:6px;\">Open GitHub Issue</a></p>"
            )
        }
        None => String::new(),
    };
    format!(
        "<!doctype html><html><body style=\"font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;background:#121318;color:#ece7dc;padding:24px;\">\
         <div style=\"max-width:640px;margin:0 auto;background:#1a1c24;border:1px solid #2e3140;border-radius:10px;padding:24px;\">\
         <h2 style=\"margin:0 0 8px 0;color:#f3d28f;\">{escaped_title}</h2>\
         <p style=\"margin:0 0 16px 0;color:#d0c9bb;\">{escaped_summary}</p>\
         {issue_block}\
         <pre style=\"white-space:pre-wrap;background:#111319;border:1px solid #2a2d3a;border-radius:6px;padding:14px;color:#d8d2c5;font-size:13px;\">{escaped_body}</pre>\
         </div></body></html>"
    )
}

fn escape_html(input: &str) -> String {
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

#[derive(Deserialize)]
struct ResendReceipt {
    id: String,
}

#[derive(Deserialize)]
struct GitHubIssueReceipt {
    number: u64,
    html_url: String,
}

/// Dispatch an `OperatorAlert` to GitHub Issues (deduplicated) and Resend email.
///
/// If an open GitHub Issue already carries the exact fingerprint marker, returns early
/// without creating a duplicate issue or re-sending a Resend email (avoiding Resend HTTP 409).
///
/// # Errors
/// Returns `AlertError` when the payload is malformed or a configured upstream rejects delivery.
pub fn dispatch_operator_alert(
    config: &AlertDispatcherConfig,
    alert: &OperatorAlert,
) -> Result<AlertDispatchReceipt, AlertError> {
    if alert.fingerprint.trim().is_empty() || alert.title.trim().is_empty() {
        return Err(AlertError::InvalidPayload(
            "fingerprint and title are required",
        ));
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("SpellwakeAlerts/1.0 (+https://spellwake.com)")
        .build()
        .map_err(|_| AlertError::Transport("failed to construct HTTP client"))?;

    let mut github_issue_number = None;
    let mut github_issue_url = None;
    let mut github_issue_created = false;

    if let (Some(token), Some(repo)) = (
        config.github_token.as_deref(),
        config.github_repository.as_deref(),
    ) {
        let existing = find_open_github_issue_by_fingerprint(
            &client,
            token,
            repo,
            alert.kind.github_label(),
            &alert.fingerprint,
        )?;
        if let Some(found) = existing {
            return Ok(AlertDispatchReceipt {
                fingerprint: alert.fingerprint.clone(),
                github_issue_number: Some(found.number),
                github_issue_url: Some(found.html_url),
                github_issue_created: false,
                resend_email_id: None,
            });
        }
        let created = create_github_issue(&client, token, repo, alert)?;
        github_issue_number = Some(created.number);
        github_issue_url = Some(created.html_url);
        github_issue_created = true;
    }

    let resend_email_id =
        send_resend_email(&client, config, alert, github_issue_url.as_deref(), None)?;

    Ok(AlertDispatchReceipt {
        fingerprint: alert.fingerprint.clone(),
        github_issue_number,
        github_issue_url,
        github_issue_created,
        resend_email_id,
    })
}

/// Dispatch a deduplicated operator alert via Resend email only (no GitHub Issue).
///
/// Returns `Ok(None)` when Resend credentials are not configured in the environment.
///
/// # Errors
/// Returns `AlertError` when the payload is malformed or Resend rejects delivery.
pub fn dispatch_email_alert(
    config: &AlertDispatcherConfig,
    alert: &OperatorAlert,
) -> Result<Option<String>, AlertError> {
    dispatch_email_alert_inner(config, alert, None)
}

/// Dispatch an email-only operator report via Resend using a custom HTML body
/// alongside `alert.body_markdown` as the plain-text fallback.
///
/// # Errors
/// Returns an `AlertError` when the payload is invalid or Resend delivery fails.
pub fn dispatch_custom_html_email(
    config: &AlertDispatcherConfig,
    alert: &OperatorAlert,
    custom_html: &str,
) -> Result<Option<String>, AlertError> {
    dispatch_email_alert_inner(config, alert, Some(custom_html))
}

fn dispatch_email_alert_inner(
    config: &AlertDispatcherConfig,
    alert: &OperatorAlert,
    custom_html: Option<&str>,
) -> Result<Option<String>, AlertError> {
    if alert.fingerprint.trim().is_empty() || alert.title.trim().is_empty() {
        return Err(AlertError::InvalidPayload(
            "fingerprint and title are required",
        ));
    }
    if !config.resend_configured() {
        return Ok(None);
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("SpellwakeAlerts/1.0 (+https://spellwake.com)")
        .build()
        .map_err(|_| AlertError::Transport("failed to construct HTTP client"))?;
    send_resend_email(&client, config, alert, None, custom_html)
}

/// Ping an optional external dead-man's-switch heartbeat URL (`OPS_HEARTBEAT_URL`, e.g. Healthchecks.io).
///
/// Returns `true` when configured and the ping returned HTTP 2xx, `false` otherwise.
#[must_use]
pub fn ping_ops_heartbeat() -> bool {
    let Some(url) = std::env::var("OPS_HEARTBEAT_URL")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    else {
        return false;
    };
    let Ok(client) = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("SpellwakeAlerts/1.0 (+https://spellwake.com)")
        .build()
    else {
        return false;
    };
    client
        .get(&url)
        .send()
        .is_ok_and(|resp| resp.status().is_success())
}

fn send_resend_email(
    client: &reqwest::blocking::Client,
    config: &AlertDispatcherConfig,
    alert: &OperatorAlert,
    github_issue_url: Option<&str>,
    custom_html: Option<&str>,
) -> Result<Option<String>, AlertError> {
    let (Some(api_key), Some(to_email)) = (
        config.resend_api_key.as_deref(),
        config.alert_email_to.as_deref(),
    ) else {
        return Ok(None);
    };
    let html = match custom_html {
        Some(raw) if !raw.trim().is_empty() => raw.to_owned(),
        _ => render_alert_email_html(alert, github_issue_url),
    };
    let plain = match github_issue_url {
        Some(url) => format!(
            "{}\n\nIssue: {url}\n\n{}",
            alert.summary, alert.body_markdown
        ),
        None => format!("{}\n\n{}", alert.summary, alert.body_markdown),
    };
    let mut payload = serde_json::json!({
        "from": config.email_from,
        "to": [to_email],
        "subject": alert.title,
        "html": html,
        "text": plain,
    });
    if let Some(reply_to) = config.email_reply_to.as_deref() {
        payload["reply_to"] = serde_json::Value::String(reply_to.to_owned());
    }
    let resp = client
        .post(RESEND_API_URL)
        .bearer_auth(api_key)
        .header(
            "Idempotency-Key",
            resend_idempotency_key(&alert.fingerprint),
        )
        .json(&payload)
        .send()
        .map_err(|_| AlertError::Transport("resend request failed"))?;
    let status = resp.status().as_u16();
    if !resp.status().is_success() {
        return Err(AlertError::UpstreamStatus {
            provider: "resend",
            status,
        });
    }
    let receipt: ResendReceipt = resp
        .json()
        .map_err(|_| AlertError::InvalidResponse("resend receipt missing id"))?;
    if receipt.id.trim().is_empty() {
        return Err(AlertError::InvalidResponse("resend receipt id empty"));
    }
    Ok(Some(receipt.id))
}

fn find_open_github_issue_by_fingerprint(
    client: &reqwest::blocking::Client,
    token: &str,
    repo: &str,
    label: &str,
    fingerprint: &str,
) -> Result<Option<GitHubIssueReceipt>, AlertError> {
    let url = format!("https://api.github.com/repos/{repo}/issues");
    let marker = alert_fingerprint_marker(fingerprint);
    for page in 1..=3u32 {
        let page_str = page.to_string();
        let resp = client
            .get(&url)
            .bearer_auth(token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .query(&[
                ("state", "open"),
                ("labels", label),
                ("per_page", "100"),
                ("page", page_str.as_str()),
            ])
            .send()
            .map_err(|_| AlertError::Transport("github issue lookup failed"))?;
        if !resp.status().is_success() {
            return Err(AlertError::UpstreamStatus {
                provider: "github",
                status: resp.status().as_u16(),
            });
        }
        let issues: Vec<serde_json::Value> = resp
            .json()
            .map_err(|_| AlertError::InvalidResponse("github issue list invalid"))?;
        let count = issues.len();
        for issue in issues {
            if issue.get("pull_request").is_some() {
                continue;
            }
            let body = issue
                .get("body")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if body.contains(&marker)
                && let (Some(number), Some(html_url)) = (
                    issue.get("number").and_then(serde_json::Value::as_u64),
                    issue.get("html_url").and_then(serde_json::Value::as_str),
                )
            {
                return Ok(Some(GitHubIssueReceipt {
                    number,
                    html_url: html_url.to_owned(),
                }));
            }
        }
        if count < 100 {
            break;
        }
    }
    Ok(None)
}

fn create_github_issue(
    client: &reqwest::blocking::Client,
    token: &str,
    repo: &str,
    alert: &OperatorAlert,
) -> Result<GitHubIssueReceipt, AlertError> {
    let url = format!("https://api.github.com/repos/{repo}/issues");
    let marker = alert_fingerprint_marker(&alert.fingerprint);
    let body = if alert.body_markdown.contains(&marker) {
        alert.body_markdown.clone()
    } else {
        format!("{}\n\n{marker}\n", alert.body_markdown.trim_end())
    };
    let resp = client
        .post(&url)
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .json(&serde_json::json!({
            "title": alert.title,
            "body": body,
            "labels": [alert.kind.github_label()],
        }))
        .send()
        .map_err(|_| AlertError::Transport("github issue create failed"))?;
    if !resp.status().is_success() {
        return Err(AlertError::UpstreamStatus {
            provider: "github",
            status: resp.status().as_u16(),
        });
    }
    resp.json()
        .map_err(|_| AlertError::InvalidResponse("github issue response invalid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_failure_threshold_ignores_single_transient_blip() {
        assert!(!should_alert_on_consecutive_failures(0));
        assert!(!should_alert_on_consecutive_failures(1));
        assert!(should_alert_on_consecutive_failures(2));
        assert!(should_alert_on_consecutive_failures(5));
    }

    #[test]
    fn idempotency_key_is_deterministic_and_bounded() {
        let a = resend_idempotency_key("ops-sync:scryfall_catalog:2026-11-29");
        let b = resend_idempotency_key("ops-sync:scryfall_catalog:2026-11-29");
        let c = resend_idempotency_key("wotc-drift:keyword:warp");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("spellwake-alert-"));
        assert!(a.len() <= 64);
    }

    #[test]
    fn ops_alert_embeds_exact_marker_redacts_secrets_and_escapes_html() {
        let alert = build_ops_sync_failure_alert(
            "scryfall_catalog",
            2,
            "2026-11-29",
            "HTTP 503 https://secret.internal/db sb_secret_12345 <script>bad</script>",
        );
        assert!(
            alert
                .body_markdown
                .contains("<!-- spellwake-alert:ops-sync:scryfall_catalog:2026-11-29 -->")
        );
        assert!(!alert.body_markdown.contains("sb_secret_12345"));
        assert!(!alert.body_markdown.contains("https://secret.internal/db"));
        let html = render_alert_email_html(
            &alert,
            Some("https://github.com/Spellwake/spellwake/issues/999"),
        );
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("Open GitHub Issue"));
    }
}
