//! Request identity established by the original bearer and canonical database authority.
//! Blocking clients must be constructed, used and dropped inside `spawn_blocking`
//! when called from an asynchronous runtime. No local JWT parse authenticates a caller.
use crate::{
    ApiResponse,
    http_transport::{
        HttpTransport, Origin, bounded_body, read_json_body, read_json_body_bounded, sensitive_key,
    },
    inventory::InventoryPage,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{StatusCode, header::HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    num::NonZeroUsize,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

const MAX_BEARER: usize = 16 * 1024;
const VERIFIED_ACTOR_CACHE_CAPACITY: usize = 65_536;
const VERIFIED_ACTOR_CACHE_TTL: Duration = Duration::from_secs(300);

type VerifiedActorEntries = Arc<Mutex<lru::LruCache<[u8; 32], (Instant, RequestActor)>>>;

/// Process-wide bounded cache of recently verified active `RequestActor` values,
/// keyed by SHA-256 of the raw bearer token. Entries are strictly bounded by both
/// `VERIFIED_ACTOR_CACHE_TTL` and the verified JWT `exp` claim, and invalidated
/// immediately on account registration or deletion transitions.
#[derive(Clone)]
pub(crate) struct VerifiedActorCache {
    entries: VerifiedActorEntries,
}

impl VerifiedActorCache {
    pub(crate) fn new() -> Self {
        let cap = NonZeroUsize::new(VERIFIED_ACTOR_CACHE_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        Self {
            entries: Arc::new(Mutex::new(lru::LruCache::new(cap))),
        }
    }

    pub(crate) fn get(&self, bearer: &str) -> Option<RequestActor> {
        let digest: [u8; 32] = Sha256::digest(bearer.as_bytes()).into();
        let now = Instant::now();
        let mut guard = self.entries.lock().ok()?;
        if let Some((expires_at, actor)) = guard.get(&digest) {
            if *expires_at > now && actor.ensure_unexpired().is_ok() {
                return Some(actor.clone());
            }
            guard.pop(&digest);
        }
        None
    }

    pub(crate) fn put(&self, bearer: &str, actor: &RequestActor) {
        if actor.account().is_none()
            || actor.state() != ActorState::Active
            || actor.ensure_unexpired().is_err()
        {
            return;
        }
        let digest: [u8; 32] = Sha256::digest(bearer.as_bytes()).into();
        // Spread expirations across 240s..360s (strictly capped by JWT `exp`) to avoid
        // synchronized thundering-herd `read_current_session` refreshes under high CCU.
        let jitter_secs = (u64::from(digest[0]) * 120) / 256;
        let target_ttl = Duration::from_secs(
            VERIFIED_ACTOR_CACHE_TTL
                .as_secs()
                .saturating_sub(60)
                .saturating_add(jitter_secs),
        );
        let ttl = actor.remaining_ttl().min(target_ttl);
        if ttl.is_zero() {
            return;
        }
        if let Ok(mut guard) = self.entries.lock() {
            guard.put(digest, (Instant::now() + ttl, actor.clone()));
        }
    }

    pub(crate) fn invalidate(&self, bearer: &str) {
        let digest: [u8; 32] = Sha256::digest(bearer.as_bytes()).into();
        if let Ok(mut guard) = self.entries.lock() {
            guard.pop(&digest);
        }
    }
}

/// Every caller read projects an object. Lists inside those projections have their own decoders.
fn read_object_response<T: serde::de::DeserializeOwned>(
    response: reqwest::blocking::Response,
) -> Result<ApiResponse<T>, ActorError> {
    read_json_body::<crate::provider_json::ObjectResponse<T>>(response)
        .map(|response| response.0)
        .map_err(ActorError::caused)
}

/// Domain-bounded variant for large authenticated object projections (e.g. full supply shop catalog).
fn read_object_response_bounded<T: serde::de::DeserializeOwned>(
    response: reqwest::blocking::Response,
    maximum_bytes: u64,
) -> Result<ApiResponse<T>, ActorError> {
    read_json_body_bounded::<crate::provider_json::ObjectResponse<T>>(response, maximum_bytes)
        .map(|response| response.0)
        .map_err(ActorError::caused)
}

/// Only retain the HTTP status and a known cancellation signal from PostgREST.
#[derive(Debug)]
pub(crate) struct RpcHttpFailure {
    pub(crate) status: u16,
    pub(crate) query_canceled: bool,
}

impl fmt::Display for RpcHttpFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RPC failed with status {}", self.status)
    }
}

impl std::error::Error for RpcHttpFailure {}

/// Root formatting is safe; retained diagnostic sources must never be logged recursively.
#[derive(Clone)]
pub enum ActorError {
    Configuration,
    Unauthorized,
    Unavailable,
    /// The source is retained for trusted debugging; never recursively log it.
    UnavailableCause {
        source: Arc<dyn std::error::Error + Send + Sync>,
    },
}
impl ActorError {
    fn caused(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::UnavailableCause {
            source: Arc::new(source),
        }
    }
    fn kind(&self) -> u8 {
        match self {
            Self::Configuration => 0,
            Self::Unauthorized => 1,
            Self::Unavailable | Self::UnavailableCause { .. } => 2,
        }
    }
}
// Compare safe failure classifications, never the diagnostic source's identity or text.
impl PartialEq for ActorError {
    fn eq(&self, other: &Self) -> bool {
        self.kind() == other.kind()
    }
}
impl Eq for ActorError {}
impl fmt::Debug for ActorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl fmt::Display for ActorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Configuration => "request authentication configuration is invalid",
            Self::Unauthorized => "a valid sign-in session is required",
            Self::Unavailable | Self::UnavailableCause { .. } => {
                "request authentication is temporarily unavailable"
            }
        })
    }
}
impl std::error::Error for ActorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UnavailableCause { source } => Some(source.as_ref()),
            _ => None,
        }
    }
}

/// The one method family bound to this Spellwake account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[serde(try_from = "String")]
pub enum SignInMethod {
    Google,
    Apple,
    Discord,
    EmailCode,
}
impl TryFrom<String> for SignInMethod {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "google" => Ok(Self::Google),
            "apple" => Ok(Self::Apple),
            "discord" => Ok(Self::Discord),
            "email_code" => Ok(Self::EmailCode),
            _ => Err("invalid string enum value"),
        }
    }
}

/// Identity is readable while deletion waits; writers still enforce lifecycle rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[serde(try_from = "String")]
pub enum ActorState {
    NeedsRegistration,
    Active,
    DeletionPending,
}
impl TryFrom<String> for ActorState {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "needs_registration" => Ok(Self::NeedsRegistration),
            "active" => Ok(Self::Active),
            "deletion_pending" => Ok(Self::DeletionPending),
            _ => Err("invalid string enum value"),
        }
    }
}

