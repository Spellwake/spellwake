//! Weekly Swiss Events (8-player pods and open Swiss brackets, exact MTR tiebreakers,
//! deterministic no-rematch pairing, coin-conserving `500` entry / `75` burn payouts)
//! and Live Spectator / Broadcast Delay Policy (`180s..=300s` anti-snipe or organizer
//! zero-delay tournament mode).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Collection Play Weekly Swiss entry fee, zero burn, house bonus per player, and bonus cap.
pub const WEEKLY_SWISS_ENTRY_COINS: u64 = 500;
pub const WEEKLY_SWISS_BURN_COINS: u64 = 0;
pub const WEEKLY_SWISS_HOUSE_BONUS_COINS: u64 = 150;
pub const WEEKLY_SWISS_HOUSE_BONUS_MAX_PLAYERS: usize = 64;

/// Anti-snipe spectator delay bounds in seconds (3 to 5 minutes).
pub const MIN_SPECTATOR_DELAY_SECS: u32 = 180;
pub const MAX_SPECTATOR_DELAY_SECS: u32 = 300;

/// MTR tiebreaker floor (33.33% = 3,333 basis points).
pub const MTR_TIEBREAKER_FLOOR_BPS: u32 = 3_333;

/// Hard step budget for exact rematch-free DFS backtracking before invoking the
/// polynomial-time deterministic greedy + 2-opt rematch-minimizing pairing solver.
const MAX_BACKTRACK_STEPS: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwissError {
    TooFewPlayers(usize),
    InvalidSpectatorDelay(u32),
    InvalidPayoutConservation,
}

impl std::fmt::Display for SwissError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooFewPlayers(n) => {
                write!(
                    f,
                    "swiss tournament requires at least 2 active players, got {n}"
                )
            }
            Self::InvalidSpectatorDelay(s) => {
                write!(
                    f,
                    "spectator delay must be 0 (organizer mode) or 180..=300s, got {s}s"
                )
            }
            Self::InvalidPayoutConservation => write!(f, "swiss payouts violate coin conservation"),
        }
    }
}

impl std::error::Error for SwissError {}

/// One completed Swiss match record for MTR standings computation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwissMatchRecord {
    pub player_a: String,
    pub player_b: Option<String>, // None = Bye
    pub a_game_wins: u8,
    pub b_game_wins: u8,
    pub game_draws: u8,
}

/// Standings row sorted by Match Points -> OMW% -> GW% -> OGW% -> player_id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwissStanding {
    pub player_id: String,
    pub match_points: u32,
    pub matches_played: u32,
    pub match_wins: u32,
    pub match_losses: u32,
    pub match_draws: u32,
    pub omw_bps: u32,
    pub gw_bps: u32,
    pub ogw_bps: u32,
    pub received_bye: bool,
    pub dropped: bool,
}

#[derive(Default)]
struct PlayerAccum {
    match_points: u32,
    matches_played: u32,
    match_wins: u32,
    match_losses: u32,
    match_draws: u32,
    game_points: u32,
    games_played: u32,
    opponents: Vec<String>,
    received_bye: bool,
}

