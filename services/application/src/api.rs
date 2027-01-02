//! Caller-scoped HTTP boundary. Blocking credentials and clients never enter logs.
use crate::{
    ApiResponse,
    actor::{ActorClient, ActorConfig, ActorError, ActorState, RequestActor, SignInMethod},
    backend::{BackendClient, BackendConfig},
    stripe::{
        MAX_WEBHOOK_BODY, StripeWebhookVerifier, client::StripeConfig, service::StripeService,
    },
};
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use tower_http::cors::CorsLayer;
use uuid::Uuid;
mod admission_receipt_routes;
mod automation_routes;
mod ballot_routes;
mod bug_report_routes;
mod catalogue_routes;
mod chat_notification_routes;
mod client_version;
mod command_routes;
mod commander_admission_routes;
mod cube_routes;
mod custom_card_routes;
mod deck_routes;
mod deletion_routes;
#[cfg(debug_assertions)]
mod developer_routes;
mod discord_announcements;
mod economy_routes;
mod event_routes;
#[cfg(test)]
pub(crate) use event_routes::event_admission_status;
mod feature_routes;
mod fly_replay;
mod history_routes;
mod import_routes;
mod kofi_routes;
mod match_presence;
mod matchmaking_routes;
mod moderation_routes;
mod native_command_routes;
mod native_delivery_routes;
mod native_history_routes;
mod native_reconnect_routes;
mod native_replay_routes;
mod native_stream_routes;
mod native_view_routes;
#[cfg(test)]
pub(crate) use native_view_routes::combat::probe_test;
#[cfg(test)]
pub(crate) use native_view_routes::mana::mana_quote_test;
#[cfg(test)]
pub(crate) use native_view_routes::probe::decision_probe_test;
mod onboarding_routes;
mod opening_choice_routes;
mod patreon_routes;
mod prediction_routes;
mod presence_batch;
pub use presence_batch::PresenceBatch;
mod profile_routes;
mod progression_routes;
mod quest_reroll_routes;
mod reconcile_routes;
mod room_control_routes;
mod session_flights;
mod shared_read_cache;
pub(crate) use shared_read_cache::EventChange;
mod social_routes;
mod ui_surface_routes;

/// Extractor errors and identifier spellings share each route's safe JSON failure mapping.
type IdentifierPath = Result<Path<String>, axum::extract::rejection::PathRejection>;
fn identifier(path: IdentifierPath) -> Result<Uuid, &'static str> {
    let raw = path.map_err(|_| "invalid")?.0;
    crate::identifiers::parse(&raw).map_err(|_| "invalid")
}

/// Public command bodies are JSON objects, including commands with object-shaped payloads.
fn parse_object<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    crate::decode_wire_object(bytes)
}

/// Validated startup configuration. Deliberately neither Debug nor serializable.
pub struct ApiConfig {
    min_play_version: Option<client_version::Version>,
    #[cfg(debug_assertions)]
    developer_tools: bool,
    base: String,
    public_key: String,
    secret_key: String,
    issuer: String,
    defaults: [Uuid; 3],
    origins: Vec<HeaderValue>,
    stripe: Option<StripeConfig>,
    kofi: Option<kofi_routes::Settings>,
    temporal: Option<crate::temporal_runtime::TemporalConfig>,
    patreon: Option<Arc<crate::patreon::oauth::OAuthConfig>>,
    patreon_intake: Option<Arc<crate::patreon::intake::IntakeConfig>>,
    commander_admission: Option<Arc<crate::native_game::CommanderRelease>>,
    admission: Option<Arc<crate::native_game::AdmissionManifest>>,
    native_views: Option<Arc<crate::native_game::NativeGameRuntime>>,
    native_host_owner: Option<crate::native_game::NativeHostOwner>,
    reconcile_secret: Option<String>,
    discord_announcements: Option<discord_announcements::Webhook>,
    custom_compiler: Arc<crate::custom_cards::CustomCardCompilerPool>,
    codex_vision: Option<Arc<crate::ai_runtime::CodexVisionClient>>,
    event_bots: bool,
    ai_wake: Option<Arc<tokio::sync::Notify>>,
    ai_runtime: Option<Arc<crate::ai_runtime::AiRuntimeService>>,
    moderation: Option<crate::username_moderation::JevModerationConfig>,
    moderation_alerts: bool,
    presence: Option<PresenceBatch>,
    read_cache_enabled: bool,
    verified_actors: Option<crate::actor::VerifiedActorCache>,
}
/// Bundled Tauri desktop/mobile hosts always use these fixed localhost origins.
const NATIVE_TAURI_ORIGINS: [&str; 2] = ["http://tauri.localhost", "tauri://localhost"];

/// Parse `SPELLWAKE_API_ORIGINS` and always include the bundled native host origins
/// when at least one web origin is configured.
pub(crate) fn api_origins_from_raw(raw: &str) -> Vec<String> {
    let mut origins: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if !origins.is_empty() {
        for native in NATIVE_TAURI_ORIGINS {
            if !origins.iter().any(|existing| existing == native) {
                origins.push(native.to_owned());
            }
        }
    }
    origins
}

/// Handle for periodic background RAM checkpoints and graceful `SIGTERM`
/// flushing of active human-vs-human matches.
#[derive(Clone)]
pub struct RamLiveFlusher {
    runtime: Arc<crate::native_game::NativeGameRuntime>,
    repository: Arc<crate::native_game::NativeSourceRepository>,
}

impl RamLiveFlusher {
    /// Flush dirty live matches that exceeded step, age, or idle thresholds and
    /// evict clean sessions idle beyond the retention window.
    pub fn flush_due(&self) {
        self.runtime.flush_due_live_games(&self.repository);
    }

    /// Drain every dirty RAM live match durably to Storage and Postgres before exit.
    pub fn flush_all(&self) -> usize {
        self.runtime.flush_all_live_games(&self.repository)
    }
}

