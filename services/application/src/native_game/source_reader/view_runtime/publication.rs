//! One in-flight archive builder per game and context within this runtime.
//! A notification means only that the builder exited. Each participant must
//! obtain fresh access and the published manifest from the repository.
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Arc, Mutex, OnceLock},
};

type Key = (u128, u128);
// Pending access checks belong to a session. Publication ownership remains
// per game, even when several participants deliver the same terminal cut.
type PendingKey = (Key, (u128, u64));

#[derive(Default)]
pub(crate) struct ReplayPublications {
    active: Mutex<HashMap<Key, Arc<Publication>>>,
    queued: Arc<Mutex<std::collections::HashSet<PendingKey>>>,
}

#[derive(Default)]
struct Publication {
    finished: Arc<OnceLock<bool>>,
    // All readers of an abandoned build share one replacement, even if
    // that attempt finishes before a delayed reader resumes.
    replacement: OnceLock<Arc<OnceLock<bool>>>,
}

pub(super) struct Reservation {
    keys: Arc<Mutex<std::collections::HashSet<PendingKey>>>,
    key: PendingKey,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
    }
}

pub(crate) struct Publisher<'a> {
    registry: &'a ReplayPublications,
    pub(super) abandoned_background: bool,
    key: Key,
}

impl ReplayPublications {
    /// Called only on an admitted blocking worker. No registry lock is held
    /// during publication or while waiting for a different request.
    pub(crate) fn enter(&self, game: u128, context: u128) -> Option<Publisher<'_>> {
        match self.claim((game, context)) {
            Ok(publisher) => Some(publisher),
            // One foreground attempt may take over a failed or abandoned
            // background job. Never chain retries behind a foreground failure.
            Err(previous) => self.after_wait((game, context), &previous),
        }
    }

    fn after_wait(&self, key: Key, previous: &Publication) -> Option<Publisher<'_>> {
        if !*previous.finished.wait() {
            return None;
        }
        let mut owner = None;
        let replacement = previous.replacement.get_or_init(|| {
            let (publisher, signal) = self.acquire(key);
            owner = publisher;
            Arc::clone(&signal.finished)
        });
        if owner.is_none() {
            replacement.wait();
        }
        owner
    }

    // A revoked session must not discard another participant's fresh
    // observation. Keep the same global bound and single worker permit.
    pub(super) fn reserve(
        &self,
        game: u128,
        context: u128,
        session: (u128, u64),
    ) -> Option<Reservation> {
        let mut pending = self.queued.lock().unwrap_or_else(|e| e.into_inner());
        let key = ((game, context), session);
        if pending.contains(&key) {
            return None;
        }
        if pending.len() >= 32 {
            tracing::warn!("background replay queue full");
            return None;
        }
        pending.insert(key);
        Some(Reservation {
            keys: self.queued.clone(),
            key,
        })
    }

    /// A foreground attempt can lose its actor before publication. Wait
    /// outside the registry lock, then take one claim and recheck SQL before
    /// doing any work. If another request won the race, retry on the timer.
    pub(super) fn background_claim(&self, key: Key) -> Option<Publisher<'_>> {
        match self.claim(key) {
            Ok(owner) => Some(owner),
            Err(other) => {
                other.finished.wait();
                self.claim(key).ok()
            }
        }
    }

    fn claim(&self, key: Key) -> Result<Publisher<'_>, Arc<Publication>> {
        let (publisher, signal) = self.acquire(key);
        publisher.ok_or(signal)
    }

    fn acquire(&self, key: Key) -> (Option<Publisher<'_>>, Arc<Publication>) {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        match active.entry(key) {
            Entry::Occupied(entry) => (None, entry.get().clone()),
            Entry::Vacant(entry) => {
                let signal = entry.insert(Arc::default());
                (
                    Some(Publisher {
                        registry: self,
                        abandoned_background: false,
                        key,
                    }),
                    signal.clone(),
                )
            }
        }
    }
}

impl Drop for Publisher<'_> {
    fn drop(&mut self) {
        let mut active = self
            .registry
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(signal) = active.remove(&self.key) {
            let _ = signal.finished.set(self.abandoned_background);
        }
    }
}