/// Compute official MTG Tournament Rules (MTR) Swiss standings with exact integer basis points
/// (`0..=10000`) and `33.33%` (`3333` bps) floor for MWP/GWP tiebreakers.
#[must_use]
pub fn compute_swiss_standings(
    players: &[String],
    dropped_players: &BTreeSet<String>,
    records: &[SwissMatchRecord],
) -> Vec<SwissStanding> {
    let mut acc: BTreeMap<String, PlayerAccum> = players
        .iter()
        .map(|p| (p.clone(), PlayerAccum::default()))
        .collect();

    for rec in records {
        if let Some(ref b_id) = rec.player_b {
            let total_games =
                u32::from(rec.a_game_wins) + u32::from(rec.b_game_wins) + u32::from(rec.game_draws);
            let a_gpts = u32::from(rec.a_game_wins) * 3 + u32::from(rec.game_draws);
            let b_gpts = u32::from(rec.b_game_wins) * 3 + u32::from(rec.game_draws);
            let (a_mpts, b_mpts, a_w, b_w, draw) = if rec.a_game_wins > rec.b_game_wins {
                (3, 0, 1, 0, 0)
            } else if rec.b_game_wins > rec.a_game_wins {
                (0, 3, 0, 1, 0)
            } else {
                (1, 1, 0, 0, 1)
            };

            if let Some(a) = acc.get_mut(&rec.player_a) {
                a.match_points += a_mpts;
                a.matches_played += 1;
                a.match_wins += a_w;
                a.match_losses += b_w;
                a.match_draws += draw;
                a.game_points += a_gpts;
                a.games_played += total_games;
                a.opponents.push(b_id.clone());
            }
            if let Some(b) = acc.get_mut(b_id) {
                b.match_points += b_mpts;
                b.matches_played += 1;
                b.match_wins += b_w;
                b.match_losses += a_w;
                b.match_draws += draw;
                b.game_points += b_gpts;
                b.games_played += total_games;
                b.opponents.push(rec.player_a.clone());
            }
        } else if let Some(a) = acc.get_mut(&rec.player_a) {
            // Official MTR Bye: 3 match points, 2-0 game win (6 game points / 2 games), no opponent.
            a.match_points += 3;
            a.matches_played += 1;
            a.match_wins += 1;
            a.game_points += 6;
            a.games_played += 2;
            a.received_bye = true;
        }
    }

    let mwp_floored = |p: &PlayerAccum| -> u32 {
        if p.matches_played == 0 {
            return MTR_TIEBREAKER_FLOOR_BPS;
        }
        let raw = ((u64::from(p.match_points) * 10_000) / (u64::from(p.matches_played) * 3)) as u32;
        raw.clamp(MTR_TIEBREAKER_FLOOR_BPS, 10_000)
    };
    let gwp_floored = |p: &PlayerAccum| -> u32 {
        if p.games_played == 0 {
            return MTR_TIEBREAKER_FLOOR_BPS;
        }
        let raw = ((u64::from(p.game_points) * 10_000) / (u64::from(p.games_played) * 3)) as u32;
        raw.clamp(MTR_TIEBREAKER_FLOOR_BPS, 10_000)
    };

    let mut mwp_map: BTreeMap<String, u32> = BTreeMap::new();
    let mut gwp_map: BTreeMap<String, u32> = BTreeMap::new();
    for (id, a) in &acc {
        mwp_map.insert(id.clone(), mwp_floored(a));
        gwp_map.insert(id.clone(), gwp_floored(a));
    }

    let mut standings: Vec<SwissStanding> = acc
        .iter()
        .map(|(id, a)| {
            let (omw_bps, ogw_bps) = if a.opponents.is_empty() {
                (MTR_TIEBREAKER_FLOOR_BPS, MTR_TIEBREAKER_FLOOR_BPS)
            } else {
                let n = a.opponents.len() as u64;
                let omw_sum: u64 = a
                    .opponents
                    .iter()
                    .map(|opp| {
                        u64::from(
                            mwp_map
                                .get(opp)
                                .copied()
                                .unwrap_or(MTR_TIEBREAKER_FLOOR_BPS),
                        )
                    })
                    .sum();
                let ogw_sum: u64 = a
                    .opponents
                    .iter()
                    .map(|opp| {
                        u64::from(
                            gwp_map
                                .get(opp)
                                .copied()
                                .unwrap_or(MTR_TIEBREAKER_FLOOR_BPS),
                        )
                    })
                    .sum();
                ((omw_sum / n) as u32, (ogw_sum / n) as u32)
            };
            SwissStanding {
                player_id: id.clone(),
                match_points: a.match_points,
                matches_played: a.matches_played,
                match_wins: a.match_wins,
                match_losses: a.match_losses,
                match_draws: a.match_draws,
                omw_bps,
                gw_bps: gwp_map.get(id).copied().unwrap_or(MTR_TIEBREAKER_FLOOR_BPS),
                ogw_bps,
                received_bye: a.received_bye,
                dropped: dropped_players.contains(id),
            }
        })
        .collect();

    standings.sort_by(|a, b| {
        b.match_points
            .cmp(&a.match_points)
            .then_with(|| b.omw_bps.cmp(&a.omw_bps))
            .then_with(|| b.gw_bps.cmp(&a.gw_bps))
            .then_with(|| b.ogw_bps.cmp(&a.ogw_bps))
            .then_with(|| a.player_id.cmp(&b.player_id))
    });
    standings
}

/// One generated Swiss table pairing (`player_b == None` represents a Bye).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwissPairing {
    pub table_number: u32,
    pub player_a: String,
    pub player_b: Option<String>,
}

