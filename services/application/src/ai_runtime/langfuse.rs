//! Non-blocking Langfuse v4 OTLP/HTTP JSON ingestion client for live Spellwake AI matches.
//!
//! Emits one OpenTelemetry generation span per AI LLM attempt to
//! `POST {base_url}/api/public/otel/v1/traces` with `x-langfuse-ingestion-version: 4`,
//! sharing the match's `game_id` as the 32-hex OTel `traceId` so all decisions for a
//! game group into one Langfuse trace. Captures `model`, `startTimeUnixNano`/`endTimeUnixNano`,
//! `usage_details` split into uncached `input`, `cached_input`, `output`, and `total`,
//! plus `level`/`status_message` for rejections and errors.
//!
//! Activated when both `LANGFUSE_PUBLIC_KEY` and `LANGFUSE_SECRET_KEY` are set
//! in the environment. Fails completely open so Langfuse outages never delay
//! or interrupt live matches.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use reqwest::Client;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::mpsc;
use uuid::Uuid;

const DEFAULT_LANGFUSE_BASE_URL: &str = "https://cloud.langfuse.com";
const LANGFUSE_INGESTION_VERSION: &str = "4";
const LANGFUSE_QUEUE_CAPACITY: usize = 512;
const LANGFUSE_HTTP_TIMEOUT: Duration = Duration::from_secs(5);
const OTEL_SPAN_KIND_INTERNAL: u8 = 1;
const OTEL_STATUS_CODE_OK: u8 = 1;
const OTEL_STATUS_CODE_ERROR: u8 = 2;

/// Configuration for Langfuse OTLP/HTTP ingestion.
#[derive(Clone)]
pub struct LangfuseConfig {
    pub base_url: String,
    pub public_key: String,
    pub secret_key: String,
    pub runner_label: String,
}

impl LangfuseConfig {
    /// Load Langfuse credentials from environment variables.
    /// Returns `None` when `LANGFUSE_PUBLIC_KEY` or `LANGFUSE_SECRET_KEY` is unset/empty.
    #[must_use]
    pub fn from_env(runner_label: impl Into<String>) -> Option<Self> {
        let public_key = std::env::var("LANGFUSE_PUBLIC_KEY")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())?;
        let secret_key = std::env::var("LANGFUSE_SECRET_KEY")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())?;
        let base_url = std::env::var("LANGFUSE_BASE_URL")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_owned())
            .filter(|v| v.starts_with("https://") || v.starts_with("http://"))
            .unwrap_or_else(|| DEFAULT_LANGFUSE_BASE_URL.to_owned());
        Some(Self {
            base_url,
            public_key,
            secret_key,
            runner_label: runner_label.into(),
        })
    }
}

/// Severity level mapped to Langfuse observation levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangfuseLevel {
    Default,
    Warning,
    Error,
}

impl LangfuseLevel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "DEFAULT",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

/// Telemetry for a single AI model decision attempt.
#[derive(Debug, Clone)]
pub struct AiGenerationRecord {
    pub game_id: Uuid,
    pub seat_id: Uuid,
    pub tier: &'static str,
    pub model: String,
    pub attempt: usize,
    pub boundary: &'static str,
    pub turn_number: Option<u64>,
    pub phase: Option<String>,
    pub latency_ms: u64,
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub prompt: String,
    pub output_text: String,
    pub level: LangfuseLevel,
    pub status_message: Option<String>,
    pub committed_action: Option<String>,
    pub delegate_pass: Option<bool>,
}

struct LangfuseEnvelope {
    record: AiGenerationRecord,
    finished_at: DateTime<Utc>,
}

/// Non-blocking Langfuse telemetry recorder backed by a bounded Tokio channel.
#[derive(Clone)]
pub struct LangfuseRecorder {
    tx: mpsc::Sender<LangfuseEnvelope>,
}

impl LangfuseRecorder {
    /// Construct and spawn a Langfuse recorder from environment variables.
    /// Returns `None` if Langfuse credentials are not configured or HTTP client setup fails.
    #[must_use]
    pub fn from_env(runner_label: impl Into<String>) -> Option<Arc<Self>> {
        let config = LangfuseConfig::from_env(runner_label)?;
        Self::spawn(config).ok().map(Arc::new)
    }

