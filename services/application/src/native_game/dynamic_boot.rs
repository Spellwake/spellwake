//! Retry only the idempotent reads and evidence-bound registrations used at startup.
use crate::backend::{BackendClient, RpcDiagnosticError};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use uuid::Uuid;

// The input lookup and the two post-compilation refreshes use separate budgets.
// Both refreshes share one deadline across all pages, registrations and retries.
const BOOT_BUDGET: Duration = Duration::from_secs(240);
const READ_ATTEMPT_LIMIT: Duration = Duration::from_secs(30);
const REGISTER_ATTEMPT_LIMIT: Duration = Duration::from_secs(150);
const BACKOFF_MS: [u64; 3] = [250, 500, 1000];

pub(super) fn release_client(
    config: crate::backend::BackendConfig,
) -> Result<BackendClient, crate::backend::BackendError> {
    BackendClient::new(config, "spellwake-native-views", REGISTER_ATTEMPT_LIMIT)
}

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

#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize)]
struct Generation {
    release: Uuid,
    epoch: Option<Uuid>,
}

#[derive(serde::Deserialize)]
struct CommanderInput<T> {
    rules: T,
    current: Option<Generation>,
}

struct BootIntent {
    current: Option<Generation>,
    allow_rollback: bool,
}

#[derive(serde::Deserialize)]
struct Probe {
    current: Option<Generation>,
    busy: bool,
    conflict: bool,
    pin: Option<String>,
    pending: bool,
}

impl ReleaseInputs<'_> {
    fn key(&self, release: Uuid, pin: &str) -> Value {
        json!({
            "p_kind": if self.commander_format.is_some() { "commander" } else { "constructed" },
            "p_release": release, "p_pin": pin, "p_parent": self.parent, "p_evidence": self.evidence,
            "p_kernel": self.kernel, "p_rules": self.rules, "p_source": self.source,
            "p_legality": self.legality, "p_format": self.commander_format,
        })
    }
}

enum Handoff {
    Verify(Value),
    Activate(Uuid),
}

/// One boot or reload owns the final check of its exact Commander generation.
/// Dropping a failed preparation leaves the previous admission unchanged.
pub struct ReleaseStartup {
    shutdown: watch::Receiver<bool>,
    intent: std::cell::OnceCell<BootIntent>,
    commander: std::cell::OnceCell<(BackendClient, String, Handoff)>,
}

impl Default for ReleaseStartup {
    fn default() -> Self {
        Self::new(watch::channel(false).1)
    }
}

impl ReleaseStartup {
    pub fn new(shutdown: watch::Receiver<bool>) -> Self {
        Self {
            shutdown,
            intent: std::cell::OnceCell::new(),
            commander: std::cell::OnceCell::new(),
        }
    }

    pub(crate) fn cancelled(&self) -> bool {
        *self.shutdown.borrow()
    }

