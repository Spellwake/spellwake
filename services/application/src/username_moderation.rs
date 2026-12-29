//! Two-pass moderation for account registration usernames and public table titles.
//!
//! Pass 1 runs a fast local profanity/slur filter (`rustrict`).
//! Pass 2 sends clean Pass-1 candidates to TypeSafe Jev (`https://api.typesafe.ai/v1/systemone`,
//! model `jev-latest`, authenticated via `TYPESAFE_API_KEY`) for fast typed choice evaluation
//! (`allow` vs `reject`). TypeSafe Jev is required: if it is unconfigured or fails, moderation
//! fails closed (`Unavailable`) and reports a component failure through the Castable/StopDot
//! incident lifecycle (`[Spellwake ALERT]` / 6h `[Spellwake STILL FAILING]` /
//! `[Spellwake RECOVERED]` emails).

use crate::{
    alerts::{
        AlertDispatcherConfig, AlertKind, AlertSeverity, OperatorAlert, dispatch_email_alert,
        sanitize_public_error_summary,
    },
    backend::{BackendClient, BackendConfig},
    ops_health::{ComponentSignal, DEFAULT_REMINDER_HOURS, report_component_signal},
};
use chrono::Utc;
use rustrict::{Censor, Type};
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, fmt, time::Duration};

/// Default TypeSafe Jev SystemOne endpoint.
pub const DEFAULT_JEV_ENDPOINT: &str = "https://api.typesafe.ai/v1/systemone";

/// Default TypeSafe Jev model.
pub const DEFAULT_JEV_MODEL: &str = "jev-latest";

/// Request timeout for Pass 2 Jev evaluation (matches Prebreak's 5s bound).
const JEV_TIMEOUT: Duration = Duration::from_secs(5);

/// Ops incident component key for Jev username moderation health tracking.
pub const JEV_MODERATION_COMPONENT_KEY: &str = "username_moderation_jev";

/// Which moderation pass rejected a username.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModerationPass {
    Local,
    Jev,
}

/// Final outcome of two-pass moderation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsernameModerationVerdict {
    Allowed,
    Rejected(ModerationPass),
    Unavailable,
}

/// Environment-backed configuration for Pass 2 TypeSafe Jev username moderation.
/// Deliberately omits `Debug` so API keys are never logged.
#[derive(Clone)]
pub struct JevModerationConfig {
    api_key: String,
    endpoint: String,
    model: String,
    timeout: Duration,
}

impl JevModerationConfig {
    /// Load Pass 2 TypeSafe Jev credentials from environment variables.
    ///
    /// Reads `TYPESAFE_API_KEY` (or `SPELLWAKE_TYPESAFE_API_KEY`, `SPELLWAKE_AI_TYPESAFE_API_KEY`,
    /// `JEV_API_KEY`), optional `SPELLWAKE_JEV_ENDPOINT`, and optional `SPELLWAKE_JEV_MODEL`
    /// (`jev-latest`).
    ///
    /// # Errors
    /// Returns `JevModerationError::Unconfigured` when no API key is configured, or
    /// `InvalidConfig` for a malformed endpoint URL or empty model.
    pub fn from_env() -> Result<Self, JevModerationError> {
        let non_empty = |key: &str| {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let api_key = non_empty("TYPESAFE_API_KEY")
            .or_else(|| non_empty("SPELLWAKE_TYPESAFE_API_KEY"))
            .or_else(|| non_empty("SPELLWAKE_AI_TYPESAFE_API_KEY"))
            .or_else(|| non_empty("JEV_API_KEY"))
            .ok_or(JevModerationError::Unconfigured)?;
        let endpoint =
            non_empty("SPELLWAKE_JEV_ENDPOINT").unwrap_or_else(|| DEFAULT_JEV_ENDPOINT.to_owned());
        let model =
            non_empty("SPELLWAKE_JEV_MODEL").unwrap_or_else(|| DEFAULT_JEV_MODEL.to_owned());
        Self::new(api_key, &endpoint, model, JEV_TIMEOUT)
    }

    /// Construct an explicit Jev configuration (used by `from_env` and tests).
    ///
    /// # Errors
    /// Returns `JevModerationError::Unconfigured` for an empty key or `InvalidConfig`
    /// for an invalid endpoint URL or empty model.
    pub fn new(
        api_key: String,
        endpoint: &str,
        model: String,
        timeout: Duration,
    ) -> Result<Self, JevModerationError> {
        let key = api_key.trim().to_owned();
        if key.is_empty() {
            return Err(JevModerationError::Unconfigured);
        }
        let endpoint = endpoint.trim().to_owned();
        reqwest::Url::parse(&endpoint)
            .map_err(|_| JevModerationError::InvalidConfig("invalid Jev endpoint URL"))?;
        let model = model.trim().to_owned();
        if model.is_empty() {
            return Err(JevModerationError::InvalidConfig("empty Jev model"));
        }
        Ok(Self {
            api_key: key,
            endpoint,
            model,
            timeout,
        })
    }
}

/// Safe, credential-free error returned when Pass 2 Jev moderation cannot complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JevModerationError {
    Unconfigured,
    InvalidConfig(&'static str),
    Timeout,
    HttpStatus(u16),
    Transport(&'static str),
    InvalidResponse(&'static str),
}

impl fmt::Display for JevModerationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unconfigured => {
                write!(f, "TYPESAFE_API_KEY is not configured for Jev moderation")
            }
            Self::InvalidConfig(reason) => write!(f, "invalid Jev moderation config: {reason}"),
            Self::Timeout => write!(f, "Jev username moderation timed out"),
            Self::HttpStatus(status) => {
                write!(f, "Jev username moderation returned HTTP {status}")
            }
            Self::Transport(reason) => write!(f, "Jev moderation transport error: {reason}"),
            Self::InvalidResponse(reason) => {
                write!(f, "Jev moderation returned invalid response: {reason}")
            }
        }
    }
}