    /// Construct and spawn a Langfuse recorder with explicit configuration.
    /// # Errors
    /// Returns an error if no Tokio runtime is active or the underlying
    /// `reqwest::Client` cannot be constructed.
    pub fn spawn(config: LangfuseConfig) -> Result<Self, String> {
        let handle = tokio::runtime::Handle::try_current()
            .map_err(|_| "Langfuse recorder requires an active Tokio runtime".to_owned())?;
        let client = Client::builder()
            .timeout(LANGFUSE_HTTP_TIMEOUT)
            .build()
            .map_err(|_| "failed to construct Langfuse HTTP client".to_owned())?;
        let auth_header = format!(
            "Basic {}",
            STANDARD.encode(format!("{}:{}", config.public_key, config.secret_key))
        );
        let endpoint = format!("{}/api/public/otel/v1/traces", config.base_url);
        let runner_label = config.runner_label;
        let (tx, mut rx) = mpsc::channel::<LangfuseEnvelope>(LANGFUSE_QUEUE_CAPACITY);

        handle.spawn(async move {
            let mut resume = tokio::time::Instant::now();
            while let Some(envelope) = rx.recv().await {
                // Drain best-effort telemetry while the endpoint is gone.
                // Avoid retaining player prompts in a queue for a later burst.
                if tokio::time::Instant::now() < resume {
                    continue;
                }
                let payload = build_otlp_payload(&envelope, &runner_label);
                let result = client
                    .post(&endpoint)
                    .header("Authorization", &auth_header)
                    .header("Content-Type", "application/json")
                    .header("x-langfuse-ingestion-version", LANGFUSE_INGESTION_VERSION)
                    .json(&payload)
                    .send()
                    .await;
                match result {
                    Ok(resp) if resp.status().is_success() => {}
                    Ok(resp) if resp.status() == reqwest::StatusCode::GONE => {
                        tracing::warn!("Langfuse OTLP ingestion returned 410 Gone, skipping observations for five minutes");
                        resume = tokio::time::Instant::now() + Duration::from_secs(300);
                    }
                    Ok(resp) => {
                        tracing::warn!(
                            status = resp.status().as_u16(),
                            "Langfuse OTLP ingestion returned non-success status"
                        );
                    }
                    Err(err) => {
                        tracing::warn!(
                            is_timeout = err.is_timeout(),
                            is_connect = err.is_connect(),
                            "Langfuse OTLP ingestion request failed"
                        );
                    }
                }
            }
        });

        Ok(Self { tx })
    }

    /// Queue an AI generation observation without blocking the caller.
    pub fn record_generation(&self, record: AiGenerationRecord) {
        let envelope = LangfuseEnvelope {
            record,
            finished_at: Utc::now(),
        };
        if self.tx.try_send(envelope).is_err() {
            tracing::debug!("Langfuse telemetry queue full or closed; dropping generation");
        }
    }
}

fn otlp_string_attr(key: &str, value: impl Into<String>) -> Value {
    json!({ "key": key, "value": { "stringValue": value.into() } })
}

fn otlp_int_attr(key: &str, value: u64) -> Value {
    json!({ "key": key, "value": { "intValue": value.to_string() } })
}

fn otlp_bool_attr(key: &str, value: bool) -> Value {
    json!({ "key": key, "value": { "boolValue": value } })
}

fn otlp_string_array_attr(key: &str, values: &[&str]) -> Value {
    let items: Vec<Value> = values.iter().map(|v| json!({ "stringValue": v })).collect();
    json!({ "key": key, "value": { "arrayValue": { "values": items } } })
}

fn unix_nanos_string(dt: DateTime<Utc>) -> String {
    let secs = i128::from(dt.timestamp());
    let subsec_nanos = i128::from(dt.timestamp_subsec_nanos());
    let total = secs
        .saturating_mul(1_000_000_000)
        .saturating_add(subsec_nanos);
    total.max(0).to_string()
}

