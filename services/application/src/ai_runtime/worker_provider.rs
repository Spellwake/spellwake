//! Canonical `ai-worker-v2` wire contract and HTTP `AiDecisionProvider` for
//! Cloudflare Dynamic Workers (or Worker + per-seat Durable Objects).
//!
//! Rust `NativeGameRuntime` remains the sole rules, state-custody, and
//! legal-action authority. Worker isolates receive only seat-scoped prompts,
//! compact state, and canonical legal-action schemas — never controller custody
//! secrets — and return structured decisions validated fail-closed in Rust.
use super::{
    compact::COMPACT_ACTION_GUIDE,
    provider::{
        AiDecisionProvider, AiModelRequest, AiModelResponse, AiProviderError, AiTierCatalog,
        AiUsage, ReasoningEffort,
    },
    quota::AiTier,
};
use crate::player_wire::{NativeRevision, PlayerAction, PlayerBasis};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    fmt,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Canonical wire protocol version shared 1:1 with `@spellwake/application-contracts`.
pub const AI_WORKER_PROTOCOL_VERSION: &str = "ai-worker-v2";

/// Decision endpoint path appended to `WorkerProviderConfig::endpoint_url`.
pub const AI_WORKER_DECIDE_PATH: &str = "/v1/ai/decide";

/// Optional read-only dry-run probe endpoint path on the authoritative Rust host.
pub const AI_WORKER_PROBE_PATH: &str = "/v1/internal/ai/probe";

/// Read-only player-perspective screenshot endpoint path on the authoritative Rust host.
pub const AI_WORKER_SCREENSHOT_PATH: &str = "/v1/internal/ai/screenshot";

/// HTTP header carrying the canonical worker protocol version.
pub const AI_WORKER_PROTOCOL_HEADER: &str = "X-Spellwake-Protocol";

/// HTTP header carrying `{game_id}:{seat_id}` for Durable Object / Dynamic Worker affinity.
pub const AI_WORKER_GAME_SEAT_HEADER: &str = "X-Spellwake-Game-Seat";

/// Default HTTP timeout when `SPELLWAKE_AI_WORKER_TIMEOUT_MS` is unset.
pub const DEFAULT_WORKER_TIMEOUT: Duration = Duration::from_secs(45);

/// Default HTTP timeout for Advanced-tier (`xhigh`) decisions (fits under the 120s turn response timer).
pub const DEFAULT_WORKER_ADVANCED_TIMEOUT: Duration = Duration::from_secs(105);

/// Maximum candidates accepted in a single read-only dry-run probe request.
pub const MAX_PROBE_CANDIDATES: usize = 64;

/// Decision boundary offered to the AI isolate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AiWorkerBoundary {
    Priority,
    RequiredDecision,
    DraftPick,
    LimitedDeckbuild,
    Sideboard,
}

/// Prompt payload forwarded to the Dynamic Worker isolate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerPrompt {
    pub system: String,
    pub user: String,
    pub compact_state: Map<String, Value>,
}

/// Retry and recent-history context for one AI decision boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerDecisionContext {
    pub attempt: u32,
    pub max_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_rejection: Option<String>,
    pub own_recent: Vec<String>,
}

/// Canonical `ai-worker-v2` request body posted to `POST {endpoint_url}/v1/ai/decide`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerDecisionRequest {
    pub protocol_version: String,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub tier: AiTier,
    pub boundary: AiWorkerBoundary,
    pub basis: PlayerBasis,
    pub prompt: AiWorkerPrompt,
    pub response_schema: Map<String, Value>,
    pub context: AiWorkerDecisionContext,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_cache_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_override: Option<String>,
}

impl AiWorkerDecisionRequest {
    /// Validate wire invariants before dispatch or after deserialization.
    /// # Errors
    /// Returns a safe static error description if any protocol invariant is violated.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol_version != AI_WORKER_PROTOCOL_VERSION {
            return Err("unexpected worker protocol version");
        }
        if self.game_id.is_nil()
            || self.seat_id.is_nil()
            || self.basis.game_id.is_nil()
            || self.basis.context_id.is_nil()
        {
            return Err("worker decision request contains nil identifier");
        }
        if self.basis.game_id != self.game_id {
            return Err("worker decision basis gameId must match gameId");
        }
        if self.prompt.system.is_empty() || self.prompt.user.is_empty() {
            return Err("worker decision prompt system and user must be non-empty");
        }
        if self.context.attempt == 0
            || self.context.max_attempts == 0
            || self.context.attempt > self.context.max_attempts
        {
            return Err("worker decision context attempt range is invalid");
        }
        if self.prompt_cache_key.as_deref().is_some_and(str::is_empty) {
            return Err("worker decision promptCacheKey cannot be empty");
        }
        if self.model_override.as_deref().is_some_and(str::is_empty) {
            return Err("worker decision modelOverride cannot be empty");
        }
        if self.effort_override.as_deref().is_some_and(str::is_empty) {
            return Err("worker decision effortOverride cannot be empty");
        }
        Ok(())
    }
}

/// Optional pass-delegation scheduling hints returned by the worker isolate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerScheduling {
    pub delegate_pass: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_skips: Option<u32>,
}

/// Optional model and isolate telemetry reported by the worker isolate.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerTelemetry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_isolate_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_mode_used: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_executions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshots_taken: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_calls: Option<u32>,
}

/// Canonical `ai-worker-v2` response body returned from `POST {endpoint_url}/v1/ai/decide`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerDecisionResponse {
    pub protocol_version: String,
    pub plan: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduling: Option<AiWorkerScheduling>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<AiWorkerTelemetry>,
}

