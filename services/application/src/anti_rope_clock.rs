//! Anti-roping match clocks (`bo1-anti-rope-v1` and `bo3-overall-bank-v2`) with
//! micro-rope defense, CR 800.4a 4P Commander AFK ejection, one-time reconnect grace,
//! and strictly server-computed bounded animation clock immunity.

use serde::{Deserialize, Serialize};

/// Versioned clock policy identifiers preserving historical `v1` audit triggers cleanly.
pub const CLOCK_POLICY_BO1_ANTI_ROPE_V1: &str = "bo1-anti-rope-v1";
pub const CLOCK_POLICY_BO3_OVERALL_BANK_V2: &str = "bo3-overall-bank-v2";

/// Hard upper bound on any server-computed animation grace window per resolution step (ms).
/// Client durations are never trusted so clients cannot freeze authoritative clocks.
pub const MAX_SERVER_ANIMATION_GRACE_MS: u64 = 4_000;

/// BO1 / Multiplayer regenerating anti-roping time bank parameters.
pub const BO1_PER_PRIORITY_WINDOW_MS: u64 = 25_000;
pub const BO1_TIME_BANK_START_MS: u64 = 60_000;
pub const BO1_TIME_BANK_REGEN_PER_TURN_MS: u64 = 15_000;
pub const BO1_TIME_BANK_MAX_MS: u64 = 120_000;
pub const RECONNECT_GRACE_MS: u64 = 90_000;
pub const ZERO_ACTION_AUTOCONCEDE_STRIKES: u8 = 2;

/// BO3 overall bank (30 min) plus 3-minute zero-input single-decision AFK cap.
pub const BO3_OVERALL_BANK_MS: u64 = 1_800_000;
pub const BO3_SINGLE_DECISION_AFK_CAP_MS: u64 = 180_000;

/// Outcome of advancing a seat's authoritative anti-roping clock across one priority window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockTimeoutDisposition {
    Continue,
    /// Player timed out without acting; priority auto-passes and decay strike increments.
    AutoPassPriority,
    /// Seat forfeited by stalling (in 4P Commander, resolves cleanly as a CR 800.4a concession
    /// so the remaining 3 players continue uninterrupted).
    AutoConcedeSeat,
}

/// Authoritative per-seat state for `bo1-anti-rope-v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bo1AntiRopeClock {
    pub time_bank_ms: u64,
    pub consecutive_zero_action_timeouts: u8,
    pub reconnect_grace_used: bool,
    pub reconnect_grace_active: bool,
}

impl Default for Bo1AntiRopeClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Bo1AntiRopeClock {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            time_bank_ms: BO1_TIME_BANK_START_MS,
            consecutive_zero_action_timeouts: 0,
            reconnect_grace_used: false,
            reconnect_grace_active: false,
        }
    }

    /// Compute effective per-priority window, shrinking rapidly on consecutive zero-action timeouts.
    #[must_use]
    pub const fn current_priority_window_ms(&self) -> u64 {
        match self.consecutive_zero_action_timeouts {
            0 => BO1_PER_PRIORITY_WINDOW_MS,
            1 => 15_000,
            _ => 8_000,
        }
    }

    /// Regenerate `+15s` at the start of the seat's turn (capped at `120s`).
    pub fn on_turn_start(&mut self) {
        self.time_bank_ms = self
            .time_bank_ms
            .saturating_add(BO1_TIME_BANK_REGEN_PER_TURN_MS)
            .min(BO1_TIME_BANK_MAX_MS);
    }

    /// Account for one priority window (`elapsed_ms` minus server-computed bounded animation grace).
    /// Even if the player clicks at `0:01` ("micro-roping"), any time spent past the short
    /// per-priority window drains `time_bank_ms`, and exceeding `free_window + time_bank_ms`
    /// auto-concedes even if an action arrives late.
    pub fn account_priority_window(
        &mut self,
        elapsed_ms: u64,
        server_animation_grace_ms: u64,
        acted: bool,
        disconnected: bool,
    ) -> ClockTimeoutDisposition {
        let bounded_grace = server_animation_grace_ms.min(MAX_SERVER_ANIMATION_GRACE_MS);
        let net_elapsed = elapsed_ms.saturating_sub(bounded_grace);
        let free_window = self.current_priority_window_ms();

        if acted {
            let acted_limit = if self.reconnect_grace_active {
                self.reconnect_grace_active = false;
                self.reconnect_grace_used = true;
                free_window.saturating_add(RECONNECT_GRACE_MS)
            } else {
                free_window
            };
            if net_elapsed > acted_limit {
                let bank_debit = net_elapsed - acted_limit;
                if bank_debit > self.time_bank_ms {
                    self.time_bank_ms = 0;
                    return ClockTimeoutDisposition::AutoConcedeSeat;
                }
                self.time_bank_ms -= bank_debit;
            }
            self.consecutive_zero_action_timeouts = 0;
            return ClockTimeoutDisposition::Continue;
        }

        // Player has not acted: allow one 90s reconnect grace across polls of a single disconnect.
        let using_grace = if disconnected && !self.reconnect_grace_used {
            if net_elapsed > free_window {
                self.reconnect_grace_active = true;
            }
            true
        } else {
            self.reconnect_grace_active
        };

        let effective_limit = if using_grace {
            free_window.saturating_add(RECONNECT_GRACE_MS)
        } else {
            free_window
        };

        if net_elapsed < effective_limit {
            return ClockTimeoutDisposition::Continue;
        }

        if using_grace {
            self.reconnect_grace_active = false;
            self.reconnect_grace_used = true;
        }

        let bank_debit = net_elapsed - effective_limit;
        if bank_debit < self.time_bank_ms && self.time_bank_ms > 0 {
            self.time_bank_ms -= bank_debit;
            self.consecutive_zero_action_timeouts =
                self.consecutive_zero_action_timeouts.saturating_add(1);
            if self.consecutive_zero_action_timeouts >= ZERO_ACTION_AUTOCONCEDE_STRIKES {
                ClockTimeoutDisposition::AutoConcedeSeat
            } else {
                ClockTimeoutDisposition::AutoPassPriority
            }
        } else {
            self.time_bank_ms = 0;
            self.consecutive_zero_action_timeouts =
                self.consecutive_zero_action_timeouts.saturating_add(1);
            ClockTimeoutDisposition::AutoConcedeSeat
        }
    }
}