impl ApiConfig {
    pub fn new(
        base: String,
        public_key: String,
        secret_key: String,
        issuer: String,
        defaults: [Uuid; 3],
        origins: Vec<String>,
    ) -> Result<Self, ActorError> {
        ActorConfig::new(&base, &public_key, &issuer)?;
        BackendConfig::new(&base, &secret_key).map_err(|_| ActorError::Configuration)?;
        if defaults.iter().any(Uuid::is_nil) {
            return Err(ActorError::Configuration);
        }
        let origins = origins
            .into_iter()
            .map(|origin| {
                // The bundled WebKit host uses this exact non-HTTP caller origin.
                // It is never a credential-bearing backend target URL.
                if origin == "tauri://localhost" {
                    return Ok(HeaderValue::from_static("tauri://localhost"));
                }
                let url = reqwest::Url::parse(&origin).map_err(|_| ActorError::Configuration)?;
                if !matches!(url.scheme(), "http" | "https")
                    || url.host_str().is_none()
                    || url.origin().ascii_serialization() != origin
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.query().is_some()
                    || url.fragment().is_some()
                    || url.path() != "/"
                {
                    return Err(ActorError::Configuration);
                }
                HeaderValue::from_str(&origin).map_err(|_| ActorError::Configuration)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            min_play_version: None,
            #[cfg(debug_assertions)]
            developer_tools: false,
            base,
            public_key,
            secret_key,
            issuer,
            defaults,
            origins,
            stripe: None,
            kofi: None,
            temporal: None,
            patreon: None,
            patreon_intake: None,
            commander_admission: None,
            admission: None,
            native_views: None,
            native_host_owner: None,
            reconcile_secret: None,
            discord_announcements: None,
            custom_compiler: Arc::new(
                crate::custom_cards::CustomCardCompilerPool::from_env()
                    .map_err(|_| ActorError::Configuration)?,
            ),
            codex_vision: None,
            event_bots: true,
            ai_wake: None,
            ai_runtime: None,
            moderation: None,
            moderation_alerts: true,
            presence: None,
            read_cache_enabled: false,
            verified_actors: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_moderation(
        mut self,
        moderation: Option<crate::username_moderation::JevModerationConfig>,
    ) -> Self {
        self.moderation = moderation;
        self.moderation_alerts = false;
        self
    }

    pub fn from_env() -> Result<Self, ActorError> {
        Self::prepare_from_env(&crate::native_game::ReleaseStartup::default())
    }

    pub fn prepare_from_env(
        startup: &crate::native_game::ReleaseStartup,
    ) -> Result<Self, ActorError> {
        let required = |name| std::env::var(name).map_err(|_| ActorError::Configuration);
        let id = |name| {
            required(name)?
                .parse()
                .map_err(|_| ActorError::Configuration)
        };
        let origins =
            api_origins_from_raw(&std::env::var("SPELLWAKE_API_ORIGINS").unwrap_or_default());
        let mut config = Self::new(
            required("SPELLWAKE_SUPABASE_URL")?,
            required("SPELLWAKE_SUPABASE_PUBLISHABLE_KEY")?,
            required("SPELLWAKE_SUPABASE_SECRET_KEY")?,
            required("SPELLWAKE_AUTH_ISSUER")?,
            [
                id("SPELLWAKE_FREE_BACK_ID")?,
                id("SPELLWAKE_FREE_SLEEVE_ID")?,
                id("SPELLWAKE_FREE_DICE_ID")?,
            ],
            origins,
        )?;
        config.min_play_version = Some(client_version::Version::from_env()?);
        config.moderation = crate::username_moderation::JevModerationConfig::from_env().ok();
        // A separate worker may serve the table even without a co-located runner.
        config.event_bots = std::env::var("SPELLWAKE_EVENT_BOTS").as_deref() != Ok("off");
        if std::env::var_os("SPELLWAKE_STRIPE_SECRET_KEY").is_some() {
            config.stripe = Some(StripeConfig::from_env().map_err(|_| ActorError::Configuration)?);
        }
        config.kofi = kofi_routes::Settings::from_env(&config.origins)?;
        if [
            "SPELLWAKE_TEMPORAL_ADDRESS",
            "SPELLWAKE_TEMPORAL_NAMESPACE",
            "SPELLWAKE_TEMPORAL_API_KEY",
        ]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
        {
            config.temporal = Some(
                crate::temporal_runtime::TemporalConfig::from_env()
                    .map_err(|_| ActorError::Configuration)?,
            );
        }
        if [
            "SPELLWAKE_PATREON_CLIENT_ID",
            "SPELLWAKE_PATREON_CLIENT_SECRET",
            "SPELLWAKE_PATREON_REDIRECT_URI",
        ]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
        {
            config.patreon = Some(Arc::new(
                crate::patreon::oauth::OAuthConfig::from_env()
                    .map_err(|_| ActorError::Configuration)?,
            ));
        }
        if [
            "SPELLWAKE_PATREON_WEBHOOK_SECRET",
            "SPELLWAKE_PATREON_EVIDENCE_BUCKET",
        ]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
        {
            config.patreon_intake = Some(Arc::new(
                crate::patreon::intake::IntakeConfig::from_env()
                    .map_err(|_| ActorError::Configuration)?,
            ));
        }
        if let Some(secret) = std::env::var_os("SPELLWAKE_RECONCILE_SECRET") {
            let secret = secret
                .into_string()
                .map_err(|_| ActorError::Configuration)?;
            if !(32..=256).contains(&secret.len()) || !secret.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err(ActorError::Configuration);
            }
            config.reconcile_secret = Some(secret);
        }
        if let Some(url) = std::env::var_os("SPELLWAKE_DISCORD_ANNOUNCEMENTS_WEBHOOK_URL") {
            config.discord_announcements = Some(discord_announcements::Webhook::parse(
                url.to_str().ok_or(ActorError::Configuration)?,
            )?);
        }
        let cfg_err = |stage: &'static str| {
            tracing::error!(stage, "ApiConfig::from_env rejected configuration");
            ActorError::Configuration
        };
        let mut commander = crate::native_game::CommanderRelease::from_env()
            .map_err(|_| cfg_err("commander_manifest"))?;
        let mut admission = crate::native_game::AdmissionManifest::from_env()
            .map_err(|_| cfg_err("admission_manifest"))?;
        config.native_views = crate::native_game::NativeGameRuntime::from_env_with_release(
            &config.base,
            &config.secret_key,
            commander.as_mut(),
            admission.as_mut(),
            startup,
        )
        .map_err(|_| cfg_err("native_views"))?
        .map(Arc::new);
        // Include successor routers built by the live catalogue monitor.
        if let Some(runtime) = &config.native_views {
            runtime.enable_archive_worker();
        }
        config.commander_admission = commander.map(Arc::new);
        config.admission = admission.map(Arc::new);
        if let Some(runtime) = &config.native_views
            && config.commander_admission.is_some()
            && std::env::var("SPELLWAKE_DYNAMIC_COMMANDER_REFRESH").as_deref() == Ok("1")
        {
            let vocabulary = crate::custom_cards::load_vocabulary_from_bytes(
                runtime.admission_programs().vocabulary_input(),
            )
            .map_err(|_| cfg_err("custom_compiler_vocabulary"))?;
            if config.custom_compiler.vocabulary().id() != vocabulary.id() {
                config.custom_compiler = Arc::new(
                    crate::custom_cards::CustomCardCompilerPool::with_configured_workers(Arc::new(
                        vocabulary,
                    ))
                    .map_err(|_| cfg_err("custom_compiler_pool"))?,
                );
            }
        }
        if (config.admission.is_some() || config.commander_admission.is_some())
            && config.native_views.is_none()
        {
            return Err(cfg_err("native_views_required"));
        }
        if let Some(value) = std::env::var_os("SPELLWAKE_NATIVE_HOST_OWNER") {
            let value = value
                .into_string()
                .map_err(|_| cfg_err("native_host_owner_utf8"))?;
            config.native_host_owner = Some(
                crate::native_game::NativeHostOwner::new(&value)
                    .map_err(|_| cfg_err("native_host_owner"))?,
            );
        }
        let ram_mode = std::env::var("SPELLWAKE_LIVE_GAME_RAM_MODE").as_deref() != Ok("off");
        if ram_mode
            && config.native_host_owner.is_some()
            && let Some(runtime) = config.native_views.take()
            && let Ok(owned) = Arc::try_unwrap(runtime)
        {
            config.native_views = Some(Arc::new(owned.with_ram_live_games(true)));
        }
        if let Some(vision_cfg) = crate::ai_runtime::CodexVisionConfig::from_env()
            .map_err(|_| cfg_err("codex_vision_config"))?
        {
            config.codex_vision = Some(Arc::new(
                crate::ai_runtime::CodexVisionClient::new(vision_cfg)
                    .map_err(|_| cfg_err("codex_vision_client"))?,
            ));
        }
        config.read_cache_enabled = true;
        config.verified_actors = Some(crate::actor::VerifiedActorCache::new());
        Ok(config)
    }

    /// Enable or disable the bounded in-process shared-read cache.
    #[must_use]
    pub fn with_read_cache(mut self, enabled: bool) -> Self {
        self.read_cache_enabled = enabled;
        self.verified_actors = enabled.then(crate::actor::VerifiedActorCache::new);
        self
    }

    /// Install immutable server-only native view dependencies, without gameplay admission.
    pub fn with_native_views(mut self, runtime: crate::native_game::NativeGameRuntime) -> Self {
        self.native_views = Some(Arc::new(runtime));
        self
    }

    /// Enable fresh command execution only for this explicit server owner.
    /// This does not acquire a lease or admit a game; original recovery needs none.
    pub fn with_native_host_owner(mut self, owner: crate::native_game::NativeHostOwner) -> Self {
        self.native_host_owner = Some(owner);
        self
    }

    /// Attach the in-process AI runtime wakeup handle so newly provisioned bot seats
    /// reconcile immediately instead of waiting for the next polling interval.
    pub fn with_ai_wake(mut self, wake: Arc<tokio::sync::Notify>) -> Self {
        self.ai_wake = Some(wake);
        self
    }

    /// Attach the co-located `AiRuntimeService` so incoming match chat messages are
    /// screened through `ChatGuard` and delivered to active AI seats alongside wakeups.
    pub fn with_ai_runtime(mut self, svc: Arc<crate::ai_runtime::AiRuntimeService>) -> Self {
        self.ai_wake = Some(svc.wake_handle());
        self.ai_runtime = Some(svc);
        self
    }

    pub(super) fn ai_runtime(&self) -> Option<Arc<crate::ai_runtime::AiRuntimeService>> {
        self.ai_runtime.clone()
    }

    pub(super) fn wake_ai_runtime(&self) -> bool {
        if let Some(wake) = &self.ai_wake {
            wake.notify_one();
            true
        } else {
            false
        }
    }

    /// Build the optional co-located Rust AI runtime supervisor sharing this server's
    /// `NativeGameRuntime`, when `SPELLWAKE_AI_PROVIDER` or `SPELLWAKE_AI_ENABLED` is set.
    /// # Errors
    /// Returns `ActorError::Configuration` if AI runtime is enabled with invalid settings.
    pub fn build_ai_runtime(
        &self,
    ) -> Result<Option<Arc<crate::ai_runtime::AiRuntimeService>>, ActorError> {
        let provider =
            crate::ai_runtime::provider_from_env().map_err(|_| ActorError::Configuration)?;
        let Some(provider) = provider else {
            return Ok(None);
        };
        let (Some(native_views), Some(host_owner)) = (&self.native_views, &self.native_host_owner)
        else {
            return Err(ActorError::Configuration);
        };
        let runner_label = std::env::var("SPELLWAKE_AI_RUNNER_LABEL")
            .unwrap_or_else(|_| "spellwake-api-rust-ai-v1".to_owned());
        let config = crate::ai_runtime::AiRuntimeConfig {
            supabase_base: self.base.clone(),
            supabase_secret_key: self.secret_key.clone(),
            host_owner: host_owner.clone(),
            runner_label,
            poll_interval: Duration::from_millis(750),
        };
        let registry = Arc::new(crate::ai_runtime::AiControllerRegistry::new(Arc::new(
            crate::controller_possession::ControllerSecretStore::default(),
        )));
        Ok(Some(Arc::new(crate::ai_runtime::AiRuntimeService::new(
            config,
            native_views.clone(),
            registry,
            provider,
        ))))
    }

    /// Current rules for a managed dynamic table. Fixed pilots do not participate.
    pub fn dynamic_table_rules(
        &self,
    ) -> Option<Arc<spellwake_contracts::creature_types::CreatureTypeVocabulary>> {
        (self.commander_admission.is_some()
            && std::env::var("SPELLWAKE_NATIVE_VIEWS_POOL").as_deref()
                == Ok(spellwake_card_programs::DYNAMIC_CATALOG_PROFILE)
            && std::env::var("SPELLWAKE_DYNAMIC_COMMANDER_REFRESH").as_deref() == Ok("1"))
        .then(|| Arc::clone(self.custom_compiler.vocabulary()))
    }

    /// Return a flusher handle for periodic background RAM checkpoints and graceful
    /// `SIGTERM` shutdown draining when RAM-authoritative live matches are active.
    #[must_use]
    pub fn ram_live_flusher(&self) -> Option<RamLiveFlusher> {
        let runtime = self.native_views.as_ref()?;
        if !runtime.is_ram_live_enabled() || self.native_host_owner.is_none() {
            return None;
        }
        let backend_cfg = self.backend_config().ok()?;
        let backend = BackendClient::new(
            backend_cfg,
            "spellwake-ram-live-flusher/1",
            Duration::from_secs(30),
        )
        .ok()?;
        Some(RamLiveFlusher {
            runtime: Arc::clone(runtime),
            repository: Arc::new(crate::native_game::NativeSourceRepository::new(backend)),
        })
    }

    /// Build the background matchmaking supervisor that pairs queued players and claims rooms.
    #[must_use]
    pub fn build_matchmaking_supervisor(
        &self,
    ) -> Arc<crate::matchmaking_supervisor::MatchmakingSupervisor> {
        Arc::new(crate::matchmaking_supervisor::MatchmakingSupervisor::new(
            crate::matchmaking_supervisor::MatchmakingSupervisorConfig {
                supabase_base: self.base.clone(),
                supabase_secret_key: self.secret_key.clone(),
                poll_interval: Duration::from_secs(2),
            },
        ))
    }

    /// Build the background native lifecycle supervisor that drives validated room countdowns,
    /// reserved game openings, durable match/rank handoffs, and browserless scheduled deadlines.
    #[must_use]
    pub fn build_native_lifecycle_supervisor(
        &self,
    ) -> Arc<crate::native_lifecycle_supervisor::NativeLifecycleSupervisor> {
        Arc::new(
            crate::native_lifecycle_supervisor::NativeLifecycleSupervisor::new(
                crate::native_lifecycle_supervisor::NativeLifecycleSupervisorConfig {
                    supabase_base: self.base.clone(),
                    supabase_secret_key: self.secret_key.clone(),
                    native_views: self.native_views.clone(),
                    commander_admission: self.commander_admission.clone(),
                    admission: self.admission.clone(),
                    host_owner: self.native_host_owner.clone(),
                    poll_interval: Duration::from_secs(1),
                },
            ),
        )
    }

    fn actor(&self) -> Result<ActorClient, ActorError> {
        let client = self.actor_with_timeout(INTERACTIVE_TIMEOUT)?;
        Ok(match &self.verified_actors {
            Some(cache) => client.with_verified_cache(cache.clone()),
            None => client,
        })
    }

    fn actor_uncached(&self) -> Result<ActorClient, ActorError> {
        self.actor_with_timeout(Duration::from_secs(20))
    }

    fn actor_with_timeout(&self, timeout: Duration) -> Result<ActorClient, ActorError> {
        ActorClient::new(ActorConfig::with_timeout(
            &self.base,
            &self.public_key,
            &self.issuer,
            timeout,
        )?)
    }

    pub(super) fn backend_config(&self) -> Result<BackendConfig, crate::backend::BackendError> {
        BackendConfig::new(&self.base, &self.secret_key)
    }

    pub(super) fn backend(
        &self,
        user_agent: &'static str,
    ) -> Result<BackendClient, crate::backend::BackendError> {
        BackendClient::new(self.backend_config()?, user_agent, INTERACTIVE_TIMEOUT)
    }
}

// Finish a stalled interactive RPC before the Play client's 15s deadline.
const INTERACTIVE_TIMEOUT: Duration = Duration::from_secs(10);
/// Leave blocking workers for supervisors, DNS and other runtime users even
/// when an old deployment still requests 2048 concurrent HTTP handlers.
pub const API_BLOCKING_THREADS: usize = 1024;
const MAX_CONCURRENT_REQUESTS: usize = API_BLOCKING_THREADS - 64;
const DEFAULT_MAX_CONCURRENT_STREAMS: usize = 16_384;
const DEFAULT_MAX_STREAMS_PER_ACCOUNT: usize = 8;
const MAX_RATE_LIMIT_BUCKETS: usize = 65_536;
const PERMIT_WAIT_TIMEOUT: Duration = Duration::from_millis(250);

fn configured_limit(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| (1..=65_536).contains(&n))
        .unwrap_or(default)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProxyTrustMode {
    Fly,
    Xff,
    Direct,
}

impl ProxyTrustMode {
    fn from_env() -> Self {
        match std::env::var("SPELLWAKE_TRUST_PROXY")
            .ok()
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("fly") => Self::Fly,
            Some("xff") | Some("render") => Self::Xff,
            Some("direct") | Some("none") => Self::Direct,
            _ if std::env::var_os("FLY_APP_NAME").is_some() => Self::Fly,
            _ => Self::Direct,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum RateLimitTier {
    General,
    UnauthSensitive,
    PublicFormatManifest,
}

type RateLimitBuckets = Arc<Mutex<lru::LruCache<(String, RateLimitTier), (f64, Instant)>>>;

#[derive(Clone)]
struct RateLimiter {
    buckets: RateLimitBuckets,
    general_per_min: f64,
    unauth_per_min: f64,
    public_format_per_min: f64,
    proxy_trust: ProxyTrustMode,
}

impl RateLimiter {
    fn from_env() -> Self {
        let general = std::env::var("SPELLWAKE_API_RATE_LIMIT_PER_MIN")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(600);
        let unauth = std::env::var("SPELLWAKE_API_UNAUTH_RATE_LIMIT_PER_MIN")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(20);
        let public_format = std::env::var("SPELLWAKE_API_PUBLIC_FORMAT_RATE_LIMIT_PER_MIN")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(600);
        let capacity = std::num::NonZeroUsize::new(MAX_RATE_LIMIT_BUCKETS)
            .expect("MAX_RATE_LIMIT_BUCKETS is non-zero");
        Self {
            buckets: Arc::new(Mutex::new(lru::LruCache::new(capacity))),
            general_per_min: f64::from(general),
            unauth_per_min: f64::from(unauth),
            public_format_per_min: f64::from(public_format),
            proxy_trust: ProxyTrustMode::from_env(),
        }
    }

    fn allow(&self, client_key: &str, tier: RateLimitTier) -> bool {
        let capacity = match tier {
            RateLimitTier::General => self.general_per_min,
            RateLimitTier::UnauthSensitive => self.unauth_per_min,
            RateLimitTier::PublicFormatManifest => self.public_format_per_min,
        };
        self.allow_with_capacity(client_key, tier, capacity)
    }

    fn allow_with_capacity(&self, client_key: &str, tier: RateLimitTier, capacity: f64) -> bool {
        if capacity <= 0.0 {
            return true;
        }
        let refill_per_sec = capacity / 60.0;
        let now = Instant::now();
        let Ok(mut guard) = self.buckets.lock() else {
            return true;
        };
        let key = (client_key.to_owned(), tier);
        let entry = guard.get_or_insert_mut(key, || (capacity, now));
        let elapsed = now.saturating_duration_since(entry.1).as_secs_f64();
        entry.0 = (entry.0 + elapsed * refill_per_sec).min(capacity);
        entry.1 = now;
        if entry.0 >= 1.0 {
            entry.0 -= 1.0;
            true
        } else {
            false
        }
    }
}

fn header_ip(request: &Request, name: &str) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| s.parse::<IpAddr>().is_ok())
        .map(str::to_owned)
}

fn rightmost_xff_ip(request: &Request) -> Option<String> {
    request
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.rsplit(',').next())
        .map(str::trim)
        .filter(|s| s.parse::<IpAddr>().is_ok())
        .map(str::to_owned)
}