impl AiWorkerDecisionResponse {
    /// Validate protocol version and strict response invariants.
    /// # Errors
    /// Returns `AiProviderError::MalformedResponse` if any invariant fails.
    pub fn validate(&self) -> Result<(), AiProviderError> {
        if self.protocol_version != AI_WORKER_PROTOCOL_VERSION {
            return Err(AiProviderError::MalformedResponse(
                "unexpected worker protocol version",
            ));
        }
        let has_action_obj = self.plan.get("action").is_some_and(Value::is_object);
        let has_kind_str = self
            .plan
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|k| !k.is_empty());
        let has_limited_fields = self.plan.get("pickItemIds").is_some_and(Value::is_array)
            || self.plan.get("pickIndex").is_some_and(Value::is_u64)
            || self.plan.get("mainboard").is_some_and(Value::is_array)
            || self.plan.get("keepDeck").is_some_and(Value::is_boolean);
        if !has_action_obj && !has_kind_str && !has_limited_fields {
            return Err(AiProviderError::MalformedResponse(
                "worker response plan missing action, kind, or limited/sideboard payload",
            ));
        }
        if let Some(sched) = &self.scheduling
            && let Some(wake) = &sched.wake
            && wake.iter().any(String::is_empty)
        {
            return Err(AiProviderError::MalformedResponse(
                "worker scheduling wake entry cannot be empty",
            ));
        }
        if let Some(tel) = &self.telemetry
            && (tel.model.as_deref().is_some_and(str::is_empty)
                || tel.effort.as_deref().is_some_and(str::is_empty)
                || tel.worker_isolate_id.as_deref().is_some_and(str::is_empty))
        {
            return Err(AiProviderError::MalformedResponse(
                "worker telemetry string fields cannot be empty",
            ));
        }
        Ok(())
    }
}

/// Optional read-only dry-run probe request (`POST /v1/internal/ai/probe`).
///
/// Deliberately implements a redacted `Debug` so issued `PlayerHandle` tokens
/// inside `candidates` are never formatted into diagnostics.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerProbeRequest {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub basis: PlayerBasis,
    pub candidates: Vec<PlayerAction>,
}

impl fmt::Debug for AiWorkerProbeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiWorkerProbeRequest")
            .field("game_id", &self.game_id)
            .field("seat_id", &self.seat_id)
            .field("basis", &self.basis)
            .field("candidate_count", &self.candidates.len())
            .finish()
    }
}

impl AiWorkerProbeRequest {
    /// Validate probe request invariants before running dry-run legality checks.
    /// # Errors
    /// Returns a safe static error description if any invariant fails.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.game_id.is_nil()
            || self.seat_id.is_nil()
            || self.basis.game_id.is_nil()
            || self.basis.context_id.is_nil()
        {
            return Err("probe request contains nil identifier");
        }
        if self.basis.game_id != self.game_id {
            return Err("probe request basis gameId must match gameId");
        }
        if self.candidates.is_empty() || self.candidates.len() > MAX_PROBE_CANDIDATES {
            return Err("probe request must contain between 1 and 64 candidates");
        }
        Ok(())
    }
}

/// Wire request accepted by `POST /v1/internal/ai/probe` supporting both compact
/// Dynamic Worker handles (`"h1"`, `"b1"`, `"opp"`, `"cast-batch"`) and native
/// `PlayerAction` objects (`n1.*` handles).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerRawProbeRequest {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    pub basis: PlayerBasis,
    pub candidates: Vec<Value>,
}

impl fmt::Debug for AiWorkerRawProbeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiWorkerRawProbeRequest")
            .field("game_id", &self.game_id)
            .field("seat_id", &self.seat_id)
            .field("basis", &self.basis)
            .field("candidate_count", &self.candidates.len())
            .finish()
    }
}

impl AiWorkerRawProbeRequest {
    /// Validate probe request invariants before compact-handle expansion and dry-run checks.
    /// # Errors
    /// Returns a safe static error description if any invariant fails.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.game_id.is_nil()
            || self.seat_id.is_nil()
            || self.basis.game_id.is_nil()
            || self.basis.context_id.is_nil()
        {
            return Err("probe request contains nil identifier");
        }
        if self.basis.game_id != self.game_id {
            return Err("probe request basis gameId must match gameId");
        }
        if self.candidates.is_empty() || self.candidates.len() > MAX_PROBE_CANDIDATES {
            return Err("probe request must contain between 1 and 64 candidates");
        }
        if !self.candidates.iter().all(Value::is_object) {
            return Err("probe candidates must be JSON objects");
        }
        Ok(())
    }
}

/// Per-candidate legality outcome returned by `POST /v1/internal/ai/probe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerProbeResult {
    pub index: u32,
    pub legal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Read-only dry-run probe response returned by `POST /v1/internal/ai/probe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerProbeResponse {
    pub results: Vec<AiWorkerProbeResult>,
}

impl AiWorkerProbeResponse {
    /// Validate probe response invariants matching `aiWorkerProbeResponseSchema`.
    /// # Errors
    /// Returns a safe static error description if result bounds or non-empty reason fail.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.results.len() > MAX_PROBE_CANDIDATES {
            return Err("probe response exceeds maximum 64 results");
        }
        if self
            .results
            .iter()
            .any(|r| r.reason.as_deref().is_some_and(str::is_empty))
        {
            return Err("probe result reason cannot be empty");
        }
        Ok(())
    }
}

/// Visual perspective requested by an AI Dynamic Worker via `POST /v1/internal/ai/screenshot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AiWorkerScreenshotView {
    Current,
    Board,
    Seat,
    Overview,
    Draft,
    Deckbuild,
    Sideboard,
}

