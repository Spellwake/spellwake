//! Bounded in-process cache for immutable or short-TTL shared catalog reads.
//! Every cache hit still enforces a recently verified active caller session;
//! invalid, expired, or unregistered tokens are never served cached payloads.
use super::*;
use crate::actor::{LobbyProjection, OwnerPage, OwnerRead};
use crate::catalogue::{CardSummary, PrintingSummary};
use crate::decks::reads::FormatPage;
use axum::body::Bytes;
use sha2::{Digest, Sha256};
use std::num::NonZeroUsize;

const SUPPLY_SHOP_FRESH_TTL: Duration = Duration::from_secs(60);
const SUPPLY_SHOP_STALE_TTL: Duration = Duration::from_secs(600);
const CRUCIBLE_MANIFEST_FRESH_TTL: Duration = Duration::from_secs(60);
const CRUCIBLE_MANIFEST_STALE_TTL: Duration = Duration::from_secs(600);
const CARD_ITEM_CAPACITY: usize = 8_192;
// RouterResources::state creates fresh stores on each catalogue generation.
// Keep a finite bound for independent legality or printing corrections.
pub(super) const CARD_ITEM_TTL: Duration = Duration::from_secs(3_600);
const SHARED_JSON_CAPACITY: usize = 2_048;
const PLAYER_SUMMARY_CAPACITY: usize = 4_096;
const ACCOUNT_JSON_CAPACITY: usize = 8_192;
const ACCOUNT_JSON_STALE_GRACE: Duration = Duration::from_secs(300);
const LOBBY_READ_MAX_CONCURRENT: usize = 24;
const EVENT_DETAIL_PEAK: u32 = 3;
const LOBBY_READ_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(12);
const PRESENTATION_CACHE_CAPACITY: usize = 2_048;
const PRESENTATION_CACHE_TTL: Duration = Duration::from_secs(120);

pub(super) type MetadataEntry = (Arc<[String]>, Value);
type JsonItemCache = Arc<Mutex<lru::LruCache<Uuid, (Instant, MetadataEntry)>>>;

pub(super) enum CataloguePolicy<T> {
    Public(fn(&T) -> bool),
    ByFormat(fn(&mut T, Option<&[String]>) -> bool),
}
type SharedJsonCache = Arc<Mutex<lru::LruCache<String, (Instant, Value)>>>;
type AccountJsonCache = Arc<Mutex<lru::LruCache<(Uuid, String), AccountEntry>>>;
type FillLocks = HashMap<(Uuid, String), std::sync::Weak<tokio::sync::Mutex<()>>>;
type PendingChecks<K, V> =
    Arc<Mutex<HashMap<K, std::sync::Weak<tokio::sync::OnceCell<Result<V, ActorError>>>>>>;
type OwnerChecks = PendingChecks<([u8; 32], OwnerRead), Option<(RequestActor, String)>>;
type FormatChecks = PendingChecks<([u8; 32], Option<Uuid>, usize), ApiResponse<FormatPage>>;
type LobbyChecks = PendingChecks<([u8; 32], [u8; 32]), ApiResponse<LobbyProjection>>;
type EventChanges = tokio::sync::broadcast::Receiver<EventChange>;

const PLAYER_SUMMARY_TTL: Duration = Duration::from_secs(20);
const OWNER_TTL: Duration = Duration::from_secs(15);
pub(super) const CATALOGUE_TTL: Duration = Duration::from_secs(120);
const DIRECTORY_TTL: Duration = Duration::from_secs(3);

// Rich pages can be hundreds of KiB. Store the wire bytes once, so hits
// neither clone an entire JSON tree under a mutex nor re-encode on Tokio.
struct CataloguePages {
    entries: lru::LruCache<String, (Instant, Bytes)>,
    bytes: usize,
}

impl CataloguePages {
    const MAX_BYTES: usize = 128 * 1024 * 1024;

    fn insert(&mut self, key: String, page: Bytes, ttl: Duration) {
        self.bytes += page.len();
        if let Some((_, (_, old))) = self.entries.push(key, (Instant::now() + ttl, page)) {
            self.bytes -= old.len();
        }
        while self.bytes > Self::MAX_BYTES {
            let Some((_, (_, old))) = self.entries.pop_lru() else {
                break;
            };
            self.bytes -= old.len();
        }
    }

    fn get(&mut self, key: &str) -> Option<Bytes> {
        let (expires, data) = self.entries.get(key)?;
        if *expires > Instant::now() {
            return Some(data.clone());
        }
        self.bytes -= data.len();
        self.entries.pop(key);
        None
    }
}

fn catalogue_response(data: Bytes) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], data).into_response()
}

pub(super) enum LobbyRead {
    PlayerSummary(Uuid),
    Directory {
        play_mode: Option<String>,
        state: Option<String>,
        limit: usize,
    },
}

impl LobbyRead {
    fn key(&self, viewer: Uuid) -> (Uuid, String) {
        match self {
            // SQL permits self-reads even when the player is no longer public.
            Self::PlayerSummary(player) => (
                *player,
                if *player == viewer {
                    "summary:self"
                } else {
                    "summary:public"
                }
                .to_owned(),
            ),
            Self::Directory {
                play_mode,
                state,
                limit,
            } => (
                viewer,
                format!(
                    "events:{}:{}:{limit}",
                    play_mode.as_deref().unwrap_or("*"),
                    state.as_deref().unwrap_or("lobby")
                ),
            ),
        }
    }

    fn fetch(&self, config: &ApiConfig, token: &str) -> Result<ApiResponse<Value>, ActorError> {
        let client = config.actor()?;
        match self {
            Self::PlayerSummary(player) => client.authenticated_rpc(
                token,
                "read_player_public_summary",
                &json!({ "p_player": player }),
            ),
            Self::Directory {
                play_mode,
                state,
                limit,
            } => client.authenticated_rpc(
                token,
                "read_tables_directory",
                &json!({
                    "p_play_mode": play_mode, "p_state": state, "p_limit": limit,
                }),
            ),
        }
    }

    fn cached(&self, cache: &SharedReadCache, viewer: Uuid, key: &(Uuid, String)) -> Option<Value> {
        let mut data = cache.get_account_json(key.0, &key.1)?;
        if matches!(self, Self::PlayerSummary(_)) {
            data["viewerAccountId"] = json!(viewer);
        }
        Some(data)
    }

    fn store(&self, cache: &SharedReadCache, fill: EventFill, viewer: Uuid, data: &Value) {
        let mut value = data.clone();
        let ttl = match self {
            Self::PlayerSummary(player) => {
                // Fail closed on new fields until their viewer semantics are reviewed.
                if value["viewerAccountId"] != json!(viewer)
                    || value["person"]["id"] != json!(player)
                {
                    return;
                }
                let Some(fields) = value.as_object_mut() else {
                    return;
                };
                fields.remove("viewerAccountId");
                if !fields.keys().all(|field| {
                    matches!(
                        field.as_str(),
                        "person"
                            | "cardArtProfile"
                            | "selectedBadge"
                            | "supporter"
                            | "supporterTier"
                            | "highestRank"
                            | "ranks"
                            | "record"
                    )
                }) {
                    return;
                }
                PLAYER_SUMMARY_TTL
            }
            Self::Directory { .. } => DIRECTORY_TTL,
        };
        cache.store_account_json(fill.key, value, ttl, Some(fill.changes));
    }
}

// Only use the blocking side of this runtime. Each admitted read has a
// reserved worker even when the general pool and its queue are saturated.
// Like the HTTP connection pool, this is shared across catalog reloads.
static LOBBY_POOL: std::sync::LazyLock<std::io::Result<tokio::runtime::Runtime>> =
    std::sync::LazyLock::new(|| {
        tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(LOBBY_READ_MAX_CONCURRENT)
            .thread_name("lobby-read")
            .thread_stack_size(16 * 1024 * 1024)
            .build()
    });

impl ApiState {
    pub(super) async fn blocking_lobby_value<T, F>(
        &self,
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
        work: F,
    ) -> Result<T, ()>
    where
        T: Send + 'static,
        F: FnOnce(&ApiConfig) -> T + Send + 'static,
    {
        // Cache-disabled routers do not acquire lobby slots.
        let Some(permit) = permit else {
            return self.blocking_value(work).await;
        };
        let pool = LOBBY_POOL.as_ref().map_err(|_| ())?;
        self.run_admitted(pool.handle(), permit, work).await
    }

    pub(super) async fn blocking_lobby<F>(
        &self,
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
        work: F,
    ) -> Response
    where
        F: FnOnce(&ApiConfig) -> Response + Send + 'static,
    {
        self.blocking_lobby_value(permit, work)
            .await
            .unwrap_or_else(|()| unavailable())
    }