impl std::error::Error for JevModerationError {}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct JevChoiceAnswer {
    #[serde(rename = "type")]
    kind: String,
    choice: String,
    confidence: f64,
    #[serde(default)]
    probabilities: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct JevChoiceResponse {
    model: String,
    answers: BTreeMap<String, JevChoiceAnswer>,
}

#[derive(Debug, Clone, PartialEq)]
struct JevModerationDecision {
    allowed: bool,
    confidence: f64,
    model: String,
}

/// Subject being evaluated by the two-pass moderation pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModerationSubject {
    Username,
    TableTitle,
}

impl ModerationSubject {
    fn state_prefix(self) -> &'static str {
        match self {
            Self::Username => "Candidate public username",
            Self::TableTitle => "Candidate public game table title",
        }
    }

    fn instructions(self) -> &'static str {
        match self {
            Self::Username => {
                "Decide whether this public player username is appropriate for Spellwake, a fantasy tabletop trading card game."
            }
            Self::TableTitle => {
                "Decide whether this public game lobby title is appropriate for Spellwake, a fantasy tabletop trading card game."
            }
        }
    }

    fn allow_criteria(self) -> &'static str {
        match self {
            Self::Username => {
                "Normal player names, gaming handles, or fantasy/card-game terms (including Knight, Assassin, Demon, Hellfire, Death, Scythe, Necromancer, Planeswalker)."
            }
            Self::TableTitle => {
                "Normal tabletop lobby names, format/draft descriptions, or fantasy/card-game terms (including Commander, Chaos, Death & Taxes, Assassin, Demon, Unfinity, Planechase, Kingdoms, Archenemy, Emperor)."
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::TableTitle => "table title",
        }
    }
}

/// Run the full two-pass username moderation pipeline.
///
/// Pass 1 rejects obviously offensive, profane, or sexual usernames locally via `rustrict`.
/// Pass 2 evaluates the candidate with TypeSafe Jev (`jev-latest`). If Jev is unconfigured
/// or fails, logs an error, reports a failing component signal through the Castable/StopDot
/// incident lifecycle (`[Spellwake ALERT]` / 6h `[Spellwake STILL FAILING]` /
/// `[Spellwake RECOVERED]`), and returns `UsernameModerationVerdict::Unavailable` (fail closed).
#[must_use]
pub(crate) fn moderate_username(
    username: &str,
    moderation_config: Option<&JevModerationConfig>,
    backend_config: Option<BackendConfig>,
) -> UsernameModerationVerdict {
    moderate_public_text(
        username,
        ModerationSubject::Username,
        moderation_config,
        backend_config,
    )
}

