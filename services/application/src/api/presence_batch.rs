//! One process-wide writer, retained when the live catalogue router is replaced.
use super::*;
use crate::social::{PresenceStatus, SocialPerson};
use chrono::{DateTime, Utc};

const CAPACITY: usize = 16_384;
const CHUNK: usize = 512;
const INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Serialize, PartialEq)]
struct Heartbeat {
    account_id: Uuid,
    session_id: Uuid,
    expires_at: u64,
    status: PresenceStatus,
    observed_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct Live {
    account_id: Uuid,
    status: PresenceStatus,
}

/// Only verified observations enter this queue. It holds no bearer credentials.
#[derive(Clone)]
pub struct PresenceBatch {
    backend: BackendConfig,
    dirty: Arc<Mutex<BTreeMap<Uuid, Heartbeat>>>,
}

impl ApiConfig {
    /// Create a writer for this API's database.
    /// # Errors
    /// Returns a configuration error for an invalid backend URL or key.
    pub fn presence_batch(&self) -> Result<PresenceBatch, crate::backend::BackendError> {
        Ok(PresenceBatch {
            backend: self.backend_config()?,
            dirty: Default::default(),
        })
    }
    #[must_use]
    pub fn with_presence_batch(mut self, batch: PresenceBatch) -> Self {
        self.presence = Some(batch);
        self
    }
}

impl PresenceBatch {
    #[cfg(test)]
    pub(super) fn shares_queue(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.dirty, &other.dirty)
    }

    pub(super) fn record(
        &self,
        actor: &RequestActor,
        status: PresenceStatus,
        observed_at: DateTime<Utc>,
    ) -> bool {
        let Some(account_id) = actor.account() else {
            return false;
        };
        let Ok(mut dirty) = self.dirty.lock() else {
            return false;
        };
        if dirty
            .get(&account_id)
            .is_some_and(|h| h.observed_at > observed_at)
        {
            return true;
        }
        if status == PresenceStatus::Offline {
            // Already committed synchronously by the caller RPC.
            dirty.remove(&account_id);
        } else {
            if dirty.len() >= CAPACITY && !dirty.contains_key(&account_id) {
                return false;
            }
            dirty.insert(
                account_id,
                Heartbeat {
                    account_id,
                    session_id: actor.session(),
                    expires_at: actor.retention_key().1,
                    status,
                    observed_at,
                },
            );
        }
        true
    }

    pub(super) fn overlay(&self, viewer_account_id: Uuid, people: &mut [SocialPerson]) {
        // The projection is a prefilter. A block or friendship change can
        // commit before a newer heartbeat, so recheck the viewer in the RPC.
        let updates = {
            let Ok(dirty) = self.dirty.lock() else {
                return;
            };
            people
                .iter()
                .filter(|p| p.presence.is_some())
                .filter_map(|p| dirty.get(&p.id).copied())
                .collect::<Vec<_>>()
        };
        if updates.is_empty() {
            return;
        }
        let Ok(client) = BackendClient::new(
            self.backend.clone(),
            "spellwake-presence",
            Duration::from_secs(3),
        ) else {
            return;
        };
        let Ok(live) = client.rpc_diagnostic::<Vec<Live>>(
            "live_presence_updates",
            &json!({"p_viewer_account_id":viewer_account_id,"p_updates": updates}),
        ) else {
            return;
        };
        for person in people {
            if person.presence.is_some()
                && let Some(h) = live.iter().find(|h| h.account_id == person.id)
            {
                person.presence = Some(h.status);
            }
        }
    }