    pub(super) async fn shop_read(&self, token: String, code: Option<String>) -> Response {
        let cache = self.read_cache.clone();
        let key = code
            .as_deref()
            .unwrap_or("")
            .trim_matches(' ')
            .to_ascii_uppercase();
        let mut guard = None;
        let mut stale = None;
        let mut generation = 0;
        let mut checked = None;
        if cache.enabled {
            let (actor, version) = match self
                .lobby_check(&token, "read_my_shop_version", json!({}))
                .await
            {
                Ok(ApiResponse::Success { data })
                    if data.shared
                        && data.actor.state() == ActorState::Active
                        && data.actor.account().is_some() =>
                {
                    (data.actor, data.version)
                }
                Ok(ApiResponse::Fail { .. } | ApiResponse::Success { .. }) => {
                    return fail(StatusCode::CONFLICT, "account", "unavailable");
                }
                Ok(ApiResponse::Error { .. }) => return unavailable(),
                Err(e) => return actor_error(e),
            };
            if let Err(e) = actor.ensure_unexpired() {
                return actor_error(e);
            }
            let lookup = || {
                let shop = cache.supply_shop.lock().ok()?;
                let entry = shop.entries.get(&key)?;
                (entry.version == version && entry.fresh_until > Instant::now())
                    .then(|| entry.value.clone())
            };
            if let Some(hit) = lookup() {
                return catalogue_response(hit);
            }
            let Ok(fill) = cache
                .acquire_fill(Uuid::nil(), &format!("shop:{key}"))
                .await
            else {
                return unavailable();
            };
            guard = Some(fill);
            if let Err(e) = actor.ensure_unexpired() {
                return actor_error(e);
            }
            if let Some(hit) = lookup() {
                return catalogue_response(hit);
            }
            if let Ok(shop) = cache.supply_shop.lock() {
                generation = shop.generation;
                stale = shop
                    .entries
                    .get(&key)
                    .filter(|entry| entry.version == version && entry.stale_until > Instant::now())
                    .map(|entry| entry.value.clone());
            }
            checked = Some((actor, version));
        }
        let Ok(permit) = cache.acquire_lobby_read_permit().await else {
            return unavailable();
        };
        self.blocking_lobby(permit, move |config| {
            let _guard = guard;
            let result = config.actor().and_then(|c| {
                c.authenticated_rpc_bounded(
                    &token,
                    "read_my_supply_shop",
                    &json!({"p_set_code":code}),
                    4 * 1024 * 1024,
                )
            });
            if let Some((actor, version)) = checked {
                if let Err(e) = actor.ensure_unexpired() {
                    return actor_error(e);
                }
                if let Ok(ApiResponse::Success { data }) = &result
                    && let Ok(value) = serde_json::to_vec(&ApiResponse::Success { data })
                {
                    let value = Bytes::from(value);
                    if let Ok(mut shop) = cache.supply_shop.lock()
                        && shop.generation == generation
                    {
                        if shop.entries.len() >= 16 && !shop.entries.contains_key(&key) {
                            shop.entries.retain(|k, _| k.is_empty());
                        }
                        let now = Instant::now();
                        shop.entries.insert(
                            key,
                            SupplyShopEntry {
                                version,
                                fresh_until: now + SUPPLY_SHOP_FRESH_TTL,
                                stale_until: now + SUPPLY_SHOP_STALE_TTL,
                                value: value.clone(),
                            },
                        );
                    }
                    return catalogue_response(value);
                }
                if let Some(value) = stale
                    && matches!(
                        result,
                        Ok(ApiResponse::Error { .. })
                            | Err(ActorError::Unavailable | ActorError::UnavailableCause { .. })
                    )
                    && cache
                        .supply_shop
                        .lock()
                        .is_ok_and(|shop| shop.generation == generation)
                {
                    return catalogue_response(value);
                }
            }
            feature_routes::relay_rpc_value(result, &[], StatusCode::OK)
        })
        .await
    }

    pub(super) async fn live_caller(&self, token: &str) -> Result<RequestActor, ActorError> {
        self.resolve_session(token.to_owned()).await
    }

    pub(super) async fn format_page(
        &self,
        token: &str,
        after: Option<Uuid>,
        limit: usize,
    ) -> Result<ApiResponse<FormatPage>, ActorError> {
        self.batched_check(
            self.read_cache.format_checks.clone(),
            (Sha256::digest(token.as_bytes()).into(), after, limit),
            token,
            move |config, bearer| config.actor()?.formats(bearer, after, limit),
        )
        .await
    }

    pub(super) async fn lobby_check(
        &self,
        token: &str,
        rpc: &'static str,
        args: Value,
    ) -> Result<ApiResponse<LobbyProjection>, ActorError> {
        let key = (
            Sha256::digest(token.as_bytes()).into(),
            Sha256::digest(format!("{rpc}:{args}").as_bytes()).into(),
        );
        self.batched_check(
            self.read_cache.lobby_checks.clone(),
            key,
            token,
            move |config, bearer| {
                config
                    .actor_with_timeout(INTERACTIVE_TIMEOUT)?
                    .lobby_projection(bearer, rpc, &args)
            },
        )
        .await
    }

    async fn directory_read(
        &self,
        token: String,
        read: LobbyRead,
        mut args: Value,
    ) -> Result<ApiResponse<Value>, ActorError> {
        const RPC: &str = "read_my_directory_projection";
        let checked = match self.lobby_check(&token, RPC, args.clone()).await? {
            ApiResponse::Success { data } => data,
            ApiResponse::Fail { data } => return Ok(ApiResponse::Fail { data }),
            ApiResponse::Error { .. } => return Err(ActorError::Unavailable),
        };
        let viewer = checked.actor.account().ok_or(ActorError::Unauthorized)?;
        let cache = self.read_cache.clone();
        let scope = if checked.shared { Uuid::nil() } else { viewer };
        let mut key = read.key(scope);
        key.1.push_str(&format!(":{}", checked.version));
        let mut fill = None;
        if checked.actor.state() == ActorState::Active {
            let hit = || cache.get_account_json(key.0, &key.1);
            let mut cached = hit();
            if cached.is_none() {
                fill = Some(
                    cache
                        .acquire_event_fill(key.0, &key.1)
                        .await
                        .map_err(|()| ActorError::Unavailable)?,
                );
                cached = hit();
            }
            checked.actor.ensure_unexpired()?;
            if let Some(data) = cached {
                return Ok(ApiResponse::Success { data });
            }
        }
        let permit = cache
            .acquire_lobby_read_permit()
            .await
            .map_err(|()| ActorError::Unavailable)?;
        args["p_fill"] = json!(true);
        self.blocking_lobby_value(permit, move |config| {
            let mut observed = match config.actor()?.lobby_projection(&token, RPC, &args)? {
                ApiResponse::Success { data } => data,
                ApiResponse::Fail { data } => return Ok(ApiResponse::Fail { data }),
                ApiResponse::Error { .. } => return Err(ActorError::Unavailable),
            };
            if observed.actor.account() != Some(viewer) {
                return Err(ActorError::Unauthorized);
            }
            let data = observed.projection.take();
            let events = data["events"].as_array().ok_or(ActorError::Unavailable)?;
            if let Some(fill) = fill
                && observed.actor.state() == ActorState::Active
                && observed.shared == checked.shared
                && observed.version == checked.version
                && (!checked.shared
                    || events.iter().all(|e| {
                        e["visibility"] == "open"
                            && e["is_member"] != true
                            && e["is_host"] != true
                            && e["has_friend_in_lobby"] != true
                            && e["participants_preview"]
                                .as_array()
                                .is_some_and(|rows| rows.iter().all(|p| p["is_self"] != true))
                    }))
            {
                read.store(&cache, fill, scope, &data);
            }
            Ok(ApiResponse::Success { data })
        })
        .await
        .map_err(|()| ActorError::Unavailable)?
    }

