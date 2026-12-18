//! Multiplayer table variants and modifiers (CR 801, 808–811, 901, 904, and Kingdoms).
//!
//! All state transitions here are pure, deterministic, and owned by the native engine.
//! No networking, lobby persistence, or wall-clock logic belongs in this module.

use crate::{
    object_identity::ObjectId, occurrence::RulesOccurrence, priority::SeatId,
    program::PlanarTriggerEvent,
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Default shared team starting life total in Two-Headed Giant (CR 810.6).
pub const TWO_HEADED_GIANT_STARTING_LIFE: i64 = 30;

/// Default shared team starting life total in Three-Headed Giant (3v3, 15 per head).
pub const THREE_HEADED_GIANT_STARTING_LIFE: i64 = 45;

/// Standard poison counter loss threshold (CR 704.5c).
pub const STANDARD_POISON_LOSS_THRESHOLD: i64 = 10;

/// Shared team poison counter loss threshold in Two-Headed Giant (CR 810.8d).
pub const TWO_HEADED_GIANT_POISON_LOSS_THRESHOLD: i64 = 15;

/// Shared team poison counter loss threshold in Three-Headed Giant (CR 810.8d scaling).
pub const THREE_HEADED_GIANT_POISON_LOSS_THRESHOLD: i64 = 20;

/// Default starting life total for the revealed King in Kingdoms (5–6p).
pub const KINGDOMS_KING_STARTING_LIFE: i64 = 50;

/// Typed team identifier for team-based multiplayer variants (2HG, Emperor, Archenemy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TeamId(pub u8);

/// Multiplayer table variant governing teams, shared life, seating roles, and win conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableVariant {
    /// Standard 1v1 or free-for-all multiplayer (2–6 seats).
    #[default]
    StandardFfa,
    /// CR 808: team members sit together and take individual turns.
    TeamVsTeam,
    /// CR 811: equally sized teams sit in alternating order.
    AlternatingTeams,
    /// Two-Headed Giant (2v2): shared team life (30 default), shared team turns, simultaneous combat.
    TwoHeadedGiant,
    /// Three-Headed Giant (3v3): shared team life (45 default), shared team turns, simultaneous combat.
    ThreeHeadedGiant,
    /// Emperor (3v3): 2 teams of 3 (`[Lt, Emperor, Lt]`), default RoI 1, creature deployment passing.
    Emperor,
    /// Kingdoms (5–6p): hidden roles (King/Knight/Bandits/Assassin/optional Usurper) with role wins.
    Kingdoms,
    /// Archenemy (1v3): one Archenemy with a Scheme deck facing a team of allies.
    Archenemy,
}

impl TableVariant {
    /// Whether seats in this variant are grouped into explicit teams.
    #[must_use]
    pub const fn is_team_based(self) -> bool {
        matches!(
            self,
            Self::TeamVsTeam
                | Self::AlternatingTeams
                | Self::TwoHeadedGiant
                | Self::ThreeHeadedGiant
                | Self::Emperor
                | Self::Archenemy
        )
    }

    /// Teams whose members take individual turns without designated roles.
    #[must_use]
    pub const fn is_open_team_game(self) -> bool {
        matches!(self, Self::TeamVsTeam | Self::AlternatingTeams)
    }

    /// Build the playing circle in stable team order, preserving join order within each team.
    ///
    /// # Errors
    /// Rejects missing, duplicate, or unopposed seats, and uneven alternating teams.
    pub fn team_play_order(
        self,
        seats: &[SeatId],
        teams: &BTreeMap<SeatId, TeamId>,
    ) -> Result<Vec<SeatId>, VariantError> {
        if !self.is_open_team_game()
            || seats.len() != teams.len()
            || seats.iter().collect::<BTreeSet<_>>().len() != seats.len()
        {
            return Err(VariantError::InvalidTeamConfiguration);
        }
        let mut sides = BTreeMap::<TeamId, Vec<SeatId>>::new();
        for &seat in seats {
            sides
                .entry(
                    *teams
                        .get(&seat)
                        .ok_or(VariantError::InvalidTeamConfiguration)?,
                )
                .or_default()
                .push(seat);
        }
        if sides.len() < 2 {
            return Err(VariantError::InvalidTeamConfiguration);
        }
        if self == Self::TeamVsTeam {
            return Ok(sides.into_values().flatten().collect());
        }
        let size = seats.len() / sides.len();
        if sides.values().any(|side| side.len() != size) {
            return Err(VariantError::InvalidTeamConfiguration);
        }
        let mut order = Vec::with_capacity(seats.len());
        for index in 0..size {
            order.extend(sides.values().map(|side| side[index]));
        }
        Ok(order)
    }

    /// Whether teams share turns and simultaneous combat.
    #[must_use]
    pub const fn uses_shared_team_turns(self) -> bool {
        matches!(
            self,
            Self::TwoHeadedGiant | Self::ThreeHeadedGiant | Self::Archenemy
        )
    }

    /// Shared turns alone do not pool poison counters (CR 810.10).
    #[must_use]
    pub(crate) const fn shares_poison(self) -> bool {
        matches!(self, Self::TwoHeadedGiant | Self::ThreeHeadedGiant)
    }

    /// Default Range of Influence applied when the caller does not override it.
    #[must_use]
    pub const fn default_range_of_influence(self) -> Option<u8> {
        match self {
            Self::Emperor => Some(1),
            Self::AlternatingTeams => Some(2),
            Self::TeamVsTeam
            | Self::StandardFfa
            | Self::TwoHeadedGiant
            | Self::ThreeHeadedGiant
            | Self::Kingdoms
            | Self::Archenemy => None,
        }
    }

    /// Default starting life total for this variant when not explicitly overridden.
    #[must_use]
    pub const fn default_starting_life(self) -> Option<i64> {
        match self {
            Self::TwoHeadedGiant => Some(TWO_HEADED_GIANT_STARTING_LIFE),
            Self::ThreeHeadedGiant => Some(THREE_HEADED_GIANT_STARTING_LIFE),
            Self::TeamVsTeam
            | Self::AlternatingTeams
            | Self::StandardFfa
            | Self::Emperor
            | Self::Kingdoms
            | Self::Archenemy => None,
        }
    }

    /// Poison counter loss threshold for this variant (CR 704.5c / CR 810.8d).
    #[must_use]
    pub const fn poison_loss_threshold(self) -> i64 {
        match self {
            Self::TwoHeadedGiant => TWO_HEADED_GIANT_POISON_LOSS_THRESHOLD,
            Self::ThreeHeadedGiant => THREE_HEADED_GIANT_POISON_LOSS_THRESHOLD,
            Self::TeamVsTeam
            | Self::AlternatingTeams
            | Self::StandardFfa
            | Self::Emperor
            | Self::Kingdoms
            | Self::Archenemy => STANDARD_POISON_LOSS_THRESHOLD,
        }
    }

    /// Map a canonical table profile key to its engine [`TableVariant`].
    #[must_use]
    pub fn from_profile_key(key: &str) -> Self {
        match key {
            "two_headed_giant" | "two-headed-giant" | "2hg" => Self::TwoHeadedGiant,
            "three_headed_giant" | "three-headed-giant" | "3hg" => Self::ThreeHeadedGiant,
            "teams" => Self::TeamVsTeam,
            "alternating_teams" => Self::AlternatingTeams,
            "emperor" => Self::Emperor,
            "kingdoms" => Self::Kingdoms,
            "archenemy" => Self::Archenemy,
            _ => Self::StandardFfa,
        }
    }
}

/// Typed domain errors for multiplayer variant setup and transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariantError {
    /// Team configuration is incomplete, mismatched, or invalid for the selected variant.
    InvalidTeamConfiguration,
    /// Seat count or seat uniqueness does not satisfy variant requirements.
    InvalidSeatCount,
    /// Seat does not belong to the active participant roster or expected team.
    UnknownSeat,
    /// Planar deck must contain at least one plane card.
    EmptyPlanarDeck,
    /// No active plane is currently face up.
    NoActivePlane,
    /// Scheme deck must contain at least one scheme card.
    EmptySchemeDeck,
    /// Requested ongoing scheme is not currently in the ongoing schemes zone.
    UnknownOngoingScheme,
    /// Priority pass was submitted by a seat that does not belong to the current priority team.
    WrongPriorityTeam,
    /// Creature deployment requires two distinct adjacent teammates in Emperor.
    InvalidDeploymentTarget,
}

/// Compute the shortest circular seat distance between two active seats in seating order (CR 801.2).
///
/// Returns `None` if either seat is not present in `participants`.
#[must_use]
pub fn circular_seat_distance(
    participants: &[SeatId],
    source_seat: SeatId,
    target_seat: SeatId,
) -> Option<usize> {
    let source_idx = participants.iter().position(|&seat| seat == source_seat)?;
    let target_idx = participants.iter().position(|&seat| seat == target_seat)?;
    let diff = source_idx.abs_diff(target_idx);
    let len = participants.len();
    Some(diff.min(len.saturating_sub(diff)))
}

/// Check whether `target_seat` is within `source_seat`'s Range of Influence (CR 801).
///
/// When `range_of_influence` is `None`, all active participants are within range.
/// When `Some(limit)`, circular seat distance among active `participants` must be `<= limit`.
#[must_use]
pub fn seats_within_range_of_influence(
    participants: &[SeatId],
    range_of_influence: Option<u8>,
    source_seat: SeatId,
    target_seat: SeatId,
) -> bool {
    match range_of_influence {
        None => participants.contains(&source_seat) && participants.contains(&target_seat),
        Some(limit) => circular_seat_distance(participants, source_seat, target_seat)
            .is_some_and(|distance| distance <= usize::from(limit)),
    }
}

