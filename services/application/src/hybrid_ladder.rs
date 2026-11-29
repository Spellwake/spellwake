//! Hearthstone + League of Legends hybrid ranked ladder (`hybrid-ladder-v1`),
//! anti-floor-tanking matchmaking bounds, watermark-tracked Peak-Tier 40/60 payouts,
//! and decoupled matchmade Daily Win credit evaluation.

use serde::{Deserialize, Serialize};

/// Canonical policy identifier for the hybrid ranked ladder.
pub const HYBRID_LADDER_POLICY_REF: &str = "hybrid-ladder-v1";

/// Standard major ranked tiers with permanent quarterly Rank Floors at IV of each tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RankedTier {
    Bronze,
    Silver,
    Gold,
    Platinum,
    Diamond,
    Mythic,
}

impl RankedTier {
    /// Total seasonal coin payout for reaching and qualifying in this peak tier (highest format only).
    #[must_use]
    pub const fn season_reward_coins(self) -> u64 {
        match self {
            Self::Bronze => 500,
            Self::Silver => 1_500,
            Self::Gold => 3_000,
            Self::Platinum => 5_000,
            Self::Diamond => 7_500,
            Self::Mythic => 12_000,
        }
    }

    /// Minimum completed ranked matches required to claim this tier's coin payout.
    #[must_use]
    pub const fn required_matches(self) -> u32 {
        match self {
            Self::Bronze | Self::Silver | Self::Gold => 5,
            Self::Platinum | Self::Diamond | Self::Mythic => 15,
        }
    }

    /// Minimum distinct human opponents required to claim this tier's coin payout.
    #[must_use]
    pub const fn required_distinct_opponents(self) -> u32 {
        match self {
            Self::Bronze | Self::Silver | Self::Gold => 1,
            Self::Platinum | Self::Diamond | Self::Mythic => 10,
        }
    }

    /// Floor-protected minimum Elo rating for matchmaking below Mythic, preventing floor-tanking.
    #[must_use]
    pub const fn matchmaking_elo_floor(self) -> i32 {
        match self {
            Self::Bronze => 1000,
            Self::Silver => 1150,
            Self::Gold => 1300,
            Self::Platinum => 1450,
            Self::Diamond => 1600,
            Self::Mythic => 1700,
        }
    }

    /// Whether 3+ win streaks grant 2x ladder progress in this tier (off in Diamond -> Mythic).
    #[must_use]
    pub const fn win_streak_bonus_enabled(self) -> bool {
        matches!(
            self,
            Self::Bronze | Self::Silver | Self::Gold | Self::Platinum
        )
    }

    /// Index of this tier's floor step on the 0..=20 division ladder (`0 = Bronze IV`, `20 = Mythic`).
    #[must_use]
    pub const fn floor_step(self) -> u8 {
        match self {
            Self::Bronze => 0,
            Self::Silver => 4,
            Self::Gold => 8,
            Self::Platinum => 12,
            Self::Diamond => 16,
            Self::Mythic => 20,
        }
    }

    /// Convert a ladder step `0..=20` into `(RankedTier, division 4..=1)`.
    #[must_use]
    pub const fn from_step(step: u8) -> (Self, u8) {
        match step {
            0..=3 => (Self::Bronze, 4 - step),
            4..=7 => (Self::Silver, 8 - step),
            8..=11 => (Self::Gold, 12 - step),
            12..=15 => (Self::Platinum, 16 - step),
            16..=19 => (Self::Diamond, 20 - step),
            _ => (Self::Mythic, 1),
        }
    }
}

/// Transparent fixed-rule ladder state for one account in one format during one season.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HybridLadderState {
    /// Division step `0..=20` (`0 = Bronze IV`, ..., `19 = Diamond I`, `20 = Mythic`).
    pub step: u8,
    /// Progress points inside the current division (`0..100`; `100` promotes 1 division).
    pub division_lp: u16,
    /// Permanent seasonal rank floor (`tier.floor_step()`).
    pub floor_step: u8,
    /// Highest tier achieved in this format during the season.
    pub peak_tier: RankedTier,
    /// Current consecutive ranked wins.
    pub win_streak: u32,
    /// Remaining soft-reset Star/LP bonus games (`2x` gain on wins, zero hidden clamping).
    pub bonus_multiplier_games: u32,
    /// Authoritative Elo rating (used inside Mythic for `#1, #2...` leaderboard).
    pub elo_rating: i32,
    /// Completed ranked matches in this format this season.
    pub matches_played: u32,
    /// Distinct human opponents faced in this format this season.
    pub distinct_opponents: u32,
}