    /// Validate each caller before looking up or populating a public page.
    /// Release the auth slot before waiting on the fill or acquiring a read slot.
    pub(super) async fn catalogue_read<T, F>(
        &self,
        token: String,
        mut key: String,
        ttl: Duration,
        fetch: F,
        policy: CataloguePolicy<T>,
        render: fn(Result<ApiResponse<T>, ActorError>) -> Response,
    ) -> Response
    where
        T: Serialize + 'static,
        F: FnOnce(ActorClient, &str) -> Result<ApiResponse<T>, ActorError> + Send + 'static,
    {
        let cache = self.read_cache.clone();
        let mut guard = None;
        let mut formats = None;
        if cache.is_enabled() {
            let actor = match self.live_caller(&token).await {
                Ok(actor) => actor,
                Err(e) => return session_error(e),
            };
            match actor.state() {
                // A pilot grant or an older database has no public scope.
                ActorState::Active
                    if matches!(policy, CataloguePolicy::ByFormat(_))
                        && actor.public_formats.is_none() => {}
                ActorState::Active if actor.account().is_some() => {
                    if let CataloguePolicy::ByFormat(_) = policy {
                        formats = actor.public_formats.clone();
                        key = json!([key, formats.as_deref()]).to_string();
                    }
                    let lookup = || cache.catalogue_pages.lock().ok()?.get(&key);
                    let mut hit = lookup();
                    if hit.is_none() {
                        let Ok(fill) = cache.acquire_fill(Uuid::nil(), &key).await else {
                            return unavailable();
                        };
                        guard = Some(fill);
                        hit = lookup();
                    }
                    if let Err(e) = actor.ensure_unexpired() {
                        return actor_error(e);
                    }
                    if let Some(data) = hit {
                        return catalogue_response(data);
                    }
                }
                // Preserve caller RLS for pending deletion without consuming
                // a shared entry or obtaining a fill guard to publish one.
                ActorState::DeletionPending => {}
                _ => return fail(StatusCode::CONFLICT, "account", "unavailable"),
            }
        }
        let Ok(permit) = cache.acquire_lobby_read_permit().await else {
            return unavailable();
        };
        self.blocking_lobby(permit, move |config| {
            let mut result = config.actor().and_then(|client| fetch(client, &token));
            if let Ok(ApiResponse::Success { data }) = &mut result
                // Strip the fill-only scope even for caller-only responses.
                && match policy {
                    CataloguePolicy::Public(public) => public(data),
                    CataloguePolicy::ByFormat(public) => public(data, formats.as_deref()),
                }
                && guard.is_some()
                && let Ok(encoded) = serde_json::to_vec(&ApiResponse::Success { data })
            {
                let page = Bytes::from(encoded);
                if let Ok(mut pages) = cache.catalogue_pages.lock() {
                    pages.insert(key, page.clone(), ttl);
                }
                return catalogue_response(page);
            }
            render(result)
        })
        .await
    }

    // Batch only requests already waiting when the check starts. Joining a
    // database snapshot in progress could hide a write or revocation that
    // committed before the later request arrived.
    async fn batched_check<K, V, F>(
        &self,
        pending: PendingChecks<K, V>,
        key: K,
        token: &str,
        check_caller: F,
    ) -> Result<V, ActorError>
    where
        K: Copy + Eq + std::hash::Hash + Send + 'static,
        V: Clone + Send + Sync + 'static,
        F: FnOnce(&ApiConfig, &str) -> Result<V, ActorError> + Send + 'static,
    {
        let check = {
            let mut checks = pending.lock().map_err(|_| ActorError::Unavailable)?;
            if let Some(check) = checks.get(&key).and_then(std::sync::Weak::upgrade) {
                check
            } else {
                if checks.len() >= MAX_CONCURRENT_REQUESTS {
                    checks.retain(|_, check| check.strong_count() != 0);
                    if checks.len() >= MAX_CONCURRENT_REQUESTS {
                        return Err(ActorError::Unavailable);
                    }
                }
                let check = Arc::new(tokio::sync::OnceCell::new());
                checks.insert(key, Arc::downgrade(&check));
                check
            }
        };
        check
            .get_or_init(|| async {
                tokio::task::yield_now().await;
                let permit = self
                    .read_cache
                    .acquire_lobby_read_permit()
                    .await
                    .map_err(|()| ActorError::Unavailable)?;
                let token = token.to_owned();
                let current = Arc::downgrade(&check);
                self.blocking_lobby_value(permit, move |config| {
                    {
                        let mut checks = pending.lock().map_err(|_| ActorError::Unavailable)?;
                        if checks.get(&key).is_some_and(|entry| entry.ptr_eq(&current)) {
                            checks.remove(&key);
                        }
                    }
                    check_caller(config, &token)
                })
                .await
                .map_err(|()| ActorError::Unavailable)?
            })
            .await
            .clone()
    }

    async fn uncached_owner_read(&self, token: String, read: OwnerRead) -> Response {
        let Ok(permit) = self.read_cache.acquire_lobby_read_permit().await else {
            return unavailable();
        };
        self.blocking_lobby(permit, move |config| match read {
            OwnerRead::Page { kind, after, limit } => {
                let client = match config.actor() {
                    Ok(c) => c,
                    Err(e) => return actor_error(e),
                };
                match kind {
                    OwnerPage::Inventory => projection(client.inventory(&token, after, limit)),
                    OwnerPage::Cosmetics => {
                        projection(client.cosmetic_catalogue(&token, after, limit))
                    }
                    OwnerPage::Quests => {
                        economy_routes::projection(client.quests(&token, after, limit), None)
                    }
                    OwnerPage::Ranks { format, season } => economy_routes::projection(
                        client.ranks(&token, after, limit, format, season),
                        None,
                    ),
                }
            }
            OwnerRead::Account => projection(config.actor().and_then(|c| c.account(&token))),
            OwnerRead::Decks { after, limit } => projection(
                config
                    .actor()
                    .and_then(|c| c.deck_library(&token, after, limit)),
            ),
        })
        .await
    }

    pub(super) async fn owner_read(&self, token: String, read: OwnerRead) -> Response {
        let cache = self.read_cache.clone();
        if !cache.is_enabled() {
            return self.uncached_owner_read(token, read).await;
        }
        // Release the validation slot before waiting for another fill.
        let (actor, version) = match self
            .batched_check(
                cache.pending_proofs.clone(),
                (Sha256::digest(token.as_bytes()).into(), read),
                &token,
                move |config, bearer| config.actor()?.projection_version(bearer, read),
            )
            .await
        {
            Ok(Some(context)) => context,
            Ok(None) => {
                cache.invalidate_token(&token);
                return fail(StatusCode::CONFLICT, "account", "unavailable");
            }
            Err(e) => return actor_error(e),
        };
        if actor.state() != ActorState::Active {
            cache.invalidate_token(&token);
            return self.uncached_owner_read(token, read).await;
        }
        let Some(account) = actor.account() else {
            return unavailable();
        };
        let key = read.key(&version);
        if let Some(value) = cache.get_account_json(account, &key) {
            return match actor.ensure_unexpired() {
                Ok(()) => success(value),
                Err(e) => actor_error(e),
            };
        }
        let Ok(guard) = cache.acquire_fill(account, &key).await else {
            return unavailable();
        };
        if let Err(e) = actor.ensure_unexpired() {
            return actor_error(e);
        }
        if let Some(value) = cache.get_account_json(account, &key) {
            return success(value);
        }
        let Ok(permit) = cache.acquire_lobby_read_permit().await else {
            return unavailable();
        };
        self.blocking_lobby(permit, move |config| {
            let _guard = guard;
            match config
                .actor()
                .and_then(|c| c.versioned_projection(&token, read, &actor))
            {
                Ok((observed, value)) => {
                    if observed == version {
                        cache.put_account_json(account, key, value.clone(), OWNER_TTL);
                    }
                    success(value)
                }
                Err(e) => actor_error(e),
            }
        })
        .await
    }

    pub(super) async fn lobby_rpc(
        &self,
        token: String,
        read: LobbyRead,
    ) -> Result<ApiResponse<Value>, ActorError> {
        let cache = self.read_cache.clone();
        let checked = if cache.is_enabled() {
            match &read {
                LobbyRead::Directory {
                    play_mode,
                    state,
                    limit,
                } => {
                    let args = json!({"p_play_mode":play_mode,"p_state":state.as_deref().unwrap_or("lobby"),"p_limit":limit,"p_fill":false});
                    return self.directory_read(token, read, args).await;
                }
                LobbyRead::PlayerSummary(player) => {
                    // Validate both identities in one snapshot before consulting
                    // the local cache, including after a remote deletion.
                    match self
                        .lobby_check(
                            &token,
                            "read_player_summary_access",
                            json!({"p_player":player}),
                        )
                        .await?
                    {
                        ApiResponse::Success { data } => Some(data),
                        ApiResponse::Fail { data } => return Ok(ApiResponse::Fail { data }),
                        ApiResponse::Error { .. } => return Err(ActorError::Unavailable),
                    }
                }
            }
        } else {
            None
        };
        let fill = if let Some(checked) = checked
            && checked.shared
            && checked.actor.state() == ActorState::Active
            && let Some(viewer) = checked.actor.account()
        {
            let mut key = read.key(viewer);
            key.1.push_str(&format!(":{}", checked.version));
            checked.actor.ensure_unexpired()?;
            if let Some(data) = read.cached(&cache, viewer, &key) {
                return Ok(ApiResponse::Success { data });
            }
            let fill = cache.acquire_event_fill(key.0, &key.1).await;
            checked.actor.ensure_unexpired()?;
            if let Some(data) = read.cached(&cache, viewer, &key) {
                return Ok(ApiResponse::Success { data });
            }
            Some((viewer, fill.map_err(|()| ActorError::Unavailable)?))
        } else {
            None
        };
        let permit = cache
            .acquire_lobby_read_permit()
            .await
            .map_err(|()| ActorError::Unavailable)?;
        self.blocking_lobby_value(permit, move |config| {
            let result = read.fetch(config, &token);
            if let Some((viewer, fill)) = fill
                && let Ok(ApiResponse::Success { data }) = &result
            {
                read.store(&cache, fill, viewer, data);
            }
            result
        })
        .await
        .map_err(|()| ActorError::Unavailable)?
    }
}