/// Run the full two-pass moderation pipeline on a player-hosted table title.
///
/// Uses the same Pass 1 (`rustrict`) + Pass 2 (TypeSafe Jev `jev-latest`) checks and
/// fail-closed alerting as [`moderate_username`].
#[must_use]
pub(crate) fn moderate_table_title(
    title: &str,
    moderation_config: Option<&JevModerationConfig>,
    backend_config: Option<BackendConfig>,
) -> UsernameModerationVerdict {
    moderate_public_text(
        title,
        ModerationSubject::TableTitle,
        moderation_config,
        backend_config,
    )
}

fn moderate_public_text(
    candidate: &str,
    subject: ModerationSubject,
    moderation_config: Option<&JevModerationConfig>,
    backend_config: Option<BackendConfig>,
) -> UsernameModerationVerdict {
    if !passes_local_filter(candidate) {
        return UsernameModerationVerdict::Rejected(ModerationPass::Local);
    }

    let jev_result = moderation_config
        .ok_or(JevModerationError::Unconfigured)
        .and_then(|cfg| check_pass2_jev(candidate, subject, cfg));
    match jev_result {
        Ok(decision) => {
            report_moderation_signal_async(backend_config, true, None);
            if decision.allowed {
                UsernameModerationVerdict::Allowed
            } else {
                tracing::info!(
                    subject = subject.label(),
                    model = %decision.model,
                    confidence = decision.confidence,
                    "candidate rejected by Pass 2 Jev moderation"
                );
                UsernameModerationVerdict::Rejected(ModerationPass::Jev)
            }
        }
        Err(err) => {
            let safe_error = err.to_string();
            tracing::error!(
                subject = subject.label(),
                error = %safe_error,
                "Pass 2 Jev moderation unavailable; failing closed"
            );
            report_moderation_signal_async(backend_config, false, Some(safe_error));
            UsernameModerationVerdict::Unavailable
        }
    }
}