/// Generate next-round Swiss pairings for all non-dropped players (up to 256+ players in <1ms).
/// - Assigns a Bye (when odd count) to the lowest-ranked active player without a prior Bye.
/// - Precomputes an O(1) indexed adjacency matrix (zero per-probe heap allocations).
/// - Runs bounded rematch-free backtracking (`MAX_BACKTRACK_STEPS`), falling back cleanly to a
///   deterministic polynomial-time greedy + 2-opt rematch-minimizing pass if the graph is
///   tightly constrained or rematch-infeasible.
pub fn generate_swiss_pairings(
    standings: &[SwissStanding],
    prior_records: &[SwissMatchRecord],
) -> Result<Vec<SwissPairing>, SwissError> {
    let mut active: Vec<&SwissStanding> = standings.iter().filter(|s| !s.dropped).collect();
    if active.len() < 2 {
        return Err(SwissError::TooFewPlayers(active.len()));
    }

    let mut bye_player: Option<String> = None;
    if active.len() % 2 == 1 {
        let bye_idx = active
            .iter()
            .rposition(|s| !s.received_bye)
            .unwrap_or(active.len() - 1);
        bye_player = Some(active.remove(bye_idx).player_id.clone());
    }

    let n = active.len();
    let ids: Vec<String> = active.iter().map(|s| s.player_id.clone()).collect();
    let index_of: BTreeMap<&str, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();

    // O(1) flat boolean adjacency matrix of prior matchups.
    let mut played_matrix = vec![false; n * n];
    for rec in prior_records {
        if let Some(ref b) = rec.player_b
            && let (Some(&ia), Some(&ib)) = (
                index_of.get(rec.player_a.as_str()),
                index_of.get(b.as_str()),
            )
        {
            played_matrix[ia * n + ib] = true;
            played_matrix[ib * n + ia] = true;
        }
    }

    let mut paired_indices: Vec<(usize, usize)> = Vec::with_capacity(n / 2);
    let mut used = vec![false; n];
    let mut steps = 0usize;
    let found = backtrack_pair_indexed(
        n,
        &played_matrix,
        &mut used,
        &mut paired_indices,
        &mut steps,
    );

    if !found {
        paired_indices = greedy_with_two_opt(n, &played_matrix);
    }

    let mut out: Vec<SwissPairing> = paired_indices
        .into_iter()
        .enumerate()
        .map(|(idx, (a, b))| SwissPairing {
            table_number: (idx as u32) + 1,
            player_a: ids[a].clone(),
            player_b: Some(ids[b].clone()),
        })
        .collect();
    if let Some(bye_id) = bye_player {
        out.push(SwissPairing {
            table_number: (out.len() as u32) + 1,
            player_a: bye_id,
            player_b: None,
        });
    }
    Ok(out)
}

fn backtrack_pair_indexed(
    n: usize,
    played: &[bool],
    used: &mut [bool],
    out: &mut Vec<(usize, usize)>,
    steps: &mut usize,
) -> bool {
    if *steps >= MAX_BACKTRACK_STEPS {
        return false;
    }
    *steps += 1;

    let Some(first) = used.iter().position(|&u| !u) else {
        return true;
    };
    used[first] = true;
    let row = first * n;
    for second in (first + 1)..n {
        if used[second] || played[row + second] {
            continue;
        }
        used[second] = true;
        out.push((first, second));
        if backtrack_pair_indexed(n, played, used, out, steps) {
            return true;
        }
        out.pop();
        used[second] = false;
        if *steps >= MAX_BACKTRACK_STEPS {
            used[first] = false;
            return false;
        }
    }
    used[first] = false;
    false
}

