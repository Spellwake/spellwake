//! Fast triage gating (TypeSafe AI Jev `jev-1.16.0`) and deterministic dynamic effort routing.
//!
//! Two complementary layers keep games snappy and conserve session-quota budgets without
//! sacrificing competitive Magic play:
//! 1. **Deterministic Effort Router (`classify_boundary_complexity`)**: runs in <1 ms with
//!    zero model calls, scaling reasoning effort down on trivial boundaries (e.g. a lone
//!    land drop on an empty board) while preserving full tier effort (`high`/`xhigh`) on
//!    combat, stack battles, lethal windows, mulligans, and complex decisions.
//! 2. **TypeSafe System One Jev Gate (`JevTriageGate`)**: calls TypeSafe AI's non-autoregressive
//!    System One classifier (`jev-1.16.0` at `https://api.typesafe.ai/v1/systemone`, ~70–300 ms,
//!    zero output tokens, calibrated choice probabilities) strictly on empty-stack non-main
//!    priority windows when the seat holds instant-speed plays.
//!    Operates strictly **fail-open**: any error, timeout, malformed reply, or pass probability
//!    below `min_pass_confidence` (default `0.85`) immediately wakes the main strategy model so
//!    opponents can never sneak plays past the AI. Supports an optional LLM fallback gate when
//!    `TYPESAFE_API_KEY` is not configured.

use super::{
    affordances::PriorityAffordances,
    provider::{AiDecisionProvider, AiModelRequest, ReasoningEffort},
    quota::AiTier,
};
use crate::player_wire::{
    DecisionKind, PlayerCardType, PlayerObjectIdentity, PlayerPhase, PlayerSnapshot, PlayerStep,
    PlayerZoneKind,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// Canonical TypeSafe AI System One endpoint for Jev.
pub const DEFAULT_JEV_SYSTEMONE_URL: &str = "https://api.typesafe.ai/v1/systemone";

/// Latest LTSafe TypeSafe Jev model version.
pub const DEFAULT_JEV_MODEL: &str = "jev-1.16.0";

/// Minimum calibrated probability for `"pass"` required before Jev skips a main-model call.
/// Anything below this threshold fails open and wakes the main strategy AI.
pub const DEFAULT_JEV_MIN_PASS_CONFIDENCE: f64 = 0.85;

/// Bounded HTTP timeout for TypeSafe Jev requests (typical latency: 70–300 ms).
pub const DEFAULT_JEV_TIMEOUT: Duration = Duration::from_secs(3);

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
        (AiTier::Advanced, DecisionComplexity::Routine) => ReasoningEffort::Low,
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

/// Configuration for TypeSafe AI System One Jev (`jev-1.16.0`).
#[derive(Debug, Clone)]
pub struct JevSystemOneConfig {
    pub api_key: String,
    pub endpoint: String,
    pub model: String,
    pub min_pass_confidence: f64,
    pub timeout: Duration,
}

impl JevSystemOneConfig {
    /// Load TypeSafe Jev configuration from environment variables:
    /// - `TYPESAFE_API_KEY` or `SPELLWAKE_AI_TYPESAFE_API_KEY` (auto-enables real Jev)
    /// - `SPELLWAKE_AI_JEV_MODEL` (default: `jev-1.16.0`)
    /// - `SPELLWAKE_AI_JEV_BASE_URL` (default: `https://api.typesafe.ai/v1/systemone`)
    /// - `SPELLWAKE_AI_JEV_MIN_PASS_CONFIDENCE` (default: `0.85`, clamped to `0.50..=0.99`)
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let enabled_var = std::env::var("SPELLWAKE_AI_TRIAGE_ENABLED")
            .ok()
            .map(|v| v.trim().to_ascii_lowercase());
        if matches!(enabled_var.as_deref(), Some("0" | "false" | "no" | "off")) {
            return None;
        }
        let api_key = std::env::var("SPELLWAKE_AI_TYPESAFE_API_KEY")
            .ok()
            .or_else(|| std::env::var("TYPESAFE_API_KEY").ok())
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())?;
        let endpoint = std::env::var("SPELLWAKE_AI_JEV_BASE_URL")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_JEV_SYSTEMONE_URL.to_owned());
        let model = std::env::var("SPELLWAKE_AI_JEV_MODEL")
            .ok()
            .or_else(|| std::env::var("SPELLWAKE_AI_TRIAGE_MODEL").ok())
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_JEV_MODEL.to_owned());
        let min_pass_confidence = std::env::var("SPELLWAKE_AI_JEV_MIN_PASS_CONFIDENCE")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(DEFAULT_JEV_MIN_PASS_CONFIDENCE)
            .clamp(0.50, 0.99);
        Some(Self {
            api_key,
            endpoint,
            model,
            min_pass_confidence,
            timeout: DEFAULT_JEV_TIMEOUT,
        })
    }
}

