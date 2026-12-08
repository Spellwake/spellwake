//! Deterministic priority affordance probing, optimal auto-tapping, and safe
//! boundary fallbacks for Spellwake's native Rust AI runtime.
//!
//! Delegates all priority probing and mana solving to the single authoritative
//! `crate::native_game::legal_surface` module shared with Frontend UI projection.
use super::compact::AiActionPlan;
use crate::{
    native_game::NativeScope,
    player_wire::{
        PlayerAction, PlayerBasis, PlayerCommand, PlayerHandle, PlayerObjectIdentity,
        PlayerSnapshot, PlayerTarget,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub use crate::native_game::legal_surface::{
    CastableSpell, HybridPip, LegalActionSurface, LegalLandPlay, MAX_CAST_BATCH_TAPS, ManaPlan,
    ManaProduction, ManaSourceInfo, ParsedManaCost, PlannedTap, build_payment_from_pool,
    current_mana_pool, mana_color_name, max_affordable_x, probe_legal_surface, solve_mana_for_cost,
    solve_mana_plan,
};

/// Verified legal priority affordances computed on the exact current `NativeScope`.
#[derive(Default, Clone)]
pub struct PriorityAffordances {
    /// Legal land plays and `ActivateMana` basic actions (compatible with `compact_prompt`).
    pub basic_actions: Vec<PlayerAction>,
    /// Verified untapped mana sources annotated with exact production, creature, and snow flags.
    pub mana_sources: Vec<ManaSourceInfo>,
    /// Hand object handles verified legal to cast right now (with current pool + auto-tap).
    pub castable_hand: Vec<PlayerHandle>,
    /// Detailed castable spells across ALL legal zones including verified legal targets.
    pub castable_spells: Vec<CastableSpell>,
    /// Non-mana activated abilities `(source, ability)` across ALL zones verified legal right now.
    pub activatable_abilities: Vec<(PlayerHandle, PlayerHandle)>,
    /// Verified legal special actions & complex activations (Foretell, Plot, Suspend, Cycle,
    /// Ninjutsu, Transmute, TurnFaceUp, CastFaceDown, Crew/Saddle/Station, CostObjects, Emblems).
    pub special_actions: Vec<PlayerAction>,
    /// Sound boolean: `true` whenever ANY non-pass priority action is legal right now.
    pub has_any_legal_non_pass: bool,
}

impl PriorityAffordances {
    /// Project an authoritative `LegalActionSurface` into `PriorityAffordances` without re-probing.
    pub fn from_legal_surface(surface: &LegalActionSurface) -> Self {
        Self {
            basic_actions: surface.basic_actions.clone(),
            mana_sources: surface.mana_sources.clone(),
            castable_hand: surface.castable_hand.clone(),
            castable_spells: surface.castable_spells.clone(),
            activatable_abilities: surface.activatable_abilities.clone(),
            special_actions: surface.special_actions.clone(),
            has_any_legal_non_pass: surface.has_any_legal_non_pass,
        }
    }

    /// Returns `true` if at least one legal non-pass priority play exists right now.
    ///
    /// Note: tapping lands for mana alone is NOT a meaningful standalone play when no
    /// land play, castable spell, non-mana activated ability, or special action is available.
    pub fn has_non_pass_play(&self) -> bool {
        if self.has_any_legal_non_pass {
            return true;
        }
        let has_land_play = self.basic_actions.iter().any(|a| {
            matches!(
                a,
                PlayerAction::PlayLand { .. }
                    | PlayerAction::PlayLandWithEntryColor { .. }
                    | PlayerAction::PlayLandWithEntryReveal { .. }
            )
        });
        has_land_play
            || !self.castable_hand.is_empty()
            || !self.castable_spells.is_empty()
            || !self.activatable_abilities.is_empty()
            || !self.special_actions.is_empty()
    }

    /// Aggregate currently available mana (pool + verified untapped mana sources) by color.
    pub fn available_mana_counts(&self, snapshot: &PlayerSnapshot) -> BTreeMap<&'static str, u32> {
        let surface = LegalActionSurface {
            mana_sources: self.mana_sources.clone(),
            ..LegalActionSurface::default()
        };
        surface.available_mana_counts(snapshot)
    }
}

impl From<LegalActionSurface> for PriorityAffordances {
    fn from(surface: LegalActionSurface) -> Self {
        Self {
            basic_actions: surface.basic_actions,
            mana_sources: surface.mana_sources,
            castable_hand: surface.castable_hand,
            castable_spells: surface.castable_spells,
            activatable_abilities: surface.activatable_abilities,
            special_actions: surface.special_actions,
            has_any_legal_non_pass: surface.has_any_legal_non_pass,
        }
    }
}

/// Probe every verified legal priority affordance on the exact current `NativeScope`
/// via the authoritative full-zone `probe_legal_surface` prober.
pub fn probe_priority_affordances(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
) -> PriorityAffordances {
    PriorityAffordances::from(probe_legal_surface(scope, snapshot))
}

/// Automatically tap lands/mana sources and populate `PlayerPayment` when the AI emits
/// a `CastUntargeted` / `CastTargeted` (or a `CastBatch` missing `payment`) without
/// having pre-tapped enough mana into `mana_pool`.
pub fn auto_tap_plan(
    plan: AiActionPlan,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
    basis: &PlayerBasis,
) -> AiActionPlan {
    match plan {
        AiActionPlan::Single(mut cmd) => {
            let source_handle = match &cmd.action {
                PlayerAction::CastUntargeted { source, .. }
                | PlayerAction::CastTargeted { source, .. } => Some(source.clone()),
                _ => None,
            };
            let Some(source_handle) = source_handle else {
                return AiActionPlan::Single(cmd);
            };
            let Some(obj) = snapshot
                .visible_objects
                .iter()
                .find(|o| o.handle == source_handle)
            else {
                return AiActionPlan::Single(cmd);
            };
            let cost = object_mana_cost(&obj.identity);
            if cost.total() == 0 && cost.hybrid.is_empty() {
                return AiActionPlan::Single(cmd);
            }
            let Some(mana_plan) = solve_mana_plan(&cost, snapshot, mana_sources) else {
                return AiActionPlan::Single(cmd);
            };
            // Atomic cast batches cannot auto-answer `ChooseColor` decisions mid-batch;
            // only emit a cast batch when taps are deterministic fixed mana abilities.
            if mana_plan.requires_color_choice {
                return AiActionPlan::Single(cmd);
            }
            match &mut cmd.action {
                PlayerAction::CastUntargeted { payment: p, .. }
                | PlayerAction::CastTargeted { payment: p, .. } => {
                    if let Some(existing) = p.as_mut() {
                        existing.spend = mana_plan.payment.spend.clone();
                    } else {
                        *p = Some(mana_plan.payment.clone());
                    }
                }
                _ => {}
            }
            let taps = mana_plan.tap_actions();
            if taps.is_empty() {
                AiActionPlan::Single(cmd)
            } else {
                let mut cmds = Vec::with_capacity(taps.len() + 1);
                for tap in taps {
                    cmds.push(PlayerCommand {
                        request_id: Uuid::new_v4(),
                        basis: basis.clone(),
                        action: tap,
                    });
                }
                cmds.push(*cmd);
                AiActionPlan::CastBatch(cmds)
            }
        }
        AiActionPlan::CastBatch(mut cmds) => {
            // If the model emitted an explicit cast-batch with `payment: null`, synthesize payment.
            if let Some((last, taps)) = cmds.split_last_mut() {
                let needs_payment = matches!(
                    &last.action,
                    PlayerAction::CastUntargeted { payment: None, .. }
                        | PlayerAction::CastTargeted { payment: None, .. }
                );
                if needs_payment {
                    let src_handle = match &last.action {
                        PlayerAction::CastUntargeted { source, .. }
                        | PlayerAction::CastTargeted { source, .. } => Some(source.clone()),
                        _ => None,
                    };
                    if let Some(sh) = src_handle
                        && let Some(obj) = snapshot.visible_objects.iter().find(|o| o.handle == sh)
                    {
                        let cost = object_mana_cost(&obj.identity);
                        // Build payment from existing mana pool + the tapped sources in the batch.
                        let mut pool = current_mana_pool(snapshot);
                        for tap_cmd in taps.iter() {
                            if let PlayerAction::ActivateMana { source, ability } = &tap_cmd.action
                                && let Some(info) = mana_sources
                                    .iter()
                                    .find(|m| &m.source == source && &m.ability == ability)
                            {
                                match &info.production {
                                    ManaProduction::Fixed(bundle) => {
                                        for (&color, &amt) in bundle {
                                            *pool.entry(color).or_insert(0) += amt;
                                        }
                                    }
                                    ManaProduction::ChooseColor { amount, colors } => {
                                        if let Some(&color) = colors.iter().next() {
                                            *pool.entry(color).or_insert(0) += *amount;
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(payment) = build_payment_from_pool(&cost, &pool) {
                            match &mut last.action {
                                PlayerAction::CastUntargeted { payment: p, .. }
                                | PlayerAction::CastTargeted { payment: p, .. } => {
                                    *p = Some(payment);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            AiActionPlan::CastBatch(cmds)
        }
    }
}

/// Produce an actionable, model-readable diagnostic when an AI action is rejected
/// by the native engine (for example, pointing out exact legal targets for a targeted spell).
pub fn diagnose_rejection(
    plan: &AiActionPlan,
    affordances: &PriorityAffordances,
    codec: &super::compact::HandleCodec,
    raw_err: &str,
) -> String {
    let final_action = match plan {
        AiActionPlan::Single(cmd) => &cmd.action,
        AiActionPlan::CastBatch(cmds) => match cmds.last() {
            Some(c) => &c.action,
            None => return format!("native engine rejected empty batch ({raw_err})"),
        },
    };
    if let PlayerAction::CastTargeted { source, target, .. } = final_action {
        let short_src = codec.short_of(source.as_str()).unwrap_or(source.as_str());
        if let Some(sp) = affordances
            .castable_spells
            .iter()
            .find(|s| &s.source == source)
        {
            if !sp.legal_targets.contains(target) {
                let legal: Vec<String> = sp
                    .legal_targets
                    .iter()
                    .filter_map(|t| match t {
                        PlayerTarget::Seat { seat_id } => codec
                            .short_of(&seat_id.to_string())
                            .map(|s| format!("\"{s}\"")),
                        PlayerTarget::Object { handle } => {
                            codec.short_of(handle.as_str()).map(|s| format!("\"{s}\""))
                        }
                        PlayerTarget::Stack { handle } => {
                            codec.short_of(handle.as_str()).map(|s| format!("\"{s}\""))
                        }
                    })
                    .collect();
                return format!(
                    "ILLEGAL TARGET for {short_src}: pass one of its verified legal target handles ONLY: [{}].",
                    legal.join(", ")
                );
            }
        } else {
            return format!(
                "{short_src} is NOT in can_cast right now (cannot be cast here). Choose a card from can_cast or pass."
            );
        }
    }
    if let PlayerAction::CastUntargeted { source, .. } = final_action {
        let short_src = codec.short_of(source.as_str()).unwrap_or(source.as_str());
        if let Some(sp) = affordances
            .castable_spells
            .iter()
            .find(|s| &s.source == source)
            && !sp.untargeted
        {
            return format!(
                "{short_src} requires a target; use kind \"cast-targeted\" with one of its targets from can_cast."
            );
        }
    }
    format!(
        "native engine rejected action ({raw_err}). Check can_cast/can_play_lands, target legality, and decisions[0].domain; pass if no legal play."
    )
}

/// Build a safe, minimal deterministic fallback command when all retries exhaust so a live
/// match can never soft-lock.
pub fn fallback_command(snapshot: &PlayerSnapshot) -> Option<PlayerCommand> {
    if snapshot.decisions.is_empty() {
        return Some(PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: snapshot.basis.clone(),
            action: PlayerAction::Pass {},
        });
    }
    let raw = serde_json::to_value(&snapshot.decisions[0]).ok()?;
    let decision = raw
        .get("decision")
        .or_else(|| raw.get("handle"))
        .and_then(Value::as_str)?;
    let domain = raw.get("domain")?;
    let domain_kind = domain.get("kind").and_then(Value::as_str).unwrap_or("");
    let response = match domain_kind {
        "options" | "option" => {
            let opt = domain
                .get("options")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|o| o.get("handle"))
                .and_then(Value::as_str)?;
            json!({ "kind": "option", "option": opt })
        }
        "attackers" => json!({ "kind": "attackers", "assignments": [] }),
        "blockers" => json!({ "kind": "blockers", "assignments": [] }),
        "objects" => {
            let min = domain
                .get("minimum")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let objs: Vec<Value> = domain
                .get("candidates")
                .or_else(|| domain.get("objects"))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .take(min)
                        .filter_map(|v| {
                            v.as_str()
                                .or_else(|| v.get("handle").and_then(Value::as_str))
                        })
                        .map(|s| Value::String(s.to_owned()))
                        .collect()
                })
                .unwrap_or_default();
            json!({ "kind": "objects", "objects": objs })
        }
        "payment" | "optional-payment" => json!({ "kind": "decline" }),
        _ => return None,
    };
    let action_val = json!({
        "kind": "choose",
        "decision": decision,
        "response": response,
    });
    let action: PlayerAction = serde_json::from_value(action_val).ok()?;
    let cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: snapshot.basis.clone(),
        action,
    };
    cmd.validate().ok()?;
    Some(cmd)
}

fn object_mana_cost(identity: &PlayerObjectIdentity) -> ParsedManaCost {
    match identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => characteristics
            .mana_cost
            .as_deref()
            .map(ParsedManaCost::parse)
            .unwrap_or_default(),
        PlayerObjectIdentity::Concealed {} => ParsedManaCost::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_wire::ManaColor;

    #[test]
    fn parses_standard_mana_costs() {
        let c = ParsedManaCost::parse("{2}{R}{R}");
        assert_eq!(c.generic, 2);
        assert_eq!(c.colored.get(&ManaColor::Red), Some(&2));
        assert_eq!(c.total(), 4);

        let g = ParsedManaCost::parse("{G}");
        assert_eq!(g.generic, 0);
        assert_eq!(g.colored.get(&ManaColor::Green), Some(&1));
        assert_eq!(g.total(), 1);
    }
}
