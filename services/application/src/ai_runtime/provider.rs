//! Pluggable AI decision providers for production OpenAI Responses API, local
//! Codex CLI dev verification, and deterministic tests.
use super::quota::AiTier;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    error::Error,
    fmt, fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Reasoning effort forwarded to the LLM provider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    Low,
    #[default]
    Medium,
    High,
    XHigh,
    Max,
    Ultra,
}

impl ReasoningEffort {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" | "extra_high" | "extra-high" => Some(Self::XHigh),
            "max" => Some(Self::Max),
            "ultra" => Some(Self::Ultra),
            _ => None,
        }
    }
}

/// Model and effort selection for one AI tier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiTierModelConfig {
    pub model: String,
    pub effort: ReasoningEffort,
    pub timeout: Duration,
}

pub(super) const AGY_DEFAULT_MODEL: &str = "gemini-helium";

/// Paired model configuration for Normal AI and Advanced AI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiTierCatalog {
    pub normal: AiTierModelConfig,
    pub advanced: AiTierModelConfig,
}

impl Default for AiTierCatalog {
    fn default() -> Self {
        Self {
            normal: AiTierModelConfig {
                model: "gpt-6-luna".to_owned(),
                effort: ReasoningEffort::Low,
                timeout: Duration::from_secs(45),
            },
            advanced: AiTierModelConfig {
                model: AGY_DEFAULT_MODEL.to_owned(),
                effort: ReasoningEffort::Medium,
                timeout: Duration::from_secs(105),
            },
        }
    }
}

impl AiTierCatalog {
    /// Verified default model/effort pairing for a specific provider kind.
    #[must_use]
    pub fn for_provider(kind: AiProviderKind) -> Self {
        match kind {
            AiProviderKind::Hybrid => Self::default(),
            AiProviderKind::Gemini | AiProviderKind::Antigravity => Self {
                normal: AiTierModelConfig {
                    model: AGY_DEFAULT_MODEL.to_owned(),
                    effort: ReasoningEffort::Low,
                    timeout: Duration::from_secs(45),
                },
                advanced: AiTierModelConfig {
                    model: AGY_DEFAULT_MODEL.to_owned(),
                    effort: ReasoningEffort::Medium,
                    timeout: Duration::from_secs(105),
                },
            },
            AiProviderKind::ChatGpt | AiProviderKind::OpenAi | AiProviderKind::Codex => Self {
                normal: AiTierModelConfig {
                    model: "gpt-6-luna".to_owned(),
                    effort: ReasoningEffort::Low,
                    timeout: Duration::from_secs(45),
                },
                advanced: AiTierModelConfig {
                    model: "gpt-6.3-astra".to_owned(),
                    effort: ReasoningEffort::High,
                    timeout: Duration::from_secs(105),
                },
            },
        }
    }

    /// Verified default model/effort pairing for a hybrid `(normal, advanced)` provider pair.
    #[must_use]
    pub fn for_hybrid_providers(
        normal_kind: AiProviderKind,
        advanced_kind: AiProviderKind,
    ) -> Self {
        let normal_defaults = Self::for_provider(normal_kind);
        let advanced_defaults = Self::for_provider(advanced_kind);
        Self {
            normal: normal_defaults.normal,
            advanced: advanced_defaults.advanced,
        }
    }

    /// Load tier model/effort overrides from environment variables, starting from the
    /// active provider's verified defaults (hybrid `gpt-6-luna` low / `gemini-helium` medium
    /// by default) so `driver.rs` and `provider_from_env()` always stay in lockstep.
    pub fn from_env() -> Self {
        let normal_override = std::env::var("SPELLWAKE_AI_NORMAL_PROVIDER")
            .ok()
            .and_then(|v| AiProviderKind::parse(&v));
        let advanced_override = std::env::var("SPELLWAKE_AI_ADVANCED_PROVIDER")
            .ok()
            .and_then(|v| AiProviderKind::parse(&v));
        let explicit_kind = std::env::var("SPELLWAKE_AI_PROVIDER")
            .ok()
            .and_then(|v| AiProviderKind::parse(&v));

        let mut catalog = if normal_override.is_some()
            || advanced_override.is_some()
            || explicit_kind == Some(AiProviderKind::Hybrid)
        {
            let normal_kind = normal_override.unwrap_or_else(resolve_hybrid_normal_provider_kind);
            let advanced_kind = advanced_override.unwrap_or(AiProviderKind::Antigravity);
            Self::for_hybrid_providers(normal_kind, advanced_kind)
        } else if let Some(kind) = explicit_kind {
            Self::for_provider(kind)
        } else {
            Self::for_provider(resolve_default_provider_kind())
        };

        if let Ok(model) = std::env::var("SPELLWAKE_AI_NORMAL_MODEL")
            && !model.trim().is_empty()
        {
            catalog.normal.model = model.trim().to_owned();
        }
        if let Ok(effort) = std::env::var("SPELLWAKE_AI_NORMAL_EFFORT")
            && let Some(parsed) = ReasoningEffort::parse(&effort)
        {
            catalog.normal.effort = parsed;
        }
        if let Ok(model) = std::env::var("SPELLWAKE_AI_ADVANCED_MODEL")
            && !model.trim().is_empty()
        {
            catalog.advanced.model = model.trim().to_owned();
        }
        if let Ok(effort) = std::env::var("SPELLWAKE_AI_ADVANCED_EFFORT")
            && let Some(parsed) = ReasoningEffort::parse(&effort)
        {
            catalog.advanced.effort = parsed;
        }
        catalog
    }

    /// Select the model configuration for a seat's AI tier.
    pub fn for_tier(&self, tier: AiTier) -> &AiTierModelConfig {
        match tier {
            AiTier::Normal => &self.normal,
            AiTier::Advanced => &self.advanced,
        }
    }
}

/// Token and cache telemetry reported by a single AI decision call.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AiUsage {
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
}

/// Player-perspective PNG image attachment passed alongside a compact AI prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiModelImage {
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub caption: String,
}

impl AiModelImage {
    /// Wrap a pure-Rust player-perspective [`super::screenshot::RenderedScreenshot`]
    /// as a multimodal attachment.
    #[must_use]
    pub fn from_screenshot(shot: super::screenshot::RenderedScreenshot) -> Self {
        Self {
            mime_type: "image/png".to_owned(),
            bytes: shot.png_bytes,
            caption: shot.caption,
        }
    }

    /// Encode raw image bytes into standard base64 for inline multimodal payloads.
    #[must_use]
    pub fn to_base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }
}

/// Policy controlling when pure-Rust player-perspective PNG screenshots are
/// rendered and attached to AI model requests (`SPELLWAKE_AI_SCREENSHOTS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiScreenshotMode {
    /// Never attach screenshots.
    Off,
    /// Attach screenshots only on Limited / Sideboard decisions (`draft`, `deckbuild`, `sideboard`).
    Limited,
    /// Default: attach on all Limited / Sideboard decisions, Standard & Critical
    /// gameplay boundaries (combat, stack, targeting, complex boards), and retries.
    #[default]
    Auto,
    /// Attach screenshots on every gameplay and Limited / Sideboard turn.
    Always,
}