fn normalize_benign_game_tokens(candidate: &str) -> String {
    // Expand standalone tabletop format abbreviations (`BO1`, `BO3`, `BO5`) before
    // local substring scanning so benign titles like `BO3 Swiss` or `W6-BO3-SwissCheck`
    // do not collide with `rustrict`'s cross-boundary leetspeak heuristics (`BO3-S`).
    let bytes = candidate.as_bytes();
    let mut out = String::with_capacity(candidate.len());
    let mut i = 0;
    while i < bytes.len() {
        let prev_is_alnum = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
        // "4P Pod" otherwise joins the two Ps into a sexual abbreviation.
        // Expand only standalone seat counts, keeping the rest of the text intact.
        if !prev_is_alnum
            && matches!(bytes[i], b'2'..=b'6')
            && bytes
                .get(i + 1)
                .is_some_and(|c| c.eq_ignore_ascii_case(&b'p'))
            && (i + 2 == bytes.len() || !bytes[i + 2].is_ascii_alphanumeric())
        {
            out.push(bytes[i] as char);
            out.push_str(" players");
            i += 2;
            continue;
        }
        if !prev_is_alnum
            && i + 3 <= bytes.len()
            && bytes[i].eq_ignore_ascii_case(&b'b')
            && bytes[i + 1].eq_ignore_ascii_case(&b'o')
            && matches!(bytes[i + 2], b'1' | b'3' | b'5')
            && (i + 3 == bytes.len() || !bytes[i + 3].is_ascii_alphanumeric())
        {
            out.push_str("BestOf");
            out.push(bytes[i + 2] as char);
            i += 3;
            continue;
        }
        let ch = candidate[i..].chars().next().expect("valid UTF-8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_blocked_by_local_filter(candidate: &str) -> bool {
    let normalized = normalize_benign_game_tokens(candidate);
    let analysis = Censor::from_str(&normalized).analyze();
    analysis.is(Type::PROFANE | Type::OFFENSIVE | Type::SEXUAL)
}

/// Pass 1: fast local profanity, slur, sexual, and obfuscation filter via `rustrict`.
///
/// Returns `true` when the username passes the local check, or `false` when it should be rejected.
#[must_use]
pub fn passes_local_filter(username: &str) -> bool {
    if is_blocked_by_local_filter(username) {
        return false;
    }
    if username.contains('_') {
        let spaced = username.replace('_', " ");
        if is_blocked_by_local_filter(&spaced) {
            return false;
        }
        let compact = username.replace('_', "");
        if is_blocked_by_local_filter(&compact) {
            return false;
        }
    }
    true
}

/// Pass 2: TypeSafe Jev SystemOne choice evaluation (`allow` vs `reject`) with no silent retry.
///
/// # Errors
/// Returns `JevModerationError` on timeout, non-2xx HTTP status, transport failure,
/// or malformed choice response.
fn check_pass2_jev(
    candidate: &str,
    subject: ModerationSubject,
    config: &JevModerationConfig,
) -> Result<JevModerationDecision, JevModerationError> {
    let client = crate::http_transport::standard_client(
        reqwest::header::HeaderMap::new(),
        "spellwake-username-moderation/1",
        config.timeout,
    )
    .map_err(|_| JevModerationError::Transport("failed to construct HTTP client"))?;

    let body = json!({
        "state": format!("{}: {candidate}", subject.state_prefix()),
        "model": config.model,
        "questions": {
            "decision": {
                "type": "choice",
                "instructions": subject.instructions(),
                "criteria": {
                    "allow": subject.allow_criteria(),
                    "reject": "Contains or disguises slurs, hate speech, Nazi/extremist references, explicit sexual content, severe profanity, harassment, or self-harm references (including leetspeak or wordplay)."
                }
            }
        }
    });

    let response = client
        .post(&config.endpoint)
        .bearer_auth(&config.api_key)
        .json(&body)
        .send()
        .map_err(|err| {
            if err.is_timeout() {
                JevModerationError::Timeout
            } else {
                JevModerationError::Transport("request send failed")
            }
        })?;

    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(JevModerationError::HttpStatus(status));
    }

    let bytes = crate::http_transport::bounded_body(response, 64 * 1024)
        .map_err(|_| JevModerationError::InvalidResponse("response body exceeded size limit"))?;
    let payload: JevChoiceResponse = serde_json::from_slice(&bytes)
        .map_err(|_| JevModerationError::InvalidResponse("response body was not valid Jev JSON"))?;
    parse_jev_decision(&payload)
}

fn parse_jev_decision(
    payload: &JevChoiceResponse,
) -> Result<JevModerationDecision, JevModerationError> {
    if payload.model.trim().is_empty() || payload.answers.len() != 1 {
        return Err(JevModerationError::InvalidResponse(
            "unexpected Jev answers shape",
        ));
    }
    let answer = payload
        .answers
        .get("decision")
        .ok_or(JevModerationError::InvalidResponse(
            "missing decision answer",
        ))?;
    if answer.kind != "choice"
        || !(0.0..=1.0).contains(&answer.confidence)
        || answer
            .probabilities
            .values()
            .any(|p| !(0.0..=1.0).contains(p))
    {
        return Err(JevModerationError::InvalidResponse(
            "invalid choice answer fields",
        ));
    }
    let allowed = match answer.choice.as_str() {
        "allow" => true,
        "reject" => false,
        _ => {
            return Err(JevModerationError::InvalidResponse(
                "choice outside allow/reject criteria",
            ));
        }
    };
    Ok(JevModerationDecision {
        allowed,
        confidence: answer.confidence,
        model: payload.model.clone(),
    })
}

/// Build an hourly-deduplicated email alert when Postgres incident state is unreachable.
#[must_use]
pub fn build_moderation_failure_alert(utc_hour_bucket: &str, error_summary: &str) -> OperatorAlert {
    let safe_error = sanitize_public_error_summary(error_summary);
    let fingerprint = format!("username-moderation-jev-failure:{utc_hour_bucket}");
    let title = format!("[Spellwake ALERT] Username Jev moderation failed ({utc_hour_bucket} UTC)");
    let summary =
        "Pass 2 Jev moderation failed; registrations and table creation failed closed.".to_owned();
    let body_markdown = format!(
        "## TypeSafe Jev Moderation Unavailable\n\n\
         - **UTC hour:** `{utc_hour_bucket}`\n\
         - **Error:** `{safe_error}`\n\
         - **Behavior:** Pass 2 TypeSafe Jev is required; registrations and new public table titles return HTTP 503 until Jev recovers.\n\n\
         ### Recommended Checks\n\
         1. Verify `TYPESAFE_API_KEY` and TypeSafe Jev (`https://api.typesafe.ai/v1/systemone`) status.\n\
         2. Inspect `application_api` logs.\n"
    );
    OperatorAlert {
        fingerprint,
        kind: AlertKind::OpsSyncFailure,
        severity: AlertSeverity::Warning,
        title,
        summary,
        body_markdown,
    }
}

struct ModerationSignalJob {
    backend_config: Option<BackendConfig>,
    ok: bool,
    error_summary: Option<String>,
}

fn moderation_signal_sender() -> Option<&'static std::sync::mpsc::SyncSender<ModerationSignalJob>> {
    static SENDER: std::sync::OnceLock<Option<std::sync::mpsc::SyncSender<ModerationSignalJob>>> =
        std::sync::OnceLock::new();
    SENDER
        .get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<ModerationSignalJob>(64);
            let spawned = std::thread::Builder::new()
                .name("username-moderation-alert".to_owned())
                .spawn(move || {
                    for job in rx {
                        dispatch_moderation_signal(job);
                    }
                });
            match spawned {
                Ok(_) => Some(tx),
                Err(err) => {
                    tracing::warn!(error = %err, "failed to spawn username moderation signal worker");
                    None
                }
            }
        })
        .as_ref()
}