impl HybridLadderState {
    /// Start a fresh seasonal ladder at Bronze IV with transparent defaults.
    #[must_use]
    pub const fn new_season(elo_rating: i32) -> Self {
        Self {
            step: 0,
            division_lp: 0,
            floor_step: 0,
            peak_tier: RankedTier::Bronze,
            win_streak: 0,
            bonus_multiplier_games: 0,
            elo_rating,
            matches_played: 0,
            distinct_opponents: 0,
        }
    }

    /// Soft quarterly reset from a previous season's peak tier, granting transparent Star/LP
    /// bonus games so returning veterans climb back rapidly without stomping newcomers.
    #[must_use]
    pub const fn soft_reset_from_peak(previous_peak: RankedTier, previous_elo: i32) -> Self {
        let (start_step, bonus_games) = match previous_peak {
            RankedTier::Bronze => (0, 0),
            RankedTier::Silver => (0, 4),
            RankedTier::Gold => (4, 6),     // Silver IV
            RankedTier::Platinum => (8, 8), // Gold IV
            RankedTier::Diamond => (8, 12), // Gold IV
            RankedTier::Mythic => (12, 16), // Platinum IV
        };
        let (tier, _) = RankedTier::from_step(start_step);
        let compressed_elo = 1200 + (previous_elo - 1200) / 2;
        Self {
            step: start_step,
            division_lp: 0,
            floor_step: tier.floor_step(),
            peak_tier: tier,
            win_streak: 0,
            bonus_multiplier_games: bonus_games,
            elo_rating: compressed_elo,
            matches_played: 0,
            distinct_opponents: 0,
        }
    }

    /// Current `(tier, division 4..=1)`.
    #[must_use]
    pub const fn current_tier_division(&self) -> (RankedTier, u8) {
        RankedTier::from_step(self.step)
    }

    /// Effective matchmaking Elo below Mythic is floored at the player's Rank Floor so
    /// intentionally losing at a floor can never drop opponent strength to Bronze.
    #[must_use]
    pub fn effective_matchmaking_elo(&self) -> i32 {
        let (tier, _) = self.current_tier_division();
        if tier == RankedTier::Mythic {
            self.elo_rating
        } else {
            self.elo_rating.max(tier.matchmaking_elo_floor())
        }
    }

    /// Apply one transparent ranked match result (`base_lp = 25`, `2x` on 3+ win streaks through
    /// Platinum I or active soft-reset bonus, zero demotion below `floor_step`, zero hidden clamping).
    pub fn record_match(&mut self, won: bool, is_new_opponent: bool, opponent_elo: i32) {
        self.matches_played = self.matches_played.saturating_add(1);
        if is_new_opponent {
            self.distinct_opponents = self.distinct_opponents.saturating_add(1);
        }

        // Transparent Elo update (K = 24) for Mythic leaderboard and Star Bonus tracking.
        let expected = 1.0 / (1.0 + 10_f64.powf(f64::from(opponent_elo - self.elo_rating) / 400.0));
        let score = if won { 1.0 } else { 0.0 };
        let delta = (24.0 * (score - expected)).round() as i32;
        self.elo_rating = (self.elo_rating + delta).clamp(400, 3500);

        let (current_tier, _) = self.current_tier_division();
        if current_tier == RankedTier::Mythic {
            self.win_streak = if won {
                self.win_streak.saturating_add(1)
            } else {
                0
            };
            return;
        }

        if won {
            self.win_streak = self.win_streak.saturating_add(1);
            let streak_double = current_tier.win_streak_bonus_enabled() && self.win_streak >= 3;
            let bonus_double = self.bonus_multiplier_games > 0;
            if bonus_double {
                self.bonus_multiplier_games -= 1;
            }
            let gain: u16 = if streak_double || bonus_double {
                50
            } else {
                25
            };
            let total = self.division_lp.saturating_add(gain);
            let promotions = u8::try_from(total / 100).unwrap_or(1);
            self.step = self.step.saturating_add(promotions).min(20);
            self.division_lp = if self.step == 20 { 0 } else { total % 100 };

            let (new_tier, _) = self.current_tier_division();
            if new_tier.floor_step() > self.floor_step {
                self.floor_step = new_tier.floor_step();
            }
            if new_tier > self.peak_tier {
                self.peak_tier = new_tier;
            }
        } else {
            self.win_streak = 0;
            // Bronze IV..I cannot lose LP; above Bronze, losses cost 25 LP down to Rank Floor.
            if current_tier == RankedTier::Bronze {
                return;
            }
            if self.division_lp >= 25 {
                self.division_lp -= 25;
            } else if self.step > self.floor_step {
                self.step -= 1;
                self.division_lp = 75;
            } else {
                self.division_lp = 0;
            }
        }
    }