/// Configuration for the optional LLM fallback triage gate (used only when
/// `TYPESAFE_API_KEY` is not set and an LLM triage model is explicitly requested).
#[derive(Debug, Clone)]
pub struct JevTriageConfig {
    pub model: String,
    pub effort: ReasoningEffort,
}

impl JevTriageConfig {
    /// Load LLM fallback triage configuration from environment variables:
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

/// Detailed telemetry returned by a TypeSafe System One Jev evaluation (used by benchmarks).
#[derive(Debug, Clone)]
pub struct JevEvalOutcome {
    pub decision: TriageDecision,
    pub model: String,
    pub pass_probability: Option<f64>,
    pub confidence: Option<f64>,
    pub latency_ms: u64,
    pub input_tokens: u64,
    pub raw_json: String,
}

enum JevTriageBackend {
    TypeSafeSystemOne {
        client: reqwest::blocking::Client,
        config: JevSystemOneConfig,
    },
    LlmFallback {
        provider: Arc<dyn AiDecisionProvider>,
        config: JevTriageConfig,
    },
}

/// Fast fail-open priority triage gate backed by TypeSafe AI Jev (`jev-1.16.0`)
/// or an optional fallback LLM provider.
pub struct JevTriageGate {
    backend: JevTriageBackend,
}

#[derive(Deserialize)]
struct TriageReply {
    wake: bool,
    #[serde(default)]
    complexity: Option<String>,
}

#[derive(Deserialize)]
struct SystemOneChoiceAnswer {
    #[serde(rename = "type")]
    kind: String,
    choice: String,
    confidence: f64,
    #[serde(default)]
    probabilities: BTreeMap<String, f64>,
}

#[derive(Deserialize)]
struct SystemOneUsage {
    #[serde(default)]
    input_tokens: u64,
}

#[derive(Deserialize)]
struct SystemOneResponse {
    model: String,
    answers: BTreeMap<String, SystemOneChoiceAnswer>,
    #[serde(default)]
    usage: Option<SystemOneUsage>,
}

/// Build the canonical TypeSafe System One JSON request payload for a priority window.
#[must_use]
pub fn build_jev_systemone_request(
    snapshot: &PlayerSnapshot,
    affordances: &PriorityAffordances,
    model: &str,
) -> Value {
    let summary = build_triage_summary(snapshot, affordances);
    let state = serde_json::to_string(&summary).unwrap_or_else(|_| "{}".to_owned());
    json!({
        "state": state,
        "model": model,
        "questions": {
            "wake": {
                "type": "choice",
                "instructions": "Decide whether the main Magic: The Gathering strategy AI should wake up to consider acting right now, or whether passing priority immediately has zero tactical downside.",
                "criteria": {
                    "wake": "Wake the main AI whenever there is ANY plausible tactical reason to act right now: a spell or ability on the stack to counter or respond to, combat priority where a trick/removal/flash creature could matter, opponent's end step with instant burn/draw/mana sinks, low life or lethal math, or any chance an opponent could sneak a play past you.",
                    "pass": "Passing priority right now has clearly zero tactical downside: empty stack outside combat (such as upkeep, draw step, or a quiet main phase before anything is cast or declared) when your only castable instants are purely reactive (counterspells, temporary +X/+X combat pump tricks with no combat happening) or burn/draw best saved for later in the turn."
                }
            },
            "complexity": {
                "type": "choice",
                "instructions": "Estimate the tactical complexity of this Magic: The Gathering priority window if the main AI wakes.",
                "criteria": {
                    "routine": "Simple, low-stakes boundary with an obvious pass or a single routine play.",
                    "standard": "Normal Magic decision requiring moderate tactical evaluation.",
                    "critical": "High-stakes stack battle, combat trick or removal math, lethal window, or game-swinging timing."
                }
            }
        }
    })
}

impl JevTriageGate {
    /// Construct a fail-open Jev gate backed by real TypeSafe AI System One (`jev-1.16.0`).
    pub fn new_typesafe(config: JevSystemOneConfig) -> Option<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(config.timeout)
            .build()
            .ok()?;
        Some(Self {
            backend: JevTriageBackend::TypeSafeSystemOne { client, config },
        })
    }