/// Check whether two seats belong to the same team (or are the same seat).
#[must_use]
pub fn are_teammates(teams: &BTreeMap<SeatId, TeamId>, a: SeatId, b: SeatId) -> bool {
    if a == b {
        return true;
    }
    matches!((teams.get(&a), teams.get(&b)), (Some(ta), Some(tb)) if ta == tb)
}

/// Expand a set of losing seats so that any team with a losing member loses together (CR 810.8a).
#[must_use]
pub fn expand_team_losses(
    teams: &BTreeMap<SeatId, TeamId>,
    losses: &BTreeSet<SeatId>,
) -> BTreeSet<SeatId> {
    if teams.is_empty() || losses.is_empty() {
        return losses.clone();
    }
    let losing_teams: BTreeSet<TeamId> = losses
        .iter()
        .filter_map(|seat| teams.get(seat).copied())
        .collect();
    let mut expanded = losses.clone();
    for (&seat, &team) in teams {
        if losing_teams.contains(&team) {
            expanded.insert(seat);
        }
    }
    expanded
}

/// Outcome of recording a team member's priority pass in a shared-turn team game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamPriorityStatus {
    /// Other living teammates still need to pass before this team passes priority.
    WaitingForTeammate,
    /// Every member of the current team has passed; priority moves to `next_team`.
    TeamPassed { next_team: TeamId },
    /// Every team in the round has passed consecutively; resolve stack top or end step.
    AllTeamsPassed,
}

/// Shared-turn, simultaneous combat, and team-priority bookkeeping for Two-Headed Giant (CR 810).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedTeamTurnState {
    turn_order: Vec<TeamId>,
    teams: BTreeMap<TeamId, Vec<SeatId>>,
    seat_to_team: BTreeMap<SeatId, TeamId>,
    active_team: TeamId,
    priority_order: Vec<TeamId>,
    priority_team_index: usize,
    current_team_passes: BTreeSet<SeatId>,
    consecutive_team_passes: usize,
}

impl SharedTeamTurnState {
    /// Construct validated shared-team turn state from seating order and team assignments.
    ///
    /// # Errors
    /// Returns [`VariantError::InvalidTeamConfiguration`] if fewer than 2 teams exist,
    /// any seat is unassigned, or `active_team` is not present.
    pub fn new(
        seats: &[SeatId],
        seat_to_team: BTreeMap<SeatId, TeamId>,
        active_team: TeamId,
    ) -> Result<Self, VariantError> {
        let mut turn_order = Vec::new();
        let mut teams: BTreeMap<TeamId, Vec<SeatId>> = BTreeMap::new();
        for &seat in seats {
            let Some(&team) = seat_to_team.get(&seat) else {
                return Err(VariantError::InvalidTeamConfiguration);
            };
            if !teams.contains_key(&team) {
                turn_order.push(team);
            }
            teams.entry(team).or_default().push(seat);
        }
        if turn_order.len() < 2 || !teams.contains_key(&active_team) {
            return Err(VariantError::InvalidTeamConfiguration);
        }
        let mut state = Self {
            turn_order,
            teams,
            seat_to_team,
            active_team,
            priority_order: Vec::new(),
            priority_team_index: 0,
            current_team_passes: BTreeSet::new(),
            consecutive_team_passes: 0,
        };
        state.reset_priority_round(active_team);
        Ok(state)
    }

    /// Derive a live view of shared-team turn & priority state directly from authoritative
    /// `StackWindow` state so callers never observe stale priority-team snapshots.
    pub(crate) fn from_live_window(
        seats: &[SeatId],
        seat_to_team: BTreeMap<SeatId, TeamId>,
        active_team: TeamId,
        priority_team: Option<TeamId>,
        current_team_passes: BTreeSet<SeatId>,
        consecutive_team_passes: usize,
    ) -> Result<Self, VariantError> {
        let mut state = Self::new(seats, seat_to_team, active_team)?;
        if let Some(p_team) = priority_team {
            if let Some(idx) = state.priority_order.iter().position(|&t| t == p_team) {
                state.priority_team_index = idx;
                state.consecutive_team_passes =
                    consecutive_team_passes.min(state.priority_order.len());
            }
            state.current_team_passes = current_team_passes;
        } else {
            state.priority_order.clear();
            state.priority_team_index = 0;
            state.current_team_passes.clear();
            state.consecutive_team_passes = 0;
        }
        Ok(state)
    }

    /// Currently active team taking a shared turn.
    #[must_use]
    pub const fn active_team(&self) -> TeamId {
        self.active_team
    }

    /// Team that currently holds priority.
    #[must_use]
    pub fn priority_team(&self) -> Option<TeamId> {
        self.priority_order.get(self.priority_team_index).copied()
    }

    /// Ordered members belonging to `team`.
    #[must_use]
    pub fn team_members(&self, team: TeamId) -> &[SeatId] {
        self.teams.get(&team).map_or(&[], Vec::as_slice)
    }

    /// Team membership for a specific seat.
    #[must_use]
    pub fn team_of(&self, seat: SeatId) -> Option<TeamId> {
        self.seat_to_team.get(&seat).copied()
    }

    /// Advance to the next team in circular turn order and reset team priority.
    pub fn advance_team_turn(&mut self) -> TeamId {
        let idx = self
            .turn_order
            .iter()
            .position(|&team| team == self.active_team)
            .unwrap_or(0);
        let next = self.turn_order[(idx + 1) % self.turn_order.len()];
        self.active_team = next;
        self.reset_priority_round(next);
        next
    }

    /// All seats on the active team that may declare attackers simultaneously (CR 810.7a).
    #[must_use]
    pub fn simultaneous_attackers(&self) -> &[SeatId] {
        self.team_members(self.active_team)
    }

    /// All seats on defending teams that may declare blockers against the active team (CR 810.7b).
    #[must_use]
    pub fn simultaneous_defenders(&self) -> Vec<SeatId> {
        self.turn_order
            .iter()
            .filter(|&&team| team != self.active_team)
            .flat_map(|team| self.team_members(*team).iter().copied())
            .collect()
    }

    /// Reset priority round starting with `starting_team` in APNAP team order.
    pub fn reset_priority_round(&mut self, starting_team: TeamId) {
        let start = self
            .turn_order
            .iter()
            .position(|&team| team == starting_team)
            .unwrap_or(0);
        self.priority_order = self
            .turn_order
            .iter()
            .cycle()
            .skip(start)
            .take(self.turn_order.len())
            .copied()
            .collect();
        self.priority_team_index = 0;
        self.current_team_passes.clear();
        self.consecutive_team_passes = 0;
    }

    /// Record a priority pass from one seat on the current priority team.
    ///
    /// # Errors
    /// Returns [`VariantError::UnknownSeat`] if the seat is not registered, or
    /// [`VariantError::WrongPriorityTeam`] if the seat's team does not hold priority.
    pub fn record_member_pass(&mut self, seat: SeatId) -> Result<TeamPriorityStatus, VariantError> {
        let team = self.team_of(seat).ok_or(VariantError::UnknownSeat)?;
        let current = self
            .priority_team()
            .ok_or(VariantError::WrongPriorityTeam)?;
        if team != current {
            return Err(VariantError::WrongPriorityTeam);
        }
        self.current_team_passes.insert(seat);
        let members = self.team_members(current);
        if members
            .iter()
            .all(|member| self.current_team_passes.contains(member))
        {
            self.current_team_passes.clear();
            self.consecutive_team_passes += 1;
            if self.consecutive_team_passes >= self.priority_order.len() {
                return Ok(TeamPriorityStatus::AllTeamsPassed);
            }
            self.priority_team_index = (self.priority_team_index + 1) % self.priority_order.len();
            let next_team = self.priority_order[self.priority_team_index];
            Ok(TeamPriorityStatus::TeamPassed { next_team })
        } else {
            Ok(TeamPriorityStatus::WaitingForTeammate)
        }
    }
}

/// Deterministic 6-sided planar die face (CR 901.9): 1 Planeswalk, 1 Chaos, 4 Blank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanarDieOutcome {
    /// Blank face (4 of 6 faces): nothing happens.
    Blank,
    /// Chaos symbol (1 of 6 faces): triggers the active plane's chaos ability.
    Chaos,
    /// Planeswalker symbol (1 of 6 faces): planeswalk to the next card in the planar deck.
    Planeswalk,
}

impl PlanarDieOutcome {
    /// Map a deterministic entropy word to a fair 6-sided planar die outcome.
    #[must_use]
    pub const fn from_entropy(word: u64) -> Self {
        match word % 6 {
            0 => Self::Planeswalk,
            1 => Self::Chaos,
            _ => Self::Blank,
        }
    }
}

/// A Plane or Phenomenon card inside the Planechase planar deck.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaneCard {
    /// Native object identity used to match planar triggers on this plane.
    pub object_id: ObjectId,
    /// Human-readable plane or phenomenon name.
    pub name: String,
    /// Whether this card is a Phenomenon rather than an ordinary Plane (CR 704.6e / 901.11).
    pub is_phenomenon: bool,
}

/// Result of rolling the planar die once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanarRollResolution {
    /// Outcome rolled on the planar die.
    pub outcome: PlanarDieOutcome,
    /// Generic mana cost required for this roll (0 for first roll of turn, +1 per additional roll).
    pub generic_mana_cost: u32,
    /// Rules occurrences emitted by this roll (chaos or planeswalk-away + planeswalk-to/encounter).
    pub occurrences: Vec<RulesOccurrence>,
}

/// Engine-owned Planechase state (CR 901).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanechaseState {
    planar_deck: VecDeque<PlaneCard>,
    active_planes: Vec<PlaneCard>,
    departed: Vec<PlaneCard>,
    rolls_this_turn: u32,
    special_rolls_this_turn: u32,
    last_roll: Option<PlanarDieOutcome>,
}

