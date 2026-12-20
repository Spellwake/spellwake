//! Deterministic pass-delegation and wake scheduler for AI seats.
//!
//! An AI seat only delegates priority passes under its own explicit same-seat,
//! same-turn grant. Required decisions, missing grants, turn changes, skip-cap
//! exhaustion, and any requested state change immediately wake the model.
use crate::player_wire::{PlayerObjectIdentity, PlayerSnapshot, PlayerZoneKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Maximum number of consecutive delegated passes allowed per model grant.
pub const MAX_DELEGATED_SKIPS: u32 = 32;

/// State changes that can wake a sleeping AI pass grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeCondition {
    StackChanged,
    BoardChanged,
    HandChanged,
    LifeChanged,
    OpponentAction,
    OpponentCast,
    OpponentEndStep,
    OwnMain,
    Combat,
    DeclareAttackers,
    DeclareBlockers,
    Upkeep,
}

impl WakeCondition {
    /// Parse a wake label emitted by the compact LLM reply.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "stack_changed" => Some(Self::StackChanged),
            "board_changed" => Some(Self::BoardChanged),
            "hand_changed" => Some(Self::HandChanged),
            "life_changed" => Some(Self::LifeChanged),
            "opponent_action" => Some(Self::OpponentAction),
            "opponent_cast" => Some(Self::OpponentCast),
            "opponent_end_step" => Some(Self::OpponentEndStep),
            "own_main" => Some(Self::OwnMain),
            "combat" => Some(Self::Combat),
            "declare_attackers" => Some(Self::DeclareAttackers),
            "declare_blockers" => Some(Self::DeclareBlockers),
            "upkeep" => Some(Self::Upkeep),
            _ => None,
        }
    }
}

/// Reason the scheduler decided to invoke the model rather than delegate a pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WakeReason {
    RequiredDecision,
    NoGrant,
    TurnChanged,
    SkipCapReached,
    ConditionTriggered(WakeCondition),
}

/// Scheduler outcome for one AI boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleDecision {
    DelegatePass,
    CallModel(WakeReason),
}

/// Deterministic projection summary used to compare current state against the
/// post-accepted baseline of a pass grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateSummary {
    pub turn_number: String,
    pub phase: String,
    pub step: String,
    pub active_seat_ids: Vec<Uuid>,
    pub stack_sig: Vec<String>,
    pub opp_stack_sig: Vec<String>,
    pub board_sig: Vec<String>,
    pub has_creatures: bool,
    pub hand_sig: Vec<String>,
    pub life_sig: BTreeMap<Uuid, String>,
    pub through_event_sequence: String,
}