fn new_span_id_hex() -> String {
    let bytes = *Uuid::new_v4().as_bytes();
    let mut hex = String::with_capacity(16);
    for b in &bytes[..8] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn build_otlp_payload(envelope: &LangfuseEnvelope, runner_label: &str) -> Value {
    let LangfuseEnvelope {
        record,
        finished_at,
    } = envelope;
    let latency_i64 = i64::try_from(record.latency_ms).unwrap_or(i64::MAX);
    let started_at = *finished_at - ChronoDuration::milliseconds(latency_i64);
    let trace_id = record.game_id.simple().to_string();
    let span_id = new_span_id_hex();
    let uncached_input = record
        .input_tokens
        .saturating_sub(record.cached_input_tokens);
    let total_tokens = record.input_tokens.saturating_add(record.output_tokens);

    let span_name = match record.level {
        LangfuseLevel::Default => "ai-decision",
        LangfuseLevel::Warning => "ai-decision-rejected",
        LangfuseLevel::Error => "ai-decision-error",
    };

    let usage_details = json!({
        "input": uncached_input,
        "cached_input": record.cached_input_tokens,
        "output": record.output_tokens,
        "total": total_tokens,
    })
    .to_string();

    let mut attributes = vec![
        otlp_string_attr("langfuse.trace.name", "spellwake-ai-match"),
        otlp_string_array_attr(
            "langfuse.trace.tags",
            &["spellwake", "ai-runtime", record.tier],
        ),
        otlp_string_attr(
            "langfuse.trace.metadata.game_id",
            record.game_id.to_string(),
        ),
        otlp_string_attr("langfuse.trace.metadata.runner_label", runner_label),
        otlp_string_attr("langfuse.observation.type", "generation"),
        otlp_string_attr("langfuse.observation.model.name", &record.model),
        otlp_string_attr("langfuse.observation.input", &record.prompt),
        otlp_string_attr("langfuse.observation.output", &record.output_text),
        otlp_string_attr("langfuse.observation.usage_details", usage_details),
        otlp_string_attr("langfuse.observation.level", record.level.as_str()),
        otlp_string_attr(
            "langfuse.observation.metadata.seat_id",
            record.seat_id.to_string(),
        ),
        otlp_string_attr("langfuse.observation.metadata.tier", record.tier),
        otlp_int_attr(
            "langfuse.observation.metadata.attempt",
            u64::try_from(record.attempt).unwrap_or(u64::MAX),
        ),
        otlp_string_attr("langfuse.observation.metadata.boundary", record.boundary),
        otlp_int_attr(
            "langfuse.observation.metadata.latency_ms",
            record.latency_ms,
        ),
    ];

    if let Some(status_message) = &record.status_message {
        attributes.push(otlp_string_attr(
            "langfuse.observation.status_message",
            status_message,
        ));
    }
    if let Some(turn_number) = record.turn_number {
        attributes.push(otlp_int_attr(
            "langfuse.observation.metadata.turn_number",
            turn_number,
        ));
    }
    if let Some(phase) = &record.phase {
        attributes.push(otlp_string_attr(
            "langfuse.observation.metadata.phase",
            phase,
        ));
    }
    if let Some(committed_action) = &record.committed_action {
        attributes.push(otlp_string_attr(
            "langfuse.observation.metadata.committed_action",
            committed_action,
        ));
    }
    if let Some(delegate_pass) = record.delegate_pass {
        attributes.push(otlp_bool_attr(
            "langfuse.observation.metadata.delegate_pass",
            delegate_pass,
        ));
    }

    let status = match record.level {
        LangfuseLevel::Error => json!({
            "code": OTEL_STATUS_CODE_ERROR,
            "message": record.status_message.as_deref().unwrap_or("ai-decision-error"),
        }),
        LangfuseLevel::Default | LangfuseLevel::Warning => json!({
            "code": OTEL_STATUS_CODE_OK,
        }),
    };

    json!({
        "resourceSpans": [{
            "resource": {
                "attributes": [
                    otlp_string_attr("service.name", "spellwake-application"),
                ]
            },
            "scopeSpans": [{
                "scope": {
                    "name": "spellwake.ai_runtime.langfuse",
                },
                "spans": [{
                    "traceId": trace_id,
                    "spanId": span_id,
                    "name": span_name,
                    "kind": OTEL_SPAN_KIND_INTERNAL,
                    "startTimeUnixNano": unix_nanos_string(started_at),
                    "endTimeUnixNano": unix_nanos_string(*finished_at),
                    "status": status,
                    "attributes": attributes,
                }]
            }]
        }]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::oneshot,
    };

    fn find_attr<'a>(attrs: &'a [Value], key: &str) -> &'a Value {
        attrs
            .iter()
            .find(|a| a["key"] == key)
            .unwrap_or_else(|| panic!("missing OTLP attribute {key}"))
            .get("value")
            .expect("attribute value")
    }

    #[tokio::test]
    async fn posts_otlp_v4_generation_with_basic_auth_and_usage_split() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let (done_tx, done_rx) = oneshot::channel::<String>();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = socket.read(&mut chunk).await.expect("read");
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(header_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&buf[..header_end]);
                    let content_len = headers
                        .lines()
                        .find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if buf.len() >= header_end + 4 + content_len {
                        break;
                    }
                }
            }
            let _ = socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .await;
            let _ = done_tx.send(String::from_utf8_lossy(&buf).into_owned());
        });

        let recorder = LangfuseRecorder::spawn(LangfuseConfig {
            base_url: format!("http://{addr}"),
            public_key: "pk-lf-test".to_owned(),
            secret_key: "sk-lf-secret".to_owned(),
            runner_label: "fly-iad-1".to_owned(),
        })
        .expect("spawn recorder");

        let game_id = Uuid::new_v4();
        let seat_id = Uuid::new_v4();
        recorder.record_generation(AiGenerationRecord {
            game_id,
            seat_id,
            tier: "normal",
            model: "gpt-6-luna".to_owned(),
            attempt: 0,
            boundary: "priority",
            turn_number: Some(3),
            phase: Some("precombat_main".to_owned()),
            latency_ms: 840,
            input_tokens: 1500,
            cached_input_tokens: 1200,
            output_tokens: 45,
            prompt: "compact prompt state".to_owned(),
            output_text: r#"{"action":{"kind":"pass"}}"#.to_owned(),
            level: LangfuseLevel::Default,
            status_message: None,
            committed_action: Some("pass".to_owned()),
            delegate_pass: Some(true),
        });

        let raw_http = tokio::time::timeout(Duration::from_secs(3), done_rx)
            .await
            .expect("received HTTP request")
            .expect("oneshot ok");

        assert!(raw_http.starts_with("POST /api/public/otel/v1/traces HTTP/1.1"));
        let lower_headers = raw_http
            .split_once("\r\n\r\n")
            .expect("http header separator")
            .0
            .to_ascii_lowercase();
        let expected_auth = format!(
            "authorization: Basic {}",
            STANDARD.encode("pk-lf-test:sk-lf-secret")
        );
        assert!(
            lower_headers.contains(&expected_auth.to_ascii_lowercase()),
            "missing Basic auth header in request"
        );
        assert!(
            lower_headers.contains("x-langfuse-ingestion-version: 4"),
            "missing Langfuse v4 ingestion version header"
        );

        let body_str = raw_http
            .split_once("\r\n\r\n")
            .expect("http body separator")
            .1;
        let body: Value = serde_json::from_str(body_str).expect("valid JSON body");
        let span = &body["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
        assert_eq!(span["traceId"], game_id.simple().to_string());
        assert_eq!(span["spanId"].as_str().expect("spanId").len(), 16);
        assert_eq!(span["name"], "ai-decision");
        assert_eq!(span["kind"], 1);
        assert_eq!(span["status"]["code"], 1);

        let start_ns: u128 = span["startTimeUnixNano"]
            .as_str()
            .expect("startTimeUnixNano string")
            .parse()
            .expect("u128 start");
        let end_ns: u128 = span["endTimeUnixNano"]
            .as_str()
            .expect("endTimeUnixNano string")
            .parse()
            .expect("u128 end");
        assert_eq!(end_ns - start_ns, 840_000_000);

        let attrs = span["attributes"].as_array().expect("attributes array");
        assert_eq!(
            find_attr(attrs, "langfuse.trace.name")["stringValue"],
            "spellwake-ai-match"
        );
        assert_eq!(
            find_attr(attrs, "langfuse.observation.type")["stringValue"],
            "generation"
        );
        assert_eq!(
            find_attr(attrs, "langfuse.observation.model.name")["stringValue"],
            "gpt-6-luna"
        );
        assert_eq!(
            find_attr(attrs, "langfuse.observation.level")["stringValue"],
            "DEFAULT"
        );
        assert_eq!(
            find_attr(attrs, "langfuse.observation.input")["stringValue"],
            "compact prompt state"
        );
        assert_eq!(
            find_attr(attrs, "langfuse.observation.output")["stringValue"],
            r#"{"action":{"kind":"pass"}}"#
        );
        assert_eq!(
            find_attr(attrs, "langfuse.observation.metadata.turn_number")["intValue"],
            "3"
        );
        assert_eq!(
            find_attr(attrs, "langfuse.observation.metadata.delegate_pass")["boolValue"],
            true
        );

        let usage: Value = serde_json::from_str(
            find_attr(attrs, "langfuse.observation.usage_details")["stringValue"]
                .as_str()
                .expect("usage_details JSON string"),
        )
        .expect("parse usage_details");
        assert_eq!(usage["input"], 300);
        assert_eq!(usage["cached_input"], 1200);
        assert_eq!(usage["output"], 45);
        assert_eq!(usage["total"], 1545);
    }
}
