//! Fast triage gating (Jev) and deterministic dynamic effort routing for Spellwake AI.
//!
//! Two complementary layers keep games snappy and conserve session-quota budgets without
//! sacrificing competitive Magic play:
//! 1. **Deterministic Effort Router (`classify_boundary_complexity`)**: runs in <1 ms with
//!    zero model calls, scaling reasoning effort down on trivial boundaries (e.g. a lone
//!    land drop on an empty board) while preserving full tier effort (`high`/`xhigh`) on
//!    combat, stack battles, lethal windows, mulligans, and complex decisions.
//! 2. **Fast Triage Gate (`JevTriageGate`)**: optional fast, low-cost model gate invoked
//!    strictly on non-main priority windows when the seat holds instant-speed plays.
//!    Operates strictly **fail-open**: any error, timeout, malformed reply, or uncertainty
//!    immediately wakes the main strategy model so opponents can never sneak plays past
//!    the AI.

use super::{
    affordances::PriorityAffordances,
    provider::{AiDecisionProvider, AiModelRequest, ReasoningEffort},
    quota::AiTier,
};
use crate::player_wire::{
    DecisionKind, PlayerCardType, PlayerObjectIdentity, PlayerPhase, PlayerSnapshot, PlayerZoneKind,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

/// Static system prompt for the fast fail-open triage gate (Jev).
pub const TRIAGE_SYSTEM_PROMPT: &str = "\
You are a fast Magic: The Gathering priority-window gatekeeper.\n\
Decide ONLY whether the main strategy AI should wake up to consider acting right now, \
or whether passing priority immediately is clearly safe.\n\
FAIL-OPEN RULE (CRITICAL): Whenever in doubt — if a spell/ability is on the stack that \
you could counter or respond to, if combat is happening and you hold a trick/removal/flash \
creature, if it is the opponent's end step and you have instant-speed mana sinks/burn/draw, \
or if an opponent could sneak a lethal or high-value line past you — set \"wake\": true.\n\
Set \"wake\": false ONLY when passing priority right now has clearly zero tactical downside \
(e.g., holding a reactive counterspell or combat trick on an empty stack during an opponent's \
upkeep/draw/main phase before anything relevant happens).\n\
Also estimate \"complexity\": \"routine\" (trivial), \"standard\", or \"critical\" (combat, \
stack battle, lethal, high-stakes timing).\n\
Return strict JSON: {\"wake\": bool, \"complexity\": \"routine\"|\"standard\"|\"critical\"}.";

/// Tactical complexity classification for dynamic effort routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionComplexity {
    Routine,
    Standard,
    Critical,
}

impl DecisionComplexity {
    /// Parse a complexity tag from a triage model reply.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "routine" | "low" => Some(Self::Routine),
            "standard" | "normal" | "medium" => Some(Self::Standard),
            "critical" | "high" => Some(Self::Critical),
            _ => None,
        }
    }
}