struct AccountEntry {
    fresh_until: Instant,
    stale_until: Instant,
    value: Value,
    changes: Option<EventChanges>,
}

pub(super) struct EventFill {
    key: (Uuid, String),
    _guard: tokio::sync::OwnedMutexGuard<()>,
    changes: EventChanges,
}

// Supervisors outlive routers during catalog reloads. Only invalidations, never
// viewer data or credentials, travel on this bounded process-local channel.
#[derive(Clone, Debug)]
pub(crate) enum EventChange {
    Key(Arc<str>),
    Message(Uuid),
    Directory,
    Player(Uuid),
    Ranks,
    Running,
    Sweep { scheduled: bool, expired: bool },
}

static EVENT_CHANGES: std::sync::LazyLock<tokio::sync::broadcast::Sender<EventChange>> =
    std::sync::LazyLock::new(|| tokio::sync::broadcast::channel(256).0);

impl EventChange {
    pub(crate) fn event(id: Uuid) -> Self {
        Self::Key(format!("event:{id}").into())
    }

    pub(crate) fn publish(self) {
        let _ = EVENT_CHANGES.send(self);
    }

    fn affects(&self, scope: Uuid, key: &str, view: &Value) -> bool {
        if key.starts_with("summary:") {
            return matches!(self, Self::Player(id) if *id == scope) || matches!(self, Self::Ranks);
        }
        if key.starts_with("events:") {
            // Membership, visibility and ordering can change even when the
            // affected event was absent from this viewer's previous page.
            return matches!(
                self,
                Self::Directory
                    | Self::Key(_)
                    | Self::Running
                    | Self::Sweep { .. }
                    | Self::Player(_)
            );
        }
        let event = &view["event"];
        match self {
            Self::Player(id) => {
                let id = id.to_string();
                event["host_account_id"] == id
                    || view["participants"]
                        .as_array()
                        .is_some_and(|rows| rows.iter().any(|row| row["account_id"] == id))
            }
            Self::Directory | Self::Ranks => false,
            Self::Key(target) => {
                target.as_ref() == key
                    || key
                        .strip_prefix(target.as_ref())
                        .is_some_and(|s| s.starts_with(':'))
            }
            // The reaction RPC identifies the message, not its event.
            Self::Message(message) => {
                let id = message.to_string();
                view["messages"]
                    .as_array()
                    .is_some_and(|messages| messages.iter().any(|m| m["id"] == id))
            }
            Self::Running => event["state"] == "running",
            // The scheduled RPC also sweeps running tournaments, without
            // including those changes in its collection and expiry counters.
            Self::Sweep { scheduled, expired } => {
                (*scheduled && event["origin"] == "system_scheduled")
                    || (*expired
                        && event["state"] == "lobby"
                        && !event["lobby_expires_at"].is_null())
                    || (event["state"] == "running"
                        && event["tournament_structure"] != "single_match")
            }
        }
    }
}

impl AccountEntry {
    fn invalidated(&mut self, scope: Uuid, key: &str) -> bool {
        use tokio::sync::broadcast::error::TryRecvError;
        let Some(changes) = &mut self.changes else {
            return false;
        };
        loop {
            match changes.try_recv() {
                Ok(change) if !change.affects(scope, key, &self.value) => continue,
                Err(TryRecvError::Empty) => return false,
                // A lagging reader must refresh if it missed any invalidations.
                Ok(_) | Err(_) => return true,
            }
        }
    }
}

pub(super) enum AccountJsonLookup {
    Fresh(Value),
    Stale(Value),
    Miss,
}
type PresentationCache =
    Arc<Mutex<lru::LruCache<Uuid, (Instant, Vec<Uuid>, crate::player_wire::PlayerPresentation)>>>;
type CardSummaryCache = Arc<Mutex<lru::LruCache<Uuid, (Instant, CardSummary)>>>;
type PrintingSummaryCache = Arc<Mutex<lru::LruCache<Uuid, (Instant, PrintingSummary)>>>;

struct SupplyShopEntry {
    version: String,
    fresh_until: Instant,
    stale_until: Instant,
    value: Bytes,
}

#[derive(Default)]
struct SupplyShopCache {
    generation: u64,
    entries: HashMap<String, SupplyShopEntry>,
}

struct CrucibleManifestEntry {
    fresh_until: Instant,
    stale_until: Instant,
    value: Value,
}

pub(super) enum CrucibleManifestLookup {
    Fresh(Value),
    Stale(Value),
    Miss,
}

#[derive(Clone)]
pub(super) struct SharedReadCache {
    enabled: bool,
    pub(super) sessions: session_flights::SessionFlights,
    verified_tokens: Option<crate::actor::VerifiedActorCache>,
    supply_shop: Arc<Mutex<SupplyShopCache>>,
    crucible_manifest: Arc<Mutex<Option<CrucibleManifestEntry>>>,
    crucible_manifest_fill: Arc<Mutex<()>>,
    metadata_printings: JsonItemCache,
    metadata_definitions: JsonItemCache,
    catalogue_cards: CardSummaryCache,
    catalogue_printings: PrintingSummaryCache,
    shared_json: SharedJsonCache,
    catalogue_pages: Arc<Mutex<CataloguePages>>,
    account_json: AccountJsonCache,
    player_summaries: AccountJsonCache,
    fills: Arc<Mutex<FillLocks>>,
    pending_proofs: OwnerChecks,
    lobby_checks: LobbyChecks,
    format_checks: FormatChecks,
    event_changes: tokio::sync::broadcast::Sender<EventChange>,
    pub(super) lobby_read_permits: Arc<tokio::sync::Semaphore>,
    match_presentations: PresentationCache,
}

impl SharedReadCache {
    pub(super) fn new(
        enabled: bool,
        verified_tokens: Option<crate::actor::VerifiedActorCache>,
    ) -> Self {
        Self::with_admission(
            enabled,
            verified_tokens,
            session_flights::SessionFlights::default(),
            Arc::new(tokio::sync::Semaphore::new(LOBBY_READ_MAX_CONCURRENT)),
        )
    }

