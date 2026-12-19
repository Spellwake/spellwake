//! Priority-round bookkeeping for individual-turn (CR 117.3c–117.5) and shared-team (CR 805.6) games.
//! The enclosing kernel owns legality, state-based actions, triggers and stack resolution.
use std::collections::{BTreeMap, BTreeSet};

use crate::variants::{TeamId, are_teammates};

/// Stable player identity within a game, distinct from a controller/session identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SeatId(pub u32);

/// The next rule-processing boundary. A checks-required seat does not yet have priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriorityPhase {
    RequiresChecks { candidate: SeatId },
    Ready { holder: SeatId },
    AllPassed,
}

/// Immutable bookkeeping for one stable participant order and priority round.
/// Supports both individual-turn priority (CR 117.3–117.5) and shared-team priority (CR 805.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorityRound {
    order: Vec<SeatId>,
    revision: u64,
    consecutive_passes: usize,
    phase: PriorityPhase,
    shared_team_seats: BTreeMap<SeatId, TeamId>,
    current_team_passes: BTreeSet<SeatId>,
}

/// Typed rejection or operational revision exhaustion; no rule outcome is invented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriorityError {
    InvalidOrder,
    UnknownFirstPlayer,
    StaleRevision,
    ChecksRequired,
    ChecksNotPending,
    WrongPlayer,
    RoundClosed,
    RevisionExhausted,
}

impl PriorityRound {
    /// Open a round at a kernel-selected candidate (for example, the active player).
    /// This does not grant priority until the enclosing kernel completes CR 117.5 checks.
    pub fn new(order: Vec<SeatId>, first: SeatId, revision: u64) -> Result<Self, PriorityError> {
        Self::new_with_teams(order, first, revision, BTreeMap::new())
    }

    /// Open a round with optional CR 805.6 shared-team assignments.
    /// When `shared_team_seats` is empty, behaves identically to individual-turn priority.
    pub fn new_with_teams(
        order: Vec<SeatId>,
        first: SeatId,
        revision: u64,
        shared_team_seats: BTreeMap<SeatId, TeamId>,
    ) -> Result<Self, PriorityError> {
        let unique: BTreeSet<_> = order.iter().copied().collect();
        if !(2..=6).contains(&order.len()) || unique.len() != order.len() {
            return Err(PriorityError::InvalidOrder);
        }
        if !unique.contains(&first) {
            return Err(PriorityError::UnknownFirstPlayer);
        }
        Ok(Self {
            order,
            revision,
            consecutive_passes: 0,
            phase: PriorityPhase::RequiresChecks { candidate: first },
            shared_team_seats,
            current_team_passes: BTreeSet::new(),
        })
    }

    fn is_shared_team(&self) -> bool {
        !self.shared_team_seats.is_empty()
    }

    fn living_team_order(&self) -> Vec<TeamId> {
        let mut order = Vec::new();
        for seat in &self.order {
            if let Some(&team) = self.shared_team_seats.get(seat)
                && !order.contains(&team)
            {
                order.push(team);
            }
        }
        order
    }

    fn living_team_count(&self) -> usize {
        if !self.is_shared_team() {
            return self.order.len();
        }
        self.living_team_order().len()
    }

    fn next_team_candidate(&self, anchor: SeatId) -> Option<SeatId> {
        let team = *self.shared_team_seats.get(&anchor)?;
        let teams = self.living_team_order();
        if teams.len() < 2 {
            return None;
        }
        let idx = teams.iter().position(|&t| t == team)?;
        let next_team = teams[(idx + 1) % teams.len()];
        self.order
            .iter()
            .copied()
            .find(|seat| self.shared_team_seats.get(seat) == Some(&next_team))
    }

    fn team_members_in_order(&self, anchor: SeatId) -> Vec<SeatId> {
        if !self.is_shared_team() {
            return self
                .order
                .contains(&anchor)
                .then_some(anchor)
                .into_iter()
                .collect();
        }
        self.order
            .iter()
            .copied()
            .filter(|&seat| are_teammates(&self.shared_team_seats, anchor, seat))
            .collect()
    }