impl AiScreenshotMode {
    /// Parse a `SPELLWAKE_AI_SCREENSHOTS` value.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "off" | "no" | "none" => Some(Self::Off),
            "limited" | "draft" => Some(Self::Limited),
            "auto" | "tactical" | "smart" => Some(Self::Auto),
            "1" | "true" | "on" | "yes" | "always" | "all" => Some(Self::Always),
            _ => None,
        }
    }

    /// Load screenshot attachment policy from `SPELLWAKE_AI_SCREENSHOTS` (defaults to `Auto`).
    #[must_use]
    pub fn from_env() -> Self {
        std::env::var("SPELLWAKE_AI_SCREENSHOTS")
            .ok()
            .and_then(|v| Self::parse(&v))
            .unwrap_or_default()
    }

    /// Whether a live gameplay boundary should include a player-perspective board PNG.
    #[must_use]
    pub const fn should_attach_gameplay(
        self,
        complexity: super::triage::DecisionComplexity,
        attempt: usize,
    ) -> bool {
        match self {
            Self::Off | Self::Limited => false,
            Self::Always => true,
            Self::Auto => {
                attempt > 0
                    || matches!(
                        complexity,
                        super::triage::DecisionComplexity::Standard
                            | super::triage::DecisionComplexity::Critical
                    )
            }
        }
    }

    /// Whether Limited/Draft/Sideboard requests should include a visual layout PNG.
    #[must_use]
    pub const fn should_attach_limited(self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// RAII temporary screenshot PNG file guard ensuring strict permissions and
/// unconditional cleanup when the provider turn finishes or errors.
pub(crate) struct TempScreenshotFile {
    path: PathBuf,
}

impl TempScreenshotFile {
    pub(crate) fn create(
        dir: &Path,
        prefix: &str,
        image: &AiModelImage,
    ) -> Result<Self, AiProviderError> {
        fs::create_dir_all(dir).map_err(|_| {
            AiProviderError::Transport("failed to create screenshot temp dir".into())
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        }
        let ext = match image.mime_type.as_str() {
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            _ => "png",
        };
        let filename = format!("{prefix}-{}.{ext}", Uuid::new_v4().simple());
        let path = dir.join(filename);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .map_err(|_| {
                    AiProviderError::Transport("failed to create temp screenshot file".into())
                })?;
            file.write_all(&image.bytes).map_err(|_| {
                AiProviderError::Transport("failed to write temp screenshot file".into())
            })?;
        }
        #[cfg(not(unix))]
        {
            fs::write(&path, &image.bytes).map_err(|_| {
                AiProviderError::Transport("failed to write temp screenshot file".into())
            })?;
        }
        Ok(Self { path })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn file_name(&self) -> Option<&str> {
        self.path.file_name().and_then(std::ffi::OsStr::to_str)
    }
}

impl Drop for TempScreenshotFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Input to one AI model decision call.
#[derive(Debug, Clone)]
pub struct AiModelRequest {
    pub tier: AiTier,
    pub game_id: Uuid,
    pub seat_id: Uuid,
    /// Authoritative game basis for in-game priority / required-decision boundaries.
    pub basis: Option<crate::player_wire::PlayerBasis>,
    pub prompt: String,
    pub schema: Value,
    pub cache_key: String,
    /// Optional per-request reasoning effort override (used by dynamic effort routing and benchmarks).
    pub effort_override: Option<ReasoningEffort>,
    /// Optional per-request model override (used by Jev triage gating and multi-model benchmarks).
    pub model_override: Option<String>,
    /// Optional player-perspective visual screenshot attachments (board, draft, deckbuild, sideboard).
    pub images: Vec<AiModelImage>,
}

/// Output from one AI model decision call.
#[derive(Debug, Clone)]
pub struct AiModelResponse {
    pub raw_json: String,
    pub model: String,
    pub effort: ReasoningEffort,
    pub usage: AiUsage,
    pub latency_ms: u64,
}

/// Safe provider error (never carries raw API keys or credentials).
#[derive(Debug)]
pub enum AiProviderError {
    Configuration(&'static str),
    QuotaCooldown,
    Timeout,
    RetryableHttp(u16),
    HttpStatus(u16),
    Transport(String),
    MalformedResponse(&'static str),
}

impl AiProviderError {
    pub const fn is_retryable(&self) -> bool {
        matches!(self, Self::Timeout | Self::RetryableHttp(_))
    }
}

impl fmt::Display for AiProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Configuration(msg) => write!(f, "AI provider configuration error: {msg}"),
            Self::QuotaCooldown => f.write_str("AI provider quota temporarily exhausted"),
            Self::Timeout => f.write_str("AI provider request timed out"),
            Self::RetryableHttp(code) => write!(f, "AI provider transient HTTP {code}"),
            Self::HttpStatus(code) => write!(f, "AI provider rejected HTTP {code}"),
            Self::Transport(msg) => write!(f, "AI provider transport failed: {msg}"),
            Self::MalformedResponse(msg) => write!(f, "AI provider malformed response: {msg}"),
        }
    }
}

impl Error for AiProviderError {}

/// Pluggable backend for invoking an LLM on a compact game prompt.
pub trait AiDecisionProvider: Send + Sync {
    /// Cheap, side-effect-free check before preparing a prompt or claiming a new seat.
    fn quota_exhausted(&self, _tier: AiTier, _model_override: Option<&str>) -> bool {
        false
    }

    /// Providers with session-based authentication must establish it before
    /// advertising new seats. This check never sends a gameplay request.
    fn ready_for_new_seats(&self) -> bool {
        true
    }

    /// A hybrid provider can still serve one tier while the other is cooling down.
    fn ready_for_tier(&self, tier: AiTier) -> bool {
        !self.quota_exhausted(tier, None) && self.ready_for_new_seats()
    }

    /// Request one structured JSON decision for a live AI boundary.
    /// # Errors
    /// Returns a safe `AiProviderError` if transport, auth, timeout, or parsing fails.
    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError>;
}

/// Production direct OpenAI Responses API provider (zero CLI overhead, native prompt caching).
pub struct OpenAiResponsesProvider {
    client: reqwest::blocking::Client,
    endpoint: String,
    api_key: String,
    catalog: AiTierCatalog,
}

impl OpenAiResponsesProvider {
    /// Construct a direct OpenAI Responses API provider.
    /// # Errors
    /// Rejects empty API keys, invalid URLs, or HTTP client setup errors.
    pub fn new(
        api_key: String,
        base_url: Option<String>,
        catalog: AiTierCatalog,
    ) -> Result<Self, AiProviderError> {
        let key = api_key.trim().to_owned();
        if key.is_empty() {
            return Err(AiProviderError::Configuration("missing OpenAI API key"));
        }
        let base = base_url
            .unwrap_or_else(|| "https://api.openai.com/v1".to_owned())
            .trim_end_matches('/')
            .to_owned();
        let endpoint = format!("{base}/responses");
        reqwest::Url::parse(&endpoint)
            .map_err(|_| AiProviderError::Configuration("invalid OpenAI base URL"))?;
        let client = reqwest::blocking::Client::builder()
            .user_agent("spellwake-ai-runtime/1")
            .build()
            .map_err(|_| AiProviderError::Configuration("HTTP client init failed"))?;
        Ok(Self {
            client,
            endpoint,
            api_key: key,
            catalog,
        })
    }
}

impl AiDecisionProvider for OpenAiResponsesProvider {
    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
        let tier_cfg = self.catalog.for_tier(request.tier);
        let model = request
            .model_override
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(&tier_cfg.model);
        let effort = request.effort_override.unwrap_or(tier_cfg.effort);
        let started = Instant::now();
        let content = build_openai_input_content(&request.prompt, &request.images);
        let body = json!({
            "model": model,
            "reasoning": { "effort": effort.as_str() },
            "prompt_cache_key": request.cache_key,
            "input": [
                {
                    "role": "user",
                    "content": content
                }
            ],
            "text": {
                "format": {
                    "type": "json_schema",
                    "name": "spellwake_compact_reply",
                    "strict": true,
                    "schema": request.schema
                }
            }
        });

        let response = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .timeout(tier_cfg.timeout)
            .json(&body)
            .send()
            .map_err(|err| {
                if err.is_timeout() {
                    AiProviderError::Timeout
                } else {
                    AiProviderError::Transport("request send failed".to_owned())
                }
            })?;

        let status = response.status().as_u16();
        if status == 408 || status == 429 || status >= 500 {
            return Err(AiProviderError::RetryableHttp(status));
        }
        if !(200..300).contains(&status) {
            return Err(AiProviderError::HttpStatus(status));
        }

        let payload: Value = response
            .json()
            .map_err(|_| AiProviderError::MalformedResponse("response body was not JSON"))?;
        let raw_json = extract_responses_output_text(&payload)
            .ok_or(AiProviderError::MalformedResponse("missing output text"))?;
        let usage = extract_responses_usage(&payload);
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        Ok(AiModelResponse {
            raw_json,
            model: model.to_owned(),
            effort,
            usage,
            latency_ms,
        })
    }
}

/// Direct Google Gemini API provider supporting Gemini models (`gemini-helium`, etc.)
/// with structured JSON output, multimodal image input, and configurable thinking level.
pub struct GeminiResponsesProvider {
    client: reqwest::blocking::Client,
    base_url: String,
    api_key: String,
    catalog: AiTierCatalog,
}

impl GeminiResponsesProvider {
    /// Construct a direct Gemini API provider.
    /// # Errors
    /// Rejects empty API keys, invalid base URLs, or HTTP client setup errors.
    pub fn new(
        api_key: String,
        base_url: Option<String>,
        catalog: AiTierCatalog,
    ) -> Result<Self, AiProviderError> {
        let key = api_key.trim().to_owned();
        if key.is_empty() {
            return Err(AiProviderError::Configuration("missing Gemini API key"));
        }
        let base = base_url
            .unwrap_or_else(|| "https://generativelanguage.googleapis.com/v1beta".to_owned())
            .trim_end_matches('/')
            .to_owned();
        reqwest::Url::parse(&base)
            .map_err(|_| AiProviderError::Configuration("invalid Gemini base URL"))?;
        let client = reqwest::blocking::Client::builder()
            .user_agent("spellwake-ai-runtime/1")
            .build()
            .map_err(|_| AiProviderError::Configuration("HTTP client init failed"))?;
        Ok(Self {
            client,
            base_url: base,
            api_key: key,
            catalog,
        })
    }
}

fn gemini_thinking_level(effort: ReasoningEffort) -> &'static str {
    match effort {
        ReasoningEffort::Low => "LOW",
        ReasoningEffort::Medium => "MEDIUM",
        ReasoningEffort::High
        | ReasoningEffort::XHigh
        | ReasoningEffort::Max
        | ReasoningEffort::Ultra => "HIGH",
    }
}

impl AiDecisionProvider for GeminiResponsesProvider {
    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
        let tier_cfg = self.catalog.for_tier(request.tier);
        let model = request
            .model_override
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(&tier_cfg.model);
        let effort = request.effort_override.unwrap_or(tier_cfg.effort);
        let started = Instant::now();
        let endpoint = format!("{}/models/{model}:generateContent", self.base_url);

        let (system_text, user_text) = match request.prompt.split_once("\n\nSTATE:\n") {
            Some((sys, state)) => (sys.trim(), format!("STATE:\n{state}")),
            None => ("", request.prompt.clone()),
        };

        let parts = build_gemini_user_parts(&user_text, &request.images);
        let mut body = json!({
            "contents": [
                {
                    "role": "user",
                    "parts": parts
                }
            ],
            "generationConfig": {
                "responseMimeType": "application/json",
                "thinkingConfig": {
                    "thinkingLevel": gemini_thinking_level(effort)
                }
            }
        });
        if !system_text.is_empty() {
            body["systemInstruction"] = json!({
                "parts": [{ "text": system_text }]
            });
        }

        let response = self
            .client
            .post(&endpoint)
            .header("x-goog-api-key", &self.api_key)
            .timeout(tier_cfg.timeout)
            .json(&body)
            .send()
            .map_err(|err| {
                if err.is_timeout() {
                    AiProviderError::Timeout
                } else {
                    AiProviderError::Transport("gemini request send failed".to_owned())
                }
            })?;

        let status = response.status().as_u16();
        if status == 408 || status == 429 || status >= 500 {
            return Err(AiProviderError::RetryableHttp(status));
        }
        if !(200..300).contains(&status) {
            return Err(AiProviderError::HttpStatus(status));
        }

        let payload: Value = response
            .json()
            .map_err(|_| AiProviderError::MalformedResponse("gemini response body was not JSON"))?;
        let raw_json = extract_gemini_output_text(&payload).ok_or(
            AiProviderError::MalformedResponse("missing gemini output text"),
        )?;
        let usage = extract_gemini_usage(&payload);
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        Ok(AiModelResponse {
            raw_json,
            model: model.to_owned(),
            effort,
            usage,
            latency_ms,
        })
    }
}