impl PlanechaseState {
    /// Initialize Planechase from an ordered planar deck, turning the top card face up.
    ///
    /// # Errors
    /// Returns [`VariantError::EmptyPlanarDeck`] if `planar_deck` is empty.
    pub fn new(planar_deck: Vec<PlaneCard>) -> Result<Self, VariantError> {
        let mut deck: VecDeque<PlaneCard> = planar_deck.into();
        let active_plane = deck.pop_front().ok_or(VariantError::EmptyPlanarDeck)?;
        Ok(Self {
            planar_deck: deck,
            active_planes: vec![active_plane],
            departed: Vec::new(),
            rolls_this_turn: 0,
            special_rolls_this_turn: 0,
            last_roll: None,
        })
    }

    pub(crate) fn encounter_complete(&self) -> bool {
        self.active_plane().is_some_and(|card| card.is_phenomenon)
            && self.planar_deck.iter().any(|card| !card.is_phenomenon)
    }

    /// Primary currently face-up plane or phenomenon.
    #[must_use]
    pub fn active_plane(&self) -> Option<&PlaneCard> {
        self.active_planes.first()
    }

    /// All currently face-up planes/phenomena (multiple planes may be active simultaneously via
    /// effects such as Spatial Merging or Norn's Seedcore, CR 901.10).
    #[must_use]
    pub fn active_planes(&self) -> &[PlaneCard] {
        &self.active_planes
    }

    /// True if `object_id` is currently a face-up active plane or phenomenon.
    #[must_use]
    pub fn is_active_plane(&self, object_id: ObjectId) -> bool {
        self.active_planes.iter().any(|p| p.object_id == object_id)
    }

    /// Public departures in play order. This never exposes the hidden deck order.
    #[must_use]
    pub fn departed_planes(&self) -> &[PlaneCard] {
        &self.departed
    }

    fn retire_plane(&mut self, card: PlaneCard) {
        self.departed.push(card.clone());
        self.planar_deck.push_back(card);
    }

    fn activate_plane(&mut self, card: PlaneCard) {
        self.departed.retain(|old| old.object_id != card.object_id);
        self.active_planes.push(card);
    }

    /// Remaining cards in the planar deck from top to bottom.
    #[must_use]
    pub fn planar_deck(&self) -> &VecDeque<PlaneCard> {
        &self.planar_deck
    }

    /// Number of planar die rolls already taken this turn.
    #[must_use]
    pub const fn rolls_this_turn(&self) -> u32 {
        self.rolls_this_turn
    }

    #[must_use]
    pub const fn last_roll(&self) -> Option<PlanarDieOutcome> {
        self.last_roll
    }

    /// Generic mana cost of the next planar die roll this turn (CR 901.9a).
    #[must_use]
    pub const fn next_roll_generic_cost(&self) -> u32 {
        self.special_rolls_this_turn
    }

    /// Reset per-turn planar die roll count at the start of a new turn.
    pub fn begin_new_turn(&mut self) {
        self.rolls_this_turn = 0;
        self.special_rolls_this_turn = 0;
        self.last_roll = None;
    }

    /// Record a planar die roll without resolving the outcome yet (used when a planeswalk
    /// replacement effect suspends for a player choice before completing the planeswalk).
    pub fn record_planar_die_roll(&mut self) {
        self.rolls_this_turn = self.rolls_this_turn.saturating_add(1);
    }

    /// Look at the top `look` cards of the planar deck and move the card at `bottom_index`
    /// (within `0..look.min(planar_deck.len())`) to the bottom of the planar deck, leaving
    /// the remaining looked-at cards on top in order (CR 901.9 / 614.1a).
    ///
    /// # Errors
    /// Returns [`VariantError::EmptyPlanarDeck`] if the planar deck has no cards.
    pub fn reorder_top_put_bottom(
        &mut self,
        look: usize,
        bottom_index: usize,
    ) -> Result<(), VariantError> {
        let len = self.planar_deck.len();
        if len == 0 {
            return Err(VariantError::EmptyPlanarDeck);
        }
        let clamped_look = look.min(len);
        if clamped_look <= 1 {
            return Ok(());
        }
        let idx = bottom_index.min(clamped_look - 1);
        if let Some(card) = self.planar_deck.remove(idx) {
            self.planar_deck.push_back(card);
        }
        Ok(())
    }

    /// Move the top card of the planar deck to the bottom of the planar deck, if non-empty.
    pub fn put_top_on_bottom(&mut self) {
        if let Some(card) = self.planar_deck.pop_front() {
            self.planar_deck.push_back(card);
        }
    }

    /// Inspect up to `count` cards from the top of the planar deck without moving them.
    #[must_use]
    pub fn peek_top(&self, count: usize) -> Vec<PlaneCard> {
        self.planar_deck.iter().take(count).cloned().collect()
    }