    /// Whether `player` currently holds priority (any living member of the priority team in CR 805.6).
    #[must_use]
    pub fn has_priority(&self, player: SeatId) -> bool {
        match self.phase {
            PriorityPhase::Ready { holder } => {
                if self.is_shared_team() {
                    self.order.contains(&player)
                        && are_teammates(&self.shared_team_seats, holder, player)
                } else {
                    holder == player
                }
            }
            PriorityPhase::RequiresChecks { .. } | PriorityPhase::AllPassed => false,
        }
    }

    /// All seats that currently hold priority (singleton for individual turns; full living team for CR 805.6).
    #[must_use]
    pub fn priority_holders(&self) -> Vec<SeatId> {
        match self.phase {
            PriorityPhase::Ready { holder } => self.team_members_in_order(holder),
            PriorityPhase::RequiresChecks { .. } | PriorityPhase::AllPassed => Vec::new(),
        }
    }

    /// Priority holders who have not yet passed in the current team priority window.
    #[must_use]
    pub fn unpassed_priority_holders(&self) -> Vec<SeatId> {
        self.priority_holders()
            .into_iter()
            .filter(|seat| !self.current_team_passes.contains(seat))
            .collect()
    }

    /// Whether `player` has already passed during the current CR 805.6 team priority window.
    #[must_use]
    pub fn has_passed_in_team(&self, player: SeatId) -> bool {
        self.current_team_passes.contains(&player)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
    #[cfg(test)]
    pub(crate) fn set_test_revision(&mut self, revision: u64) {
        self.revision = revision;
    }
    pub fn phase(&self) -> PriorityPhase {
        self.phase
    }
    pub fn consecutive_passes(&self) -> usize {
        self.consecutive_passes
    }

    /// Drop departed seats while retaining the survivors' consecutive passes.
    /// Reopen checks because the departure may have changed the board or added triggers.
    pub(crate) fn after_departures(&self, survivors: Vec<SeatId>) -> Result<Self, PriorityError> {
        let candidate = match self.phase {
            PriorityPhase::Ready { holder }
            | PriorityPhase::RequiresChecks { candidate: holder } => holder,
            PriorityPhase::AllPassed => return Err(PriorityError::RoundClosed),
        };
        let index = self
            .order
            .iter()
            .position(|player| *player == candidate)
            .ok_or(PriorityError::InvalidOrder)?;
        let first = self
            .order
            .iter()
            .cycle()
            .skip(index)
            .take(self.order.len())
            .find(|seat| survivors.contains(seat))
            .copied()
            .ok_or(PriorityError::InvalidOrder)?;
        if self.is_shared_team() {
            let mut round = Self::new_with_teams(
                survivors.clone(),
                first,
                self.next_revision(self.revision)?,
                self.shared_team_seats.clone(),
            )?;
            let living_teams = round.living_team_count();
            round.consecutive_passes = self.consecutive_passes.min(living_teams);
            if are_teammates(&self.shared_team_seats, candidate, first) {
                round.current_team_passes = self
                    .current_team_passes
                    .iter()
                    .copied()
                    .filter(|seat| survivors.contains(seat))
                    .collect();
                let team_members = round.team_members_in_order(first);
                if !team_members.is_empty()
                    && team_members
                        .iter()
                        .all(|m| round.current_team_passes.contains(m))
                {
                    round.current_team_passes.clear();
                    round.consecutive_passes = (round.consecutive_passes + 1).min(living_teams);
                    if round.consecutive_passes < living_teams
                        && let Some(next_cand) = round.next_team_candidate(first)
                    {
                        round.phase = PriorityPhase::RequiresChecks {
                            candidate: next_cand,
                        };
                    }
                }
            }
            return Ok(round);
        }
        let start = self.order.len() + index - self.consecutive_passes;
        let passes = self
            .order
            .iter()
            .cycle()
            .skip(start)
            .take(self.consecutive_passes)
            .filter(|seat| survivors.contains(seat))
            .count();
        let mut round = Self::new(survivors, first, self.next_revision(self.revision)?)?;
        round.consecutive_passes = passes;
        Ok(round)
    }

    fn next_revision(&self, expected: u64) -> Result<u64, PriorityError> {
        if expected != self.revision {
            return Err(PriorityError::StaleRevision);
        }
        self.revision
            .checked_add(1)
            .ok_or(PriorityError::RevisionExhausted)
    }

    /// Trusted kernel continuation after state-based actions and waiting triggers settle.
    /// Not a player command. If those checks change the participant order or invalidate
    /// this round, the enclosing kernel must establish the appropriate new round instead.
    pub fn finish_checks(&self, expected: u64) -> Result<Self, PriorityError> {
        let revision = self.next_revision(expected)?;
        let PriorityPhase::RequiresChecks { candidate } = self.phase else {
            return Err(PriorityError::ChecksNotPending);
        };
        Ok(Self {
            revision,
            phase: if self.consecutive_passes >= self.living_team_count() {
                PriorityPhase::AllPassed
            } else {
                PriorityPhase::Ready { holder: candidate }
            },
            ..self.clone()
        })
    }

    pub(crate) fn validate_holder(&self, player: SeatId) -> Result<(), PriorityError> {
        match self.phase {
            PriorityPhase::RequiresChecks { .. } => Err(PriorityError::ChecksRequired),
            PriorityPhase::AllPassed => Err(PriorityError::RoundClosed),
            PriorityPhase::Ready { .. } if !self.has_priority(player) => {
                Err(PriorityError::WrongPlayer)
            }
            PriorityPhase::Ready { .. } => Ok(()),
        }
    }

    /// Record a pass by the current player. The last consecutive pass closes this
    /// round: the enclosing kernel resolves the stack top or ends the step (CR 117.4 / CR 805.6).
    /// The round itself never resolves an effect or advances a turn.
    pub fn pass(&self, expected: u64, player: SeatId) -> Result<Self, PriorityError> {
        let revision = self.next_revision(expected)?;
        self.validate_holder(player)?;
        if self.is_shared_team() {
            if self.current_team_passes.contains(&player) {
                return Err(PriorityError::WrongPlayer);
            }
            let mut team_passes = self.current_team_passes.clone();
            team_passes.insert(player);
            let members = self.team_members_in_order(player);
            if let Some(&next_unpassed) = members.iter().find(|m| !team_passes.contains(m)) {
                return Ok(Self {
                    revision,
                    current_team_passes: team_passes,
                    phase: PriorityPhase::Ready {
                        holder: next_unpassed,
                    },
                    ..self.clone()
                });
            }
            let consecutive_passes = self.consecutive_passes + 1;
            let phase = if consecutive_passes >= self.living_team_count() {
                PriorityPhase::AllPassed
            } else {
                let next_team_seat = self
                    .next_team_candidate(player)
                    .ok_or(PriorityError::InvalidOrder)?;
                PriorityPhase::RequiresChecks {
                    candidate: next_team_seat,
                }
            };
            return Ok(Self {
                revision,
                consecutive_passes,
                current_team_passes: BTreeSet::new(),
                phase,
                ..self.clone()
            });
        }
        let consecutive_passes = self.consecutive_passes + 1;
        let phase = if consecutive_passes == self.order.len() {
            PriorityPhase::AllPassed
        } else {
            let index = self
                .order
                .iter()
                .position(|candidate| *candidate == player)
                .ok_or(PriorityError::InvalidOrder)?;
            PriorityPhase::RequiresChecks {
                candidate: self.order[(index + 1) % self.order.len()],
            }
        };
        Ok(Self {
            revision,
            consecutive_passes,
            phase,
            ..self.clone()
        })
    }

    /// Trusted kernel notification after an otherwise legal priority action completes.
    /// Casting, activating or a special action clears previous passes and retains the
    /// acting player's (or team's, CR 805.6) priority, after CR 117.5 checks.
    pub fn record_action(&self, expected: u64, player: SeatId) -> Result<Self, PriorityError> {
        let revision = self.next_revision(expected)?;
        self.validate_holder(player)?;
        Ok(Self {
            revision,
            consecutive_passes: 0,
            current_team_passes: BTreeSet::new(),
            phase: PriorityPhase::RequiresChecks { candidate: player },
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn open(count: u32, first: u32) -> PriorityRound {
        PriorityRound::new((0..count).map(SeatId).collect(), SeatId(first), 0).unwrap()
    }
    fn checked(round: &PriorityRound) -> PriorityRound {
        round.finish_checks(round.revision()).unwrap()
    }

    #[test]
    fn every_player_must_pass_in_turn_order_for_two_through_six_players() {
        for count in 2..=6 {
            for first in 0..count {
                let mut round = open(count, first);
                for offset in 0..count {
                    let expected_holder = SeatId((first + offset) % count);
                    assert_eq!(
                        round.phase(),
                        PriorityPhase::RequiresChecks {
                            candidate: expected_holder
                        }
                    );
                    round = checked(&round);
                    assert_eq!(
                        round.phase(),
                        PriorityPhase::Ready {
                            holder: expected_holder
                        }
                    );
                    round = round.pass(round.revision(), expected_holder).unwrap();
                    assert_eq!(round.consecutive_passes(), (offset + 1) as usize);
                }
                assert_eq!(round.phase(), PriorityPhase::AllPassed);
                assert_eq!(
                    round.pass(round.revision(), SeatId(first)),
                    Err(PriorityError::RoundClosed)
                );
            }
        }
    }

    #[test]
    fn action_resets_passes_and_keeps_actor_pending_checks() {
        let round = checked(&open(3, 0));
        let round = checked(&round.pass(round.revision(), SeatId(0)).unwrap());
        let round = round.record_action(round.revision(), SeatId(1)).unwrap();
        assert_eq!(round.consecutive_passes(), 0);
        assert_eq!(
            round.phase(),
            PriorityPhase::RequiresChecks {
                candidate: SeatId(1)
            }
        );
        assert_eq!(
            round.pass(round.revision(), SeatId(1)),
            Err(PriorityError::ChecksRequired)
        );
        let mut round = checked(&round);
        for player in [1, 2, 0] {
            round = round.pass(round.revision(), SeatId(player)).unwrap();
            if round.phase() != PriorityPhase::AllPassed {
                round = checked(&round);
            }
        }
        assert_eq!(round.phase(), PriorityPhase::AllPassed);
    }

    #[test]
    fn invalid_stale_and_foreign_actions_preserve_original_state() {
        let initial = open(2, 0);
        assert_eq!(
            initial.pass(0, SeatId(0)),
            Err(PriorityError::ChecksRequired)
        );
        let ready = checked(&initial);
        let saved = ready.clone();
        assert_eq!(ready.pass(0, SeatId(0)), Err(PriorityError::StaleRevision));
        assert_eq!(
            ready.pass(ready.revision(), SeatId(1)),
            Err(PriorityError::WrongPlayer)
        );
        assert_eq!(
            ready.record_action(ready.revision(), SeatId(99)),
            Err(PriorityError::WrongPlayer)
        );
        assert_eq!(
            ready.finish_checks(ready.revision()),
            Err(PriorityError::ChecksNotPending)
        );
        assert_eq!(ready, saved);
        assert_eq!(
            initial.phase(),
            PriorityPhase::RequiresChecks {
                candidate: SeatId(0)
            }
        );
    }

    #[test]
    fn validates_setup_and_never_wraps_revision() {
        assert_eq!(
            PriorityRound::new(vec![SeatId(0), SeatId(0)], SeatId(0), 0),
            Err(PriorityError::InvalidOrder)
        );
        assert_eq!(
            PriorityRound::new(vec![SeatId(0)], SeatId(0), 0),
            Err(PriorityError::InvalidOrder)
        );
        assert_eq!(
            PriorityRound::new((0..7).map(SeatId).collect(), SeatId(0), 0),
            Err(PriorityError::InvalidOrder)
        );
        assert_eq!(
            PriorityRound::new(vec![SeatId(0), SeatId(1)], SeatId(2), 0),
            Err(PriorityError::UnknownFirstPlayer)
        );
        let exhausted =
            PriorityRound::new(vec![SeatId(0), SeatId(1)], SeatId(0), u64::MAX).unwrap();
        assert_eq!(
            exhausted.finish_checks(u64::MAX),
            Err(PriorityError::RevisionExhausted)
        );
    }

    #[test]
    fn shared_team_priority_allows_out_of_order_actions_and_resets_passes() {
        let a = SeatId(0);
        let b = SeatId(1);
        let c = SeatId(2);
        let d = SeatId(3);
        let teams = BTreeMap::from([
            (a, TeamId(0)),
            (b, TeamId(0)),
            (c, TeamId(1)),
            (d, TeamId(1)),
        ]);
        let round = PriorityRound::new_with_teams(vec![a, b, c, d], a, 0, teams)
            .unwrap()
            .finish_checks(0)
            .unwrap();

        // Both teammates on Team 0 hold priority simultaneously.
        assert!(round.has_priority(a));
        assert!(round.has_priority(b));
        assert!(!round.has_priority(c));
        assert_eq!(round.priority_holders(), vec![a, b]);
        assert_eq!(round.unpassed_priority_holders(), vec![a, b]);

        // Teammate B can pass BEFORE teammate A passes; Team 0 still retains priority until A passes.
        let after_b_pass = round.pass(round.revision(), b).unwrap();
        assert_eq!(after_b_pass.phase(), PriorityPhase::Ready { holder: a });
        assert!(after_b_pass.has_priority(a));
        assert!(after_b_pass.has_priority(b));
        assert_eq!(after_b_pass.unpassed_priority_holders(), vec![a]);
        assert_eq!(
            after_b_pass.pass(after_b_pass.revision(), b),
            Err(PriorityError::WrongPlayer)
        );

        // Teammate A takes an action -> clears Team 0's partial passes and restarts at Team 0.
        let after_action = after_b_pass
            .record_action(after_b_pass.revision(), a)
            .unwrap();
        let after_action = after_action.finish_checks(after_action.revision()).unwrap();
        assert_eq!(after_action.unpassed_priority_holders(), vec![a, b]);

        // Both A and B pass -> priority moves to Team 1 (C and D).
        let after_a = after_action.pass(after_action.revision(), a).unwrap();
        let after_team0 = after_a.pass(after_a.revision(), b).unwrap();
        let after_team0 = after_team0.finish_checks(after_team0.revision()).unwrap();
        assert_eq!(after_team0.priority_holders(), vec![c, d]);
        assert_eq!(after_team0.unpassed_priority_holders(), vec![c, d]);

        // Team 1 passes in reverse order (D then C) -> all teams passed!
        let after_d = after_team0.pass(after_team0.revision(), d).unwrap();
        let after_team1 = after_d.pass(after_d.revision(), c).unwrap();
        assert_eq!(after_team1.phase(), PriorityPhase::AllPassed);
    }

    #[test]
    fn shared_team_priority_supports_three_headed_giant_and_departures() {
        let seats: Vec<SeatId> = (0..6).map(SeatId).collect();
        let teams = BTreeMap::from([
            (SeatId(0), TeamId(0)),
            (SeatId(1), TeamId(0)),
            (SeatId(2), TeamId(0)),
            (SeatId(3), TeamId(1)),
            (SeatId(4), TeamId(1)),
            (SeatId(5), TeamId(1)),
        ]);
        let round = PriorityRound::new_with_teams(seats, SeatId(0), 0, teams)
            .unwrap()
            .finish_checks(0)
            .unwrap();
        assert_eq!(
            round.priority_holders(),
            vec![SeatId(0), SeatId(1), SeatId(2)]
        );
        // Seat 2 (third head) acts directly without seats 0 or 1 passing first.
        let acted = round.record_action(round.revision(), SeatId(2)).unwrap();
        let acted = acted.finish_checks(acted.revision()).unwrap();
        // Seats 0 and 1 pass; then seat 2 departs -> priority immediately moves to Team 1.
        let p0 = acted.pass(acted.revision(), SeatId(0)).unwrap();
        let p1 = p0.pass(p0.revision(), SeatId(1)).unwrap();
        assert_eq!(p1.unpassed_priority_holders(), vec![SeatId(2)]);
        let remaining = vec![SeatId(0), SeatId(1), SeatId(3), SeatId(4), SeatId(5)];
        let after_dep = p1.after_departures(remaining).unwrap();
        let ready = after_dep.finish_checks(after_dep.revision()).unwrap();
        assert_eq!(
            ready.priority_holders(),
            vec![SeatId(3), SeatId(4), SeatId(5)]
        );
    }
}