fn extract_gemini_output_text(payload: &Value) -> Option<String> {
    let candidates = payload.get("candidates")?.as_array()?;
    for cand in candidates {
        let Some(parts) = cand
            .get("content")
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for part in parts {
            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(text) = part.get("text").and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                return Some(text.trim().to_owned());
            }
        }
    }
    None
}

fn extract_gemini_usage(payload: &Value) -> AiUsage {
    let Some(u) = payload.get("usageMetadata").and_then(Value::as_object) else {
        return AiUsage::default();
    };
    AiUsage {
        input_tokens: u
            .get("promptTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cached_input_tokens: u
            .get("cachedContentTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output_tokens: u
            .get("candidatesTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        reasoning_tokens: u
            .get("thoughtsTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    }
}

fn extract_responses_output_text(payload: &Value) -> Option<String> {
    if let Some(text) = payload.get("output_text").and_then(Value::as_str)
        && !text.trim().is_empty()
    {
        return Some(text.to_owned());
    }
    let output = payload.get("output")?.as_array()?;
    for item in output {
        let Some(content) = item.get("content").and_then(Value::as_array) else {
            continue;
        };
        for part in content {
            if let Some(text) = part.get("text").and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                return Some(text.to_owned());
            }
        }
    }
    None
}

fn extract_responses_usage(payload: &Value) -> AiUsage {
    let Some(u) = payload.get("usage").and_then(Value::as_object) else {
        return AiUsage::default();
    };
    let input_tokens = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let cached_input_tokens = u
        .get("input_tokens_details")
        .and_then(|d| d.get("cached_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
    let reasoning_tokens = u
        .get("output_tokens_details")
        .and_then(|d| d.get("reasoning_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    AiUsage {
        input_tokens,
        cached_input_tokens,
        output_tokens,
        reasoning_tokens,
    }
}

/// Local development adapter invoking a pinned Codex CLI binary with a fixed
/// empty working directory so provider prompt caching hits reliably.
pub struct CodexCliProvider {
    cli_path: PathBuf,
    fixed_cwd: PathBuf,
    scratch_root: PathBuf,
    catalog: AiTierCatalog,
}

impl CodexCliProvider {
    /// Construct a local Codex CLI dev adapter.
    /// # Errors
    /// Fails if the CLI binary does not exist or the fixed empty cwd cannot be prepared.
    pub fn new(cli_path: PathBuf, catalog: AiTierCatalog) -> Result<Self, AiProviderError> {
        if !cli_path.is_file() {
            return Err(AiProviderError::Configuration("Codex CLI binary not found"));
        }
        let fixed_cwd = std::env::temp_dir().join("spellwake-codex-empty-cwd");
        fs::create_dir_all(&fixed_cwd)
            .map_err(|_| AiProviderError::Configuration("failed to create fixed Codex cwd"))?;
        let scratch_root = std::env::temp_dir().join("spellwake-ai-codex-calls");
        fs::create_dir_all(&scratch_root)
            .map_err(|_| AiProviderError::Configuration("failed to create Codex scratch dir"))?;
        Ok(Self {
            cli_path,
            fixed_cwd,
            scratch_root,
            catalog,
        })
    }
}

impl AiDecisionProvider for CodexCliProvider {
    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
        let tier_cfg = self.catalog.for_tier(request.tier);
        let model = request
            .model_override
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(&tier_cfg.model);
        let effort = request.effort_override.unwrap_or(tier_cfg.effort);
        let started = Instant::now();
        let call_dir = self.scratch_root.join(Uuid::new_v4().to_string());
        fs::create_dir_all(&call_dir)
            .map_err(|_| AiProviderError::Transport("failed to create call dir".to_owned()))?;
        let schema_path = call_dir.join("schema.json");
        let out_path = call_dir.join("reply.json");
        let cleanup = TempDirGuard(&call_dir);

        let schema_bytes = serde_json::to_vec(&request.schema)
            .map_err(|_| AiProviderError::MalformedResponse("failed to encode schema"))?;
        fs::write(&schema_path, schema_bytes)
            .map_err(|_| AiProviderError::Transport("failed to write schema".to_owned()))?;

        let mut temp_images = Vec::with_capacity(request.images.len());
        for image in &request.images {
            temp_images.push(TempScreenshotFile::create(&call_dir, "shot", image)?);
        }

        let mut cmd = Command::new(&self.cli_path);
        cmd.current_dir(&self.fixed_cwd)
            .env_remove("LD_PRELOAD")
            .env_remove("MALLOC_CONF")
            .arg("exec")
            .arg("--skip-git-repo-check")
            .arg("--json")
            .arg("--model")
            .arg(model)
            .arg("-c")
            .arg(format!("model_reasoning_effort=\"{}\"", effort.as_str()))
            .arg("--output-schema")
            .arg(&schema_path)
            .arg("-o")
            .arg(&out_path);
        for temp in &temp_images {
            cmd.arg("--image").arg(temp.path());
        }
        let mut child = cmd
            .arg("-")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| AiProviderError::Transport(format!("codex spawn failed: {e}")))?;

        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin
                .write_all(request.prompt.as_bytes())
                .map_err(|_| AiProviderError::Transport("codex stdin write failed".to_owned()))?;
        }

        let output = child
            .wait_with_output()
            .map_err(|_| AiProviderError::Transport("codex wait failed".to_owned()))?;

        if !output.status.success() {
            let stderr_tail = String::from_utf8_lossy(&output.stderr);
            let snippet: String = stderr_tail
                .chars()
                .rev()
                .take(300)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            return Err(AiProviderError::Transport(format!(
                "codex exited with status {:?}: {}",
                output.status.code(),
                snippet.trim()
            )));
        }

        let raw_json = fs::read_to_string(&out_path)
            .map_err(|_| AiProviderError::MalformedResponse("codex output file missing"))?;
        let usage = parse_codex_jsonl_usage(&output.stdout);
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        drop(cleanup);

        Ok(AiModelResponse {
            raw_json,
            model: model.to_owned(),
            effort,
            usage,
            latency_ms,
        })
    }
}

struct TempDirGuard<'a>(&'a Path);
impl Drop for TempDirGuard<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0);
    }
}

fn parse_codex_jsonl_usage(stdout: &[u8]) -> AiUsage {
    let text = String::from_utf8_lossy(stdout);
    let mut usage = AiUsage::default();
    for line in text.lines() {
        if !line.contains("turn.completed") {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(line)
            && val.get("type").and_then(Value::as_str) == Some("turn.completed")
            && let Some(u) = val.get("usage").and_then(Value::as_object)
        {
            usage.input_tokens = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
            usage.cached_input_tokens = u
                .get("cached_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            usage.output_tokens = u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
            usage.reasoning_tokens = u
                .get("reasoning_output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
        }
    }
    usage
}

/// Deterministic scripted provider for offline unit and integration tests.
pub struct StaticScriptedProvider {
    replies: Mutex<std::collections::VecDeque<String>>,
    fallback: String,
}

impl StaticScriptedProvider {
    /// Return each scripted JSON reply in order, falling back to `fallback` once drained.
    pub fn new(replies: Vec<String>, fallback: String) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            fallback,
        }
    }
}

impl AiDecisionProvider for StaticScriptedProvider {
    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
        let reply = self
            .replies
            .lock()
            .ok()
            .and_then(|mut q| q.pop_front())
            .unwrap_or_else(|| self.fallback.clone());
        Ok(AiModelResponse {
            raw_json: reply,
            model: format!("scripted-{}", request.tier.as_str()),
            effort: ReasoningEffort::Low,
            usage: AiUsage::default(),
            latency_ms: 1,
        })
    }
}

/// Default Antigravity CLI executable bundled inside the hosted application image.
pub const HOSTED_AGY_EXECUTABLE: &str = "/opt/spellwake-agy/agy";

/// Rotate an Antigravity CLI conversation after this many turns so context stays bounded
/// while preserving high prompt-cache locality across a match.
const MAX_AGY_TURNS_PER_CONVERSATION: u32 = 16;

// agy reports compact durations such as "Resets in 129h25m2s." Recheck even
// long-lived limits so a subscription change can recover without a restart.
fn agy_reset_seconds(message: &str) -> Option<u64> {
    let (_, mut rest) = message.split_once("resets in ")?;
    let mut seconds = 0u64;
    let mut found = false;
    for (unit, scale) in [('h', 3600), ('m', 60), ('s', 1)] {
        rest = rest.trim_start();
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0
            && let Some(tail) = rest[digits..].strip_prefix(unit)
        {
            let value = rest[..digits].parse::<u64>().ok()?;
            seconds = seconds.saturating_add(value.saturating_mul(scale));
            rest = tail;
            found = true;
        }
    }
    found.then_some(seconds)
}

fn agy_quota_cooldown(message: &str) -> Option<Duration> {
    let lower = message.to_ascii_lowercase();
    let exhausted = lower.contains("resource_exhausted")
        || lower.contains("individual quota reached")
        || lower.contains("http 429")
        || lower.contains("code 429")
        || message.lines().any(|line| {
            let payload = line.split_once("AGY_ERROR:").map_or(line, |(_, body)| body);
            serde_json::from_str::<Value>(payload)
                .is_ok_and(|error| error["error_code"] == 429 || error["error_code"] == "429")
        });
    exhausted
        .then(|| Duration::from_secs(agy_reset_seconds(&lower).unwrap_or(600).clamp(300, 1800)))
}

#[derive(Debug, Clone)]
struct AgyConversationState {
    id: String,
    turns: u32,
    cumulative_usage: AiUsage,
}

/// Antigravity CLI (`agy`) session provider for Google AI Ultra OAuth models
/// (default `gemini-helium:medium`) with stdin prompt delivery, optional workspace
/// screenshot inspection, and per-cache-key conversation reuse.
pub struct AntigravityCliProvider {
    cli_path: PathBuf,
    fixed_cwd: PathBuf,
    agy_home: Option<PathBuf>,
    catalog: AiTierCatalog,
    conversations: Mutex<HashMap<String, AgyConversationState>>,
    quota_retry_at: Mutex<Option<Instant>>,
}