    /// Consume `revealed_count` cards from the top of the planar deck and place them on the
    /// bottom in the exact index order given by `bottom_order` (appending any unmentioned indices
    /// in original order).
    pub fn put_revealed_bottom_ordered(&mut self, revealed_count: usize, bottom_order: &[usize]) {
        let take = revealed_count.min(self.planar_deck.len());
        let mut revealed: Vec<Option<PlaneCard>> = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(card) = self.planar_deck.pop_front() {
                revealed.push(Some(card));
            }
        }
        for &idx in bottom_order {
            if let Some(slot) = revealed.get_mut(idx)
                && let Some(card) = slot.take()
            {
                self.planar_deck.push_back(card);
            }
        }
        for card in revealed.into_iter().flatten() {
            self.planar_deck.push_back(card);
        }
    }

    /// Reveal up to `count` cards from the top of the planar deck, move them to the bottom
    /// in order, and return the revealed cards.
    pub fn reveal_top_and_put_bottom(&mut self, count: usize) -> Vec<PlaneCard> {
        let take = count.min(self.planar_deck.len());
        let mut revealed = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(card) = self.planar_deck.pop_front() {
                revealed.push(card);
            }
        }
        for card in &revealed {
            self.planar_deck.push_back(card.clone());
        }
        revealed
    }

    /// Inspect cards from the top of the planar deck until `plane_count` non-phenomenon
    /// plane cards are seen (or the deck is exhausted). Returns `(revealed_cards, plane_indices)`.
    #[must_use]
    pub fn peek_until_planes(&self, plane_count: usize) -> (Vec<PlaneCard>, Vec<usize>) {
        let mut revealed = Vec::new();
        let mut plane_indices = Vec::new();
        if plane_count == 0 {
            return (revealed, plane_indices);
        }
        for (idx, card) in self.planar_deck.iter().enumerate() {
            revealed.push(card.clone());
            if !card.is_phenomenon {
                plane_indices.push(idx);
                if plane_indices.len() >= plane_count {
                    break;
                }
            }
        }
        (revealed, plane_indices)
    }

    /// Consume `revealed_count` cards from the top of the planar deck, place the card at
    /// `chosen_revealed_index` (if any) back on top, and place the remaining revealed cards
    /// on the bottom (optionally reversed/rotated by `seed` when random ordering is requested).
    pub fn apply_reveal_choose_top_rest_bottom(
        &mut self,
        revealed_count: usize,
        chosen_revealed_index: Option<usize>,
        random_seed: Option<u64>,
    ) {
        let take = revealed_count.min(self.planar_deck.len());
        let mut revealed = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(card) = self.planar_deck.pop_front() {
                revealed.push(card);
            }
        }
        let chosen = chosen_revealed_index
            .filter(|&i| i < revealed.len())
            .map(|i| revealed.remove(i));
        if let Some(mut state) = random_seed
            && revealed.len() > 1
        {
            for i in (1..revealed.len()).rev() {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let j = (state as usize) % (i + 1);
                revealed.swap(i, j);
            }
        }
        if let Some(top) = chosen {
            self.planar_deck.push_front(top);
        }
        for card in revealed {
            self.planar_deck.push_back(card);
        }
    }

    /// Perform a planeswalk transition: move the active plane to the bottom and reveal the next.
    ///
    /// # Errors
    /// Returns [`VariantError::NoActivePlane`] if no plane is currently active, or
    /// [`VariantError::EmptyPlanarDeck`] if no replacement plane exists.
    pub fn planeswalk(&mut self, actor: SeatId) -> Result<Vec<RulesOccurrence>, VariantError> {
        if self.active_planes.is_empty() {
            return Err(VariantError::NoActivePlane);
        }
        let departed: Vec<PlaneCard> = std::mem::take(&mut self.active_planes);
        let mut occurrences = Vec::with_capacity(departed.len() + 1);
        for previous in departed {
            occurrences.push(RulesOccurrence::PlanarEvent {
                event: PlanarTriggerEvent::PlaneswalkAwayFromSelf,
                plane: previous.object_id,
                player: actor,
            });
            self.retire_plane(previous);
        }
        let next = self
            .planar_deck
            .pop_front()
            .ok_or(VariantError::EmptyPlanarDeck)?;
        let enter_event = if next.is_phenomenon {
            PlanarTriggerEvent::EncounterPhenomenon
        } else {
            PlanarTriggerEvent::PlaneswalkToSelf
        };
        occurrences.push(RulesOccurrence::PlanarEvent {
            event: enter_event,
            plane: next.object_id,
            player: actor,
        });
        self.activate_plane(next);
        Ok(occurrences)
    }

    /// Reveal cards from the top of the planar deck until `plane_count` non-phenomenon plane cards
    /// are revealed (or the planar deck is exhausted), planeswalk to all of them (keeping existing
    /// active planes if `keep_current_planes` is true, otherwise planeswalking away from them), and
    /// put all other revealed cards on the bottom of the planar deck (Norn's Seedcore, Spatial
    /// Merging, CR 901.10).
    ///
    /// # Errors
    /// Returns [`VariantError::NoActivePlane`] if `keep_current_planes` is false and no plane is
    /// currently active.
    pub fn planeswalk_reveal_until(
        &mut self,
        actor: SeatId,
        plane_count: usize,
        keep_current_planes: bool,
    ) -> Result<Vec<RulesOccurrence>, VariantError> {
        if !keep_current_planes && self.active_planes.is_empty() {
            return Err(VariantError::NoActivePlane);
        }
        let mut matched: Vec<PlaneCard> = Vec::with_capacity(plane_count);
        let mut other_revealed: Vec<PlaneCard> = Vec::new();
        while matched.len() < plane_count {
            let Some(card) = self.planar_deck.pop_front() else {
                break;
            };
            if card.is_phenomenon {
                other_revealed.push(card);
            } else {
                matched.push(card);
            }
        }
        let mut occurrences = Vec::new();
        if !keep_current_planes && matched.is_empty() {
            for rest in other_revealed {
                self.planar_deck.push_back(rest);
            }
            return Ok(occurrences);
        }
        if !keep_current_planes {
            let departed: Vec<PlaneCard> = std::mem::take(&mut self.active_planes);
            for previous in departed {
                occurrences.push(RulesOccurrence::PlanarEvent {
                    event: PlanarTriggerEvent::PlaneswalkAwayFromSelf,
                    plane: previous.object_id,
                    player: actor,
                });
                self.retire_plane(previous);
            }
        }
        for dest in matched {
            occurrences.push(RulesOccurrence::PlanarEvent {
                event: PlanarTriggerEvent::PlaneswalkToSelf,
                plane: dest.object_id,
                player: actor,
            });
            self.activate_plane(dest);
        }
        for rest in other_revealed {
            self.planar_deck.push_back(rest);
        }
        Ok(occurrences)
    }

    /// Planeswalk directly to a specific named plane in the planar deck (e.g. `Seek Bolas's Counsel`:
    /// "Planeswalk to Pools of Becoming."). If the named plane is already active or not present in
    /// the planar deck, returns an empty occurrence list without altering active planes.
    pub fn planeswalk_to_named(&mut self, actor: SeatId, plane_name: &str) -> Vec<RulesOccurrence> {
        let Some(pos) = self
            .planar_deck
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(plane_name))
        else {
            return Vec::new();
        };
        let Some(dest) = self.planar_deck.remove(pos) else {
            return Vec::new();
        };
        let mut occurrences = Vec::new();
        let departed: Vec<PlaneCard> = std::mem::take(&mut self.active_planes);
        for previous in departed {
            occurrences.push(RulesOccurrence::PlanarEvent {
                event: PlanarTriggerEvent::PlaneswalkAwayFromSelf,
                plane: previous.object_id,
                player: actor,
            });
            self.retire_plane(previous);
        }
        occurrences.push(RulesOccurrence::PlanarEvent {
            event: PlanarTriggerEvent::PlaneswalkToSelf,
            plane: dest.object_id,
            player: actor,
        });
        self.activate_plane(dest);
        occurrences
    }

    /// Roll the planar die using deterministic entropy and apply the resulting transition.
    ///
    /// # Errors
    /// Returns [`VariantError::NoActivePlane`] if no plane is active.
    pub fn roll_planar_die(
        &mut self,
        roller: SeatId,
        entropy_word: u64,
    ) -> Result<PlanarRollResolution, VariantError> {
        self.roll_planar_die_with_blank_as_chaos(roller, entropy_word, false)
    }

    /// Roll the planar die, treating blank outcomes as `{CHAOS}` when `blank_is_chaos` is true
    /// (Planechase: Chaotic Aether).
    ///
    /// # Errors
    /// Returns [`VariantError::NoActivePlane`] if no plane is active.
    pub fn roll_planar_die_with_blank_as_chaos(
        &mut self,
        roller: SeatId,
        entropy_word: u64,
        blank_is_chaos: bool,
    ) -> Result<PlanarRollResolution, VariantError> {
        self.roll_planar_die_with_overrides(roller, entropy_word, blank_is_chaos, false)
    }

    /// Roll the planar die with optional outcome overrides:
    /// - `blank_is_chaos`: blank outcomes become `{CHAOS}` (Chaotic Aether).
    /// - `planeswalk_is_chaos`: planeswalk outcomes become `{CHAOS}` instead (Fixed Point in Time).
    ///
    /// # Errors
    /// Returns [`VariantError::NoActivePlane`] if no plane is active.
    pub fn roll_planar_die_with_overrides(
        &mut self,
        roller: SeatId,
        entropy_word: u64,
        blank_is_chaos: bool,
        planeswalk_is_chaos: bool,
    ) -> Result<PlanarRollResolution, VariantError> {
        let resolution =
            self.roll_from_effect(roller, entropy_word, blank_is_chaos, planeswalk_is_chaos)?;
        self.special_rolls_this_turn = self.special_rolls_this_turn.saturating_add(1);
        Ok(resolution)
    }

    /// Card effects roll without increasing the cost of the next special action.
    pub(crate) fn roll_from_effect(
        &mut self,
        roller: SeatId,
        entropy_word: u64,
        blank_is_chaos: bool,
        planeswalk_is_chaos: bool,
    ) -> Result<PlanarRollResolution, VariantError> {
        if self.active_planes.is_empty() {
            return Err(VariantError::NoActivePlane);
        }
        let active_ids: Vec<ObjectId> = self.active_planes.iter().map(|p| p.object_id).collect();
        let generic_mana_cost = self.next_roll_generic_cost();
        self.rolls_this_turn = self.rolls_this_turn.saturating_add(1);
        let raw_outcome = PlanarDieOutcome::from_entropy(entropy_word);
        let outcome = match raw_outcome {
            PlanarDieOutcome::Blank if blank_is_chaos => PlanarDieOutcome::Chaos,
            PlanarDieOutcome::Planeswalk if planeswalk_is_chaos => PlanarDieOutcome::Chaos,
            other => other,
        };
        self.last_roll = Some(outcome);
        let mut occurrences = vec![RulesOccurrence::PlanarDieRolled {
            player: roller,
            outcome,
        }];
        match outcome {
            PlanarDieOutcome::Blank => {}
            PlanarDieOutcome::Chaos => {
                for active_id in active_ids {
                    occurrences.push(RulesOccurrence::PlanarEvent {
                        event: PlanarTriggerEvent::ChaosEnsues,
                        plane: active_id,
                        player: roller,
                    });
                }
            }
            PlanarDieOutcome::Planeswalk => occurrences.extend(self.planeswalk(roller)?),
        }
        Ok(PlanarRollResolution {
            outcome,
            generic_mana_cost,
            occurrences,
        })
    }
}

/// A Scheme card in an Archenemy's scheme deck (CR 904).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemeCard {
    /// Native object identity used to match `TriggerEvent::SchemeSetInMotion`.
    pub object_id: ObjectId,
    /// Human-readable scheme name.
    pub name: String,
    /// Ongoing schemes remain face up in the command zone until abandoned (CR 904.9).
    pub ongoing: bool,
}

/// Engine-owned Archenemy (1v3) state (CR 904).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchenemyState {
    archenemy: SeatId,
    allies: Vec<SeatId>,
    scheme_deck: VecDeque<SchemeCard>,
    ongoing_schemes: Vec<SchemeCard>,
    revealed: Vec<SchemeCard>,
    departed: Vec<SchemeCard>,
    shared_life: bool,
}

impl ArchenemyState {
    /// Initialize Archenemy state with an archenemy seat, ally seats, and ordered scheme deck.
    ///
    /// # Errors
    /// Returns [`VariantError::InvalidTeamConfiguration`] if `allies` is empty or contains
    /// `archenemy`, or [`VariantError::EmptySchemeDeck`] if `scheme_deck` is empty.
    pub fn new(
        archenemy: SeatId,
        allies: Vec<SeatId>,
        scheme_deck: Vec<SchemeCard>,
    ) -> Result<Self, VariantError> {
        let unique_allies: BTreeSet<SeatId> = allies.iter().copied().collect();
        if allies.is_empty()
            || unique_allies.len() != allies.len()
            || unique_allies.contains(&archenemy)
        {
            return Err(VariantError::InvalidTeamConfiguration);
        }
        if scheme_deck.is_empty() {
            return Err(VariantError::EmptySchemeDeck);
        }
        Ok(Self {
            archenemy,
            allies,
            scheme_deck: scheme_deck.into(),
            ongoing_schemes: Vec::new(),
            shared_life: false,
            revealed: Vec::new(),
            departed: Vec::new(),
        })
    }

    /// Commander Archenemy pools the allies' life. Classic Archenemy does not.
    pub fn set_shared_life(&mut self, shared: bool) {
        self.shared_life = shared;
    }

    #[must_use]
    pub const fn shared_life(&self) -> bool {
        self.shared_life
    }

    /// CR 904.10 waits for every scheme trigger, including other schemes
    /// revealed in the same main phase, before returning cards to the bottom.
    pub(crate) fn finish_reveal(&mut self) {
        for card in self.revealed.drain(..) {
            if !card.ongoing {
                self.scheme_deck.push_back(card.clone());
                self.departed.push(card);
            }
        }
    }

    /// The Archenemy seat.
    #[must_use]
    pub const fn archenemy(&self) -> SeatId {
        self.archenemy
    }

    /// Ordered ally seats opposing the Archenemy.
    #[must_use]
    pub fn allies(&self) -> &[SeatId] {
        &self.allies
    }

    /// Remaining scheme cards in the scheme deck, top to bottom.
    #[must_use]
    pub fn scheme_deck(&self) -> &VecDeque<SchemeCard> {
        &self.scheme_deck
    }

    /// Face-up ongoing schemes currently in the command zone.
    #[must_use]
    pub fn ongoing_schemes(&self) -> &[SchemeCard] {
        &self.ongoing_schemes
    }