    fn flush(&self) {
        let snapshot = {
            let Ok(mut dirty) = self.dirty.lock() else {
                return;
            };
            let cutoff = Utc::now() - chrono::Duration::seconds(90);
            dirty.retain(|_, h| h.observed_at > cutoff);
            dirty.values().copied().collect::<Vec<_>>()
        };
        if snapshot.is_empty() {
            return;
        }
        let Ok(client) = BackendClient::new(
            self.backend.clone(),
            "spellwake-presence",
            Duration::from_secs(3),
        ) else {
            tracing::warn!("presence backend unavailable");
            return;
        };
        let deadline = Instant::now() + Duration::from_secs(8);
        for chunk in snapshot.chunks(CHUNK) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                tracing::warn!("presence flush deadline reached");
                return;
            }
            if let Err(err) = client.rpc_diagnostic_with_timeout::<usize>(
                "flush_account_presence",
                &json!({"p_updates":chunk}),
                remaining,
            ) {
                tracing::warn!(reason=%err.safe_tag(),"presence flush failed");
                return;
            }
            // Retain any newer heartbeat that arrived during the RPC.
            if let Ok(mut dirty) = self.dirty.lock() {
                for h in chunk {
                    if dirty.get(&h.account_id) == Some(h) {
                        dirty.remove(&h.account_id);
                    }
                }
            }
        }
    }

    /// Serialize periodic writes and make one final bounded pass after HTTP drain.
    pub async fn run(self, mut stop: tokio::sync::oneshot::Receiver<()>) {
        let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + INTERVAL, INTERVAL);
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let stopping = tokio::select! {
                biased;
                _ = &mut stop => true,
                _ = timer.tick() => false,
            };
            let batch = self.clone();
            if tokio::task::spawn_blocking(move || batch.flush())
                .await
                .is_err()
            {
                tracing::warn!("presence flush worker failed");
            }
            if stopping {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_http::{Mock, Step};

    #[tokio::test]
    async fn shutdown_drains_bounded_chunks_and_coalesces_each_account() {
        let path = "/rest/v1/rpc/flush_account_presence";
        let backend = Mock::new(vec![
            Step::json(path, json!(CHUNK)),
            Step::json(path, json!(1)),
        ]);
        let batch = tests_config(&backend);
        let now = Utc::now();
        for _ in 0..=CHUNK {
            let id = &RequestActor::for_test(Some(Uuid::new_v4()), u64::MAX);
            assert!(batch.record(
                id,
                PresenceStatus::Online,
                now - chrono::Duration::seconds(2)
            ));
            assert!(batch.record(id, PresenceStatus::Away, now));
            assert!(batch.record(
                id,
                PresenceStatus::Online,
                now - chrono::Duration::seconds(1)
            ));
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        tx.send(()).unwrap();
        batch.clone().run(rx).await;
        assert!(batch.dirty.lock().unwrap().is_empty());
        let mut ids = std::collections::HashSet::new();
        for call in backend.finish() {
            let body: Value = serde_json::from_slice(&call.2).unwrap();
            let rows = body["p_updates"].as_array().unwrap();
            assert!(rows.len() <= CHUNK);
            for row in rows {
                assert_eq!(row["status"], "away");
                assert!(row["session_id"].is_string());
                assert_eq!(row["expires_at"], u64::MAX);
                assert!(ids.insert(row["account_id"].as_str().unwrap().to_owned()));
            }
        }
        assert_eq!(ids.len(), CHUNK + 1);
    }

    fn tests_config(backend: &Mock) -> PresenceBatch {
        super::super::tests::config(&backend.base)
            .presence_batch()
            .unwrap()
    }

    #[test]
    fn failed_flush_is_retried_and_live_overlay_respects_peer_visibility_and_newer_database_status()
    {
        let path = "/rest/v1/rpc/flush_account_presence";
        let mut failure = Step::json(path, json!({"code":"57014"}));
        failure.status = 500;
        let id = Uuid::new_v4();
        let actor = RequestActor::for_test(Some(id), u64::MAX);
        let viewer = Uuid::new_v4();
        let live = "/rest/v1/rpc/live_presence_updates";
        let backend = Mock::new(vec![
            failure,
            Step::json(live, json!([])),
            Step::json(live, json!([{"account_id":id,"status":"online"}])),
            Step::json(path, json!(1)),
        ]);
        let batch = tests_config(&backend);
        let now = Utc::now();
        assert!(batch.record(&actor, PresenceStatus::Online, now));
        batch.flush();
        let mut peer: SocialPerson = serde_json::from_value(json!({
            "id":id,"username":"tester","isDeleted":false,"relationship":"friend",
            "friendshipId":Uuid::new_v4(),"isBlocked":false,"canContact":true,
            "conversationId":null,"unreadMessages":"0","supporter":false,"presence":null
        }))
        .unwrap();
        batch.overlay(viewer, std::slice::from_mut(&mut peer));
        assert_eq!(peer.presence, None);
        peer.presence = Some(PresenceStatus::Offline);
        batch.overlay(viewer, std::slice::from_mut(&mut peer));
        assert_eq!(peer.presence, Some(PresenceStatus::Offline));
        batch.overlay(viewer, std::slice::from_mut(&mut peer));
        assert_eq!(peer.presence, Some(PresenceStatus::Online));
        batch.flush();
        assert!(batch.dirty.lock().unwrap().is_empty());
        let calls = backend.finish();
        assert_eq!(calls.len(), 4);
        for call in &calls[1..3] {
            let payload: Value = serde_json::from_slice(&call.2).unwrap();
            assert_eq!(payload["p_viewer_account_id"], json!(viewer));
            assert_eq!(payload["p_updates"][0]["account_id"], json!(id));
        }
    }
}