/// Deterministic, zero-cost complexity classifier for an AI decision boundary.
///
/// Ensures trivial plays (e.g., a Turn 1 land drop with zero castable spells on an empty
/// board) do not burn `xhigh` reasoning tokens, while combat, stack battles, mulligans,
/// low-life lethal windows, and multi-option turns always keep full tier reasoning.
#[must_use]
pub fn classify_boundary_complexity(
    snapshot: &PlayerSnapshot,
    affordances: &PriorityAffordances,
) -> DecisionComplexity {
    // 1. Required decisions: mulligans, combat declarations, and complex choices are critical.
    if let Some(decision) = snapshot.decisions.first() {
        return match decision.kind {
            DecisionKind::Mulligan
            | DecisionKind::Bottom
            | DecisionKind::DeclareAttackers
            | DecisionKind::DeclareBlockers
            | DecisionKind::AssignCombatDamage
            | DecisionKind::AllocatePrevention
            | DecisionKind::DamageOrder
            | DecisionKind::Distribution
            | DecisionKind::Scry
            | DecisionKind::Surveil
            | DecisionKind::LibrarySearch
            | DecisionKind::Modes
            | DecisionKind::PromptChoice
            | DecisionKind::CastRecovery
            | DecisionKind::CopyTargets
            | DecisionKind::TriggerTarget
            | DecisionKind::OrderTriggers
            | DecisionKind::Discard
            | DecisionKind::KeepLegend => DecisionComplexity::Critical,
            DecisionKind::ManaColor => DecisionComplexity::Routine,
            _ => DecisionComplexity::Standard,
        };
    }

    // 2. Any non-empty stack or combat phase is tactically critical.
    if !snapshot.stack.is_empty() {
        return DecisionComplexity::Critical;
    }
    if snapshot
        .turn
        .as_ref()
        .is_some_and(|t| t.phase == PlayerPhase::Combat)
    {
        return DecisionComplexity::Critical;
    }

    // 3. Low life on any player means lethal math matters every priority window.
    let any_low_life = snapshot.players.iter().any(|p| {
        !p.eliminated
            && String::from(p.life.clone())
                .parse::<i64>()
                .is_ok_and(|life| life <= 10)
    });
    if any_low_life {
        return DecisionComplexity::Critical;
    }

    let land_plays = affordances
        .basic_actions
        .iter()
        .filter(|a| {
            matches!(
                a,
                crate::player_wire::PlayerAction::PlayLand { .. }
                    | crate::player_wire::PlayerAction::PlayLandWithEntryColor { .. }
                    | crate::player_wire::PlayerAction::PlayLandWithEntryReveal { .. }
            )
        })
        .count();
    let castable = affordances
        .castable_spells
        .len()
        .max(affordances.castable_hand.len());
    let activatable = affordances.activatable_abilities.len();
    let specials = affordances.special_actions.len();
    let non_land_plays = castable + activatable + specials;

    // Count creatures on battlefield to detect combat-relevant boards.
    let zone_kinds: BTreeMap<&str, PlayerZoneKind> = snapshot
        .zones
        .iter()
        .map(|z| (z.handle().as_str(), z.zone_type()))
        .collect();
    let creature_count = snapshot
        .visible_objects
        .iter()
        .filter(|obj| {
            zone_kinds.get(obj.zone.as_str()) == Some(&PlayerZoneKind::Battlefield)
                && obj
                    .public_properties
                    .as_ref()
                    .is_some_and(|p| p.card_types.contains(&PlayerCardType::Creature))
        })
        .count();

    // 4. Lone land drop (0 spells/abilities/specials) with empty stack is routine.
    if non_land_plays == 0 && land_plays <= 1 {
        return DecisionComplexity::Routine;
    }

    // 5. Multiple spells/abilities or crowded creature board warrants critical reasoning.
    if non_land_plays >= 2 || creature_count >= 3 {
        return DecisionComplexity::Critical;
    }

    // 6. Early turn with <= 1 spell on an empty creature board is routine.
    let turn_num = snapshot
        .turn
        .as_ref()
        .and_then(|t| String::from(t.number.clone()).parse::<u64>().ok())
        .unwrap_or(0);
    if turn_num <= 2 && creature_count == 0 && non_land_plays <= 1 {
        return DecisionComplexity::Routine;
    }

    DecisionComplexity::Standard
}

/// Map a tier's base reasoning effort and boundary complexity to an effective effort.
///
/// Never exceeds `base_effort` and preserves full `base_effort` on `Critical` boundaries.
#[must_use]
pub fn effort_for_complexity(
    tier: AiTier,
    base_effort: ReasoningEffort,
    complexity: DecisionComplexity,
) -> ReasoningEffort {
    let rank = |e: ReasoningEffort| -> u8 {
        match e {
            ReasoningEffort::Low => 0,
            ReasoningEffort::Medium => 1,
            ReasoningEffort::High => 2,
            ReasoningEffort::XHigh => 3,
            ReasoningEffort::Max => 4,
            ReasoningEffort::Ultra => 5,
        }
    };
    let target = match (tier, complexity) {
        (_, DecisionComplexity::Critical) => base_effort,
        (AiTier::Advanced, DecisionComplexity::Standard) => ReasoningEffort::High,
        (AiTier::Advanced, DecisionComplexity::Routine) => ReasoningEffort::Medium,
        (AiTier::Normal, DecisionComplexity::Standard) => ReasoningEffort::Medium,
        (AiTier::Normal, DecisionComplexity::Routine) => ReasoningEffort::Low,
    };
    if rank(target) <= rank(base_effort) {
        target
    } else {
        base_effort
    }
}

/// Returns whether dynamic effort routing is enabled via `SPELLWAKE_AI_DYNAMIC_EFFORT`
/// (defaults to `true`).
#[must_use]
pub fn dynamic_effort_enabled() -> bool {
    !matches!(
        std::env::var("SPELLWAKE_AI_DYNAMIC_EFFORT")
            .ok()
            .map(|v| v.trim().to_ascii_lowercase())
            .as_deref(),
        Some("0" | "false" | "no" | "off")
    )
}