/// Read-only player-perspective screenshot request posted to `POST /v1/internal/ai/screenshot`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerScreenshotRequest {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pub game_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pub event_id: Option<Uuid>,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pub match_id: Option<Uuid>,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub seat_id: Uuid,
    #[serde(default)]
    pub basis: Option<PlayerBasis>,
    pub view: AiWorkerScreenshotView,
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    pub target_seat_id: Option<Uuid>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub snapshot_context: Option<Map<String, Value>>,
}

impl AiWorkerScreenshotRequest {
    /// Validate screenshot request invariants before rendering.
    /// # Errors
    /// Returns a safe static error description if identifiers or canvas bounds are invalid.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.seat_id.is_nil() {
            return Err("screenshot request contains nil seatId");
        }
        if let Some(game_id) = self.game_id
            && game_id.is_nil()
        {
            return Err("screenshot request contains nil gameId");
        }
        if let Some(target) = self.target_seat_id
            && target.is_nil()
        {
            return Err("screenshot request contains nil targetSeatId");
        }
        if let (Some(game_id), Some(basis)) = (self.game_id, &self.basis)
            && (basis.game_id != game_id || basis.context_id.is_nil())
        {
            return Err("screenshot request basis does not match gameId");
        }
        if let Some(w) = self.width
            && !(super::screenshot::MIN_SCREENSHOT_WIDTH..=super::screenshot::MAX_SCREENSHOT_WIDTH)
                .contains(&w)
        {
            return Err("screenshot width out of bounds");
        }
        if let Some(h) = self.height
            && !(super::screenshot::MIN_SCREENSHOT_HEIGHT
                ..=super::screenshot::MAX_SCREENSHOT_HEIGHT)
                .contains(&h)
        {
            return Err("screenshot height out of bounds");
        }
        Ok(())
    }
}

/// Player-perspective screenshot response returned from `POST /v1/internal/ai/screenshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiWorkerScreenshotResponse {
    pub protocol_version: String,
    pub mime_type: String,
    pub width: u32,
    pub height: u32,
    pub view: AiWorkerScreenshotView,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub viewer_seat_id: Uuid,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::identifiers::nullable_uuid"
    )]
    pub target_seat_id: Option<Uuid>,
    pub image_base64: String,
    pub caption: String,
}

impl AiWorkerScreenshotResponse {
    /// Validate screenshot response invariants matching `aiWorkerScreenshotResponseSchema`.
    /// # Errors
    /// Returns a safe static error description if any invariant fails.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol_version != AI_WORKER_PROTOCOL_VERSION {
            return Err("unexpected screenshot protocol version");
        }
        if self.mime_type != "image/png" {
            return Err("unsupported screenshot mimeType");
        }
        if self.viewer_seat_id.is_nil() {
            return Err("screenshot response contains nil viewerSeatId");
        }
        if self.width == 0
            || self.height == 0
            || self.image_base64.is_empty()
            || self.caption.is_empty()
        {
            return Err("screenshot response contains empty image or caption");
        }
        Ok(())
    }
}

/// Connection configuration for [`WorkerDecisionProvider`].
///
/// Redacts `bearer_token` in `Debug` output so credentials cannot leak into logs.
#[derive(Clone, PartialEq, Eq)]
pub struct WorkerProviderConfig {
    pub endpoint_url: String,
    pub bearer_token: Option<String>,
    pub timeout: Duration,
}

impl fmt::Debug for WorkerProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkerProviderConfig")
            .field("endpoint_url", &self.endpoint_url)
            .field(
                "bearer_token",
                &self.bearer_token.as_ref().map(|_| "<redacted>"),
            )
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl WorkerProviderConfig {
    /// Load Cloudflare Dynamic Worker provider configuration from environment variables:
    /// - `SPELLWAKE_AI_WORKER_URL` (required)
    /// - `SPELLWAKE_AI_WORKER_TOKEN` (optional Bearer token)
    /// - `SPELLWAKE_AI_WORKER_TIMEOUT_MS` (optional positive integer milliseconds)
    /// # Errors
    /// Returns `AiProviderError::Configuration` when required variables are missing or invalid.
    pub fn from_env() -> Result<Self, AiProviderError> {
        let endpoint_url = std::env::var("SPELLWAKE_AI_WORKER_URL")
            .map_err(|_| {
                AiProviderError::Configuration(
                    "SPELLWAKE_AI_WORKER_URL required for cloudflare-worker provider",
                )
            })?
            .trim()
            .to_owned();
        if endpoint_url.is_empty() {
            return Err(AiProviderError::Configuration(
                "SPELLWAKE_AI_WORKER_URL cannot be empty",
            ));
        }

        let bearer_token = std::env::var("SPELLWAKE_AI_WORKER_TOKEN")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());

        let timeout = match std::env::var("SPELLWAKE_AI_WORKER_TIMEOUT_MS") {
            Ok(raw) if !raw.trim().is_empty() => {
                let ms = raw.trim().parse::<u64>().map_err(|_| {
                    AiProviderError::Configuration(
                        "SPELLWAKE_AI_WORKER_TIMEOUT_MS must be a positive integer",
                    )
                })?;
                if ms == 0 {
                    return Err(AiProviderError::Configuration(
                        "SPELLWAKE_AI_WORKER_TIMEOUT_MS must be greater than zero",
                    ));
                }
                Duration::from_millis(ms)
            }
            _ => DEFAULT_WORKER_TIMEOUT,
        };

        Ok(Self {
            endpoint_url,
            bearer_token,
            timeout,
        })
    }
}

/// HTTP `AiDecisionProvider` targeting a Cloudflare Dynamic Worker / Durable Object endpoint
/// over the canonical `ai-worker-v2` wire protocol.
pub struct WorkerDecisionProvider {
    client: reqwest::blocking::Client,
    decide_endpoint: String,
    bearer_token: Option<String>,
    timeout: Duration,
    advanced_timeout: Duration,
}

