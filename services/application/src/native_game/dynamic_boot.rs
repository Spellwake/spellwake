//! Retry only the idempotent reads and evidence-bound registrations used at startup.
use crate::backend::{BackendClient, RpcDiagnosticError};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use uuid::Uuid;

// The input lookup and the two post-compilation refreshes use separate budgets.
// Both refreshes share one deadline across all pages, registrations and retries.
const BOOT_BUDGET: Duration = Duration::from_secs(180);
const READ_ATTEMPT_LIMIT: Duration = Duration::from_secs(30);
const REGISTER_ATTEMPT_LIMIT: Duration = Duration::from_secs(90);
const BACKOFF_MS: [u64; 3] = [250, 500, 1000];

// At most 4,000 UUID bindings (under 640 KiB) per 1 MiB bounded response.
pub(super) const ADDITIONS_PAGE: usize = 4000;

pub(super) struct ReleaseInputs<'a> {
    pub parent: Uuid,
    pub evidence: &'a str,
    pub kernel: &'a str,
    pub rules: &'a str,
    pub source: &'a str,
    pub legality: Uuid,
    pub commander_format: Option<Uuid>,
}

#[derive(serde::Deserialize)]
struct Probe {
    busy: bool,
    conflict: bool,
    pin: Option<String>,
}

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

    // Preserve v110 IDs when their evidence matches. Additions and per-card
    // decisions can change independently of the original UUID seed. If that
    // slot is occupied by different bytes, bind a new ID to the entire original
    // candidate (including its seeded ID), then serialize and verify it again.
    pub(super) fn register<T>(
        &self,
        inputs: ReleaseInputs<'_>,
        initial: Uuid,
        mut prepare: impl FnMut(Uuid) -> Result<(String, String, T), &'static str>,
    ) -> Result<T, &'static str> {
        let mut release = initial;
        loop {
            let (manifest, pin, verified) = prepare(release)?;
            let result = self
                .publish(&inputs, release, &pin, &manifest)
                .map_err(|err| {
                    tracing::error!(error = %err.safe_tag(), parent = %inputs.parent, %release,
                    "dynamic release startup RPC failed");
                    "dynamic_registration_failed"
                })?;
            match result {
                Some(actual) if actual == pin => return Ok(verified),
                None if release == initial => {
                    let hash = Sha256::digest(format!("dynamic-release-content-v1/{pin}"));
                    let mut id = [0; 16];
                    id.copy_from_slice(&hash[..16]);
                    release = uuid::Builder::from_custom_bytes(id).into_uuid();
                    if release == initial {
                        return Err("dynamic_release_collision");
                    }
                }
                _ => return Err("dynamic_evidence_mismatch"),
            }
        }
    }

    fn publish(
        &self,
        inputs: &ReleaseInputs<'_>,
        release: Uuid,
        pin: &str,
        manifest: &str,
    ) -> Result<Option<String>, RpcDiagnosticError> {
        let (kind, name) = if inputs.commander_format.is_some() {
            ("commander", "register_dynamic_commander_release")
        } else {
            ("constructed", "register_dynamic_constructed_release")
        };
        let mut payload = json!({
            "p_parent": inputs.parent, "p_evidence": inputs.evidence,
            "p_kernel": inputs.kernel, "p_rules": inputs.rules, "p_source": inputs.source,
        });
        let mut key = payload.clone();
        key["p_kind"] = json!(kind);
        key["p_release"] = json!(release);
        key["p_pin"] = json!(pin);
        key["p_legality"] = json!(inputs.legality);
        key["p_format"] = json!(inputs.commander_format);
        let probe = || self.rpc::<Probe>("read_registered_dynamic_release_pin", &key);
        let worker = Uuid::new_v4();
        let mut elected = false;
        let mut poll_ms = 100;
        loop {
            let state = probe()?;
            if state.pin.is_some() || state.conflict {
                return Ok(state.pin);
            }
            if elected {
                break;
            }
            if !state.busy
                && self.rpc::<bool>(
                    "claim_dynamic_release_upload",
                    &json!({"p_release":release, "p_worker":worker}),
                )?
            {
                // A publisher may have committed between the miss and claim.
                elected = true;
                continue;
            }
            let remaining = self.deadline.saturating_duration_since(Instant::now());
            std::thread::sleep(remaining.min(Duration::from_millis(poll_ms) + jitter(poll_ms)));
            poll_ms = (poll_ms * 2).min(750);
        }
        payload["p_manifest"] = json!(manifest);
        let mut first = true;
        retry(
            name,
            self.deadline,
            REGISTER_ATTEMPT_LIMIT,
            |timeout| {
                if !first {
                    // The prior upload may have committed despite a lost HTTP reply.
                    let state = probe()?;
                    if state.pin.is_some() || state.conflict {
                        return Ok(state.pin);
                    }
                }
                first = false;
                let remaining = self.deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(RpcDiagnosticError::Transport("boot_deadline"));
                }
                self.backend
                    .rpc_diagnostic_with_timeout(name, &payload, timeout.min(remaining))
                    .map(Some)
            },
            std::thread::sleep,
        )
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
                || matches!(pg_code.as_deref(), Some("55P03" | "23505" | "57P03"))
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

    const READ: &str = "/rest/v1/rpc/read_registered_dynamic_release_pin";
    const CLAIM: &str = "/rest/v1/rpc/claim_dynamic_release_upload";
    const REGISTER: &str = "/rest/v1/rpc/register_dynamic_constructed_release";

    fn probe(pin: Option<&str>, busy: bool) -> Step {
        Step::json(READ, json!({"pin":pin,"busy":busy,"conflict":false}))
    }

    fn inputs() -> ReleaseInputs<'static> {
        ReleaseInputs {
            parent: Uuid::from_u128(1),
            evidence: "parent-pin",
            kernel: "kernel",
            rules: "rules",
            source: "source",
            legality: Uuid::from_u128(2),
            commander_format: None,
        }
    }

    fn client(mock: &Mock) -> BackendClient {
        BackendClient::new(
            BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
            "dynamic-boot-test",
            Duration::from_secs(5),
        )
        .unwrap()
    }

    #[test]
    fn warm_or_waiting_workers_never_send_the_manifest() {
        for steps in [
            vec![probe(Some("pin"), false)],
            vec![probe(None, true), probe(Some("pin"), false)],
            vec![
                probe(None, false),
                Step::json(CLAIM, json!(false)),
                probe(Some("pin"), false),
            ],
            vec![
                probe(None, false),
                Step::json(CLAIM, json!(true)),
                probe(Some("pin"), false),
            ],
        ] {
            let mock = Mock::new(steps);
            let client = client(&mock);
            let result = DynamicBoot::new(&client).publish(&inputs(), Uuid::nil(), "pin", "large");
            assert_eq!(result, Ok(Some("pin".to_string())));
            for (path, _, body) in mock.finish() {
                let body: Value = serde_json::from_slice(&body).unwrap();
                assert!(body.get("p_manifest").is_none());
                if path == READ {
                    assert_eq!(body["p_pin"], "pin");
                    assert_eq!(body["p_rules"], "rules");
                    assert_eq!(body["p_source"], "source");
                }
            }
        }
    }

    #[test]
    fn occupied_id_rekeys_changed_card_and_verifies_the_new_pin() {
        let mock = Mock::new(vec![
            Step::json(READ, json!({"pin":null,"busy":false,"conflict":true})),
            probe(None, false),
            Step::json(CLAIM, json!(true)),
            probe(None, true),
            Step::json(REGISTER, json!("new")),
        ]);
        let client = client(&mock);
        let id = DynamicBoot::new(&client)
            .register(inputs(), Uuid::nil(), |id| {
                Ok((
                    json!({"releaseId":id,"cards":["changed"]}).to_string(),
                    if id.is_nil() { "old" } else { "new" }.to_owned(),
                    id,
                ))
            })
            .unwrap();
        assert!(!id.is_nil());
        let requests = mock.finish();
        let body: Value = serde_json::from_slice(&requests.last().unwrap().2).unwrap();
        assert_eq!(
            body["p_manifest"],
            json!({"releaseId":id,"cards":["changed"]}).to_string()
        );
    }

    #[test]
    fn wrong_pin_fails_closed() {
        let mock = Mock::new(vec![probe(Some("wrong"), false)]);
        let client = client(&mock);
        let result = DynamicBoot::new(&client).register(inputs(), Uuid::nil(), |_| {
            Ok(("manifest".into(), "pin".into(), ()))
        });
        assert_eq!(result, Err("dynamic_evidence_mismatch"));
        mock.finish();
    }

    #[test]
    fn registration_reprobes_before_replaying_or_accepting_a_lost_reply() {
        let mut gateway = Step::json(REGISTER, json!({}));
        gateway.status = 502;
        let mut interrupted = Step::json(REGISTER, Value::Null);
        interrupted.raw_response =
            Some(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n\"part".to_vec());
        let mock = Mock::new(vec![
            probe(None, false),
            Step::json(CLAIM, json!(true)),
            probe(None, true),
            gateway,
            probe(None, true),
            interrupted,
            probe(Some("pin"), false),
        ]);
        let client = client(&mock);
        let result = DynamicBoot::new(&client).publish(&inputs(), Uuid::nil(), "pin", "fixture");
        assert_eq!(result, Ok(Some("pin".to_owned())));
        let requests = mock.finish();
        assert_eq!(requests[3].2, requests[5].2);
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
            http(400, "57P03"),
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
