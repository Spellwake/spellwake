//! Authoritative MTG Arena-style anti-rope turn clock enforcement across all formats
//! and seat counts (1v1, 2HG, 3P-6P Commander, BO1 and BO3).
//!
//! Reads idle active games from Postgres (`app.read_idle_active_games`), recovers the
//! authoritative native checkpoint, identifies the stalling human seat via
//! `clocks::waiting`, evaluates `Bo1AntiRopeClock` or `account_bo3_decision`, and
//! commits either an auto-pass (`AntiRopeAutoPass`) or auto-concede (`AntiRopeConcede`)
//! through `commit_native_host_input` plus `app.record_turn_clock_tick`.
use super::*;
use crate::{
    anti_rope_clock::{
        BO1_TIME_BANK_MAX_MS, Bo1AntiRopeClock, CLOCK_POLICY_BO1_ANTI_ROPE_V1,
        CLOCK_POLICY_BO3_OVERALL_BANK_V2, ClockTimeoutDisposition, account_bo3_decision,
    },
    backend::BackendClient,
    native_game::clocks::{Waiting, waiting},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

const IDLE_FLUSH_THRESHOLD: Duration = Duration::from_secs(15);
const IDLE_SWEEP_SECONDS: i32 = 15;
const IDLE_SWEEP_LIMIT: i32 = 32;

/// True while the match is still in Turn-0 opening flow (play/draw choice or
/// opening mulligans) before Turn 1 begins. Opening decisions are governed by
/// the dedicated opening-response deadline rather than the BO1 priority rope.
fn is_opening_phase(state: &spellwake_engine::game::GameState) -> bool {
    matches!(
        state.execution().window().phase(),
        spellwake_engine::stack_window::WindowPhase::Opening
    ) || state.turn().is_none()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IdleGamePage {
    #[serde(deserialize_with = "crate::provider_json::objects")]
    items: Vec<IdleGameRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IdleGameRow {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    game_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    match_id: Uuid,
    structure: String,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    clocks: Vec<IdleSeatClock>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IdleSeatClock {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    seat_id: Uuid,
    policy_ref: String,
    time_bank_ms: i32,
    timeout_strikes: i16,
    max_strikes: i16,
    status: String,
    clock_revision: Amount,
    acted_since_clock_tick: bool,
    decision_idle_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AntiRopeEvaluation {
    next_time_bank_ms: i32,
    next_strikes: i16,
    disposition: ClockTimeoutDisposition,
}

fn evaluate_seat_timeout(seat: &IdleSeatClock) -> AntiRopeEvaluation {
    let idle_ms = u64::try_from(seat.decision_idle_ms.max(0)).unwrap_or(0);
    let bank_ms = u64::try_from(seat.time_bank_ms.max(0)).unwrap_or(0);
    let max_strikes = u8::try_from(seat.max_strikes.clamp(1, 5)).unwrap_or(2);
    let effective_strikes = if seat.acted_since_clock_tick {
        0
    } else {
        u8::try_from(seat.timeout_strikes.max(0)).unwrap_or(0)
    };

    if seat.policy_ref == CLOCK_POLICY_BO3_OVERALL_BANK_V2 {
        let (remaining, disposition) = account_bo3_decision(bank_ms, idle_ms, 0, false);
        let next_bank = i32::try_from(remaining).unwrap_or(0);
        let next_strikes = if disposition == ClockTimeoutDisposition::AutoConcedeSeat {
            i16::from((effective_strikes.saturating_add(1)).min(max_strikes))
        } else {
            i16::from(effective_strikes)
        };
        return AntiRopeEvaluation {
            next_time_bank_ms: next_bank,
            next_strikes,
            disposition,
        };
    }

    if seat.policy_ref != CLOCK_POLICY_BO1_ANTI_ROPE_V1 {
        return AntiRopeEvaluation {
            next_time_bank_ms: seat.time_bank_ms,
            next_strikes: seat.timeout_strikes,
            disposition: ClockTimeoutDisposition::Continue,
        };
    }

    let mut clock = Bo1AntiRopeClock {
        time_bank_ms: bank_ms.min(BO1_TIME_BANK_MAX_MS),
        consecutive_zero_action_timeouts: effective_strikes,
        reconnect_grace_used: true,
        reconnect_grace_active: false,
    };
    let disposition = clock.account_priority_window(idle_ms, 0, false, false);
    let next_bank = i32::try_from(clock.time_bank_ms).unwrap_or(0);
    let next_strikes = i16::from(clock.consecutive_zero_action_timeouts.min(max_strikes));
    AntiRopeEvaluation {
        next_time_bank_ms: next_bank,
        next_strikes,
        disposition,
    }
}

fn anti_rope_request_id(checkpoint_id: Uuid, seat_id: Uuid, tag: &str) -> Uuid {
    let digest = Sha256::new()
        .chain_update(b"spellwake-anti-rope-v1:")
        .chain_update(checkpoint_id.as_bytes())
        .chain_update(seat_id.as_bytes())
        .chain_update(tag.as_bytes())
        .finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

/// Detect whether transitioning from `prior` to `next` started a new turn,
/// returning the `Uuid` of the seat whose turn just began.
pub(super) fn detect_turn_started_seat(
    prior: &NativeCheckpoint,
    next: &NativeCheckpoint,
    viewer_seat_id: Uuid,
) -> Option<Uuid> {
    let prior_turn = prior.state().turn().map_or(0, |t| t.position().number);
    let next_turn = next.state().turn().map_or(0, |t| t.position().number);
    if next_turn <= prior_turn {
        return None;
    }
    let active_native = next.state().execution().window().active_player();
    let binding = next.binding(viewer_seat_id).ok()?;
    binding
        .seats
        .iter()
        .find(|seat| seat.native_seat == active_native)
        .map(|seat| seat.seat_id)
}

/// Best-effort accounting after a human command commits: drains micro-rope bank overages,
/// resets consecutive zero-action timeout strikes, and applies BO1 `+15s/turn` bank regen
/// when a new turn begins. Never fails or delays legal gameplay.
pub(super) fn account_human_action_turn_clock_best_effort(
    repository: &NativeSourceRepository,
    game_id: Uuid,
    acting_seat: Uuid,
    prior: &NativeCheckpoint,
    next: &NativeCheckpoint,
) {
    if next.state().outcome().is_some() {
        return;
    }
    let turn_started_seat = detect_turn_started_seat(prior, next, acting_seat);
    let res: Result<serde_json::Value, _> = repository.native_record(
        "account_turn_clock_action",
        &json!({
            "p_game": game_id,
            "p_acting_seat": acting_seat,
            "p_turn_started_seat": turn_started_seat,
        }),
        None,
    );
    if let Err(err) = res {
        tracing::debug!(
            %game_id,
            %acting_seat,
            error = ?err,
            "best-effort account_turn_clock_action skipped"
        );
    }
}

impl NativeGameRuntime {
    /// Dirty sessions are process-local even when several workers share a host owner.
    pub(crate) fn flush_before_idle_sweep(&self, backend: BackendClient) {
        self.flush_idle_live_games(&NativeSourceRepository::new(backend), IDLE_FLUSH_THRESHOLD);
    }
}

/// Sweep idle active games owned by this host across all active releases, applying
/// anti-rope priority auto-passes and auto-concedes deterministically.
pub(crate) fn sweep_anti_rope_timeouts_with_runtime(
    backend: BackendClient,
    runtime: &NativeGameRuntime,
    active_releases: &[Uuid],
    owner: &NativeHostOwner,
) -> usize {
    if active_releases.is_empty() {
        return 0;
    }
    let repository = NativeSourceRepository::new(backend);

    let page: IdleGamePage = match repository.native_record(
        "read_idle_active_games",
        &json!({
            "p_active_releases": active_releases,
            "p_owner": owner.as_str(),
            "p_idle_seconds": IDLE_SWEEP_SECONDS,
            "p_limit": IDLE_SWEEP_LIMIT,
        }),
        None,
    ) {
        Ok(page) => page,
        Err(err) => {
            tracing::debug!(error = ?err, "read_idle_active_games skipped");
            return 0;
        }
    };

    let mut applied = 0usize;
    for row in &page.items {
        if let Err(err) = runtime.flush_live_game(&repository, row.game_id) {
            tracing::warn!(
                game_id = %row.game_id,
                match_id = %row.match_id,
                error = %err,
                "skipping anti-rope timeout because RAM flush failed"
            );
            continue;
        }
        match process_idle_game(&repository, runtime, owner, row) {
            Ok(true) => {
                applied += 1;
            }
            Ok(false) => {}
            Err(err) => {
                tracing::warn!(
                    game_id = %row.game_id,
                    match_id = %row.match_id,
                    structure = %row.structure,
                    error = ?err,
                    "anti-rope timeout processing failed"
                );
            }
        }
    }
    applied
}

fn process_idle_game(
    repository: &NativeSourceRepository,
    runtime: &NativeGameRuntime,
    owner: &NativeHostOwner,
    row: &IdleGameRow,
) -> Result<bool, Box<dyn Error>> {
    let Some(source) = repository.recover_owned_history_cached(
        row.game_id,
        &runtime.store,
        &runtime.programs,
        runtime.recovery.clone(),
        owner,
        &runtime.checkpoints,
    )?
    else {
        return Ok(false);
    };
    let checkpoint = source.checkpoint();
    if checkpoint.state().outcome().is_some() || is_opening_phase(checkpoint.state()) {
        return Ok(false);
    }
    let Some((first_seat, _, _)) = source.source().controllers().next() else {
        return Ok(false);
    };
    let base_binding = checkpoint
        .binding(first_seat)
        .map_err(|e| NativeSourceError(Failure::Checkpoint(e)))?;
    let stalling_seat = match waiting(checkpoint.state(), &base_binding)
        .map_err(|e| NativeSourceError(Failure::Bridge(e)))?
    {
        Waiting::Priority(seat_id) | Waiting::Decision(seat_id) => seat_id,
        Waiting::Terminal | Waiting::Blocked => return Ok(false),
    };
    // AI seats are driven by the AI runner, never by human anti-rope timers.
    if !source
        .source()
        .human_seats()
        .any(|seat_id| seat_id == stalling_seat)
    {
        return Ok(false);
    }
    let Some(seat_clock) = row
        .clocks
        .iter()
        .find(|clk| clk.seat_id == stalling_seat && clk.status == "active")
    else {
        return Ok(false);
    };

    let eval = evaluate_seat_timeout(seat_clock);
    if eval.disposition == ClockTimeoutDisposition::Continue {
        return Ok(false);
    }

    let seat_binding = checkpoint
        .binding(stalling_seat)
        .map_err(|e| NativeSourceError(Failure::Checkpoint(e)))?;
    let scope = NativeScope::new(checkpoint.state(), seat_binding)
        .map_err(|e| NativeSourceError(Failure::Bridge(e)))?;

    let is_multiplayer = source.source().controllers().len() > 2;
    let concede_status = if is_multiplayer {
        "ejected"
    } else {
        "auto_conceded"
    };

    match eval.disposition {
        ClockTimeoutDisposition::Continue => Ok(false),
        ClockTimeoutDisposition::AutoPassPriority => {
            if let Ok(proposal) = scope.prepare_anti_rope_auto_pass(stalling_seat) {
                commit_anti_rope_transition(
                    repository,
                    runtime,
                    &source,
                    stalling_seat,
                    NativeCheckpointInput::AntiRopeAutoPass,
                    proposal,
                )?;
                persist_turn_clock_tick(
                    repository,
                    seat_clock,
                    eval.next_time_bank_ms,
                    eval.next_strikes,
                    "active",
                );
                tracing::info!(
                    game_id = %row.game_id,
                    seat_id = %stalling_seat,
                    strikes = eval.next_strikes,
                    bank_ms = eval.next_time_bank_ms,
                    "applied anti-rope priority auto-pass"
                );
                Ok(true)
            } else if eval.next_time_bank_ms == 0 || eval.next_strikes >= seat_clock.max_strikes {
                let proposal = scope
                    .prepare_anti_rope_concede(stalling_seat)
                    .map_err(|e| NativeSourceError(Failure::Input(e)))?;
                commit_anti_rope_transition(
                    repository,
                    runtime,
                    &source,
                    stalling_seat,
                    NativeCheckpointInput::AntiRopeConcede,
                    proposal,
                )?;
                persist_turn_clock_tick(
                    repository,
                    seat_clock,
                    0,
                    eval.next_strikes,
                    concede_status,
                );
                tracing::info!(
                    game_id = %row.game_id,
                    seat_id = %stalling_seat,
                    status = concede_status,
                    "applied anti-rope auto-concede on non-passable decision"
                );
                Ok(true)
            } else {
                // Record strike 1 + bank drain for a mandatory non-passable decision
                // (e.g., mulligan, discard, blockers) so the seat gets one shorter warning
                // window before strike 2 auto-concedes.
                let warning: serde_json::Value = repository.native_record(
                    "record_native_clock_warning",
                    &json!({
                        "p_game": row.game_id,
                        "p_revision": checkpoint.basis().revision.get().to_string(),
                        "p_seat": seat_clock.seat_id,
                        "p_expected_revision": seat_clock.clock_revision.to_string(),
                        "p_next_time_bank_ms": eval.next_time_bank_ms,
                        "p_next_strikes": eval.next_strikes,
                    }),
                    None,
                )?;
                if warning["status"] != "success" {
                    return Ok(false);
                }
                tracing::info!(
                    game_id = %row.game_id,
                    seat_id = %stalling_seat,
                    strikes = eval.next_strikes,
                    bank_ms = eval.next_time_bank_ms,
                    "recorded anti-rope warning strike on mandatory decision"
                );
                Ok(true)
            }
        }
        ClockTimeoutDisposition::AutoConcedeSeat => {
            let proposal = scope
                .prepare_anti_rope_concede(stalling_seat)
                .map_err(|e| NativeSourceError(Failure::Input(e)))?;
            commit_anti_rope_transition(
                repository,
                runtime,
                &source,
                stalling_seat,
                NativeCheckpointInput::AntiRopeConcede,
                proposal,
            )?;
            persist_turn_clock_tick(
                repository,
                seat_clock,
                eval.next_time_bank_ms,
                eval.next_strikes,
                concede_status,
            );
            tracing::info!(
                game_id = %row.game_id,
                seat_id = %stalling_seat,
                strikes = eval.next_strikes,
                bank_ms = eval.next_time_bank_ms,
                status = concede_status,
                "applied anti-rope auto-concede"
            );
            Ok(true)
        }
    }
}

fn commit_anti_rope_transition(
    repository: &NativeSourceRepository,
    runtime: &NativeGameRuntime,
    source: &RecoveredNativeGame,
    seat_id: Uuid,
    kind: NativeCheckpointInput,
    proposal: crate::native_game::input_codec::PreparedNativeAntiRopeInput,
) -> Result<(), Box<dyn Error>> {
    let checkpoint = source.checkpoint();
    let game_id = source.source().game_id();
    let context_id = source.source().context_ids().0;
    let checkpoint_id = source.source().checkpoint_ids().0;
    let tag = match kind {
        NativeCheckpointInput::AntiRopeAutoPass => "auto-pass",
        NativeCheckpointInput::AntiRopeConcede => "auto-concede",
        _ => return Err(invalid().into()),
    };
    let request_id = anti_rope_request_id(checkpoint_id, seat_id, tag);
    let store = &runtime.store;
    let input = store.retain(
        game_id,
        context_id,
        NativeArtifactRole::Input,
        proposal.record(),
    )?;
    let next = checkpoint.append(store, input, kind, seat_id)?;
    if next.candidate() != proposal.candidate() {
        return Err(invalid().into());
    }
    next.retain(store)?;
    next.prepare_event()?.retain(store)?;
    next.prepare_results()?.retain(store)?;
    let original =
        NativeSystemOriginal::prepare_anti_rope_timeout(request_id, source, &next, kind)?;
    repository.commit_anti_rope_timeout(store, source, request_id, &next, kind, &original)?;
    let next_seq = source
        .source()
        .last_event_sequence()
        .checked_add(&Amount::from(1))
        .ok()
        .map(|seq| (source.history_evidence(), seq));
    runtime.invalidate_live_session_for_transition(game_id);
    if let Some((_, ref seq)) = next_seq {
        runtime.record_movement_step(
            game_id,
            context_id,
            source.source().last_event_sequence().clone(),
            seq.clone(),
            checkpoint,
            &next,
        );
    }
    runtime.checkpoints.record(
        game_id,
        checkpoint.initial_reference().as_str(),
        runtime.programs.identity().hex(),
        next.clone(),
        next_seq,
    );
    runtime.notify_game(game_id, next.basis().revision.get());
    Ok(())
}

fn persist_turn_clock_tick(
    repository: &NativeSourceRepository,
    seat_clock: &IdleSeatClock,
    next_time_bank_ms: i32,
    next_strikes: i16,
    next_status: &str,
) {
    let res: Result<serde_json::Value, _> = repository.native_record(
        "record_turn_clock_tick",
        &json!({
            "p_seat": seat_clock.seat_id,
            "p_expected_revision": seat_clock.clock_revision.to_string(),
            "p_next_time_bank_ms": next_time_bank_ms,
            "p_next_strikes": next_strikes,
            "p_animation_grace_ms": 0,
            "p_next_status": next_status,
        }),
        None,
    );
    if let Err(err) = res {
        tracing::warn!(
            seat_id = %seat_clock.seat_id,
            error = ?err,
            "record_turn_clock_tick failed after anti-rope timeout"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_clock(
        policy_ref: &str,
        time_bank_ms: i32,
        timeout_strikes: i16,
        acted_since_clock_tick: bool,
        decision_idle_ms: i64,
    ) -> IdleSeatClock {
        IdleSeatClock {
            seat_id: Uuid::from_u128(1),
            policy_ref: policy_ref.to_owned(),
            time_bank_ms,
            timeout_strikes,
            max_strikes: 2,
            status: "active".to_owned(),
            clock_revision: Amount::from(0),
            acted_since_clock_tick,
            decision_idle_ms,
        }
    }

    #[test]
    fn bo1_strike_one_auto_passes_and_strike_two_auto_concedes() {
        // Under 25s on strike 0: continue waiting.
        let wait = evaluate_seat_timeout(&sample_clock(
            CLOCK_POLICY_BO1_ANTI_ROPE_V1,
            60_000,
            0,
            false,
            24_999,
        ));
        assert_eq!(wait.disposition, ClockTimeoutDisposition::Continue);

        // At 26s on strike 0: auto-pass priority, drain 1s from bank, strike 1.
        let strike1 = evaluate_seat_timeout(&sample_clock(
            CLOCK_POLICY_BO1_ANTI_ROPE_V1,
            60_000,
            0,
            false,
            26_000,
        ));
        assert_eq!(
            strike1.disposition,
            ClockTimeoutDisposition::AutoPassPriority
        );
        assert_eq!(strike1.next_strikes, 1);
        assert_eq!(strike1.next_time_bank_ms, 59_000);

        // At 15s on strike 1 (seat has NOT acted since last tick): auto-concede!
        let strike2 = evaluate_seat_timeout(&sample_clock(
            CLOCK_POLICY_BO1_ANTI_ROPE_V1,
            59_000,
            1,
            false,
            15_000,
        ));
        assert_eq!(
            strike2.disposition,
            ClockTimeoutDisposition::AutoConcedeSeat
        );
        assert_eq!(strike2.next_strikes, 2);
        assert_eq!(strike2.next_time_bank_ms, 59_000);
    }

    #[test]
    fn bo1_acted_since_tick_resets_strikes_and_bank_exhaustion_auto_concedes() {
        // Player had strike 1, then actively took a move, then went idle 26s later:
        // strikes reset to 0 so they get strike 1 auto-pass, not instant concede.
        let reset = evaluate_seat_timeout(&sample_clock(
            CLOCK_POLICY_BO1_ANTI_ROPE_V1,
            55_000,
            1,
            true,
            26_000,
        ));
        assert_eq!(reset.disposition, ClockTimeoutDisposition::AutoPassPriority);
        assert_eq!(reset.next_strikes, 1);
        assert_eq!(reset.next_time_bank_ms, 54_000);

        // Exhausting the entire 60s bank on a single AFK stall (25s + 60s = 85s) auto-concedes.
        let drained = evaluate_seat_timeout(&sample_clock(
            CLOCK_POLICY_BO1_ANTI_ROPE_V1,
            60_000,
            0,
            false,
            90_000,
        ));
        assert_eq!(
            drained.disposition,
            ClockTimeoutDisposition::AutoConcedeSeat
        );
        assert_eq!(drained.next_time_bank_ms, 0);
        assert_eq!(drained.next_strikes, 1);
    }

    #[test]
    fn bo3_enforces_three_minute_afk_cap_and_bank_exhaustion() {
        // 2 minutes idle with full 30-min bank: continue.
        let ok = evaluate_seat_timeout(&sample_clock(
            CLOCK_POLICY_BO3_OVERALL_BANK_V2,
            1_800_000,
            0,
            false,
            120_000,
        ));
        assert_eq!(ok.disposition, ClockTimeoutDisposition::Continue);

        // 3 minutes idle with full 30-min bank: auto-concede!
        let afk = evaluate_seat_timeout(&sample_clock(
            CLOCK_POLICY_BO3_OVERALL_BANK_V2,
            1_800_000,
            0,
            false,
            180_000,
        ));
        assert_eq!(afk.disposition, ClockTimeoutDisposition::AutoConcedeSeat);
        assert_eq!(afk.next_time_bank_ms, 1_620_000);

        // 45s idle with only 30s left on overall bank: auto-concede!
        let flagged = evaluate_seat_timeout(&sample_clock(
            CLOCK_POLICY_BO3_OVERALL_BANK_V2,
            30_000,
            0,
            false,
            45_000,
        ));
        assert_eq!(
            flagged.disposition,
            ClockTimeoutDisposition::AutoConcedeSeat
        );
        assert_eq!(flagged.next_time_bank_ms, 0);
    }

    #[test]
    fn anti_rope_request_id_is_deterministic_and_distinct_per_action() {
        let cp = Uuid::from_u128(0xdead_beef);
        let seat = Uuid::from_u128(0x1234_5678);
        let pass_a = anti_rope_request_id(cp, seat, "auto-pass");
        let pass_b = anti_rope_request_id(cp, seat, "auto-pass");
        let concede = anti_rope_request_id(cp, seat, "auto-concede");
        assert_eq!(pass_a, pass_b);
        assert_ne!(pass_a, concede);
        assert_ne!(pass_a, cp);
        assert!(!pass_a.is_nil());
    }
}