    pub(super) fn with_admission(
        enabled: bool,
        verified_tokens: Option<crate::actor::VerifiedActorCache>,
        sessions: session_flights::SessionFlights,
        lobby_read_permits: Arc<tokio::sync::Semaphore>,
    ) -> Self {
        let item_cap = NonZeroUsize::new(CARD_ITEM_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        let json_cap = NonZeroUsize::new(SHARED_JSON_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        let account_json_cap =
            NonZeroUsize::new(ACCOUNT_JSON_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        let presentation_cap =
            NonZeroUsize::new(PRESENTATION_CACHE_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        Self {
            enabled,
            sessions,
            verified_tokens: if enabled {
                Some(verified_tokens.unwrap_or_else(crate::actor::VerifiedActorCache::new))
            } else {
                None
            },
            supply_shop: Default::default(),
            crucible_manifest: Arc::new(Mutex::new(None)),
            crucible_manifest_fill: Arc::new(Mutex::new(())),
            metadata_printings: Arc::new(Mutex::new(lru::LruCache::new(item_cap))),
            metadata_definitions: Arc::new(Mutex::new(lru::LruCache::new(item_cap))),
            catalogue_cards: Arc::new(Mutex::new(lru::LruCache::new(item_cap))),
            catalogue_printings: Arc::new(Mutex::new(lru::LruCache::new(item_cap))),
            shared_json: Arc::new(Mutex::new(lru::LruCache::new(json_cap))),
            catalogue_pages: Arc::new(Mutex::new(CataloguePages {
                entries: lru::LruCache::new(json_cap),
                bytes: 0,
            })),
            account_json: Arc::new(Mutex::new(lru::LruCache::new(account_json_cap))),
            player_summaries: Arc::new(Mutex::new(lru::LruCache::new(
                NonZeroUsize::new(PLAYER_SUMMARY_CAPACITY).unwrap_or(NonZeroUsize::MIN),
            ))),
            event_changes: EVENT_CHANGES.clone(),
            fills: Default::default(),
            pending_proofs: Default::default(),
            lobby_checks: Default::default(),
            format_checks: Default::default(),
            lobby_read_permits,
            match_presentations: Arc::new(Mutex::new(lru::LruCache::new(presentation_cap))),
        }
    }

    #[cfg(test)]
    pub(super) fn isolate_event_changes(&mut self) {
        // Parallel route fixtures model independent backends.
        self.event_changes = tokio::sync::broadcast::channel(256).0;
    }

    #[cfg(test)]
    pub(super) fn disabled() -> Self {
        Self::new(false, None)
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[cfg(test)]
    pub(super) fn record_actor(&self, token: &str, actor: &RequestActor) {
        if let Some(cache) = &self.verified_tokens {
            cache.put(token, actor);
        }
    }

    pub(super) fn invalidate_token(&self, token: &str) {
        self.sessions.invalidate(token, || self.forget_actor(token));
    }

    pub(super) fn forget_actor(&self, token: &str) {
        if let Some(cache) = &self.verified_tokens {
            cache.invalidate(token);
        }
    }

    /// Pure in-memory verified-actor lookup for the async hot path.
    /// Returns `Some(account_id)` only when `token` is already verified in RAM
    /// and strictly unexpired; misses fall through to blocking actor resolution.
    pub(super) fn cached_account_id(&self, token: &str) -> Option<Uuid> {
        if !self.enabled {
            return None;
        }
        let actor = self.verified_tokens.as_ref()?.get(token)?;
        let account_id = actor.account()?;
        actor.ensure_unexpired().ok()?;
        Some(account_id)
    }

    /// Resolve and memoize a verified `RequestActor` for at most 60 seconds
    /// (never past the verified JWT expiry), returning typed `ActorError`.
    pub(super) fn resolve_actor_result(
        &self,
        config: &ApiConfig,
        token: &str,
    ) -> Result<RequestActor, ActorError> {
        if let Some(cache) = &self.verified_tokens
            && let Some(actor) = cache.get(token)
        {
            return Ok(actor);
        }
        let actor = config.actor()?.resolve(token)?;
        if let Some(cache) = &self.verified_tokens {
            cache.put(token, &actor);
        }
        Ok(actor)
    }

    /// Resolve and memoize a verified `RequestActor` for at most 30 seconds
    /// (never past the verified JWT expiry). When the cache is disabled (unit
    /// test fixtures), every call resolves fresh against `read_current_session`.
    #[allow(
        clippy::result_large_err,
        reason = "Return the existing Axum rejection directly so route handlers preserve its response."
    )]
    pub(super) fn resolve_actor(
        &self,
        config: &ApiConfig,
        token: &str,
    ) -> Result<RequestActor, Response> {
        self.resolve_actor_result(config, token)
            .map_err(actor_error)
    }

    /// Confirm the bearer represents a verified active Spellwake account before
    /// returning a shared cached payload, returning the caller's `account_id`.
    #[allow(
        clippy::result_large_err,
        reason = "Return the existing Axum rejection directly so route handlers preserve its response."
    )]
    pub(super) fn verify_active_caller_account(
        &self,
        config: &ApiConfig,
        token: &str,
    ) -> Result<Uuid, Response> {
        let actor = self.resolve_actor(config, token)?;
        let Some(account_id) = actor.account() else {
            return Err(fail(StatusCode::CONFLICT, "account", "unavailable"));
        };
        actor.ensure_unexpired().map_err(actor_error)?;
        Ok(account_id)
    }

    /// Confirm the bearer represents a verified active Spellwake account before
    /// returning a shared cached payload. Valid tokens are memoized for at most
    /// 30 seconds (never past the verified JWT expiry).
    #[allow(
        clippy::result_large_err,
        reason = "Return the existing Axum rejection directly so route handlers preserve its response."
    )]
    pub(super) fn verify_active_caller(
        &self,
        config: &ApiConfig,
        token: &str,
    ) -> Result<(), Response> {
        self.verify_active_caller_account(config, token).map(|_| ())
    }

    pub(super) fn invalidate_supply_shop(&self) {
        if let Ok(mut guard) = self.supply_shop.lock() {
            guard.generation = guard.generation.wrapping_add(1);
            guard.entries.clear();
        }
        self.invalidate_crucible_manifest();
    }

    pub(super) fn lookup_crucible_manifest(&self) -> CrucibleManifestLookup {
        if !self.enabled {
            return CrucibleManifestLookup::Miss;
        }
        let now = Instant::now();
        let Ok(mut guard) = self.crucible_manifest.lock() else {
            return CrucibleManifestLookup::Miss;
        };
        match guard.as_ref() {
            Some(entry) if entry.fresh_until > now => {
                CrucibleManifestLookup::Fresh(entry.value.clone())
            }
            Some(entry) if entry.stale_until > now => {
                CrucibleManifestLookup::Stale(entry.value.clone())
            }
            Some(_) => {
                *guard = None;
                CrucibleManifestLookup::Miss
            }
            None => CrucibleManifestLookup::Miss,
        }
    }

    pub(super) fn put_crucible_manifest(&self, value: Value) {
        self.put_crucible_manifest_with_ttl(
            value,
            CRUCIBLE_MANIFEST_FRESH_TTL,
            CRUCIBLE_MANIFEST_STALE_TTL,
        );
    }

    pub(super) fn put_crucible_manifest_with_ttl(
        &self,
        value: Value,
        fresh_ttl: Duration,
        stale_ttl: Duration,
    ) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        if let Ok(mut guard) = self.crucible_manifest.lock() {
            *guard = Some(CrucibleManifestEntry {
                fresh_until: now + fresh_ttl,
                stale_until: now + stale_ttl.max(fresh_ttl),
                value,
            });
        }
    }

    pub(super) fn invalidate_crucible_manifest(&self) {
        if let Ok(mut guard) = self.crucible_manifest.lock() {
            *guard = None;
        }
    }

    pub(super) fn crucible_manifest_fill_lock(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.crucible_manifest_fill)
    }

    pub(super) fn get_metadata_printings(
        &self,
        ids: &[Uuid],
        formats: &[String],
    ) -> (Vec<(Uuid, Value)>, Vec<Uuid>) {
        get_metadata(&self.metadata_printings, self.enabled, ids, formats)
    }

    pub(super) fn get_metadata_definitions(
        &self,
        ids: &[Uuid],
        formats: &[String],
    ) -> (Vec<(Uuid, Value)>, Vec<Uuid>) {
        get_metadata(&self.metadata_definitions, self.enabled, ids, formats)
    }

    pub(super) fn put_metadata_printings(&self, items: &[(Uuid, MetadataEntry)]) {
        put_many(&self.metadata_printings, self.enabled, items);
    }

    pub(super) fn put_metadata_definitions(&self, items: &[(Uuid, MetadataEntry)]) {
        put_many(&self.metadata_definitions, self.enabled, items);
    }

    pub(super) fn get_catalogue_cards(
        &self,
        ids: &[Uuid],
    ) -> (Vec<(Uuid, CardSummary)>, Vec<Uuid>) {
        get_many(&self.catalogue_cards, self.enabled, ids)
    }

    pub(super) fn get_catalogue_printings(
        &self,
        ids: &[Uuid],
    ) -> (Vec<(Uuid, PrintingSummary)>, Vec<Uuid>) {
        get_many(&self.catalogue_printings, self.enabled, ids)
    }

    pub(super) fn put_catalogue_cards(&self, items: &[(Uuid, CardSummary)]) {
        put_many(&self.catalogue_cards, self.enabled, items);
    }

    pub(super) fn put_catalogue_printings(&self, items: &[(Uuid, PrintingSummary)]) {
        put_many(&self.catalogue_printings, self.enabled, items);
    }

    pub(super) fn get_shared_json(&self, key: &str) -> Option<Value> {
        if !self.enabled {
            return None;
        }
        let now = Instant::now();
        let Ok(mut guard) = self.shared_json.lock() else {
            return None;
        };
        if let Some((expires_at, value)) = guard.get(key) {
            if *expires_at > now {
                return Some(value.clone());
            }
            guard.pop(key);
        }
        None
    }

    pub(super) fn put_shared_json(&self, key: String, value: Value, ttl: Duration) {
        if !self.enabled || ttl.is_zero() {
            return;
        }
        if let Ok(mut guard) = self.shared_json.lock() {
            guard.put(key, (Instant::now() + ttl, value));
        }
    }

    fn entries_for(&self, key: &str) -> &AccountJsonCache {
        if key.starts_with("summary:") {
            &self.player_summaries
        } else {
            &self.account_json
        }
    }

    pub(super) fn lookup_account_json(&self, account_id: Uuid, key: &str) -> AccountJsonLookup {
        if !self.enabled {
            return AccountJsonLookup::Miss;
        }
        let now = Instant::now();
        let Ok(mut guard) = self.entries_for(key).lock() else {
            return AccountJsonLookup::Miss;
        };
        let lookup = (account_id, key.to_owned());
        if let Some(entry) = guard.get_mut(&lookup) {
            if entry.stale_until > now && !entry.invalidated(account_id, key) {
                if entry.fresh_until > now {
                    return AccountJsonLookup::Fresh(entry.value.clone());
                }
                return AccountJsonLookup::Stale(entry.value.clone());
            }
            guard.pop(&lookup);
        }
        AccountJsonLookup::Miss
    }

    pub(super) fn get_account_json(&self, account_id: Uuid, key: &str) -> Option<Value> {
        match self.lookup_account_json(account_id, key) {
            AccountJsonLookup::Fresh(value) => Some(value),
            AccountJsonLookup::Stale(value) => {
                // If all concurrent lobby DB refresh slots are saturated, serve the
                // recently verified stale snapshot immediately instead of queueing.
                if self.lobby_read_permits.available_permits() == 0 {
                    Some(value)
                } else {
                    None
                }
            }
            AccountJsonLookup::Miss => None,
        }
    }

    #[cfg(test)]
    fn get_account_json_any(&self, account_id: Uuid, key: &str) -> Option<Value> {
        match self.lookup_account_json(account_id, key) {
            AccountJsonLookup::Fresh(value) | AccountJsonLookup::Stale(value) => Some(value),
            AccountJsonLookup::Miss => None,
        }
    }

    /// Asynchronously wait for one of the bounded per-VM lobby DB read permits.
    /// Keeps queued cold lobby reads off Tokio's blocking thread pool and prevents
    /// cold-start bursts from exhausting Supabase Small's PostgREST connection pool.
    pub(super) async fn acquire_lobby_read_permit(
        &self,
    ) -> Result<Option<tokio::sync::OwnedSemaphorePermit>, ()> {
        self.acquire_lobby_read_slots(1).await
    }

    /// Detail issues up to three concurrent PostgREST reads per wave. Take the
    /// peak as a unit so concurrent polls cannot deadlock on partial grants.
    pub(super) async fn acquire_event_detail_permit(
        &self,
    ) -> Result<Option<tokio::sync::OwnedSemaphorePermit>, ()> {
        self.acquire_lobby_read_slots(EVENT_DETAIL_PEAK).await
    }

    async fn acquire_lobby_read_slots(
        &self,
        slots: u32,
    ) -> Result<Option<tokio::sync::OwnedSemaphorePermit>, ()> {
        if !self.enabled {
            return Ok(None);
        }
        match tokio::time::timeout(
            LOBBY_READ_ACQUIRE_TIMEOUT,
            Arc::clone(&self.lobby_read_permits).acquire_many_owned(slots),
        )
        .await
        {
            Ok(Ok(permit)) => Ok(Some(permit)),
            _ => Err(()),
        }
    }

    pub(super) fn put_account_json(
        &self,
        account_id: Uuid,
        key: String,
        value: Value,
        ttl: Duration,
    ) {
        self.store_account_json((account_id, key), value, ttl, None);
    }

    fn store_account_json(
        &self,
        key: (Uuid, String),
        value: Value,
        ttl: Duration,
        changes: Option<EventChanges>,
    ) {
        if !self.enabled || ttl.is_zero() {
            return;
        }
        let fresh_until = Instant::now() + ttl;
        // Owner projections and visibility-sensitive reads must never use
        // the overload fallback, even when every lobby slot is occupied.
        let stale_until = if [
            "events:",
            "event:",
            "summary:",
            "account:",
            "decks:",
            "inventory:",
            "cosmetics:",
            "quests:",
            "ranks:",
        ]
        .iter()
        .any(|prefix| key.1.starts_with(prefix))
        {
            fresh_until
        } else {
            fresh_until + ACCOUNT_JSON_STALE_GRACE
        };
        if let Ok(mut guard) = self.entries_for(&key.1).lock() {
            guard.put(
                key,
                AccountEntry {
                    fresh_until,
                    stale_until,
                    value,
                    changes,
                },
            );
        }
    }

    pub(super) fn invalidate_account_prefix(&self, account_id: Uuid, prefix: &str) {
        if !self.enabled {
            return;
        }
        let Ok(mut guard) = self.account_json.lock() else {
            return;
        };
        let keys: Vec<(Uuid, String)> = guard
            .iter()
            .filter(|((id, k), _)| *id == account_id && k.starts_with(prefix))
            .map(|((id, k), _)| (*id, k.clone()))
            .collect();
        for key in keys {
            guard.pop(&key);
        }
    }

    /// Only the leader reserves database slots. Dropping a failed or canceled
    /// leader releases its waiter, including when blocking work outlives HTTP.
    pub(super) async fn acquire_fill(
        &self,
        account: Uuid,
        key: &str,
    ) -> Result<tokio::sync::OwnedMutexGuard<()>, ()> {
        let key = (account, key.to_owned());
        let lock = {
            let mut fills = self.fills.lock().map_err(|_| ())?;
            if let Some(lock) = fills.get(&key).and_then(std::sync::Weak::upgrade) {
                lock
            } else {
                // Never evict a live leader under key churn or memory relief.
                if fills.len() >= ACCOUNT_JSON_CAPACITY {
                    fills.retain(|_, lock| lock.strong_count() != 0);
                    if fills.len() >= ACCOUNT_JSON_CAPACITY {
                        return Err(());
                    }
                }
                let lock = Arc::new(tokio::sync::Mutex::new(()));
                fills.insert(key, Arc::downgrade(&lock));
                lock
            }
        };
        tokio::time::timeout(LOBBY_READ_ACQUIRE_TIMEOUT, lock.lock_owned())
            .await
            .map_err(|_| ())
    }

    pub(super) async fn acquire_event_fill(
        &self,
        account: Uuid,
        key: &str,
    ) -> Result<EventFill, ()> {
        let guard = self.acquire_fill(account, key).await?;
        let key = (account, key.to_owned());
        // Subscribe before the first database read. A write racing this fill
        // invalidates even a snapshot that has not been published yet.
        Ok(EventFill {
            key,
            _guard: guard,
            changes: self.event_changes.subscribe(),
        })
    }

    pub(super) fn put_event_detail(
        &self,
        fill: EventFill,
        account: Uuid,
        value: Value,
        ttl: Duration,
    ) {
        if account == fill.key.0 {
            self.store_account_json(fill.key, value, ttl, Some(fill.changes));
        }
    }

    pub(super) fn invalidate_all_accounts_key(&self, key: &str) {
        if !self.enabled {
            return;
        }
        let _ = self.event_changes.send(EventChange::Key(key.into()));
        let Ok(mut guard) = self.account_json.lock() else {
            return;
        };
        let keys: Vec<(Uuid, String)> = guard
            .iter()
            .filter(|((_, k), _)| k == key)
            .map(|((id, k), _)| (*id, k.clone()))
            .collect();
        for entry in keys {
            guard.pop(&entry);
        }
    }

    pub(super) fn get_match_presentation(
        &self,
        match_id: Uuid,
        roster: &[Uuid],
    ) -> Option<crate::player_wire::PlayerPresentation> {
        if !self.enabled {
            return None;
        }
        let now = Instant::now();
        let Ok(mut guard) = self.match_presentations.lock() else {
            return None;
        };
        if let Some((expires_at, cached_roster, presentation)) = guard.get(&match_id) {
            if *expires_at > now && cached_roster.as_slice() == roster {
                return Some(presentation.clone());
            }
            guard.pop(&match_id);
        }
        None
    }

    pub(super) fn put_match_presentation(
        &self,
        match_id: Uuid,
        roster: Vec<Uuid>,
        presentation: crate::player_wire::PlayerPresentation,
    ) {
        if !self.enabled {
            return;
        }
        if let Ok(mut guard) = self.match_presentations.lock() {
            guard.put(
                match_id,
                (
                    Instant::now() + PRESENTATION_CACHE_TTL,
                    roster,
                    presentation,
                ),
            );
        }
    }

    /// Remove expired TTL entries across all bounded read caches so idle memory
    /// returns promptly instead of sitting until evicted by future traffic.
    pub(super) fn purge_expired(&self) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        if let Ok(mut guard) = self.supply_shop.lock() {
            guard.entries.retain(|_, entry| entry.stale_until > now);
        }
        if let Ok(mut guard) = self.crucible_manifest.lock()
            && guard.as_ref().is_some_and(|entry| entry.stale_until <= now)
        {
            *guard = None;
        }
        purge_expired_map(&self.metadata_printings, now, |(exp, _)| *exp <= now);
        purge_expired_map(&self.metadata_definitions, now, |(exp, _)| *exp <= now);
        purge_expired_map(&self.catalogue_cards, now, |(exp, _)| *exp <= now);
        purge_expired_map(&self.catalogue_printings, now, |(exp, _)| *exp <= now);
        if let Ok(mut pages) = self.catalogue_pages.lock() {
            let expired: Vec<_> = pages
                .entries
                .iter()
                .filter(|(_, (expires, _))| *expires <= now)
                .map(|(key, _)| key.clone())
                .collect();
            for key in expired {
                if let Some((_, data)) = pages.entries.pop(&key) {
                    pages.bytes -= data.len();
                }
            }
        }
        purge_expired_map(&self.shared_json, now, |(exp, _)| *exp <= now);
        purge_expired_map(&self.player_summaries, now, |entry| {
            entry.fresh_until <= now
        });
        purge_expired_map(&self.account_json, now, |entry| entry.stale_until <= now);
        purge_expired_map(&self.match_presentations, now, |(exp, _, _)| *exp <= now);
    }

    /// Drop all evictable read-cache payloads immediately under memory pressure.
    /// Verified active tokens remain bounded by their short TTL.
    pub(super) fn shed_under_pressure(&self) {
        if !self.enabled {
            return;
        }
        self.invalidate_supply_shop();
        if let Ok(mut guard) = self.crucible_manifest.lock() {
            *guard = None;
        }
        clear_map(&self.metadata_printings);
        clear_map(&self.metadata_definitions);
        clear_map(&self.catalogue_cards);
        clear_map(&self.catalogue_printings);
        if let Ok(mut pages) = self.catalogue_pages.lock() {
            pages.entries.clear();
            pages.bytes = 0;
        }
        clear_map(&self.shared_json);
        if let Ok(mut fills) = self.fills.lock() {
            fills.retain(|_, lock| lock.strong_count() != 0);
        }
        clear_map(&self.account_json);
        clear_map(&self.player_summaries);
        clear_map(&self.match_presentations);
    }
}