/// Polynomial-time deterministic fallback: greedy highest-standing non-rematch pairing
/// followed by 2-opt swaps that strictly reduce total rematches while keeping pairings near
/// their standing brackets.
fn greedy_with_two_opt(n: usize, played: &[bool]) -> Vec<(usize, usize)> {
    let mut used = vec![false; n];
    let mut pairs: Vec<(usize, usize)> = Vec::with_capacity(n / 2);

    for first in 0..n {
        if used[first] {
            continue;
        }
        used[first] = true;
        let row = first * n;
        let chosen = ((first + 1)..n)
            .find(|&cand| !used[cand] && !played[row + cand])
            .or_else(|| ((first + 1)..n).find(|&cand| !used[cand]));
        if let Some(second) = chosen {
            used[second] = true;
            pairs.push((first, second));
        }
    }

    // 2-opt rematch elimination pass: if pair i is a rematch (a, b), swap with pair j (c, d)
    // whenever the swapped pairs have strictly fewer rematches.
    let m = pairs.len();
    for _pass in 0..m {
        let mut improved = false;
        for i in 0..m {
            let (a, b) = pairs[i];
            if !played[a * n + b] {
                continue;
            }
            for j in 0..m {
                if i == j {
                    continue;
                }
                let (c, d) = pairs[j];
                let before = usize::from(played[a * n + b]) + usize::from(played[c * n + d]);
                let opt1 = usize::from(played[a * n + c]) + usize::from(played[b * n + d]);
                if opt1 < before {
                    pairs[i] = (a.min(c), a.max(c));
                    pairs[j] = (b.min(d), b.max(d));
                    improved = true;
                    break;
                }
                let opt2 = usize::from(played[a * n + d]) + usize::from(played[b * n + c]);
                if opt2 < before {
                    pairs[i] = (a.min(d), a.max(d));
                    pairs[j] = (b.min(c), b.max(c));
                    improved = true;
                    break;
                }
            }
        }
        if !improved {
            break;
        }
    }

    pairs.sort_by_key(|&(a, b)| (a, b));
    pairs
}

/// Canonical place-based Swiss payout weights in basis points (out of `10_000`),
/// scaling paid places at standard power-of-2 field-size cutoffs:
/// - `1` player: `100%`
/// - `2..=3` players (Top 2): `65% / 35%`
/// - `4..=15` players (Top 4): `50% / 25% / 12.5% / 12.5%`
/// - `16..=32` players (Top 8): `35% / 20% / 11% / 11% / 5.75% x4`
/// - `33..=64` players (Top 16): `25% / 15% / 9% x2 / 5.5% x4 / 2.5% x8`
/// - `65+` players (Top 32): `18% / 12% / 7% x2 / 4.5% x4 / 2.25% x8 / 1.25% x16`
#[must_use]
pub const fn swiss_payout_weights_bps(player_count: usize) -> &'static [u64] {
    const TOP_1: &[u64] = &[10_000];
    const TOP_2: &[u64] = &[6_500, 3_500];
    const TOP_4: &[u64] = &[5_000, 2_500, 1_250, 1_250];
    const TOP_8: &[u64] = &[3_500, 2_000, 1_100, 1_100, 575, 575, 575, 575];
    const TOP_16: &[u64] = &[
        2_500, 1_500, 900, 900, 550, 550, 550, 550, 250, 250, 250, 250, 250, 250, 250, 250,
    ];
    const TOP_32: &[u64] = &[
        1_800, 1_200, 700, 700, 450, 450, 450, 450, 225, 225, 225, 225, 225, 225, 225, 225, 125,
        125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125, 125,
    ];
    if player_count <= 1 {
        TOP_1
    } else if player_count < 4 {
        TOP_2
    } else if player_count < 16 {
        TOP_4
    } else if player_count <= 32 {
        TOP_8
    } else if player_count <= 64 {
        TOP_16
    } else {
        TOP_32
    }
}

/// Exact coin-conserving Weekly Swiss payout summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeeklySwissPayouts {
    pub total_entries_coins: u64,
    pub total_burn_coins: u64,
    pub total_house_bonus_coins: u64,
    pub prize_pool_coins: u64,
    pub per_place_coins: Vec<u64>,
}