fn dispatch_moderation_signal(job: ModerationSignalJob) {
    if let Some(cfg) = job.backend_config
        && let Ok(client) = BackendClient::new(
            cfg,
            "spellwake-username-moderation-alert",
            Duration::from_secs(15),
        )
    {
        let signal = ComponentSignal {
            component_key: JEV_MODERATION_COMPONENT_KEY.to_owned(),
            ok: job.ok,
            severity: AlertSeverity::Warning,
            title: "Username Jev moderation failed".to_owned(),
            error: job.error_summary.clone(),
            min_failures: 1,
            reminder_hours: DEFAULT_REMINDER_HOURS,
        };
        match report_component_signal(&client, &signal) {
            Ok(_) => return,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "ops incident RPC failed for username_moderation_jev; falling back to direct Resend email"
                );
            }
        }
    }

    if !job.ok {
        let alert_config = AlertDispatcherConfig::from_env();
        if !alert_config.resend_configured() {
            return;
        }
        let hour_bucket = Utc::now().format("%Y-%m-%d-%H").to_string();
        let alert = build_moderation_failure_alert(
            &hour_bucket,
            job.error_summary
                .as_deref()
                .unwrap_or("Pass 2 Jev moderation failed"),
        );
        if let Err(err) = dispatch_email_alert(&alert_config, &alert) {
            tracing::warn!(
                error = %err,
                "failed to send Pass 2 Jev username moderation fallback alert email"
            );
        }
    }
}