    /// Most recently set-in-motion scheme, if any.
    #[must_use]
    pub fn last_set_in_motion(&self) -> Option<&SchemeCard> {
        self.revealed.last()
    }

    /// Public schemes that have cycled out of the display, oldest first.
    #[must_use]
    pub fn departed(&self) -> &[SchemeCard] {
        &self.departed
    }

    /// Only the current reveal and live ongoing schemes can be inspected.
    #[must_use]
    pub fn is_face_up(&self, id: ObjectId) -> bool {
        self.revealed
            .iter()
            .chain(&self.ongoing_schemes)
            .any(|card| card.object_id == id)
    }

    /// Set the top scheme of the scheme deck in motion (CR 701.24 / 904.8).
    ///
    /// Ongoing schemes move to `ongoing_schemes`; non-ongoing schemes return to the bottom
    /// of `scheme_deck`. Emits [`RulesOccurrence::SchemeSetInMotion`].
    ///
    /// # Errors
    /// Returns [`VariantError::EmptySchemeDeck`] if the scheme deck is empty.
    pub fn set_top_scheme_in_motion(
        &mut self,
    ) -> Result<(SchemeCard, RulesOccurrence), VariantError> {
        let scheme = self
            .scheme_deck
            .pop_front()
            .ok_or(VariantError::EmptySchemeDeck)?;
        if scheme.ongoing {
            self.ongoing_schemes.push(scheme.clone());
        }
        self.departed
            .retain(|card| card.object_id != scheme.object_id);
        self.revealed.push(scheme.clone());
        let occurrence = RulesOccurrence::SchemeSetInMotion {
            scheme: scheme.object_id,
            archenemy: self.archenemy,
        };
        Ok((scheme, occurrence))
    }

    /// Abandon an active ongoing scheme, putting it on the bottom of the scheme deck (CR 701.25).
    ///
    /// # Errors
    /// Returns [`VariantError::UnknownOngoingScheme`] if `scheme_id` is not in `ongoing_schemes`.
    pub fn abandon_ongoing_scheme(
        &mut self,
        scheme_id: ObjectId,
    ) -> Result<SchemeCard, VariantError> {
        let pos = self
            .ongoing_schemes
            .iter()
            .position(|scheme| scheme.object_id == scheme_id)
            .ok_or(VariantError::UnknownOngoingScheme)?;
        let scheme = self.ongoing_schemes.remove(pos);
        self.revealed.retain(|card| card.object_id != scheme_id);
        self.departed.push(scheme.clone());
        self.scheme_deck.push_back(scheme.clone());
        Ok(scheme)
    }
}

/// Reserved identity of the rules-granted deploy ability (CR 804.2).
pub const DEPLOY_CREATURE: crate::activated::ActivatedAbilityId =
    crate::activated::ActivatedAbilityId(u64::MAX - 804);

/// Grant deployment to current creatures, including tokens and animated lands.
/// The normal activation machinery owns payment, summoning sickness, priority,
/// target validation, the stack and the resulting layer-two control effect.
pub(crate) fn grant_deployment(creature: &mut crate::characteristics::ObjectCharacteristics) {
    use crate::{
        activated::{ActivatedAbility, ActivationRestriction, SourceCost},
        characteristics::ResolvedDuration,
        mana::ManaCost,
        program::{
            AffectedPlayers, BodyTarget, ExecutableBody, Instruction, MultiTargetSpec,
            PlayerTargetFilter, SingleTargetKind, TargetSlotSpec,
        },
        toolbox::{
            BindingId, ControlOp, MutateObjectSpec, ObjectMutation, ObjectQuery, PlayerSelector,
        },
    };
    let recipient = BindingId(1);
    let target = BodyTarget::multi(MultiTargetSpec::new(vec![TargetSlotSpec::single(
        SingleTargetKind::PlayerFiltered(PlayerTargetFilter::DeploymentTeammate),
        recipient,
    )]));
    let transfer = Instruction::MutateObject(Box::new(MutateObjectSpec::all(
        ObjectQuery::Source,
        ObjectMutation::Control(ControlOp::Gain {
            controller: PlayerSelector::Group(AffectedPlayers::BoundSlot(recipient)),
            duration: ResolvedDuration::NoStatedDuration,
        }),
    )));
    creature.abilities.activated.push(DEPLOY_CREATURE);
    creature.printed_text.activated.push(ActivatedAbility {
        id: DEPLOY_CREATURE,
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::Tap,
        body: ExecutableBody::new(target, vec![transfer]),
    });
    creature
        .printed_text
        .activation_tables
        .restrictions
        .insert(DEPLOY_CREATURE, ActivationRestriction::Sorcery);
}

/// Role of a seat in an Emperor (3v3) game (CR 809).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmperorRole {
    /// Team leader seated between their two Lieutenants.
    Emperor,
    /// Flank seat adjacent to their Emperor and one opposing Lieutenant.
    Lieutenant,
}

/// One 3-player Emperor team consisting of an Emperor flanked by two Lieutenants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmperorTeam {
    /// Team identifier (`TeamId(0)` or `TeamId(1)`).
    pub team_id: TeamId,
    /// Center Emperor seat.
    pub emperor: SeatId,
    /// Left and right flanking Lieutenant seats.
    pub lieutenants: [SeatId; 2],
}

/// Terminal outcome evaluation for an Emperor (3v3) game (CR 809.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmperorOutcome {
    /// One Emperor was eliminated; their entire team loses immediately and the other team wins.
    TeamWins {
        winning_team: TeamId,
        losing_team: TeamId,
    },
    /// Both Emperors were eliminated simultaneously.
    Draw,
}

/// Engine-owned Emperor (3v3) state (CR 809).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmperorState {
    teams: [EmperorTeam; 2],
}

impl EmperorState {
    /// Construct an Emperor (3v3) table from 6 distinct seats in circular seating order:
    /// `[team0_left_lt, team0_emperor, team0_right_lt, team1_left_lt, team1_emperor, team1_right_lt]`.
    ///
    /// # Errors
    /// Returns [`VariantError::InvalidSeatCount`] if `seats.len() != 6` or seats are not distinct.
    pub fn new(seats: &[SeatId]) -> Result<Self, VariantError> {
        let unique: BTreeSet<SeatId> = seats.iter().copied().collect();
        if seats.len() != 6 || unique.len() != 6 {
            return Err(VariantError::InvalidSeatCount);
        }
        Ok(Self {
            teams: [
                EmperorTeam {
                    team_id: TeamId(0),
                    emperor: seats[1],
                    lieutenants: [seats[0], seats[2]],
                },
                EmperorTeam {
                    team_id: TeamId(1),
                    emperor: seats[4],
                    lieutenants: [seats[3], seats[5]],
                },
            ],
        })
    }

    /// Preserve seat order within each team and center the host's chosen emperor.
    /// Without a designation, the middle player leads.
    ///
    /// # Errors
    /// Reject unbalanced teams, foreign seats and duplicate designations.
    pub fn from_lineup(
        seats: &[SeatId],
        teams: &BTreeMap<SeatId, TeamId>,
        designated: &[SeatId],
    ) -> Result<Self, VariantError> {
        if seats.len() != 6
            || teams.len() != seats.len()
            || designated.iter().any(|id| !seats.contains(id))
        {
            return Err(VariantError::InvalidSeatCount);
        }
        let mut order = Vec::with_capacity(6);
        for team in [TeamId(0), TeamId(1)] {
            let mut members: Vec<_> = seats
                .iter()
                .copied()
                .filter(|s| teams.get(s) == Some(&team))
                .collect();
            let mut choices = designated.iter().filter(|id| members.contains(id));
            let chosen = choices.next().copied();
            if members.len() != 3 || choices.next().is_some() {
                return Err(VariantError::InvalidSeatCount);
            }
            if let Some(id) = chosen {
                members.retain(|s| *s != id);
                members.insert(1, id);
            }
            order.extend(members);
        }
        Self::new(&order)
    }

    /// Circular seating order, beginning with team A's first general.
    #[must_use]
    pub fn play_order(&self) -> Vec<SeatId> {
        self.teams
            .iter()
            .flat_map(|team| [team.lieutenants[0], team.emperor, team.lieutenants[1]])
            .collect()
    }

    /// Both 3-player Emperor teams.
    #[must_use]
    pub const fn teams(&self) -> &[EmperorTeam; 2] {
        &self.teams
    }

    /// Build the canonical `SeatId -> TeamId` map for this Emperor table.
    #[must_use]
    pub fn seat_teams(&self) -> BTreeMap<SeatId, TeamId> {
        let mut map = BTreeMap::new();
        for team in &self.teams {
            map.insert(team.emperor, team.team_id);
            map.insert(team.lieutenants[0], team.team_id);
            map.insert(team.lieutenants[1], team.team_id);
        }
        map
    }

    /// Look up a seat's team and Emperor/Lieutenant role.
    #[must_use]
    pub fn role_of(&self, seat: SeatId) -> Option<(TeamId, EmperorRole)> {
        for team in &self.teams {
            if team.emperor == seat {
                return Some((team.team_id, EmperorRole::Emperor));
            }
            if team.lieutenants.contains(&seat) {
                return Some((team.team_id, EmperorRole::Lieutenant));
            }
        }
        None
    }

    /// CR 809.3a. Generals have range one and emperors have range two.
    #[must_use]
    pub fn influence(&self, seat: SeatId) -> u8 {
        if self.teams.iter().any(|team| team.emperor == seat) {
            2
        } else {
            1
        }
    }

    /// Check whether `from` may deploy a creature to `to` (CR 804.2).
    ///
    /// Legal iff `from != to`, both belong to the same team, and their circular seat distance
    /// among active `participants` is exactly `1`.
    #[must_use]
    pub fn can_deploy_creature(&self, participants: &[SeatId], from: SeatId, to: SeatId) -> bool {
        if from == to {
            return false;
        }
        let (Some((from_team, _)), Some((to_team, _))) = (self.role_of(from), self.role_of(to))
        else {
            return false;
        };
        from_team == to_team && circular_seat_distance(participants, from, to) == Some(1)
    }