impl StateSummary {
    /// Build a deterministic state summary from a seat-filtered `PlayerSnapshot`.
    pub fn from_snapshot(snapshot: &PlayerSnapshot) -> Self {
        let (turn_number, phase, step, active_seat_ids) = match &snapshot.turn {
            Some(t) => (
                String::from(t.number.clone()),
                serde_json::to_string(&t.phase).unwrap_or_default(),
                serde_json::to_string(&t.step).unwrap_or_default(),
                t.active_seat_ids.clone(),
            ),
            None => (String::new(), String::new(), String::new(), Vec::new()),
        };

        let stack_sig: Vec<String> = snapshot
            .stack
            .iter()
            .map(|entry| {
                format!(
                    "{}:{}:{}",
                    entry.controller_seat_id,
                    entry.label,
                    entry.targets.len()
                )
            })
            .collect();
        let opp_stack_sig: Vec<String> = snapshot
            .stack
            .iter()
            .filter(|entry| entry.controller_seat_id != snapshot.viewer_seat_id)
            .map(|entry| {
                format!(
                    "{}:{}:{}",
                    entry.controller_seat_id,
                    entry.label,
                    entry.targets.len()
                )
            })
            .collect();

        let zone_kinds: BTreeMap<&str, PlayerZoneKind> = snapshot
            .zones
            .iter()
            .map(|z| (z.handle().as_str(), z.zone_type()))
            .collect();

        let mut board_sig = Vec::new();
        let mut has_creatures = false;
        let mut hand_sig = Vec::new();
        for obj in &snapshot.visible_objects {
            let name = match &obj.identity {
                PlayerObjectIdentity::Known {
                    characteristics, ..
                } => characteristics.name.as_str(),
                PlayerObjectIdentity::Concealed {} => "concealed",
            };
            let zone_kind = zone_kinds.get(obj.zone.as_str()).copied();
            match zone_kind {
                Some(PlayerZoneKind::Battlefield) => {
                    let is_creature = obj.public_properties.as_ref().is_some_and(|p| {
                        p.card_types
                            .contains(&crate::player_wire::PlayerCardType::Creature)
                    });
                    if is_creature {
                        has_creatures = true;
                    }
                    // Pure lands tapping/untapping for mana should not falsely wake a sleeping
                    // pass grant before a spell/ability hits the stack; non-land permanents
                    // (creatures, artifacts, planeswalkers, creature-lands) still track `tapped`
                    // so attacks, crewing, and tap abilities always register.
                    let is_pure_land = obj.public_properties.as_ref().is_some_and(|p| {
                        p.card_types
                            .contains(&crate::player_wire::PlayerCardType::Land)
                            && p.card_types.len() == 1
                    });
                    let tapped_marker = if is_pure_land { false } else { obj.tapped };
                    let pt = obj.public_properties.as_ref().map(|p| {
                        let pw = p.power.clone().map(String::from).unwrap_or_default();
                        let tg = p.toughness.clone().map(String::from).unwrap_or_default();
                        format!("{pw}/{tg}")
                    });
                    let dmg = String::from(obj.damage_marked.clone());
                    let counter_count = obj.counters.len();
                    board_sig.push(format!(
                        "{}:{}:{}:{}:{}:{}",
                        obj.controller_seat_id
                            .map_or_else(|| "none".to_owned(), |id| id.to_string()),
                        name,
                        tapped_marker,
                        pt.unwrap_or_default(),
                        dmg,
                        counter_count,
                    ));
                }
                Some(PlayerZoneKind::Hand) if obj.owner_seat_id == snapshot.viewer_seat_id => {
                    hand_sig.push(name.to_owned());
                }
                _ => {}
            }
        }
        board_sig.sort();
        hand_sig.sort();

        let life_sig: BTreeMap<Uuid, String> = snapshot
            .players
            .iter()
            .map(|p| (p.seat_id, String::from(p.life.clone())))
            .collect();

        Self {
            turn_number,
            phase,
            step,
            active_seat_ids,
            stack_sig,
            opp_stack_sig,
            board_sig,
            has_creatures,
            hand_sig,
            life_sig,
            through_event_sequence: snapshot.through_event_sequence.to_string(),
        }
    }

    fn is_own_main(&self, viewer: Uuid) -> bool {
        self.active_seat_ids.contains(&viewer)
            && (self.phase.contains("precombat-main") || self.phase.contains("postcombat-main"))
    }

    fn is_combat(&self) -> bool {
        self.phase == "\"combat\""
    }

    fn is_opponent_end_step(&self, viewer: Uuid) -> bool {
        !self.active_seat_ids.contains(&viewer)
            && self.phase == "\"ending\""
            && self.step.contains("end")
    }

    fn is_step(&self, needle: &str) -> bool {
        self.step.contains(needle)
    }
}

/// Active model-authored pass delegation grant for one AI seat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassGrant {
    pub turn_number: String,
    pub max_skips: u32,
    pub used_skips: u32,
    pub wake: BTreeSet<WakeCondition>,
    pub baseline: StateSummary,
}

/// Per-seat scheduled pass-delegation controller.
#[derive(Debug, Default, Clone)]
pub struct AiScheduler {
    grant: Option<PassGrant>,
}