impl AntigravityCliProvider {
    /// Construct an Antigravity CLI session provider using the local signed-in session.
    /// # Errors
    /// Fails if the working directory cannot be prepared.
    pub fn new(cli_path: PathBuf, catalog: AiTierCatalog) -> Result<Self, AiProviderError> {
        Self::with_auth(cli_path, None, None, catalog)
    }

    /// Construct an Antigravity CLI session provider with an optional private `HOME`
    /// directory and/or `SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON` OAuth seed (raw JSON or base64)
    /// for headless Linux/container deployments (`AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1`).
    /// # Errors
    /// Fails closed if the working directory cannot be prepared or the auth seed is invalid.
    pub fn with_auth(
        cli_path: PathBuf,
        configured_home: Option<PathBuf>,
        seed_auth_json: Option<&str>,
        catalog: AiTierCatalog,
    ) -> Result<Self, AiProviderError> {
        let fixed_cwd = std::env::temp_dir().join("spellwake-agy-empty-cwd");
        fs::create_dir_all(&fixed_cwd)
            .map_err(|_| AiProviderError::Configuration("failed to create fixed agy cwd"))?;
        let agy_home = prepare_agy_home(configured_home, seed_auth_json)?;
        Ok(Self {
            cli_path,
            fixed_cwd,
            agy_home,
            catalog,
            conversations: Mutex::new(HashMap::new()),
            quota_retry_at: Mutex::new(None),
        })
    }

    fn record_quota_failure(&self, cooldown: Duration) {
        let mut retry_at = self
            .quota_retry_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        // Concurrent calls already in flight must not extend or re-log the same outage.
        if retry_at.is_none_or(|until| until <= now) {
            *retry_at = Some(now + cooldown);
            tracing::warn!(
                retry_seconds = cooldown.as_secs(),
                "Antigravity quota exhausted, pausing requests"
            );
        }
    }
}

/// Prepare a private `0700` `HOME` directory and seed `0600`
/// `.gemini/antigravity-cli/antigravity-oauth-token` when
/// `SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON` is supplied (raw JSON or base64).
pub(crate) fn prepare_agy_home(
    configured_home: Option<PathBuf>,
    seed_auth_json: Option<&str>,
) -> Result<Option<PathBuf>, AiProviderError> {
    let Some(raw_seed) = seed_auth_json else {
        return Ok(configured_home);
    };
    let decoded_bytes = decode_and_validate_agy_auth_json(raw_seed)?;
    let home =
        configured_home.unwrap_or_else(|| std::env::temp_dir().join("spellwake-antigravity-home"));
    let cli_dir = home.join(".gemini").join("antigravity-cli");
    fs::create_dir_all(&cli_dir)
        .map_err(|_| AiProviderError::Configuration("failed to create private agy home dir"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&home, fs::Permissions::from_mode(0o700));
        let _ = fs::set_permissions(home.join(".gemini"), fs::Permissions::from_mode(0o700));
        let _ = fs::set_permissions(&cli_dir, fs::Permissions::from_mode(0o700));
    }
    let token_path = cli_dir.join("antigravity-oauth-token");
    // Preserve an already-refreshed OAuth token on a persistent volume if present.
    if !token_path.exists() {
        write_private_agy_file(&token_path, &decoded_bytes)?;
    }
    Ok(Some(home))
}

fn decode_and_validate_agy_auth_json(raw: &str) -> Result<Vec<u8>, AiProviderError> {
    let trimmed = raw.trim();
    let bytes = if trimmed.starts_with('{') {
        trimmed.as_bytes().to_vec()
    } else {
        base64::engine::general_purpose::STANDARD
            .decode(trimmed)
            .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(trimmed))
            .map_err(|_| {
                AiProviderError::Configuration(
                    "SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON must be valid JSON or base64",
                )
            })?
    };
    if bytes.len() > 65_536 {
        return Err(AiProviderError::Configuration(
            "SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON exceeds 64 KiB limit",
        ));
    }
    let parsed: Value = serde_json::from_slice(&bytes).map_err(|_| {
        AiProviderError::Configuration("SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON is not valid JSON")
    })?;
    let token =
        parsed
            .get("token")
            .and_then(Value::as_object)
            .ok_or(AiProviderError::Configuration(
                "SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON missing token object",
            ))?;
    let has_required = ["access_token", "refresh_token"].iter().all(|k| {
        token
            .get(*k)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    });
    if !has_required {
        return Err(AiProviderError::Configuration(
            "SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON missing OAuth token fields",
        ));
    }
    Ok(bytes)
}

fn write_private_agy_file(path: &Path, bytes: &[u8]) -> Result<(), AiProviderError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|_| AiProviderError::Configuration("failed to create private agy token"))?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| AiProviderError::Configuration("failed to write private agy token"))
    }
    #[cfg(not(unix))]
    {
        fs::write(path, bytes)
            .map_err(|_| AiProviderError::Configuration("failed to write agy token"))
    }
}

fn agy_effort_str(effort: ReasoningEffort) -> &'static str {
    match effort {
        ReasoningEffort::Low => "low",
        ReasoningEffort::Medium => "medium",
        ReasoningEffort::High => "high",
        ReasoningEffort::XHigh => "xhigh",
        ReasoningEffort::Max | ReasoningEffort::Ultra => "max",
    }
}

fn strip_markdown_json_fence(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.split_once('\n').map_or(rest, |(_, body)| body);
        let body = after_lang
            .trim()
            .strip_suffix("```")
            .unwrap_or(after_lang)
            .trim();
        return body.to_owned();
    }
    trimmed.to_owned()
}