    /// Highest tier for which this format currently meets BOTH tier peak and match/opponent gates.
    #[must_use]
    pub fn qualified_peak_tier(&self) -> Option<RankedTier> {
        let tiers = [
            RankedTier::Mythic,
            RankedTier::Diamond,
            RankedTier::Platinum,
            RankedTier::Gold,
            RankedTier::Silver,
            RankedTier::Bronze,
        ];
        tiers.into_iter().find(|&tier| {
            self.peak_tier >= tier
                && self.matches_played >= tier.required_matches()
                && self.distinct_opponents >= tier.required_distinct_opponents()
        })
    }
}

/// Watermark-tracked single-format Peak-Tier 40% instant / 60% season-close coin payout calculator.
/// Guarantees zero double-dipping across tiers or across multiple formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeakPayoutDelta {
    pub instant_payout_coins: u64,
    pub new_watermark_paid_coins: u64,
}

/// Compute incremental 40% instant payout when an account qualifies for a higher Peak Tier across
/// any format during a season.
#[must_use]
pub const fn compute_instant_peak_payout(
    highest_qualified_tier: RankedTier,
    watermark_paid_coins: u64,
) -> PeakPayoutDelta {
    let target_instant = (highest_qualified_tier.season_reward_coins() * 40) / 100;
    if target_instant <= watermark_paid_coins {
        PeakPayoutDelta {
            instant_payout_coins: 0,
            new_watermark_paid_coins: watermark_paid_coins,
        }
    } else {
        PeakPayoutDelta {
            instant_payout_coins: target_instant - watermark_paid_coins,
            new_watermark_paid_coins: target_instant,
        }
    }
}

/// Compute remaining season-close coin payout (the 60% balance minus any already-paid instant watermark).
#[must_use]
pub const fn compute_season_close_payout(
    highest_qualified_tier: RankedTier,
    watermark_paid_coins: u64,
) -> u64 {
    highest_qualified_tier
        .season_reward_coins()
        .saturating_sub(watermark_paid_coins)
}

/// Matchmade Collection Play queue structure for Daily Win credit weighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DailyWinMatchKind {
    BestOfOne,
    BestOfThreeGame,
    CommanderFourPlayerPod,
    CollectionLimitedGame,
}