impl AiScheduler {
    /// Create a fresh scheduler with no active pass grant.
    pub fn new() -> Self {
        Self { grant: None }
    }

    /// Revoke any active pass grant (e.g., on recovery, error, or model call).
    pub fn revoke(&mut self) {
        self.grant = None;
    }

    /// Evaluate whether the AI can delegate a priority `pass` or must wake the model.
    pub fn evaluate(&self, snapshot: &PlayerSnapshot) -> ScheduleDecision {
        if !snapshot.decisions.is_empty() {
            return ScheduleDecision::CallModel(WakeReason::RequiredDecision);
        }
        let Some(grant) = &self.grant else {
            return ScheduleDecision::CallModel(WakeReason::NoGrant);
        };
        let current = StateSummary::from_snapshot(snapshot);
        if grant.used_skips >= grant.max_skips {
            return ScheduleDecision::CallModel(WakeReason::SkipCapReached);
        }
        // Allow delegation to sleep cleanly across the opponent's turn until a requested
        // wake condition triggers (e.g. `opponent_cast`, `board_changed`, `declare_attackers`,
        // `opponent_end_step`). Only force `TurnChanged` once it becomes this seat's own new
        // turn (past empty upkeep/draw unless `upkeep` was explicitly requested).
        let is_own_turn = current.active_seat_ids.contains(&snapshot.viewer_seat_id);
        let wants_upkeep = grant.wake.contains(&WakeCondition::Upkeep);
        let in_empty_beginning = current.phase == "\"beginning\"" && current.stack_sig.is_empty();
        if current.turn_number != grant.turn_number
            && is_own_turn
            && (!in_empty_beginning || wants_upkeep)
        {
            return ScheduleDecision::CallModel(WakeReason::TurnChanged);
        }
        // Defer non-stack wakes during own empty upkeep/draw until own precombat main
        // unless the seat explicitly requested `upkeep`.
        if in_empty_beginning && !wants_upkeep && is_own_turn {
            return ScheduleDecision::DelegatePass;
        }
        for &cond in &grant.wake {
            let triggered = match cond {
                WakeCondition::StackChanged => {
                    !current.stack_sig.is_empty() && current.stack_sig != grant.baseline.stack_sig
                }
                WakeCondition::BoardChanged => current.board_sig != grant.baseline.board_sig,
                WakeCondition::HandChanged => current.hand_sig != grant.baseline.hand_sig,
                WakeCondition::LifeChanged => current.life_sig != grant.baseline.life_sig,
                WakeCondition::OpponentAction => {
                    // Only wake when an opponent actually altered meaningful game state
                    // (stack, board, or life). Empty phase/step transitions advance
                    // `through_event_sequence` and must NOT falsely wake pass delegation.
                    (!current.stack_sig.is_empty() && current.stack_sig != grant.baseline.stack_sig)
                        || current.board_sig != grant.baseline.board_sig
                        || current.life_sig != grant.baseline.life_sig
                }
                WakeCondition::OpponentCast => {
                    !current.opp_stack_sig.is_empty()
                        && current.opp_stack_sig != grant.baseline.opp_stack_sig
                }
                WakeCondition::OpponentEndStep => {
                    current.is_opponent_end_step(snapshot.viewer_seat_id)
                        && (!grant.baseline.is_opponent_end_step(snapshot.viewer_seat_id)
                            || current.turn_number != grant.turn_number)
                }
                WakeCondition::OwnMain => {
                    current.is_own_main(snapshot.viewer_seat_id)
                        && (current.phase != grant.baseline.phase
                            || current.step != grant.baseline.step
                            || current.turn_number != grant.turn_number)
                }
                WakeCondition::Combat => current.is_combat() && !grant.baseline.is_combat(),
                WakeCondition::DeclareAttackers => {
                    current.has_creatures
                        && current.is_step("declare-attackers")
                        && (!grant.baseline.is_step("declare-attackers")
                            || current.turn_number != grant.turn_number)
                }
                WakeCondition::DeclareBlockers => {
                    current.has_creatures
                        && current.is_step("declare-blockers")
                        && (!grant.baseline.is_step("declare-blockers")
                            || current.turn_number != grant.turn_number)
                }
                WakeCondition::Upkeep => {
                    current.is_step("upkeep")
                        && (!grant.baseline.is_step("upkeep")
                            || current.turn_number != grant.turn_number)
                }
            };
            if triggered {
                return ScheduleDecision::CallModel(WakeReason::ConditionTriggered(cond));
            }
        }
        ScheduleDecision::DelegatePass
    }