fn client_ip_key(request: &Request, mode: ProxyTrustMode) -> Option<String> {
    let connect_ip = request
        .extensions()
        .get::<axum::extract::ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip().to_string());
    match mode {
        ProxyTrustMode::Fly => header_ip(request, "fly-client-ip")
            .or_else(|| rightmost_xff_ip(request))
            .or(connect_ip),
        ProxyTrustMode::Xff => rightmost_xff_ip(request).or(connect_ip),
        // On direct/unconfigured TCP connections, prefer peer socket address so clients
        // cannot spoof headers. Only fall back to proxy headers when ConnectInfo is absent
        // (e.g., in-process router tests).
        ProxyTrustMode::Direct => connect_ip
            .or_else(|| header_ip(request, "fly-client-ip"))
            .or_else(|| rightmost_xff_ip(request)),
    }
}

#[derive(Clone)]
struct AccountStreamTracker {
    counts: Arc<Mutex<HashMap<Uuid, usize>>>,
    max_per_account: usize,
}

impl AccountStreamTracker {
    fn new(max_per_account: usize) -> Self {
        Self {
            counts: Arc::new(Mutex::new(HashMap::new())),
            max_per_account,
        }
    }

    fn try_acquire(&self, owner: Uuid) -> Option<AccountStreamGuard> {
        let mut guard = self.counts.lock().ok()?;
        let count = guard.entry(owner).or_insert(0);
        if *count >= self.max_per_account {
            return None;
        }
        *count += 1;
        Some(AccountStreamGuard {
            counts: Arc::clone(&self.counts),
            owner,
        })
    }
}

pub(super) struct AccountStreamGuard {
    counts: Arc<Mutex<HashMap<Uuid, usize>>>,
    owner: Uuid,
}

impl Drop for AccountStreamGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.counts.lock()
            && let Some(count) = guard.get_mut(&self.owner)
        {
            if *count <= 1 {
                guard.remove(&self.owner);
            } else {
                *count -= 1;
            }
        }
    }
}

#[derive(Clone)]
struct TableChatLimiter {
    buckets:
        Arc<Mutex<lru::LruCache<(Uuid, Uuid), crate::anti_rope_clock::TableBroadcastRateLimiter>>>,
    started: Instant,
}

impl TableChatLimiter {
    fn new() -> Self {
        let capacity = std::num::NonZeroUsize::new(MAX_RATE_LIMIT_BUCKETS)
            .expect("MAX_RATE_LIMIT_BUCKETS is non-zero");
        Self {
            buckets: Arc::new(Mutex::new(lru::LruCache::new(capacity))),
            started: Instant::now(),
        }
    }

    fn allow(&self, match_id: Uuid, account_id: Uuid) -> bool {
        let now_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let Ok(mut guard) = self.buckets.lock() else {
            return true;
        };
        let limiter = guard.get_or_insert_mut((match_id, account_id), || {
            crate::anti_rope_clock::TableBroadcastRateLimiter::new(
                crate::anti_rope_clock::TableBroadcastKind::ChatMessage,
                now_ms,
            )
        });
        limiter.allow(now_ms)
    }
}

#[derive(Clone)]
pub(crate) struct CachedSealedStill {
    pub(crate) mime_type: String,
    pub(crate) sha256: String,
    pub(crate) bytes: Vec<u8>,
}

#[derive(Clone)]
pub(crate) struct SealedStillCache {
    entries: Arc<Mutex<lru::LruCache<String, CachedSealedStill>>>,
}

impl SealedStillCache {
    fn new(capacity: usize) -> Self {
        let cap =
            std::num::NonZeroUsize::new(capacity.max(1)).unwrap_or(std::num::NonZeroUsize::MIN);
        Self {
            entries: Arc::new(Mutex::new(lru::LruCache::new(cap))),
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<CachedSealedStill> {
        let mut guard = self.entries.lock().ok()?;
        guard.get(key).cloned()
    }

    pub(crate) fn insert(&self, key: String, value: CachedSealedStill) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.put(key, value);
        }
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.clear();
        }
    }
}

#[derive(Clone)]
struct ApiState {
    config: Arc<ApiConfig>,
    read_cache: shared_read_cache::SharedReadCache,
    resources: RouterResources,
}

impl std::ops::Deref for ApiState {
    type Target = RouterResources;
    fn deref(&self) -> &Self::Target {
        &self.resources
    }
}

