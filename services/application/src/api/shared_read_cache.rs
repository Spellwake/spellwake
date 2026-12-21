//! Bounded in-process cache for immutable or short-TTL shared catalog reads.
//! Every cache hit still enforces a recently verified active caller session;
//! invalid, expired, or unregistered tokens are never served cached payloads.
use super::*;
use crate::catalogue::CatalogueLabels;
use sha2::{Digest, Sha256};
use std::num::NonZeroUsize;

const VERIFIED_TOKEN_CAPACITY: usize = 4_096;
const VERIFIED_TOKEN_TTL: Duration = Duration::from_secs(10);
const SUPPLY_SHOP_TTL: Duration = Duration::from_secs(15);
const CATALOGUE_BATCH_CAPACITY: usize = 1_024;
const CATALOGUE_BATCH_TTL: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct CardBatchKey {
    definitions: Vec<Uuid>,
    printings: Vec<Uuid>,
}

impl CardBatchKey {
    pub(super) fn new(mut definitions: Vec<Uuid>, mut printings: Vec<Uuid>) -> Self {
        definitions.sort_unstable();
        definitions.dedup();
        printings.sort_unstable();
        printings.dedup();
        Self {
            definitions,
            printings,
        }
    }
}

type VerifiedTokenCache = Arc<Mutex<lru::LruCache<[u8; 32], Instant>>>;
type CardMetadataCache = Arc<Mutex<lru::LruCache<CardBatchKey, (Instant, Value)>>>;
type CatalogueResolveCache =
    Arc<Mutex<lru::LruCache<CardBatchKey, (Instant, Arc<CatalogueLabels>)>>>;

#[derive(Clone)]
pub(super) struct SharedReadCache {
    enabled: bool,
    verified_tokens: VerifiedTokenCache,
    supply_shop: Arc<Mutex<Option<(Instant, Value)>>>,
    supply_shop_fill: Arc<Mutex<()>>,
    card_metadata: CardMetadataCache,
    catalogue_resolve: CatalogueResolveCache,
}

impl SharedReadCache {
    pub(super) fn new(enabled: bool) -> Self {
        let token_cap = NonZeroUsize::new(VERIFIED_TOKEN_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        let batch_cap = NonZeroUsize::new(CATALOGUE_BATCH_CAPACITY).unwrap_or(NonZeroUsize::MIN);
        Self {
            enabled,
            verified_tokens: Arc::new(Mutex::new(lru::LruCache::new(token_cap))),
            supply_shop: Arc::new(Mutex::new(None)),
            supply_shop_fill: Arc::new(Mutex::new(())),
            card_metadata: Arc::new(Mutex::new(lru::LruCache::new(batch_cap))),
            catalogue_resolve: Arc::new(Mutex::new(lru::LruCache::new(batch_cap))),
        }
    }

    #[cfg(test)]
    pub(super) fn disabled() -> Self {
        Self::new(false)
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Confirm the bearer represents a verified active Spellwake account before
    /// returning a shared cached payload. Valid tokens are memoized for at most
    /// 10 seconds (never past the verified JWT expiry).
    #[allow(
        clippy::result_large_err,
        reason = "Return the existing Axum rejection directly so route handlers preserve its response."
    )]
    pub(super) fn verify_active_caller(
        &self,
        config: &ApiConfig,
        token: &str,
    ) -> Result<(), Response> {
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let now = Instant::now();
        if let Ok(mut guard) = self.verified_tokens.lock()
            && let Some(&expires_at) = guard.get(&digest)
        {
            if expires_at > now {
                return Ok(());
            }
            guard.pop(&digest);
        }
        let actor = config
            .actor()
            .and_then(|client| client.resolve(token))
            .map_err(actor_error)?;
        if actor.account().is_none() {
            return Err(fail(StatusCode::CONFLICT, "account", "unavailable"));
        }
        actor.ensure_unexpired().map_err(actor_error)?;
        let ttl = actor.remaining_ttl().min(VERIFIED_TOKEN_TTL);
        if !ttl.is_zero()
            && let Ok(mut guard) = self.verified_tokens.lock()
        {
            guard.put(digest, Instant::now() + ttl);
        }
        Ok(())
    }

    pub(super) fn get_supply_shop(&self) -> Option<Value> {
        if !self.enabled {
            return None;
        }
        let now = Instant::now();
        let mut guard = self.supply_shop.lock().ok()?;
        match guard.as_ref() {
            Some((expires_at, value)) if *expires_at > now => Some(value.clone()),
            Some(_) => {
                *guard = None;
                None
            }
            None => None,
        }
    }

    pub(super) fn put_supply_shop(&self, value: Value) {
        if !self.enabled {
            return;
        }
        if let Ok(mut guard) = self.supply_shop.lock() {
            *guard = Some((Instant::now() + SUPPLY_SHOP_TTL, value));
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

    pub(super) fn get_card_metadata(&self, key: &CardBatchKey) -> Option<Value> {
        if !self.enabled {
            return None;
        }
        let now = Instant::now();
        let mut guard = self.card_metadata.lock().ok()?;
        if let Some((expires_at, value)) = guard.get(key) {
            if *expires_at > now {
                return Some(value.clone());
            }
            guard.pop(key);
        }
        None
    }

    pub(super) fn put_card_metadata(&self, key: CardBatchKey, value: Value) {
        if !self.enabled {
            return;
        }
        if let Ok(mut guard) = self.card_metadata.lock() {
            guard.put(key, (Instant::now() + CATALOGUE_BATCH_TTL, value));
        }
    }

    pub(super) fn get_catalogue_resolve(&self, key: &CardBatchKey) -> Option<Arc<CatalogueLabels>> {
        if !self.enabled {
            return None;
        }
        let now = Instant::now();
        let mut guard = self.catalogue_resolve.lock().ok()?;
        if let Some((expires_at, value)) = guard.get(key) {
            if *expires_at > now {
                return Some(Arc::clone(value));
            }
            guard.pop(key);
        }
        None
    }

    pub(super) fn put_catalogue_resolve(&self, key: CardBatchKey, value: Arc<CatalogueLabels>) {
        if !self.enabled {
            return;
        }
        if let Ok(mut guard) = self.catalogue_resolve.lock() {
            guard.put(key, (Instant::now() + CATALOGUE_BATCH_TTL, value));
        }
    }
}
