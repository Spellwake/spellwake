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

/// Rolling lookback window (10 minutes) for Collection Play Turn-0/1 rapid-concede checks.
pub const RAPID_CONCEDE_WINDOW_SECONDS: i64 = 10 * 60;
/// Minimum number of rapid Turn-0/1 Collection Play losses within 10 minutes before cooldown applies.
pub const RAPID_CONCEDE_THRESHOLD: usize = 3;

/// Compute remaining anti-forfeit-bot cooldown seconds for Collection Play matchmaking given
/// timestamps (UTC epoch seconds) of rapid Turn-0/1 losses in matchmade Collection Play games.
///
/// Mirrors Postgres `app.rapid_concede_cooldown_seconds`:
/// - `0..=2` rapid losses in 10 minutes: `0s` (zero penalty for occasional bad mulligans)
/// - `3` rapid losses: `120s` (2 minutes)
/// - `4` rapid losses: `300s` (5 minutes)
/// - `5+` rapid losses: `900s` (15 minutes)
#[must_use]
pub fn rapid_concede_cooldown_remaining_seconds(
    now_epoch_secs: i64,
    rapid_loss_epochs: &[i64],
) -> u64 {
    let window_start = now_epoch_secs.saturating_sub(RAPID_CONCEDE_WINDOW_SECONDS);
    let mut recent_count: usize = 0;
    let mut latest_loss: Option<i64> = None;

    for &ts in rapid_loss_epochs {
        if ts >= window_start && ts <= now_epoch_secs {
            recent_count = recent_count.saturating_add(1);
            latest_loss = Some(latest_loss.map_or(ts, |prev| prev.max(ts)));
        }
    }

    if recent_count < RAPID_CONCEDE_THRESHOLD {
        return 0;
    }

    let Some(latest) = latest_loss else {
        return 0;
    };

    let cooldown_secs: i64 = match recent_count {
        0..=2 => 0,
        3 => 120,
        4 => 300,
        _ => 900,
    };

    let cooldown_end = latest.saturating_add(cooldown_secs);
    let remaining = cooldown_end.saturating_sub(now_epoch_secs);
    u64::try_from(remaining.max(0)).unwrap_or(0)
}

/// Non-gameplay table broadcast event kinds capped server-side to prevent hover-spam,
/// cosmetic/animation-spam, and chat-flood client lag exploits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableBroadcastKind {
    HoverHighlight,
    Emote,
    CosmeticTrigger,
    ChatMessage,
}

impl TableBroadcastKind {
    /// Burst capacity (scaled by 1,000 milli-tokens for exact integer arithmetic).
    #[must_use]
    const fn capacity_milli(self) -> u64 {
        match self {
            Self::HoverHighlight => 8_000,  // burst 8 hovers
            Self::Emote => 2_000,           // burst 2 emotes
            Self::CosmeticTrigger => 3_000, // burst 3 cosmetic animations
            Self::ChatMessage => 4_000,     // burst 4 chat lines
        }
    }

    /// Refill rate in milli-tokens per second (`1_000` = 1 event/sec).
    #[must_use]
    const fn refill_milli_per_sec(self) -> u64 {
        match self {
            Self::HoverHighlight => 4_000,  // 4 hovers/sec sustained
            Self::Emote => 500,             // 1 emote every 2s sustained
            Self::CosmeticTrigger => 1_000, // 1 cosmetic trigger/sec sustained
            Self::ChatMessage => 1_000,     // 1 chat message/sec sustained
        }
    }
}

/// Exact integer token-bucket rate limiter for one `(seat, TableBroadcastKind)` stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableBroadcastRateLimiter {
    kind: TableBroadcastKind,
    tokens_milli: u64,
    last_refill_ms: u64,
}

impl TableBroadcastRateLimiter {
    /// Create a full bucket initialized at `now_ms`.
    #[must_use]
    pub const fn new(kind: TableBroadcastKind, now_ms: u64) -> Self {
        Self {
            kind,
            tokens_milli: kind.capacity_milli(),
            last_refill_ms: now_ms,
        }
    }

    /// Admit or drop one inbound client table broadcast at `now_ms`.
    /// Returns `true` when admitted and `false` when rate-limited (dropped silently server-side).
    pub fn allow(&mut self, now_ms: u64) -> bool {
        let elapsed_ms = now_ms.saturating_sub(self.last_refill_ms);
        if elapsed_ms > 0 {
            let added = elapsed_ms.saturating_mul(self.kind.refill_milli_per_sec()) / 1_000;
            if added > 0 {
                self.tokens_milli = self
                    .tokens_milli
                    .saturating_add(added)
                    .min(self.kind.capacity_milli());
                self.last_refill_ms = now_ms;
            }
        }
        if self.tokens_milli >= 1_000 {
            self.tokens_milli -= 1_000;
            true
        } else {
            false
        }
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

    #[test]
    fn rapid_concede_cooldown_escalates_on_forfeit_bot_bursts_without_punishing_normal_play() {
        let now = 50_000;
        // 0, 1, or 2 Turn-0/1 losses in 10 min never trigger a cooldown.
        assert_eq!(rapid_concede_cooldown_remaining_seconds(now, &[]), 0);
        assert_eq!(
            rapid_concede_cooldown_remaining_seconds(now, &[now - 120, now - 30]),
            0
        );
        // 3 rapid losses -> 120s cooldown from latest loss (30s ago -> 90s remaining).
        assert_eq!(
            rapid_concede_cooldown_remaining_seconds(now, &[now - 400, now - 200, now - 30]),
            90
        );
        // 4 rapid losses -> 300s cooldown from latest loss (60s ago -> 240s remaining).
        assert_eq!(
            rapid_concede_cooldown_remaining_seconds(
                now,
                &[now - 500, now - 300, now - 150, now - 60]
            ),
            240
        );
        // 5+ rapid losses -> 900s cooldown from latest loss (100s ago -> 800s remaining).
        assert_eq!(
            rapid_concede_cooldown_remaining_seconds(
                now,
                &[now - 550, now - 400, now - 300, now - 200, now - 100]
            ),
            800
        );
        // Expired losses outside the 10-minute lookback window do not count.
        assert_eq!(
            rapid_concede_cooldown_remaining_seconds(now, &[now - 700, now - 650, now - 30]),
            0
        );
    }

    #[test]
    fn table_broadcast_rate_limiter_blocks_hover_and_cosmetic_spam_and_refills_cleanly() {
        let mut hover = TableBroadcastRateLimiter::new(TableBroadcastKind::HoverHighlight, 1_000);
        // Burst of 8 hovers admitted immediately, 9th dropped.
        for _ in 0..8 {
            assert!(hover.allow(1_000));
        }
        assert!(!hover.allow(1_000));
        // After 250ms at 4 hovers/sec, 1 hover refills cleanly.
        assert!(hover.allow(1_250));
        assert!(!hover.allow(1_250));

        let mut emote = TableBroadcastRateLimiter::new(TableBroadcastKind::Emote, 0);
        assert!(emote.allow(0));
        assert!(emote.allow(0));
        assert!(!emote.allow(500));
        // Emotes refill at 1 every 2,000ms.
        assert!(emote.allow(2_000));
    }
}
