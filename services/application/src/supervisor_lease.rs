//! Elect pollers across replicas without a database round trip per tick.
//! This gates discovery only. An in-flight command can outlast leadership,
//! so writes must still enforce their own transactional preconditions.
use crate::backend::BackendClient;
use serde_json::json;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

// The database grants 20 seconds. Measure from before sending the request
// and renew early, leaving room for network latency and idle tick backoff.
const RENEW_AFTER: Duration = Duration::from_secs(10);
const RETRY_AFTER: Duration = Duration::from_secs(15);
const RPC_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) struct SupervisorLease {
    domain: &'static str,
    worker: Uuid,
    decision: Mutex<Option<(Instant, bool)>>,
}

impl SupervisorLease {
    pub(crate) fn new(domain: &'static str) -> Self {
        Self {
            domain,
            worker: Uuid::new_v4(),
            decision: Mutex::default(),
        }
    }

    /// Called on a blocking worker. Concurrent loops share a single refresh,
    /// including negative decisions during a burst of AI wake notifications.
    pub(crate) fn allows(&self, backend: &BackendClient) -> bool {
        self.check(Instant::now, || {
            backend
                .rpc_diagnostic_with_timeout(
                    "claim_supervisor_lease",
                    &json!({"p_domain": self.domain, "p_worker": self.worker}),
                    RPC_TIMEOUT,
                )
                .map_err(|error| tracing::warn!(?error, "supervisor election unavailable"))
        })
    }

    /// Observe a grant without extending it on behalf of another polling loop.
    pub(crate) fn held(&self) -> bool {
        self.decision
            .lock()
            .is_ok_and(|cached| matches!(*cached, Some((until, true)) if Instant::now() < until))
    }

    fn check(&self, now: impl Fn() -> Instant, claim: impl FnOnce() -> Result<bool, ()>) -> bool {
        let Ok(mut cached) = self.decision.lock() else {
            return false;
        };
        let started = now();
        if let Some((until, leader)) = *cached
            && started < until
        {
            return leader;
        }
        let (leader, ttl) = match claim() {
            Ok(true) => (true, RENEW_AFTER),
            Ok(false) => (false, RETRY_AFTER),
            Err(()) => (false, RPC_TIMEOUT),
        };
        let until = started + ttl;
        *cached = Some((until, leader));
        leader && now() < until
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_replicas_cache_wins_and_losses_and_fail_closed_on_renewal() {
        let start = Instant::now();
        let replicas: Vec<_> = (0..5).map(|_| SupervisorLease::new("ai_binding")).collect();
        for (index, lease) in replicas.iter().enumerate() {
            assert_eq!(lease.check(|| start, || Ok(index == 0)), index == 0);
        }
        for tick in 1..100 {
            let now = start + Duration::from_millis(tick * 100);
            assert_eq!(
                replicas
                    .iter()
                    .filter(|lease| lease.check(|| now, || panic!("extra claim")))
                    .count(),
                1
            );
        }
        assert!(!replicas[0].check(|| start + RENEW_AFTER, || Err(())));
        assert!(replicas[1].check(|| start + RETRY_AFTER, || Ok(true)));
    }

    #[test]
    fn a_delayed_success_does_not_extend_the_local_window() {
        let lease = SupervisorLease::new("lifecycle");
        let now = std::cell::Cell::new(Instant::now());
        assert!(!lease.check(
            || now.get(),
            || {
                now.set(now.get() + RENEW_AFTER);
                Ok(true)
            }
        ));
    }
}