/// Process-scoped capacity and shutdown state survive live catalogue replacement.
#[derive(Clone)]
pub struct RouterResources {
    presence: Option<PresenceBatch>,
    verified_actors: Option<crate::actor::VerifiedActorCache>,
    sessions: session_flights::SessionFlights,
    lobby: Arc<Semaphore>,
    permits: Arc<Semaphore>,
    max_requests: usize,
    stream_permits: Arc<Semaphore>,
    max_streams: usize,
    account_streams: AccountStreamTracker,
    chat_limiter: TableChatLimiter,
    match_presence: match_presence::MatchPresenceTracker,
    sealed_stills: SealedStillCache,
    shutdown: tokio::sync::watch::Receiver<bool>,
}
impl ApiState {
    fn new(config: ApiConfig) -> Self {
        let (_tx, rx) = tokio::sync::watch::channel(false);
        Self::new_with_shutdown(config, rx)
    }
    fn new_with_shutdown(config: ApiConfig, shutdown: tokio::sync::watch::Receiver<bool>) -> Self {
        let read_cache = shared_read_cache::SharedReadCache::new(
            config.read_cache_enabled,
            config.verified_actors.clone(),
        );
        let max_requests = configured_limit(
            "SPELLWAKE_API_MAX_CONCURRENT_REQUESTS",
            MAX_CONCURRENT_REQUESTS,
        )
        .min(MAX_CONCURRENT_REQUESTS);
        let max_streams = configured_limit(
            "SPELLWAKE_API_MAX_CONCURRENT_STREAMS",
            DEFAULT_MAX_CONCURRENT_STREAMS,
        );
        let resources = RouterResources {
            presence: config.presence.clone(),
            verified_actors: config.verified_actors.clone(),
            sessions: read_cache.sessions.clone(),
            lobby: read_cache.lobby_read_permits.clone(),
            permits: Arc::new(Semaphore::new(max_requests)),
            max_requests,
            stream_permits: Arc::new(Semaphore::new(max_streams)),
            max_streams,
            account_streams: AccountStreamTracker::new(configured_limit(
                "SPELLWAKE_API_MAX_STREAMS_PER_ACCOUNT",
                DEFAULT_MAX_STREAMS_PER_ACCOUNT,
            )),
            chat_limiter: TableChatLimiter::new(),
            match_presence: match_presence::MatchPresenceTracker::new(),
            sealed_stills: SealedStillCache::new(256),
            shutdown,
        };
        Self {
            config: Arc::new(config),
            read_cache,
            resources,
        }
    }
    fn overload_watchdog(&self) -> crate::overload_monitor::OverloadWatchdog {
        let permits = Arc::clone(&self.permits);
        let max_requests = self.max_requests;
        let stream_permits = Arc::clone(&self.stream_permits);
        let max_streams = self.max_streams;
        let native_views = self.config.native_views.clone();
        let native_views_relief = self.config.native_views.clone();
        let read_cache_relief = self.read_cache.clone();
        let sealed_stills_relief = self.sealed_stills.clone();
        let backend_cfg = self.config.backend_config().ok();
        crate::overload_monitor::OverloadWatchdog::new(Arc::new(move || {
            let active_requests = max_requests.saturating_sub(permits.available_permits());
            let active_streams = max_streams.saturating_sub(stream_permits.available_permits());
            let (active_ram_games, pending_ram_steps) = native_views
                .as_ref()
                .map_or((0, 0), |rt| rt.ram_live_metrics());
            crate::overload_monitor::CapacitySnapshot {
                active_requests,
                max_requests,
                active_streams,
                max_streams,
                active_ram_games,
                pending_ram_steps,
            }
        }))
        .with_memory_relief(Arc::new(move |aggressive| {
            if aggressive {
                if let Some(rt) = &native_views_relief {
                    rt.shed_caches();
                }
                read_cache_relief.shed_under_pressure();
                sealed_stills_relief.clear();
            } else {
                read_cache_relief.purge_expired();
            }
        }))
        .with_backend(backend_cfg)
    }
    /// Admission is bounded independently of the lobby read budget.
    async fn blocking_value<T, F>(&self, work: F) -> Result<T, ()>
    where
        T: Send + 'static,
        F: FnOnce(&ApiConfig) -> T + Send + 'static,
    {
        let permit =
            match tokio::time::timeout(PERMIT_WAIT_TIMEOUT, self.permits.clone().acquire_owned())
                .await
            {
                Ok(Ok(permit)) => permit,
                _ => {
                    crate::overload_monitor::record_permit_timeout();
                    return Err(());
                }
            };
        self.run_admitted(&tokio::runtime::Handle::current(), permit, work)
            .await
    }

    async fn run_admitted<T, F>(
        &self,
        pool: &tokio::runtime::Handle,
        permit: tokio::sync::OwnedSemaphorePermit,
        work: F,
    ) -> Result<T, ()>
    where
        T: Send + 'static,
        F: FnOnce(&ApiConfig) -> T + Send + 'static,
    {
        // Only the waiting future owns queued work. Dropping it frees the
        // permit and captures immediately. Once a worker upgrades the weak
        // reference, it owns admission until the synchronous work finishes.
        let queued = Arc::new(Mutex::new(Some((permit, self.config.clone(), work))));
        let pending = Arc::downgrade(&queued);
        pool.spawn_blocking(move || {
            let job = pending.upgrade().ok_or(())?;
            let (_permit, config, work) = job.lock().map_err(|_| ())?.take().ok_or(())?;
            Ok(work(&config))
        })
        .await
        .map_err(|_| ())?
    }
    async fn blocking<F>(&self, work: F) -> Response
    where
        F: FnOnce(&ApiConfig) -> Response + Send + 'static,
    {
        self.blocking_value(work)
            .await
            .unwrap_or_else(|()| unavailable())
    }
}

/// Build one bounded single-write-path API; no background credentials are activated.
pub fn router(config: ApiConfig) -> Router {
    router_with_state(ApiState::new(config))
}

/// Build the API router alongside its bound production overload watchdog.
pub fn router_with_watchdog(
    config: ApiConfig,
) -> (Router, crate::overload_monitor::OverloadWatchdog) {
    let state = ApiState::new(config);
    let watchdog = state.overload_watchdog();
    (router_with_state(state), watchdog)
}