    /// Construct a fail-open triage gate backed by an `AiDecisionProvider` fallback.
    pub fn new(provider: Arc<dyn AiDecisionProvider>, config: JevTriageConfig) -> Self {
        Self {
            backend: JevTriageBackend::LlmFallback { provider, config },
        }
    }

    /// Build the active triage gate from environment variables:
    /// prefers real TypeSafe AI System One (`TYPESAFE_API_KEY`, `jev-1.16.0`) whenever
    /// configured, falling back to `JevTriageConfig::from_env()` over `fallback_provider`.
    #[must_use]
    pub fn from_env(fallback_provider: Arc<dyn AiDecisionProvider>) -> Option<Self> {
        if let Some(ts_cfg) = JevSystemOneConfig::from_env() {
            return Self::new_typesafe(ts_cfg);
        }
        JevTriageConfig::from_env().map(|cfg| Self::new(fallback_provider, cfg))
    }

    /// Configured Jev triage model name.
    pub fn model(&self) -> &str {
        match &self.backend {
            JevTriageBackend::TypeSafeSystemOne { config, .. } => &config.model,
            JevTriageBackend::LlmFallback { config, .. } => &config.model,
        }
    }

    /// Returns `true` if this boundary is eligible for fast triage gating.
    ///
    /// Never gates required decisions or the seat's own main phases so the main model
    /// always retains full strategic control over mulligans, combat choices, and main-phase
    /// development. Also bypasses Jev directly to the main model on obvious-wake windows
    /// (non-empty stack, combat priority, or opponent's end step) where waking is ~100%
    /// expected, avoiding serial triage latency on high-action turns while still filtering
    /// empty-stack upkeep/draw/opponent-main windows.
    #[must_use]
    pub fn is_eligible(snapshot: &PlayerSnapshot, affordances: &PriorityAffordances) -> bool {
        if !snapshot.decisions.is_empty() || !affordances.has_non_pass_play() {
            return false;
        }
        if !snapshot.stack.is_empty() {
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
        let is_combat = turn.phase == PlayerPhase::Combat;
        let is_opp_end =
            !is_own_turn && turn.phase == PlayerPhase::Ending && turn.step == PlayerStep::End;
        // Gate empty-stack opponent main / upkeep / draw / own end windows; wake directly on
        // own main, combat, stack battles, and opponent's end step.
        !(is_own_turn && is_main) && !is_combat && !is_opp_end
    }

    /// Evaluate whether the main model should wake on this priority window.
    ///
    /// Strictly **fail-open**: any provider error, timeout, malformed JSON, or low pass
    /// confidence immediately returns `TriageDecision::Wake(fallback_complexity)`.
    pub fn evaluate(
        &self,
        snapshot: &PlayerSnapshot,
        affordances: &PriorityAffordances,
    ) -> TriageDecision {
        let fallback_complexity = classify_boundary_complexity(snapshot, affordances);
        if !Self::is_eligible(snapshot, affordances) {
            return TriageDecision::Wake(fallback_complexity);
        }
        self.evaluate_unfiltered(snapshot, affordances).decision
    }

    /// Evaluate a priority window directly through the configured Jev backend without
    /// applying the `is_eligible` filter (used by both `evaluate()` and `--eval-triage`
    /// benchmarks). Strictly **fail-open** on errors, timeouts, or uncertain probabilities.
    pub fn evaluate_unfiltered(
        &self,
        snapshot: &PlayerSnapshot,
        affordances: &PriorityAffordances,
    ) -> JevEvalOutcome {
        let fallback_complexity = classify_boundary_complexity(snapshot, affordances);
        let started = Instant::now();
        match &self.backend {
            JevTriageBackend::TypeSafeSystemOne { client, config } => {
                let body = build_jev_systemone_request(snapshot, affordances, &config.model);
                let resp = match client
                    .post(&config.endpoint)
                    .bearer_auth(&config.api_key)
                    .json(&body)
                    .send()
                {
                    Ok(r) => r,
                    Err(_) => {
                        return JevEvalOutcome {
                            decision: TriageDecision::Wake(fallback_complexity),
                            model: config.model.clone(),
                            pass_probability: None,
                            confidence: None,
                            latency_ms: u64::try_from(started.elapsed().as_millis())
                                .unwrap_or(u64::MAX),
                            input_tokens: 0,
                            raw_json: String::new(),
                        };
                    }
                };
                let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                if !resp.status().is_success() {
                    return JevEvalOutcome {
                        decision: TriageDecision::Wake(fallback_complexity),
                        model: config.model.clone(),
                        pass_probability: None,
                        confidence: None,
                        latency_ms,
                        input_tokens: 0,
                        raw_json: String::new(),
                    };
                }
                let raw_json = resp.text().unwrap_or_default();
                let Ok(parsed) = serde_json::from_str::<SystemOneResponse>(&raw_json) else {
                    return JevEvalOutcome {
                        decision: TriageDecision::Wake(fallback_complexity),
                        model: config.model.clone(),
                        pass_probability: None,
                        confidence: None,
                        latency_ms,
                        input_tokens: 0,
                        raw_json,
                    };
                };
                let input_tokens = parsed.usage.map_or(0, |u| u.input_tokens);
                let Some(wake_ans) = parsed.answers.get("wake") else {
                    return JevEvalOutcome {
                        decision: TriageDecision::Wake(fallback_complexity),
                        model: parsed.model,
                        pass_probability: None,
                        confidence: None,
                        latency_ms,
                        input_tokens,
                        raw_json,
                    };
                };
                if wake_ans.kind != "choice" {
                    return JevEvalOutcome {
                        decision: TriageDecision::Wake(fallback_complexity),
                        model: parsed.model,
                        pass_probability: None,
                        confidence: None,
                        latency_ms,
                        input_tokens,
                        raw_json,
                    };
                }
                let pass_prob = wake_ans.probabilities.get("pass").copied().unwrap_or(
                    if wake_ans.choice == "pass" {
                        wake_ans.confidence
                    } else {
                        1.0 - wake_ans.confidence
                    },
                );
                let complexity = parsed
                    .answers
                    .get("complexity")
                    .and_then(|c| DecisionComplexity::parse(&c.choice))
                    .unwrap_or(fallback_complexity);

                // Strictly fail-open: only pass if Jev explicitly picks "pass" AND its
                // calibrated `probabilities["pass"]` clears `min_pass_confidence`.
                // Note: TypeSafe System One's top-level `confidence` is the margin
                // `P(top1) - P(top2)`, not `P(choice)`, so threshold directly on `pass_prob`.
                let decision =
                    if wake_ans.choice == "pass" && pass_prob >= config.min_pass_confidence {
                        TriageDecision::Pass
                    } else {
                        TriageDecision::Wake(complexity)
                    };
                JevEvalOutcome {
                    decision,
                    model: parsed.model,
                    pass_probability: Some(pass_prob),
                    confidence: Some(wake_ans.confidence),
                    latency_ms,
                    input_tokens,
                    raw_json,
                }
            }
            JevTriageBackend::LlmFallback { provider, config } => {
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
                    effort_override: Some(config.effort),
                    model_override: Some(config.model.clone()),
                    images: Vec::new(),
                };
                let Ok(resp) = provider.decide(&req) else {
                    return JevEvalOutcome {
                        decision: TriageDecision::Wake(fallback_complexity),
                        model: config.model.clone(),
                        pass_probability: None,
                        confidence: None,
                        latency_ms: u64::try_from(started.elapsed().as_millis())
                            .unwrap_or(u64::MAX),
                        input_tokens: 0,
                        raw_json: String::new(),
                    };
                };
                let Ok(parsed) = serde_json::from_str::<TriageReply>(&resp.raw_json) else {
                    return JevEvalOutcome {
                        decision: TriageDecision::Wake(fallback_complexity),
                        model: resp.model,
                        pass_probability: None,
                        confidence: None,
                        latency_ms: resp.latency_ms,
                        input_tokens: resp.usage.input_tokens,
                        raw_json: resp.raw_json,
                    };
                };
                let decision = if !parsed.wake {
                    TriageDecision::Pass
                } else {
                    let complexity = parsed
                        .complexity
                        .as_deref()
                        .and_then(DecisionComplexity::parse)
                        .unwrap_or(fallback_complexity);
                    TriageDecision::Wake(complexity)
                };
                JevEvalOutcome {
                    decision,
                    model: resp.model,
                    pass_probability: None,
                    confidence: None,
                    latency_ms: resp.latency_ms,
                    input_tokens: resp.usage.input_tokens,
                    raw_json: resp.raw_json,
                }
            }
        }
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

    let obj_summary = |handle: &crate::player_wire::PlayerHandle| -> String {
        snapshot
            .visible_objects
            .iter()
            .find(|o| &o.handle == handle)
            .and_then(|o| match &o.identity {
                PlayerObjectIdentity::Known {
                    characteristics, ..
                } => {
                    let cost = characteristics.mana_cost.as_deref().unwrap_or("");
                    let rules = characteristics.rules_text.trim();
                    let short_rules: String = rules.chars().take(140).collect();
                    if short_rules.is_empty() {
                        Some(format!(
                            "{} ({})",
                            characteristics.name, characteristics.type_line
                        ))
                    } else if cost.is_empty() {
                        Some(format!(
                            "{} ({}): {}",
                            characteristics.name, characteristics.type_line, short_rules
                        ))
                    } else {
                        Some(format!(
                            "{} ({}, {}): {}",
                            characteristics.name, cost, characteristics.type_line, short_rules
                        ))
                    }
                }
                PlayerObjectIdentity::Concealed {} => None,
            })
            .unwrap_or_else(|| "Unknown".to_owned())
    };

    let castable: Vec<String> = if !affordances.castable_spells.is_empty() {
        affordances
            .castable_spells
            .iter()
            .map(|sp| obj_summary(&sp.source))
            .collect()
    } else {
        affordances.castable_hand.iter().map(obj_summary).collect()
    };
    let activatable: Vec<String> = affordances
        .activatable_abilities
        .iter()
        .map(|(src, _)| obj_summary(src))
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
            ReasoningEffort::Low
        );
        assert_eq!(
            effort_for_complexity(
                AiTier::Advanced,
                ReasoningEffort::Medium,
                DecisionComplexity::Standard
            ),
            ReasoningEffort::Medium
        );
        assert_eq!(
            effort_for_complexity(
                AiTier::Advanced,
                ReasoningEffort::Medium,
                DecisionComplexity::Routine
            ),
            ReasoningEffort::Low
        );
        assert_eq!(
            effort_for_complexity(
                AiTier::Normal,
                ReasoningEffort::Medium,
                DecisionComplexity::Routine
            ),
            ReasoningEffort::Low
        );
        assert_eq!(
            effort_for_complexity(
                AiTier::Normal,
                ReasoningEffort::Low,
                DecisionComplexity::Critical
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
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.basic_actions.push(PlayerAction::PlayLand {
            source: PlayerHandle::try_from(format!("n1.{}", Uuid::from_u128(9))).unwrap(),
        });

        let own_main = sample_snapshot("precombat-main", "precombat-main", true);
        assert!(!JevTriageGate::is_eligible(&own_main, &aff));

        let opp_main = sample_snapshot("precombat-main", "precombat-main", false);
        assert!(JevTriageGate::is_eligible(&opp_main, &aff));

        let opp_upkeep = sample_snapshot("beginning", "upkeep", false);
        assert!(JevTriageGate::is_eligible(&opp_upkeep, &aff));

        // Obvious-wake bypasses: combat, opponent end step, and non-empty stack skip Jev directly.
        let opp_combat = sample_snapshot("combat", "declare-attackers", false);
        assert!(!JevTriageGate::is_eligible(&opp_combat, &aff));

        let opp_end = sample_snapshot("ending", "end", false);
        assert!(!JevTriageGate::is_eligible(&opp_end, &aff));

        let mut opp_main_with_stack = opp_main.clone();
        opp_main_with_stack.stack.push(
            serde_json::from_value(json!({
                "handle": format!("n1.{}", Uuid::from_u128(55)),
                "controllerSeatId": Uuid::from_u128(102),
                "sourceObject": null,
                "label": "Serra Angel",
                "targets": [],
                "unavailableTargets": "0"
            }))
            .expect("valid stack entry"),
        );
        assert!(!JevTriageGate::is_eligible(&opp_main_with_stack, &aff));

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

    #[test]
    fn typesafe_systemone_jev_enforces_confidence_threshold_and_fails_open() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let responses = vec![
            // 1. High-confidence pass (0.94 >= 0.85) -> Pass
            (
                200,
                json!({
                    "model": "jev-1.16.0",
                    "answers": {
                        "wake": {"type": "choice", "choice": "pass", "confidence": 0.94, "probabilities": {"pass": 0.94, "wake": 0.06}},
                        "complexity": {"type": "choice", "choice": "routine", "confidence": 0.91, "probabilities": {"routine": 0.91, "standard": 0.07, "critical": 0.02}}
                    },
                    "usage": {"input_tokens": 185, "output_tokens": 0}
                })
                .to_string(),
            ),
            // 2. Low-confidence pass (0.72 < 0.85) -> FAIL-OPEN Wake!
            (
                200,
                json!({
                    "model": "jev-1.16.0",
                    "answers": {
                        "wake": {"type": "choice", "choice": "pass", "confidence": 0.72, "probabilities": {"pass": 0.72, "wake": 0.28}},
                        "complexity": {"type": "choice", "choice": "standard", "confidence": 0.80, "probabilities": {"routine": 0.15, "standard": 0.80, "critical": 0.05}}
                    },
                    "usage": {"input_tokens": 190, "output_tokens": 0}
                })
                .to_string(),
            ),
            // 3. Upstream 503 -> FAIL-OPEN Wake!
            (503, r#"{"error":"overloaded"}"#.to_owned()),
        ];

        let server = std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).expect("read request");
                let req_str = String::from_utf8_lossy(&buf[..n]);
                assert!(req_str.contains("POST /v1/systemone"));
                assert!(
                    req_str
                        .to_ascii_lowercase()
                        .contains("authorization: bearer test-jev-key")
                );
                assert!(req_str.contains("\"model\":\"jev-1.16.0\""));
                let reply = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).expect("write response");
            }
        });

        let gate = JevTriageGate::new_typesafe(JevSystemOneConfig {
            api_key: "test-jev-key".into(),
            endpoint: format!("http://{addr}/v1/systemone"),
            model: DEFAULT_JEV_MODEL.into(),
            min_pass_confidence: 0.85,
            timeout: Duration::from_secs(3),
        })
        .expect("build typesafe gate");

        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.basic_actions.push(PlayerAction::PlayLand {
            source: PlayerHandle::try_from(format!("n1.{}", Uuid::from_u128(9))).unwrap(),
        });
        let opp_main = sample_snapshot("precombat-main", "precombat-main", false);

        // Call 1: 0.94 pass -> Pass
        assert_eq!(gate.evaluate(&opp_main, &aff), TriageDecision::Pass);
        // Call 2: 0.72 pass (< 0.85) -> Wake(Standard)
        assert_eq!(
            gate.evaluate(&opp_main, &aff),
            TriageDecision::Wake(DecisionComplexity::Standard)
        );
        // Call 3: HTTP 503 -> Fail-open Wake
        assert!(matches!(
            gate.evaluate(&opp_main, &aff),
            TriageDecision::Wake(_)
        ));
        server.join().expect("server thread");
    }
}