    /// Validate a creature-deployment pass between two seats.
    ///
    /// # Errors
    /// Returns [`VariantError::InvalidDeploymentTarget`] if `to` is not an adjacent teammate.
    pub fn validate_deploy_creature(
        &self,
        participants: &[SeatId],
        from: SeatId,
        to: SeatId,
    ) -> Result<(), VariantError> {
        if self.can_deploy_creature(participants, from, to) {
            Ok(())
        } else {
            Err(VariantError::InvalidDeploymentTarget)
        }
    }

    /// Evaluate Emperor win/loss conditions (CR 809.6).
    ///
    /// A team loses the game immediately when its Emperor loses the game.
    /// Losing a Lieutenant does not end the game.
    #[must_use]
    pub fn evaluate_outcome(&self, eliminated: &BTreeSet<SeatId>) -> Option<EmperorOutcome> {
        let team0_emperor_lost = eliminated.contains(&self.teams[0].emperor);
        let team1_emperor_lost = eliminated.contains(&self.teams[1].emperor);
        match (team0_emperor_lost, team1_emperor_lost) {
            (true, true) => Some(EmperorOutcome::Draw),
            (true, false) => Some(EmperorOutcome::TeamWins {
                winning_team: self.teams[1].team_id,
                losing_team: self.teams[0].team_id,
            }),
            (false, true) => Some(EmperorOutcome::TeamWins {
                winning_team: self.teams[0].team_id,
                losing_team: self.teams[1].team_id,
            }),
            (false, false) => None,
        }
    }
}

/// Hidden role in a Kingdoms (5–6p) multiplayer game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KingdomsRole {
    /// Revealed at game start with 50 starting life; wins with the Knight.
    King,
    /// Hidden ally of the King; wins with the King when Bandits, Assassin, and Usurper are eliminated.
    Knight,
    /// Hidden opponents (2 seats); win when the King is eliminated (unless Assassin is sole survivor).
    Bandit,
    /// Hidden solo role; wins as the last surviving player.
    Assassin,
    /// Optional 6th-player role; swaps roles with the King on dealing the killing blow to the King.
    Usurper,
}

/// Terminal outcome of a Kingdoms (5–6p) game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KingdomsOutcome {
    /// King and Knight win once all Bandits, Assassin, and Usurper are eliminated.
    KingAndKnightWin { king: SeatId, knight: SeatId },
    /// Bandits win when the King is eliminated (and Assassin is not the sole survivor).
    BanditsWin { bandits: Vec<SeatId> },
    /// Assassin wins as the last surviving player.
    AssassinWins { assassin: SeatId },
    /// All remaining players were eliminated simultaneously.
    Draw,
}

/// Engine-owned Kingdoms (5–6p) hidden-role assignment and victory evaluator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KingdomsState {
    roles: BTreeMap<SeatId, KingdomsRole>,
    revealed: BTreeSet<SeatId>,
    usurper_swapped: bool,
    // A lethal damage batch can be followed by more instructions before the
    // loss is checked. Never credit the last player to deal nonlethal damage.
    pub(crate) pending_usurper: Option<SeatId>,
}

impl KingdomsState {
    /// Deterministically assign Kingdoms roles from game entropy (5p or 6p).
    ///
    /// - 5 seats: King, Knight, Bandit ×2, Assassin.
    /// - 6 seats: King, Knight, Bandit ×2, Assassin, Usurper.
    ///
    /// The King is revealed immediately; all other roles remain hidden until elimination or swap.
    ///
    /// # Errors
    /// Returns [`VariantError::InvalidSeatCount`] if `seats.len()` is not 5 or 6, or seats repeat.
    pub fn assign_deterministic(seats: &[SeatId], entropy_seed: u64) -> Result<Self, VariantError> {
        let unique: BTreeSet<SeatId> = seats.iter().copied().collect();
        if !(5..=6).contains(&seats.len()) || unique.len() != seats.len() {
            return Err(VariantError::InvalidSeatCount);
        }
        let mut pool = vec![
            KingdomsRole::King,
            KingdomsRole::Knight,
            KingdomsRole::Bandit,
            KingdomsRole::Bandit,
            KingdomsRole::Assassin,
        ];
        if seats.len() == 6 {
            pool.push(KingdomsRole::Usurper);
        }
        // Deterministic SplitMix64 Fisher-Yates shuffle.
        let mut state = entropy_seed;
        for i in (1..pool.len()).rev() {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            let j = usize::try_from(z % u64::try_from(i + 1).unwrap_or(1)).unwrap_or(0);
            pool.swap(i, j);
        }
        let mut roles = BTreeMap::new();
        let mut revealed = BTreeSet::new();
        for (&seat, role) in seats.iter().zip(pool) {
            if role == KingdomsRole::King {
                revealed.insert(seat);
            }
            roles.insert(seat, role);
        }
        Ok(Self {
            roles,
            revealed,
            usurper_swapped: false,
            pending_usurper: None,
        })
    }

    /// Seat currently holding the King role.
    #[must_use]
    pub fn king_seat(&self) -> Option<SeatId> {
        self.roles
            .iter()
            .find_map(|(&seat, &role)| (role == KingdomsRole::King).then_some(seat))
    }

    /// Role assigned to `seat`.
    #[must_use]
    pub fn role_of(&self, seat: SeatId) -> Option<KingdomsRole> {
        self.roles.get(&seat).copied()
    }

    /// All role assignments in deterministic `SeatId` order.
    #[must_use]
    pub fn roles(&self) -> &BTreeMap<SeatId, KingdomsRole> {
        &self.roles
    }

    /// Whether `seat`'s role has been publicly revealed.
    #[must_use]
    pub fn is_revealed(&self, seat: SeatId) -> bool {
        self.revealed.contains(&seat)
    }

    /// A spectator has no private seat, even when following a player's camera.
    pub fn visible_role(
        &self,
        seat: SeatId,
        viewer: Option<SeatId>,
        concluded: bool,
    ) -> Option<KingdomsRole> {
        if concluded || viewer == Some(seat) || self.is_revealed(seat) {
            self.role_of(seat)
        } else {
            None
        }
    }

    pub(crate) fn reveal_departures(&mut self, departed: &BTreeSet<SeatId>) {
        self.revealed.extend(departed);
    }

    /// Whether the Usurper has already swapped roles with the King.
    #[must_use]
    pub const fn usurper_swapped(&self) -> bool {
        self.usurper_swapped
    }

    /// Starting life for `seat` (`50` for the King, `base_life` for all other roles).
    #[must_use]
    pub fn starting_life_for(&self, seat: SeatId, base_life: RulesInteger) -> RulesInteger {
        if self.role_of(seat) == Some(KingdomsRole::King) {
            RulesInteger::from(KINGDOMS_KING_STARTING_LIFE)
        } else {
            base_life
        }
    }

    /// Record an elimination event and evaluate whether the Kingdoms game ends.
    ///
    /// If the Usurper deals the killing blow to the King (and has not swapped yet), the Usurper
    /// and King swap roles, the new King is revealed, the old King is not eliminated, and the
    /// game continues (`Ok(None)`).
    ///
    /// # Errors
    /// Returns [`VariantError::UnknownSeat`] if `eliminated_seat` is not in the Kingdoms roster.
    pub fn record_elimination(
        &mut self,
        eliminated_seat: SeatId,
        killer: Option<SeatId>,
        all_eliminated: &mut BTreeSet<SeatId>,
    ) -> Result<Option<KingdomsOutcome>, VariantError> {
        let Some(victim_role) = self.role_of(eliminated_seat) else {
            return Err(VariantError::UnknownSeat);
        };
        if victim_role == KingdomsRole::King
            && !self.usurper_swapped
            && let Some(killer_seat) = killer
            && self.role_of(killer_seat) == Some(KingdomsRole::Usurper)
        {
            self.roles.insert(killer_seat, KingdomsRole::King);
            self.roles.insert(eliminated_seat, KingdomsRole::Usurper);
            self.revealed.insert(killer_seat);
            self.revealed.insert(eliminated_seat);
            self.usurper_swapped = true;
            all_eliminated.remove(&eliminated_seat);
            return Ok(None);
        }
        all_eliminated.insert(eliminated_seat);
        self.revealed.insert(eliminated_seat);
        Ok(self.evaluate_outcome(all_eliminated))
    }