pub(crate) fn extract_agy_json_reply(stdout: &[u8]) -> Option<(String, AiUsage, Option<String>)> {
    let text = String::from_utf8_lossy(stdout).trim().to_owned();
    if text.is_empty() {
        return None;
    }
    let val: Value = serde_json::from_str(&text).ok()?;
    let conv_id = val
        .get("conversation_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToOwned::to_owned);
    let usage = val
        .get("usage")
        .and_then(Value::as_object)
        .map(|u| AiUsage {
            input_tokens: u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0),
            cached_input_tokens: u
                .get("cache_read_tokens")
                .or_else(|| u.get("cached_input_tokens"))
                .or_else(|| u.get("cache_read_input_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0),
            output_tokens: u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0),
            reasoning_tokens: u
                .get("thinking_tokens")
                .or_else(|| u.get("reasoning_tokens"))
                .or_else(|| u.get("thoughts_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0),
        })
        .unwrap_or_default();

    // Handle direct structured JSON or envelope `{ structured_output | response | result | text }`.
    if val.get("action").is_some() || val.get("wake").is_some() {
        return Some((text, usage, conv_id));
    }
    for key in [
        "structured_output",
        "response",
        "result",
        "text",
        "output_text",
    ] {
        if let Some(inner) = val.get(key) {
            if inner.is_object()
                && let Ok(serialized) = serde_json::to_string(inner)
            {
                return Some((serialized, usage, conv_id));
            }
            if let Some(s) = inner.as_str()
                && !s.trim().is_empty()
            {
                let cleaned = strip_markdown_json_fence(s);
                if serde_json::from_str::<Value>(&cleaned).is_ok() {
                    return Some((cleaned, usage, conv_id));
                }
                // Fallback: extract the final balanced JSON object if prose preceded it.
                if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}'))
                    && start < end
                {
                    let slice = &cleaned[start..=end];
                    if serde_json::from_str::<Value>(slice).is_ok() {
                        return Some((slice.to_owned(), usage, conv_id));
                    }
                }
                return Some((cleaned, usage, conv_id));
            }
        }
    }
    Some((text, usage, conv_id))
}

fn strip_agy_static_guide(prompt: &str) -> &str {
    prompt
        .strip_prefix(super::compact::COMPACT_ACTION_GUIDE)
        .map(str::trim_start)
        .filter(|s| !s.is_empty())
        .unwrap_or(prompt)
}

/// Convert `agy --output-format json` cumulative conversation usage into a per-turn
/// `AiUsage` delta where `input_tokens = uncached_delta + cached_delta`.
fn compute_agy_turn_usage_delta(cumulative: &AiUsage, prev: Option<&AiUsage>) -> AiUsage {
    let delta_uncached = prev.map_or(cumulative.input_tokens, |p| {
        cumulative.input_tokens.saturating_sub(p.input_tokens)
    });
    let delta_cached = prev.map_or(cumulative.cached_input_tokens, |p| {
        cumulative
            .cached_input_tokens
            .saturating_sub(p.cached_input_tokens)
    });
    let delta_output = prev.map_or(cumulative.output_tokens, |p| {
        cumulative.output_tokens.saturating_sub(p.output_tokens)
    });
    let delta_reasoning = prev.map_or(cumulative.reasoning_tokens, |p| {
        cumulative
            .reasoning_tokens
            .saturating_sub(p.reasoning_tokens)
    });
    AiUsage {
        input_tokens: delta_uncached.saturating_add(delta_cached),
        cached_input_tokens: delta_cached,
        output_tokens: delta_output,
        reasoning_tokens: delta_reasoning,
    }
}

impl AiDecisionProvider for AntigravityCliProvider {
    fn ready_for_new_seats(&self) -> bool {
        self.quota_retry_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none_or(|until| until <= Instant::now())
    }

    fn quota_exhausted(&self, _tier: AiTier, _model_override: Option<&str>) -> bool {
        !self.ready_for_new_seats()
    }

    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
        if !self.ready_for_new_seats() {
            return Err(AiProviderError::QuotaCooldown);
        }
        let tier_cfg = self.catalog.for_tier(request.tier);
        let model = request
            .model_override
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(&tier_cfg.model);
        let effort = request.effort_override.unwrap_or(tier_cfg.effort);
        let started = Instant::now();

        let conv_key = format!("{}:{}:{}", request.cache_key, model, effort.as_str());
        let existing_conv = self.conversations.lock().ok().and_then(|map| {
            map.get(&conv_key)
                .filter(|state| state.turns < MAX_AGY_TURNS_PER_CONVERSATION)
                .cloned()
        });

        let mut temp_images = Vec::with_capacity(request.images.len());
        let mut image_refs = Vec::with_capacity(request.images.len());
        for image in &request.images {
            let temp = TempScreenshotFile::create(&self.fixed_cwd, "spellwake-shot", image)?;
            if let Some(name) = temp.file_name() {
                image_refs.push((name.to_owned(), image.caption.clone()));
            }
            temp_images.push(temp);
        }

        let timeout_secs = tier_cfg.timeout.as_secs().clamp(15, 90);
        let mut cmd = Command::new(&self.cli_path);
        cmd.current_dir(&self.fixed_cwd)
            .arg("--disable-slash-commands")
            .arg("--model")
            .arg(model)
            .arg("--effort")
            .arg(agy_effort_str(effort))
            .arg("--print-timeout")
            .arg(format!("{timeout_secs}s"))
            .arg("--output-format")
            .arg("json");
        if !image_refs.is_empty() {
            cmd.arg("--mode").arg("auto");
        }
        if let Some(conv) = &existing_conv {
            cmd.arg("--conversation").arg(&conv.id);
        }

        // Scrub inherited IDE/agent-host, synthetic SSH, and API-key env vars so `agy`
        // strictly uses the signed-in Google AI Ultra OAuth session rather than API billing.
        cmd.env_remove("GEMINI_API_KEY")
            .env_remove("GOOGLE_API_KEY")
            .env_remove("GOOGLE_GENAI_USE_VERTEXAI")
            .env_remove("LD_PRELOAD")
            .env_remove("MALLOC_CONF");
        let preserve_env = matches!(
            std::env::var("SPELLWAKE_AI_AGY_PRESERVE_ENV")
                .ok()
                .map(|v| v.trim().to_ascii_lowercase())
                .as_deref(),
            Some("1" | "true" | "yes" | "on")
        );
        if !preserve_env {
            for (k, _) in std::env::vars() {
                if k.starts_with("ANTIGRAVITY_")
                    || k.starts_with("AGY_")
                    || k == "GEMINI_HOME"
                    || k.starts_with("SSH_")
                {
                    cmd.env_remove(&k);
                }
            }
        }
        cmd.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
        if let Some(home) = &self.agy_home {
            cmd.env("HOME", home)
                .env("USERPROFILE", home)
                .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1");
        }

        // Another turn may have exhausted quota while images were being written.
        // Serialize only the final check and spawn, never the model turn.
        let mut child = {
            let retry_at = self
                .quota_retry_at
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if retry_at.is_some_and(|until| until > Instant::now()) {
                return Err(AiProviderError::QuotaCooldown);
            }
            cmd.stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .map_err(|e| AiProviderError::Transport(format!("agy spawn failed: {e}")))?
        };

        // Turn 1 sends the full guide + state; subsequent turns on the same conversation
        // strip the static guide so context and latency stay tightly bounded.
        let prompt_body = if existing_conv.is_some() {
            strip_agy_static_guide(&request.prompt)
        } else {
            request.prompt.as_str()
        };
        let schema_hint = if !request
            .prompt
            .starts_with(super::compact::COMPACT_ACTION_GUIDE)
            && request
                .schema
                .as_object()
                .is_some_and(|obj| !obj.is_empty())
        {
            Some(&request.schema)
        } else {
            None
        };
        let prompt_payload = build_agy_prompt_payload(prompt_body, &image_refs, schema_hint);
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(prompt_payload.as_bytes());
        }

        let output = child
            .wait_with_output()
            .map_err(|e| AiProviderError::Transport(format!("agy wait failed: {e}")))?;
        drop(temp_images);

        if !output.status.success() {
            if let Ok(mut map) = self.conversations.lock() {
                map.remove(&conv_key);
            }
            let stderr_tail = String::from_utf8_lossy(&output.stderr);
            if let Some(cooldown) = agy_quota_cooldown(&stderr_tail)
                .or_else(|| agy_quota_cooldown(&String::from_utf8_lossy(&output.stdout)))
            {
                self.record_quota_failure(cooldown);
                return Err(AiProviderError::QuotaCooldown);
            }
            let snippet: String = stderr_tail
                .chars()
                .rev()
                .take(300)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let lower = snippet.to_ascii_lowercase();
            if lower.contains("timeout")
                || lower.contains("timed out")
                || lower.contains("deadline")
            {
                return Err(AiProviderError::Timeout);
            }
            return Err(AiProviderError::Transport(format!(
                "agy exited with status {:?}: {}",
                output.status.code(),
                snippet.trim()
            )));
        }

        let (raw_json, cumulative_usage, conv_id) = extract_agy_json_reply(&output.stdout).ok_or(
            AiProviderError::MalformedResponse("agy returned empty or non-JSON output"),
        )?;
        let same_conv = existing_conv
            .as_ref()
            .is_some_and(|prev| conv_id.as_deref() == Some(prev.id.as_str()));
        let usage = compute_agy_turn_usage_delta(
            &cumulative_usage,
            same_conv
                .then(|| existing_conv.as_ref().map(|p| &p.cumulative_usage))
                .flatten(),
        );
        if let Some(id) = conv_id
            && let Ok(mut map) = self.conversations.lock()
        {
            let turns = if same_conv {
                existing_conv.as_ref().map_or(1, |p| p.turns + 1)
            } else {
                1
            };
            if map.len() >= 128 && !map.contains_key(&conv_key) {
                map.clear();
            }
            map.insert(
                conv_key,
                AgyConversationState {
                    id,
                    turns,
                    cumulative_usage,
                },
            );
        }
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        Ok(AiModelResponse {
            raw_json,
            model: model.to_owned(),
            effort,
            usage,
            latency_ms,
        })
    }
}

/// Build OpenAI Responses API `input[0].content` blocks with optional inline PNG data URLs.
fn build_openai_input_content(prompt: &str, images: &[AiModelImage]) -> Vec<Value> {
    let mut blocks = vec![json!({ "type": "input_text", "text": prompt })];
    for image in images {
        if !image.caption.is_empty() {
            blocks.push(json!({
                "type": "input_text",
                "text": format!("Attached player-perspective screenshot: {}", image.caption),
            }));
        }
        blocks.push(json!({
            "type": "input_image",
            "image_url": format!("data:{};base64,{}", image.mime_type, image.to_base64()),
        }));
    }
    blocks
}

/// Build Gemini `generateContent` user `parts` with optional inline base64 PNG blocks.
fn build_gemini_user_parts(user_text: &str, images: &[AiModelImage]) -> Vec<Value> {
    let mut parts = vec![json!({ "text": user_text })];
    for image in images {
        if !image.caption.is_empty() {
            parts.push(json!({
                "text": format!("Attached player-perspective screenshot: {}", image.caption),
            }));
        }
        parts.push(json!({
            "inlineData": {
                "mimeType": image.mime_type,
                "data": image.to_base64(),
            }
        }));
    }
    parts
}

/// Format an `agy` stdin prompt with optional read-only workspace screenshot references
/// and optional JSON output schema guidance for non-gameplay tasks (draft, deckbuild, sideboard).
fn build_agy_prompt_payload(
    prompt_body: &str,
    image_refs: &[(String, String)],
    schema_hint: Option<&Value>,
) -> String {
    let schema_block = schema_hint
        .and_then(|schema| serde_json::to_string(schema).ok())
        .map(|s| format!("\n\nREQUIRED JSON OUTPUT SCHEMA:\n{s}"))
        .unwrap_or_default();
    if image_refs.is_empty() {
        return format!(
            "{prompt_body}{schema_block}\n\nIMPORTANT: Do NOT use any tools or read any files. Output ONLY a single valid minified JSON object matching the requested schema, with no markdown fences and no surrounding prose.\n"
        );
    }
    let mut lines = String::new();
    for (filename, caption) in image_refs {
        if caption.is_empty() {
            lines.push_str(&format!("- ./{filename}\n"));
        } else {
            lines.push_str(&format!("- ./{filename} ({caption})\n"));
        }
    }
    format!(
        "{prompt_body}{schema_block}\n\nVISUAL SCREENSHOT(S) AVAILABLE IN CURRENT DIRECTORY:\n{lines}You may inspect the screenshot file(s) above using read_file when visual board/curve inspection helps. Do NOT call any other tools or read any other files. Output ONLY a single valid minified JSON object matching the requested schema, with no markdown fences and no surrounding prose.\n"
    )
}

/// Supported runtime AI decision provider kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiProviderKind {
    Hybrid,
    ChatGpt,
    OpenAi,
    Gemini,
    Antigravity,
    Codex,
}

impl AiProviderKind {
    /// Canonical lowercase configuration label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hybrid => "hybrid",
            Self::ChatGpt => "chatgpt",
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
            Self::Antigravity => "antigravity",
            Self::Codex => "codex",
        }
    }

    /// Parse a `SPELLWAKE_AI_PROVIDER` value.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hybrid" | "auto" | "chatgpt+antigravity" => Some(Self::Hybrid),
            "chatgpt" | "codex-app-server" => Some(Self::ChatGpt),
            "openai" => Some(Self::OpenAi),
            "gemini" => Some(Self::Gemini),
            "antigravity" | "agy" => Some(Self::Antigravity),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }

    const fn is_gemini_family(self) -> bool {
        matches!(self, Self::Gemini | Self::Antigravity)
    }

    const fn is_openai_family(self) -> bool {
        matches!(self, Self::ChatGpt | Self::OpenAi | Self::Codex)
    }
}

fn is_gemini_or_claude_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    lower.starts_with("gemini-") || lower.starts_with("claude-")
}

fn is_openai_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    lower.starts_with("gpt-")
        || lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4")
        || lower.starts_with("codex")
}