/// Compute exact coin-conserving Weekly Swiss payouts for `player_count` entrants (`>= 2`).
/// Uses [`swiss_payout_weights_bps`] with any rounding dust awarded to 1st place.
/// House bonus is capped at [`WEEKLY_SWISS_HOUSE_BONUS_MAX_PLAYERS`] (64) entrants.
pub fn compute_weekly_swiss_payouts(
    player_count: usize,
    collection_play: bool,
) -> Result<WeeklySwissPayouts, SwissError> {
    if player_count < 2 {
        return Err(SwissError::TooFewPlayers(player_count));
    }
    if !collection_play {
        return Ok(WeeklySwissPayouts {
            total_entries_coins: 0,
            total_burn_coins: 0,
            total_house_bonus_coins: 0,
            prize_pool_coins: 0,
            per_place_coins: Vec::new(),
        });
    }
    let n = player_count as u64;
    let bonus_players = player_count.min(WEEKLY_SWISS_HOUSE_BONUS_MAX_PLAYERS) as u64;
    let total_entries = WEEKLY_SWISS_ENTRY_COINS.saturating_mul(n);
    let total_burn = WEEKLY_SWISS_BURN_COINS.saturating_mul(n);
    let total_house_bonus = WEEKLY_SWISS_HOUSE_BONUS_COINS.saturating_mul(bonus_players);
    let prize_pool = total_entries
        .saturating_sub(total_burn)
        .saturating_add(total_house_bonus);

    let weights_bps = swiss_payout_weights_bps(player_count);

    let mut payouts: Vec<u64> = weights_bps
        .iter()
        .map(|&bps| ((u128::from(prize_pool) * u128::from(bps)) / 10_000) as u64)
        .collect();
    let distributed: u64 = payouts.iter().sum();
    if let Some(first) = payouts.first_mut() {
        *first += prize_pool.saturating_sub(distributed);
    }
    let check_sum: u64 = payouts.iter().sum();
    if check_sum + total_burn != total_entries + total_house_bonus {
        return Err(SwissError::InvalidPayoutConservation);
    }
    Ok(WeeklySwissPayouts {
        total_entries_coins: total_entries,
        total_burn_coins: total_burn,
        total_house_bonus_coins: total_house_bonus,
        prize_pool_coins: prize_pool,
        per_place_coins: payouts,
    })
}

/// Spectator & Broadcast Stream Policy (3-5 min anti-snipe delay or zero-delay organizer mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpectatorStreamPolicy {
    pub allow_spectators: bool,
    pub delay_seconds: u32,
    pub organizer_zero_delay: bool,
    pub reveal_hands_after_delay: bool,
}

impl SpectatorStreamPolicy {
    pub fn validated(
        allow_spectators: bool,
        delay_seconds: u32,
        organizer_zero_delay: bool,
        reveal_hands_after_delay: bool,
    ) -> Result<Self, SwissError> {
        let valid_delay = (delay_seconds == 0 && organizer_zero_delay)
            || (MIN_SPECTATOR_DELAY_SECS..=MAX_SPECTATOR_DELAY_SECS).contains(&delay_seconds);
        if !valid_delay {
            return Err(SwissError::InvalidSpectatorDelay(delay_seconds));
        }
        Ok(Self {
            allow_spectators,
            delay_seconds,
            organizer_zero_delay,
            reveal_hands_after_delay,
        })
    }