/// Canonical identity snapshot. Not a durable permission to make a later mutation.
/// No Debug or serialization implementation exposes identity through diagnostics.
#[derive(Clone)]
pub struct RequestActor {
    subject: Uuid,
    session: Uuid,
    method: SignInMethod,
    state: ActorState,
    account: Option<Uuid>,
    verified_bearer_expiry: u64,
    // Only used with a freshly dispatched authority check. None is caller-only.
    pub(crate) public_formats: Option<Arc<[String]>>,
}
impl RequestActor {
    /// Distinguish a refreshed bearer from an earlier queued access check.
    /// This key never authorizes work and carries no credential.
    pub(crate) fn retention_key(&self) -> (u128, u64) {
        (self.session.as_u128(), self.verified_bearer_expiry)
    }
    /// Observe an already authenticated original deadline in owned fixture tests.
    /// This cannot construct or extend a caller proof and is absent in production.
    #[cfg(test)]
    pub(crate) fn test_verified_bearer_expiry(&self) -> u64 {
        self.verified_bearer_expiry
    }
    /// Construct a fixture `RequestActor` strictly for unit tests of in-process caches.
    #[cfg(test)]
    pub(crate) fn for_test(account: Option<Uuid>, verified_bearer_expiry: u64) -> Self {
        Self {
            subject: Uuid::new_v4(),
            session: Uuid::new_v4(),
            method: SignInMethod::EmailCode,
            state: if account.is_some() {
                ActorState::Active
            } else {
                ActorState::NeedsRegistration
            },
            account,
            verified_bearer_expiry,
            public_formats: None,
        }
    }
    /// Check the original verified bearer's deadline immediately before publication.
    /// This is only an additional refusal guard, never authentication or a revocation check.
    /// # Errors
    /// Returns Unauthorized at/after expiry or Unavailable if the system clock is invalid.
    pub(crate) fn ensure_unexpired(&self) -> Result<(), ActorError> {
        ensure_bearer_deadline(self.verified_bearer_expiry)
    }
    /// Remaining wall-clock seconds before the verified bearer expires.
    pub(crate) fn remaining_ttl(&self) -> Duration {
        let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            return Duration::ZERO;
        };
        Duration::from_secs(self.verified_bearer_expiry.saturating_sub(now.as_secs()))
    }
    /// Compare canonical identity after fresh original-bearer authentication.
    /// Lifecycle remains separately enforced by the actual operation's SQL access check.
    pub(crate) fn same_identity(&self, other: &Self) -> bool {
        (self.subject, self.session, self.method, self.account)
            == (other.subject, other.session, other.method, other.account)
    }
    pub fn subject(&self) -> Uuid {
        self.subject
    }
    pub fn session(&self) -> Uuid {
        self.session
    }
    pub fn method(&self) -> SignInMethod {
        self.method
    }
    pub fn state(&self) -> ActorState {
        self.state
    }
    pub fn account(&self) -> Option<Uuid> {
        self.account
    }
}