#[cfg(test)]
mod tests {
    mod stress;
    use super::*;
    use std::{
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn background_publication_is_bounded_deduplicated_and_does_not_delay_reads() {
        let gates = ReplayPublications::default();
        let mut jobs: Vec<_> = (0..32)
            .map(|g| gates.reserve(g, 1, (7, 10)).unwrap())
            .collect();
        assert!(gates.reserve(32, 1, (7, 10)).is_none());
        assert!(gates.enter(0, 1).is_some());
        jobs.pop();
        assert!(gates.reserve(0, 1, (7, 10)).is_none());
        assert!(gates.reserve(31, 1, (7, 10)).is_some());
        drop(jobs);
        assert!(gates.reserve(0, 1, (7, 10)).is_some());
    }

    #[test]
    fn losing_a_queued_session_does_not_discard_a_second_participant() {
        let gates = ReplayPublications::default();
        let first = gates.reserve(1, 2, (3, 10)).unwrap();
        assert!(gates.reserve(1, 2, (3, 10)).is_none());
        let next = gates.reserve(1, 2, (4, 10)).expect("independent session");
        drop(first);
        assert!(gates.reserve(1, 2, (4, 10)).is_none());
        let builder = gates.claim((1, 2)).ok().unwrap();
        assert!(gates.claim((1, 2)).is_err());
        drop(builder);
        drop(next);
        assert!(gates.queued.lock().unwrap().is_empty());
    }

    #[test]
    fn refreshed_session_survives_earlier_expiry_and_foreground_loss() {
        let gates = ReplayPublications::default();
        let older = gates.reserve(1, 2, (3, 10)).unwrap();
        let renewed = gates.reserve(1, 2, (3, 20)).unwrap();
        drop(older);
        assert!(gates.reserve(1, 2, (3, 20)).is_none());
        thread::scope(|scope| {
            let owner = gates.enter(1, 2).unwrap();
            let signal = gates.claim((1, 2)).err().unwrap();
            let waiting = scope.spawn(|| gates.background_claim((1, 2)).is_some());
            let deadline = Instant::now() + Duration::from_secs(5);
            while Arc::strong_count(&signal) < 3 {
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
            drop(owner);
            assert!(waiting.join().unwrap());
        });
        drop(renewed);
        assert!(gates.queued.lock().unwrap().is_empty());
    }

    #[test]
    fn concurrent_replay_requests_only_wait_for_their_own_runtime_game_and_context() {
        let gates = ReplayPublications::default();
        let other = ReplayPublications::default();
        thread::scope(|scope| {
            let owner = gates.enter(1, 2).unwrap();
            let signal = gates.claim((1, 2)).err().unwrap();
            for _ in 0..5 {
                scope.spawn(|| assert!(gates.enter(1, 2).is_none()));
            }
            // The builder still owns the gate. Each blocked caller must hold
            // one signal reference alongside the map entry and this test.
            let deadline = Instant::now() + Duration::from_secs(5);
            while Arc::strong_count(&signal) != 7 {
                assert!(
                    Instant::now() < deadline,
                    "readers never joined the publisher"
                );
                thread::sleep(Duration::from_millis(1));
            }
            assert!(signal.finished.get().is_none());
            assert!(other.enter(1, 2).is_some());
            assert!(gates.enter(1, 3).is_some());
            assert!(gates.enter(3, 2).is_some());
            drop(owner);
            assert!(signal.finished.get().is_some());
        });
        assert!(gates.active.lock().unwrap().is_empty());
    }

    #[test]
    fn waiting_reader_can_publish_after_background_job_loses_its_actor() {
        let gates = ReplayPublications::default();
        thread::scope(|scope| {
            let mut owner = gates.enter(1, 2).unwrap();
            owner.abandoned_background = true;
            let signal = gates.claim((1, 2)).err().unwrap();
            let reader = scope.spawn(|| gates.enter(1, 2).is_some());
            let deadline = Instant::now() + Duration::from_secs(5);
            while Arc::strong_count(&signal) < 3 {
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
            drop(owner);
            assert!(reader.join().unwrap());
        });
    }

    #[test]
    fn failed_publication_releases_waiters_and_allows_a_later_request_to_retry() {
        let gates = ReplayPublications::default();
        let owner = gates.enter(1, 2).unwrap();
        let waiter = gates.claim((1, 2)).err().unwrap();
        assert!(
            std::panic::catch_unwind(move || {
                let _guard = owner;
                panic!("interrupted publication");
            })
            .is_err()
        );
        assert!(waiter.finished.get().is_some());
        assert!(gates.enter(1, 2).is_some());
    }
}