fn clear_map<K, V>(cache: &Arc<Mutex<lru::LruCache<K, V>>>)
where
    K: Eq + std::hash::Hash,
{
    if let Ok(mut guard) = cache.lock() {
        guard.clear();
    }
}

fn purge_expired_map<K, V>(
    cache: &Arc<Mutex<lru::LruCache<K, V>>>,
    _now: Instant,
    is_expired: impl Fn(&V) -> bool,
) where
    K: Eq + std::hash::Hash + Clone,
{
    let Ok(mut guard) = cache.lock() else {
        return;
    };
    let expired: Vec<K> = guard
        .iter()
        .filter(|(_, v)| is_expired(v))
        .map(|(k, _)| k.clone())
        .collect();
    for key in expired {
        guard.pop(&key);
    }
}

// A format may become public or private without a catalogue reload. Keep
// at most one version per ID and treat any other public key set as a miss.
fn get_metadata(
    cache: &JsonItemCache,
    enabled: bool,
    ids: &[Uuid],
    formats: &[String],
) -> (Vec<(Uuid, Value)>, Vec<Uuid>) {
    let (entries, mut misses) = get_many(cache, enabled, ids);
    let mut hits = Vec::new();
    for (id, (keys, value)) in entries {
        if &*keys == formats {
            hits.push((id, value));
        } else {
            misses.push(id);
        }
    }
    (hits, misses)
}