impl fmt::Debug for WorkerDecisionProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkerDecisionProvider")
            .field("decide_endpoint", &self.decide_endpoint)
            .field(
                "bearer_token",
                &self.bearer_token.as_ref().map(|_| "<redacted>"),
            )
            .field("timeout", &self.timeout)
            .field("advanced_timeout", &self.advanced_timeout)
            .finish()
    }
}

impl WorkerDecisionProvider {
    /// Construct and validate a Cloudflare Worker decision provider.
    /// # Errors
    /// Rejects invalid/non-HTTP(S) URLs, embedded URL credentials, zero timeout,
    /// malformed Bearer tokens, or HTTP client initialization failures.
    pub fn new(config: WorkerProviderConfig) -> Result<Self, AiProviderError> {
        let base = config.endpoint_url.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err(AiProviderError::Configuration(
                "worker endpoint URL cannot be empty",
            ));
        }
        let parsed = reqwest::Url::parse(base)
            .map_err(|_| AiProviderError::Configuration("invalid worker endpoint URL"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(AiProviderError::Configuration(
                "worker endpoint URL must use http or https with a host",
            ));
        }
        if !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(AiProviderError::Configuration(
                "worker endpoint URL must not include credentials, query, or fragment",
            ));
        }
        if config.timeout.is_zero() {
            return Err(AiProviderError::Configuration(
                "worker timeout must be greater than zero",
            ));
        }

        let bearer_token = match config.bearer_token {
            Some(raw) => {
                let trimmed = raw.trim().to_owned();
                if trimmed.is_empty() {
                    None
                } else {
                    HeaderValue::from_str(&format!("Bearer {trimmed}")).map_err(|_| {
                        AiProviderError::Configuration("invalid worker bearer token")
                    })?;
                    Some(trimmed)
                }
            }
            None => None,
        };

        let decide_endpoint = format!("{base}{AI_WORKER_DECIDE_PATH}");
        reqwest::Url::parse(&decide_endpoint)
            .map_err(|_| AiProviderError::Configuration("invalid worker decide endpoint URL"))?;

        let client = reqwest::blocking::Client::builder()
            .user_agent("spellwake-ai-worker-client/2")
            .build()
            .map_err(|_| AiProviderError::Configuration("worker HTTP client init failed"))?;

        let advanced_timeout = match std::env::var("SPELLWAKE_AI_WORKER_ADVANCED_TIMEOUT_MS") {
            Ok(raw) if !raw.trim().is_empty() => {
                let ms = raw.trim().parse::<u64>().map_err(|_| {
                    AiProviderError::Configuration(
                        "SPELLWAKE_AI_WORKER_ADVANCED_TIMEOUT_MS must be a positive integer",
                    )
                })?;
                if ms == 0 {
                    return Err(AiProviderError::Configuration(
                        "SPELLWAKE_AI_WORKER_ADVANCED_TIMEOUT_MS must be greater than zero",
                    ));
                }
                Duration::from_millis(ms)
            }
            _ => {
                if config.timeout >= DEFAULT_WORKER_TIMEOUT {
                    config.timeout.max(DEFAULT_WORKER_ADVANCED_TIMEOUT)
                } else {
                    config.timeout
                }
            }
        };

        Ok(Self {
            client,
            decide_endpoint,
            bearer_token,
            timeout: config.timeout,
            advanced_timeout,
        })
    }

    /// Resolve tier-specific HTTP timeout (Advanced `xhigh` gets an extended budget while staying
    /// within the multiplayer turn response clock).
    pub fn timeout_for_tier(&self, tier: AiTier) -> Duration {
        match tier {
            AiTier::Normal => self.timeout,
            AiTier::Advanced => self.advanced_timeout,
        }
    }

    /// Resolved decision endpoint URL (`{endpoint_url}/v1/ai/decide`).
    pub fn decide_endpoint(&self) -> &str {
        &self.decide_endpoint
    }

    /// Build the canonical HTTP headers for one `(game_id, seat_id)` decision call.
    /// # Errors
    /// Returns `AiProviderError::Configuration` if any header value cannot be encoded.
    pub fn build_headers(
        &self,
        game_id: Uuid,
        seat_id: Uuid,
    ) -> Result<HeaderMap, AiProviderError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(
            HeaderName::from_static("x-spellwake-protocol"),
            HeaderValue::from_static(AI_WORKER_PROTOCOL_VERSION),
        );
        let game_seat = format!("{game_id}:{seat_id}");
        let game_seat_val = HeaderValue::from_str(&game_seat)
            .map_err(|_| AiProviderError::Configuration("invalid game-seat header value"))?;
        headers.insert(
            HeaderName::from_static("x-spellwake-game-seat"),
            game_seat_val,
        );
        if let Some(token) = &self.bearer_token {
            let auth_val = HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|_| AiProviderError::Configuration("invalid worker bearer token"))?;
            headers.insert(AUTHORIZATION, auth_val);
        }
        Ok(headers)
    }

    /// Dispatch a fully-typed `ai-worker-v2` decision request and validate the typed response.
    /// # Errors
    /// Maps transport, timeout, HTTP status, and schema/protocol violations into `AiProviderError`.
    pub fn decide_structured(
        &self,
        request: &AiWorkerDecisionRequest,
    ) -> Result<AiWorkerDecisionResponse, AiProviderError> {
        request.validate().map_err(AiProviderError::Configuration)?;
        let headers = self.build_headers(request.game_id, request.seat_id)?;

        let timeout = self.timeout_for_tier(request.tier);
        let response = self
            .client
            .post(&self.decide_endpoint)
            .headers(headers)
            .timeout(timeout)
            .json(request)
            .send()
            .map_err(|err| {
                if err.is_timeout() {
                    AiProviderError::Timeout
                } else {
                    AiProviderError::Transport("worker request send failed".to_owned())
                }
            })?;

        let status = response.status().as_u16();
        if status == 408 || status == 429 || status >= 500 {
            return Err(AiProviderError::RetryableHttp(status));
        }
        if !(200..300).contains(&status) {
            return Err(AiProviderError::HttpStatus(status));
        }

        let parsed: AiWorkerDecisionResponse = response.json().map_err(|_| {
            AiProviderError::MalformedResponse("worker response failed ai-worker-v2 schema")
        })?;
        parsed.validate()?;
        Ok(parsed)
    }
}