/// Build the API router alongside its bound production overload watchdog and a
/// graceful-shutdown signal so long-lived SSE streams close immediately on `SIGTERM`
/// before RAM-authoritative live games flush to durable storage.
pub fn router_with_watchdog_and_shutdown(
    config: ApiConfig,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> (
    Router,
    crate::overload_monitor::OverloadWatchdog,
    RouterResources,
) {
    let state = ApiState::new_with_shutdown(config, shutdown);
    let watchdog = state.overload_watchdog();
    let resources = state.resources.clone();
    (router_with_state(state), watchdog, resources)
}

impl RouterResources {
    fn state(&self, mut config: ApiConfig) -> ApiState {
        config.presence.clone_from(&self.presence);
        config.verified_actors.clone_from(&self.verified_actors);
        // Catalogue projections must be cold on a new release.
        let read_cache = shared_read_cache::SharedReadCache::with_admission(
            config.read_cache_enabled,
            config.verified_actors.clone(),
            self.sessions.clone(),
            self.lobby.clone(),
        );
        ApiState {
            config: Arc::new(config),
            resources: self.clone(),
            read_cache,
        }
    }

    /// Build the next generation without resetting admission or stream tracking.
    pub fn reload(&self, config: ApiConfig) -> Router {
        router_with_state(self.state(config))
    }
}
fn router_with_state(state: ApiState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(state.config.origins.clone())
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::IF_NONE_MATCH,
            client_version::HEADER,
        ])
        .expose_headers([header::ETAG])
        .max_age(Duration::from_secs(600));
    let router = Router::new();
    #[cfg(debug_assertions)]
    let router = if state.config.developer_tools {
        router.route("/v1/games/{game}/developer", post(developer_routes::search))
    } else {
        router
    };
    router
        .route(
            "/health",
            get(|State(state): State<ApiState>| async move {
                success(json!({
                    "service": "spellwake-application",
                    "gameplayEnabled": state.config.native_views.is_some(),
                }))
            }),
        )
        .route("/v1/matches", get(history_routes::matches))
        .route("/v1/matches/{match}", get(history_routes::detail))
        .route("/v1/matches/{match}/games", get(history_routes::games))
        .route("/v1/matches/{match}/seats", get(history_routes::seats))
        .route(
            "/v1/games/{game}/opening-choice",
            post(opening_choice_routes::handle),
        )
        .route("/v1/games/{game}/view", post(native_view_routes::read))
        .route(
            "/v1/games/{game}/mana-quote",
            post(native_view_routes::mana::read),
        )
        .route(
            "/v1/games/{game}/combat-probe",
            post(native_view_routes::combat::read),
        )
        .route(
            "/v1/games/{game}/decision-probe",
            post(native_view_routes::probe::read),
        )
        .route(
            "/v1/games/{game}/price-page",
            post(native_view_routes::prices::read),
        )
        .route(
            "/v1/games/{game}/target-page",
            post(native_view_routes::target_page),
        )
        .route(
            "/v1/games/{game}/choices",
            post(native_view_routes::choices),
        )
        .route(
            "/v1/games/{game}/spectator-view",
            post(native_view_routes::read_spectator),
        )
        .route("/v1/games/{game}/stream", post(native_stream_routes::read))
        .route(
            "/v1/games/{game}/reconnect",
            post(native_reconnect_routes::read),
        )
        .route(
            "/v1/games/{game}/history",
            post(native_history_routes::read),
        )
        .route("/v1/games/{game}/replay", post(native_replay_routes::read))
        .route(
            "/v1/games/{game}/commands",
            post(native_command_routes::execute),
        )
        .route(
            "/v1/games/{game}/cast-batch",
            post(native_command_routes::execute_batch),
        )
        .route(
            "/v1/matches/{match}/decisions",
            get(history_routes::decisions),
        )
        .route("/v1/competitive-results", get(history_routes::competitive))
        .route("/v1/daily-wins", get(history_routes::daily_wins))
        .route(
            "/v1/seasons/{season}/ballot",
            get(history_routes::ballot).post(ballot_routes::replace),
        )
        .route("/v1/session", get(session))
        .route("/v1/onboarding", get(onboarding_routes::read))
        .route(
            "/v1/onboarding/starter-deck",
            post(onboarding_routes::claim_starter_deck),
        )
        .route(
            "/v1/onboarding/referral",
            post(onboarding_routes::save_referral),
        )
        .route("/v1/quests", get(progression_routes::quests))
        .route("/v1/quests/sync", post(onboarding_routes::sync_quests))
        .route("/v1/quests/reroll", post(quest_reroll_routes::execute))
        .route("/v1/ranks", get(progression_routes::ranks))
        .route("/v1/seasons", get(progression_routes::seasons))
        .route("/v1/account", post(register).get(account))
        .route("/v1/account/patreon/start", post(patreon_routes::start))
        .route(
            "/v1/account/patreon/complete",
            post(patreon_routes::complete),
        )
        .route("/v1/account/patreon/status", post(patreon_routes::status))
        .route(
            "/v1/economy/commands",
            post(command_routes::economy_execute),
        )
        .route(
            "/v1/economy/commands/disposition",
            post(command_routes::economy_disposition),
        )
        .route(
            "/v1/queue",
            get(matchmaking_routes::queue).post(matchmaking_routes::enqueue),
        )
        .route("/v1/queue/{entry}/cancel", post(matchmaking_routes::cancel))
        .route(
            "/v1/matches/{match}/chat",
            get(chat_notification_routes::chat),
        )
        .route(
            "/v1/matches/{match}/chat/messages",
            post(chat_notification_routes::send),
        )
        .route(
            "/v1/chat/reactions",
            post(chat_notification_routes::toggle_reaction),
        )
        .route(
            "/v1/notifications",
            get(chat_notification_routes::notifications),
        )
        .route(
            "/v1/notifications/read",
            post(chat_notification_routes::mark_read),
        )
        .route("/v1/table-profiles", get(matchmaking_routes::profiles))
        .route(
            "/v1/table-profiles/{profile}/configurations",
            get(matchmaking_routes::configurations),
        )
        .route(
            "/v1/between-game/replies",
            post(admission_receipt_routes::execute_between),
        )
        .route(
            "/v1/rooms/{room}/ready",
            post(commander_admission_routes::execute_ready),
        )
        .route("/v1/social/commands", post(command_routes::social_execute))
        .route("/v1/social/read", post(command_routes::mark_read))
        .route(
            "/v1/social/read/disposition",
            post(command_routes::read_disposition),
        )
        .route("/v1/social/people", get(social_routes::people))
        .route("/v1/social/status", get(social_routes::status))
        .route("/v1/social/threads", get(social_routes::threads))
        .route("/v1/social/presence", post(social_routes::presence))
        .route(
            "/v1/social/conversations/{conversation}/messages",
            get(social_routes::messages),
        )
        .route(
            "/v1/social/commands/disposition",
            post(command_routes::social_disposition),
        )
        .route("/v1/account/deletion", post(deletion_routes::request))
        .route(
            "/v1/account/deletion/observe",
            post(deletion_routes::observe),
        )
        .route("/v1/decks/import", post(import_routes::execute))
        .route(
            "/v1/decks/import/disposition",
            post(import_routes::disposition),
        )
        .route("/v1/decks/import/link", post(import_routes::resolve_link))
        .route("/v1/decks", get(deck_library).post(deck_routes::create))
        .route(
            "/v1/decks/{deck}",
            get(deck_routes::detail).delete(ui_surface_routes::delete_deck),
        )
        .route("/v1/decks/{deck}/revisions", post(deck_routes::save))
        .route("/v1/decks/{deck}/settings", post(deck_routes::settings))
        .route(
            "/v1/account/profile",
            get(profile_routes::art_own).post(command_routes::profile_art_execute),
        )
        .route(
            "/v1/players/{player}/profile",
            get(profile_routes::art_public),
        )
        .route("/v1/account/defaults", post(profile_routes::change))
        .route(
            "/v1/account/defaults/disposition",
            post(profile_routes::disposition),
        )
        .route(
            "/v1/decks/commands/disposition",
            post(deck_routes::disposition),
        )
        .route("/v1/formats", get(deck_routes::formats))
        .route(
            "/v1/formats/crucible",
            get(automation_routes::crucible_manifest),
        )
        .route(
            "/v1/formats/custom/{code}",
            get(event_routes::public_format),
        )
        .route(
            "/v1/formats/canadian-highlander/points",
            get(automation_routes::canlander_points),
        )
        .route(
            "/v1/formats/commander/brackets-manifest",
            get(automation_routes::commander_brackets_manifest),
        )
        .route(
            "/v1/events/calendar",
            get(automation_routes::event_calendar),
        )
        .route(
            "/v1/predictions/printings/{printing}/source",
            get(prediction_routes::publication_source).post(prediction_routes::prepare_source),
        )
        .route("/v1/predictions/markets", get(prediction_routes::markets))
        .route(
            "/v1/predictions/markets/{market}",
            get(prediction_routes::market),
        )
        .route("/v1/predictions/orders", get(prediction_routes::orders))
        .route(
            "/v1/predictions/positions",
            get(prediction_routes::positions),
        )
        .route("/v1/sets", get(catalogue_routes::sets))
        .route("/v1/cards", get(catalogue_routes::cards))
        .route(
            "/v1/cards/resolve-names",
            post(catalogue_routes::resolve_names),
        )
        .route(
            "/v1/cards/printings",
            get(catalogue_routes::named_printings),
        )
        .route(
            "/v1/cards/{definition}/printings",
            get(catalogue_routes::printings),
        )
        .route("/v1/catalogue/resolve", post(catalogue_routes::resolve))
        .route("/v1/inventory", get(inventory))
        .route("/v1/collection", get(inventory))
        .route("/v1/packs/products", get(economy_routes::pack_products))
        .route(
            "/v1/packs/products/{recipe}/quote",
            get(economy_routes::pack_quote),
        )
        .route(
            "/v1/predictions/commands",
            post(command_routes::prediction_execute),
        )
        .route(
            "/v1/predictions/commands/disposition",
            post(command_routes::prediction_disposition),
        )
        .route("/v1/trades", get(economy_routes::trades))
        .route("/v1/trades/{trade}", get(economy_routes::trade))
        .route("/v1/market/listings", get(economy_routes::market))
        .route(
            "/v1/market/listings/{listing}",
            get(economy_routes::listing),
        )
        .route(
            "/v1/packs/openings/{opened}",
            get(economy_routes::pack_outcome),
        )
        .route("/v1/cosmetics", get(cosmetic_catalogue))
        .route("/v1/cosmetics/kofi/start", post(kofi_routes::start))
        .route("/v1/cosmetics/kofi/claim", post(kofi_routes::claim))
        .route("/v1/purchases", post(checkout).get(purchases))
        .route("/v1/purchases/{purchase}", get(purchase))
        // UI-surface completion endpoints
        .route(
            "/v1/catalogue/metadata",
            post(ui_surface_routes::card_metadata),
        )
        .route(
            "/v1/catalogue/cards",
            get(ui_surface_routes::search_cards_rich),
        )
        .route(
            "/v1/decks/{deck}/duplicate",
            post(ui_surface_routes::duplicate_deck),
        )
        .route(
            "/v1/cosmetics/catalogue",
            get(ui_surface_routes::cosmetics_rich),
        )
        .route(
            "/v1/account/profile/badge",
            post(ui_surface_routes::set_profile_badge),
        )
        .route(
            "/v1/account/patreon",
            get(ui_surface_routes::patreon_account_status),
        )
        .route("/v1/account/ai-quota", get(room_control_routes::ai_quota))
        // Open Play Custom Card Studio, binary art delivery & Vision OCR
        .route(
            "/v1/custom-cards",
            get(custom_card_routes::list).post(custom_card_routes::create),
        )
        .route(
            "/v1/custom-cards/compile",
            post(custom_card_routes::compile),
        )
        .route(
            "/v1/custom-cards/standardize",
            post(custom_card_routes::standardize),
        )
        .route(
            "/v1/custom-cards/import-vision",
            post(custom_card_routes::import_vision),
        )
        .route(
            "/v1/custom-cards/playtest",
            post(custom_card_routes::playtest),
        )
        .route(
            "/v1/custom-cards/{card}",
            patch(custom_card_routes::patch).delete(custom_card_routes::delete),
        )
        .route(
            "/v1/custom-cards/{card}/decks",
            get(custom_card_routes::card_decks),
        )
        .route(
            "/v1/custom-cards/{card}/revisions",
            post(custom_card_routes::save_revision),
        )
        .route(
            "/v1/custom-cards/revisions/{revision}/art/{face}",
            get(custom_card_routes::owner_art),
        )
        .route(
            "/v1/custom-cards/revisions/{revision}/baked/{face}",
            get(custom_card_routes::owner_baked_face).put(custom_card_routes::put_owner_baked_face),
        )
        .route(
            "/v1/rooms/{room}/lent-decks/{deck}/face-art/{revision}",
            get(custom_card_routes::lent_deck_face_art),
        )
        .route(
            "/v1/games/{game}/custom-cards/{revision}",
            get(custom_card_routes::match_revealed_card),
        )
        .route(
            "/v1/games/{game}/custom-cards/{revision}/art/{face}",
            get(custom_card_routes::match_revealed_art),
        )
        // First-Class Cubes
        .route(
            "/v1/cubes",
            get(cube_routes::list).post(cube_routes::create),
        )
        .route("/v1/cubes/import/link", post(cube_routes::resolve_link))
        .route(
            "/v1/cubes/import-cubecobra",
            post(cube_routes::import_cubecobra),
        )
        .route(
            "/v1/cubes/{cube}",
            get(cube_routes::detail).delete(cube_routes::archive),
        )
        .route(
            "/v1/cubes/{cube}/revisions",
            post(cube_routes::save_revision),
        )
        .route("/v1/cubes/{cube}/duplicate", post(cube_routes::duplicate))
        // Unified Event & Lobby System
        .route("/v1/card-pools", post(event_routes::card_pools))
        .route(
            "/v1/events",
            get(event_routes::list).post(event_routes::create),
        )
        .route("/v1/events/{event}", get(event_routes::detail))
        .route("/v1/events/{event}/join", post(event_routes::join))
        .route("/v1/events/{event}/leave", post(event_routes::leave))
        .route("/v1/events/{event}/cancel", post(event_routes::cancel))
        .route("/v1/events/{event}/bots", post(event_routes::add_bot))
        .route(
            "/v1/events/{event}/bots/tier",
            post(event_routes::set_bot_tier),
        )
        .route("/v1/events/{event}/start", post(event_routes::start))
        .route(
            "/v1/events/{event}/visibility",
            post(event_routes::update_visibility),
        )
        .route("/v1/events/{event}/deck", post(event_routes::select_deck))
        .route(
            "/v1/events/{event}/between-rounds",
            post(event_routes::submit_tournament_deck),
        )
        .route(
            "/v1/events/{event}/phantom",
            post(event_routes::submit_phantom),
        )
        .route("/v1/events/{event}/ready", post(event_routes::set_ready))
        .route("/v1/events/{event}/kick", post(event_routes::kick))
        .route("/v1/events/{event}/team", post(event_routes::switch_team))
        .route(
            "/v1/events/{event}/emperor",
            post(event_routes::designate_emperor),
        )
        .route(
            "/v1/events/{event}/lent-decks",
            post(event_routes::set_lent_decks),
        )
        .route(
            "/v1/events/{event}/messages",
            post(event_routes::send_message),
        )
        .route(
            "/v1/events/{event}/drop",
            post(event_routes::drop_participant),
        )
        .route("/v1/me/active-session", get(event_routes::active_session))
        .route(
            "/v1/me/system-announcements",
            get(event_routes::system_announcements),
        )
        .route(
            "/v1/social/event-invitations",
            post(event_routes::table_invitation),
        )
        .route(
            "/v1/social/event-invitations/{friend}",
            get(event_routes::friend_event_invitations),
        )
        .route(
            "/v1/billing/portal",
            post(ui_surface_routes::billing_portal),
        )
        .route(
            "/v1/league/leaderboard",
            get(ui_surface_routes::league_leaderboard),
        )
        .route(
            "/v1/players/{player}/summary",
            get(ui_surface_routes::player_public_summary),
        )
        .route(
            "/v1/trades/sessions",
            get(ui_surface_routes::trade_sessions_list)
                .post(ui_surface_routes::trade_session_create),
        )
        .route(
            "/v1/trades/sessions/{session}",
            get(ui_surface_routes::trade_session_detail),
        )
        .route(
            "/v1/trades/sessions/{session}/offer",
            patch(ui_surface_routes::trade_session_offer),
        )
        .route(
            "/v1/trades/sessions/{session}/ready",
            post(ui_surface_routes::trade_session_ready),
        )
        .route(
            "/v1/trades/sessions/{session}/confirm",
            post(ui_surface_routes::trade_session_confirm),
        )
        .route(
            "/v1/trades/sessions/{session}/cancel",
            post(ui_surface_routes::trade_session_cancel),
        )
        .route(
            "/v1/predictions/markets/{market}/bet",
            post(ui_surface_routes::prediction_bet),
        )
        .route(
            "/v1/bug-reports",
            post(bug_report_routes::create_bug_report)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024)),
        )
        .route("/v1/reports", post(moderation_routes::submit_report))
        .route(
            "/v1/account/restrictions",
            get(moderation_routes::my_restrictions),
        )
        .route(
            "/v1/account/restrictions/{restriction}/appeal",
            post(moderation_routes::submit_appeal),
        )
        .route("/v1/moderation/me", get(moderation_routes::moderator_me))
        .route(
            "/v1/moderation/reports",
            get(moderation_routes::list_reports),
        )
        .route(
            "/v1/moderation/reports/{report}",
            get(moderation_routes::case_detail),
        )
        .route(
            "/v1/moderation/reports/{report}/assign",
            post(moderation_routes::assign_case),
        )
        .route(
            "/v1/moderation/reports/{report}/notes",
            post(moderation_routes::add_note),
        )
        .route(
            "/v1/moderation/reports/{report}/resolve",
            post(moderation_routes::resolve_case),
        )
        .route(
            "/v1/moderation/restrictions/{restriction}/lift",
            post(moderation_routes::lift_restriction),
        )
        .route(
            "/v1/moderation/appeals",
            get(moderation_routes::list_appeals),
        )
        .route(
            "/v1/moderation/appeals/{appeal}/decide",
            post(moderation_routes::decide_appeal),
        )
        .route("/v1/moderation/audit", get(moderation_routes::audit_log))
        .route("/v1/rooms/{room}/game", get(ui_surface_routes::room_game))
        .route(
            "/v1/rooms/{room}/detail",
            get(ui_surface_routes::room_enriched),
        )
        // Phase 6 feature systems: sealed stills, supply shop, commander brackets,
        // entropy reveal, limited/swiss enrollment, delayed spectator window,
        // partial-lot fills & buy orders.
        .route(
            "/v1/sealed/stills/{still_key}",
            get(feature_routes::sealed_product_still_get)
                .put(feature_routes::sealed_product_still_put),
        )
        .route("/v1/supply/shop", get(feature_routes::set_supply_shop))
        .route(
            "/v1/supply/shop/quote",
            get(feature_routes::sealed_product_quote),
        )
        .route(
            "/v1/supply/shop/buy/disposition",
            post(feature_routes::sealed_purchase_receipt),
        )
        .route(
            "/v1/supply/shop/buy",
            post(feature_routes::buy_sealed_product),
        )
        .route(
            "/v1/decks/revisions/{revision}/bracket",
            get(feature_routes::deck_bracket_badge),
        )
        .route(
            "/v1/games/{game}/entropy/reveal",
            get(feature_routes::game_entropy_reveal),
        )
        .route(
            "/v1/events/limited/{event}/enroll",
            post(feature_routes::enroll_limited_event),
        )
        .route(
            "/v1/events/swiss/{tournament}/register",
            post(feature_routes::register_swiss_tournament),
        )
        .route(
            "/v1/matches/{match}/spectator-window",
            get(feature_routes::spectator_stream_window),
        )
        .route(
            "/v1/market/listings/{listing}/buy-partial",
            post(feature_routes::buy_listing_partial),
        )
        .route(
            "/v1/market/listings/{listing}/buy-partial/disposition",
            post(feature_routes::partial_purchase_receipt),
        )
        .route(
            "/v1/market/buy-orders",
            get(feature_routes::list_buy_orders).post(feature_routes::place_buy_order),
        )
        .route(
            "/v1/market/buy-orders/{order}/cancel",
            post(feature_routes::cancel_buy_order),
        )
        .route(
            "/v1/market/buy-orders/{order}/fill",
            post(feature_routes::fill_buy_order),
        )
        .route(
            "/v1/league/milestones",
            get(feature_routes::read_league_milestones),
        )
        .route(
            "/v1/league/milestones/start",
            post(feature_routes::start_milestone_questline),
        )
        .route(
            "/v1/league/milestones/{milestone}/abandon",
            post(feature_routes::abandon_milestone_questline),
        )
        .route("/v1/webhooks/stripe", post(stripe_webhook))
        .route(
            "/v1/webhooks/kofi",
            post(kofi_routes::webhook).layer(axum::extract::DefaultBodyLimit::max(65_536)),
        )
        .route("/v1/webhooks/patreon", post(patreon_routes::webhook))
        .route("/v1/internal/reconcile", post(reconcile_routes::reconcile))
        .route(
            "/v1/internal/ops-health",
            post(reconcile_routes::ops_health),
        )
        .route(
            "/v1/internal/crucible/releases",
            get(reconcile_routes::list_crucible_releases)
                .post(reconcile_routes::upsert_crucible_release),
        )
        .route(
            "/v1/internal/crucible/releases/{release_key}",
            axum::routing::delete(reconcile_routes::cancel_crucible_release),
        )
        .fallback(|| async { fail(StatusCode::NOT_FOUND, "route", "not_found") })
        .method_not_allowed_fallback(|| async {
            fail(StatusCode::METHOD_NOT_ALLOWED, "method", "not_allowed")
        })
        .layer(axum::middleware::from_fn({
            let read_cache = Arc::new(state.read_cache.clone());
            let limiter = RateLimiter::from_env();
            let fly_router = fly_replay::FlyGameRouter::from_env();
            let min_play_version = state.config.min_play_version;
            let issuer = state.config.issuer.clone();
            move |request: Request, next: axum::middleware::Next| {
                let read_cache = read_cache.clone();
                let limiter = limiter.clone();
                let fly_router = fly_router.clone();
                let issuer = issuer.clone();
                async move {
                    let method = request.method().clone();
                    let path = request.uri().path().to_owned();
                    let accepts_gzip = request_accepts_gzip(request.headers());
                    // Transparent multi-machine sticky routing for RAM-authoritative games.
                    // Fly's edge proxy intercepts `Fly-Replay: instance=<id>` and replays the
                    // original HTTP/SSE request to the owning VM before the client sees a response.
                    if let Some(ref router) = fly_router
                        && request.headers().get("fly-replay-src").is_none()
                        && let Some(target_instance) = router.replay_target_for_path(&path)
                        && let Ok(hdr_val) =
                            HeaderValue::from_str(&format!("instance={target_instance}"))
                    {
                        let mut replay = StatusCode::OK.into_response();
                        replay
                            .headers_mut()
                            .insert(header::HeaderName::from_static("fly-replay"), hdr_val);
                        return replay;
                    }
                    let is_public_format_manifest =
                        method == Method::GET && path == "/v1/formats/crucible";
                    let is_public_custom_format =
                        method == Method::GET && path.starts_with("/v1/formats/custom/");
                    let is_private =
                        path != "/health" && !is_public_format_manifest && !is_public_custom_format;
                    let started = Instant::now();
                    if path != "/health"
                        && let Some(ip) = client_ip_key(&request, limiter.proxy_trust)
                    {
                        let tier = if is_public_format_manifest {
                            RateLimitTier::PublicFormatManifest
                        } else if is_public_custom_format || path == "/v1/account/deletion/observe"
                        {
                            RateLimitTier::UnauthSensitive
                        } else {
                            RateLimitTier::General
                        };
                        // Key authenticated General requests per account so multiple
                        // players behind a shared NAT/LAN/localhost IP do not starve
                        // each other, while still enforcing a shared-IP ceiling to
                        // prevent forged-token floods. Unauth tiers stay strictly per-IP.
                        let allowed = if tier == RateLimitTier::General
                            && let Ok(token) = bearer(request.headers())
                            && let Some(sub) = crate::actor::rate_limit_subject(&token, &issuer)
                        {
                            let account_key = format!("sub:{sub}");
                            let shared_ip_key = format!("ip-auth:{ip}");
                            limiter.allow(&account_key, tier)
                                && limiter.allow_with_capacity(
                                    &shared_ip_key,
                                    tier,
                                    limiter.general_per_min * 10.0,
                                )
                        } else {
                            limiter.allow(&ip, tier)
                        };
                        if !allowed {
                            tracing::warn!(
                                http.method = %method,
                                http.path = %path,
                                http.status = 429_u16,
                                "request rate limited"
                            );
                            let mut limited = command_routes::private(fail(
                                StatusCode::TOO_MANY_REQUESTS,
                                "rate",
                                "limited",
                            ));
                            if tier == RateLimitTier::PublicFormatManifest {
                                limited
                                    .headers_mut()
                                    .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
                            }
                            apply_security_headers(limited.headers_mut());
                            return limited;
                        }
                    }
                    let authorization = request.headers().get(header::AUTHORIZATION).cloned();
                    let mut response = if client_version::blocks(min_play_version, &request) {
                        client_version::reject()
                    } else {
                        next.run(request).await
                    };
                    // A caller-scoped denial also fences any older session
                    // lookup that has yet to return from the database.
                    if response.status() == StatusCode::UNAUTHORIZED
                        && response
                            .extensions()
                            .get::<SessionDenialHandled>()
                            .is_none()
                        && let Some(token) = authorization
                            .as_ref()
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.strip_prefix("Bearer "))
                    {
                        read_cache.invalidate_token(token);
                    }
                    let status = response.status().as_u16();
                    let latency_ms = started.elapsed().as_millis() as u64;
                    if path != "/health" {
                        crate::overload_monitor::record_http_outcome(
                            method.as_str(),
                            &path,
                            status,
                            latency_ms,
                        );
                    }
                    if status >= 500 {
                        tracing::warn!(
                            http.method = %method,
                            http.path = %path,
                            http.status = status,
                            latency_ms,
                            "request completed with server error"
                        );
                    } else if path != "/health" {
                        tracing::debug!(
                            http.method = %method,
                            http.path = %path,
                            http.status = status,
                            latency_ms,
                            "request completed"
                        );
                    }
                    apply_security_headers(response.headers_mut());
                    let response = if is_private
                        && !(method == Method::GET
                            && matches!(status, 200 | 304)
                            && (custom_card_routes::is_immutable_art_path(&path)
                                || path.starts_with("/v1/sealed/stills/")))
                    {
                        command_routes::private(response)
                    } else {
                        response
                    };
                    if accepts_gzip {
                        maybe_gzip_response(response).await
                    } else {
                        response
                    }
                }
            }
        }))
        .layer(cors)
        .with_state(state)
}

