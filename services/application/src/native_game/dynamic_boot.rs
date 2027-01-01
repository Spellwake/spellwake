//! Retry only the idempotent reads and evidence-bound registrations used at startup.
use crate::backend::{BackendClient, RpcDiagnosticError};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::time::{Duration, Instant};
use uuid::Uuid;

// The input lookup and the two post-compilation refreshes use separate budgets.
// Both refreshes share one deadline across all pages, registrations and retries.
const BOOT_BUDGET: Duration = Duration::from_secs(180);
const READ_ATTEMPT_LIMIT: Duration = Duration::from_secs(30);
const REGISTER_ATTEMPT_LIMIT: Duration = Duration::from_secs(90);
const BACKOFF_MS: [u64; 3] = [250, 500, 1000];

pub(super) struct DynamicBoot<'a> {
    backend: &'a BackendClient,
    deadline: Instant,
}

impl<'a> DynamicBoot<'a> {
    pub(super) fn new(backend: &'a BackendClient) -> Self {
        Self {
            backend,
            deadline: Instant::now() + BOOT_BUDGET,
        }
    }

    pub(super) fn register(
        &self,
        name: &'static str,
        payload: &Value,
    ) -> Result<String, RpcDiagnosticError> {
        // Spread the large manifest uploads even when every machine's first attempt succeeds.
        let delay = jitter(750);
        if delay < self.deadline.saturating_duration_since(Instant::now()) {
            std::thread::sleep(delay);
        }
        self.call(name, payload, REGISTER_ATTEMPT_LIMIT)
    }

    pub(super) fn rpc<T: DeserializeOwned>(
        &self,
        name: &'static str,
        payload: &Value,
    ) -> Result<T, RpcDiagnosticError> {
        self.call(name, payload, READ_ATTEMPT_LIMIT)
    }

    fn call<T: DeserializeOwned>(
        &self,
        name: &'static str,
        payload: &Value,
        attempt_limit: Duration,
    ) -> Result<T, RpcDiagnosticError> {
        retry(
            name,
            self.deadline,
            attempt_limit,
            |timeout| {
                self.backend
                    .rpc_diagnostic_with_timeout(name, payload, timeout)
            },
            std::thread::sleep,
        )
    }
}

fn jitter(window_ms: u64) -> Duration {
    Duration::from_millis((Uuid::new_v4().as_u128() % u128::from(window_ms)) as u64)
}

fn retryable(error: &RpcDiagnosticError) -> bool {
    match error {
        RpcDiagnosticError::InterruptedBody => true,
        RpcDiagnosticError::Http { status, pg_code } => {
            error.is_retryable()
                || matches!(status, 408 | 409)
                || matches!(pg_code.as_deref(), Some("55P03" | "23505"))
        }
        _ => error.is_retryable(),
    }
}

