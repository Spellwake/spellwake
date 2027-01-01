//! Share only overlapping canonical checks. A completed check is never a
//! credential for the next GET /v1/session, even for the very same bearer.
use super::*;
use sha2::{Digest, Sha256};
use tokio::sync::watch;

type Verdict = Result<RequestActor, ActorError>;
type Checks = HashMap<[u8; 32], watch::Sender<Option<Verdict>>>;

#[derive(Clone, Default)]
pub(super) struct SessionFlights(Arc<Mutex<Checks>>);

struct Flight {
    checks: SessionFlights,
    key: [u8; 32],
    result: watch::Sender<Option<Verdict>>,
}

impl SessionFlights {
    fn subscribe(&self, token: &str) -> (watch::Receiver<Option<Verdict>>, Option<Flight>) {
        let key = Sha256::digest(token.as_bytes()).into();
        let mut checks = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(check) = checks.get(&key) {
            return (check.subscribe(), None);
        }
        let (result, receiver) = watch::channel(None);
        checks.insert(key, result.clone());
        (
            receiver,
            Some(Flight {
                checks: self.clone(),
                key,
                result,
            }),
        )
    }

    pub(super) fn invalidate(&self, token: &str, forget_actor: impl FnOnce()) {
        let key: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let mut checks = self.0.lock().unwrap_or_else(|e| e.into_inner());
        checks.remove(&key);
        forget_actor();
    }
}

impl Flight {
    // Serialize removal and actor publication with mutation/401 invalidation.
    // A displaced worker cannot repopulate the cache or finish a newer check.
    fn remove(&self, finish: impl FnOnce()) {
        let mut checks = self.checks.0.lock().unwrap_or_else(|e| e.into_inner());
        if checks
            .get(&self.key)
            .is_some_and(|tx| tx.same_channel(&self.result))
        {
            checks.remove(&self.key);
            finish();
        }
    }

    fn resolve(self, config: &ApiConfig, cache: &shared_read_cache::SharedReadCache, token: &str) {
        if self.result.is_closed() {
            return;
        }
        let verdict = config
            .actor_with_timeout(INTERACTIVE_TIMEOUT)
            .and_then(|client| client.resolve(token));
        self.remove(|| {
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
        self.remove(|| {});
    }
}

impl ApiState {
    pub(super) async fn resolve_session(&self, token: String) -> Verdict {
        let (mut receiver, flight) = self.read_cache.sessions.subscribe(&token);
        if let Some(flight) = flight {
            let state = self.clone();
            let cache = self.read_cache.clone();
            let result = flight.result.clone();
            // No one HTTP caller owns the check. Cancel pending admission or
            // queued work only once the last subscriber has disconnected.
            tokio::spawn(async move {
                tokio::select! {
                    biased;
                    _ = result.closed() => {}
                    _ = state.blocking_value(move |config| flight.resolve(config, &cache, &token)) => {}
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
