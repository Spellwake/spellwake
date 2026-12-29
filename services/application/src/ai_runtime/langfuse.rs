//! Non-blocking Langfuse REST ingestion client for live Spellwake AI matches.
//!
//! Emits one Langfuse trace per `game_id` (`trace-create`, idempotently upserted)
//! and one `generation-create` observation per AI LLM attempt (with `model`,
//! `startTime`/`endTime`, `usageDetails` split into uncached `input`,
//! `cached_input`, `output`, and `total`, plus `level`/`statusMessage` for
//! rejections and errors) as well as `event-create` when a safe fallback fires.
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
const LANGFUSE_QUEUE_CAPACITY: usize = 512;
const LANGFUSE_HTTP_TIMEOUT: Duration = Duration::from_secs(5);

/// Configuration for Langfuse REST ingestion.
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

/// Telemetry for a safe fallback action committed after retries exhausted.
#[derive(Debug, Clone)]
pub struct AiFallbackRecord {
    pub game_id: Uuid,
    pub seat_id: Uuid,
    pub tier: &'static str,
    pub boundary: &'static str,
    pub turn_number: Option<u64>,
    pub phase: Option<String>,
    pub action_summary: String,
}

enum LangfuseEnvelope {
    Generation {
        record: Box<AiGenerationRecord>,
        finished_at: DateTime<Utc>,
    },
    Fallback {
        record: Box<AiFallbackRecord>,
        occurred_at: DateTime<Utc>,
    },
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
        let endpoint = format!("{}/api/public/ingestion", config.base_url);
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
                let payload = build_ingestion_payload(&envelope, &runner_label);
                let result = client
                    .post(&endpoint)
                    .header("Authorization", &auth_header)
                    .header("Content-Type", "application/json")
                    .json(&payload)
                    .send()
                    .await;
                match result {
                    Ok(resp) if resp.status().is_success() => {}
                    Ok(resp) if resp.status() == reqwest::StatusCode::GONE => {
                        tracing::warn!("Langfuse ingestion returned 410 Gone, skipping observations for five minutes");
                        resume = tokio::time::Instant::now() + Duration::from_secs(300);
                    }
                    Ok(resp) => {
                        tracing::warn!(
                            status = resp.status().as_u16(),
                            "Langfuse ingestion returned non-success status"
                        );
                    }
                    Err(err) => {
                        tracing::warn!(
                            is_timeout = err.is_timeout(),
                            is_connect = err.is_connect(),
                            "Langfuse ingestion request failed"
                        );
                    }
                }
            }
        });

        Ok(Self { tx })
    }

    /// Queue an AI generation observation without blocking the caller.
    pub fn record_generation(&self, record: AiGenerationRecord) {
        let envelope = LangfuseEnvelope::Generation {
            record: Box::new(record),
            finished_at: Utc::now(),
        };
        if self.tx.try_send(envelope).is_err() {
            tracing::debug!("Langfuse telemetry queue full or closed; dropping generation");
        }
    }

    /// Queue a safe fallback event without blocking the caller.
    pub fn record_fallback(&self, record: AiFallbackRecord) {
        let envelope = LangfuseEnvelope::Fallback {
            record: Box::new(record),
            occurred_at: Utc::now(),
        };
        if self.tx.try_send(envelope).is_err() {
            tracing::debug!("Langfuse telemetry queue full or closed; dropping fallback event");
        }
    }
}