/// Compute deterministic Daily Win credits (`0`, `1`, or `2`) added to the single shared
/// `daily_win_cumulative_v1` `750`/day bucket. Enforces matchmade all-human Collection Play,
/// `winner_own_turns >= 2` (blocking Turn-0/1 scoops without punishing Turn-2 concessions),
/// and `max 2` rewarded daily wins vs. the same opponent/day.
#[must_use]
pub const fn compute_daily_win_credits(
    kind: DailyWinMatchKind,
    is_matchmade_human_collection: bool,
    won: bool,
    winner_own_turns: u32,
    prior_wins_vs_same_opponent_today: u32,
) -> u8 {
    if !is_matchmade_human_collection
        || !won
        || winner_own_turns < 2
        || prior_wins_vs_same_opponent_today >= 2
    {
        return 0;
    }
    match kind {
        DailyWinMatchKind::CommanderFourPlayerPod => 2,
        DailyWinMatchKind::BestOfOne
        | DailyWinMatchKind::BestOfThreeGame
        | DailyWinMatchKind::CollectionLimitedGame => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_ladder_enforces_rank_floors_streaks_and_anti_floor_tanking() {
        let mut ladder = HybridLadderState::new_season(1200);
        // 4 wins in Bronze: 25 + 25 + 50 (streak) + 50 (streak) = 150 LP -> Bronze III 50 LP.
        for _ in 0..4 {
            ladder.record_match(true, true, 1200);
        }
        assert_eq!(ladder.current_tier_division(), (RankedTier::Bronze, 3));
        assert_eq!(ladder.division_lp, 50);

        // Climb into Platinum IV (step 12).
        while ladder.step < 12 {
            ladder.record_match(true, true, 1400);
        }
        assert_eq!(ladder.current_tier_division(), (RankedTier::Platinum, 4));
        assert_eq!(ladder.floor_step, 12);

        // Tank 20 losses at Platinum IV: cannot demote below Platinum IV, and matchmaking
        // Elo floor stays >= 1450 (prevents floor-tanking into Bronze opponents).
        for _ in 0..20 {
            ladder.record_match(false, true, 1400);
        }
        assert_eq!(ladder.current_tier_division(), (RankedTier::Platinum, 4));
        assert_eq!(ladder.division_lp, 0);
        assert!(ladder.effective_matchmaking_elo() >= RankedTier::Platinum.matchmaking_elo_floor());

        // In Diamond, win streaks do NOT double LP.
        ladder.step = 16;
        ladder.floor_step = 16;
        ladder.division_lp = 0;
        ladder.bonus_multiplier_games = 0;
        for _ in 0..3 {
            ladder.record_match(true, true, 1600);
        }
        assert_eq!(ladder.division_lp, 75); // 25 * 3, not 25 + 25 + 50
    }

    #[test]
    fn soft_reset_and_watermark_payouts_prevent_one_game_claims_and_double_dipping() {
        let mut reset = HybridLadderState::soft_reset_from_peak(RankedTier::Mythic, 1900);
        assert_eq!(reset.current_tier_division(), (RankedTier::Platinum, 4));
        // 1 game is not enough to claim Bronze/Silver/Gold (requires >= 5) or Platinum (>= 15).
        reset.record_match(true, true, 1500);
        assert_eq!(reset.qualified_peak_tier(), None);

        // After 5 matches, Gold (3,000) qualifies even though peak is Platinum (needs 15 vs 10).
        for _ in 0..4 {
            reset.record_match(true, true, 1500);
        }
        assert_eq!(reset.qualified_peak_tier(), Some(RankedTier::Gold));
        let d1 = compute_instant_peak_payout(RankedTier::Gold, 0);
        assert_eq!(d1.instant_payout_coins, 1_200); // 40% of 3,000

        // Reaching Platinum qualification pays ONLY incremental 40% (2,000 - 1,200 = 800).
        let d2 = compute_instant_peak_payout(RankedTier::Platinum, d1.new_watermark_paid_coins);
        assert_eq!(d2.instant_payout_coins, 800);
        assert_eq!(d2.new_watermark_paid_coins, 2_000);
        // Season close pays exact remaining 60% (3,000), total = 5,000 across all formats.
        assert_eq!(
            compute_season_close_payout(RankedTier::Platinum, d2.new_watermark_paid_coins),
            3_000
        );
    }

    #[test]
    fn daily_win_credits_weight_bo3_and_4p_commander_and_block_abuses() {
        assert_eq!(
            compute_daily_win_credits(DailyWinMatchKind::BestOfOne, true, true, 2, 0),
            1
        );
        assert_eq!(
            compute_daily_win_credits(DailyWinMatchKind::CommanderFourPlayerPod, true, true, 5, 0),
            2
        );
        // Turn-0/1 scoop blocked.
        assert_eq!(
            compute_daily_win_credits(DailyWinMatchKind::BestOfOne, true, true, 1, 0),
            0
        );
        // 3rd win vs same opponent today blocked.
        assert_eq!(
            compute_daily_win_credits(DailyWinMatchKind::BestOfThreeGame, true, true, 3, 2),
            0
        );
        // Open Play / private room / vs-AI blocked.
        assert_eq!(
            compute_daily_win_credits(DailyWinMatchKind::BestOfOne, false, true, 5, 0),
            0
        );
    }
}