/// Public gateway configuration cannot accept a trusted worker secret.
pub struct ActorConfig {
    origin: Origin,
    key: HeaderValue,
    issuer: String,
    timeout: Duration,
}
impl ActorConfig {
    pub fn new(base: &str, publishable_key: &str, issuer: &str) -> Result<Self, ActorError> {
        Self::with_timeout(base, publishable_key, issuer, Duration::from_secs(10))
    }
    pub fn with_timeout(
        base: &str,
        publishable_key: &str,
        issuer: &str,
        timeout: Duration,
    ) -> Result<Self, ActorError> {
        let issuer_url = reqwest::Url::parse(issuer).map_err(|_| ActorError::Configuration)?;
        let issuer_origin = issuer_url.origin().ascii_serialization();
        Origin::new(&issuer_origin).map_err(|_| ActorError::Configuration)?;
        if !issuer_url.username().is_empty()
            || issuer_url.password().is_some()
            || issuer_url.query().is_some()
            || issuer_url.fragment().is_some()
            || issuer.len() > 2048
            || timeout.is_zero()
            || timeout > Duration::from_secs(60)
        {
            return Err(ActorError::Configuration);
        }
        Ok(Self {
            origin: Origin::new(base).map_err(|_| ActorError::Configuration)?,
            key: sensitive_key(publishable_key, "sb_publishable_")
                .map_err(|_| ActorError::Configuration)?,
            issuer: issuer.into(),
            timeout,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum OwnerRead {
    Account,
    Decks {
        after: Option<Uuid>,
        limit: usize,
    },
    Page {
        kind: OwnerPage,
        after: Option<Uuid>,
        limit: usize,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum OwnerPage {
    Inventory,
    Cosmetics,
    Quests,
    Ranks {
        format: Option<Uuid>,
        season: Option<Uuid>,
    },
}

#[derive(Clone)]
pub(crate) struct LobbyProjection {
    pub actor: RequestActor,
    pub version: String,
    pub shared: bool,
    pub projection: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectionVersion {
    #[serde(deserialize_with = "crate::provider_json::object")]
    session: SessionWire,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionedProjection<T> {
    #[serde(deserialize_with = "crate::provider_json::object")]
    session: SessionWire,
    version: String,
    #[serde(
        deserialize_with = "crate::provider_json::object",
        bound(deserialize = "T: Deserialize<'de>")
    )]
    projection: T,
}

impl OwnerRead {
    fn request(self, fill: bool) -> (&'static str, Value) {
        if let Self::Page { kind, after, limit } = self {
            let (page, format, season) = match kind {
                OwnerPage::Inventory => ("inventory", None, None),
                OwnerPage::Cosmetics => ("cosmetics", None, None),
                OwnerPage::Quests => ("quests", None, None),
                OwnerPage::Ranks { format, season } => ("ranks", format, season),
            };
            return (
                "read_my_page_projection",
                json!({"p_page":page, "p_after":after, "p_limit":limit, "p_format":format, "p_season":season, "p_fill":fill}),
            );
        }
        let library = matches!(self, Self::Decks { .. });
        if !fill {
            return ("read_my_projection_version", json!({"p_library":library}));
        }
        let (after, limit) = if let Self::Decks { after, limit } = self {
            (after, limit)
        } else {
            (None, 1)
        };
        (
            "read_my_versioned_projection",
            json!({"p_library":library,"p_after":after,"p_limit":limit}),
        )
    }

    pub(crate) fn key(self, version: &str) -> String {
        match self {
            Self::Page { kind, after, limit } => match kind {
                OwnerPage::Inventory => format!("inventory:{after:?}:{limit}:{version}"),
                OwnerPage::Cosmetics => format!("cosmetics:{after:?}:{limit}:{version}"),
                OwnerPage::Quests => format!("quests:{after:?}:{limit}:{version}"),
                OwnerPage::Ranks { format, season } => {
                    format!("ranks:{after:?}:{limit}:{format:?}:{season:?}:{version}")
                }
            },
            Self::Account => format!("account:{version}"),
            Self::Decks { after, limit } => format!("decks:{after:?}:{limit}:{version}"),
        }
    }
}

/// Reusable HTTP connection pool; a caller bearer is attached only to one request.
#[derive(Clone)]
pub struct ActorClient {
    http: HttpTransport,
    issuer: String,
    deadline: Option<tokio::time::Instant>,
    commander_pins: Option<(Uuid, Uuid)>,
    constructed_pins: Option<(Uuid, Uuid)>,
    verified_cache: Option<VerifiedActorCache>,
}
impl ActorClient {
    pub fn new(config: ActorConfig) -> Result<Self, ActorError> {
        Ok(Self {
            http: HttpTransport::new(
                config.origin,
                config.key,
                "spellwake-request-actor",
                config.timeout,
            )
            .map_err(|_| ActorError::Configuration)?,
            issuer: config.issuer,
            deadline: None,
            commander_pins: None,
            constructed_pins: None,
            verified_cache: None,
        })
    }
    pub(crate) fn with_verified_cache(mut self, cache: VerifiedActorCache) -> Self {
        self.verified_cache = Some(cache);
        self
    }
    // Use the shared HTTP pool. A separate client per remaining duration
    // would create an unbounded number of pools during a reconnect wave.
    pub(crate) fn resolve_until(
        mut self,
        bearer: &str,
        deadline: tokio::time::Instant,
    ) -> Result<RequestActor, ActorError> {
        self.deadline = Some(deadline);
        self.resolve(bearer)
    }
    pub fn resolve(&self, original_bearer: &str) -> Result<RequestActor, ActorError> {
        if let Some(cache) = &self.verified_cache
            && let Some(actor) = cache.get(original_bearer)
        {
            return Ok(actor);
        }
        let local = parse_claims(original_bearer, &self.issuer)?;
        let response = self.caller_rpc(original_bearer, "read_current_session", &json!({}))?;
        let response: ApiResponse<SessionWire> = read_object_response(response)?;
        match response {
            ApiResponse::Success { data } => {
                let actor = data.into_actor(local)?;
                if let Some(cache) = &self.verified_cache {
                    cache.put(original_bearer, &actor);
                }
                Ok(actor)
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                Err(ActorError::Unauthorized)
            }
            _ => Err(ActorError::Unavailable),
        }
    }
    /// Owner reads retain the original bearer so Postgres applies its caller RLS.
    pub(crate) fn inventory(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<InventoryPage>, ActorError> {
        if !(1..=100).contains(&limit) {
            return Err(ActorError::Configuration);
        }
        parse_claims(bearer, &self.issuer)?;
        let response = self.caller_rpc(
            bearer,
            "read_my_inventory_page",
            &json!({"p_after":after,"p_limit":limit}),
        )?;
        let response: ApiResponse<InventoryPage> = read_object_response(response)?;
        match &response {
            ApiResponse::Success { data } => data
                .validate_after(limit, after)
                .map_err(|_| ActorError::Unavailable)?,
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                return Err(ActorError::Unauthorized);
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("account").is_some_and(|v| v == "unavailable") => {}
            _ => return Err(ActorError::Unavailable),
        }
        Ok(response)
    }
    pub(crate) fn purchase(
        &self,
        bearer: &str,
        id: Uuid,
    ) -> Result<ApiResponse<crate::stripe::PurchaseView>, ActorError> {
        parse_claims(bearer, &self.issuer)?;
        let response = self.caller_rpc(bearer, "read_my_purchase", &json!({"p_purchase":id}))?;
        let result: ApiResponse<crate::stripe::PurchaseView> = read_object_response(response)?;
        match &result {
            ApiResponse::Success { data } => {
                data.validate(id).map_err(|_| ActorError::Unavailable)?
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                return Err(ActorError::Unauthorized);
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("purchase").is_some_and(|v| v == "unavailable") => {}
            _ => return Err(ActorError::Unavailable),
        }
        Ok(result)
    }
    pub(crate) fn lobby_projection(
        &self,
        bearer: &str,
        rpc: &str,
        args: &Value,
    ) -> Result<ApiResponse<LobbyProjection>, ActorError> {
        let claims = parse_claims(bearer, &self.issuer)?;
        let mut data = match self.authenticated_rpc(bearer, rpc, args)? {
            ApiResponse::Success { data } => data,
            ApiResponse::Fail { data }
                if data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                return Err(ActorError::Unauthorized);
            }
            ApiResponse::Fail { data } => return Ok(ApiResponse::Fail { data }),
            ApiResponse::Error { .. } => return Err(ActorError::Unavailable),
        };
        let fields = data.as_object_mut().ok_or(ActorError::Unavailable)?;
        let session: SessionWire =
            serde_json::from_value(fields.remove("session").ok_or(ActorError::Unavailable)?)
                .map_err(|_| ActorError::Unavailable)?;
        let actor = session.into_actor(claims)?;
        let version = fields
            .get("version")
            .and_then(Value::as_str)
            .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(ActorError::Unavailable)?
            .to_owned();
        let shared = fields
            .get("shared")
            .and_then(Value::as_bool)
            .ok_or(ActorError::Unavailable)?;
        Ok(ApiResponse::Success {
            data: LobbyProjection {
                actor,
                version,
                shared: if rpc == "read_my_event_projection" {
                    !shared && fields.get("publicLobby") == Some(&Value::Bool(true))
                } else {
                    shared
                },
                projection: fields.remove("projection").ok_or(ActorError::Unavailable)?,
            },
        })
    }

    /// Validate the original bearer against live session authority, including
    /// revocations on other machines. The caller must bypass caching for pending deletion.
    pub(crate) fn projection_version(
        &self,
        bearer: &str,
        read: OwnerRead,
    ) -> Result<Option<(RequestActor, String)>, ActorError> {
        let claims = parse_claims(bearer, &self.issuer)?;
        let (rpc, args) = read.request(false);
        let response = self.caller_rpc(bearer, rpc, &args)?;
        match read_object_response::<ProjectionVersion>(response)? {
            ApiResponse::Success { data } => {
                let actor = data.session.into_actor(claims)?;
                if actor.account().is_none() {
                    return Ok(None);
                }
                if data.version.len() != 64 || !data.version.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(ActorError::Unavailable);
                }
                Ok(Some((actor, data.version)))
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                Err(ActorError::Unauthorized)
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("account").is_some_and(|v| v == "unavailable") =>
            {
                Ok(None)
            }
            _ => Err(ActorError::Unavailable),
        }
    }

    pub(crate) fn versioned_projection(
        &self,
        bearer: &str,
        read: OwnerRead,
        expected: &RequestActor,
    ) -> Result<(String, Value), ActorError> {
        use crate::account::{AccountSummary, DeckLibraryPage};
        let claims = parse_claims(bearer, &self.issuer)?;
        let (rpc, args) = read.request(true);
        let response = self.caller_rpc(bearer, rpc, &args)?;
        fn decode<T: serde::de::DeserializeOwned>(
            response: reqwest::blocking::Response,
        ) -> Result<VersionedProjection<T>, ActorError> {
            match read_object_response(response)? {
                ApiResponse::Success { data } => Ok(data),
                ApiResponse::Fail { data }
                    if data.len() == 1
                        && data.get("session").is_some_and(|v| v == "unauthorized") =>
                {
                    Err(ActorError::Unauthorized)
                }
                _ => Err(ActorError::Unavailable),
            }
        }
        let (session, version, data) = match read {
            OwnerRead::Account => {
                let wire = decode::<AccountSummary>(response)?;
                wire.projection
                    .validate()
                    .map_err(|_| ActorError::Unavailable)?;
                if Some(wire.projection.account_id) != expected.account()
                    || wire.projection.state != ActorState::Active
                {
                    return Err(ActorError::Unavailable);
                }
                (
                    wire.session,
                    wire.version,
                    serde_json::to_value(wire.projection),
                )
            }
            OwnerRead::Page { kind, after, limit } => {
                let owner = expected.account().ok_or(ActorError::Unavailable)?;
                fn validated<T: serde::de::DeserializeOwned + Serialize>(
                    response: reqwest::blocking::Response,
                    validate: impl FnOnce(&T) -> Result<(), &'static str>,
                ) -> Result<(SessionWire, String, serde_json::Result<Value>), ActorError>
                {
                    let wire = decode::<T>(response)?;
                    validate(&wire.projection).map_err(|_| ActorError::Unavailable)?;
                    Ok((
                        wire.session,
                        wire.version,
                        serde_json::to_value(wire.projection),
                    ))
                }
                match kind {
                    OwnerPage::Inventory => {
                        validated(response, |p: &InventoryPage| p.validate_after(limit, after))
                    }
                    OwnerPage::Cosmetics => validated(
                        response,
                        |p: &crate::store::StorePage<crate::store::CosmeticSummary>| {
                            p.validate_after(after, limit)
                        },
                    ),
                    OwnerPage::Quests => {
                        validated(response, |p: &crate::progression::QuestPage| {
                            p.validate(owner, after, limit)
                        })
                    }
                    OwnerPage::Ranks { format, season } => {
                        validated(response, |p: &crate::progression::RankPage| {
                            p.validate(owner, after, limit, format, season)
                        })
                    }
                }?
            }
            OwnerRead::Decks { after, limit } => {
                let wire = decode::<DeckLibraryPage>(response)?;
                wire.projection
                    .validate_after(limit, after)
                    .map_err(|_| ActorError::Unavailable)?;
                (
                    wire.session,
                    wire.version,
                    serde_json::to_value(wire.projection),
                )
            }
        };
        let actor = session.into_actor(claims)?;
        if actor.state() != ActorState::Active || !actor.same_identity(expected) {
            return Err(ActorError::Unauthorized);
        }
        actor.ensure_unexpired()?;
        Ok((version, data.map_err(|_| ActorError::Unavailable)?))
    }

    pub(crate) fn account(
        &self,
        bearer: &str,
    ) -> Result<ApiResponse<crate::account::AccountSummary>, ActorError> {
        parse_claims(bearer, &self.issuer)?;
        let response = self.caller_rpc(bearer, "read_my_account", &json!({}))?;
        let result: ApiResponse<crate::account::AccountSummary> = read_object_response(response)?;
        match &result {
            ApiResponse::Success { data } => {
                data.validate().map_err(|_| ActorError::Unavailable)?
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                return Err(ActorError::Unauthorized);
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("account").is_some_and(|v| v == "unavailable") => {}
            _ => return Err(ActorError::Unavailable),
        }
        Ok(result)
    }
    pub(crate) fn deck_library(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::account::DeckLibraryPage>, ActorError> {
        if !(1..=100).contains(&limit) {
            return Err(ActorError::Configuration);
        }
        parse_claims(bearer, &self.issuer)?;
        let response = self.caller_rpc(
            bearer,
            "read_my_deck_library",
            &json!({"p_after":after,"p_limit":limit}),
        )?;
        let result: ApiResponse<crate::account::DeckLibraryPage> = read_object_response(response)?;
        match &result {
            ApiResponse::Success { data } => data
                .validate_after(limit, after)
                .map_err(|_| ActorError::Unavailable)?,
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                return Err(ActorError::Unauthorized);
            }
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("account").is_some_and(|v| v == "unavailable") => {}
            _ => return Err(ActorError::Unavailable),
        }
        Ok(result)
    }
    pub(crate) fn cosmetic_catalogue(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::store::StorePage<crate::store::CosmeticSummary>>, ActorError>
    {
        self.store_page(
            bearer,
            "read_my_cosmetic_catalogue",
            after,
            limit,
            |page: &crate::store::StorePage<crate::store::CosmeticSummary>| {
                page.validate_after(after, limit)
            },
        )
    }
    pub(crate) fn purchases(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::store::StorePage<crate::stripe::PurchaseView>>, ActorError> {
        self.store_page(
            bearer,
            "read_my_purchases",
            after,
            limit,
            |page: &crate::store::StorePage<crate::stripe::PurchaseView>| {
                page.validate_after(after, limit)
            },
        )
    }
    pub(crate) fn formats(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::decks::reads::FormatPage>, ActorError> {
        self.store_page(
            bearer,
            "read_my_formats",
            after,
            limit,
            |page: &crate::decks::reads::FormatPage| page.validate(after, limit),
        )
    }
    pub(crate) fn deck(
        &self,
        bearer: &str,
        deck: Uuid,
    ) -> Result<ApiResponse<crate::decks::reads::DeckDetail>, ActorError> {
        if deck.is_nil() {
            return Err(ActorError::Configuration);
        }
        parse_claims(bearer, &self.issuer)?;
        let response = self.caller_rpc(bearer, "read_my_deck", &json!({"p_deck":deck}))?;
        let result: ApiResponse<crate::decks::reads::DeckDetail> = read_object_response(response)?;
        match &result {
            ApiResponse::Success { data } => {
                data.validate(deck).map_err(|_| ActorError::Unavailable)?
            }
            ApiResponse::Fail { data }
                if data.len() == 1
                    && data
                        .get("session")
                        .is_some_and(|value| value == "unauthorized") =>
            {
                return Err(ActorError::Unauthorized);
            }
            ApiResponse::Fail { data }
                if data.len() == 1
                    && (data.get("deck").is_some_and(|value| value == "unavailable")
                        || data
                            .get("account")
                            .is_some_and(|value| value == "unavailable")) => {}
            _ => return Err(ActorError::Unavailable),
        }
        Ok(result)
    }
    fn store_page<T: serde::de::DeserializeOwned>(
        &self,
        bearer: &str,
        name: &str,
        after: Option<Uuid>,
        limit: usize,
        validate: impl FnOnce(&T) -> Result<(), &'static str>,
    ) -> Result<ApiResponse<T>, ActorError> {
        if !(1..=100).contains(&limit) || after.is_some_and(|id| id.is_nil()) {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            name,
            &json!({"p_after":after,"p_limit":limit}),
            validate,
        )
    }
    /// Bind one current account to an original-bearer projection and its response context.
    fn account_projection<T: serde::de::DeserializeOwned>(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
        unavailable: &[&'static str],
        validate: impl FnOnce(&T, Uuid) -> Result<(), &'static str>,
    ) -> Result<ApiResponse<T>, ActorError> {
        let Some(owner) = self.resolve(bearer)?.account() else {
            return Ok(ApiResponse::Fail {
                data: std::collections::BTreeMap::from([("account".into(), "unavailable".into())]),
            });
        };
        self.scoped_projection_keys(bearer, name, payload, unavailable, |data| {
            validate(data, owner)
        })
    }
    fn owner_projection<T: serde::de::DeserializeOwned>(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
        validate: impl FnOnce(&T) -> Result<(), &'static str>,
    ) -> Result<ApiResponse<T>, ActorError> {
        self.scoped_projection(bearer, name, payload, None, validate)
    }
    fn scoped_projection<T: serde::de::DeserializeOwned>(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
        unavailable_resource: Option<&'static str>,
        validate: impl FnOnce(&T) -> Result<(), &'static str>,
    ) -> Result<ApiResponse<T>, ActorError> {
        self.scoped_projection_keys(
            bearer,
            name,
            payload,
            unavailable_resource.as_slice(),
            validate,
        )
    }
    fn scoped_projection_keys<T: serde::de::DeserializeOwned>(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
        unavailable_resources: &[&'static str],
        validate: impl FnOnce(&T) -> Result<(), &'static str>,
    ) -> Result<ApiResponse<T>, ActorError> {
        parse_claims(bearer, &self.issuer)?;
        let response = self.caller_rpc(bearer, name, payload)?;
        let result: ApiResponse<T> = read_object_response(response)?;
        match &result {
            ApiResponse::Success { data } => validate(data).map_err(|_| ActorError::Unavailable)?,
            ApiResponse::Fail { data }
                if data.len() == 1 && data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                return Err(ActorError::Unauthorized);
            }
            ApiResponse::Fail { data }
                if data.len() == 1
                    && (data
                        .get("account")
                        .is_some_and(|value| value == "unavailable")
                        || unavailable_resources.iter().any(|resource| {
                            data.get(*resource)
                                .is_some_and(|value| value == "unavailable")
                        })) => {}
            _ => return Err(ActorError::Unavailable),
        }
        Ok(result)
    }
    pub(crate) fn trade(
        &self,
        bearer: &str,
        trade: Uuid,
    ) -> Result<ApiResponse<crate::exchange_reads::OwnedTrade>, ActorError> {
        if trade.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection(
            bearer,
            "read_my_trade",
            &json!({"p_trade":trade}),
            Some("trade"),
            |value: &crate::exchange_reads::OwnedTrade| value.validate(trade),
        )
    }
    pub(crate) fn trades(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
        state: Option<crate::exchange_reads::TradeState>,
    ) -> Result<ApiResponse<crate::exchange_reads::TradePage>, ActorError> {
        if !(1..=crate::exchange_reads::EXCHANGE_PAGE_LIMIT).contains(&limit)
            || after.is_some_and(|id| id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_trades",
            &json!({"p_after":after,"p_limit":limit,"p_state":state}),
            |page: &crate::exchange_reads::TradePage| page.validate(after, limit, state),
        )
    }
    pub(crate) fn market_listing(
        &self,
        bearer: &str,
        listing: Uuid,
    ) -> Result<ApiResponse<crate::exchange_reads::OwnedListing>, ActorError> {
        if listing.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection(
            bearer,
            "read_my_market_listing",
            &json!({"p_listing":listing}),
            Some("listing"),
            |value: &crate::exchange_reads::OwnedListing| value.validate(listing),
        )
    }
    pub(crate) fn market(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
        owned: bool,
    ) -> Result<ApiResponse<crate::exchange_reads::ListingPage>, ActorError> {
        if !(1..=crate::exchange_reads::EXCHANGE_PAGE_LIMIT).contains(&limit)
            || after.is_some_and(|id| id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_market",
            &json!({"p_after":after,"p_limit":limit,"p_owned":owned}),
            |page: &crate::exchange_reads::ListingPage| page.validate(after, limit, owned),
        )
    }
    pub(crate) fn prediction_probe_basis(
        &self,
        bearer: &str,
        printing: Uuid,
    ) -> Result<ApiResponse<crate::prediction_publication::OwnedProbeBasis>, ActorError> {
        if printing.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection_keys(
            bearer,
            "read_my_prediction_probe_basis",
            &json!({"p_printing":printing}),
            &["printing", "price"],
            |value: &crate::prediction_publication::OwnedProbeBasis| value.validate(printing),
        )
    }
    pub(crate) fn prediction_publication_source(
        &self,
        bearer: &str,
        printing: Uuid,
    ) -> Result<ApiResponse<crate::prediction_publication::OwnedPublicationSource>, ActorError>
    {
        if printing.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection_keys(
            bearer,
            "read_my_prediction_publication_source",
            &json!({"p_printing":printing}),
            &["printing", "price"],
            |value: &crate::prediction_publication::OwnedPublicationSource| {
                value.validate(printing)
            },
        )
    }
    pub(crate) fn prediction_market(
        &self,
        bearer: &str,
        market: Uuid,
    ) -> Result<ApiResponse<crate::prediction_reads::OwnedMarket>, ActorError> {
        if market.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection(
            bearer,
            "read_my_prediction_market",
            &json!({"p_market":market}),
            Some("market"),
            |value: &crate::prediction_reads::OwnedMarket| value.validate(market),
        )
    }
    pub(crate) fn prediction_markets(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::prediction_reads::MarketPage>, ActorError> {
        self.store_page(
            bearer,
            "read_my_prediction_markets",
            after,
            limit,
            |value: &crate::prediction_reads::MarketPage| value.validate(after, limit),
        )
    }
    pub(crate) fn prediction_orders(
        &self,
        bearer: &str,
        market: Option<Uuid>,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::prediction_reads::OrderPage>, ActorError> {
        if market.is_some_and(|id| id.is_nil())
            || after.is_some_and(|id| id.is_nil())
            || !(1..=100).contains(&limit)
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_prediction_orders",
            &json!({"p_market":market,"p_after":after,"p_limit":limit}),
            |value: &crate::prediction_reads::OrderPage| value.validate(after, limit, market),
        )
    }
    pub(crate) fn prediction_positions(
        &self,
        bearer: &str,
        market: Option<Uuid>,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::prediction_reads::PositionPage>, ActorError> {
        if market.is_some_and(|id| id.is_nil())
            || after.is_some_and(|id| id.is_nil())
            || !(1..=100).contains(&limit)
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_prediction_positions",
            &json!({"p_market":market,"p_after":after,"p_limit":limit}),
            |value: &crate::prediction_reads::PositionPage| value.validate(after, limit, market),
        )
    }
    pub(crate) fn pack_products(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::pack_shop::PackProductPage>, ActorError> {
        if !(1..=crate::pack_shop::PACK_PRODUCT_PAGE_LIMIT).contains(&limit)
            || after.is_some_and(|id| id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_pack_products",
            &json!({"p_after":after,"p_limit":limit}),
            |page: &crate::pack_shop::PackProductPage| page.validate(after, limit),
        )
    }
    pub(crate) fn pack_quote(
        &self,
        bearer: &str,
        recipe: Uuid,
        quantity: crate::supply::PackQuantity,
    ) -> Result<ApiResponse<crate::pack_shop::OwnedPackQuote>, ActorError> {
        if recipe.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection(
            bearer,
            "read_my_pack_quote",
            &json!({"p_recipe":recipe,"p_quantity":quantity.get()}),
            Some("product"),
            |value: &crate::pack_shop::OwnedPackQuote| value.validate(recipe, quantity),
        )
    }
    pub(crate) fn pack_outcome(
        &self,
        bearer: &str,
        opened: Uuid,
    ) -> Result<ApiResponse<crate::packs::OwnedPackOutcome>, ActorError> {
        if opened.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection(
            bearer,
            "read_my_pack_open",
            &json!({"p_open":opened}),
            Some("pack"),
            |value: &crate::packs::OwnedPackOutcome| value.validate(opened),
        )
    }
    pub(crate) fn social_status(
        &self,
        bearer: &str,
        person: Option<Uuid>,
    ) -> Result<ApiResponse<crate::social::SocialStatus>, ActorError> {
        if person.is_some_and(|id| id.is_nil()) {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_social_status",
            &json!({"p_peer": person}),
            |status: &crate::social::SocialStatus| status.validate(person),
        )
    }
    /// The database assigns observation times, so clock skew between API
    /// machines cannot move a delayed heartbeat past an offline transition.
    pub(crate) fn check_presence(
        &self,
        bearer: &str,
        offline: bool,
    ) -> Result<(RequestActor, chrono::DateTime<chrono::Utc>), ActorError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Observation {
            #[serde(deserialize_with = "crate::provider_json::object")]
            session: SessionWire,
            observed_at: chrono::DateTime<chrono::Utc>,
        }
        let claims = parse_claims(bearer, &self.issuer)?;
        let response =
            self.caller_rpc(bearer, "check_my_presence", &json!({"p_offline":offline}))?;
        match read_object_response::<Observation>(response)? {
            ApiResponse::Success { data } => {
                let actor = data.session.into_actor(claims)?;
                actor.ensure_unexpired()?;
                Ok((actor, data.observed_at))
            }
            ApiResponse::Fail { data }
                if data.get("session").is_some_and(|v| v == "unauthorized") =>
            {
                Err(ActorError::Unauthorized)
            }
            _ => Err(ActorError::Unavailable),
        }
    }
    pub(crate) fn report_presence(
        &self,
        bearer: &str,
        status: crate::social::PresenceStatus,
    ) -> Result<ApiResponse<crate::social::PresenceAck>, ActorError> {
        self.owner_projection(
            bearer,
            "report_my_presence",
            &json!({"p_status": status.as_str()}),
            |ack: &crate::social::PresenceAck| ack.validate(status),
        )
    }
    pub(crate) fn social_people(
        &self,
        bearer: &str,
        query: Option<&str>,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::social::SocialPeoplePage>, ActorError> {
        if !(1..=100).contains(&limit)
            || after.is_some_and(|id| id.is_nil())
            || query.is_some_and(|query| {
                query.contains('\0') || !(1..=64).contains(&query.trim_matches(' ').chars().count())
            })
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_social_people",
            &json!({"p_kind":if query.is_some() {"directory"} else {"threads"},"p_query":query,"p_after":after,"p_limit":limit}),
            |page: &crate::social::SocialPeoplePage| page.validate(query, after, limit),
        )
    }
    pub(crate) fn profile_art(
        &self,
        bearer: &str,
    ) -> Result<ApiResponse<crate::profile_art::OwnProfileArt>, ActorError> {
        self.account_projection(
            bearer,
            "read_my_profile_art",
            &json!({}),
            &[],
            |profile: &crate::profile_art::OwnProfileArt, owner| profile.validate(owner),
        )
    }
    pub(crate) fn public_profile_art(
        &self,
        bearer: &str,
        target: Uuid,
    ) -> Result<ApiResponse<crate::profile_art::PublicProfileArt>, ActorError> {
        self.account_projection(
            bearer,
            "read_public_profile_art",
            &json!({"p_player":target}),
            &["player"],
            |profile: &crate::profile_art::PublicProfileArt, owner| profile.validate(owner, target),
        )
    }
    pub(crate) fn game_chat(
        &self,
        bearer: &str,
        match_id: Uuid,
        before: Option<&crate::social::MessageCursor>,
        limit: usize,
    ) -> Result<ApiResponse<crate::game_chat::GameChatPage>, ActorError> {
        self.account_projection(bearer,"read_my_game_chat",
            &json!({"p_match":match_id,"p_before_at":before.map(|c|c.sent_at),"p_before_id":before.map(|c|c.id),"p_limit":limit}),
            &["conversation"],|page: &crate::game_chat::GameChatPage,owner|page.validate(owner,match_id,before,limit))
    }
    pub(crate) fn notifications(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::notifications::NotificationPage>, ActorError> {
        self.account_projection(
            bearer,
            "read_my_notifications",
            &json!({"p_after":after,"p_limit":limit}),
            &[],
            |page: &crate::notifications::NotificationPage, owner| {
                page.validate(owner, after, limit)
            },
        )
    }
    pub(crate) fn direct_messages(
        &self,
        bearer: &str,
        conversation: Uuid,
        before: Option<&crate::social::MessageCursor>,
        limit: usize,
    ) -> Result<ApiResponse<crate::social::DirectMessagePage>, ActorError> {
        if conversation.is_nil()
            || !(1..=crate::social::DIRECT_MESSAGE_PAGE_LIMIT).contains(&limit)
            || before.is_some_and(|cursor| cursor.id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection(
            bearer,
            "read_my_direct_messages",
            &json!({"p_conversation":conversation,"p_before_at":before.map(|cursor|cursor.sent_at),"p_before_id":before.map(|cursor|cursor.id),"p_limit":limit}),
            Some("conversation"),
            |page: &crate::social::DirectMessagePage| page.validate(conversation, before, limit),
        )
    }
    pub(crate) fn toggle_message_reaction(
        &self,
        bearer: &str,
        scope: crate::social::MessageReactionScope,
        message_id: Uuid,
        emoji: &str,
    ) -> Result<ApiResponse<crate::social::ToggleMessageReactionResult>, ActorError> {
        if message_id.is_nil() || !crate::social::MESSAGE_REACTION_EMOJIS.contains(&emoji) {
            return Err(ActorError::Configuration);
        }
        self.scoped_projection(
            bearer,
            "toggle_message_reaction",
            &json!({"p_scope": scope.as_str(), "p_message_id": message_id, "p_emoji": emoji}),
            Some("message"),
            |result: &crate::social::ToggleMessageReactionResult| {
                result.validate(scope, message_id)
            },
        )
    }
    pub(crate) fn sets(
        &self,
        bearer: &str,
        query: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::catalogue::SetPage>, ActorError> {
        if query.chars().count() > 1024
            || query.contains('\0')
            || !(1..=100).contains(&limit)
            || after.is_some_and(|id| id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_sets",
            &json!({"p_query":query,"p_after":after,"p_limit":limit}),
            |page: &crate::catalogue::SetPage| page.validate_after(after, limit),
        )
    }
    pub(crate) fn cards(
        &self,
        bearer: &str,
        query: &str,
        exact: bool,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::catalogue::CardPage>, ActorError> {
        if query.chars().count() > 1024
            || query.contains('\0')
            || !(1..=100).contains(&limit)
            || after.is_some_and(|id| id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_cards",
            &json!({"p_query":query,"p_exact":exact,"p_after":after,"p_limit":limit}),
            |page: &crate::catalogue::CardPage| page.validate_after(after, limit),
        )
    }
    pub(crate) fn resolve_card_names(
        &self,
        bearer: &str,
        request: &crate::catalogue::CardNameLookup,
    ) -> Result<ApiResponse<crate::catalogue::CardNameResolutionPage>, ActorError> {
        request.validate().map_err(|_| ActorError::Configuration)?;
        self.owner_projection(
            bearer,
            "resolve_my_card_names",
            &json!({"p_names":request.names}),
            |page: &crate::catalogue::CardNameResolutionPage| page.validate(request),
        )
    }
    pub(crate) fn printings(
        &self,
        bearer: &str,
        filter: &crate::catalogue::PrintingFilter<'_>,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::catalogue::PrintingPage>, ActorError> {
        if filter.validate().is_err()
            || !(1..=100).contains(&limit)
            || after.is_some_and(|id| id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        self.owner_projection(
            bearer,
            "read_my_printings",
            &json!({"p_definition":filter.definition,"p_name":filter.name,"p_set_code":filter.set_code,"p_collector":filter.collector,"p_after":after,"p_limit":limit}),
            |page: &crate::catalogue::PrintingPage| page.validate_after(filter.definition, after, limit),
        )
    }
    pub(crate) fn catalogue(
        &self,
        bearer: &str,
        request: &crate::catalogue::CatalogueLookup,
    ) -> Result<ApiResponse<crate::catalogue::CatalogueLabels>, ActorError> {
        request.validate().map_err(|_| ActorError::Configuration)?;
        self.owner_projection(
            bearer,
            "read_my_catalogue",
            &json!({"p_definitions":request.definition_ids,"p_printings":request.printing_ids}),
            |labels: &crate::catalogue::CatalogueLabels| labels.validate(request),
        )
    }
    /// Read only caller-owned safe queue status, filtered before UUID pagination.
    pub(crate) fn queue(
        &self,
        bearer: &str,
        intent: Option<Uuid>,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::matchmaking::QueuePage>, ActorError> {
        if [intent, after].into_iter().flatten().any(|id| id.is_nil())
            || !(1..=100).contains(&limit)
        {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_my_queue",
            &json!({"p_intent":intent,"p_after":after,"p_limit":limit}),
            &[],
            |page: &crate::matchmaking::QueuePage, owner| {
                page.validate(owner, intent, after, limit)
            },
        )
    }
    /// Published profile metadata does not establish native coverage or current game availability.
    pub(crate) fn table_profiles(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::matchmaking::TableProfilePage>, ActorError> {
        if after.is_some_and(|id| id.is_nil()) || !(1..=100).contains(&limit) {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_table_profiles",
            &json!({"p_after":after,"p_limit":limit}),
            &[],
            |page: &crate::matchmaking::TableProfilePage, owner| page.validate(owner, after, limit),
        )
    }
    /// Page immutable profile configuration ordinals without private layouts/artifact references.
    pub(crate) fn profile_configurations(
        &self,
        bearer: &str,
        profile: Uuid,
        after: Option<u16>,
        limit: usize,
    ) -> Result<ApiResponse<crate::matchmaking::ProfileConfigurationPage>, ActorError> {
        if profile.is_nil() || after.is_some_and(|index| index > 511) || !(1..=100).contains(&limit)
        {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_table_profile_configurations",
            &json!({"p_profile":profile,"p_after":after,"p_limit":limit}),
            &["profile"],
            |page: &crate::matchmaking::ProfileConfigurationPage, owner| {
                page.validate(owner, profile, after, limit)
            },
        )
    }
    /// Read stored owner progression through original-bearer RLS.
    pub(crate) fn quests(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::progression::QuestPage>, ActorError> {
        let Some(owner) = self.resolve(bearer)?.account() else {
            return Ok(ApiResponse::Fail {
                data: std::collections::BTreeMap::from([("account".into(), "unavailable".into())]),
            });
        };
        self.store_page(
            bearer,
            "read_my_quests",
            after,
            limit,
            |page: &crate::progression::QuestPage| page.validate(owner, after, limit),
        )
    }
    pub(crate) fn ranks(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
        format: Option<Uuid>,
        season: Option<Uuid>,
    ) -> Result<ApiResponse<crate::progression::RankPage>, ActorError> {
        if !(1..=100).contains(&limit)
            || [after, format, season]
                .into_iter()
                .flatten()
                .any(|id| id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        let Some(owner) = self.resolve(bearer)?.account() else {
            return Ok(ApiResponse::Fail {
                data: std::collections::BTreeMap::from([("account".into(), "unavailable".into())]),
            });
        };
        self.owner_projection(
            bearer,
            "read_my_ranks",
            &json!({"p_after":after,"p_limit":limit,"p_format":format,"p_season":season}),
            |page: &crate::progression::RankPage| {
                page.validate(owner, after, limit, format, season)
            },
        )
    }
    pub(crate) fn seasons(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::progression::SeasonPage>, ActorError> {
        let Some(owner) = self.resolve(bearer)?.account() else {
            return Ok(ApiResponse::Fail {
                data: std::collections::BTreeMap::from([("account".into(), "unavailable".into())]),
            });
        };
        self.store_page(
            bearer,
            "read_my_seasons",
            after,
            limit,
            |page: &crate::progression::SeasonPage| page.validate(owner, after, limit),
        )
    }
    /// Original-bearer safe projection; no worker/source authority is carried by the caller.
    pub(crate) fn match_list(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::match_history::MatchList>, ActorError> {
        if !(1..=100).contains(&limit) || after.is_some_and(|id| id.is_nil()) {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_my_matches",
            &json!({"p_after":after,"p_limit":limit}),
            &[],
            |page: &crate::match_history::MatchList, owner| page.validate(owner, after, limit),
        )
    }
    /// Original-bearer safe projection; no worker/source authority is carried by the caller.
    pub(crate) fn match_games(
        &self,
        bearer: &str,
        matched: Uuid,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::match_history::GamePage>, ActorError> {
        if !(1..=100).contains(&limit) || after.is_some_and(|id| id.is_nil()) || matched.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_match_games",
            &json!({"p_match":matched,"p_after":after,"p_limit":limit}),
            &["match"],
            |page: &crate::match_history::GamePage, owner| {
                page.validate(owner, matched, after, limit)
            },
        )
    }
    /// Original-bearer safe projection; no worker/source authority is carried by the caller.
    pub(crate) fn match_seats(
        &self,
        bearer: &str,
        matched: Uuid,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::match_history::SeatPage>, ActorError> {
        if !(1..=100).contains(&limit) || after.is_some_and(|id| id.is_nil()) || matched.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_match_seats",
            &json!({"p_match":matched,"p_after":after,"p_limit":limit}),
            &["match"],
            |page: &crate::match_history::SeatPage, owner| {
                page.validate(owner, matched, after, limit)
            },
        )
    }
    /// Original-bearer safe projection; no worker/source authority is carried by the caller.
    pub(crate) fn match_decisions(
        &self,
        bearer: &str,
        matched: Uuid,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::match_history::DecisionPage>, ActorError> {
        if !(1..=100).contains(&limit) || after.is_some_and(|id| id.is_nil()) || matched.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_my_match_decisions",
            &json!({"p_match":matched,"p_after":after,"p_limit":limit}),
            &["match"],
            |page: &crate::match_history::DecisionPage, owner| {
                page.validate(owner, matched, after, limit)
            },
        )
    }
    /// Original-bearer safe projection; no worker/source authority is carried by the caller.
    pub(crate) fn daily_wins(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::competitive_history::DailyWinPage>, ActorError> {
        if !(1..=100).contains(&limit) || after.is_some_and(|id| id.is_nil()) {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_my_daily_wins",
            &json!({"p_after":after,"p_limit":limit}),
            &[],
            |page: &crate::competitive_history::DailyWinPage, owner| {
                page.validate(owner, after, limit)
            },
        )
    }
    /// Original-bearer safe projection; no worker/source authority is carried by the caller.
    pub(crate) fn ballot(
        &self,
        bearer: &str,
        season: Uuid,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<crate::supply_ballot::BallotPage>, ActorError> {
        if !(1..=100).contains(&limit) || after.is_some_and(|id| id.is_nil()) || season.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_supply_ballot",
            &json!({"p_season":season,"p_after":after,"p_limit":limit}),
            &["ballot"],
            |page: &crate::supply_ballot::BallotPage, owner| {
                page.validate(owner, season, after, limit)
            },
        )
    }
    pub(crate) fn match_detail(
        &self,
        bearer: &str,
        matched: Uuid,
    ) -> Result<ApiResponse<crate::match_history::MatchDetail>, ActorError> {
        if matched.is_nil() {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_match_metadata",
            &json!({"p_match":matched}),
            &["match"],
            |detail: &crate::match_history::MatchDetail, owner| detail.validate(owner, matched),
        )
    }
    pub(crate) fn competitive_results(
        &self,
        bearer: &str,
        after: Option<Uuid>,
        limit: usize,
        format: Option<Uuid>,
        season: Option<Uuid>,
    ) -> Result<ApiResponse<crate::competitive_history::CreditPage>, ActorError> {
        if !(1..=100).contains(&limit)
            || [after, format, season]
                .into_iter()
                .flatten()
                .any(|id| id.is_nil())
        {
            return Err(ActorError::Configuration);
        }
        self.account_projection(
            bearer,
            "read_my_competitive_results",
            &json!({"p_after":after,"p_limit":limit,"p_format":format,"p_season":season}),
            &[],
            |page: &crate::competitive_history::CreditPage, owner| {
                page.validate(owner, after, limit, format, season)
            },
        )
    }
    /// Execute one original-bearer authenticated Postgres RPC returning the standard
    /// `ApiResponse<Value>` envelope while preserving strict claim/issuer validation.
    pub(crate) fn authenticated_rpc(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
    ) -> Result<ApiResponse<Value>, ActorError> {
        self.authenticated_rpc_bounded(bearer, name, payload, 1024 * 1024)
    }

    /// Domain-bounded variant of [`Self::authenticated_rpc`] for RPCs whose canonical
    /// response legitimately exceeds the default 1 MiB envelope cap (such as the full set
    /// supply shop listing).
    pub(crate) fn authenticated_rpc_bounded(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
        maximum_bytes: u64,
    ) -> Result<ApiResponse<Value>, ActorError> {
        parse_claims(bearer, &self.issuer)?;
        let response = self.caller_rpc_raw(bearer, name, payload)?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(ActorError::Unauthorized);
        }
        if response.status() == StatusCode::CONFLICT {
            if let Ok(err_body) = read_json_body::<Value>(response)
                && err_body.get("code").and_then(Value::as_str) == Some("23505")
            {
                let msg = err_body
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mut data = std::collections::BTreeMap::new();
                if msg.contains("event_participant_one_active_event_uniq") {
                    data.insert(
                        "event".to_owned(),
                        "You already have an active table or event.".to_owned(),
                    );
                } else {
                    data.insert("request".to_owned(), "conflict".to_owned());
                }
                return Ok(ApiResponse::Fail { data });
            }
            return Err(ActorError::Unavailable);
        }
        if !response.status().is_success() {
            // Only the pool route consumes this diagnostic. Other RPCs can
            // still return immediately without waiting for an error body.
            if name != "card_pools" {
                return Err(ActorError::Unavailable);
            }
            let status = response.status().as_u16();
            let query_canceled = bounded_body(response, 4096)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .is_some_and(|body| body.get("code").and_then(Value::as_str) == Some("57014"));
            return Err(ActorError::caused(RpcHttpFailure {
                status,
                query_canceled,
            }));
        }
        let result: ApiResponse<Value> = read_object_response_bounded(response, maximum_bytes)?;
        if let ApiResponse::Fail { data } = &result
            && data.len() == 1
            && data
                .get("session")
                .is_some_and(|value| value == "unauthorized")
        {
            return Err(ActorError::Unauthorized);
        }
        Ok(result)
    }

    /// Execute one original-bearer authenticated Postgres RPC returning raw JSON (not wrapped
    /// in an `ApiResponse` envelope) while preserving strict claim/issuer validation.
    pub(crate) fn authenticated_rpc_json(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
    ) -> Result<Value, ActorError> {
        parse_claims(bearer, &self.issuer)?;
        let response = self.caller_rpc_raw(bearer, name, payload)?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(ActorError::Unauthorized);
        }
        if !response.status().is_success() {
            return Err(ActorError::Unavailable);
        }
        read_json_body::<Value>(response).map_err(ActorError::caused)
    }

    /// Execute one original-bearer authenticated PostgREST table query in the `app` schema
    /// while preserving strict claim/issuer validation and RLS enforcement.
    pub(crate) fn authenticated_table_get(
        &self,
        bearer: &str,
        relative_path_and_query: &str,
    ) -> Result<Value, ActorError> {
        parse_claims(bearer, &self.issuer)?;
        let mut header = HeaderValue::from_str(&format!("Bearer {bearer}"))
            .map_err(|_| ActorError::Unauthorized)?;
        header.set_sensitive(true);
        let response = self
            .http
            .table_get(relative_path_and_query)
            .map_err(ActorError::caused)?
            .header("Authorization", header)
            .header("Accept-Profile", "app")
            .send()
            .map_err(|source| ActorError::caused(source.without_url()))?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(ActorError::Unauthorized);
        }
        if !response.status().is_success() {
            return Err(ActorError::Unavailable);
        }
        read_json_body::<Value>(response).map_err(ActorError::caused)
    }

    /// Pass the game service's release to lobby preflight. These hints never
    /// authorize admission; reservation still verifies the trusted manifest.
    pub(crate) fn with_lobby_pins(
        mut self,
        manifest: Option<&crate::native_game::CommanderRelease>,
        constructed: Option<&crate::native_game::AdmissionManifest>,
    ) -> Self {
        self.constructed_pins = constructed.map(|m| (m.release_id(), m.legality_revision_id()));
        self.commander_pins = manifest.map(|m| (m.release_id, m.legality_revision_id));
        self
    }

    fn caller_rpc_raw(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
    ) -> Result<reqwest::blocking::Response, ActorError> {
        let mut header = HeaderValue::from_str(&format!("Bearer {bearer}"))
            .map_err(|_| ActorError::Unauthorized)?;
        header.set_sensitive(true);
        let mut request = self
            .http
            .rpc(name)
            .map_err(ActorError::caused)?
            .header("Authorization", header);
        if (name == "read_current_session" && self.deadline.is_some())
            || matches!(name, "read_card_metadata" | "search_cards_rich")
        {
            request = request.header("x-catalogue-visibility", "1");
        }
        if let Some(deadline) = self.deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err(ActorError::Unavailable);
            }
            request = request.timeout(remaining);
        }
        if let Some((release, legality)) = self.commander_pins {
            request = request
                .header("x-commander-release", release.to_string())
                .header("x-commander-legality", legality.to_string());
        }
        if let Some((release, legality)) = self.constructed_pins {
            request = request
                .header("x-constructed-release", release.to_string())
                .header("x-constructed-legality", legality.to_string());
        }
        request
            .json(payload)
            .send()
            .map_err(|source| ActorError::caused(source.without_url()))
    }

    fn caller_rpc(
        &self,
        bearer: &str,
        name: &str,
        payload: &Value,
    ) -> Result<reqwest::blocking::Response, ActorError> {
        let response = self.caller_rpc_raw(bearer, name, payload)?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(ActorError::Unauthorized);
        }
        if !response.status().is_success() {
            return Err(ActorError::Unavailable);
        }
        Ok(response)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RootAuthority {
    version: u8,
    method: SignInMethod,
    binding_id: Uuid,
    session_grant_id: Uuid,
}
#[derive(Deserialize)]
struct Claims {
    sub: Uuid,
    session_id: Uuid,
    iss: String,
    aud: Value,
    exp: u64,
    role: String,
    #[serde(deserialize_with = "crate::provider_json::object")]
    spellwake_auth: RootAuthority,
}
#[derive(Deserialize)]
struct TokenHeader {
    alg: String,
}
fn ensure_bearer_deadline(expiry: u64) -> Result<(), ActorError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| ActorError::Unavailable)?
        .as_secs();
    if expiry <= now {
        Err(ActorError::Unauthorized)
    } else {
        Ok(())
    }
}
/// Extract an authenticated subject UUID for per-account general rate limiting.
/// Unverified tokens never bypass the shared per-IP ceiling.
pub(crate) fn rate_limit_subject(bearer: &str, issuer: &str) -> Option<Uuid> {
    parse_claims(bearer, issuer).ok().map(|claims| claims.sub)
}

fn parse_claims(bearer: &str, issuer: &str) -> Result<Claims, ActorError> {
    let invalid = || ActorError::Unauthorized;
    if bearer.len() > MAX_BEARER || bearer.is_empty() {
        return Err(invalid());
    }
    let mut parts = bearer.split('.');
    let mut decode = || {
        let part = parts.next().ok_or_else(invalid)?;
        if part.is_empty() {
            return Err(invalid());
        }
        URL_SAFE_NO_PAD.decode(part).map_err(|_| invalid())
    };
    let header = serde_json::from_slice::<crate::provider_json::Object<TokenHeader>>(&decode()?)
        .map_err(|_| invalid())?
        .0;
    let claims: Claims = serde_json::from_slice::<crate::provider_json::Object<Claims>>(&decode()?)
        .map_err(|_| invalid())?
        .0;
    let signature = decode()?;
    if parts.next().is_some()
        || signature.is_empty()
        || header.alg.is_empty()
        || header.alg.eq_ignore_ascii_case("none")
    {
        return Err(invalid());
    }
    ensure_bearer_deadline(claims.exp)?;
    if claims.iss != issuer
        || claims.role != "authenticated"
        || (claims.aud != json!("authenticated") && claims.aud != json!(["authenticated"]))
        || claims.spellwake_auth.version != 1
        || claims.spellwake_auth.binding_id.is_nil()
        || claims.spellwake_auth.session_grant_id.is_nil()
        || claims.sub.is_nil()
        || claims.session_id.is_nil()
    {
        return Err(invalid());
    }
    Ok(claims)
}

// A custom wrapper requires the field to be present even when its value is null.
#[derive(Deserialize)]
#[serde(untagged)]
enum RequiredAccount {
    Present(#[serde(deserialize_with = "crate::identifiers::uuid")] Uuid),
    Absent(()),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SessionWire {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    subject_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    session_id: Uuid,
    method: SignInMethod,
    state: ActorState,
    account_id: RequiredAccount,
    #[serde(default)]
    public_formats: Option<Vec<String>>,
}
impl SessionWire {
    fn into_actor(self, local: Claims) -> Result<RequestActor, ActorError> {
        let account = match self.account_id {
            RequiredAccount::Present(id) if !id.is_nil() => Some(id),
            RequiredAccount::Absent(()) => None,
            _ => return Err(ActorError::Unavailable),
        };
        if self.subject_id != local.sub
            || self.session_id != local.session_id
            || self.method != local.spellwake_auth.method
            || (self.state == ActorState::NeedsRegistration) != account.is_none()
        {
            return Err(ActorError::Unavailable);
        }
        // Authentication/body IO may have crossed the original JWT deadline.
        // Never return a newly resolved actor based only on the pre-RPC check.
        ensure_bearer_deadline(local.exp)?;
        Ok(RequestActor {
            verified_bearer_expiry: local.exp,
            public_formats: self.public_formats.map(Into::into),
            subject: self.subject_id,
            session: self.session_id,
            method: self.method,
            state: self.state,
            account,
        })
    }
}

#[cfg(test)]
#[path = "actor_tests.rs"]
mod tests;

#[cfg(test)]
mod string_enum_contract_tests {
    use super::*;
    #[test]
    fn canonical_string_protocol() {
        crate::test_http::string_enum_roundtrip::<SignInMethod>(&[
            "google",
            "apple",
            "discord",
            "email_code",
        ]);
        crate::test_http::string_enum_roundtrip::<ActorState>(&[
            "needs_registration",
            "active",
            "deletion_pending",
        ]);
    }
}