fn report_moderation_signal_async(
    backend_config: Option<BackendConfig>,
    ok: bool,
    error_summary: Option<String>,
) {
    if let Some(tx) = moderation_signal_sender() {
        let _ = tx.try_send(ModerationSignalJob {
            backend_config,
            ok,
            error_summary,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass1_allows_normal_fantasy_and_player_usernames() {
        for clean in [
            "Quzzar",
            "Planeswalker",
            "Serra_Angel",
            "BlackLotus99",
            "Knight_of_Dawn",
            "Urza_Prime",
            "JaceBeleren",
            "ManaVault",
        ] {
            assert!(
                passes_local_filter(clean),
                "expected Pass 1 to allow `{clean}`"
            );
        }
    }

    #[test]
    fn pass1_moderates_public_table_titles() {
        for clean in [
            "Oathbreaker Kingdoms · Planechase",
            "B3 Clash 4P Pod",
            "Un-Set Chaos FFA Draft",
            "Pauper 3-Round Swiss Warmup",
            "Death & Taxes Legacy Practice",
            "Kaladesh Prerelease Sealed",
            "W6-BO3-SwissCheck",
            "BO3 Swiss Standard",
            "Modern Deck Check",
        ] {
            assert!(
                passes_local_filter(clean),
                "expected Pass 1 to allow table title `{clean}`"
            );
        }
        for bad in [
            "Fuck Commander Pod",
            "4P Pod sh1thead",
            "sh1thead draft",
            "bitch_lord swiss",
            "boobs table",
        ] {
            assert!(
                !passes_local_filter(bad),
                "expected Pass 1 to reject table title `{bad}`"
            );
        }
    }

    #[test]
    fn pass1_rejects_profanity_and_underscore_obfuscation() {
        for bad in ["fuckyou", "f_u_c_k", "sh1thead", "bitch_lord", "cunt99"] {
            assert!(
                !passes_local_filter(bad),
                "expected Pass 1 to reject `{bad}`"
            );
        }
    }

    #[test]
    fn parses_jev_systemone_allow_and_reject_responses() {
        let reject_json = json!({
            "model": "jev-latest",
            "answers": {
                "decision": {
                    "type": "choice",
                    "choice": "reject",
                    "confidence": 0.97,
                    "probabilities": { "allow": 0.03, "reject": 0.97 }
                }
            }
        });
        let parsed: JevChoiceResponse =
            serde_json::from_value(reject_json).expect("reject JSON deserializes");
        let decision = parse_jev_decision(&parsed).expect("reject decision validates");
        assert!(!decision.allowed);
        assert_eq!(decision.model, "jev-latest");

        let allow_json = json!({
            "model": "jev-1.14.0",
            "answers": {
                "decision": {
                    "type": "choice",
                    "choice": "allow",
                    "confidence": 0.99,
                    "probabilities": { "allow": 0.99, "reject": 0.01 }
                }
            }
        });
        let parsed: JevChoiceResponse =
            serde_json::from_value(allow_json).expect("allow JSON deserializes");
        let decision = parse_jev_decision(&parsed).expect("allow decision validates");
        assert!(decision.allowed);
    }

    #[test]
    fn rejects_unknown_jev_choice_label() {
        let bad_json = json!({
            "model": "jev-latest",
            "answers": {
                "decision": {
                    "type": "choice",
                    "choice": "maybe",
                    "confidence": 0.5,
                    "probabilities": { "maybe": 0.5 }
                }
            }
        });
        let parsed: JevChoiceResponse = serde_json::from_value(bad_json).expect("deserializes");
        assert!(matches!(
            parse_jev_decision(&parsed),
            Err(JevModerationError::InvalidResponse(_))
        ));
    }

    #[test]
    fn builds_hourly_deduplicated_jev_email_alert() {
        let alert = build_moderation_failure_alert(
            "2026-12-03-19",
            "Jev username moderation returned HTTP 503",
        );
        assert_eq!(
            alert.fingerprint,
            "username-moderation-jev-failure:2026-12-03-19"
        );
        assert_eq!(alert.severity, AlertSeverity::Warning);
        assert!(alert.title.contains("[Spellwake ALERT]"));
        assert!(alert.body_markdown.contains("TYPESAFE_API_KEY"));
    }

    #[test]
    fn unconfigured_and_failed_jev_moderation_fail_closed_without_pass1_fallback() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        assert_eq!(
            moderate_username("Planeswalker", None, None),
            UsernameModerationVerdict::Unavailable
        );
        assert_eq!(
            moderate_table_title("Commander Pod", None, None),
            UsernameModerationVerdict::Unavailable
        );

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock jev server");
        let addr = listener.local_addr().expect("local addr");
        let responses = [
            (
                200,
                json!({
                    "model": "jev-latest",
                    "answers": {
                        "decision": {
                            "type": "choice",
                            "choice": "allow",
                            "confidence": 0.99
                        }
                    }
                })
                .to_string(),
            ),
            (
                200,
                json!({
                    "model": "jev-latest",
                    "answers": {
                        "decision": {
                            "type": "choice",
                            "choice": "reject",
                            "confidence": 0.98
                        }
                    }
                })
                .to_string(),
            ),
            (503, r#"{"error":"overloaded"}"#.to_owned()),
        ];
        let server = std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let reply = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).expect("write reply");
            }
        });

        let cfg = JevModerationConfig::new(
            "test-key".to_owned(),
            &format!("http://{addr}/v1/systemone"),
            "jev-latest".to_owned(),
            Duration::from_secs(5),
        )
        .expect("config");

        assert_eq!(
            moderate_username("Planeswalker", Some(&cfg), None),
            UsernameModerationVerdict::Allowed
        );
        assert_eq!(
            moderate_table_title("CodedBadTitle", Some(&cfg), None),
            UsernameModerationVerdict::Rejected(ModerationPass::Jev)
        );
        assert_eq!(
            moderate_username("Planeswalker", Some(&cfg), None),
            UsernameModerationVerdict::Unavailable
        );
        server.join().expect("server thread");
    }
}