    /// Evaluate the current Kingdoms victory condition against `eliminated` seats.
    #[must_use]
    pub fn evaluate_outcome(&self, eliminated: &BTreeSet<SeatId>) -> Option<KingdomsOutcome> {
        let survivors: Vec<SeatId> = self
            .roles
            .keys()
            .copied()
            .filter(|seat| !eliminated.contains(seat))
            .collect();
        if survivors.is_empty() {
            return Some(KingdomsOutcome::Draw);
        }
        if survivors.len() == 1 && self.role_of(survivors[0]) == Some(KingdomsRole::Assassin) {
            return Some(KingdomsOutcome::AssassinWins {
                assassin: survivors[0],
            });
        }
        let king = self.king_seat()?;
        if eliminated.contains(&king) {
            let bandits = self
                .roles
                .iter()
                .filter_map(|(&seat, &role)| (role == KingdomsRole::Bandit).then_some(seat))
                .collect();
            return Some(KingdomsOutcome::BanditsWin { bandits });
        }
        let hostiles_remaining = self.roles.iter().any(|(&seat, &role)| {
            matches!(
                role,
                KingdomsRole::Bandit | KingdomsRole::Assassin | KingdomsRole::Usurper
            ) && !eliminated.contains(&seat)
        });
        if !hostiles_remaining {
            let knight = self
                .roles
                .iter()
                .find_map(|(&seat, &role)| (role == KingdomsRole::Knight).then_some(seat))?;
            return Some(KingdomsOutcome::KingAndKnightWin { king, knight });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_of_influence_uses_circular_active_seat_distance() {
        let seats = [
            SeatId(0),
            SeatId(1),
            SeatId(2),
            SeatId(3),
            SeatId(4),
            SeatId(5),
        ];
        // Distance wraps around the 6-player table.
        assert_eq!(
            circular_seat_distance(&seats, SeatId(0), SeatId(0)),
            Some(0)
        );
        assert_eq!(
            circular_seat_distance(&seats, SeatId(0), SeatId(1)),
            Some(1)
        );
        assert_eq!(
            circular_seat_distance(&seats, SeatId(0), SeatId(5)),
            Some(1)
        );
        assert_eq!(
            circular_seat_distance(&seats, SeatId(0), SeatId(3)),
            Some(3)
        );

        // RoI = 1: seat 0 can reach 0, 1, 5, but not 2, 3, 4.
        assert!(seats_within_range_of_influence(
            &seats,
            Some(1),
            SeatId(0),
            SeatId(1)
        ));
        assert!(seats_within_range_of_influence(
            &seats,
            Some(1),
            SeatId(0),
            SeatId(5)
        ));
        assert!(!seats_within_range_of_influence(
            &seats,
            Some(1),
            SeatId(0),
            SeatId(2)
        ));
        assert!(!seats_within_range_of_influence(
            &seats,
            Some(1),
            SeatId(0),
            SeatId(3)
        ));

        // RoI = None: all active seats are in range.
        assert!(seats_within_range_of_influence(
            &seats,
            None,
            SeatId(0),
            SeatId(3)
        ));

        // Eliminating seat 1 shrinks the active circle so seat 2 becomes distance 1 from seat 0.
        let after_elimination = [SeatId(0), SeatId(2), SeatId(3), SeatId(4), SeatId(5)];
        assert!(seats_within_range_of_influence(
            &after_elimination,
            Some(1),
            SeatId(0),
            SeatId(2)
        ));
        assert!(!seats_within_range_of_influence(
            &after_elimination,
            Some(1),
            SeatId(0),
            SeatId(1)
        ));
    }

    #[test]
    fn two_headed_giant_shared_turns_priority_and_team_loss_expansion() {
        let seats = [SeatId(0), SeatId(1), SeatId(2), SeatId(3)];
        let seat_teams = BTreeMap::from([
            (SeatId(0), TeamId(0)),
            (SeatId(1), TeamId(0)),
            (SeatId(2), TeamId(1)),
            (SeatId(3), TeamId(1)),
        ]);
        let mut turn = SharedTeamTurnState::new(&seats, seat_teams.clone(), TeamId(0)).unwrap();
        assert_eq!(turn.active_team(), TeamId(0));
        assert_eq!(turn.simultaneous_attackers(), &[SeatId(0), SeatId(1)]);
        assert_eq!(turn.simultaneous_defenders(), vec![SeatId(2), SeatId(3)]);

        // Team 1 cannot pass while Team 0 holds priority.
        assert_eq!(
            turn.record_member_pass(SeatId(2)),
            Err(VariantError::WrongPriorityTeam)
        );
        // Both members of Team 0 must pass before priority moves to Team 1.
        assert_eq!(
            turn.record_member_pass(SeatId(0)),
            Ok(TeamPriorityStatus::WaitingForTeammate)
        );
        assert_eq!(
            turn.record_member_pass(SeatId(1)),
            Ok(TeamPriorityStatus::TeamPassed {
                next_team: TeamId(1),
            })
        );
        assert_eq!(
            turn.record_member_pass(SeatId(2)),
            Ok(TeamPriorityStatus::WaitingForTeammate)
        );
        assert_eq!(
            turn.record_member_pass(SeatId(3)),
            Ok(TeamPriorityStatus::AllTeamsPassed)
        );

        assert_eq!(turn.advance_team_turn(), TeamId(1));
        assert_eq!(turn.simultaneous_attackers(), &[SeatId(2), SeatId(3)]);
        assert_eq!(turn.simultaneous_defenders(), vec![SeatId(0), SeatId(1)]);

        // If Seat 1 loses, the entire Team 0 loses simultaneously.
        let expanded = expand_team_losses(&seat_teams, &BTreeSet::from([SeatId(1)]));
        assert_eq!(expanded, BTreeSet::from([SeatId(0), SeatId(1)]));
    }

    #[test]
    fn planechase_die_cost_escalation_chaos_and_planeswalk() {
        let plane_a = PlaneCard {
            object_id: ObjectId::for_test(100),
            name: "Gavony".into(),
            is_phenomenon: false,
        };
        let plane_b = PlaneCard {
            object_id: ObjectId::for_test(101),
            name: "Chaotic Aether".into(),
            is_phenomenon: true,
        };
        let mut pc = PlanechaseState::new(vec![plane_a.clone(), plane_b.clone()]).unwrap();
        assert_eq!(pc.active_plane(), Some(&plane_a));
        assert_eq!(pc.next_roll_generic_cost(), 0);

        // Entropy 2 => Blank (2 % 6 == 2), costs 0 generic.
        let r1 = pc.roll_planar_die(SeatId(0), 2).unwrap();
        assert_eq!(r1.outcome, PlanarDieOutcome::Blank);
        assert_eq!(r1.generic_mana_cost, 0);
        assert_eq!(
            r1.occurrences,
            vec![RulesOccurrence::PlanarDieRolled {
                player: SeatId(0),
                outcome: PlanarDieOutcome::Blank,
            }]
        );
        assert_eq!(pc.next_roll_generic_cost(), 1);

        // Entropy 1 => Chaos (1 % 6 == 1), costs 1 generic, emits PlanarDieRolled + ChaosEnsues.
        let r2 = pc.roll_planar_die(SeatId(0), 1).unwrap();
        assert_eq!(r2.outcome, PlanarDieOutcome::Chaos);
        assert_eq!(r2.generic_mana_cost, 1);
        assert_eq!(
            r2.occurrences,
            vec![
                RulesOccurrence::PlanarDieRolled {
                    player: SeatId(0),
                    outcome: PlanarDieOutcome::Chaos,
                },
                RulesOccurrence::PlanarEvent {
                    event: PlanarTriggerEvent::ChaosEnsues,
                    plane: ObjectId::for_test(100),
                    player: SeatId(0),
                },
            ]
        );
        assert_eq!(pc.next_roll_generic_cost(), 2);

        // Entropy 0 => Planeswalk (0 % 6 == 0), costs 2 generic, moves Gavony to bottom, encounters phenomenon.
        let r3 = pc.roll_planar_die(SeatId(0), 0).unwrap();
        assert_eq!(r3.outcome, PlanarDieOutcome::Planeswalk);
        assert_eq!(r3.generic_mana_cost, 2);
        assert_eq!(pc.active_plane(), Some(&plane_b));
        assert_eq!(
            r3.occurrences,
            vec![
                RulesOccurrence::PlanarDieRolled {
                    player: SeatId(0),
                    outcome: PlanarDieOutcome::Planeswalk,
                },
                RulesOccurrence::PlanarEvent {
                    event: PlanarTriggerEvent::PlaneswalkAwayFromSelf,
                    plane: ObjectId::for_test(100),
                    player: SeatId(0),
                },
                RulesOccurrence::PlanarEvent {
                    event: PlanarTriggerEvent::EncounterPhenomenon,
                    plane: ObjectId::for_test(101),
                    player: SeatId(0),
                },
            ]
        );

        assert_eq!(pc.departed_planes(), std::slice::from_ref(&plane_a));
        pc.planeswalk(SeatId(0)).unwrap();
        assert_eq!(pc.active_plane(), Some(&plane_a));
        assert_eq!(pc.departed_planes(), &[plane_b]);

        // New turn resets roll cost to 0.
        pc.begin_new_turn();
        assert_eq!(pc.next_roll_generic_cost(), 0);
    }

    #[test]
    fn archenemy_set_in_motion_and_abandon_ongoing_schemes() {
        let s1 = SchemeCard {
            object_id: ObjectId::for_test(200),
            name: "All in Good Time".into(),
            ongoing: false,
        };
        let s2 = SchemeCard {
            object_id: ObjectId::for_test(201),
            name: "I Delight in Your Convulsions".into(),
            ongoing: true,
        };
        let mut ae = ArchenemyState::new(
            SeatId(0),
            vec![SeatId(1), SeatId(2), SeatId(3)],
            vec![s1.clone(), s2.clone()],
        )
        .unwrap();

        // Simultaneous schemes stay face up until all scheme triggers resolve.
        let (card1, occ1) = ae.set_top_scheme_in_motion().unwrap();
        assert_eq!(card1, s1);
        assert_eq!(
            occ1,
            RulesOccurrence::SchemeSetInMotion {
                scheme: ObjectId::for_test(200),
                archenemy: SeatId(0),
            }
        );
        assert!(ae.ongoing_schemes().is_empty());
        assert_eq!(ae.scheme_deck().len(), 1);

        // Ongoing scheme moves into ongoing_schemes zone.
        let (card2, occ2) = ae.set_top_scheme_in_motion().unwrap();
        assert_eq!(card2, s2);
        assert_eq!(
            occ2,
            RulesOccurrence::SchemeSetInMotion {
                scheme: ObjectId::for_test(201),
                archenemy: SeatId(0),
            }
        );
        assert_eq!(ae.ongoing_schemes(), std::slice::from_ref(&s2));
        assert!(ae.scheme_deck().is_empty());
        assert!(ae.is_face_up(s1.object_id));
        assert!(ae.is_face_up(s2.object_id));
        assert!(ae.departed().is_empty());
        ae.finish_reveal();
        assert_eq!(ae.scheme_deck().len(), 1);
        assert_eq!(ae.departed(), std::slice::from_ref(&s1));
        assert!(!ae.is_face_up(s1.object_id));
        assert!(ae.is_face_up(s2.object_id));

        // Abandoning an ongoing scheme puts it on the bottom of the scheme deck.
        let abandoned = ae.abandon_ongoing_scheme(ObjectId::for_test(201)).unwrap();
        assert_eq!(abandoned, s2);
        assert!(!ae.is_face_up(s2.object_id));
        assert_eq!(ae.departed().len(), 2);
        assert!(ae.ongoing_schemes().is_empty());
        assert_eq!(ae.scheme_deck().len(), 2);
        assert_eq!(ae.scheme_deck().back(), Some(&s2));
        assert_eq!(
            ae.abandon_ongoing_scheme(ObjectId::for_test(201)),
            Err(VariantError::UnknownOngoingScheme)
        );
    }

    #[test]
    fn emperor_host_lineup_preserves_generals_and_rejects_invalid_teams() {
        let seats = (0..6).map(SeatId).collect::<Vec<_>>();
        let mut teams = seats
            .iter()
            .map(|&seat| (seat, TeamId(u8::from(seat.0 % 2 != 0))))
            .collect::<BTreeMap<_, _>>();
        let chosen = [SeatId(5), SeatId(0)];
        let lineup = EmperorState::from_lineup(&seats, &teams, &chosen).unwrap();
        assert_eq!(lineup.play_order(), [2, 0, 4, 1, 5, 3].map(SeatId));
        assert_eq!(lineup.seat_teams(), teams);
        let default = EmperorState::from_lineup(&seats, &teams, &[]).unwrap();
        assert_eq!(default.play_order(), [0, 2, 4, 1, 3, 5].map(SeatId));
        assert!(EmperorState::from_lineup(&seats, &teams, &[SeatId(8)]).is_err());
        assert!(EmperorState::from_lineup(&seats, &teams, &[SeatId(2), SeatId(0)]).is_err());
        teams.insert(SeatId(2), TeamId(1));
        assert!(EmperorState::from_lineup(&seats, &teams, &chosen).is_err());
    }

    #[test]
    fn emperor_deployment_adjacency_and_emperor_win_condition() {
        let seats = [
            SeatId(0), // Team 0 Left Lt
            SeatId(1), // Team 0 Emperor
            SeatId(2), // Team 0 Right Lt
            SeatId(3), // Team 1 Left Lt
            SeatId(4), // Team 1 Emperor
            SeatId(5), // Team 1 Right Lt
        ];
        let emp = EmperorState::new(&seats).unwrap();
        assert_eq!(
            emp.role_of(SeatId(1)),
            Some((TeamId(0), EmperorRole::Emperor))
        );
        assert_eq!(
            emp.role_of(SeatId(4)),
            Some((TeamId(1), EmperorRole::Emperor))
        );
        assert_eq!(TableVariant::Emperor.default_range_of_influence(), Some(1));

        // Lieutenants can deploy to their adjacent Emperor, and Emperor to either Lieutenant.
        assert!(emp.can_deploy_creature(&seats, SeatId(0), SeatId(1)));
        assert!(emp.can_deploy_creature(&seats, SeatId(1), SeatId(2)));
        // Lieutenants on the same team are distance 2 apart, so cannot deploy directly to each other.
        assert!(!emp.can_deploy_creature(&seats, SeatId(0), SeatId(2)));
        // Adjacent opponents (seats 2 and 3) cannot deploy to each other.
        assert!(!emp.can_deploy_creature(&seats, SeatId(2), SeatId(3)));

        // Eliminating a Lieutenant does not end the game.
        assert_eq!(emp.evaluate_outcome(&BTreeSet::from([SeatId(0)])), None);
        // Eliminating Team 1's Emperor immediately awards Team 0 the win.
        assert_eq!(
            emp.evaluate_outcome(&BTreeSet::from([SeatId(4)])),
            Some(EmperorOutcome::TeamWins {
                winning_team: TeamId(0),
                losing_team: TeamId(1),
            })
        );
        // Eliminating both Emperors simultaneously is a draw.
        assert_eq!(
            emp.evaluate_outcome(&BTreeSet::from([SeatId(1), SeatId(4)])),
            Some(EmperorOutcome::Draw)
        );
    }

    #[test]
    fn kingdoms_deterministic_roles_king_life_and_victory_conditions() {
        let seats5 = [SeatId(0), SeatId(1), SeatId(2), SeatId(3), SeatId(4)];
        let k_a = KingdomsState::assign_deterministic(&seats5, 42).unwrap();
        let k_b = KingdomsState::assign_deterministic(&seats5, 42).unwrap();
        assert_eq!(k_a, k_b);

        let king = k_a.king_seat().unwrap();
        assert!(k_a.is_revealed(king));
        assert_eq!(k_a.starting_life_for(king, 40.into()), 50.into());
        for &seat in &seats5 {
            if seat != king {
                assert!(!k_a.is_revealed(seat));
                assert_eq!(k_a.starting_life_for(seat, 40.into()), 40.into());
            }
        }

        // King + Knight win when all Bandits and Assassin are eliminated.
        let mut eliminated = BTreeSet::new();
        for (&seat, &role) in k_a.roles() {
            if matches!(role, KingdomsRole::Bandit | KingdomsRole::Assassin) {
                eliminated.insert(seat);
            }
        }
        let knight = k_a
            .roles()
            .iter()
            .find_map(|(&s, &r)| (r == KingdomsRole::Knight).then_some(s))
            .unwrap();
        assert_eq!(
            k_a.evaluate_outcome(&eliminated),
            Some(KingdomsOutcome::KingAndKnightWin { king, knight })
        );

        // Bandits win when King is eliminated while others remain.
        let mut k_bandit = k_a.clone();
        let mut elim_bandit = BTreeSet::new();
        let outcome = k_bandit
            .record_elimination(king, None, &mut elim_bandit)
            .unwrap();
        assert!(matches!(outcome, Some(KingdomsOutcome::BanditsWin { .. })));

        // Assassin wins as sole survivor.
        let assassin = k_a
            .roles()
            .iter()
            .find_map(|(&s, &r)| (r == KingdomsRole::Assassin).then_some(s))
            .unwrap();
        let elim_assassin: BTreeSet<SeatId> =
            seats5.iter().copied().filter(|&s| s != assassin).collect();
        assert_eq!(
            k_a.evaluate_outcome(&elim_assassin),
            Some(KingdomsOutcome::AssassinWins { assassin })
        );

        // 6-player Usurper swaps role with the King on dealing the killing blow.
        let seats6 = [
            SeatId(0),
            SeatId(1),
            SeatId(2),
            SeatId(3),
            SeatId(4),
            SeatId(5),
        ];
        let mut k6 = KingdomsState::assign_deterministic(&seats6, 99).unwrap();
        let orig_king = k6.king_seat().unwrap();
        let orig_usurper = k6
            .roles()
            .iter()
            .find_map(|(&s, &r)| (r == KingdomsRole::Usurper).then_some(s))
            .unwrap();
        let mut elim6 = BTreeSet::new();
        let swap_result = k6
            .record_elimination(orig_king, Some(orig_usurper), &mut elim6)
            .unwrap();
        assert_eq!(swap_result, None);
        assert!(k6.usurper_swapped());
        assert_eq!(k6.king_seat(), Some(orig_usurper));
        assert_eq!(k6.role_of(orig_king), Some(KingdomsRole::Usurper));
        assert!(!elim6.contains(&orig_king));
    }

    #[test]
    fn three_headed_giant_variant_and_shared_turns() {
        assert_eq!(
            TableVariant::from_profile_key("three_headed_giant"),
            TableVariant::ThreeHeadedGiant
        );
        assert_eq!(
            TableVariant::from_profile_key("3hg"),
            TableVariant::ThreeHeadedGiant
        );
        assert!(TableVariant::ThreeHeadedGiant.is_team_based());
        assert!(TableVariant::ThreeHeadedGiant.uses_shared_team_turns());
        assert_eq!(
            TableVariant::ThreeHeadedGiant.default_starting_life(),
            Some(THREE_HEADED_GIANT_STARTING_LIFE)
        );
        assert_eq!(
            TableVariant::ThreeHeadedGiant.default_range_of_influence(),
            None
        );

        let order = [
            SeatId(0),
            SeatId(1),
            SeatId(2),
            SeatId(3),
            SeatId(4),
            SeatId(5),
        ];
        let teams = BTreeMap::from([
            (SeatId(0), TeamId(0)),
            (SeatId(1), TeamId(0)),
            (SeatId(2), TeamId(0)),
            (SeatId(3), TeamId(1)),
            (SeatId(4), TeamId(1)),
            (SeatId(5), TeamId(1)),
        ]);
        let mut turn = SharedTeamTurnState::new(&order, teams, TeamId(0)).unwrap();
        assert_eq!(
            turn.simultaneous_attackers(),
            &[SeatId(0), SeatId(1), SeatId(2)]
        );
        assert_eq!(
            turn.simultaneous_defenders(),
            vec![SeatId(3), SeatId(4), SeatId(5)]
        );
        assert_eq!(
            turn.record_member_pass(SeatId(0)).unwrap(),
            TeamPriorityStatus::WaitingForTeammate
        );
        assert_eq!(
            turn.record_member_pass(SeatId(1)).unwrap(),
            TeamPriorityStatus::WaitingForTeammate
        );
        assert_eq!(
            turn.record_member_pass(SeatId(2)).unwrap(),
            TeamPriorityStatus::TeamPassed {
                next_team: TeamId(1)
            }
        );
    }
}
