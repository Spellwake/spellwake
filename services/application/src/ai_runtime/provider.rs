//! Pluggable AI decision providers for production OpenAI Responses API, local
//! Codex CLI dev verification, and deterministic tests.
use super::quota::AiTier;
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
                model: "gpt-6.1-terra".to_owned(),
                effort: ReasoningEffort::Medium,
                timeout: Duration::from_secs(45),
            },
            advanced: AiTierModelConfig {
                model: "gpt-6.3-astra".to_owned(),
                effort: ReasoningEffort::High,
                timeout: Duration::from_secs(105),
            },
        }
    }
}

impl AiTierCatalog {
    /// Load tier model/effort overrides from environment variables, falling back to
    /// the verified two-tier defaults (`gpt-6.1-terra` medium / `gpt-6.3-astra` high).
    pub fn from_env() -> Self {
        let mut catalog = Self::default();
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

/// Input to one AI model decision call.
#[derive(Debug, Clone)]
pub struct AiModelRequest {
    pub tier: AiTier,
    pub game_id: Uuid,
    pub seat_id: Uuid,
    /// Authoritative game basis for in-game priority / required-decision boundaries
    /// (enables live read-only `spellwake.probe()` and `spellwake.screenshot()` without `StaleBasis`).
    pub basis: Option<crate::player_wire::PlayerBasis>,
    pub prompt: String,
    pub schema: Value,
    pub cache_key: String,
    /// Optional per-request reasoning effort override (used by dynamic effort routing and benchmarks).
    pub effort_override: Option<ReasoningEffort>,
    /// Optional per-request model override (used by Jev triage gating and multi-model benchmarks).
    pub model_override: Option<String>,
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
        let body = json!({
            "model": model,
            "reasoning": { "effort": effort.as_str() },
            "prompt_cache_key": request.cache_key,
            "input": [
                {
                    "role": "user",
                    "content": [{ "type": "input_text", "text": request.prompt }]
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

/// Direct Google Gemini API provider supporting Gemini models (`gemini-4-neon`, etc.)
/// with structured JSON output and configurable thinking level.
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

        let mut body = json!({
            "contents": [
                {
                    "role": "user",
                    "parts": [{ "text": user_text }]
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

        let mut child = Command::new(&self.cli_path)
            .current_dir(&self.fixed_cwd)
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
            .arg(&out_path)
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

/// Rotate an Antigravity CLI conversation after this many turns so context stays bounded
/// while preserving high prompt-cache locality across a match.
const MAX_AGY_TURNS_PER_CONVERSATION: u32 = 16;

#[derive(Debug, Clone)]
struct AgyConversationState {
    id: String,
    turns: u32,
    cumulative_usage: AiUsage,
}

/// Antigravity CLI (`agy`) session provider for zero-API-credit Gemini/Claude models
/// (e.g. `gemini-4-neon`, `gemini-4-hydrogen`, `claude-sonnet-5-5`) using the logged-in
/// Antigravity CLI session with stdin prompt delivery and per-cache-key conversation reuse.
pub struct AntigravityCliProvider {
    cli_path: PathBuf,
    fixed_cwd: PathBuf,
    catalog: AiTierCatalog,
    conversations: Mutex<HashMap<String, AgyConversationState>>,
}

impl AntigravityCliProvider {
    /// Construct an Antigravity CLI session provider.
    /// # Errors
    /// Fails if the working directory cannot be prepared.
    pub fn new(cli_path: PathBuf, catalog: AiTierCatalog) -> Result<Self, AiProviderError> {
        let fixed_cwd = std::env::temp_dir().join("spellwake-agy-empty-cwd");
        fs::create_dir_all(&fixed_cwd)
            .map_err(|_| AiProviderError::Configuration("failed to create fixed agy cwd"))?;
        Ok(Self {
            cli_path,
            fixed_cwd,
            catalog,
            conversations: Mutex::new(HashMap::new()),
        })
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

fn extract_agy_json_reply(stdout: &[u8]) -> Option<(String, AiUsage, Option<String>)> {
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
    fn decide(&self, request: &AiModelRequest) -> Result<AiModelResponse, AiProviderError> {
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
        if let Some(conv) = &existing_conv {
            cmd.arg("--conversation").arg(&conv.id);
        }

        // Scrub inherited IDE/agent-host and synthetic SSH env vars so `agy` reads the
        // user's native keyring/session cleanly unless explicitly opted out.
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

        let mut child = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| AiProviderError::Transport(format!("agy spawn failed: {e}")))?;

        // Turn 1 sends the full guide + state; subsequent turns on the same conversation
        // strip the static guide so context and latency stay tightly bounded.
        let prompt_body = if existing_conv.is_some() {
            strip_agy_static_guide(&request.prompt)
        } else {
            request.prompt.as_str()
        };
        let prompt_payload = format!(
            "{prompt_body}\n\nIMPORTANT: Do NOT use any tools or read any files. Output ONLY a single valid minified JSON object matching the requested schema, with no markdown fences and no surrounding prose.\n"
        );
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(prompt_payload.as_bytes());
        }

        let output = child
            .wait_with_output()
            .map_err(|e| AiProviderError::Transport(format!("agy wait failed: {e}")))?;

        if !output.status.success() {
            if let Ok(mut map) = self.conversations.lock() {
                map.remove(&conv_key);
            }
            let stderr_tail = String::from_utf8_lossy(&output.stderr);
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

/// Supported runtime AI decision provider kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiProviderKind {
    ChatGpt,
    OpenAi,
    Gemini,
    Antigravity,
    Codex,
    CloudflareWorker,
}

impl AiProviderKind {
    /// Canonical lowercase configuration label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChatGpt => "chatgpt",
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
            Self::Antigravity => "antigravity",
            Self::Codex => "codex",
            Self::CloudflareWorker => "cloudflare-worker",
        }
    }

    /// Parse a `SPELLWAKE_AI_PROVIDER` value.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "chatgpt" | "codex-app-server" => Some(Self::ChatGpt),
            "openai" => Some(Self::OpenAi),
            "gemini" => Some(Self::Gemini),
            "antigravity" | "agy" => Some(Self::Antigravity),
            "codex" => Some(Self::Codex),
            "cloudflare-worker" | "worker" => Some(Self::CloudflareWorker),
            _ => None,
        }
    }
}

/// Construct the configured runtime provider from environment variables.
///
/// Supported `SPELLWAKE_AI_PROVIDER` values:
/// - `"chatgpt"` / `"codex-app-server"` (default when `SPELLWAKE_AI_ENABLED=true`):
///   persistent ChatGPT-login `codex app-server --listen stdio://` with per-seat
///   thread prompt caching
/// - `"cloudflare-worker"` / `"worker"` (also auto-selected when `SPELLWAKE_AI_WORKER_URL`
///   is set and `SPELLWAKE_AI_PROVIDER` is unset): Cloudflare Dynamic Workers HTTP
///   provider speaking `ai-worker-v2`
/// - `"codex"`: one-shot `codex exec` CLI adapter
/// - `"openai"`: direct OpenAI Responses API using `OPENAI_API_KEY`
///
/// Returns `Ok(None)` when `SPELLWAKE_AI_ENABLED` is explicitly false or when
/// neither `SPELLWAKE_AI_ENABLED`, `SPELLWAKE_AI_PROVIDER`, nor
/// `SPELLWAKE_AI_WORKER_URL` activates the runtime.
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
    let worker_url_set = std::env::var("SPELLWAKE_AI_WORKER_URL")
        .ok()
        .is_some_and(|v| !v.trim().is_empty());
    let enabled = matches!(enabled_var.as_deref(), Some("1" | "true" | "yes" | "on"));
    if explicit.is_none() && !enabled && !worker_url_set {
        return Ok(None);
    }
    let mut catalog = AiTierCatalog::from_env();
    let kind = match explicit {
        Some(raw) => AiProviderKind::parse(&raw).ok_or(AiProviderError::Configuration(
            "SPELLWAKE_AI_PROVIDER must be 'chatgpt', 'codex', 'openai', 'gemini', 'antigravity', or 'cloudflare-worker'",
        ))?,
        None if worker_url_set => AiProviderKind::CloudflareWorker,
        None => AiProviderKind::ChatGpt,
    };
    // When routing to Gemini or Antigravity without explicit model/effort overrides, default to
    // the verified Gemini lineup (`gemini-4-neon` medium for Advanced, `gemini-helium` medium for Normal).
    if matches!(kind, AiProviderKind::Gemini | AiProviderKind::Antigravity) {
        if std::env::var("SPELLWAKE_AI_ADVANCED_MODEL")
            .ok()
            .is_none_or(|v| v.trim().is_empty())
        {
            catalog.advanced.model = "gemini-4-neon".to_owned();
        }
        if std::env::var("SPELLWAKE_AI_ADVANCED_EFFORT")
            .ok()
            .is_none_or(|v| v.trim().is_empty())
        {
            catalog.advanced.effort = ReasoningEffort::Medium;
        }
        if std::env::var("SPELLWAKE_AI_NORMAL_MODEL")
            .ok()
            .is_none_or(|v| v.trim().is_empty())
        {
            catalog.normal.model = "gemini-helium".to_owned();
        }
    }
    match kind {
        AiProviderKind::ChatGpt => {
            let cfg = super::codex_app_server::CodexAppServerConfig::from_env(catalog)?;
            Ok(Some(std::sync::Arc::new(
                super::codex_app_server::CodexAppServerProvider::new(cfg)?,
            )))
        }
        AiProviderKind::CloudflareWorker => {
            let cfg = super::worker_provider::WorkerProviderConfig::from_env()?;
            Ok(Some(std::sync::Arc::new(
                super::worker_provider::WorkerDecisionProvider::new(cfg)?,
            )))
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
            Ok(Some(std::sync::Arc::new(OpenAiResponsesProvider::new(
                api_key, base_url, catalog,
            )?)))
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
            Ok(Some(std::sync::Arc::new(GeminiResponsesProvider::new(
                api_key, base_url, catalog,
            )?)))
        }
        AiProviderKind::Antigravity => {
            let cli_path = std::env::var("SPELLWAKE_AI_AGY_CLI")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "agy".to_owned());
            Ok(Some(std::sync::Arc::new(AntigravityCliProvider::new(
                PathBuf::from(cli_path),
                catalog,
            )?)))
        }
        AiProviderKind::Codex => {
            let cli_path = std::env::var("SPELLWAKE_AI_CODEX_CLI").map_err(|_| {
                AiProviderError::Configuration("SPELLWAKE_AI_CODEX_CLI required for codex provider")
            })?;
            Ok(Some(std::sync::Arc::new(CodexCliProvider::new(
                PathBuf::from(cli_path),
                catalog,
            )?)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(defaults.normal.model, "gpt-6.1-terra");
        assert_eq!(defaults.normal.effort, ReasoningEffort::Medium);
        assert_eq!(defaults.advanced.model, "gpt-6.3-astra");
        assert_eq!(defaults.advanced.effort, ReasoningEffort::High);
    }

    #[test]
    fn parses_all_provider_kinds_including_cloudflare_worker() {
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
        assert_eq!(AiProviderKind::parse("codex"), Some(AiProviderKind::Codex));
        assert_eq!(
            AiProviderKind::parse("cloudflare-worker"),
            Some(AiProviderKind::CloudflareWorker)
        );
        assert_eq!(
            AiProviderKind::parse("worker"),
            Some(AiProviderKind::CloudflareWorker)
        );
        assert_eq!(
            AiProviderKind::CloudflareWorker.as_str(),
            "cloudflare-worker"
        );
        assert!(AiProviderKind::parse("unknown").is_none());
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
}
