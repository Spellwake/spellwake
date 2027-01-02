//! Batch only before the canonical check starts. A completed check is never a
//! credential for the next GET /v1/session, even for the very same bearer.
use super::*;
use sha2::{Digest, Sha256};
use tokio::{
    sync::watch,
    time::{Instant as Deadline, timeout_at},
};

type Verdict = Result<RequestActor, ActorError>;
type Subscription = (watch::Receiver<Option<Verdict>>, Option<Flight>);
// Share half of the lobby budget across canonical session and catalogue checks.
// A burst of distinct bearers must still leave room for the reads it unlocks.
pub(super) const AUTH_WORKERS: usize = 12;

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
    // Serialize delivery with mutation/401 invalidation. A displaced worker
    // cannot finish a newer check.
    fn remove(&self, invalidate: bool, finish: impl FnOnce(&[Check])) {
        let mut checks = self.checks.checks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(batch) = checks.get_mut(&self.key)
            && let Some(index) = batch
                .iter()
                .position(|c| c.result.same_channel(&self.result))
        {
            batch.remove(index);
            finish(&batch[..index]);
            // A verdict fences only earlier snapshots. Later checks crossed
            // their own dispatch fence and must deliver their own verdict.
            if invalidate {
                batch.drain(..index);
            }
            if batch.is_empty() {
                checks.remove(&self.key);
            }
        }
    }

    async fn dispatch(self, state: ApiState, token: String, deadline: Deadline) {
        // Leave at least half the lobby budget for other traffic. The
        // synchronous worker owns both permits even after HTTP cancellation.
        // Collect siblings from the same render before the dispatch fence.
        tokio::task::yield_now().await;
        let cache = state.read_cache.clone();
        let admission = cache.sessions.workers.clone().acquire_owned();
        let Ok(worker) = admission.await else {
            return;
        };
        let Ok(permit) = cache.acquire_lobby_read_permit().await else {
            return;
        };
        let _ = state
            .blocking_lobby_value(permit, move |config| {
                let _worker = worker;
                self.resolve(config, &cache, &token, deadline);
            })
            .await;
    }

    fn resolve(
        self,
        config: &ApiConfig,
        cache: &shared_read_cache::SharedReadCache,
        token: &str,
        deadline: Deadline,
    ) {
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
            .and_then(|client| client.resolve_until(token, deadline));
        let revoked = matches!(&verdict, Err(ActorError::Unauthorized))
            || matches!(&verdict, Ok(actor) if actor.state() != ActorState::Active);
        self.remove(revoked, |earlier| {
            // A confirmed revocation supersedes older snapshots. Signal it
            // explicitly so displaced readers do not retry a 503. Never copy
            // success or pending-deletion data across the dispatch fence.
            if matches!(&verdict, Err(ActorError::Unauthorized)) {
                for other in earlier {
                    let _ = other.result.send(Some(Err(ActorError::Unauthorized)));
                }
            }
            if revoked {
                cache.forget_actor(token);
            }
            let _ = self.result.send(Some(verdict));
        });
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        // Permit timeout, queued cancellation or panic: close all waiters.
        self.remove(false, |_| {});
    }
}

impl ApiState {
    pub(super) async fn resolve_session(&self, token: String) -> Verdict {
        self.resolve_session_until(token, Deadline::now() + INTERACTIVE_TIMEOUT)
            .await
    }

    async fn resolve_session_until(&self, token: String, deadline: Deadline) -> Verdict {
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
                    _ = timeout_at(deadline, flight.dispatch(state, token, deadline)) => {}
                }
            });
        }
        timeout_at(deadline, receiver.changed())
            .await
            .map_err(|_| ActorError::Unavailable)?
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
    fn catalogue_reload_preserves_admission_shutdown_and_presence() {
        let config = || super::super::tests::config("http://127.0.0.1:1").with_read_cache(true);
        let batch = config().presence_batch().unwrap();
        let (tx, rx) = watch::channel(false);
        let old = ApiState::new_with_shutdown(config().with_presence_batch(batch), rx);
        let next = old.resources.state(config());
        for (a, b) in [
            (&old.permits, &next.permits),
            (&old.stream_permits, &next.stream_permits),
            (
                &old.read_cache.lobby_read_permits,
                &next.read_cache.lobby_read_permits,
            ),
            (
                &old.read_cache.sessions.workers,
                &next.read_cache.sessions.workers,
            ),
        ] {
            let _held = a
                .try_acquire_many(u32::try_from(a.available_permits()).unwrap())
                .unwrap();
            assert!(b.try_acquire().is_err());
        }
        assert!(
            old.config
                .presence
                .as_ref()
                .unwrap()
                .shares_queue(next.config.presence.as_ref().unwrap())
        );
        tx.send(true).unwrap();
        assert!(*old.shutdown.borrow() && *next.shutdown.borrow());
    }

    #[tokio::test]
    async fn admission_and_dispatch_share_the_original_deadline() {
        let state =
            ApiState::new(super::super::tests::config("http://127.0.0.1:1").with_read_cache(true));
        let lobby = state
            .read_cache
            .lobby_read_permits
            .clone()
            .acquire_many_owned(24)
            .await
            .unwrap();
        let auth = state
            .read_cache
            .sessions
            .workers
            .clone()
            .acquire_many_owned(AUTH_WORKERS as u32)
            .await
            .unwrap();
        let deadline = Deadline::now() + Duration::from_millis(100);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            drop(auth);
        });
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            state.resolve_session_until("queued".into(), deadline),
        )
        .await
        .unwrap();
        assert!(matches!(result, Err(ActorError::Unavailable)));
        assert!(Deadline::now() >= deadline);
        drop(lobby);
    }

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