    /// Record that one delegated pass was accepted.
    pub fn record_delegated_pass(&mut self) {
        if let Some(grant) = &mut self.grant {
            grant.used_skips = grant.used_skips.saturating_add(1);
        }
    }

    /// Install or clear the seat's pass grant after a model-authored action is accepted.
    pub fn record_model_acceptance(
        &mut self,
        delegate_pass: bool,
        wake: BTreeSet<WakeCondition>,
        max_skips: u32,
        post_snapshot: &PlayerSnapshot,
    ) {
        if !delegate_pass || max_skips == 0 {
            self.grant = None;
            return;
        }
        let baseline = StateSummary::from_snapshot(post_snapshot);
        self.grant = Some(PassGrant {
            turn_number: baseline.turn_number.clone(),
            max_skips: max_skips.min(MAX_DELEGATED_SKIPS),
            used_skips: 0,
            wake,
            baseline,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_summary(turn: &str, phase: &str, stack: &[&str], seq: &str) -> StateSummary {
        StateSummary {
            turn_number: turn.into(),
            phase: format!("\"{phase}\""),
            step: format!("\"{phase}\""),
            active_seat_ids: vec![Uuid::from_u128(1)],
            stack_sig: stack.iter().map(|s| (*s).to_owned()).collect(),
            opp_stack_sig: vec![],
            board_sig: vec![],
            has_creatures: false,
            hand_sig: vec![],
            life_sig: BTreeMap::from([(Uuid::from_u128(1), "20".into())]),
            through_event_sequence: seq.into(),
        }
    }

    #[test]
    fn wake_condition_parsing_is_exact() {
        assert_eq!(
            WakeCondition::from_wire("stack_changed"),
            Some(WakeCondition::StackChanged)
        );
        assert_eq!(
            WakeCondition::from_wire("own_main"),
            Some(WakeCondition::OwnMain)
        );
        assert_eq!(
            WakeCondition::from_wire("opponent_cast"),
            Some(WakeCondition::OpponentCast)
        );
        assert_eq!(
            WakeCondition::from_wire("opponent_end_step"),
            Some(WakeCondition::OpponentEndStep)
        );
        assert_eq!(
            WakeCondition::from_wire("declare_attackers"),
            Some(WakeCondition::DeclareAttackers)
        );
        assert_eq!(
            WakeCondition::from_wire("declare_blockers"),
            Some(WakeCondition::DeclareBlockers)
        );
        assert_eq!(
            WakeCondition::from_wire("upkeep"),
            Some(WakeCondition::Upkeep)
        );
        assert_eq!(WakeCondition::from_wire("unknown_cond"), None);
    }

    #[test]
    fn summary_helpers_detect_main_combat_and_opponent_end() {
        let viewer = Uuid::from_u128(1);
        let opp = Uuid::from_u128(2);
        let main = sample_summary("1", "precombat-main", &[], "0");
        assert!(main.is_own_main(viewer));
        assert!(!main.is_combat());

        let combat = sample_summary("1", "combat", &[], "1");
        assert!(!combat.is_own_main(viewer));
        assert!(combat.is_combat());

        let opp_end = StateSummary {
            turn_number: "2".into(),
            phase: "\"ending\"".into(),
            step: "\"end\"".into(),
            active_seat_ids: vec![opp],
            ..sample_summary("2", "ending", &[], "2")
        };
        assert!(opp_end.is_opponent_end_step(viewer));
        assert!(!opp_end.is_opponent_end_step(opp));
    }

    #[test]
    fn cross_turn_grant_sleeps_through_quiet_opponent_main_and_wakes_on_own_turn_or_threat() {
        let viewer = Uuid::from_u128(1);
        let opp = Uuid::from_u128(2);
        let make_snap = |turn: &str,
                         phase: &str,
                         step: &str,
                         active: Uuid,
                         stack: serde_json::Value|
         -> PlayerSnapshot {
            serde_json::from_value(serde_json::json!({
                "basis": {
                    "gameId": Uuid::from_u128(10),
                    "contextId": Uuid::from_u128(11),
                    "epoch": "0",
                    "revision": "5"
                },
                "viewerSeatId": viewer,
                "throughEventSequence": "5",
                "turn": {
                    "number": turn,
                    "phase": phase,
                    "step": step,
                    "activeSeatIds": [active],
                    "prioritySeatIds": [viewer]
                },
                "players": [],
                "zones": [],
                "visibleObjects": [],
                "stack": stack,
                "decisions": []
            }))
            .expect("valid snapshot")
        };

        let mut sched = AiScheduler::new();
        let t1_main = make_snap(
            "1",
            "precombat-main",
            "precombat-main",
            viewer,
            serde_json::json!([]),
        );
        let wake = BTreeSet::from([
            WakeCondition::OpponentCast,
            WakeCondition::OpponentEndStep,
            WakeCondition::DeclareAttackers,
            WakeCondition::OwnMain,
        ]);
        sched.record_model_acceptance(true, wake, 24, &t1_main);

        // Opponent's quiet precombat main (empty stack) stays delegated.
        let t2_opp_main = make_snap(
            "2",
            "precombat-main",
            "precombat-main",
            opp,
            serde_json::json!([]),
        );
        assert_eq!(sched.evaluate(&t2_opp_main), ScheduleDecision::DelegatePass);

        // Empty-board declare-attackers stays delegated (no creatures exist).
        let t2_opp_atk = make_snap(
            "2",
            "combat",
            "declare-attackers",
            opp,
            serde_json::json!([]),
        );
        assert_eq!(sched.evaluate(&t2_opp_atk), ScheduleDecision::DelegatePass);

        // Opponent casts a spell -> wakes immediately on OpponentCast!
        let t2_opp_cast = make_snap(
            "2",
            "precombat-main",
            "precombat-main",
            opp,
            serde_json::json!([{
                "handle": format!("n1.{}", Uuid::from_u128(99)),
                "controllerSeatId": opp,
                "sourceObject": null,
                "label": "Grizzly Bears",
                "targets": [],
                "unavailableTargets": "0"
            }]),
        );
        assert_eq!(
            sched.evaluate(&t2_opp_cast),
            ScheduleDecision::CallModel(WakeReason::ConditionTriggered(
                WakeCondition::OpponentCast
            ))
        );

        // Opponent end step -> wakes immediately on OpponentEndStep!
        let t2_opp_end = make_snap("2", "ending", "end", opp, serde_json::json!([]));
        assert_eq!(
            sched.evaluate(&t2_opp_end),
            ScheduleDecision::CallModel(WakeReason::ConditionTriggered(
                WakeCondition::OpponentEndStep
            ))
        );

        // Next own turn precombat main -> wakes immediately on TurnChanged!
        let t3_own_main = make_snap(
            "3",
            "precombat-main",
            "precombat-main",
            viewer,
            serde_json::json!([]),
        );
        assert_eq!(
            sched.evaluate(&t3_own_main),
            ScheduleDecision::CallModel(WakeReason::TurnChanged)
        );
    }
}
