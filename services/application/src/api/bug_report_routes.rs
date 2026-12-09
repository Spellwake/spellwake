//! Authenticated player bug-report submission route (`POST /v1/bug-reports`).
//!
//! Stores the complete private diagnostic payload and attachments in
//! `app.bug_reports` via RLS-scoped RPC, then optionally opens a sanitized
//! GitHub Issue (stripping account IDs, emails, query strings, tokens, and
//! raw image payloads) when `SPELLWAKE_BUG_REPORTS_GITHUB_TOKEN` is configured.
use super::*;

const MAX_BUG_REPORT_BODY_BYTES: usize = 8 * 1024 * 1024;
const MAX_ATTACHMENTS: usize = 8;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BugReportAttachmentInput {
    name: String,
    mime_type: String,
    data_url: String,
    #[serde(default)]
    auto_captured: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateBugReportRequest {
    category: String,
    description: String,
    #[serde(default)]
    route: Option<String>,
    #[serde(default)]
    diagnostics: Value,
    #[serde(default)]
    attachments: Vec<BugReportAttachmentInput>,
}

/// Strip query strings, fragments, tokens, JWTs, and emails from text before
/// posting to a GitHub Issue.
fn sanitize_for_github(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for word in raw.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        let lower = word.to_ascii_lowercase();
        if lower.starts_with("eyj") && word.len() > 24 && word.matches('.').count() >= 2 {
            out.push_str("[redacted-token]");
        } else if lower.starts_with("bearer")
            || lower.contains("apikey=")
            || lower.contains("token=")
            || lower.contains("secret=")
            || lower.contains("password=")
        {
            out.push_str("[redacted]");
        } else if word.contains('@') && word.contains('.') && !word.starts_with("http") {
            out.push_str("[redacted-email]");
        } else if let Some((base, _)) = word.split_once('?') {
            out.push_str(base);
        } else {
            out.push_str(word);
        }
    }
    out
}

fn sanitize_path(raw: &str) -> String {
    let without_query = raw.split('?').next().unwrap_or(raw);
    let without_hash = without_query.split('#').next().unwrap_or(without_query);
    sanitize_for_github(without_hash)
}

fn build_github_issue_body(
    bug_report_id: &str,
    category: &str,
    description: &str,
    route: Option<&str>,
    diagnostics: &Value,
    attachment_count: usize,
    has_auto_screenshot: bool,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!("**Category:** `{category}`"));
    lines.push(format!("**Supabase Report ID:** `{bug_report_id}`"));
    if let Some(r) = route.filter(|r| !r.trim().is_empty()) {
        lines.push(format!("**Route:** `{}`", sanitize_path(r)));
    }
    if let Some(viewport) = diagnostics.get("viewport").and_then(Value::as_str) {
        lines.push(format!("**Viewport:** `{}`", sanitize_for_github(viewport)));
    }
    if let Some(version) = diagnostics.get("appVersion").and_then(Value::as_str) {
        lines.push(format!(
            "**App Version:** `{}`",
            sanitize_for_github(version)
        ));
    }
    if attachment_count > 0 {
        let note = if has_auto_screenshot {
            format!("{attachment_count} stored in Supabase (includes auto-captured screenshot)")
        } else {
            format!("{attachment_count} stored in Supabase")
        };
        lines.push(format!("**Attachments:** {note}"));
    }

    lines.push(String::new());
    lines.push("### Description".to_string());
    lines.push(sanitize_for_github(description));

    if let Some(errors) = diagnostics.get("consoleErrors").and_then(Value::as_array)
        && !errors.is_empty()
    {
        lines.push(String::new());
        lines.push("### Recent Console Errors (sanitized)".to_string());
        for entry in errors.iter().take(10) {
            let msg = entry
                .get("message")
                .and_then(Value::as_str)
                .map(sanitize_for_github)
                .unwrap_or_default();
            if !msg.is_empty() {
                let clipped: String = msg.chars().take(240).collect();
                lines.push(format!("- `{clipped}`"));
            }
        }
    }

    if let Some(failed) = diagnostics.get("failedRequests").and_then(Value::as_array)
        && !failed.is_empty()
    {
        lines.push(String::new());
        lines.push("### Recent Failed Requests (sanitized)".to_string());
        for entry in failed.iter().take(10) {
            let method = entry.get("method").and_then(Value::as_str).unwrap_or("GET");
            let path = entry
                .get("path")
                .and_then(Value::as_str)
                .map(sanitize_path)
                .unwrap_or_else(|| "/".to_string());
            let status = entry
                .get("status")
                .and_then(Value::as_u64)
                .map(|s| s.to_string())
                .unwrap_or_else(|| "network".to_string());
            lines.push(format!("- `{method} {path}` -> `{status}`"));
        }
    }

    if let Some(trail) = diagnostics.get("recentRoutes").and_then(Value::as_array)
        && !trail.is_empty()
    {
        lines.push(String::new());
        lines.push("### Recent Navigation".to_string());
        for entry in trail.iter().rev().take(8) {
            if let Some(path) = entry.get("path").and_then(Value::as_str) {
                lines.push(format!("- `{}`", sanitize_path(path)));
            }
        }
    }

    lines.push(String::new());
    lines.push(
        "_Sensitive fields (account ID, query strings, tokens, raw screenshots) are stored privately in `app.bug_reports`._"
            .to_string(),
    );
    lines.join("\n")
}