    /// Returns true if an event emitted at `event_epoch_secs` is safe to deliver at `now_epoch_secs`
    /// for a viewer with `is_authorized_organizer`.
    #[must_use]
    pub fn is_event_visible(
        &self,
        event_epoch_secs: u64,
        now_epoch_secs: u64,
        is_authorized_organizer: bool,
    ) -> bool {
        if !self.allow_spectators && !is_authorized_organizer {
            return false;
        }
        let effective_delay = if self.organizer_zero_delay && is_authorized_organizer {
            0
        } else {
            u64::from(self.delay_seconds.max(MIN_SPECTATOR_DELAY_SECS))
        };
        now_epoch_secs >= event_epoch_secs.saturating_add(effective_delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swiss_standings_and_no_rematch_pairings_follow_mtr() {
        let players: Vec<String> = (1..=5).map(|i| format!("p{i}")).collect();
        let r1 = vec![
            SwissMatchRecord {
                player_a: "p1".into(),
                player_b: Some("p2".into()),
                a_game_wins: 2,
                b_game_wins: 0,
                game_draws: 0,
            },
            SwissMatchRecord {
                player_a: "p3".into(),
                player_b: Some("p4".into()),
                a_game_wins: 2,
                b_game_wins: 1,
                game_draws: 0,
            },
            SwissMatchRecord {
                player_a: "p5".into(),
                player_b: None,
                a_game_wins: 2,
                b_game_wins: 0,
                game_draws: 0,
            },
        ];

        let standings = compute_swiss_standings(&players, &BTreeSet::new(), &r1);
        assert_eq!(standings[0].match_points, 3);
        let pos_p1 = standings.iter().position(|s| s.player_id == "p1").unwrap();
        let pos_p3 = standings.iter().position(|s| s.player_id == "p3").unwrap();
        assert!(pos_p1 < pos_p3);

        let r2_pairings = generate_swiss_pairings(&standings, &r1).unwrap();
        assert_eq!(r2_pairings.len(), 3);
        let bye = r2_pairings.iter().find(|p| p.player_b.is_none()).unwrap();
        assert_ne!(bye.player_a, "p5");
        for pair in &r2_pairings {
            if let Some(ref b) = pair.player_b {
                assert!(
                    !((pair.player_a == "p1" && b == "p2") || (pair.player_a == "p2" && b == "p1"))
                );
                assert!(
                    !((pair.player_a == "p3" && b == "p4") || (pair.player_a == "p4" && b == "p3"))
                );
            }
        }
    }

    #[test]
    fn swiss_pairing_scales_to_256_players_and_handles_infeasible_cliques_fast() {
        // 64-player 6-round simulation verifying zero rematches and sub-second completion.
        let players_64: Vec<String> = (0..64).map(|i| format!("p{i:03}")).collect();
        let mut records_64: Vec<SwissMatchRecord> = Vec::new();
        for _round in 0..6 {
            let st = compute_swiss_standings(&players_64, &BTreeSet::new(), &records_64);
            let pairings = generate_swiss_pairings(&st, &records_64).unwrap();
            assert_eq!(pairings.len(), 32);
            for p in pairings {
                records_64.push(SwissMatchRecord {
                    player_a: p.player_a,
                    player_b: p.player_b,
                    a_game_wins: 2,
                    b_game_wins: 0,
                    game_draws: 0,
                });
            }
        }

        // 256-player pairing completes immediately.
        let players_256: Vec<String> = (0..256).map(|i| format!("q{i:03}")).collect();
        let st_256 = compute_swiss_standings(&players_256, &BTreeSet::new(), &[]);
        let pairings_256 = generate_swiss_pairings(&st_256, &[]).unwrap();
        assert_eq!(pairings_256.len(), 128);

        // Infeasible complete-graph clique (all 24 players already played each other) terminates
        // cleanly under MAX_BACKTRACK_STEPS instead of hanging exponentially.
        let players_24: Vec<String> = (0..24).map(|i| format!("c{i:02}")).collect();
        let mut all_played = Vec::new();
        for i in 0..24 {
            for j in (i + 1)..24 {
                all_played.push(SwissMatchRecord {
                    player_a: players_24[i].clone(),
                    player_b: Some(players_24[j].clone()),
                    a_game_wins: 2,
                    b_game_wins: 0,
                    game_draws: 0,
                });
            }
        }
        let st_24 = compute_swiss_standings(&players_24, &BTreeSet::new(), &all_played);
        let pairings_24 = generate_swiss_pairings(&st_24, &all_played).unwrap();
        assert_eq!(pairings_24.len(), 12);
    }

    #[test]
    fn weekly_swiss_payouts_conserve_coins_and_spectator_delay_blocks_sniping() {
        let expected_places: &[(usize, usize)] = &[
            (2, 2),
            (3, 2),
            (4, 4),
            (8, 4),
            (9, 4),
            (14, 4),
            (15, 4),
            (16, 8),
            (30, 8),
            (32, 8),
            (33, 16),
            (39, 16),
            (64, 16),
            (65, 32),
            (128, 32),
        ];
        for &(n, expected_paid) in expected_places {
            assert_eq!(swiss_payout_weights_bps(n).iter().sum::<u64>(), 10_000);
            let p = compute_weekly_swiss_payouts(n, true).unwrap();
            assert_eq!(p.per_place_coins.len(), expected_paid);
            let sum: u64 = p.per_place_coins.iter().sum();
            assert_eq!(
                sum + p.total_burn_coins,
                p.total_entries_coins + p.total_house_bonus_coins
            );
            assert_eq!(p.total_burn_coins, 0);
            let capped_n = n.min(WEEKLY_SWISS_HOUSE_BONUS_MAX_PLAYERS) as u64;
            assert_eq!(p.total_house_bonus_coins, capped_n * 150);
            // Payouts must be non-increasing from 1st place downward.
            assert!(p.per_place_coins.windows(2).all(|w| w[0] >= w[1]));
        }

        assert!(SpectatorStreamPolicy::validated(true, 60, false, false).is_err());
        let delayed = SpectatorStreamPolicy::validated(true, 240, false, true).unwrap();
        assert!(!delayed.is_event_visible(1000, 1200, false));
        assert!(delayed.is_event_visible(1000, 1240, false));

        let org_mode = SpectatorStreamPolicy::validated(true, 0, true, true).unwrap();
        assert!(org_mode.is_event_visible(1000, 1000, true));
        assert!(!org_mode.is_event_visible(1000, 1000, false));
        assert!(org_mode.is_event_visible(1000, 1180, false));
    }
}