/// Outcome of the Jev fast triage gate on a non-main priority window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriageDecision {
    /// Gate confirmed passing priority right now is safe (0 main-model calls).
    Pass,
    /// Wake the main strategy model (with optional complexity hint).
    Wake(DecisionComplexity),
}

/// Configuration for the optional Jev fast triage gate.
#[derive(Debug, Clone)]
pub struct JevTriageConfig {
    pub model: String,
    pub effort: ReasoningEffort,
}

impl JevTriageConfig {
    /// Load Jev triage configuration from environment variables:
    /// - `SPELLWAKE_AI_TRIAGE_ENABLED=true|false`
    /// - `SPELLWAKE_AI_TRIAGE_MODEL` (enables triage automatically if set and not explicitly disabled)
    /// - `SPELLWAKE_AI_TRIAGE_EFFORT` (default: `low`)
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let enabled_var = std::env::var("SPELLWAKE_AI_TRIAGE_ENABLED")
            .ok()
            .map(|v| v.trim().to_ascii_lowercase());
        if matches!(enabled_var.as_deref(), Some("0" | "false" | "no" | "off")) {
            return None;
        }
        let explicit_model = std::env::var("SPELLWAKE_AI_TRIAGE_MODEL")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        let explicitly_enabled =
            matches!(enabled_var.as_deref(), Some("1" | "true" | "yes" | "on"));
        let model = match explicit_model {
            Some(m) => m,
            None if explicitly_enabled => "gpt-6-luna".to_owned(),
            None => return None,
        };
        let effort = std::env::var("SPELLWAKE_AI_TRIAGE_EFFORT")
            .ok()
            .and_then(|v| ReasoningEffort::parse(&v))
            .unwrap_or(ReasoningEffort::Low);
        Some(Self { model, effort })
    }
}

/// Fast fail-open priority triage gate (Jev) wrapping any `AiDecisionProvider`.
pub struct JevTriageGate {
    provider: Arc<dyn AiDecisionProvider>,
    config: JevTriageConfig,
}

#[derive(Deserialize)]
struct TriageReply {
    wake: bool,
    #[serde(default)]
    complexity: Option<String>,
}

impl JevTriageGate {
    /// Construct a new fail-open Jev triage gate.
    pub fn new(provider: Arc<dyn AiDecisionProvider>, config: JevTriageConfig) -> Self {
        Self { provider, config }
    }

    /// Configured Jev triage model name.
    pub fn model(&self) -> &str {
        &self.config.model
    }

    /// Returns `true` if this boundary is eligible for fast triage gating.
    ///
    /// Never gates required decisions or the seat's own main phases so the main model
    /// always retains full strategic control over mulligans, combat choices, and main-phase
    /// development.
    #[must_use]
    pub fn is_eligible(snapshot: &PlayerSnapshot, affordances: &PriorityAffordances) -> bool {
        if !snapshot.decisions.is_empty() || !affordances.has_non_pass_play() {
            return false;
        }
        let Some(turn) = &snapshot.turn else {
            return false;
        };
        let is_own_turn = turn.active_seat_ids.contains(&snapshot.viewer_seat_id);
        let is_main = matches!(
            turn.phase,
            PlayerPhase::PrecombatMain | PlayerPhase::PostcombatMain
        );
        // Never gate own main phases — gate opponent turn or own non-main priority windows.
        !(is_own_turn && is_main)
    }

    /// Evaluate whether the main model should wake on this priority window.
    ///
    /// Strictly **fail-open**: any provider error, timeout, or malformed JSON immediately
    /// returns `TriageDecision::Wake(fallback_complexity)`.
    pub fn evaluate(
        &self,
        snapshot: &PlayerSnapshot,
        affordances: &PriorityAffordances,
    ) -> TriageDecision {
        let fallback_complexity = classify_boundary_complexity(snapshot, affordances);
        if !Self::is_eligible(snapshot, affordances) {
            return TriageDecision::Wake(fallback_complexity);
        }

        let prompt = build_triage_prompt(snapshot, affordances);
        let schema = triage_reply_schema();
        let req = AiModelRequest {
            tier: AiTier::Normal,
            game_id: snapshot.basis.game_id,
            seat_id: snapshot.viewer_seat_id,
            basis: Some(snapshot.basis.clone()),
            prompt,
            schema,
            cache_key: format!(
                "spellwake:jev:{}:{}",
                snapshot.basis.game_id, snapshot.viewer_seat_id
            ),
            effort_override: Some(self.config.effort),
            model_override: Some(self.config.model.clone()),
        };

        let Ok(resp) = self.provider.decide(&req) else {
            return TriageDecision::Wake(fallback_complexity);
        };
        let Ok(parsed) = serde_json::from_str::<TriageReply>(&resp.raw_json) else {
            return TriageDecision::Wake(fallback_complexity);
        };
        if !parsed.wake {
            return TriageDecision::Pass;
        }
        let complexity = parsed
            .complexity
            .as_deref()
            .and_then(DecisionComplexity::parse)
            .unwrap_or(fallback_complexity);
        TriageDecision::Wake(complexity)
    }
}