#[allow(clippy::too_many_arguments)]
async fn create_github_issue_if_configured(
    config: &ApiConfig,
    bug_report_id: Uuid,
    category: &str,
    description: &str,
    route: Option<&str>,
    diagnostics: &Value,
    attachment_count: usize,
    has_auto_screenshot: bool,
) {
    let token = match std::env::var("SPELLWAKE_BUG_REPORTS_GITHUB_TOKEN") {
        Ok(val) if !val.trim().is_empty() => val,
        _ => return,
    };
    let repo = std::env::var("SPELLWAKE_BUG_REPORTS_GITHUB_REPO")
        .ok()
        .filter(|val| !val.trim().is_empty())
        .unwrap_or_else(|| "Spellwake/spellwake-ops".to_string());

    let first_line: String = sanitize_for_github(description)
        .lines()
        .next()
        .unwrap_or("Player bug report")
        .chars()
        .take(72)
        .collect();
    let title = format!("[Bug/{category}] {first_line}");
    let body = build_github_issue_body(
        &bug_report_id.to_string(),
        category,
        description,
        route,
        diagnostics,
        attachment_count,
        has_auto_screenshot,
    );
    let url = format!("https://api.github.com/repos/{repo}/issues");
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("spellwake-application-bug-reporter")
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            tracing::warn!(%err, "failed to build GitHub HTTP client for bug report");
            return;
        }
    };

    let response = match client
        .post(&url)
        .header("Accept", "application/vnd.github+json")
        .header("Authorization", format!("Bearer {token}"))
        .json(&json!({
            "title": title,
            "body": body,
            "labels": ["bug", format!("area:{category}")],
        }))
        .send()
        .await
    {
        Ok(res) => res,
        Err(err) => {
            tracing::warn!(%err, %bug_report_id, "failed to create GitHub issue for bug report");
            return;
        }
    };

    if !response.status().is_success() {
        let status = response.status();
        tracing::warn!(%status, %bug_report_id, "GitHub issue creation returned non-success status");
        return;
    }

    let parsed: Value = match response.json().await {
        Ok(val) => val,
        Err(_) => return,
    };
    let issue_number = parsed
        .get("number")
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok());
    let issue_url = parsed
        .get("html_url")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);

    if let (Some(number), Some(html_url)) = (issue_number, issue_url) {
        let cfg_base = config.base.clone();
        let cfg_secret = config.secret_key.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(cfg) = BackendConfig::new(&cfg_base, &cfg_secret)
                && let Ok(backend) =
                    BackendClient::new(cfg, "spellwake-bug-reports", Duration::from_secs(15))
            {
                let _: Result<Value, _> = backend.rpc(
                    "attach_bug_report_github_issue",
                    &json!({
                        "p_bug_report_id": bug_report_id,
                        "p_issue_number": number,
                        "p_issue_url": html_url,
                    }),
                );
            }
        })
        .await;
    }
}