    /// Call only after the listener, router, clients and supervisors are prepared.
    pub fn activate(self) -> Result<(), &'static str> {
        if self.cancelled() {
            return Err("startup_cancelled");
        }
        if let Some((backend, pin, handoff)) = self.commander.get() {
            let intent = self.intent.get().ok_or("missing_commander_generation")?;
            let observed = intent.current;
            let boot = DynamicBoot::new(backend, &self);
            match handoff {
                Handoff::Verify(key) => {
                    // A warm release can be displaced while Constructed loads.
                    // Never activate a candidate on the strength of a warm hit.
                    let state: Probe = boot
                        .rpc("read_registered_dynamic_release_pin", key)
                        .map_err(|_| "commander_handoff_failed")?;
                    if state.current != observed
                        || state.pending
                        || state.conflict
                        || state.pin.as_ref() != Some(pin)
                    {
                        return Err("commander_no_longer_admitted");
                    }
                }
                Handoff::Activate(release) => {
                    let actual: String = boot
                        .rpc(
                            "activate_dynamic_commander_release",
                            &json!({"p_release":release,"p_pin":pin,
                                "p_expected_predecessor":observed.map(|g| g.release),
                                "p_expected_epoch":observed.and_then(|g| g.epoch),
                                "p_allow_rollback":intent.allow_rollback}),
                        )
                        .map_err(|_| "commander_activation_failed")?;
                    if actual != *pin {
                        return Err("commander_activation_mismatch");
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) struct DynamicBoot<'a> {
    startup: &'a ReleaseStartup,
    backend: &'a BackendClient,
    deadline: Instant,
}

impl<'a> DynamicBoot<'a> {
    pub(super) fn new(backend: &'a BackendClient, startup: &'a ReleaseStartup) -> Self {
        Self {
            startup,
            backend,
            deadline: Instant::now() + BOOT_BUDGET,
        }
    }

    // Bind the deployment decision to the same snapshot as the vocabulary,
    // before fetching rules or compiling. Pin probes can never replace it.
    pub(super) fn commander_input<T: DeserializeOwned>(
        &self,
        parent: Uuid,
        allow_rollback: bool,
    ) -> Result<T, RpcDiagnosticError> {
        let input: CommanderInput<T> =
            self.rpc("read_dynamic_commander_boot", &json!({"p_parent":parent}))?;
        self.startup
            .intent
            .set(BootIntent {
                current: input.current,
                allow_rollback,
            })
            .map_err(|_| RpcDiagnosticError::Configuration)?;
        Ok(input.rules)
    }

    fn check_shutdown(&self) -> Result<(), RpcDiagnosticError> {
        if self.startup.cancelled() {
            return Err(RpcDiagnosticError::Configuration);
        }
        Ok(())
    }

    fn pause(&self, delay: Duration) {
        let until = Instant::now() + delay;
        while !self.startup.cancelled() {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            std::thread::sleep(remaining.min(Duration::from_millis(25)));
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
        let intent = inputs
            .commander_format
            .map(|_| {
                self.startup
                    .intent
                    .get()
                    .ok_or("missing_commander_generation")
            })
            .transpose()?;
        let mut release = initial;
        loop {
            self.check_shutdown().map_err(|_| "startup_cancelled")?;
            let (manifest, pin, verified) = prepare(release)?;
            let result = self
                .publish(&inputs, release, &pin, &manifest)
                .map_err(|err| {
                    tracing::error!(error = %err.safe_tag(), parent = %inputs.parent, %release,
                    "dynamic release startup RPC failed");
                    "dynamic_registration_failed"
                })?;
            match result {
                Some((actual, pending)) if actual == pin => {
                    if let Some(intent) = intent {
                        let handoff =
                            if !pending && intent.current.is_some_and(|g| g.release == release) {
                                Handoff::Verify(inputs.key(release, &pin))
                            } else {
                                Handoff::Activate(release)
                            };
                        self.startup
                            .commander
                            .set((self.backend.clone(), pin, handoff))
                            .map_err(|_| "duplicate_commander_activation")?;
                    }
                    return Ok(verified);
                }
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
    ) -> Result<Option<(String, bool)>, RpcDiagnosticError> {
        let name = "register_leased_dynamic_release";
        let key = inputs.key(release, pin);
        let probe = || self.rpc::<Probe>("read_registered_dynamic_release_pin", &key);
        let new_lease = || json!({"p_release":release, "p_worker":Uuid::new_v4()});
        let acquire = |lease: &Value| -> Result<Option<Probe>, RpcDiagnosticError> {
            let mut elected = false;
            let mut poll_ms = 100;
            loop {
                let state = probe()?;
                if state.pin.is_some() || state.conflict {
                    return Ok(Some(state));
                }
                if elected {
                    return Ok(None);
                }
                if !state.busy && self.rpc::<bool>("claim_dynamic_release_upload", lease)? {
                    // A publisher may have committed between the miss and claim.
                    elected = true;
                    continue;
                }
                let remaining = self.deadline.saturating_duration_since(Instant::now());
                self.pause(remaining.min(Duration::from_millis(poll_ms) + jitter(poll_ms)));
                poll_ms = (poll_ms * 2).min(750);
            }
        };
        let mut lease = new_lease();
        if let Some(state) = acquire(&lease)? {
            return Ok(state.pin.map(|pin| (pin, state.pending)));
        }
        let mut payload = json!({
            "p_parent": inputs.parent, "p_evidence": inputs.evidence,
            "p_kernel": inputs.kernel, "p_rules": inputs.rules, "p_source": inputs.source,
            "p_release": release, "p_kind": key["p_kind"], "p_manifest": manifest,
        });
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
                        return Ok(state.pin.map(|pin| (pin, state.pending)));
                    }
                    // Renewal can wait behind a commit which clears the owner.
                    // Discard the old token and re-probe before any election.
                    // A live peer keeps us polling until it finishes or expires.
                    if !self.rpc::<bool>("renew_dynamic_release_upload", &lease)? {
                        lease = new_lease();
                        if let Some(state) = acquire(&lease)? {
                            return Ok(state.pin.map(|pin| (pin, state.pending)));
                        }
                    }
                }
                self.check_shutdown()?;
                payload["p_worker"] = lease["p_worker"].clone();
                first = false;
                let remaining = self.deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(RpcDiagnosticError::Transport("boot_deadline"));
                }
                self.backend
                    .rpc_diagnostic_with_timeout(name, &payload, timeout.min(remaining))
                    .map(|pin| Some((pin, inputs.commander_format.is_some())))
            },
            |delay| self.pause(delay),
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
                self.check_shutdown()?;
                self.backend
                    .rpc_diagnostic_with_timeout(name, payload, timeout)
            },
            |delay| self.pause(delay),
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
    const RENEW: &str = "/rest/v1/rpc/renew_dynamic_release_upload";
    const REGISTER: &str = "/rest/v1/rpc/register_leased_dynamic_release";

    fn probe(pin: Option<&str>, busy: bool) -> Step {
        Step::json(
            READ,
            json!({"pin":pin,"busy":busy,"conflict":false,"pending":false}),
        )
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
            let result = DynamicBoot::new(&client, &ReleaseStartup::default()).publish(
                &inputs(),
                Uuid::nil(),
                "pin",
                "large",
            );
            assert_eq!(result, Ok(Some(("pin".to_string(), false))));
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
            Step::json(
                READ,
                json!({"pin":null,"busy":false,"conflict":true,"pending":false}),
            ),
            probe(None, false),
            Step::json(CLAIM, json!(true)),
            probe(None, true),
            Step::json(REGISTER, json!("new")),
        ]);
        let client = client(&mock);
        let id = DynamicBoot::new(&client, &ReleaseStartup::default())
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
    fn failed_renewal_recovers_commit_or_waits_for_the_new_owner() {
        for peer_busy in [false, true] {
            let mut gateway = Step::json(REGISTER, json!({}));
            gateway.status = 504;
            let mut steps = vec![
                probe(None, false),
                Step::json(CLAIM, json!(true)),
                probe(None, true),
                gateway,
                probe(None, true),
                Step::json(RENEW, json!(false)),
            ];
            if peer_busy {
                steps.push(probe(None, true));
            }
            steps.push(probe(Some("pin"), false));
            let mock = Mock::new(steps);
            let client = client(&mock);
            let result = DynamicBoot::new(&client, &ReleaseStartup::default()).publish(
                &inputs(),
                Uuid::nil(),
                "pin",
                "large",
            );
            assert_eq!(result, Ok(Some(("pin".to_owned(), false))));
            let calls = mock.finish();
            let body = |n: usize| serde_json::from_slice::<Value>(&calls[n].2).unwrap();
            assert_eq!(calls.iter().filter(|c| c.0 == REGISTER).count(), 1);
            assert!(body(1)["p_worker"].is_string());
            assert_eq!(body(1)["p_worker"], body(3)["p_worker"]);
            assert_eq!(body(1), body(5));
            assert_eq!(calls[6].0, READ);
        }
    }

    #[test]
    fn an_expired_peer_requires_a_fresh_claim_before_retry() {
        let mut gateway = Step::json(REGISTER, json!({}));
        gateway.status = 504;
        let mock = Mock::new(vec![
            probe(None, false),
            Step::json(CLAIM, json!(true)),
            probe(None, true),
            gateway,
            probe(None, true),
            Step::json(RENEW, json!(false)),
            probe(None, true),
            probe(None, false),
            Step::json(CLAIM, json!(true)),
            probe(None, true),
            Step::json(REGISTER, json!("pin")),
        ]);
        let client = client(&mock);
        let result = DynamicBoot::new(&client, &ReleaseStartup::default()).publish(
            &inputs(),
            Uuid::nil(),
            "pin",
            "large",
        );
        assert_eq!(result, Ok(Some(("pin".to_owned(), false))));
        let calls = mock.finish();
        let body = |n: usize| serde_json::from_slice::<Value>(&calls[n].2).unwrap();
        assert_ne!(body(3)["p_worker"], body(10)["p_worker"]);
        assert_eq!(body(8)["p_worker"], body(10)["p_worker"]);
    }

    fn commander_probe(release: Uuid, epoch: Uuid, pin: Option<&str>, busy: bool) -> Step {
        Step::json(
            READ,
            json!({"busy":busy,"conflict":false,"pin":pin,"pending":false,
            "current":{"release":release,"epoch":epoch}}),
        )
    }

    fn vocabulary(current: Value) -> Step {
        Step::json(
            "/rest/v1/rpc/read_dynamic_commander_boot",
            json!({"rules":{"active":false,"vocabulary":"saved"},"current":current}),
        )
    }

    #[test]
    fn promotion_during_compilation_cannot_turn_a_warm_boot_into_rollback() {
        let blue = Uuid::new_v4();
        let green = Uuid::new_v4();
        let epoch = Uuid::new_v4();
        for allow in [false, true] {
            let mock = Mock::new(vec![
                vocabulary(json!({"release":blue,"epoch":Uuid::new_v4()})),
                // Green wins after the vocabulary read and before the first pin probe.
                commander_probe(green, epoch, Some("pin"), false),
                commander_probe(green, epoch, Some("pin"), false),
            ]);
            let client = client(&mock);
            let startup = ReleaseStartup::default();
            let boot = DynamicBoot::new(&client, &startup);
            let mut inputs = inputs();
            inputs.commander_format = Some(Uuid::from_u128(3));
            let rules: Value = boot.commander_input(inputs.parent, allow).unwrap();
            assert_eq!(rules["vocabulary"], "saved");
            boot.register(inputs, blue, |_| Ok(("manifest".into(), "pin".into(), ())))
                .unwrap();
            assert_eq!(startup.activate(), Err("commander_no_longer_admitted"));
            assert!(mock.finish()[1..].iter().all(|call| call.0 == READ));
        }
    }

    #[test]
    fn rollback_requires_explicit_intent_and_keeps_the_precompile_epoch() {
        let green = Uuid::new_v4();
        let epoch = Uuid::new_v4();
        let blue = Uuid::new_v4();
        for (allow, wait) in [(false, false), (true, false), (true, true)] {
            let mut steps = vec![vocabulary(json!({"release":green,"epoch":epoch}))];
            if wait {
                steps.push(commander_probe(green, epoch, None, true));
            }
            steps.push(commander_probe(
                green,
                if wait { Uuid::new_v4() } else { epoch },
                Some("pin"),
                false,
            ));
            let mut activation = Step::json(
                "/rest/v1/rpc/activate_dynamic_commander_release",
                json!("pin"),
            );
            if wait || !allow {
                activation.status = 400;
            }
            steps.push(activation);
            let mock = Mock::new(steps);
            let client = client(&mock);
            let startup = ReleaseStartup::default();
            let mut inputs = inputs();
            inputs.commander_format = Some(Uuid::from_u128(3));
            let boot = DynamicBoot::new(&client, &startup);
            boot.commander_input::<Value>(inputs.parent, allow).unwrap();
            boot.register(inputs, blue, |_| Ok(("manifest".into(), "pin".into(), ())))
                .unwrap();
            assert_eq!(startup.activate().is_ok(), allow && !wait);
            let calls = mock.finish();
            let body: Value = serde_json::from_slice(&calls.last().unwrap().2).unwrap();
            assert_eq!(body["p_release"], json!(blue));
            assert_eq!(body["p_expected_predecessor"], json!(green));
            assert_eq!(body["p_expected_epoch"], json!(epoch));
            assert_eq!(body["p_allow_rollback"], allow);
        }
    }

    #[test]
    fn warm_commander_must_still_be_admitted_at_handoff_without_reactivation() {
        let blue = Uuid::nil();
        let epoch = Uuid::new_v4();
        for (last, allowed) in [
            (commander_probe(blue, epoch, Some("pin"), false), true),
            // Blue is still admitted for existing servers, but the warming
            // process observed it before Green won and cannot roll it back.
            (
                commander_probe(Uuid::new_v4(), Uuid::new_v4(), Some("pin"), false),
                false,
            ),
            (
                commander_probe(blue, Uuid::new_v4(), Some("pin"), false),
                false,
            ),
            (probe(None, false), false),
            (probe(Some("different"), false), false),
            (
                Step::json(
                    READ,
                    json!({"busy":false,"conflict":false,"pin":"pin","pending":true}),
                ),
                false,
            ),
        ] {
            let mock = Mock::new(vec![
                vocabulary(json!({"release":blue,"epoch":epoch})),
                commander_probe(blue, epoch, Some("pin"), false),
                last,
            ]);
            let client = client(&mock);
            let startup = ReleaseStartup::default();
            let mut commander = inputs();
            commander.commander_format = Some(Uuid::from_u128(3));
            let boot = DynamicBoot::new(&client, &startup);
            boot.commander_input::<Value>(commander.parent, false)
                .unwrap();
            boot.register(commander, Uuid::nil(), |_| {
                Ok(("manifest".into(), "pin".into(), ()))
            })
            .unwrap();
            assert_eq!(startup.activate().is_ok(), allowed);
            let calls = mock.finish();
            assert_eq!(calls.len(), 3);
            assert_eq!(calls[1].2, calls[2].2);
            assert!(calls[1..].iter().all(|call| call.0 == READ));
        }
    }

    #[test]
    fn failed_green_preparation_drops_staged_cutover_without_activating() {
        for ready in [false, true] {
            let mut steps = vec![
                vocabulary(Value::Null),
                Step::json(
                    READ,
                    json!({"pin":"pin","busy":false,"conflict":false,"pending":true}),
                ),
            ];
            if ready {
                steps.push(Step::json(
                    "/rest/v1/rpc/activate_dynamic_commander_release",
                    json!("pin"),
                ));
            }
            let mock = Mock::new(steps);
            let client = client(&mock);
            let (stop, rx) = watch::channel(false);
            let startup = ReleaseStartup::new(rx);
            let mut commander = inputs();
            commander.commander_format = Some(Uuid::from_u128(3));
            let boot = DynamicBoot::new(&client, &startup);
            boot.commander_input::<Value>(commander.parent, false)
                .unwrap();
            boot.register(commander, Uuid::nil(), |_| {
                Ok(("manifest".into(), "pin".into(), ()))
            })
            .unwrap();
            stop.send(!ready).unwrap();
            assert_eq!(startup.activate().is_ok(), ready);
            assert_eq!(mock.finish().len(), if ready { 3 } else { 2 });
        }
    }

    #[test]
    fn wrong_pin_fails_closed() {
        let mock = Mock::new(vec![probe(Some("wrong"), false)]);
        let client = client(&mock);
        let result = DynamicBoot::new(&client, &ReleaseStartup::default()).register(
            inputs(),
            Uuid::nil(),
            |_| Ok(("manifest".into(), "pin".into(), ())),
        );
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
            Step::json(RENEW, json!(true)),
            interrupted,
            probe(Some("pin"), false),
        ]);
        let client = client(&mock);
        let result = DynamicBoot::new(&client, &ReleaseStartup::default()).publish(
            &inputs(),
            Uuid::nil(),
            "pin",
            "fixture",
        );
        assert_eq!(result, Ok(Some(("pin".to_owned(), false))));
        let requests = mock.finish();
        assert_eq!(requests[3].2, requests[6].2);
    }

    #[test]
    fn release_transport_allows_the_full_registration_attempt() {
        let config = BackendConfig::new("http://127.0.0.1:9", "sb_secret_test_only").unwrap();
        let client = release_client(config).unwrap();
        assert_eq!(
            client.rpc_timeout(REGISTER_ATTEMPT_LIMIT),
            Duration::from_secs(150)
        );
        assert_eq!(
            client.rpc_timeout(READ_ATTEMPT_LIMIT),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn read_and_registration_attempts_have_distinct_limits_within_the_boot_budget() {
        assert_eq!(BOOT_BUDGET, Duration::from_secs(240));
        for (limit, seconds) in [(READ_ATTEMPT_LIMIT, 30), (REGISTER_ATTEMPT_LIMIT, 150)] {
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