const MIN_GZIP_BYTES: usize = 512;

fn request_accepts_gzip(headers: &HeaderMap) -> bool {
    headers.get_all(header::ACCEPT_ENCODING).iter().any(|val| {
        val.to_str().ok().is_some_and(|raw| {
            raw.split(',').any(|item| {
                let mut parts = item.split(';');
                let coding = parts.next().map(str::trim).unwrap_or("");
                if !coding.eq_ignore_ascii_case("gzip") {
                    return false;
                }
                for param in parts {
                    if let Some((k, v)) = param.split_once('=')
                        && k.trim().eq_ignore_ascii_case("q")
                    {
                        return v.trim().parse::<f32>().map(|q| q > 0.0).unwrap_or(false);
                    }
                }
                true
            })
        })
    })
}

fn is_compressible_content_type(content_type: &str) -> bool {
    let media = content_type
        .split(';')
        .next()
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase();
    if media == "text/event-stream" {
        return false;
    }
    media == "application/json"
        || (media.starts_with("application/") && media.ends_with("+json"))
        || media.starts_with("text/")
}

async fn maybe_gzip_response(response: Response) -> Response {
    use std::io::Write as _;
    if response.headers().contains_key(header::CONTENT_ENCODING) || !response.status().is_success()
    {
        return response;
    }
    let is_compressible = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(is_compressible_content_type);
    if !is_compressible {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = to_bytes(body, 16 * 1024 * 1024).await else {
        return unavailable();
    };
    if bytes.len() < MIN_GZIP_BYTES {
        return Response::from_parts(parts, axum::body::Body::from(bytes));
    }
    let mut encoder = flate2::write::GzEncoder::new(
        Vec::with_capacity(bytes.len() / 4),
        flate2::Compression::fast(),
    );
    if encoder.write_all(&bytes).is_err() {
        return Response::from_parts(parts, axum::body::Body::from(bytes));
    }
    let Ok(compressed) = encoder.finish() else {
        return Response::from_parts(parts, axum::body::Body::from(bytes));
    };
    if compressed.len() >= bytes.len() {
        return Response::from_parts(parts, axum::body::Body::from(bytes));
    }
    parts.headers.remove(header::CONTENT_LENGTH);
    parts
        .headers
        .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    parts
        .headers
        .append(header::VARY, HeaderValue::from_static("accept-encoding"));
    Response::from_parts(parts, axum::body::Body::from(compressed))
}

fn apply_security_headers(headers: &mut HeaderMap) {
    headers
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert_with(|| HeaderValue::from_static("nosniff"));
    headers
        .entry(header::X_FRAME_OPTIONS)
        .or_insert_with(|| HeaderValue::from_static("DENY"));
    headers
        .entry(header::REFERRER_POLICY)
        .or_insert_with(|| HeaderValue::from_static("no-referrer"));
    headers
        .entry(header::STRICT_TRANSPORT_SECURITY)
        .or_insert_with(|| HeaderValue::from_static("max-age=31536000; includeSubDomains"));
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CheckoutInput {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    request_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    cosmetic_id: Uuid,
}
fn stripe_service(config: &ApiConfig) -> Result<StripeService, ActorError> {
    let stripe = config.stripe.clone().ok_or(ActorError::Unavailable)?;
    StripeService::new(
        BackendConfig::new(&config.base, &config.secret_key)
            .map_err(|_| ActorError::Configuration)?,
        stripe,
    )
    .map_err(|_| ActorError::Unavailable)
}
async fn checkout(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let bytes = match to_bytes(request.into_body(), 4096).await {
        Ok(bytes) => bytes,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: CheckoutInput = match parse_object(&bytes) {
        Ok(input) => input,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if input.request_id.is_nil() || input.cosmetic_id.is_nil() {
        return fail(StatusCode::BAD_REQUEST, "body", "invalid");
    }
    state
        .blocking(move |config| {
            let actor = match config.actor().and_then(|client| client.resolve(&token)) {
                Ok(actor) => actor,
                Err(e) => return actor_error(e),
            };
            if actor.account().is_none() {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            let service = match stripe_service(config) {
                Ok(service) => service,
                Err(_) => return unavailable(),
            };
            match service.reserve(&actor, input.request_id, input.cosmetic_id) {
                Ok(ApiResponse::Success { data }) if !data.resource_id.is_nil() => {
                    (StatusCode::ACCEPTED, Json(ApiResponse::Success { data })).into_response()
                }
                Ok(ApiResponse::Fail { data })
                    if data.len() == 4
                        && data.get("request").map(String::as_str)
                            == Some("terminal_rejection")
                        && data.get("requestId") == Some(&input.request_id.to_string())
                        && data.get("cosmeticId") == Some(&input.cosmetic_id.to_string())
                        && matches!(
                            data.get("reason").map(String::as_str),
                            Some("cosmetic_unavailable" | "account_unavailable")
                        ) =>
                {
                    (
                        StatusCode::CONFLICT,
                        Json(ApiResponse::<crate::commands::CommandAck>::Fail { data }),
                    )
                        .into_response()
                }
                Ok(ApiResponse::Fail { data }) if data.len() == 1 => {
                    match data.iter().next().map(|(k, v)| (k.as_str(), v.as_str())) {
                        Some(("session", "unauthorized")) => {
                            fail(StatusCode::UNAUTHORIZED, "session", "unauthorized")
                        }
                        Some((field @ ("account" | "cosmetic"), "unavailable")) => {
                            fail(StatusCode::CONFLICT, field, "unavailable")
                        }
                        Some(("request", "conflict")) => {
                            fail(StatusCode::CONFLICT, "request", "conflict")
                        }
                        _ => unavailable(),
                    }
                }
                _ => unavailable(),
            }
        })
        .await
}
async fn purchase(
    State(state): State<ApiState>,
    raw: IdentifierPath,
    request: Request,
) -> Response {
    let id = match identifier(raw) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "purchase", "invalid"),
    };
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(token) => token,
        Err(e) => return actor_error(e),
    };
    state
        .blocking(move |config| {
            match config
                .actor()
                .and_then(|client| client.purchase(&token, id))
            {
                Ok(ApiResponse::Success { data }) => success(data),
                Ok(ApiResponse::Fail { .. }) => {
                    fail(StatusCode::NOT_FOUND, "purchase", "unavailable")
                }
                Ok(_) => unavailable(),
                Err(e) => actor_error(e),
            }
        })
        .await
}
async fn stripe_webhook(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let mut headers = request.headers().get_all("stripe-signature").iter();
    let signature = headers
        .next()
        .and_then(|h| h.to_str().ok())
        .map(str::to_owned);
    if signature.is_none() || headers.next().is_some() {
        return fail(StatusCode::BAD_REQUEST, "signature", "invalid");
    }
    let body = match to_bytes(request.into_body(), MAX_WEBHOOK_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    state
        .blocking(move |config| {
            let Some(settings) = &config.stripe else {
                return unavailable();
            };
            let verifier = match StripeWebhookVerifier::new(
                settings.webhook_secret.clone(),
                crate::stripe::client::API_VERSION.into(),
                settings.live,
            ) {
                Ok(v) => v,
                Err(_) => return unavailable(),
            };
            let notice = match verifier.verify(
                &body,
                signature.as_deref().unwrap_or(""),
                chrono::Utc::now().timestamp(),
            ) {
                Ok(n) => n,
                Err(_) => return fail(StatusCode::BAD_REQUEST, "signature", "invalid"),
            };
            match stripe_service(config).and_then(|s| {
                s.ingest(&notice, &body)
                    .map_err(|_| ActorError::Unavailable)
            }) {
                Ok(()) => success(json!({"received":true})),
                Err(_) => unavailable(),
            }
        })
        .await
}
fn projection<T: Serialize>(result: Result<ApiResponse<T>, ActorError>) -> Response {
    match result {
        Ok(ApiResponse::Success { data }) => success(data),
        Ok(ApiResponse::Fail { .. }) => fail(StatusCode::CONFLICT, "account", "unavailable"),
        Ok(ApiResponse::Error { .. }) => unavailable(),
        Err(error) => actor_error(error),
    }
}
fn success(data: impl Serialize) -> Response {
    Json(ApiResponse::Success { data }).into_response()
}
fn fail(status: StatusCode, field: &str, reason: &str) -> Response {
    (
        status,
        Json(ApiResponse::<Value>::Fail {
            data: BTreeMap::from([(field.into(), reason.into())]),
        }),
    )
        .into_response()
}
fn unavailable() -> Response {
    tracing::warn!(code = "unavailable", "application_api service unavailable");
    unavailable_response()
}
fn unavailable_response() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(ApiResponse::<Value>::Error {
            message: "Application service is temporarily unavailable".into(),
            code: "unavailable".into(),
        }),
    )
        .into_response()
}
// A canonical check already fenced older snapshots before waking its
// subscribers. Repeating the invalidation in middleware would also discard
// independent checks dispatched since then. This marker stays in-process.
#[derive(Clone, Copy)]
struct SessionDenialHandled;

fn session_error(error: ActorError) -> Response {
    let mut response = actor_error(error);
    if response.status() == StatusCode::UNAUTHORIZED {
        response.extensions_mut().insert(SessionDenialHandled);
    }
    response
}

fn actor_error(error: ActorError) -> Response {
    match error {
        ActorError::Unauthorized => fail(StatusCode::UNAUTHORIZED, "session", "unauthorized"),
        _ => unavailable(),
    }
}
fn bearer(headers: &HeaderMap) -> Result<String, ActorError> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let value = values.next().and_then(|v| v.to_str().ok());
    if values.next().is_some() {
        return Err(ActorError::Unauthorized);
    }
    value
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| {
            !v.is_empty() && v.len() <= 16 * 1024 && !v.bytes().any(|b| b.is_ascii_whitespace())
        })
        .map(str::to_owned)
        .ok_or(ActorError::Unauthorized)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionOutput {
    state: ActorState,
    method: SignInMethod,
    subject_id: Uuid,
    session_id: Uuid,
    account_id: Option<Uuid>,
}
impl From<RequestActor> for SessionOutput {
    fn from(actor: RequestActor) -> Self {
        Self {
            state: actor.state(),
            method: actor.method(),
            subject_id: actor.subject(),
            session_id: actor.session(),
            account_id: actor.account(),
        }
    }
}
async fn session(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    match state.resolve_session(token).await {
        Ok(actor) => success(SessionOutput::from(actor)),
        Err(error) => session_error(error),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    username: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RegistrationOutput {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    account_id: Uuid,
}
async fn register(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    if !is_json_content_type(request.headers()) {
        return fail(StatusCode::BAD_REQUEST, "body", "json_required");
    }
    let body = match to_bytes(request.into_body(), 4096).await {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid_or_too_large"),
    };
    let input: Registration = match parse_object(&body) {
        Ok(v) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "body", "invalid"),
    };
    if !input
        .username
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || !(3..=24).contains(&input.username.chars().count())
        || input.username.trim() != input.username
    {
        return fail(StatusCode::BAD_REQUEST, "username", "invalid");
    }
    let cache = state.read_cache.clone();
    state
        .blocking(move |config| {
            let actor = match config
                .actor_uncached()
                .and_then(|client| client.resolve(&token))
            {
                Ok(v) => v,
                Err(e) => return actor_error(e),
            };
            if actor.state() == ActorState::DeletionPending {
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            match crate::username_moderation::moderate_username(
                &input.username,
                config.moderation.as_ref(),
                config
                    .moderation_alerts
                    .then(|| config.backend_config().ok())
                    .flatten(),
            ) {
                crate::username_moderation::UsernameModerationVerdict::Allowed => {}
                crate::username_moderation::UsernameModerationVerdict::Rejected(_) => {
                    return fail(StatusCode::BAD_REQUEST, "username", "inappropriate");
                }
                crate::username_moderation::UsernameModerationVerdict::Unavailable => {
                    return unavailable();
                }
            }
            let client = BackendConfig::new(&config.base, &config.secret_key).and_then(|config| {
                BackendClient::new(config, "spellwake-application-api", Duration::from_secs(60))
            });
            let result = client.and_then(|client| {
                client.rpc::<crate::provider_json::ObjectResponse<RegistrationOutput>>("register_account_command", &json!({
            "p_subject":actor.subject(),"p_session":actor.session(),"p_username":input.username,
            "p_back":config.defaults[0],"p_sleeve":config.defaults[1],"p_dice":config.defaults[2],
        })).map(|response| response.0)
            });
            match result {
                Ok(ApiResponse::Success { data })
                    if !data.account_id.is_nil()
                        && actor.account().is_none_or(|id| id == data.account_id) =>
                {
                    cache.invalidate_token(&token);
                    EventChange::Player(data.account_id).publish();
                    success(data)
                }
                Ok(ApiResponse::Fail { data }) if data.len() == 1 => {
                    match data.iter().next().map(|(k, v)| (k.as_str(), v.as_str())) {
                        Some(("session", "unauthorized")) => {
                            fail(StatusCode::UNAUTHORIZED, "session", "unauthorized")
                        }
                        Some((field @ ("username" | "account"), "unavailable")) => {
                            fail(StatusCode::CONFLICT, field, "unavailable")
                        }
                        Some(("email", "unavailable")) => {
                            fail(StatusCode::CONFLICT, "email", "unavailable")
                        }
                        Some(("email", "disposable")) => {
                            fail(StatusCode::BAD_REQUEST, "email", "disposable")
                        }
                        _ => unavailable(),
                    }
                }
                _ => unavailable(),
            }
        })
        .await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageQuery {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    after: Option<Uuid>,
    limit: Option<usize>,
}
async fn inventory(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(v) => v,
        Err(e) => return actor_error(e),
    };
    let query = match Query::<PageQuery>::try_from_uri(request.uri()) {
        Ok(Query(v)) => v,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) || query.after.is_some_and(|v| v.is_nil()) {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .owner_read(
            token,
            crate::actor::OwnerRead::Page {
                kind: crate::actor::OwnerPage::Inventory,
                after: query.after,
                limit,
            },
        )
        .await
}

async fn account(State(state): State<ApiState>, request: Request) -> Response {
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "query", "unsupported");
    }
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    state
        .owner_read(token, crate::actor::OwnerRead::Account)
        .await
}
async fn deck_library(State(state): State<ApiState>, request: Request) -> Response {
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    let query = match Query::<PageQuery>::try_from_uri(request.uri()) {
        Ok(Query(value)) => value,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) || query.after.is_some_and(|id| id.is_nil()) {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    state
        .owner_read(
            token,
            crate::actor::OwnerRead::Decks {
                after: query.after,
                limit,
            },
        )
        .await
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;

async fn cosmetic_catalogue(State(state): State<ApiState>, request: Request) -> Response {
    store_page(state, request, false).await
}
async fn purchases(State(state): State<ApiState>, request: Request) -> Response {
    store_page(state, request, true).await
}
async fn store_page(state: ApiState, request: Request, is_purchase: bool) -> Response {
    let token = match bearer(request.headers()) {
        Ok(value) => value,
        Err(error) => return actor_error(error),
    };
    let query = match Query::<PageQuery>::try_from_uri(request.uri()) {
        Ok(Query(value)) => value,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "query", "invalid"),
    };
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) || query.after.is_some_and(|id| id.is_nil()) {
        return fail(StatusCode::BAD_REQUEST, "query", "invalid");
    }
    if !is_purchase {
        return state
            .owner_read(
                token,
                crate::actor::OwnerRead::Page {
                    kind: crate::actor::OwnerPage::Cosmetics,
                    after: query.after,
                    limit,
                },
            )
            .await;
    }
    state
        .blocking(move |config| {
            match config
                .actor()
                .and_then(|actor| actor.purchases(&token, query.after, limit))
            {
                Ok(ApiResponse::Success { data }) => success(data),
                Err(error) => actor_error(error),
                _ => unavailable(),
            }
        })
        .await
}

/// A singleton media type avoids silently selecting one of conflicting declarations.
/// The caller retains its existing media-type/parameter acceptance policy.
fn single_content_type(headers: &HeaderMap) -> Option<&HeaderValue> {
    let mut values = headers.get_all(header::CONTENT_TYPE).iter();
    let value = values.next()?;
    if values.next().is_some() {
        None
    } else {
        Some(value)
    }
}

/// Accept a singleton `application/json` media type with optional RFC 9110 parameters
/// (such as `; charset=utf-8`), while rejecting duplicate or ambiguous headers.
pub(super) fn is_json_content_type(headers: &HeaderMap) -> bool {
    let Some(raw) = single_content_type(headers).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let mut parts = raw.split(';');
    let Some(media_type) = parts.next() else {
        return false;
    };
    if !media_type.trim().eq_ignore_ascii_case("application/json") {
        return false;
    }
    // Reject comma-separated multi-type headers like `application/json, text/plain`
    // and malformed parameters lacking `key=value`.
    for param in parts {
        let trimmed = param.trim();
        if trimmed.is_empty() || trimmed.contains(',') || !trimmed.contains('=') {
            return false;
        }
    }
    true
}

/// Qualification-only observer of the real router/body resources, not a proof factory.
#[cfg(test)]
pub(crate) struct NativeStreamProbe {
    router: Router,
    state: ApiState,
}
#[cfg(test)]
impl NativeStreamProbe {
    /// Pure serializer control only: an unguarded candidate confers no caller,
    /// native-source or delivery proof and is never mounted as an endpoint.
    pub(crate) fn bounded_candidate(data: impl serde::Serialize) -> Response {
        native_delivery_routes::bounded_success(data)
    }
    pub(crate) fn new(config: ApiConfig) -> Self {
        let state = ApiState::new(config);
        Self {
            router: router_with_state(state.clone()),
            state,
        }
    }
    pub(crate) fn available(&self) -> (usize, usize) {
        (
            self.state.stream_permits.available_permits(),
            self.state.permits.available_permits(),
        )
    }
    pub(crate) async fn request(&self, request: Request) -> Response {
        use tower::ServiceExt;
        self.router.clone().oneshot(request).await.unwrap()
    }
}

#[cfg(test)]
mod compression_tests {
    use super::*;
    use std::io::Read as _;

    #[test]
    fn accept_encoding_parsing_respects_case_and_q_values() {
        let mut h = HeaderMap::new();
        assert!(!request_accepts_gzip(&h));

        h.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("br, GZIP"),
        );
        assert!(request_accepts_gzip(&h));

        h.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("gzip;q=0, br"),
        );
        assert!(!request_accepts_gzip(&h));

        h.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("gzip;q=0.5"),
        );
        assert!(request_accepts_gzip(&h));
    }

    #[test]
    fn compressible_content_types_include_vendor_json_and_exclude_sse() {
        assert!(is_compressible_content_type("application/json"));
        assert!(is_compressible_content_type(
            "application/json; charset=utf-8"
        ));
        assert!(is_compressible_content_type(
            "application/vnd.spellwake.command-view+json"
        ));
        assert!(is_compressible_content_type("text/plain; charset=utf-8"));
        assert!(!is_compressible_content_type("text/event-stream"));
        assert!(!is_compressible_content_type(
            "text/event-stream; charset=utf-8"
        ));
        assert!(!is_compressible_content_type("image/webp"));
    }

    #[tokio::test]
    async fn maybe_gzip_response_compresses_vendor_json_and_skips_sse() {
        let payload = format!(
            r#"{{"status":"success","data":{{"blob":"{}"}}}}"#,
            "a".repeat(800)
        );
        let mut vendor_resp = Response::new(axum::body::Body::from(payload.clone()));
        vendor_resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/vnd.spellwake.command-view+json"),
        );
        let compressed = maybe_gzip_response(vendor_resp).await;
        assert_eq!(
            compressed.headers().get(header::CONTENT_ENCODING),
            Some(&HeaderValue::from_static("gzip"))
        );
        let body = to_bytes(compressed.into_body(), 1024 * 1024).await.unwrap();
        assert!(body.len() < payload.len());
        let mut decoder = flate2::read::GzDecoder::new(&body[..]);
        let mut roundtrip = String::new();
        decoder.read_to_string(&mut roundtrip).unwrap();
        assert_eq!(roundtrip, payload);

        let mut sse_resp = Response::new(axum::body::Body::from(payload));
        sse_resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream"),
        );
        let untouched = maybe_gzip_response(sse_resp).await;
        assert!(untouched.headers().get(header::CONTENT_ENCODING).is_none());
    }
}