impl AiDecisionProvider for WorkerDecisionProvider {
    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
        let started = Instant::now();
        let worker_request = build_decision_request(request)?;
        let worker_response = self.decide_structured(&worker_request)?;
        let wall_clock_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        response_to_model_response(request.tier, worker_response, wall_clock_ms)
    }
}

/// Adapt an [`AiModelRequest`] into a canonical [`AiWorkerDecisionRequest`].
fn build_decision_request(
    request: &AiModelRequest,
) -> Result<AiWorkerDecisionRequest, AiProviderError> {
    if request.game_id.is_nil() || request.seat_id.is_nil() {
        return Err(AiProviderError::Configuration(
            "AI model request contains nil game_id or seat_id",
        ));
    }
    let response_schema =
        request
            .schema
            .as_object()
            .cloned()
            .ok_or(AiProviderError::Configuration(
                "AI model request schema must be a JSON object",
            ))?;

    let (system, user, compact_state) = split_compact_prompt(&request.prompt);

    let boundary = match compact_state.get("boundary").and_then(Value::as_str) {
        Some("required_decision" | "required-decision") => AiWorkerBoundary::RequiredDecision,
        Some("draft_pick" | "draft-pick") => AiWorkerBoundary::DraftPick,
        Some("limited_deckbuild" | "limited-deckbuild") => AiWorkerBoundary::LimitedDeckbuild,
        Some("sideboard") => AiWorkerBoundary::Sideboard,
        _ => AiWorkerBoundary::Priority,
    };

    let basis = request
        .basis
        .clone()
        .filter(|b| b.game_id == request.game_id && !b.context_id.is_nil())
        .or_else(|| {
            compact_state
                .get("basis")
                .and_then(|v| serde_json::from_value::<PlayerBasis>(v.clone()).ok())
                .filter(|b| b.game_id == request.game_id && !b.context_id.is_nil())
        })
        .unwrap_or_else(|| PlayerBasis {
            game_id: request.game_id,
            context_id: request.game_id,
            epoch: NativeRevision::from(0),
            revision: NativeRevision::from(0),
        });

    let previous_rejection = compact_state
        .get("previous_rejection")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);

    let own_recent = compact_state
        .get("own_recent")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let attempt = if previous_rejection.is_some() { 2 } else { 1 };
    let prompt_cache_key = if request.cache_key.trim().is_empty() {
        None
    } else {
        Some(request.cache_key.clone())
    };

    let worker_req = AiWorkerDecisionRequest {
        protocol_version: AI_WORKER_PROTOCOL_VERSION.to_owned(),
        game_id: request.game_id,
        seat_id: request.seat_id,
        tier: request.tier,
        boundary,
        basis,
        prompt: AiWorkerPrompt {
            system,
            user,
            compact_state,
        },
        response_schema,
        context: AiWorkerDecisionContext {
            attempt,
            max_attempts: 3,
            previous_rejection,
            own_recent,
        },
        prompt_cache_key,
        model_override: request
            .model_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        effort_override: request.effort_override.map(|e| e.as_str().to_owned()),
    };
    worker_req
        .validate()
        .map_err(AiProviderError::Configuration)?;
    Ok(worker_req)
}

fn split_compact_prompt(prompt: &str) -> (String, String, Map<String, Value>) {
    const MARKER: &str = "\n\nSTATE:\n";
    if let Some((sys_part, state_part)) = prompt.split_once(MARKER) {
        let system = if sys_part.trim().is_empty() {
            COMPACT_ACTION_GUIDE.to_owned()
        } else {
            sys_part.to_owned()
        };
        let user = format!("STATE:\n{state_part}");
        let compact_state = serde_json::from_str::<Value>(state_part)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        (system, user, compact_state)
    } else {
        let user = if prompt.is_empty() {
            "STATE:\n{}".to_owned()
        } else {
            prompt.to_owned()
        };
        (COMPACT_ACTION_GUIDE.to_owned(), user, Map::new())
    }
}