fn retry<T>(
    name: &'static str,
    deadline: Instant,
    attempt_limit: Duration,
    mut call: impl FnMut(Duration) -> Result<T, RpcDiagnosticError>,
    mut sleep: impl FnMut(Duration),
) -> Result<T, RpcDiagnosticError> {
    let mut retries = 0;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(RpcDiagnosticError::Transport("boot_deadline"));
        }
        let error = match call(remaining.min(attempt_limit)) {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        let Some(&base) = BACKOFF_MS.get(retries).filter(|_| retryable(&error)) else {
            return Err(error);
        };
        let delay = Duration::from_millis(base) + jitter(base);
        if delay >= deadline.saturating_duration_since(Instant::now()) {
            return Err(error);
        }
        retries += 1;
        tracing::warn!(
            rpc = name,
            error = %error.safe_tag(),
            retry = retries,
            delay_ms = delay.as_millis(),
            "retrying dynamic release startup RPC"
        );
        sleep(delay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backend::BackendConfig,
        test_http::{Mock, Step},
    };
    use serde_json::json;

    fn http(status: u16, code: &str) -> RpcDiagnosticError {
        RpcDiagnosticError::Http {
            status,
            pg_code: Some(code.to_owned()),
        }
    }

    #[test]
    fn registration_replays_the_same_payload_after_transient_failures() {
        let path = "/rest/v1/rpc/register_dynamic_constructed_release";
        let mut gateway = Step::json(path, json!({}));
        gateway.status = 502;
        let mut contention = Step::json(path, json!({"code":"55P03"}));
        contention.status = 400;
        let mut interrupted = Step::json(path, Value::Null);
        interrupted.raw_response =
            Some(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n\"part".to_vec());
        let mock = Mock::new(vec![
            gateway,
            contention,
            interrupted,
            Step::json(path, json!("pin")),
        ]);
        let client = BackendClient::new(
            BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
            "dynamic-boot-test",
            Duration::from_secs(5),
        )
        .unwrap();
        let payload = json!({"p_manifest": "fixture"});
        let result =
            DynamicBoot::new(&client).register("register_dynamic_constructed_release", &payload);
        assert_eq!(result.as_deref(), Ok("pin"));
        let requests = mock.finish();
        assert_eq!(requests.len(), 4);
        assert!(requests.iter().all(|r| r.2 == requests[0].2));
    }

    #[test]
    fn read_and_registration_attempts_have_distinct_limits_within_the_boot_budget() {
        assert_eq!(BOOT_BUDGET, Duration::from_secs(180));
        for (limit, seconds) in [(READ_ATTEMPT_LIMIT, 30), (REGISTER_ATTEMPT_LIMIT, 90)] {
            let timeout = retry("fixture", Instant::now() + BOOT_BUDGET, limit, Ok, |_| {
                panic!("unexpected backoff")
            })
            .unwrap();
            assert_eq!(timeout, Duration::from_secs(seconds));
        }
    }

    #[test]
    fn deterministic_errors_return_immediately() {
        for error in [
            RpcDiagnosticError::Configuration,
            RpcDiagnosticError::Decode("json"),
            RpcDiagnosticError::Decode("body"),
            http(400, "P0001"),
            http(403, "42501"),
            http(422, "22023"),
        ] {
            let mut calls = 0;
            let result = retry::<()>(
                "fixture",
                Instant::now() + BOOT_BUDGET,
                READ_ATTEMPT_LIMIT,
                |_| {
                    calls += 1;
                    Err(error.clone())
                },
                |_| panic!("unexpected backoff"),
            );
            assert_eq!(result, Err(error));
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn transient_errors_exhaust_four_attempts_with_bounded_backoff() {
        for error in [
            RpcDiagnosticError::Transport("timeout"),
            RpcDiagnosticError::Transport("connect"),
            http(408, ""),
            http(409, ""),
            http(429, ""),
            http(504, ""),
            http(400, "40001"),
            http(400, "40P01"),
            http(400, "55P03"),
            http(400, "57014"),
            http(400, "23505"),
        ] {
            let mut calls = 0;
            let mut sleeps = Vec::new();
            let result = retry::<()>(
                "fixture",
                Instant::now() + BOOT_BUDGET,
                REGISTER_ATTEMPT_LIMIT,
                |timeout| {
                    assert_eq!(timeout, REGISTER_ATTEMPT_LIMIT);
                    calls += 1;
                    Err(error.clone())
                },
                |delay| sleeps.push(delay),
            );
            assert_eq!(result, Err(error));
            assert_eq!(calls, 4);
            assert_eq!(sleeps.len(), 3);
            for (delay, base) in sleeps.into_iter().zip(BACKOFF_MS) {
                let base = Duration::from_millis(base);
                assert!((base..base * 2).contains(&delay));
            }
        }
    }

    #[test]
    fn shared_deadline_caps_requests_and_prevents_late_retries() {
        let remaining = Duration::from_millis(100);
        let result = retry::<()>(
            "fixture",
            Instant::now() + remaining,
            REGISTER_ATTEMPT_LIMIT,
            |timeout| {
                assert!(timeout <= remaining);
                Err(http(503, ""))
            },
            |_| panic!("backoff would exceed deadline"),
        );
        assert_eq!(result, Err(http(503, "")));
        assert_eq!(
            retry::<()>(
                "fixture",
                Instant::now(),
                READ_ATTEMPT_LIMIT,
                |_| panic!("expired budget"),
                |_| panic!("expired budget"),
            ),
            Err(RpcDiagnosticError::Transport("boot_deadline"))
        );
    }
}
