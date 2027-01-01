//! Batch only before the canonical check starts. A completed check is never a
//! credential for the next GET /v1/session, even for the very same bearer.
use super::*;
use sha2::{Digest, Sha256};
use tokio::sync::watch;

type Verdict = Result<RequestActor, ActorError>;
type Subscription = (watch::Receiver<Option<Verdict>>, Option<Flight>);
const AUTH_WORKERS: usize = 8;

struct Check {
    result: watch::Sender<Option<Verdict>>,
    dispatched: bool,
}

type Checks = HashMap<[u8; 32], Vec<Check>>;

#[derive(Clone)]
pub(super) struct SessionFlights {
    checks: Arc<Mutex<Checks>>,
    workers: Arc<Semaphore>,
}

impl Default for SessionFlights {
    fn default() -> Self {
        Self {
            checks: Default::default(),
            workers: Arc::new(Semaphore::new(AUTH_WORKERS)),
        }
    }
}

struct Flight {
    checks: SessionFlights,
    key: [u8; 32],
    result: watch::Sender<Option<Verdict>>,
}

impl SessionFlights {
    fn subscribe(&self, token: &str) -> Result<Subscription, ActorError> {
        let key = Sha256::digest(token.as_bytes()).into();
        let mut checks = self.checks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(check) = checks
            .get(&key)
            .and_then(|batch| batch.last())
            .filter(|c| !c.dispatched)
        {
            return Ok((check.result.subscribe(), None));
        }
        if checks.len() >= MAX_CONCURRENT_REQUESTS {
            return Err(ActorError::Unavailable);
        }
        let (result, receiver) = watch::channel(None);
        checks.entry(key).or_default().push(Check {
            result: result.clone(),
            dispatched: false,
        });
        Ok((
            receiver,
            Some(Flight {
                checks: self.clone(),
                key,
                result,
            }),
        ))
    }

    pub(super) fn invalidate(&self, token: &str, forget_actor: impl FnOnce()) {
        let key: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let mut checks = self.checks.lock().unwrap_or_else(|e| e.into_inner());
        checks.remove(&key);
        forget_actor();
    }
}

impl Flight {
    // Serialize removal and actor publication with mutation/401 invalidation.
    // A displaced worker cannot repopulate the cache or finish a newer check.
    fn remove(&self, invalidate: bool, finish: impl FnOnce()) {
        let mut checks = self.checks.checks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(batch) = checks.get_mut(&self.key)
            && let Some(index) = batch
                .iter()
                .position(|c| c.result.same_channel(&self.result))
        {
            batch.remove(index);
            if invalidate || batch.is_empty() {
                checks.remove(&self.key);
            }
            finish();
        }
    }

    async fn dispatch(self, state: ApiState, token: String) {
        // Reserve at least sixteen lobby workers for other traffic. The
        // synchronous worker owns both permits even after HTTP cancellation.
        let cache = state.read_cache.clone();
        let admission = cache.sessions.workers.clone().acquire_owned();
        let Ok(Ok(worker)) = tokio::time::timeout(INTERACTIVE_TIMEOUT, admission).await else {
            return;
        };
        let Ok(permit) = cache.acquire_lobby_read_permit().await else {
            return;
        };
        let _ = state
            .blocking_lobby_value(permit, move |config| {
                let _worker = worker;
                self.resolve(config, &cache, &token);
            })
            .await;
    }

    fn resolve(self, config: &ApiConfig, cache: &shared_read_cache::SharedReadCache, token: &str) {
        {
            let mut checks = self.checks.checks.lock().unwrap_or_else(|e| e.into_inner());
            let Some(check) = checks.get_mut(&self.key).and_then(|batch| {
                batch
                    .iter_mut()
                    .find(|c| c.result.same_channel(&self.result))
            }) else {
                return;
            };
            if self.result.is_closed() {
                return;
            }
            check.dispatched = true;
        }
        let verdict = config
            .actor_with_timeout(INTERACTIVE_TIMEOUT)
            .and_then(|client| client.resolve(token));
        let revoked = matches!(&verdict, Err(ActorError::Unauthorized))
            || matches!(&verdict, Ok(actor) if actor.state() != ActorState::Active);
        self.remove(revoked, || {
            match &verdict {
                Ok(actor) if actor.state() == ActorState::Active => {
                    cache.record_actor(token, actor)
                }
                _ => cache.forget_actor(token),
            }
            let _ = self.result.send(Some(verdict));
        });
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        // Permit timeout, queued cancellation or panic: close all waiters.
        self.remove(false, || {});
    }
}

impl ApiState {
    pub(super) async fn resolve_session(&self, token: String) -> Verdict {
        let (mut receiver, flight) = self.read_cache.sessions.subscribe(&token)?;
        if let Some(flight) = flight {
            let state = self.clone();
            let result = flight.result.clone();
            // No one HTTP caller owns the check. Cancel pending admission or
            // queued work only once the last subscriber has disconnected.
            tokio::spawn(async move {
                tokio::select! {
                    biased;
                    _ = result.closed() => {}
                    _ = flight.dispatch(state, token) => {}
                }
            });
        }
        receiver
            .changed()
            .await
            .map_err(|_| ActorError::Unavailable)?;
        let actor = receiver
            .borrow_and_update()
            .clone()
            .ok_or(ActorError::Unavailable)??;
        actor.ensure_unexpired()?;
        Ok(actor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_wave_bounds_distinct_waiters_and_releases_cancelled_batches() {
        let sessions = SessionFlights::default();
        let mut admitted = Vec::new();
        for index in 0..9_000 {
            match sessions.subscribe(&format!("caller-{index}")) {
                Ok((rx, Some(flight))) => admitted.push((rx, flight)),
                Err(ActorError::Unavailable) => assert_eq!(admitted.len(), MAX_CONCURRENT_REQUESTS),
                _ => panic!("unexpected reconnect admission"),
            }
        }
        assert_eq!(admitted.len(), MAX_CONCURRENT_REQUESTS);
        // Already admitted callers can still coalesce when the queue is full.
        let (_, duplicate) = sessions.subscribe("caller-0").unwrap();
        assert!(duplicate.is_none());
        drop(admitted);
        assert!(sessions.checks.lock().unwrap().is_empty());
    }
}
