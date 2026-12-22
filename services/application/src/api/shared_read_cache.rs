//! Bounded in-process cache for immutable or short-TTL shared catalog reads.
//! Every cache hit still enforces a recently verified active caller session;
//! invalid, expired, or unregistered tokens are never served cached payloads.
use super::*;
use crate::catalogue::{CardSummary, PrintingSummary};
use sha2::{Digest, Sha256};
use std::num::NonZeroUsize;

const VERIFIED_TOKEN_CAPACITY: usize = 32_768;
const VERIFIED_TOKEN_TTL: Duration = Duration::from_secs(30);
const SUPPLY_SHOP_FRESH_TTL: Duration = Duration::from_secs(60);
const SUPPLY_SHOP_STALE_TTL: Duration = Duration::from_secs(600);
const CARD_ITEM_CAPACITY: usize = 32_768;
const CARD_ITEM_TTL: Duration = Duration::from_secs(600);
const SHARED_JSON_CAPACITY: usize = 512;
const PRESENCE_DEDUP_CAPACITY: usize = 32_768;
const PRESENCE_DEDUP_TTL: Duration = Duration::from_secs(45);

type VerifiedActorCache = Arc<Mutex<lru::LruCache<[u8; 32], (Instant, RequestActor)>>>;
type JsonItemCache = Arc<Mutex<lru::LruCache<Uuid, (Instant, Value)>>>;
type SharedJsonCache = Arc<Mutex<lru::LruCache<String, (Instant, Value)>>>;
type PresenceDedupCache = Arc<Mutex<lru::LruCache<Uuid, (Instant, crate::social::PresenceStatus)>>>;
type CardSummaryCache = Arc<Mutex<lru::LruCache<Uuid, (Instant, CardSummary)>>>;
type PrintingSummaryCache = Arc<Mutex<lru::LruCache<Uuid, (Instant, PrintingSummary)>>>;

struct SupplyShopEntry {
    fresh_until: Instant,
    stale_until: Instant,
    value: Value,
}

pub(super) enum SupplyShopLookup {
    Fresh(Value),
    Stale(Value),
    Miss,
}

#[derive(Clone)]
pub(super) struct SharedReadCache {
    enabled: bool,
    verified_tokens: VerifiedActorCache,
    supply_shop: Arc<Mutex<Option<SupplyShopEntry>>>,
    supply_shop_fill: Arc<Mutex<()>>,
    metadata_printings: JsonItemCache,
    metadata_definitions: JsonItemCache,
    catalogue_cards: CardSummaryCache,
    catalogue_printings: PrintingSummaryCache,
    shared_json: SharedJsonCache,
    presence_writes: PresenceDedupCache,
}