/// Multi-provider tier router pairing separate Normal (e.g. ChatGPT Pro `gpt-6-luna:low`)
/// and Advanced (e.g. Antigravity Ultra `gemini-helium:medium`) backends while routing
/// model overrides (such as `ChatGuard`'s `gemini-helium` sanitizer) to the matching family.
pub struct HybridTierProvider {
    normal_kind: AiProviderKind,
    normal: std::sync::Arc<dyn AiDecisionProvider>,
    advanced_kind: AiProviderKind,
    advanced: std::sync::Arc<dyn AiDecisionProvider>,
    catalog: AiTierCatalog,
}

impl HybridTierProvider {
    /// Construct a hybrid tier router from explicit Normal and Advanced providers.
    pub fn new(
        normal_kind: AiProviderKind,
        normal: std::sync::Arc<dyn AiDecisionProvider>,
        advanced_kind: AiProviderKind,
        advanced: std::sync::Arc<dyn AiDecisionProvider>,
        catalog: AiTierCatalog,
    ) -> Self {
        Self {
            normal_kind,
            normal,
            advanced_kind,
            advanced,
            catalog,
        }
    }

    fn select_provider(
        &self,
        tier: AiTier,
        model_override: Option<&str>,
    ) -> &dyn AiDecisionProvider {
        let effective_model = model_override
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(&self.catalog.for_tier(tier).model);

        if is_gemini_or_claude_model(effective_model) {
            if self.advanced_kind.is_gemini_family() {
                return self.advanced.as_ref();
            }
            if self.normal_kind.is_gemini_family() {
                return self.normal.as_ref();
            }
        } else if is_openai_model(effective_model) {
            if self.normal_kind.is_openai_family() {
                return self.normal.as_ref();
            }
            if self.advanced_kind.is_openai_family() {
                return self.advanced.as_ref();
            }
        }

        match tier {
            AiTier::Normal => self.normal.as_ref(),
            AiTier::Advanced => self.advanced.as_ref(),
        }
    }
}

impl AiDecisionProvider for HybridTierProvider {
    fn quota_exhausted(&self, tier: AiTier, model_override: Option<&str>) -> bool {
        self.select_provider(tier, model_override)
            .quota_exhausted(tier, model_override)
    }

    fn ready_for_tier(&self, tier: AiTier) -> bool {
        self.select_provider(tier, None).ready_for_tier(tier)
    }

    fn ready_for_new_seats(&self) -> bool {
        // The event service exposes one availability flag across both tiers.
        self.normal.ready_for_new_seats() && self.advanced.ready_for_new_seats()
    }

    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
        self.select_provider(request.tier, request.model_override.as_deref())
            .decide(request)
    }
}