/// Evaluate `bo3-overall-bank-v2` (30-min overall bank + 3-min single-decision AFK cap +
/// server-computed bounded animation grace).
#[must_use]
pub fn account_bo3_decision(
    remaining_bank_ms: u64,
    decision_elapsed_ms: u64,
    server_animation_grace_ms: u64,
    acted: bool,
) -> (u64, ClockTimeoutDisposition) {
    let bounded_grace = server_animation_grace_ms.min(MAX_SERVER_ANIMATION_GRACE_MS);
    let net_elapsed = decision_elapsed_ms.saturating_sub(bounded_grace);
    let next_bank = remaining_bank_ms.saturating_sub(net_elapsed);
    if next_bank == 0 || (!acted && net_elapsed >= BO3_SINGLE_DECISION_AFK_CAP_MS) {
        (next_bank, ClockTimeoutDisposition::AutoConcedeSeat)
    } else {
        (next_bank, ClockTimeoutDisposition::Continue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bo1_anti_rope_drains_micro_ropers_and_concedes_afk_seats() {
        let mut clock = Bo1AntiRopeClock::new();
        assert_eq!(clock.time_bank_ms, 60_000);

        // Micro-roper stalls 45s on every priority and clicks before bank hits 0:
        // 45s - 25s free window = 20s drained from bank each time!
        assert_eq!(
            clock.account_priority_window(45_000, 0, true, false),
            ClockTimeoutDisposition::Continue
        );
        assert_eq!(clock.time_bank_ms, 40_000);

        // Server animation grace is strictly capped at 4s (cannot freeze clock).
        assert_eq!(
            clock.account_priority_window(49_000, 999_999, true, false),
            ClockTimeoutDisposition::Continue
        );
        assert_eq!(clock.time_bank_ms, 20_000);

        // Turn regeneration adds +15s capped at 120s.
        clock.on_turn_start();
        assert_eq!(clock.time_bank_ms, 35_000);

        // Zero-action AFK timeout drains bank and triggers AutoConcedeSeat cleanly.
        assert_eq!(
            clock.account_priority_window(80_000, 0, false, false),
            ClockTimeoutDisposition::AutoConcedeSeat
        );
        assert_eq!(clock.time_bank_ms, 0);

        // Exact-boundary timeout (net_elapsed == 25_000ms) triggers AutoPassPriority.
        let mut exact = Bo1AntiRopeClock::new();
        assert_eq!(
            exact.account_priority_window(25_000, 0, false, false),
            ClockTimeoutDisposition::AutoPassPriority
        );
        assert_eq!(exact.consecutive_zero_action_timeouts, 1);

        // Micro-roper exceeding free_window + time_bank_ms auto-concedes even if acted == true.
        let mut over_bank = Bo1AntiRopeClock::new();
        over_bank.time_bank_ms = 5_000;
        assert_eq!(
            over_bank.account_priority_window(40_000, 0, true, false),
            ClockTimeoutDisposition::AutoConcedeSeat
        );
        assert_eq!(over_bank.time_bank_ms, 0);

        // Polling during a single disconnect preserves the full 90s reconnect grace.
        let mut dc = Bo1AntiRopeClock::new();
        assert_eq!(
            dc.account_priority_window(5_000, 0, false, true),
            ClockTimeoutDisposition::Continue
        );
        assert!(!dc.reconnect_grace_used);
        assert_eq!(
            dc.account_priority_window(60_000, 0, false, true),
            ClockTimeoutDisposition::Continue
        );
        assert!(!dc.reconnect_grace_used);
        assert_eq!(
            dc.account_priority_window(115_000, 0, false, true),
            ClockTimeoutDisposition::AutoPassPriority
        );
        assert!(dc.reconnect_grace_used);

        // Reconnecting and acting at 88s inside the 25s + 90s grace window succeeds and preserves bank.
        let mut recon = Bo1AntiRopeClock::new();
        assert_eq!(
            recon.account_priority_window(60_000, 0, false, true),
            ClockTimeoutDisposition::Continue
        );
        assert!(recon.reconnect_grace_active);
        assert_eq!(
            recon.account_priority_window(88_000, 0, true, false),
            ClockTimeoutDisposition::Continue
        );
        assert_eq!(recon.time_bank_ms, 60_000);
        assert!(recon.reconnect_grace_used);
        assert!(!recon.reconnect_grace_active);
    }

    #[test]
    fn bo3_v2_enforces_single_decision_3min_afk_cap_even_with_full_bank() {
        let (remaining, disp) = account_bo3_decision(BO3_OVERALL_BANK_MS, 185_000, 2_000, false);
        assert_eq!(remaining, BO3_OVERALL_BANK_MS - 183_000);
        assert_eq!(disp, ClockTimeoutDisposition::AutoConcedeSeat);
    }
}