impl SharedReadCache {
    pub(super) fn new(enabled: bool) -> Self {
        let token_cap = NonZeroUsize::new(VERIFIED_TOKEN_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        let item_cap = NonZeroUsize::new(CARD_ITEM_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        let json_cap = NonZeroUsize::new(SHARED_JSON_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        let presence_cap = NonZeroUsize::new(PRESENCE_DEDUP_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        Self {
            enabled,
            verified_tokens: Arc::new(Mutex::new(lru::LruCache::new(token_cap))),
            supply_shop: Arc::new(Mutex::new(None)),
            supply_shop_fill: Arc::new(Mutex::new(())),
            metadata_printings: Arc::new(Mutex::new(lru::LruCache::new(item_cap))),
            metadata_definitions: Arc::new(Mutex::new(lru::LruCache::new(item_cap))),
            catalogue_cards: Arc::new(Mutex::new(lru::LruCache::new(item_cap))),
            catalogue_printings: Arc::new(Mutex::new(lru::LruCache::new(item_cap))),
            shared_json: Arc::new(Mutex::new(lru::LruCache::new(json_cap))),
            presence_writes: Arc::new(Mutex::new(lru::LruCache::new(presence_cap))),
        }
    }

    #[cfg(test)]
    pub(super) fn disabled() -> Self {
        Self::new(false)
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Resolve and memoize a verified `RequestActor` for at most 30 seconds
    /// (never past the verified JWT expiry), returning typed `ActorError`.
    pub(super) fn resolve_actor_result(
        &self,
        config: &ApiConfig,
        token: &str,
    ) -> Result<RequestActor, ActorError> {
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let now = Instant::now();
        if self.enabled
            && let Ok(mut guard) = self.verified_tokens.lock()
            && let Some((expires_at, actor)) = guard.get(&digest)
        {
            if *expires_at > now && actor.ensure_unexpired().is_ok() {
                return Ok(actor.clone());
            }
            guard.pop(&digest);
        }
        let actor = config.actor()?.resolve(token)?;
        if self.enabled && actor.account().is_some() && actor.ensure_unexpired().is_ok() {
            let ttl = actor.remaining_ttl().min(VERIFIED_TOKEN_TTL);
            if !ttl.is_zero()
                && let Ok(mut guard) = self.verified_tokens.lock()
            {
                guard.put(digest, (Instant::now() + ttl, actor.clone()));
            }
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

    pub(super) fn lookup_supply_shop(&self) -> SupplyShopLookup {
        if !self.enabled {
            return SupplyShopLookup::Miss;
        }
        let now = Instant::now();
        let Ok(mut guard) = self.supply_shop.lock() else {
            return SupplyShopLookup::Miss;
        };
        match guard.as_ref() {
            Some(entry) if entry.fresh_until > now => SupplyShopLookup::Fresh(entry.value.clone()),
            Some(entry) if entry.stale_until > now => SupplyShopLookup::Stale(entry.value.clone()),
            Some(_) => {
                *guard = None;
                SupplyShopLookup::Miss
            }
            None => SupplyShopLookup::Miss,
        }
    }

    pub(super) fn put_supply_shop(&self, value: Value) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        if let Ok(mut guard) = self.supply_shop.lock() {
            *guard = Some(SupplyShopEntry {
                fresh_until: now + SUPPLY_SHOP_FRESH_TTL,
                stale_until: now + SUPPLY_SHOP_STALE_TTL,
                value,
            });
        }
    }

    pub(super) fn invalidate_supply_shop(&self) {
        if let Ok(mut guard) = self.supply_shop.lock() {
            *guard = None;
        }
    }

    pub(super) fn supply_shop_fill_lock(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.supply_shop_fill)
    }

    pub(super) fn get_metadata_printings(&self, ids: &[Uuid]) -> (Vec<(Uuid, Value)>, Vec<Uuid>) {
        get_many(&self.metadata_printings, self.enabled, ids)
    }

    pub(super) fn get_metadata_definitions(&self, ids: &[Uuid]) -> (Vec<(Uuid, Value)>, Vec<Uuid>) {
        get_many(&self.metadata_definitions, self.enabled, ids)
    }

    pub(super) fn put_metadata_printings(&self, items: &[(Uuid, Value)]) {
        put_many(&self.metadata_printings, self.enabled, items);
    }

    pub(super) fn put_metadata_definitions(&self, items: &[(Uuid, Value)]) {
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

    /// Returns `true` if `account_id` already flushed the identical non-offline
    /// presence status to Postgres within the last 45s (well inside Postgres's
    /// 90s online TTL). Status changes and `offline` always bypass dedup.
    pub(super) fn is_recent_presence(
        &self,
        account_id: Uuid,
        status: crate::social::PresenceStatus,
    ) -> bool {
        if !self.enabled || status == crate::social::PresenceStatus::Offline {
            return false;
        }
        let now = Instant::now();
        let Ok(mut guard) = self.presence_writes.lock() else {
            return false;
        };
        if let Some((fresh_until, recorded)) = guard.get(&account_id) {
            if *fresh_until > now && *recorded == status {
                return true;
            }
            if *fresh_until <= now {
                guard.pop(&account_id);
            }
        }
        false
    }

    pub(super) fn record_presence(&self, account_id: Uuid, status: crate::social::PresenceStatus) {
        if !self.enabled {
            return;
        }
        let Ok(mut guard) = self.presence_writes.lock() else {
            return;
        };
        if status == crate::social::PresenceStatus::Offline {
            guard.pop(&account_id);
        } else {
            guard.put(account_id, (Instant::now() + PRESENCE_DEDUP_TTL, status));
        }
    }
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