fn get_many<V: Clone>(
    cache: &Arc<Mutex<lru::LruCache<Uuid, (Instant, V)>>>,
    enabled: bool,
    ids: &[Uuid],
) -> (Vec<(Uuid, V)>, Vec<Uuid>) {
    let mut unique: Vec<Uuid> = ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    if !enabled || unique.is_empty() {
        return (Vec::new(), unique);
    }
    let now = Instant::now();
    let Ok(mut guard) = cache.lock() else {
        return (Vec::new(), unique);
    };
    let mut hits = Vec::with_capacity(unique.len());
    let mut misses = Vec::new();
    for id in unique {
        if let Some((expires_at, value)) = guard.get(&id) {
            if *expires_at > now {
                hits.push((id, value.clone()));
                continue;
            }
            guard.pop(&id);
        }
        misses.push(id);
    }
    (hits, misses)
}

fn put_many<V: Clone>(
    cache: &Arc<Mutex<lru::LruCache<Uuid, (Instant, V)>>>,
    enabled: bool,
    items: &[(Uuid, V)],
) {
    if !enabled || items.is_empty() {
        return;
    }
    let expires_at = Instant::now() + CARD_ITEM_TTL;
    if let Ok(mut guard) = cache.lock() {
        for (id, value) in items {
            guard.put(*id, (expires_at, value.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn catalogue_pages_bound_storage_and_clear_with_the_router() {
        let cache = SharedReadCache::new(true, None);
        {
            let mut pages = cache.catalogue_pages.lock().unwrap();
            let page = Bytes::from(vec![0; 1024 * 1024]);
            for i in 0..129 {
                pages.insert(i.to_string(), page.clone(), CATALOGUE_TTL);
            }
            assert!(pages.get("0").is_none());
            assert_eq!(pages.bytes, CataloguePages::MAX_BYTES);
            pages.insert("1".into(), Bytes::from_static(b"short"), CATALOGUE_TTL);
            assert_eq!(pages.bytes, 127 * 1024 * 1024 + 5);
            pages.entries.get_mut("1").unwrap().0 = Instant::now();
            assert!(pages.get("1").is_none());
        }
        assert!(
            SharedReadCache::new(true, None)
                .catalogue_pages
                .lock()
                .unwrap()
                .get("128")
                .is_none()
        );
        cache.shed_under_pressure();
        let pages = cache.catalogue_pages.lock().unwrap();
        assert!(pages.entries.is_empty());
        assert_eq!(pages.bytes, 0);
    }

    #[test]
    fn event_change_overflow_forces_refresh_even_for_stale_fallback() {
        let cache = SharedReadCache::new(true, None);
        let account = Uuid::new_v4();
        let key = "event:lagged";
        let (changes, receiver) = tokio::sync::broadcast::channel(1);
        cache.store_account_json(
            (account, key.to_owned()),
            json!({}),
            Duration::from_secs(5),
            Some(receiver),
        );
        changes.send(EventChange::Key(key.into())).unwrap();
        changes.send(EventChange::Running).unwrap();
        assert!(cache.get_account_json_any(account, key).is_none());
    }

    #[tokio::test]
    async fn lobby_writes_during_fills_prevent_repopulation_and_unknown_summary_fields_bypass_cache()
     {
        let mut cache = SharedReadCache::new(true, None);
        cache.isolate_event_changes();
        let viewer = Uuid::new_v4();
        let player = Uuid::new_v4();
        let summary = LobbyRead::PlayerSummary(player);
        let key = summary.key(viewer);
        let data = json!({"person":{"id":player},"viewerAccountId":viewer});
        for change in [EventChange::Player(player), EventChange::Ranks] {
            let fill = cache.acquire_event_fill(key.0, &key.1).await.unwrap();
            cache.event_changes.send(change).unwrap();
            summary.store(&cache, fill, viewer, &data);
            assert!(summary.cached(&cache, viewer, &key).is_none());
        }
        let mut private = data.clone();
        private["friendship"] = json!("accepted");
        let fill = cache.acquire_event_fill(key.0, &key.1).await.unwrap();
        summary.store(&cache, fill, viewer, &private);
        assert!(summary.cached(&cache, viewer, &key).is_none());

        let directory = LobbyRead::Directory {
            play_mode: None,
            state: None,
            limit: 50,
        };
        let key = directory.key(viewer);
        let fill = cache.acquire_event_fill(key.0, &key.1).await.unwrap();
        cache.event_changes.send(EventChange::Directory).unwrap();
        directory.store(&cache, fill, viewer, &json!({"events":[]}));
        assert!(cache.get_account_json_any(key.0, &key.1).is_none());
    }

    #[tokio::test]
    async fn lobby_expiry_is_strict_even_when_all_read_permits_are_busy() {
        let cache = SharedReadCache::new(true, None);
        let viewer = Uuid::new_v4();
        let _busy = cache
            .acquire_lobby_read_slots(LOBBY_READ_MAX_CONCURRENT as u32)
            .await
            .unwrap();
        let keys = [
            "events:open:lobby:50",
            "event:detail:v1",
            "summary:public",
            "account:v1",
            "decks:None:50:v1",
            "inventory:None:50:v1",
            "cosmetics:None:50:v1",
            "quests:None:50:v1",
            "ranks:None:50:None:None:v1",
        ];
        for key in keys {
            cache.put_account_json(viewer, key.to_owned(), json!({}), Duration::from_millis(1));
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        for key in keys {
            assert!(cache.get_account_json_any(viewer, key).is_none());
        }
    }

    #[tokio::test]
    async fn fills_serialize_only_the_same_view_and_release_on_cancel() {
        let cache = SharedReadCache::new(true, None);
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let key = "event:one";
        let leader = cache.acquire_event_fill(a, key).await.unwrap();
        let mut waiter = Box::pin(cache.acquire_event_fill(a, key));
        assert!(futures::poll!(&mut waiter).is_pending());
        let other = cache.acquire_event_fill(b, key).await.unwrap();
        let independent = cache.acquire_event_fill(a, "event:two").await.unwrap();
        drop(independent);
        drop(leader);
        let next = waiter.await.unwrap();
        let ttl = Duration::from_secs(5);
        cache.put_event_detail(next, a, json!({"ownPodSeats": [1]}), ttl);
        cache.put_event_detail(other, b, json!({"ownPodSeats": [2]}), ttl);
        assert_eq!(
            cache.get_account_json(a, key).unwrap()["ownPodSeats"],
            json!([1])
        );
        assert_eq!(
            cache.get_account_json(b, key).unwrap()["ownPodSeats"],
            json!([2])
        );
    }

    #[tokio::test]
    async fn event_write_prevents_stale_repopulation() {
        let cache = SharedReadCache::new(true, None);
        let account = Uuid::new_v4();
        let key = "event:racing";
        let stale = cache.acquire_event_fill(account, key).await.unwrap();
        cache.invalidate_all_accounts_key(key);
        let ttl = Duration::from_secs(5);
        cache.put_event_detail(stale, account, json!("old"), ttl);
        assert!(cache.get_account_json_any(account, key).is_none());
        let new = cache.acquire_event_fill(account, key).await.unwrap();
        cache.put_event_detail(new, account, json!("new"), ttl);
        assert_eq!(cache.get_account_json(account, key), Some(json!("new")));
    }

    #[tokio::test]
    async fn event_reactions_and_supervisor_writes_invalidate_affected_views() {
        let cache = SharedReadCache::new(true, None);
        let message = Uuid::new_v4();
        let event = Uuid::new_v4();
        let key = format!("event:{event}");
        let accounts = [Uuid::new_v4(), Uuid::new_v4()];
        for account in accounts {
            for (k, view) in [
                ("event:chat", json!({"messages": [{"id": message}]})),
                (
                    "event:other",
                    json!({"event":{"state":"lobby","origin":"player"}}),
                ),
                (
                    "event:scheduled",
                    json!({"event":{"state":"lobby","origin":"system_scheduled"}}),
                ),
                (
                    "event:running",
                    json!({"event":{"state":"running","tournament_structure":"single_match"}}),
                ),
                (&key, json!({"event":{"state":"drafting"}})),
            ] {
                let fill = cache.acquire_event_fill(account, k).await.unwrap();
                cache.put_event_detail(fill, account, view, Duration::from_secs(60));
            }
        }
        EventChange::Message(message).publish();
        EventChange::event(event).publish();
        EventChange::Sweep {
            scheduled: true,
            expired: false,
        }
        .publish();
        for account in accounts {
            for k in ["event:chat", "event:scheduled", &key] {
                assert!(cache.get_account_json_any(account, k).is_none());
            }
            assert!(cache.get_account_json(account, "event:running").is_some());
            assert!(cache.get_account_json(account, "event:other").is_some());
        }
        EventChange::Running.publish();
        assert!(
            cache
                .get_account_json(accounts[0], "event:running")
                .is_none()
        );
        assert!(cache.get_account_json(accounts[0], "event:other").is_some());
    }

    #[tokio::test]
    async fn eight_event_details_fit_without_increasing_the_database_budget() {
        let cache = SharedReadCache::new(true, None);
        let mut active = Vec::new();
        for _ in 0..8 {
            let permit = tokio::time::timeout(
                Duration::from_millis(100),
                cache.acquire_event_detail_permit(),
            )
            .await
            .expect("a table refresh must not reserve seven connections")
            .unwrap()
            .unwrap();
            active.push(permit);
        }
        assert_eq!(cache.lobby_read_permits.available_permits(), 0);
        drop(active);
        assert_eq!(cache.lobby_read_permits.available_permits(), 24);
    }

    #[tokio::test]
    async fn one_hundred_simultaneous_detail_polls_share_the_lobby_budget() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let cache = SharedReadCache::new(true, None);
        let live = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut polls = tokio::task::JoinSet::new();
        for _ in 0..100 {
            let cache = cache.clone();
            let live = live.clone();
            let peak = peak.clone();
            polls.spawn(async move {
                let _permit = cache.acquire_event_detail_permit().await.unwrap().unwrap();
                peak.fetch_max(live.fetch_add(3, Ordering::SeqCst) + 3, Ordering::SeqCst);
                tokio::task::yield_now().await;
                live.fetch_sub(3, Ordering::SeqCst);
            });
        }
        while let Some(result) = polls.join_next().await {
            result.unwrap();
        }
        assert!((3..=LOBBY_READ_MAX_CONCURRENT).contains(&peak.load(Ordering::SeqCst)));
        assert_eq!(
            cache.lobby_read_permits.available_permits(),
            LOBBY_READ_MAX_CONCURRENT
        );
    }

    #[tokio::test]
    async fn lobby_read_permits_strictly_bound_concurrency_and_serve_stale() {
        let cache = SharedReadCache::new(true, None);
        let account_id = Uuid::new_v4();
        cache.put_account_json(
            account_id,
            "matches:20".to_owned(),
            json!({ "events": [] }),
            Duration::from_millis(1),
        );
        tokio::time::sleep(Duration::from_millis(10)).await;

        let mut held = Vec::new();
        for _ in 0..LOBBY_READ_MAX_CONCURRENT {
            let permit = cache
                .acquire_lobby_read_permit()
                .await
                .expect("permit within cap")
                .expect("enabled cache returns permit");
            held.push(permit);
        }

        // While all lobby DB read permits are busy, stale cache serves immediately.
        assert!(cache.get_account_json(account_id, "matches:20").is_some());

        // An extra waiter must block until a permit is dropped.
        let waiter_cache = cache.clone();
        let waiter = tokio::spawn(async move { waiter_cache.acquire_lobby_read_permit().await });
        tokio::time::sleep(Duration::from_millis(25)).await;
        assert!(!waiter.is_finished());

        drop(held.pop());
        let acquired = tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("waiter unblocks after release")
            .expect("task succeeded")
            .expect("permit acquired");
        assert!(acquired.is_some());
    }

    #[test]
    fn cached_account_id_enforces_expiry_and_disabled_cache() {
        let cache = SharedReadCache::new(true, None);
        let account_id = Uuid::new_v4();
        let now_secs = Utc::now().timestamp().max(0) as u64;
        let actor = RequestActor::for_test(Some(account_id), now_secs + 600);
        cache.record_actor("tok-valid", &actor);
        assert_eq!(cache.cached_account_id("tok-valid"), Some(account_id));
        assert_eq!(cache.cached_account_id("tok-unknown"), None);

        let expired = RequestActor::for_test(Some(account_id), now_secs.saturating_sub(5));
        cache.record_actor("tok-expired", &expired);
        assert_eq!(cache.cached_account_id("tok-expired"), None);

        let disabled = SharedReadCache::disabled();
        assert_eq!(disabled.cached_account_id("tok-valid"), None);
    }

    #[test]
    fn purge_expired_and_shed_under_pressure_release_cached_entries() {
        let cache = SharedReadCache::new(true, None);
        let account_id = Uuid::new_v4();
        cache.put_shared_json(
            "short".to_owned(),
            json!({ "ok": true }),
            Duration::from_millis(1),
        );
        cache.put_shared_json(
            "long".to_owned(),
            json!({ "ok": true }),
            Duration::from_secs(60),
        );
        cache.put_account_json(
            account_id,
            "decks".to_owned(),
            json!({ "decks": [] }),
            Duration::from_secs(60),
        );
        std::thread::sleep(Duration::from_millis(10));

        cache.purge_expired();
        assert!(cache.shared_json.lock().unwrap().peek("short").is_none());
        assert!(cache.shared_json.lock().unwrap().peek("long").is_some());
        assert_eq!(cache.account_json.lock().unwrap().len(), 1);

        cache.shed_under_pressure();
        assert!(cache.shared_json.lock().unwrap().is_empty());
        assert!(cache.account_json.lock().unwrap().is_empty());
    }

    #[test]
    fn invalidate_all_accounts_key_only_removes_matching_key_across_accounts() {
        let cache = SharedReadCache::new(true, None);
        let acct_a = Uuid::new_v4();
        let acct_b = Uuid::new_v4();
        let target = format!("event:{}", Uuid::new_v4());
        let other = format!("event:{}", Uuid::new_v4());

        cache.put_account_json(
            acct_a,
            target.clone(),
            json!({"v": 1}),
            Duration::from_secs(60),
        );
        cache.put_account_json(
            acct_b,
            target.clone(),
            json!({"v": 2}),
            Duration::from_secs(60),
        );
        cache.put_account_json(
            acct_a,
            other.clone(),
            json!({"v": 3}),
            Duration::from_secs(60),
        );
        cache.put_account_json(
            acct_b,
            "events:*:*:50".to_owned(),
            json!({"events": []}),
            Duration::from_secs(60),
        );

        cache.invalidate_all_accounts_key(&target);

        assert!(cache.get_account_json_any(acct_a, &target).is_none());
        assert!(cache.get_account_json_any(acct_b, &target).is_none());
        assert!(cache.get_account_json_any(acct_a, &other).is_some());
        assert!(
            cache
                .get_account_json_any(acct_b, "events:*:*:50")
                .is_some()
        );
    }

    #[test]
    fn crucible_manifest_cache_transitions_from_fresh_to_stale_to_miss() {
        let cache = SharedReadCache::new(true, None);
        assert!(matches!(
            cache.lookup_crucible_manifest(),
            CrucibleManifestLookup::Miss
        ));

        cache.put_crucible_manifest_with_ttl(
            json!({ "formatKey": "crucible", "rev": 1 }),
            Duration::from_millis(15),
            Duration::from_secs(60),
        );
        assert!(matches!(
            cache.lookup_crucible_manifest(),
            CrucibleManifestLookup::Fresh(v) if v["rev"] == 1
        ));

        std::thread::sleep(Duration::from_millis(25));
        assert!(matches!(
            cache.lookup_crucible_manifest(),
            CrucibleManifestLookup::Stale(v) if v["rev"] == 1
        ));

        cache.invalidate_crucible_manifest();
        assert!(matches!(
            cache.lookup_crucible_manifest(),
            CrucibleManifestLookup::Miss
        ));
    }
}