fn build_single_provider(
    kind: AiProviderKind,
    catalog: AiTierCatalog,
) -> Result<std::sync::Arc<dyn AiDecisionProvider>, AiProviderError> {
    match kind {
        AiProviderKind::Hybrid => Err(AiProviderError::Configuration(
            "SPELLWAKE_AI_NORMAL_PROVIDER and SPELLWAKE_AI_ADVANCED_PROVIDER cannot be 'hybrid'",
        )),
        AiProviderKind::ChatGpt => {
            let cfg = super::codex_app_server::CodexAppServerConfig::from_env(catalog)?;
            Ok(std::sync::Arc::new(
                super::codex_app_server::CodexAppServerProvider::new(cfg)?,
            ))
        }
        AiProviderKind::OpenAi => {
            let api_key = std::env::var("SPELLWAKE_AI_OPENAI_API_KEY")
                .or_else(|_| std::env::var("OPENAI_API_KEY"))
                .map_err(|_| {
                    AiProviderError::Configuration(
                        "SPELLWAKE_AI_OPENAI_API_KEY or OPENAI_API_KEY required for openai provider",
                    )
                })?;
            let base_url = std::env::var("SPELLWAKE_AI_OPENAI_BASE_URL").ok();
            Ok(std::sync::Arc::new(OpenAiResponsesProvider::new(
                api_key, base_url, catalog,
            )?))
        }
        AiProviderKind::Gemini => {
            let api_key = std::env::var("SPELLWAKE_AI_GEMINI_API_KEY")
                .or_else(|_| std::env::var("GEMINI_API_KEY"))
                .map_err(|_| {
                    AiProviderError::Configuration(
                        "SPELLWAKE_AI_GEMINI_API_KEY or GEMINI_API_KEY required for gemini provider",
                    )
                })?;
            let base_url = std::env::var("SPELLWAKE_AI_GEMINI_BASE_URL").ok();
            Ok(std::sync::Arc::new(GeminiResponsesProvider::new(
                api_key, base_url, catalog,
            )?))
        }
        AiProviderKind::Antigravity => {
            let cli_path = if let Ok(explicit) = std::env::var("SPELLWAKE_AI_AGY_CLI")
                && !explicit.trim().is_empty()
            {
                PathBuf::from(explicit.trim())
            } else if Path::new(HOSTED_AGY_EXECUTABLE).is_file() {
                PathBuf::from(HOSTED_AGY_EXECUTABLE)
            } else {
                PathBuf::from("agy")
            };
            let agy_home = std::env::var("SPELLWAKE_AI_AGY_HOME")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .map(PathBuf::from);
            let seed_auth_json = std::env::var("SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty());
            Ok(std::sync::Arc::new(AntigravityCliProvider::with_auth(
                cli_path,
                agy_home,
                seed_auth_json.as_deref(),
                catalog,
            )?))
        }
        AiProviderKind::Codex => {
            let cli_path = std::env::var("SPELLWAKE_AI_CODEX_CLI").map_err(|_| {
                AiProviderError::Configuration("SPELLWAKE_AI_CODEX_CLI required for codex provider")
            })?;
            Ok(std::sync::Arc::new(CodexCliProvider::new(
                PathBuf::from(cli_path),
                catalog,
            )?))
        }
    }
}

fn has_nonempty_env(name: &str) -> bool {
    std::env::var(name)
        .ok()
        .is_some_and(|v| !v.trim().is_empty())
}

fn resolve_default_provider_kind_from(
    has_agy_auth_or_cli: bool,
    has_gemini_key: bool,
    has_chatgpt_auth_or_cli: bool,
) -> AiProviderKind {
    if has_agy_auth_or_cli {
        AiProviderKind::Antigravity
    } else if has_gemini_key {
        AiProviderKind::Gemini
    } else if has_chatgpt_auth_or_cli {
        AiProviderKind::ChatGpt
    } else {
        AiProviderKind::Antigravity
    }
}

fn resolve_default_provider_kind() -> AiProviderKind {
    resolve_default_provider_kind_from(
        has_nonempty_env("SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON")
            || has_nonempty_env("SPELLWAKE_AI_AGY_CLI"),
        has_nonempty_env("SPELLWAKE_AI_GEMINI_API_KEY") || has_nonempty_env("GEMINI_API_KEY"),
        has_nonempty_env("SPELLWAKE_AI_CHATGPT_AUTH_JSON")
            || has_nonempty_env("SPELLWAKE_AI_CODEX_CLI"),
    )
}

fn resolve_hybrid_normal_provider_kind_from(
    has_chatgpt_auth_or_cli: bool,
    has_agy_auth_or_cli: bool,
    has_gemini_key: bool,
) -> AiProviderKind {
    if has_chatgpt_auth_or_cli {
        AiProviderKind::ChatGpt
    } else if has_agy_auth_or_cli {
        AiProviderKind::Antigravity
    } else if has_gemini_key {
        AiProviderKind::Gemini
    } else {
        AiProviderKind::Antigravity
    }
}

fn resolve_hybrid_normal_provider_kind() -> AiProviderKind {
    resolve_hybrid_normal_provider_kind_from(
        has_nonempty_env("SPELLWAKE_AI_CHATGPT_AUTH_JSON")
            || has_nonempty_env("SPELLWAKE_AI_CODEX_CLI"),
        has_nonempty_env("SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON")
            || has_nonempty_env("SPELLWAKE_AI_AGY_CLI")
            || Path::new(HOSTED_AGY_EXECUTABLE).is_file(),
        has_nonempty_env("SPELLWAKE_AI_GEMINI_API_KEY") || has_nonempty_env("GEMINI_API_KEY"),
    )
}

/// Construct the configured runtime provider from environment variables.
///
/// Supported `SPELLWAKE_AI_PROVIDER` values:
/// - `"antigravity"` / `"agy"` (unified default when `SPELLWAKE_AI_ENABLED=true` and
///   Antigravity auth is present or no explicit provider is configured): Antigravity CLI
///   session (`gemini-helium:low` Normal / `gemini-helium:medium` Advanced)
/// - `"gemini"`: direct Google Gemini API using `GEMINI_API_KEY`
/// - `"hybrid"` / `"auto"` / `"chatgpt+antigravity"` (also auto-selected when
///   `SPELLWAKE_AI_NORMAL_PROVIDER` or `SPELLWAKE_AI_ADVANCED_PROVIDER` is set):
///   routes Normal AI to `SPELLWAKE_AI_NORMAL_PROVIDER` (defaults to `chatgpt` only when
///   ChatGPT auth/CLI is configured, otherwise unifies onto `antigravity`) and Advanced AI
///   to `SPELLWAKE_AI_ADVANCED_PROVIDER` (default: `antigravity`)
/// - `"chatgpt"` / `"codex-app-server"`: persistent ChatGPT-login
///   `codex app-server --listen stdio://` with per-seat thread prompt caching
/// - `"codex"`: one-shot `codex exec` CLI adapter
/// - `"openai"`: direct OpenAI Responses API using `OPENAI_API_KEY`
///
/// Returns `Ok(None)` when `SPELLWAKE_AI_ENABLED` is explicitly false or when
/// neither `SPELLWAKE_AI_ENABLED`, `SPELLWAKE_AI_PROVIDER`,
/// `SPELLWAKE_AI_NORMAL_PROVIDER`, nor `SPELLWAKE_AI_ADVANCED_PROVIDER`
/// activates the runtime.
/// # Errors
/// Returns `AiProviderError::Configuration` when enabled with invalid settings.
pub fn provider_from_env() -> Result<Option<std::sync::Arc<dyn AiDecisionProvider>>, AiProviderError>
{
    let enabled_var = std::env::var("SPELLWAKE_AI_ENABLED")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase());
    if matches!(enabled_var.as_deref(), Some("0" | "false" | "no" | "off")) {
        return Ok(None);
    }
    let explicit = std::env::var("SPELLWAKE_AI_PROVIDER")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let normal_provider_raw = std::env::var("SPELLWAKE_AI_NORMAL_PROVIDER")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let advanced_provider_raw = std::env::var("SPELLWAKE_AI_ADVANCED_PROVIDER")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let has_tier_providers = normal_provider_raw.is_some() || advanced_provider_raw.is_some();
    let enabled = matches!(enabled_var.as_deref(), Some("1" | "true" | "yes" | "on"));
    if explicit.is_none() && !has_tier_providers && !enabled {
        return Ok(None);
    }
    let kind = match explicit {
        Some(raw) => AiProviderKind::parse(&raw).ok_or(AiProviderError::Configuration(
            "SPELLWAKE_AI_PROVIDER must be 'hybrid', 'chatgpt', 'codex', 'openai', 'gemini', or 'antigravity'",
        ))?,
        None if has_tier_providers => AiProviderKind::Hybrid,
        None => resolve_default_provider_kind(),
    };
    let catalog = AiTierCatalog::from_env();
    if kind == AiProviderKind::Hybrid || has_tier_providers {
        let normal_kind = match normal_provider_raw {
            Some(raw) => AiProviderKind::parse(&raw).ok_or(AiProviderError::Configuration(
                "invalid SPELLWAKE_AI_NORMAL_PROVIDER",
            ))?,
            None => resolve_hybrid_normal_provider_kind(),
        };
        let advanced_kind = match advanced_provider_raw {
            Some(raw) => AiProviderKind::parse(&raw).ok_or(AiProviderError::Configuration(
                "invalid SPELLWAKE_AI_ADVANCED_PROVIDER",
            ))?,
            None => AiProviderKind::Antigravity,
        };
        if normal_kind == advanced_kind {
            return build_single_provider(normal_kind, catalog).map(Some);
        }
        let normal = build_single_provider(normal_kind, catalog.clone())?;
        let advanced = build_single_provider(advanced_kind, catalog.clone())?;
        return Ok(Some(std::sync::Arc::new(HybridTierProvider::new(
            normal_kind,
            normal,
            advanced_kind,
            advanced,
            catalog,
        ))));
    }
    build_single_provider(kind, catalog).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agy_quota_detection_bounds_reset_hints_and_ignores_other_failures() {
        for (message, seconds) in [
            (
                r#"AGY_ERROR: {"status":"RESOURCE_EXHAUSTED","error_code":429,"short_error":"Individual quota reached. Resets in 129h25m2s."}"#,
                1800,
            ),
            (r#"AGY_ERROR: {"status":"RESOURCE_EXHAUSTED"}"#, 600),
            (r#"AGY_ERROR: {"error_code": 429}"#, 600),
            ("RESOURCE_EXHAUSTED: Resets in 4s.", 300),
            ("Individual quota reached. Resets in 12m34s.", 754),
            ("HTTP 429: Resets in unknown", 600),
        ] {
            assert_eq!(
                agy_quota_cooldown(message),
                Some(Duration::from_secs(seconds))
            );
        }
        assert_eq!(
            agy_quota_cooldown(r#"AGY_ERROR: {"error_code":503,"retryable":true}"#),
            None
        );
        assert_eq!(agy_quota_cooldown("timeout after 429 seconds"), None);
    }

    #[cfg(unix)]
    #[test]
    fn agy_quota_stops_spawns_until_expiry_and_keeps_hybrid_sibling_available() {
        use std::{os::unix::fs::PermissionsExt, sync::Arc};

        let dir = std::env::temp_dir().join(format!("agy-quota-test-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let cli = dir.join("agy");
        let calls = dir.join("agy.calls");
        fs::write(
            &cli,
            r#"#!/bin/sh
cat >/dev/null
if [ ! -f "$0.calls" ]; then
    echo first > "$0.calls"
    echo 'AGY_ERROR: {"error_code":429,"short_error":"Resets in 129h25m2s."}' >&2
    exit 3
fi
echo recovered >> "$0.calls"
echo '{"response":{"wake":true}}'
"#,
        )
        .unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        let agy = Arc::new(AntigravityCliProvider::new(cli, AiTierCatalog::default()).unwrap());
        let router = HybridTierProvider::new(
            AiProviderKind::ChatGpt,
            Arc::new(StaticScriptedProvider::new(vec![], "{}".to_owned())),
            AiProviderKind::Antigravity,
            agy.clone(),
            AiTierCatalog::default(),
        );
        let mut request = AiModelRequest {
            tier: AiTier::Advanced,
            game_id: Uuid::nil(),
            seat_id: Uuid::nil(),
            basis: None,
            prompt: String::new(),
            schema: json!({}),
            cache_key: "quota".to_owned(),
            effort_override: None,
            model_override: None,
            images: vec![],
        };
        assert!(router.ready_for_new_seats());
        let started = Instant::now();
        for _ in 0..3 {
            let error = router.decide(&request).unwrap_err();
            assert!(matches!(error, AiProviderError::QuotaCooldown));
            assert!(!error.is_retryable());
        }
        assert_eq!(fs::read_to_string(&calls).unwrap(), "first\n");
        let deadline = agy.quota_retry_at.lock().unwrap().unwrap();
        assert!(deadline >= started + Duration::from_secs(1800));
        assert!(deadline <= Instant::now() + Duration::from_secs(1800));
        assert!(!router.ready_for_new_seats());
        assert!(router.quota_exhausted(AiTier::Advanced, None));
        assert!(router.quota_exhausted(AiTier::Normal, Some("gemini-helium")));
        assert!(!router.quota_exhausted(AiTier::Normal, None));
        request.tier = AiTier::Normal;
        assert!(router.decide(&request).is_ok());

        *agy.quota_retry_at.lock().unwrap() = Some(Instant::now());
        assert!(router.ready_for_new_seats());
        request.tier = AiTier::Advanced;
        assert!(router.decide(&request).is_ok());
        assert_eq!(fs::read_to_string(calls).unwrap(), "first\nrecovered\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn extracts_responses_api_text_and_usage() {
        let payload = json!({
            "output": [{
                "type": "message",
                "content": [{
                    "type": "output_text",
                    "text": "{\"action\":{\"kind\":\"pass\"},\"delegate_pass\":true,\"wake\":[],\"max_skips\":4}"
                }]
            }],
            "usage": {
                "input_tokens": 3500,
                "input_tokens_details": { "cached_tokens": 2800 },
                "output_tokens": 42,
                "output_tokens_details": { "reasoning_tokens": 12 }
            }
        });
        assert!(extract_responses_output_text(&payload).is_some());
        let usage = extract_responses_usage(&payload);
        assert_eq!(usage.input_tokens, 3500);
        assert_eq!(usage.cached_input_tokens, 2800);
        assert_eq!(usage.output_tokens, 42);
        assert_eq!(usage.reasoning_tokens, 12);
    }

    #[test]
    fn parses_all_reasoning_efforts_and_verified_tier_defaults() {
        for (raw, expected, canonical) in [
            ("low", ReasoningEffort::Low, "low"),
            ("medium", ReasoningEffort::Medium, "medium"),
            ("high", ReasoningEffort::High, "high"),
            ("xhigh", ReasoningEffort::XHigh, "xhigh"),
            ("extra-high", ReasoningEffort::XHigh, "xhigh"),
            ("extra_high", ReasoningEffort::XHigh, "xhigh"),
            ("max", ReasoningEffort::Max, "max"),
            ("ultra", ReasoningEffort::Ultra, "ultra"),
        ] {
            let parsed = ReasoningEffort::parse(raw).expect("valid effort");
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
        }
        assert!(ReasoningEffort::parse("unknown").is_none());

        let defaults = AiTierCatalog::default();
        assert_eq!(defaults.normal.model, "gpt-6-luna");
        assert_eq!(defaults.normal.effort, ReasoningEffort::Low);
        assert_eq!(defaults.advanced.model, "gemini-helium");
        assert_eq!(defaults.advanced.effort, ReasoningEffort::Medium);

        let agy_defaults = AiTierCatalog::for_provider(AiProviderKind::Antigravity);
        assert_eq!(agy_defaults.normal.model, "gemini-helium");
        assert_eq!(agy_defaults.normal.effort, ReasoningEffort::Low);
        assert_eq!(agy_defaults.advanced.model, "gemini-helium");
        assert_eq!(agy_defaults.advanced.effort, ReasoningEffort::Medium);

        let chatgpt_defaults = AiTierCatalog::for_provider(AiProviderKind::ChatGpt);
        assert_eq!(chatgpt_defaults.normal.model, "gpt-6-luna");
        assert_eq!(chatgpt_defaults.normal.effort, ReasoningEffort::Low);
        assert_eq!(chatgpt_defaults.advanced.model, "gpt-6.3-astra");
        assert_eq!(chatgpt_defaults.advanced.effort, ReasoningEffort::High);
    }

    #[test]
    fn parses_all_active_provider_kinds_and_rejects_removed_worker_provider() {
        assert_eq!(
            AiProviderKind::parse("hybrid"),
            Some(AiProviderKind::Hybrid)
        );
        assert_eq!(AiProviderKind::parse("auto"), Some(AiProviderKind::Hybrid));
        assert_eq!(
            AiProviderKind::parse("chatgpt+antigravity"),
            Some(AiProviderKind::Hybrid)
        );
        assert_eq!(AiProviderKind::Hybrid.as_str(), "hybrid");
        assert_eq!(
            AiProviderKind::parse("chatgpt"),
            Some(AiProviderKind::ChatGpt)
        );
        assert_eq!(
            AiProviderKind::parse("codex-app-server"),
            Some(AiProviderKind::ChatGpt)
        );
        assert_eq!(
            AiProviderKind::parse("openai"),
            Some(AiProviderKind::OpenAi)
        );
        assert_eq!(
            AiProviderKind::parse("gemini"),
            Some(AiProviderKind::Gemini)
        );
        assert_eq!(
            AiProviderKind::parse("antigravity"),
            Some(AiProviderKind::Antigravity)
        );
        assert_eq!(
            AiProviderKind::parse("agy"),
            Some(AiProviderKind::Antigravity)
        );
        assert_eq!(AiProviderKind::parse("codex"), Some(AiProviderKind::Codex));
        assert!(AiProviderKind::parse("cloudflare-worker").is_none());
        assert!(AiProviderKind::parse("worker").is_none());
        assert!(AiProviderKind::parse("unknown").is_none());
    }

    #[test]
    fn hybrid_provider_routes_by_tier_and_model_override_family() {
        struct TagProvider(&'static str);
        impl AiDecisionProvider for TagProvider {
            fn decide(&self, _req: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
                Ok(AiModelResponse {
                    raw_json: format!("{{\"backend\":\"{}\"}}", self.0),
                    model: self.0.to_owned(),
                    effort: ReasoningEffort::Low,
                    usage: AiUsage::default(),
                    latency_ms: 1,
                })
            }
        }

        let router = HybridTierProvider::new(
            AiProviderKind::ChatGpt,
            std::sync::Arc::new(TagProvider("chatgpt")),
            AiProviderKind::Antigravity,
            std::sync::Arc::new(TagProvider("antigravity")),
            AiTierCatalog::default(),
        );

        let make_req = |tier: AiTier, model_override: Option<&str>| AiModelRequest {
            tier,
            game_id: Uuid::nil(),
            seat_id: Uuid::nil(),
            basis: None,
            prompt: String::new(),
            schema: json!({}),
            cache_key: "k".to_owned(),
            effort_override: None,
            model_override: model_override.map(ToOwned::to_owned),
            images: Vec::new(),
        };

        // Normal tier (gpt-6-luna) -> ChatGPT Pro backend
        assert_eq!(
            router
                .decide(&make_req(AiTier::Normal, None))
                .expect("normal")
                .model,
            "chatgpt"
        );
        // Advanced tier (gemini-helium) -> Antigravity Ultra backend
        assert_eq!(
            router
                .decide(&make_req(AiTier::Advanced, None))
                .expect("advanced")
                .model,
            "antigravity"
        );
        // ChatGuard sanitizer uses Normal tier + gemini-helium override -> Antigravity backend
        assert_eq!(
            router
                .decide(&make_req(AiTier::Normal, Some("gemini-helium")))
                .expect("chat_guard")
                .model,
            "antigravity"
        );
        // Jev configured-model triage uses Normal tier + gpt-6-luna override -> ChatGPT backend
        assert_eq!(
            router
                .decide(&make_req(AiTier::Normal, Some("gpt-6-luna")))
                .expect("jev")
                .model,
            "chatgpt"
        );
    }

    #[test]
    fn strips_static_guide_and_computes_agy_turn_usage_deltas() {
        let full = format!(
            "{}\n\nSTATE:\n{{\"boundary\":\"priority\"}}",
            super::super::compact::COMPACT_ACTION_GUIDE
        );
        assert_eq!(
            strip_agy_static_guide(&full),
            "STATE:\n{\"boundary\":\"priority\"}"
        );

        let turn1_raw = AiUsage {
            input_tokens: 15_000,
            cached_input_tokens: 0,
            output_tokens: 120,
            reasoning_tokens: 80,
        };
        let turn1 = compute_agy_turn_usage_delta(&turn1_raw, None);
        assert_eq!(turn1.input_tokens, 15_000);
        assert_eq!(turn1.cached_input_tokens, 0);

        let turn2_raw = AiUsage {
            input_tokens: 18_500,
            cached_input_tokens: 15_000,
            output_tokens: 210,
            reasoning_tokens: 140,
        };
        let turn2 = compute_agy_turn_usage_delta(&turn2_raw, Some(&turn1_raw));
        assert_eq!(turn2.input_tokens, 18_500);
        assert_eq!(turn2.cached_input_tokens, 15_000);
        assert_eq!(turn2.output_tokens, 90);
        assert_eq!(turn2.reasoning_tokens, 60);
    }

    #[test]
    fn validates_and_seeds_raw_and_base64_antigravity_auth_json() {
        let valid_json = r#"{"auth_method":"consumer","id_token_email":"u@example.com","token":{"access_token":"at","refresh_token":"rt","token_type":"Bearer"}}"#;
        let decoded_raw = decode_and_validate_agy_auth_json(valid_json).expect("raw json");
        assert_eq!(decoded_raw, valid_json.as_bytes());

        let encoded = base64::engine::general_purpose::STANDARD.encode(valid_json);
        let decoded_b64 = decode_and_validate_agy_auth_json(&encoded).expect("b64 json");
        assert_eq!(decoded_b64, valid_json.as_bytes());

        assert!(decode_and_validate_agy_auth_json("not-valid-base64!!!").is_err());
        assert!(decode_and_validate_agy_auth_json(r#"{"auth_method":"consumer"}"#).is_err());
        assert!(
            decode_and_validate_agy_auth_json(r#"{"token":{"access_token":"only-at"}}"#).is_err()
        );

        let home = std::env::temp_dir().join(format!("spellwake-agy-seed-test-{}", Uuid::new_v4()));
        let _cleanup = TempDirGuard(&home);
        let seeded = prepare_agy_home(Some(home.clone()), Some(&encoded))
            .expect("seed home")
            .expect("home path");
        assert_eq!(seeded, home);
        let token_path = home
            .join(".gemini")
            .join("antigravity-cli")
            .join("antigravity-oauth-token");
        let on_disk = fs::read_to_string(&token_path).expect("seeded token file");
        assert_eq!(on_disk, valid_json);
    }

    #[test]
    fn screenshot_mode_and_multimodal_payload_builders_work_cleanly() {
        use super::super::triage::DecisionComplexity;

        assert_eq!(AiScreenshotMode::parse("off"), Some(AiScreenshotMode::Off));
        assert_eq!(
            AiScreenshotMode::parse("limited"),
            Some(AiScreenshotMode::Limited)
        );
        assert_eq!(
            AiScreenshotMode::parse("auto"),
            Some(AiScreenshotMode::Auto)
        );
        assert_eq!(
            AiScreenshotMode::parse("always"),
            Some(AiScreenshotMode::Always)
        );
        assert!(!AiScreenshotMode::Auto.should_attach_gameplay(DecisionComplexity::Routine, 0));
        assert!(AiScreenshotMode::Auto.should_attach_gameplay(DecisionComplexity::Routine, 1));
        assert!(AiScreenshotMode::Auto.should_attach_gameplay(DecisionComplexity::Standard, 0));
        assert!(AiScreenshotMode::Auto.should_attach_gameplay(DecisionComplexity::Critical, 0));
        assert!(AiScreenshotMode::Auto.should_attach_limited());
        assert!(!AiScreenshotMode::Off.should_attach_limited());

        let img = AiModelImage {
            mime_type: "image/png".to_owned(),
            bytes: vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
            caption: "Turn 3 combat board".to_owned(),
        };
        let openai_blocks = build_openai_input_content("STATE:{}", std::slice::from_ref(&img));
        assert_eq!(openai_blocks.len(), 3);
        assert_eq!(openai_blocks[2]["type"], "input_image");
        assert!(
            openai_blocks[2]["image_url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );

        let gemini_parts = build_gemini_user_parts("STATE:{}", std::slice::from_ref(&img));
        assert_eq!(gemini_parts.len(), 3);
        assert_eq!(gemini_parts[2]["inlineData"]["mimeType"], "image/png");

        let agy_no_img = build_agy_prompt_payload("STATE:{}", &[], None);
        assert!(agy_no_img.contains("Do NOT use any tools"));
        let agy_with_schema = build_agy_prompt_payload(
            "STATE:{}",
            &[],
            Some(&json!({"type":"object","required":["pickItemIds"]})),
        );
        assert!(agy_with_schema.contains("REQUIRED JSON OUTPUT SCHEMA:"));
        assert!(agy_with_schema.contains("pickItemIds"));
        let agy_with_img = build_agy_prompt_payload(
            "STATE:{}",
            &[("spellwake-shot-1.png".to_owned(), img.caption.clone())],
            None,
        );
        assert!(agy_with_img.contains("./spellwake-shot-1.png"));
        assert!(agy_with_img.contains("read_file"));

        let temp_dir = std::env::temp_dir().join(format!("spellwake-shot-test-{}", Uuid::new_v4()));
        let _dir_cleanup = TempDirGuard(&temp_dir);
        let written_path = {
            let guard = TempScreenshotFile::create(&temp_dir, "shot", &img).expect("create shot");
            assert!(guard.path().is_file());
            guard.path().to_path_buf()
        };
        assert!(
            !written_path.exists(),
            "TempScreenshotFile must unlink on drop"
        );
    }

    #[test]
    fn default_provider_resolution_prefers_antigravity_and_gemini_over_unauthenticated_chatgpt() {
        // Unified default prefers Antigravity when Antigravity auth/CLI is present or unset.
        assert_eq!(
            resolve_default_provider_kind_from(true, false, true),
            AiProviderKind::Antigravity
        );
        assert_eq!(
            resolve_default_provider_kind_from(false, true, true),
            AiProviderKind::Gemini
        );
        assert_eq!(
            resolve_default_provider_kind_from(false, false, true),
            AiProviderKind::ChatGpt
        );
        assert_eq!(
            resolve_default_provider_kind_from(false, false, false),
            AiProviderKind::Antigravity
        );

        // Hybrid normal tier unifies onto Antigravity/Gemini unless ChatGPT auth/CLI is present.
        assert_eq!(
            resolve_hybrid_normal_provider_kind_from(false, true, false),
            AiProviderKind::Antigravity
        );
        assert_eq!(
            resolve_hybrid_normal_provider_kind_from(false, false, true),
            AiProviderKind::Gemini
        );
        assert_eq!(
            resolve_hybrid_normal_provider_kind_from(true, true, false),
            AiProviderKind::ChatGpt
        );
    }
}