pub(super) async fn create_bug_report(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(t) => t,
        Err(err) => return actor_error(err),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), MAX_BUG_REPORT_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: CreateBugReportRequest = match parse_object(&bytes) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };

    let category = input.category.trim().to_ascii_lowercase();
    if !matches!(
        category.as_str(),
        "visual" | "gameplay" | "cards" | "market" | "other"
    ) {
        return fail(
            StatusCode::BAD_REQUEST,
            "category",
            "Choose a valid category.",
        );
    }
    let description = input.description.trim().to_string();
    if description.is_empty() || description.chars().count() > 5000 {
        return fail(
            StatusCode::BAD_REQUEST,
            "description",
            "Describe what happened before sending.",
        );
    }
    if input.attachments.len() > MAX_ATTACHMENTS {
        return fail(
            StatusCode::BAD_REQUEST,
            "attachments",
            "Attach up to 8 images.",
        );
    }

    let attachments_json: Vec<Value> = input
        .attachments
        .iter()
        .map(|att| {
            json!({
                "name": att.name.chars().take(120).collect::<String>(),
                "mimeType": att.mime_type.chars().take(64).collect::<String>(),
                "dataUrl": att.data_url,
                "autoCaptured": att.auto_captured,
            })
        })
        .collect();
    let attachment_count = attachments_json.len();
    let has_auto_screenshot = input.attachments.iter().any(|a| a.auto_captured);
    let route = input.route.clone();
    let diagnostics = input.diagnostics.clone();

    let cfg = Arc::clone(&state.config);
    let cat_for_rpc = category.clone();
    let desc_for_rpc = description.clone();
    let route_for_rpc = route.clone();
    let diag_for_rpc = diagnostics.clone();
    let rpc_res = tokio::task::spawn_blocking(move || {
        let actor = cfg.actor()?.resolve(&token)?;
        let account_id = actor.account().ok_or(ActorError::Unauthorized)?;
        let backend = BackendConfig::new(&cfg.base, &cfg.secret_key)
            .and_then(|c| BackendClient::new(c, "spellwake-bug-reports", Duration::from_secs(20)))
            .map_err(|_| ActorError::Unavailable)?;
        let outcome: ApiResponse<Value> = backend
            .rpc(
                "create_bug_report",
                &json!({
                    "p_account_id": account_id,
                    "p_category": cat_for_rpc,
                    "p_description": desc_for_rpc,
                    "p_route": route_for_rpc,
                    "p_diagnostics": diag_for_rpc,
                    "p_attachments": attachments_json,
                }),
            )
            .map_err(|_| ActorError::Unavailable)?;
        Ok::<ApiResponse<Value>, ActorError>(outcome)
    })
    .await;

    let outcome = match rpc_res {
        Ok(Ok(val)) => val,
        Ok(Err(err)) => return actor_error(err),
        Err(_) => return unavailable(),
    };

    match outcome {
        ApiResponse::Fail { data } => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<Value>::Fail { data }),
        )
            .into_response(),
        ApiResponse::Error { .. } => unavailable(),
        ApiResponse::Success { data } => {
            let bug_report_id = data
                .get("bugReportId")
                .and_then(Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok());

            if let Some(id) = bug_report_id {
                let cfg = Arc::clone(&state.config);
                tokio::spawn(async move {
                    create_github_issue_if_configured(
                        &cfg,
                        id,
                        &category,
                        &description,
                        route.as_deref(),
                        &diagnostics,
                        attachment_count,
                        has_auto_screenshot,
                    )
                    .await;
                });
            }

            (
                StatusCode::CREATED,
                Json(ApiResponse::Success {
                    data: json!({ "bugReportId": bug_report_id }),
                }),
            )
                .into_response()
        }
    }
}