/// Build the exact production Jev triage prompt for a priority window.
#[must_use]
pub fn build_triage_prompt(snapshot: &PlayerSnapshot, affordances: &PriorityAffordances) -> String {
    let summary = build_triage_summary(snapshot, affordances);
    format!("{TRIAGE_SYSTEM_PROMPT}\n\nWINDOW:\n{summary}")
}

/// JSON Schema enforced on Jev triage gate replies.
#[must_use]
pub fn triage_reply_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["wake", "complexity"],
        "properties": {
            "wake": { "type": "boolean" },
            "complexity": {
                "type": "string",
                "enum": ["routine", "standard", "critical"]
            }
        }
    })
}

fn build_triage_summary(snapshot: &PlayerSnapshot, affordances: &PriorityAffordances) -> Value {
    let viewer = snapshot.viewer_seat_id;
    let turn_val = snapshot.turn.as_ref().map(|t| {
        json!({
            "number": String::from(t.number.clone()),
            "phase": t.phase,
            "step": t.step,
            "own_turn": t.active_seat_ids.contains(&viewer),
        })
    });

    let players: Vec<Value> = snapshot
        .players
        .iter()
        .map(|p| {
            json!({
                "role": if p.seat_id == viewer { "you" } else { "other" },
                "life": String::from(p.life.clone()),
                "hand": String::from(p.hand_count.clone()),
            })
        })
        .collect();

    let stack: Vec<Value> = snapshot
        .stack
        .iter()
        .map(|s| {
            json!({
                "controller": if s.controller_seat_id == viewer { "you" } else { "opp" },
                "label": s.label,
                "targets": s.targets.len(),
            })
        })
        .collect();

    let obj_name = |handle: &crate::player_wire::PlayerHandle| -> String {
        snapshot
            .visible_objects
            .iter()
            .find(|o| &o.handle == handle)
            .and_then(|o| match &o.identity {
                PlayerObjectIdentity::Known {
                    characteristics, ..
                } => Some(characteristics.name.clone()),
                PlayerObjectIdentity::Concealed {} => None,
            })
            .unwrap_or_else(|| "Unknown".to_owned())
    };

    let castable: Vec<String> = if !affordances.castable_spells.is_empty() {
        affordances
            .castable_spells
            .iter()
            .map(|sp| obj_name(&sp.source))
            .collect()
    } else {
        affordances.castable_hand.iter().map(obj_name).collect()
    };
    let activatable: Vec<String> = affordances
        .activatable_abilities
        .iter()
        .map(|(src, _)| obj_name(src))
        .collect();

    let zone_kinds: BTreeMap<&str, PlayerZoneKind> = snapshot
        .zones
        .iter()
        .map(|z| (z.handle().as_str(), z.zone_type()))
        .collect();
    let mut your_creatures = Vec::new();
    let mut opp_creatures = Vec::new();
    for obj in &snapshot.visible_objects {
        if zone_kinds.get(obj.zone.as_str()) != Some(&PlayerZoneKind::Battlefield) {
            continue;
        }
        let Some(props) = &obj.public_properties else {
            continue;
        };
        if !props.card_types.contains(&PlayerCardType::Creature) {
            continue;
        }
        let name = match &obj.identity {
            PlayerObjectIdentity::Known {
                characteristics, ..
            } => characteristics.name.as_str(),
            PlayerObjectIdentity::Concealed {} => "Concealed",
        };
        let pw = props.power.clone().map(String::from).unwrap_or_default();
        let tg = props
            .toughness
            .clone()
            .map(String::from)
            .unwrap_or_default();
        let summary = format!(
            "{name} ({pw}/{tg}{})",
            if obj.tapped { ", tapped" } else { "" }
        );
        if obj.controller_seat_id == Some(viewer) {
            your_creatures.push(summary);
        } else {
            opp_creatures.push(summary);
        }
    }

    json!({
        "turn": turn_val,
        "players": players,
        "stack": stack,
        "can_cast_now": castable,
        "can_activate_now": activatable,
        "special_actions_count": affordances.special_actions.len(),
        "your_creatures": your_creatures,
        "opp_creatures": opp_creatures,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_runtime::provider::StaticScriptedProvider;
    use crate::player_wire::{PlayerAction, PlayerHandle};
    use uuid::Uuid;

    fn sample_snapshot(phase: &str, step: &str, own_turn: bool) -> PlayerSnapshot {
        let game_id = Uuid::from_u128(1);
        let viewer = Uuid::from_u128(101);
        let opp = Uuid::from_u128(102);
        serde_json::from_value(json!({
            "basis": {
                "gameId": game_id,
                "contextId": Uuid::from_u128(2),
                "epoch": "0",
                "revision": "5"
            },
            "viewerSeatId": viewer,
            "throughEventSequence": "5",
            "turn": {
                "number": "3",
                "phase": phase,
                "step": step,
                "activeSeatIds": [if own_turn { viewer } else { opp }],
                "prioritySeatIds": [viewer]
            },
            "players": [],
            "zones": [],
            "visibleObjects": [],
            "stack": [],
            "decisions": []
        }))
        .expect("valid sample snapshot")
    }

    #[test]
    fn effort_routing_scales_down_routine_and_preserves_critical() {
        assert_eq!(
            effort_for_complexity(
                AiTier::Advanced,
                ReasoningEffort::XHigh,
                DecisionComplexity::Critical
            ),
            ReasoningEffort::XHigh
        );
        assert_eq!(
            effort_for_complexity(
                AiTier::Advanced,
                ReasoningEffort::XHigh,
                DecisionComplexity::Standard
            ),
            ReasoningEffort::High
        );
        assert_eq!(
            effort_for_complexity(
                AiTier::Advanced,
                ReasoningEffort::XHigh,
                DecisionComplexity::Routine
            ),
            ReasoningEffort::Medium
        );
        assert_eq!(
            effort_for_complexity(
                AiTier::Normal,
                ReasoningEffort::Medium,
                DecisionComplexity::Routine
            ),
            ReasoningEffort::Low
        );
        // Never escalates past base_effort
        assert_eq!(
            effort_for_complexity(
                AiTier::Advanced,
                ReasoningEffort::Low,
                DecisionComplexity::Critical
            ),
            ReasoningEffort::Low
        );
    }

    #[test]
    fn triage_gate_skips_own_main_and_fails_open_on_bad_json() {
        let mut aff = PriorityAffordances::default();
        aff.has_any_legal_non_pass = true;
        aff.basic_actions.push(PlayerAction::PlayLand {
            source: PlayerHandle::try_from(format!("n1.{}", Uuid::from_u128(9))).unwrap(),
        });

        let own_main = sample_snapshot("precombat-main", "precombat-main", true);
        assert!(!JevTriageGate::is_eligible(&own_main, &aff));

        let opp_main = sample_snapshot("precombat-main", "precombat-main", false);
        assert!(JevTriageGate::is_eligible(&opp_main, &aff));

        // Explicit pass reply -> Pass
        let pass_provider: Arc<dyn AiDecisionProvider> = Arc::new(StaticScriptedProvider::new(
            vec![r#"{"wake":false,"complexity":"routine"}"#.to_owned()],
            r#"{"wake":true,"complexity":"standard"}"#.to_owned(),
        ));
        let gate = JevTriageGate::new(
            pass_provider,
            JevTriageConfig {
                model: "jev-test".into(),
                effort: ReasoningEffort::Low,
            },
        );
        assert_eq!(gate.evaluate(&opp_main, &aff), TriageDecision::Pass);

        // Malformed reply -> fails open to Wake!
        let bad_provider: Arc<dyn AiDecisionProvider> = Arc::new(StaticScriptedProvider::new(
            vec!["not-json".to_owned()],
            "not-json".to_owned(),
        ));
        let bad_gate = JevTriageGate::new(
            bad_provider,
            JevTriageConfig {
                model: "jev-test".into(),
                effort: ReasoningEffort::Low,
            },
        );
        assert!(matches!(
            bad_gate.evaluate(&opp_main, &aff),
            TriageDecision::Wake(_)
        ));
    }
}