/// Convert a validated [`AiWorkerDecisionResponse`] into an [`AiModelResponse`]
/// whose `raw_json` conforms to `HandleCodec::expand_reply`.
pub fn response_to_model_response(
    tier: AiTier,
    response: AiWorkerDecisionResponse,
    wall_clock_ms: u64,
) -> Result<AiModelResponse, AiProviderError> {
    response.validate()?;

    let is_limited_or_sideboard_plan = response
        .plan
        .get("pickItemIds")
        .is_some_and(Value::is_array)
        || response.plan.get("pickIndex").is_some_and(Value::is_u64)
        || response.plan.get("mainboard").is_some_and(Value::is_array)
        || response.plan.get("keepDeck").is_some_and(Value::is_boolean);

    let mut reply_obj = if response.plan.get("action").is_some_and(Value::is_object)
        || is_limited_or_sideboard_plan
    {
        response.plan
    } else {
        let mut wrapper = Map::new();
        wrapper.insert("action".to_owned(), Value::Object(response.plan));
        wrapper
    };

    if let Some(sched) = response.scheduling {
        reply_obj.insert("delegate_pass".to_owned(), Value::Bool(sched.delegate_pass));
        if let Some(wake) = sched.wake {
            reply_obj.insert(
                "wake".to_owned(),
                Value::Array(wake.into_iter().map(Value::String).collect()),
            );
        }
        if let Some(max_skips) = sched.max_skips {
            reply_obj.insert("max_skips".to_owned(), Value::from(max_skips));
        }
    } else {
        reply_obj
            .entry("delegate_pass".to_owned())
            .or_insert(Value::Bool(false));
        reply_obj
            .entry("wake".to_owned())
            .or_insert_with(|| Value::Array(Vec::new()));
        reply_obj
            .entry("max_skips".to_owned())
            .or_insert_with(|| Value::from(0_u32));
    }

    let raw_json = serde_json::to_string(&Value::Object(reply_obj))
        .map_err(|_| AiProviderError::MalformedResponse("failed to serialize worker plan"))?;

    let default_tier = AiTierCatalog::default();
    let default_cfg = default_tier.for_tier(tier);
    let telemetry = response.telemetry.unwrap_or_default();
    let model = telemetry
        .model
        .unwrap_or_else(|| format!("cloudflare-worker-{}", tier.as_str()));
    let effort = telemetry
        .effort
        .as_deref()
        .and_then(ReasoningEffort::parse)
        .unwrap_or(default_cfg.effort);
    let latency_ms = telemetry.latency_ms.unwrap_or(wall_clock_ms);
    let usage = AiUsage {
        input_tokens: telemetry.input_tokens.unwrap_or(0),
        cached_input_tokens: telemetry.cached_input_tokens.unwrap_or(0),
        output_tokens: telemetry.output_tokens.unwrap_or(0),
        reasoning_tokens: 0,
    };

    Ok(AiModelResponse {
        raw_json,
        model,
        effort,
        usage,
        latency_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    fn sample_uuid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn sample_decision_request() -> AiWorkerDecisionRequest {
        let game_id = sample_uuid(0x1111_1111_1111_4111_8111_1111_1111_1111);
        let context_id = sample_uuid(0x3333_3333_3333_4333_8333_3333_3333_3333);
        let seat_id = sample_uuid(0x4444_4444_4444_4444_8444_4444_4444_4444);
        let mut compact_state = Map::new();
        compact_state.insert("boundary".into(), json!("priority"));
        compact_state.insert("can_play_lands".into(), json!(["h1"]));
        let mut response_schema = Map::new();
        response_schema.insert("type".into(), json!("object"));

        AiWorkerDecisionRequest {
            protocol_version: AI_WORKER_PROTOCOL_VERSION.to_owned(),
            game_id,
            seat_id,
            tier: AiTier::Normal,
            boundary: AiWorkerBoundary::Priority,
            basis: PlayerBasis {
                game_id,
                context_id,
                epoch: NativeRevision::from(2),
                revision: NativeRevision::from(17),
            },
            prompt: AiWorkerPrompt {
                system: "System guide".into(),
                user: "STATE:\n{\"boundary\":\"priority\"}".into(),
                compact_state,
            },
            response_schema,
            context: AiWorkerDecisionContext {
                attempt: 1,
                max_attempts: 3,
                previous_rejection: None,
                own_recent: vec!["play-land h1".into()],
            },
            prompt_cache_key: Some(format!("spellwake:normal:{game_id}:{seat_id}")),
            model_override: None,
            effort_override: None,
        }
    }

    #[test]
    fn decision_request_and_response_roundtrip_camel_case_wire_contract() {
        let req = sample_decision_request();
        req.validate().expect("valid request");
        let serialized = serde_json::to_value(&req).expect("serialize request");
        assert_eq!(serialized["protocolVersion"], "ai-worker-v2");
        assert_eq!(serialized["boundary"], "priority");
        assert_eq!(serialized["tier"], "normal");
        assert_eq!(serialized["basis"]["epoch"], "2");
        assert_eq!(serialized["basis"]["revision"], "17");
        assert!(serialized.get("promptCacheKey").is_some());
        assert!(serialized["context"].get("previousRejection").is_none());

        let decoded: AiWorkerDecisionRequest =
            serde_json::from_value(serialized).expect("deserialize request");
        assert_eq!(decoded, req);

        // Unknown fields must fail closed.
        let mut bad_req = serde_json::to_value(&req).unwrap();
        bad_req["custodySecret"] = json!("leaked");
        assert!(serde_json::from_value::<AiWorkerDecisionRequest>(bad_req).is_err());

        // Decision response round-trip + protocol version validation.
        let resp_json = json!({
            "protocolVersion": "ai-worker-v2",
            "plan": { "kind": "play-land", "source": "h1" },
            "scheduling": {
                "delegatePass": true,
                "wake": ["own_main", "stack_changed"],
                "maxSkips": 8
            },
            "telemetry": {
                "model": "gpt-6.1-terra",
                "effort": "medium",
                "latencyMs": 325,
                "inputTokens": 2400,
                "outputTokens": 41,
                "cachedInputTokens": 2100,
                "workerIsolateId": "cf-isolate-42"
            }
        });
        let resp: AiWorkerDecisionResponse =
            serde_json::from_value(resp_json).expect("deserialize response");
        resp.validate().expect("valid response");
        let model_resp =
            response_to_model_response(AiTier::Normal, resp, 500).expect("convert to model resp");
        assert_eq!(model_resp.model, "gpt-6.1-terra");
        assert_eq!(model_resp.effort, ReasoningEffort::Medium);
        assert_eq!(model_resp.latency_ms, 325);
        assert_eq!(model_resp.usage.input_tokens, 2400);
        assert_eq!(model_resp.usage.cached_input_tokens, 2100);
        assert_eq!(model_resp.usage.output_tokens, 41);

        let raw_val: Value = serde_json::from_str(&model_resp.raw_json).expect("valid raw_json");
        assert_eq!(raw_val["action"]["kind"], "play-land");
        assert_eq!(raw_val["action"]["source"], "h1");
        assert_eq!(raw_val["delegate_pass"], true);
        assert_eq!(raw_val["max_skips"], 8);
        assert_eq!(raw_val["wake"], json!(["own_main", "stack_changed"]));
    }

    #[test]
    fn rejects_wrong_protocol_version_and_unknown_response_fields() {
        let wrong_version: AiWorkerDecisionResponse = serde_json::from_value(json!({
            "protocolVersion": "ai-worker-v1",
            "plan": { "kind": "pass" }
        }))
        .expect("syntactically valid json");
        assert!(matches!(
            wrong_version.validate(),
            Err(AiProviderError::MalformedResponse(_))
        ));

        let unknown_field = serde_json::from_value::<AiWorkerDecisionResponse>(json!({
            "protocolVersion": "ai-worker-v2",
            "plan": { "kind": "pass" },
            "unexpected": true
        }));
        assert!(unknown_field.is_err());
    }

    #[test]
    fn probe_request_and_response_roundtrip() {
        let game_id = sample_uuid(0x1111_1111_1111_4111_8111_1111_1111_1111);
        let context_id = sample_uuid(0x3333_3333_3333_4333_8333_3333_3333_3333);
        let seat_id = sample_uuid(0x4444_4444_4444_4444_8444_4444_4444_4444);

        let probe_req_json = json!({
            "gameId": game_id.to_string(),
            "seatId": seat_id.to_string(),
            "basis": {
                "gameId": game_id.to_string(),
                "contextId": context_id.to_string(),
                "epoch": "1",
                "revision": "5"
            },
            "candidates": [
                { "kind": "pass" }
            ]
        });
        let probe_req: AiWorkerProbeRequest =
            serde_json::from_value(probe_req_json).expect("deserialize probe request");
        probe_req.validate().expect("valid probe request");
        assert_eq!(probe_req.candidates.len(), 1);
        assert!(format!("{probe_req:?}").contains("candidate_count: 1"));

        let probe_resp_json = json!({
            "results": [
                { "index": 0, "legal": true },
                { "index": 1, "legal": false, "reason": "not active player" }
            ]
        });
        let probe_resp: AiWorkerProbeResponse =
            serde_json::from_value(probe_resp_json).expect("deserialize probe response");
        probe_resp.validate().expect("valid probe response");
        assert_eq!(probe_resp.results.len(), 2);
        assert!(probe_resp.results[0].legal);
        assert_eq!(
            probe_resp.results[1].reason.as_deref(),
            Some("not active player")
        );

        let empty_reason = AiWorkerProbeResponse {
            results: vec![AiWorkerProbeResult {
                index: 0,
                legal: false,
                reason: Some(String::new()),
            }],
        };
        assert!(empty_reason.validate().is_err());

        let too_many = AiWorkerProbeResponse {
            results: (0..=MAX_PROBE_CANDIDATES)
                .map(|i| AiWorkerProbeResult {
                    index: u32::try_from(i).unwrap_or(0),
                    legal: true,
                    reason: None,
                })
                .collect(),
        };
        assert!(too_many.validate().is_err());
    }

    #[test]
    fn builds_canonical_headers_and_redacts_token_in_debug() {
        let cfg = WorkerProviderConfig {
            endpoint_url: "https://ai.spellwake.workers.dev/".into(),
            bearer_token: Some("super-secret-worker-token".into()),
            timeout: Duration::from_secs(15),
        };
        let debug_cfg = format!("{cfg:?}");
        assert!(!debug_cfg.contains("super-secret-worker-token"));
        assert!(debug_cfg.contains("<redacted>"));

        let provider = WorkerDecisionProvider::new(cfg).expect("valid provider");
        assert_eq!(
            provider.decide_endpoint(),
            "https://ai.spellwake.workers.dev/v1/ai/decide"
        );
        let debug_provider = format!("{provider:?}");
        assert!(!debug_provider.contains("super-secret-worker-token"));

        let game_id = sample_uuid(0x1111_1111_1111_4111_8111_1111_1111_1111);
        let seat_id = sample_uuid(0x4444_4444_4444_4444_8444_4444_4444_4444);
        let headers = provider
            .build_headers(game_id, seat_id)
            .expect("headers built");
        assert_eq!(
            headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(
            headers
                .get("x-spellwake-protocol")
                .and_then(|v| v.to_str().ok()),
            Some("ai-worker-v2")
        );
        assert_eq!(
            headers
                .get("x-spellwake-game-seat")
                .and_then(|v| v.to_str().ok()),
            Some(format!("{game_id}:{seat_id}").as_str())
        );
        assert_eq!(
            headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()),
            Some("Bearer super-secret-worker-token")
        );
    }

    #[test]
    fn rejects_unsafe_endpoint_urls_and_zero_timeout() {
        for bad_url in [
            "",
            "ftp://example.com",
            "https://user:pass@example.com",
            "https://example.com?token=abc",
            "https://example.com#frag",
        ] {
            let res = WorkerDecisionProvider::new(WorkerProviderConfig {
                endpoint_url: bad_url.into(),
                bearer_token: None,
                timeout: Duration::from_secs(5),
            });
            assert!(matches!(res, Err(AiProviderError::Configuration(_))));
        }

        let zero_timeout = WorkerDecisionProvider::new(WorkerProviderConfig {
            endpoint_url: "https://example.com".into(),
            bearer_token: None,
            timeout: Duration::ZERO,
        });
        assert!(matches!(
            zero_timeout,
            Err(AiProviderError::Configuration(_))
        ));
    }

    type CapturedHttpRequest = (String, Vec<(String, String)>, String);

    fn spawn_single_response_server(
        status_line: &'static str,
        body: String,
        delay: Duration,
    ) -> (String, thread::JoinHandle<CapturedHttpRequest>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
            let mut request_line = String::new();
            reader.read_line(&mut request_line).expect("request line");
            let mut headers = Vec::new();
            let mut content_length: usize = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("header line");
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim().to_owned();
                    if key == "content-length" {
                        content_length = val.parse().unwrap_or(0);
                    }
                    headers.push((key, val));
                }
            }
            let mut body_buf = vec![0_u8; content_length];
            if content_length > 0 {
                reader.read_exact(&mut body_buf).expect("read body");
            }
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            let reply = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(reply.as_bytes());
            let _ = stream.flush();
            (
                request_line.trim().to_owned(),
                headers,
                String::from_utf8_lossy(&body_buf).into_owned(),
            )
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn http_roundtrip_and_error_mapping() {
        let game_id = sample_uuid(0x1111_1111_1111_4111_8111_1111_1111_1111);
        let seat_id = sample_uuid(0x4444_4444_4444_4444_8444_4444_4444_4444);

        // 1. Happy path
        let response_body = json!({
            "protocolVersion": "ai-worker-v2",
            "plan": { "kind": "pass" },
            "scheduling": { "delegatePass": true, "wake": ["own_main"], "maxSkips": 6 },
            "telemetry": {
                "model": "gpt-6.3-astra",
                "effort": "xhigh",
                "latencyMs": 210,
                "inputTokens": 1200,
                "outputTokens": 25,
                "cachedInputTokens": 900,
                "workerIsolateId": "iso-1"
            }
        })
        .to_string();
        let (base_url, server) =
            spawn_single_response_server("200 OK", response_body, Duration::ZERO);
        let provider = WorkerDecisionProvider::new(WorkerProviderConfig {
            endpoint_url: base_url,
            bearer_token: Some("tok-123".into()),
            timeout: Duration::from_secs(5),
        })
        .expect("provider");

        let req = AiModelRequest {
            tier: AiTier::Advanced,
            game_id,
            seat_id,
            basis: None,
            prompt: "Guide text\n\nSTATE:\n{\"boundary\":\"required_decision\",\"own_recent\":[\"pass\"]}".into(),
            schema: json!({ "type": "object" }),
            cache_key: format!("spellwake:advanced:{game_id}:{seat_id}"),
            effort_override: None,
            model_override: None,
        };
        let resp = provider.decide(&req).expect("decide ok");
        assert_eq!(resp.model, "gpt-6.3-astra");
        assert_eq!(resp.effort, ReasoningEffort::XHigh);
        assert_eq!(resp.latency_ms, 210);
        assert_eq!(resp.usage.cached_input_tokens, 900);

        let (req_line, headers, req_body) = server.join().expect("server thread");
        assert_eq!(req_line, "POST /v1/ai/decide HTTP/1.1");
        assert!(
            headers
                .iter()
                .any(|(k, v)| k == "x-spellwake-protocol" && v == "ai-worker-v2")
        );
        assert!(
            headers
                .iter()
                .any(|(k, v)| k == "x-spellwake-game-seat" && v == &format!("{game_id}:{seat_id}"))
        );
        assert!(
            headers
                .iter()
                .any(|(k, v)| k == "authorization" && v == "Bearer tok-123")
        );
        let sent: AiWorkerDecisionRequest =
            serde_json::from_str(&req_body).expect("valid sent worker request");
        assert_eq!(sent.boundary, AiWorkerBoundary::RequiredDecision);
        assert_eq!(sent.context.own_recent, vec!["pass".to_owned()]);

        // 2. Retryable 429
        let (url_429, srv_429) =
            spawn_single_response_server("429 Too Many Requests", "{}".into(), Duration::ZERO);
        let p_429 = WorkerDecisionProvider::new(WorkerProviderConfig {
            endpoint_url: url_429,
            bearer_token: None,
            timeout: Duration::from_secs(5),
        })
        .unwrap();
        let err_429 = p_429.decide(&req).expect_err("expected 429");
        assert!(matches!(err_429, AiProviderError::RetryableHttp(429)));
        assert!(err_429.is_retryable());
        let _ = srv_429.join();

        // 3. Non-retryable 401
        let (url_401, srv_401) =
            spawn_single_response_server("401 Unauthorized", "{}".into(), Duration::ZERO);
        let p_401 = WorkerDecisionProvider::new(WorkerProviderConfig {
            endpoint_url: url_401,
            bearer_token: None,
            timeout: Duration::from_secs(5),
        })
        .unwrap();
        let err_401 = p_401.decide(&req).expect_err("expected 401");
        assert!(matches!(err_401, AiProviderError::HttpStatus(401)));
        assert!(!err_401.is_retryable());
        let _ = srv_401.join();

        // 4. Timeout
        let (url_to, srv_to) = spawn_single_response_server(
            "200 OK",
            json!({"protocolVersion":"ai-worker-v2","plan":{"kind":"pass"}}).to_string(),
            Duration::from_millis(300),
        );
        let p_to = WorkerDecisionProvider::new(WorkerProviderConfig {
            endpoint_url: url_to,
            bearer_token: None,
            timeout: Duration::from_millis(50),
        })
        .unwrap();
        let err_to = p_to.decide(&req).expect_err("expected timeout");
        assert!(matches!(err_to, AiProviderError::Timeout));
        assert!(err_to.is_retryable());
        let _ = srv_to.join();
    }
}