fn build_ingestion_payload(envelope: &LangfuseEnvelope, runner_label: &str) -> Value {
    match envelope {
        LangfuseEnvelope::Generation {
            record,
            finished_at,
        } => {
            let now_iso = finished_at.to_rfc3339();
            let latency_i64 = i64::try_from(record.latency_ms).unwrap_or(i64::MAX);
            let started_at = *finished_at - ChronoDuration::milliseconds(latency_i64);
            let start_iso = started_at.to_rfc3339();
            let trace_id = record.game_id.to_string();
            let uncached_input = record
                .input_tokens
                .saturating_sub(record.cached_input_tokens);
            let total_tokens = record.input_tokens.saturating_add(record.output_tokens);

            let trace_event = json!({
                "id": Uuid::new_v4().to_string(),
                "timestamp": now_iso,
                "type": "trace-create",
                "body": {
                    "id": trace_id,
                    "name": "spellwake-ai-match",
                    "timestamp": start_iso,
                    "tags": ["spellwake", "ai-runtime", record.tier],
                    "metadata": {
                        "game_id": record.game_id.to_string(),
                        "runner_label": runner_label,
                    }
                }
            });

            let gen_name = match record.level {
                LangfuseLevel::Default => "ai-decision",
                LangfuseLevel::Warning => "ai-decision-rejected",
                LangfuseLevel::Error => "ai-decision-error",
            };

            let generation_event = json!({
                "id": Uuid::new_v4().to_string(),
                "timestamp": now_iso,
                "type": "generation-create",
                "body": {
                    "id": Uuid::new_v4().to_string(),
                    "traceId": record.game_id.to_string(),
                    "name": gen_name,
                    "startTime": start_iso,
                    "endTime": now_iso,
                    "model": record.model,
                    "input": record.prompt,
                    "output": record.output_text,
                    "usageDetails": {
                        "input": uncached_input,
                        "cached_input": record.cached_input_tokens,
                        "output": record.output_tokens,
                        "total": total_tokens,
                    },
                    "level": record.level.as_str(),
                    "statusMessage": record.status_message,
                    "metadata": {
                        "seat_id": record.seat_id.to_string(),
                        "tier": record.tier,
                        "attempt": record.attempt,
                        "boundary": record.boundary,
                        "turn_number": record.turn_number,
                        "phase": record.phase,
                        "latency_ms": record.latency_ms,
                        "committed_action": record.committed_action,
                        "delegate_pass": record.delegate_pass,
                    }
                }
            });

            json!({ "batch": [trace_event, generation_event] })
        }
        LangfuseEnvelope::Fallback {
            record,
            occurred_at,
        } => {
            let now_iso = occurred_at.to_rfc3339();
            let trace_id = record.game_id.to_string();

            let trace_event = json!({
                "id": Uuid::new_v4().to_string(),
                "timestamp": now_iso,
                "type": "trace-create",
                "body": {
                    "id": trace_id,
                    "name": "spellwake-ai-match",
                    "timestamp": now_iso,
                    "tags": ["spellwake", "ai-runtime", record.tier],
                    "metadata": {
                        "game_id": record.game_id.to_string(),
                        "runner_label": runner_label,
                    }
                }
            });

            let fallback_event = json!({
                "id": Uuid::new_v4().to_string(),
                "timestamp": now_iso,
                "type": "event-create",
                "body": {
                    "id": Uuid::new_v4().to_string(),
                    "traceId": record.game_id.to_string(),
                    "name": "ai-fallback-committed",
                    "startTime": now_iso,
                    "level": LangfuseLevel::Warning.as_str(),
                    "statusMessage": "AI retries exhausted; committed safe fallback action",
                    "output": record.action_summary,
                    "metadata": {
                        "seat_id": record.seat_id.to_string(),
                        "tier": record.tier,
                        "boundary": record.boundary,
                        "turn_number": record.turn_number,
                        "phase": record.phase,
                    }
                }
            });

            json!({ "batch": [trace_event, fallback_event] })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::oneshot,
    };

    #[tokio::test]
    async fn posts_trace_and_generation_with_basic_auth_and_usage_split() {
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
                .write_all(b"HTTP/1.1 207 Multi-Status\r\nContent-Length: 2\r\n\r\n{}")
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

        assert!(raw_http.starts_with("POST /api/public/ingestion HTTP/1.1"));
        let expected_auth = format!(
            "authorization: Basic {}",
            STANDARD.encode("pk-lf-test:sk-lf-secret")
        );
        assert!(
            raw_http
                .to_ascii_lowercase()
                .contains(&expected_auth.to_ascii_lowercase()),
            "missing Basic auth header in request"
        );

        let body_str = raw_http
            .split_once("\r\n\r\n")
            .expect("http body separator")
            .1;
        let body: Value = serde_json::from_str(body_str).expect("valid JSON body");
        let batch = body["batch"].as_array().expect("batch array");
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0]["type"], "trace-create");
        assert_eq!(batch[0]["body"]["id"], game_id.to_string());
        assert_eq!(batch[1]["type"], "generation-create");
        assert_eq!(batch[1]["body"]["traceId"], game_id.to_string());
        assert_eq!(batch[1]["body"]["model"], "gpt-6-luna");
        assert_eq!(batch[1]["body"]["usageDetails"]["input"], 300);
        assert_eq!(batch[1]["body"]["usageDetails"]["cached_input"], 1200);
        assert_eq!(batch[1]["body"]["usageDetails"]["output"], 45);
        assert_eq!(batch[1]["body"]["usageDetails"]["total"], 1545);
        assert_eq!(batch[1]["body"]["metadata"]["turn_number"], 3);
        assert_eq!(batch[1]["body"]["metadata"]["delegate_pass"], true);
    }
}
