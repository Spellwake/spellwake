//! Deterministic priority affordance probing, optimal auto-tapping, and safe
//! boundary fallbacks for Spellwake's native Rust AI runtime.
//!
//! Delegates all priority probing and mana solving to the single authoritative
//! `crate::native_game::legal_surface` module shared with Frontend UI projection.
use super::compact::AiActionPlan;
use crate::{
    native_game::NativeScope,
    player_wire::{
        AttackerAssignment, BlockerAssignment, CombatAllocation, DecisionKind, ManaColor,
        ManaSpend, PlayerAction, PlayerBasis, PlayerCastMode, PlayerChoice, PlayerCommand,
        PlayerDomain, PlayerHandle, PlayerImpulseMode, PlayerObjectIdentity, PlayerPayment,
        PlayerPromptDomain, PlayerPromptReply, PlayerSearchMode, PlayerSnapshot, PlayerTarget,
        PreventionAllocation, RulesCount, RulesInteger, TargetAllocation,
    },
};
use std::collections::{BTreeMap, BTreeSet};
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

/// The player projection already retains the verified activation quote.
/// Read it by both handles on this cut instead of copying the entire domain.
pub(super) fn activation_quote<'a>(
    snapshot: &'a PlayerSnapshot,
    source: &PlayerHandle,
    ability: &PlayerHandle,
) -> Option<&'a crate::player_wire::PlayerCastOffer> {
    snapshot
        .visible_objects
        .iter()
        .find(|o| &o.handle == source)?
        .abilities
        .iter()
        .find(|a| {
            &a.handle == ability && a.can_activate == Some(true) && a.object_cost_steps.is_empty()
        })?
        .activation
        .as_ref()
        .filter(|offer| &offer.source == source)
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
/// # Errors
/// Propagates unavailable native work or entropy resources to the controller.
pub fn probe_priority_affordances(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
) -> Result<PriorityAffordances, crate::native_game::NativeBridgeError> {
    probe_legal_surface(scope, snapshot).map(PriorityAffordances::from)
}

/// Order untapped mana sources to prefer tapping lands whose colors are NOT needed
/// by other instant-speed or flash spells currently in the viewer's hand, while
/// keeping mana creatures last.
pub fn order_mana_sources_preserving_instants(
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
    casting_source: &PlayerHandle,
) -> Vec<ManaSourceInfo> {
    let mut held_instant_colors: BTreeSet<ManaColor> = BTreeSet::new();
    let viewer = snapshot.viewer_seat_id;
    let hand_zones: BTreeSet<&str> = snapshot
        .zones
        .iter()
        .filter(|z| {
            z.zone_type() == crate::player_wire::PlayerZoneKind::Hand
                && z.owner_seat_id() == Some(viewer)
        })
        .map(|z| z.handle().as_str())
        .collect();
    for obj in &snapshot.visible_objects {
        if &obj.handle == casting_source || !hand_zones.contains(obj.zone.as_str()) {
            continue;
        }
        let is_instant_speed = obj.public_properties.as_ref().is_some_and(|p| {
            p.card_types
                .contains(&crate::player_wire::PlayerCardType::Instant)
                || p.keywords
                    .contains(&crate::player_wire::PlayerKeyword::Flash)
        });
        if !is_instant_speed {
            continue;
        }
        let cost = object_mana_cost(&obj.identity);
        for (&color, &amt) in &cost.colored {
            if amt > 0 {
                held_instant_colors.insert(color);
            }
        }
        for pip in &cost.hybrid {
            match pip {
                HybridPip::TwoColors(c1, c2) | HybridPip::HybridPhyrexian(c1, c2) => {
                    held_instant_colors.insert(*c1);
                    held_instant_colors.insert(*c2);
                }
                HybridPip::TwoGenericOrColor(c) | HybridPip::Phyrexian(c) => {
                    held_instant_colors.insert(*c);
                }
            }
        }
    }

    let mut ordered = mana_sources.to_vec();
    if held_instant_colors.is_empty() {
        return ordered;
    }

    ordered.sort_by_key(|src| {
        let (produces_held, flexibility) = match &src.production {
            ManaProduction::Fixed(bundle) => {
                let hits = bundle.keys().any(|c| held_instant_colors.contains(c));
                (hits, bundle.len())
            }
            ManaProduction::ChooseColor { colors, .. } => {
                let hits = colors.iter().any(|c| held_instant_colors.contains(c));
                (hits, colors.len().max(2))
            }
        };
        // Tap non-creature, non-held-color, single-color sources FIRST;
        // preserve held-instant colors, multi-color lands, and mana creatures LAST.
        (src.is_creature, produces_held, flexibility)
    });
    ordered
}

/// Automatically tap lands/mana sources and populate `PlayerPayment` when the AI emits
/// a `CastUntargeted` / `CastTargeted` (or a `CastBatch` missing `payment`) without
/// having pre-tapped enough mana into `mana_pool`.
///
/// Uses the authoritative `PriorityAffordances::castable_spells` (which already includes
/// commander tax, cost reductions, hybrid/Phyrexian, etc.) when available, prefers
/// preserving colored mana needed for instant-speed spells held in hand, and gracefully
/// handles `ChooseColor` lands (duals, Snarls, Command Tower, Exotic Orchard, Birds) by
/// tapping the color-choice source first and returning the intended `ManaColor` so the
/// driver can resolve the `ManaColor` decision deterministically without an extra LLM call
/// or `payment: not permitted` rejection.
pub fn auto_tap_plan_with_affordances(
    plan: AiActionPlan,
    snapshot: &PlayerSnapshot,
    affordances: &PriorityAffordances,
    basis: &PlayerBasis,
) -> (AiActionPlan, Option<ManaColor>) {
    let AiActionPlan::Single(mut cmd) = plan else {
        return (
            auto_tap_plan(plan, snapshot, &affordances.mana_sources, basis),
            None,
        );
    };
    if let PlayerAction::ActivatePermanentTargets {
        source,
        ability,
        targets,
        slot_targets,
        payment,
    } = &mut cmd.action
    {
        if affordances
            .activatable_abilities
            .iter()
            .any(|(s, a)| s == source && a == ability)
            && let Some(offer) = activation_quote(snapshot, source, ability)
            && (payment.is_none() || *payment == offer.payment)
            && if offer.target_plans.is_empty() {
                slot_targets.is_empty()
                    && !offer.use_slot_targets
                    && offer
                        .slots
                        .as_deref()
                        .is_some_and(|slots| independent_picks(slots, targets))
            } else if offer.use_slot_targets {
                targets.is_empty() && offer.target_plans.contains(slot_targets)
            } else {
                slot_targets.is_empty()
                    && offer
                        .target_plans
                        .iter()
                        .any(|groups| matches!(groups.as_slice(), [group] if group == targets))
            }
        {
            payment.clone_from(&offer.payment);
            return verified_cast_plan(cmd, &offer.taps, basis);
        }
        return (AiActionPlan::Single(cmd), None);
    }
    // A complex quote already fixes X, modes, objects and the exact
    // post-tap price. Never use a printed-cost estimate for that action.
    if let PlayerAction::CastWithResources { source, .. } = &cmd.action {
        if let Some(spell) = affordances
            .castable_spells
            .iter()
            .find(|sp| &sp.source == source)
            && let Some((verified, taps)) = match_resource_sample(spell, &cmd.action)
        {
            cmd.action = verified;
            return verified_cast_plan(cmd, taps, basis);
        }
        return (AiActionPlan::Single(cmd), None);
    }
    let (source_handle, existing_empty_payment) = match &cmd.action {
        PlayerAction::CastUntargeted {
            source, payment, ..
        }
        | PlayerAction::CastTargeted {
            source, payment, ..
        } => (
            Some(source.clone()),
            payment.as_ref().is_none_or(|p| p.spend.is_empty()),
        ),
        _ => (None, false),
    };
    let Some(source_handle) = source_handle else {
        return (AiActionPlan::Single(cmd), None);
    };
    // Two ordinary target sets can have different mandatory prices.
    // Never replace either one with the printed cost or the other's taps.
    if let PlayerAction::CastTargeted {
        target, payment, ..
    } = &mut cmd.action
        && let Some(spell) = affordances
            .castable_spells
            .iter()
            .find(|sp| sp.source == source_handle)
        && matches!(spell.sample_action, Some(PlayerAction::CastTargeted { .. }))
        && let Some(options) = spell.target_prices()
    {
        if let Some(price) = options.iter().find(|option| {
            option
                .targets
                .as_ref()
                .is_some_and(|ts| ts.contains(target))
        }) && (payment.is_none() || *payment == price.payment)
        {
            payment.clone_from(&price.payment);
            return verified_cast_plan(cmd, &price.taps, basis);
        }
        return (AiActionPlan::Single(cmd), None);
    }
    // An action missing ordered slots cannot use the sample's payment or
    // open a color-selection decision on its behalf.
    if affordances.castable_spells.iter().any(|s| {
        s.source == source_handle
            && !s.untargeted
            && s.legal_targets.is_empty()
            && !s.ordered_prices().is_empty()
    }) {
        return (AiActionPlan::Single(cmd), None);
    }
    let ordered_sources =
        order_mana_sources_preserving_instants(snapshot, &affordances.mana_sources, &source_handle);

    // If holding instant-speed spells in hand, try a color-preserving tap plan first
    // when the printed cost matches the verified castable payment colors/amounts (so
    // non-default mana-spend policies like Celestial Dawn are never overwritten with
    // illegal raw-color taps).
    if existing_empty_payment
        && let Some(obj) = snapshot
            .visible_objects
            .iter()
            .find(|o| o.handle == source_handle)
    {
        let cost = object_mana_cost(&obj.identity);
        let verified_payment = affordances
            .castable_spells
            .iter()
            .find(|s| s.source == source_handle)
            .and_then(|s| s.payment.as_ref());
        let verified_spend_map = verified_payment.map(|p| {
            let mut m = std::collections::BTreeMap::<crate::player_wire::ManaColor, u32>::new();
            for sp in &p.spend {
                if let Ok(n) = String::from(sp.amount.clone()).parse::<u32>()
                    && n > 0
                {
                    *m.entry(sp.color).or_insert(0) += n;
                }
            }
            m
        });
        let verified_total: Option<u32> = verified_spend_map.as_ref().map(|m| m.values().sum());
        let printed_matches_verified = verified_total.is_none_or(|t| t == cost.total());
        if printed_matches_verified
            && (cost.total() > 0 || !cost.hybrid.is_empty())
            && let Some(mana_plan) = solve_mana_plan(&cost, snapshot, &ordered_sources)
            && !mana_plan.requires_color_choice
            && verified_spend_map.as_ref().is_none_or(|expected| {
                let mut cand =
                    std::collections::BTreeMap::<crate::player_wire::ManaColor, u32>::new();
                for sp in &mana_plan.payment.spend {
                    if let Ok(n) = String::from(sp.amount.clone()).parse::<u32>()
                        && n > 0
                    {
                        *cand.entry(sp.color).or_insert(0) += n;
                    }
                }
                &cand == expected
            })
        {
            match &mut cmd.action {
                PlayerAction::CastUntargeted { payment: p, .. }
                | PlayerAction::CastTargeted { payment: p, .. } => {
                    *p = Some(mana_plan.payment.clone());
                }
                _ => {}
            }
            let taps = mana_plan.tap_actions();
            if taps.is_empty() {
                return (AiActionPlan::Single(cmd), None);
            }
            let mut cmds = Vec::with_capacity(taps.len() + 1);
            for tap in taps {
                cmds.push(PlayerCommand {
                    request_id: Uuid::new_v4(),
                    basis: basis.clone(),
                    action: tap,
                });
            }
            cmds.push(*cmd);
            return (AiActionPlan::CastBatch(cmds), None);
        }
    }

    // Next prefer the engine-verified `CastableSpell` tap & payment plan (accounts for
    // commander tax, cost increases/reductions, hybrid/Phyrexian, etc.).
    if existing_empty_payment
        && let Some(spell) = affordances
            .castable_spells
            .iter()
            .find(|s| s.source == source_handle)
        && let Some(verified_payment) = spell.payment.clone()
    {
        match &mut cmd.action {
            PlayerAction::CastUntargeted { payment: p, .. }
            | PlayerAction::CastTargeted { payment: p, .. } => {
                *p = Some(verified_payment);
            }
            _ => {}
        }
        return verified_cast_plan(cmd, &spell.taps, basis);
    }

    // Never overwrite or hijack an explicit non-empty spend (e.g. converted mana under
    // Celestial Dawn / Chromatic Orrery) with printed-cost taps or ActivateMana.
    if !existing_empty_payment {
        return (AiActionPlan::Single(cmd), None);
    }

    // Fallback to printed-cost solver when no verified `CastableSpell` matched.
    if let Some(obj) = snapshot
        .visible_objects
        .iter()
        .find(|o| o.handle == source_handle)
    {
        let cost = object_mana_cost(&obj.identity);
        if (cost.total() > 0 || !cost.hybrid.is_empty())
            && let Some(mana_plan) = solve_mana_plan(&cost, snapshot, &ordered_sources)
            && mana_plan.requires_color_choice
            && let Some(color_tap) = mana_plan.taps.iter().find(|t| t.chosen_color.is_some())
        {
            let tap_cmd = PlayerCommand {
                request_id: Uuid::new_v4(),
                basis: basis.clone(),
                action: PlayerAction::ActivateMana {
                    source: color_tap.source.clone(),
                    ability: color_tap.ability.clone(),
                },
            };
            return (
                AiActionPlan::Single(Box::new(tap_cmd)),
                color_tap.chosen_color,
            );
        }
    }

    (
        auto_tap_plan(AiActionPlan::Single(cmd), snapshot, &ordered_sources, basis),
        None,
    )
}

fn verified_cast_plan(
    cmd: Box<PlayerCommand>,
    taps: &[PlannedTap],
    basis: &PlayerBasis,
) -> (AiActionPlan, Option<ManaColor>) {
    if taps.is_empty() {
        return (AiActionPlan::Single(cmd), None);
    }
    let activate = |tap: &PlannedTap| PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: PlayerAction::ActivateMana {
            source: tap.source.clone(),
            ability: tap.ability.clone(),
        },
    };
    if let Some(tap) = taps.iter().find(|t| t.chosen_color.is_some()) {
        return (
            AiActionPlan::Single(Box::new(activate(tap))),
            tap.chosen_color,
        );
    }
    let mut cmds = taps.iter().map(activate).collect::<Vec<_>>();
    cmds.push(*cmd);
    (AiActionPlan::CastBatch(cmds), None)
}

fn independent_picks(
    slots: &[crate::player_wire::PlayerCastSlotOffer],
    picks: &[PlayerTarget],
) -> bool {
    let Some(first) = slots.first() else {
        return false;
    };
    let max = first.maximum.map_or(slots.len(), usize::from);
    let min = first.minimum.map_or(max, usize::from);
    first.group.is_some()
        && slots.iter().all(|slot| {
            slot.group == first.group
                && slot.targets == first.targets
                && slot.division.is_none()
                && slot.tuples.is_empty()
                && slot.second_target_masks.is_empty()
                && slot.third_target_masks.is_empty()
        })
        && (min..=max).contains(&picks.len())
        && picks.iter().collect::<BTreeSet<_>>().len() == picks.len()
        && picks.iter().all(|t| first.targets.contains(t))
        && (picks.is_empty()
            || first
                .require_each_of
                .iter()
                .all(|set| set.iter().any(|t| picks.contains(t))))
}

fn match_resource_sample<'a>(
    spell: &'a CastableSpell,
    action: &PlayerAction,
) -> Option<(PlayerAction, &'a [PlannedTap])> {
    use crate::player_wire::PlayerCastResource;
    let PlayerAction::CastWithResources {
        slot_targets,
        permanent_targets,
        resources,
        ..
    } = action
    else {
        return None;
    };
    let compare = |verified: PlayerAction| {
        let mut requested = action.clone();
        if let (
            PlayerAction::CastWithResources { payment, .. },
            PlayerAction::CastWithResources { payment: price, .. },
        ) = (&mut requested, &verified)
            && payment.is_none()
        {
            payment.clone_from(price);
        }
        (verified == requested).then_some(verified)
    };
    if let Some(prices) = spell.scalar_x_prices() {
        let PlayerAction::CastWithResources {
            target: Some(recipient),
            chosen_x: Some(x),
            ..
        } = action
        else {
            return None;
        };
        let selected = String::from(x.clone()).parse::<u32>().ok()?;
        let price = prices
            .into_iter()
            .find(|p| p.x == selected && p.targets.contains(recipient))?;
        let mut sample = spell.sample_action.clone()?;
        let PlayerAction::CastWithResources {
            target,
            chosen_x,
            payment,
            ..
        } = &mut sample
        else {
            return None;
        };
        *target = Some(recipient.clone());
        *chosen_x = Some(x.clone());
        payment.clone_from(price.payment);
        return compare(sample).map(|command| (command, price.taps));
    }
    if let Some(options) = spell.target_prices() {
        let mut sample = spell.sample_action.clone()?;
        let PlayerAction::CastWithResources {
            permanent_targets: picks,
            payment,
            ..
        } = &mut sample
        else {
            return None;
        };
        let price = options.iter().find(|price| {
            price
                .slots
                .as_deref()
                .is_some_and(|slots| independent_picks(slots, permanent_targets))
        })?;
        picks.clone_from(permanent_targets);
        payment.clone_from(&price.payment);
        return compare(sample).map(|verified| (verified, price.taps.as_slice()));
    }
    let prices = spell.ordered_prices();
    if let Some(found) = prices.into_iter().find_map(|price| {
        let mut sample = price.action;
        let PlayerAction::CastWithResources {
            slot_targets: groups,
            resources: priced,
            ..
        } = &mut sample
        else {
            return None;
        };
        let slots = price.slots;
        if slot_targets.len() != slots.len() || slot_targets.iter().any(|g| g.len() != 1) {
            return None;
        }
        groups.clone_from(slot_targets);
        if !price.candidates.is_empty() || !price.x_resources.is_empty() {
            let mut used = std::collections::BTreeSet::new();
            if priced.len() != resources.len()
                || !resources.iter().zip(priced.iter()).all(|(r, original)| {
                    used.insert(r.source())
                        && (price.x_resources.contains(r)
                            || (matches!(
                                (r, original),
                                (
                                    PlayerCastResource::ExtraCost { .. },
                                    PlayerCastResource::ExtraCost { .. }
                                )
                            ) && price.candidates.contains(r.source()))
                            || r == original)
                })
            {
                return None;
            }
            priced.clone_from(resources);
        }
        let verified = compare(sample)?;
        let picks = slot_targets.iter().flatten().cloned().collect::<Vec<_>>();
        let first = &slots[0];
        if picks.iter().enumerate().any(|(i, t)| {
            !slots[i].targets.contains(t) || (first.distinct_slots && picks[..i].contains(t))
        }) || first
            .require_each_of
            .iter()
            .any(|set| !picks.iter().any(|t| set.contains(t)))
            || (!first.tuples.is_empty() && !first.tuples.contains(&picks))
        {
            return None;
        }
        if !first.third_target_masks.is_empty() {
            let [_, second, third] = slots else {
                return None;
            };
            let i = first.targets.iter().position(|t| t == &picks[0])?;
            let j = second.targets.iter().position(|t| t == &picks[1])?;
            let k = third.targets.iter().position(|t| t == &picks[2])?;
            let offset = (i * second.targets.len() + j) * third.targets.len().div_ceil(32);
            if first.second_target_masks.get(i)?.get(j / 32)? & (1 << (j % 32)) == 0
                || first.third_target_masks.get(offset + k / 32)? & (1 << (k % 32)) == 0
            {
                return None;
            }
        } else if !first.second_target_masks.is_empty() {
            for (link, selected) in slots.windows(2).zip(picks.windows(2)) {
                let i = link[0].targets.iter().position(|t| t == &selected[0])?;
                let j = link[1].targets.iter().position(|t| t == &selected[1])?;
                if link[0].second_target_masks.get(i)?.get(j / 32)? & (1 << (j % 32)) == 0 {
                    return None;
                }
            }
        }
        Some((verified, price.taps))
    }) {
        return Some(found);
    }
    if let Some(options) = spell.cost_options.as_deref() {
        let PlayerAction::CastWithResources { target, .. } = action else {
            return None;
        };
        if let Some(found) = options.iter().find_map(|price| {
            if price.slots.is_some()
                || !price.target_plans.is_empty()
                || !price.mode_slots.is_empty()
                || !price.candidates.is_empty()
            {
                return None;
            }
            let valid_target = match (&price.targets, target) {
                (Some(allowed), Some(chosen)) => allowed.contains(chosen),
                (None, None) => true,
                _ => false,
            };
            if !valid_target {
                return None;
            }
            let sample = PlayerAction::CastWithResources {
                source: spell.source.clone(),
                target: target.clone(),
                face: price.face,
                adventure: price.adventure,
                payment: price.payment.clone(),
                additional: price.additional.clone(),
                intent: price.intent.clone(),
                chosen_x: price
                    .x
                    .and_then(|x| RulesCount::try_from(x.to_string()).ok()),
                resources: price.resources.clone(),
                hybrid_choices: price.hybrid_choices.clone(),
                fixed_targets: vec![],
                permanent_targets: vec![],
                slot_targets: vec![],
                target_division: vec![],
                modes: vec![],
                use_alternative: price.use_alternative,
                gift_recipient_seat_id: price.gift_recipient_seat_id,
                sticker_kicker: false,
            };
            compare(sample).map(|verified| (verified, price.taps.as_slice()))
        }) {
            return Some(found);
        }
    }
    compare(spell.sample_action.clone()?).map(|a| (a, spell.taps.as_slice()))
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
            let (source_handle, has_explicit_spend) = match &cmd.action {
                PlayerAction::CastUntargeted {
                    source, payment, ..
                }
                | PlayerAction::CastTargeted {
                    source, payment, ..
                } => (
                    Some(source.clone()),
                    payment.as_ref().is_some_and(|p| !p.spend.is_empty()),
                ),
                _ => (None, false),
            };
            if has_explicit_spend {
                return AiActionPlan::Single(cmd);
            }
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
                        // Preserve an already-verified or explicit non-empty payment (e.g.
                        // converted mana under Celestial Dawn / Chromatic Orrery).
                        if existing.spend.is_empty() {
                            existing.spend = mana_plan.payment.spend.clone();
                        }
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
    if let PlayerAction::CastTargeted { source, .. }
    | PlayerAction::CastUntargeted { source, .. }
    | PlayerAction::CastWithResources { source, .. } = final_action
        && affordances
            .castable_spells
            .iter()
            .any(|s| &s.source == source && !s.ordered_prices().is_empty())
    {
        return "Use cast-with-resources. Choose one ordered_targets price and set slotTargets in printed order using its own continuations.".to_owned();
    }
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
/// match can never soft-lock. Handles every `PlayerDomain` and `PlayerPromptDomain` variant
/// exhaustively, returning a contract-validated `PlayerCommand`.
pub fn fallback_command(snapshot: &PlayerSnapshot) -> Option<PlayerCommand> {
    let Some(decision) = snapshot.decisions.first() else {
        return Some(PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: snapshot.basis.clone(),
            action: PlayerAction::Pass {},
        });
    };
    let response = fallback_choice_for_domain(&decision.domain, decision.kind)?;
    let cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: snapshot.basis.clone(),
        action: PlayerAction::Choose {
            decision: decision.decision.clone(),
            response,
        },
    };
    cmd.validate().ok()?;
    Some(cmd)
}

#[allow(clippy::too_many_lines)]
pub(crate) fn fallback_choice_for_domain(
    domain: &PlayerDomain,
    kind: DecisionKind,
) -> Option<PlayerChoice> {
    match domain {
        PlayerDomain::SplitCast { .. }
        | PlayerDomain::AdventureCast { .. }
        | PlayerDomain::MadnessCast { .. }
        | PlayerDomain::ImpulseCast { .. }
        | PlayerDomain::CascadeCast { .. }
        | PlayerDomain::ReboundCast { .. }
        | PlayerDomain::SuspendedCast { .. }
        | PlayerDomain::AttackCost { .. } => Some(PlayerChoice::Decline {}),

        PlayerDomain::CounterRemoval { .. } => Some(PlayerChoice::CounterRemoval {
            counters: Vec::new(),
        }),

        PlayerDomain::TriggerModes {
            minimum,
            allow_repeat,
            distinct_targets,
            modes,
            ..
        } => {
            let needed = usize::from(*minimum);
            let mut chosen = Vec::with_capacity(needed);
            let mut used_targets: BTreeSet<PlayerTarget> = BTreeSet::new();
            if select_trigger_modes(
                modes,
                0,
                needed,
                *allow_repeat,
                *distinct_targets,
                &mut used_targets,
                &mut chosen,
            ) {
                Some(PlayerChoice::TriggerModes { modes: chosen })
            } else {
                None
            }
        }

        PlayerDomain::LibrarySearch {
            mode,
            required,
            maximum,
            eligible,
            entry_color_offers,
            entry_reveal_offers,
            ..
        } => match mode {
            PlayerSearchMode::HandGraveyard => Some(PlayerChoice::SearchHandGraveyard {
                hand: eligible.first().map(|o| o.handle.clone()),
                graveyard: eligible.get(1).map(|o| o.handle.clone()),
            }),
            PlayerSearchMode::BattlefieldOrHand => Some(PlayerChoice::SearchToDestination {
                object: if *required {
                    Some(eligible.first()?.handle.clone())
                } else {
                    None
                },
                battlefield: false,
            }),
            PlayerSearchMode::Single
            | PlayerSearchMode::LookTop
            | PlayerSearchMode::Explore
            | PlayerSearchMode::DividePile
            | PlayerSearchMode::BattlefieldThenHand
            | PlayerSearchMode::BattlefieldTimestampOrder
            | PlayerSearchMode::HandBatch
            | PlayerSearchMode::ExileBatch => {
                let (needed, max) = crate::player_wire::search_selection_bounds(
                    eligible.len(),
                    *required,
                    *mode,
                    *maximum,
                );
                if needed > max || needed > eligible.len() {
                    return None;
                }
                let objects: Vec<_> = eligible
                    .iter()
                    .take(needed)
                    .map(|o| o.handle.clone())
                    .collect();
                if !objects.is_empty()
                    && (!entry_color_offers.is_empty() || !entry_reveal_offers.is_empty())
                {
                    let colors = objects
                        .iter()
                        .filter_map(|obj| {
                            let offer = entry_color_offers.iter().find(|o| &o.object == obj)?;
                            let color = *offer.colors.first()?;
                            Some(crate::player_wire::PlayerSearchEntryColor {
                                object: obj.clone(),
                                color,
                            })
                        })
                        .collect::<Vec<_>>();
                    let reveals = objects
                        .iter()
                        .filter_map(|obj| {
                            entry_reveal_offers.iter().find(|o| &o.object == obj)?;
                            Some(crate::player_wire::PlayerSearchEntryReveal {
                                object: obj.clone(),
                                card: None,
                            })
                        })
                        .collect::<Vec<_>>();
                    if !colors.is_empty() || !reveals.is_empty() {
                        return Some(PlayerChoice::SearchWithEntryChoices {
                            objects,
                            colors,
                            reveals,
                        });
                    }
                }
                Some(PlayerChoice::Objects { objects })
            }
        },

        PlayerDomain::LibraryTop { inspected } => {
            let top: Vec<PlayerHandle> = inspected.iter().map(|o| o.handle.clone()).collect();
            match kind {
                DecisionKind::Surveil => Some(PlayerChoice::Surveil {
                    top,
                    graveyard: Vec::new(),
                }),
                _ => Some(PlayerChoice::Scry {
                    top,
                    bottom: Vec::new(),
                }),
            }
        }

        PlayerDomain::Options { options, .. } => Some(PlayerChoice::Option {
            option: options.first()?.handle.clone(),
        }),

        PlayerDomain::Objects {
            objects,
            minimum,
            untap_constraints,
            ..
        } => {
            if let Some(uc) = untap_constraints {
                return Some(PlayerChoice::Objects {
                    objects: uc.default_keep_tapped.clone(),
                });
            }
            let min = rules_count_to_usize(minimum);
            if objects.len() < min {
                return None;
            }
            Some(PlayerChoice::Objects {
                objects: objects.iter().take(min).cloned().collect(),
            })
        }

        PlayerDomain::Ordering { objects, .. } => Some(PlayerChoice::Ordering {
            ordered: objects.clone(),
        }),

        PlayerDomain::Number { minimum, .. } => Some(PlayerChoice::Number {
            value: minimum.clone(),
        }),

        PlayerDomain::TargetList {
            targets,
            minimum,
            secondary_targets,
            target_slots,
            ..
        } => {
            if let Some(slots) = target_slots {
                let mut slot_targets = Vec::with_capacity(slots.len());
                let mut divided = 0;
                let mut division = None;
                for slot in slots {
                    let min = usize::from(slot.minimum);
                    if slot.targets.len() < min {
                        return None;
                    }
                    if let Some(total) = slot.division_total.as_ref() {
                        division = Some(total);
                        divided += min;
                    }
                    slot_targets.push(slot.targets.iter().take(min).cloned().collect::<Vec<_>>());
                }
                // Per-player expansions divide one total across all copies of the slot.
                let mut target_division = Vec::new();
                if let Some(total) = division {
                    if divided == 0
                        && total.is_positive()
                        && let Some((slot, picks)) =
                            slots.iter().zip(&mut slot_targets).find(|(row, _)| {
                                row.division_total.is_some()
                                    && row.maximum > 0
                                    && !row.targets.is_empty()
                            })
                    {
                        picks.push(slot.targets[0].clone());
                        divided = 1;
                    }
                    if divided > 0 {
                        target_division = total.positive_shares(divided)?;
                    }
                }
                return Some(PlayerChoice::TargetList {
                    targets: Vec::new(),
                    slot_targets,
                    target_division,
                });
            }
            let min = rules_count_to_usize(minimum);
            if min == 0 {
                return Some(PlayerChoice::TargetList {
                    targets: Vec::new(),
                    slot_targets: Vec::new(),
                    target_division: Vec::new(),
                });
            }
            if !secondary_targets.is_empty() {
                if min >= 2 {
                    let group = secondary_targets
                        .iter()
                        .find(|g| g.targets.len() + 1 >= min)?;
                    let mut picked = Vec::with_capacity(min);
                    picked.push(group.primary.clone());
                    picked.extend(group.targets.iter().take(min - 1).cloned());
                    return Some(PlayerChoice::TargetList {
                        targets: picked,
                        slot_targets: Vec::new(),
                        target_division: Vec::new(),
                    });
                }
                return Some(PlayerChoice::TargetList {
                    targets: vec![targets.first()?.clone()],
                    slot_targets: Vec::new(),
                    target_division: Vec::new(),
                });
            }
            if targets.len() < min {
                return None;
            }
            Some(PlayerChoice::TargetList {
                targets: targets.iter().take(min).cloned().collect(),
                slot_targets: Vec::new(),
                target_division: Vec::new(),
            })
        }

        PlayerDomain::Targets { targets } => Some(PlayerChoice::Target {
            target: targets.first()?.clone(),
        }),

        PlayerDomain::Legend { conflicts } => {
            let first = conflicts.first()?;
            Some(PlayerChoice::Legend {
                conflict: first.conflict.clone(),
                keep: first.objects.first()?.clone(),
            })
        }

        PlayerDomain::Payment {
            payer_seat_id: _,
            minimum_spend,
            maximum_spend,
            total,
            allow_decline,
            up_to,
            mana_spend,
        } => {
            if *allow_decline {
                return Some(PlayerChoice::Decline {});
            }
            let mut alloc: BTreeMap<ManaColor, RulesInteger> = BTreeMap::new();
            let mut current_sum: RulesInteger = 0.into();
            if let Some(policy) = mana_spend {
                // Under a non-default ManaSpendPolicy, route required pips from `maximum_spend`
                // using exact 14-node Edmonds-Karp (`policy.can_pay_pip`) instead of copying
                // `minimum_spend` verbatim (which can exceed `maximum_spend`).
                const ALL: [ManaColor; 6] = [
                    ManaColor::White,
                    ManaColor::Blue,
                    ManaColor::Black,
                    ManaColor::Red,
                    ManaColor::Green,
                    ManaColor::Colourless,
                ];
                let mut supply: [RulesInteger; 6] = std::array::from_fn(|_| 0.into());
                for entry in maximum_spend {
                    let i = ALL.iter().position(|&c| c == entry.color).unwrap();
                    supply[i] = supply[i].plus(entry.amount.as_rules_integer());
                }
                let mut demand: [RulesInteger; 6] = std::array::from_fn(|_| 0.into());
                for entry in minimum_spend {
                    let i = ALL.iter().position(|&c| c == entry.color).unwrap();
                    demand[i] = demand[i].plus(entry.amount.as_rules_integer());
                }
                let total_demand = demand
                    .iter()
                    .fold(RulesInteger::from(0), |acc, d| acc.plus(d));
                if total_demand.is_positive() {
                    const N: usize = 14;
                    const SRC: usize = 0;
                    const SINK: usize = 13;
                    let mut cap: [[RulesInteger; N]; N] =
                        std::array::from_fn(|_| std::array::from_fn(|_| 0.into()));
                    let mut flow: [[RulesInteger; N]; N] =
                        std::array::from_fn(|_| std::array::from_fn(|_| 0.into()));
                    for i in 0..6 {
                        cap[SRC][1 + i] = supply[i].clone();
                        cap[7 + i][SINK] = demand[i].clone();
                        for j in 0..6 {
                            if policy.can_pay_pip(ALL[i], ALL[j]) {
                                cap[1 + i][7 + j] = supply[i].clone().min(demand[j].clone());
                            }
                        }
                    }
                    let mut pushed = RulesInteger::from(0);
                    while pushed < total_demand {
                        let mut parent = [None; N];
                        let mut queue = std::collections::VecDeque::new();
                        parent[SRC] = Some(SRC);
                        queue.push_back(SRC);
                        while let Some(u) = queue.pop_front() {
                            if u == SINK {
                                break;
                            }
                            for v in 0..N {
                                if parent[v].is_none() && cap[u][v] > flow[u][v] {
                                    parent[v] = Some(u);
                                    queue.push_back(v);
                                }
                            }
                        }
                        if parent[SINK].is_none() {
                            break;
                        }
                        let mut aug: Option<RulesInteger> = None;
                        let mut v = SINK;
                        while v != SRC {
                            let u = parent[v].unwrap();
                            let res = cap[u][v].minus(&flow[u][v]);
                            aug = Some(match aug {
                                None => res,
                                Some(cur) if res < cur => res,
                                Some(cur) => cur,
                            });
                            v = u;
                        }
                        let step = aug.unwrap();
                        let mut v = SINK;
                        while v != SRC {
                            let u = parent[v].unwrap();
                            flow[u][v] = flow[u][v].plus(&step);
                            flow[v][u] = flow[v][u].minus(&step);
                            v = u;
                        }
                        pushed = pushed.plus(&step);
                    }
                    if pushed < total_demand {
                        return None;
                    }
                    for (i, &color) in ALL.iter().enumerate() {
                        if flow[SRC][1 + i].is_positive() {
                            current_sum = current_sum.plus(&flow[SRC][1 + i]);
                            alloc.insert(color, flow[SRC][1 + i].clone());
                        }
                    }
                }
            } else {
                for entry in minimum_spend {
                    let amt = entry.amount.as_rules_integer().clone();
                    if amt.is_positive() {
                        current_sum = current_sum.plus(&amt);
                        alloc.insert(entry.color, amt);
                    }
                }
            }
            if !*up_to && current_sum < *total.as_rules_integer() {
                let mut remaining = total.as_rules_integer().minus(&current_sum);
                for max_entry in maximum_spend {
                    if !remaining.is_positive() {
                        break;
                    }
                    let cur = alloc
                        .get(&max_entry.color)
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    let cap = max_entry.amount.as_rules_integer().minus(&cur);
                    if cap.is_positive() {
                        let take = if cap <= remaining {
                            cap
                        } else {
                            remaining.clone()
                        };
                        alloc.insert(max_entry.color, cur.plus(&take));
                        remaining = remaining.minus(&take);
                    }
                }
                if remaining.is_positive() {
                    return None;
                }
            }
            let mut spend = Vec::with_capacity(alloc.len());
            for (color, amt) in alloc {
                if amt.is_positive() {
                    spend.push(ManaSpend {
                        color,
                        amount: rules_count_from_int(amt)?,
                    });
                }
            }
            Some(PlayerChoice::Pay {
                payment: PlayerPayment {
                    from_lots: BTreeMap::new(),
                    graveyard_permission: None,
                    use_granted_flashback: false,
                    exile_cast_type: None,
                    alternative_cost_source: None,
                    spend,
                    restricted_mana: Vec::new(),
                },
            })
        }

        PlayerDomain::Distribution {
            targets, required, ..
        } => {
            if !required.as_rules_integer().is_positive() {
                return Some(PlayerChoice::Distribution {
                    allocations: Vec::new(),
                });
            }
            Some(PlayerChoice::Distribution {
                allocations: vec![TargetAllocation {
                    target: targets.first()?.clone(),
                    amount: required.clone(),
                }],
            })
        }

        PlayerDomain::Attackers {
            choices,
            required,
            single_attacker,
            max_attackers,
            attack_limits,
            forbid_odd_attack_count,
            requires_attack,
            staged_plan,
            capped_defenders,
            prices,
            ..
        } => {
            if !staged_plan.is_empty() && domain.permits_attacks(staged_plan) {
                return Some(PlayerChoice::Attackers {
                    assignments: staged_plan.clone(),
                });
            }
            if required.is_empty() && !requires_attack {
                return Some(PlayerChoice::Attackers {
                    assignments: Vec::new(),
                });
            }
            let collective = required.is_empty() && *requires_attack;
            let mut to_assign: Vec<&PlayerHandle> = if collective {
                choices.iter().map(|c| &c.attacker).collect()
            } else {
                required.iter().collect()
            };
            // Assign attackers with fewest legal defenders first so constrained attackers
            // (e.g. only able to attack a capped defender) are not starved by flexible ones.
            to_assign.sort_by_key(|req| {
                choices
                    .iter()
                    .find(|c| &c.attacker == *req)
                    .map_or(usize::MAX, |c| c.defenders.len())
            });
            let mut used_capped: BTreeSet<Uuid> = BTreeSet::new();
            let mut assignments: Vec<AttackerAssignment> = Vec::with_capacity(to_assign.len());
            for req in to_assign {
                if max_attackers.is_some_and(|max| assignments.len() >= usize::from(max))
                    || (!assignments.is_empty()
                        && (*single_attacker
                            || (collective
                                && *forbid_odd_attack_count != Some(assignments.len() % 2 == 1))))
                {
                    break;
                }
                let Some(dom) = choices.iter().find(|c| &c.attacker == req) else {
                    continue;
                };
                // CR 508.1d: a player is never forced to pay a cost to satisfy an attack
                // requirement, and cannot violate a capped-defender restriction.
                let legal_free = |d: &&PlayerTarget| -> bool {
                    if prices.iter().chain(&dom.prices).any(|p| &p.defender == *d)
                        || attack_limits.iter().any(|limit| {
                            &limit.defender == *d
                                && assignments
                                    .iter()
                                    .filter(|a| a.defender == limit.defender)
                                    .count()
                                    >= usize::from(limit.maximum)
                        })
                    {
                        return false;
                    }
                    match d {
                        PlayerTarget::Seat { seat_id } => !used_capped.contains(seat_id),
                        _ => true,
                    }
                };
                let Some(defender) = dom
                    .defenders
                    .iter()
                    .filter(|d| legal_free(d))
                    .find(|d| match d {
                        PlayerTarget::Seat { seat_id } => !capped_defenders.contains(seat_id),
                        _ => true,
                    })
                    .or_else(|| dom.defenders.iter().find(|d| legal_free(d)))
                    .cloned()
                else {
                    continue;
                };
                if let PlayerTarget::Seat { seat_id } = defender
                    && capped_defenders.contains(&seat_id)
                {
                    used_capped.insert(seat_id);
                }
                assignments.push(AttackerAssignment {
                    band: None,
                    attacker: req.clone(),
                    defender,
                });
            }
            Some(PlayerChoice::Attackers { assignments })
        }

        PlayerDomain::Blockers {
            choices,
            required,
            minimum_if_blocked,
            single_blocker,
            max_blockers,
            staged_plan,
            requires_block,
            allow_restart,
            ..
        } => {
            let capacity = usize::from(max_blockers.unwrap_or(u16::MAX)).min(if *single_blocker {
                1
            } else {
                choices.len()
            });
            if !staged_plan.is_empty() && domain.permits_blocks(staged_plan) {
                return Some(PlayerChoice::Blockers {
                    assignments: staged_plan.clone(),
                });
            }
            if required.is_empty() && !requires_block {
                return Some(PlayerChoice::Blockers {
                    assignments: Vec::new(),
                });
            }
            let required_iter: Vec<&PlayerHandle> = if required.is_empty() {
                if let Some(row) = choices.iter().find_map(|c| {
                    Some(BlockerAssignment {
                        blocker: c.blocker.clone(),
                        attackers: vec![c.free_single_block.clone()?],
                    })
                }) && domain.permits_blocks(std::slice::from_ref(&row))
                {
                    return Some(PlayerChoice::Blockers {
                        assignments: vec![row],
                    });
                }
                // A partially staged menace group may need multiple
                // blockers. Start a feasible group and recruit below.
                let initial = choices
                    .iter()
                    .find(|c| rules_count_to_usize(&c.maximum) > 0 && !c.attackers.is_empty());
                match initial {
                    Some(blocker) => vec![&blocker.blocker],
                    None if *allow_restart => return Some(PlayerChoice::Decline {}),
                    None => return None,
                }
            } else {
                required.iter().collect()
            };
            let mut assignments: Vec<BlockerAssignment> = Vec::with_capacity(required_iter.len());
            let mut assigned_blockers: BTreeSet<PlayerHandle> = BTreeSet::new();
            for req in required_iter {
                let Some(dom) = choices.iter().find(|c| &c.blocker == req) else {
                    continue;
                };
                let need = rules_count_to_usize(&dom.minimum).max(1);
                if dom.attackers.len() < need {
                    continue;
                }
                // Prefer attackers without `minimum_if_blocked` (e.g. Menace) so we minimize
                // forced multi-block recruitments.
                let mut ordered_attackers: Vec<&PlayerHandle> = dom.attackers.iter().collect();
                ordered_attackers
                    .sort_by_key(|a| minimum_if_blocked.iter().any(|group| &group.attacker == *a));
                let chosen: Vec<PlayerHandle> =
                    ordered_attackers.into_iter().take(need).cloned().collect();
                assigned_blockers.insert(req.clone());
                assignments.push(BlockerAssignment {
                    blocker: req.clone(),
                    attackers: chosen,
                });
            }
            // Fixed-point loop to satisfy every `minimum_if_blocked` constraint triggered by
            // required or recruited blockers (including already-assigned blockers with spare
            // blocking capacity and cascading recruits with `dom.minimum > 1`).
            // Each change adds a previously absent link. The finite offered
            // edge set bounds this loop even for multi-blockers.
            loop {
                let mut changed = false;
                for group in minimum_if_blocked {
                    let mut count = assignments
                        .iter()
                        .filter(|row| row.attackers.contains(&group.attacker))
                        .count();
                    let group_min = rules_count_to_usize(&group.minimum);
                    if count == 0 || count >= group_min {
                        continue;
                    }
                    // First try adding `group.attacker` to already-assigned blockers that have
                    // spare capacity (`row.attackers.len() < dom.maximum`).
                    for row in &mut assignments {
                        if count >= group_min {
                            break;
                        }
                        if row.attackers.contains(&group.attacker) {
                            continue;
                        }
                        if let Some(dom) = choices.iter().find(|c| c.blocker == row.blocker)
                            && dom.attackers.contains(&group.attacker)
                            && row.attackers.len() < rules_count_to_usize(&dom.maximum)
                        {
                            row.attackers.push(group.attacker.clone());
                            count += 1;
                            changed = true;
                        }
                    }
                    // The shared limit counts creatures, not links.
                    if assignments.len() < capacity {
                        for dom in choices {
                            if count >= group_min || assignments.len() >= capacity {
                                break;
                            }
                            if assigned_blockers.contains(&dom.blocker)
                                || !dom.attackers.contains(&group.attacker)
                                || rules_count_to_usize(&dom.maximum) == 0
                            {
                                continue;
                            }
                            let need = rules_count_to_usize(&dom.minimum).max(1);
                            let mut chosen = vec![group.attacker.clone()];
                            let mut extras: Vec<&PlayerHandle> = dom
                                .attackers
                                .iter()
                                .filter(|a| *a != &group.attacker)
                                .collect();
                            extras.sort_by_key(|a| {
                                minimum_if_blocked.iter().any(|g| &g.attacker == *a)
                            });
                            for extra in extras {
                                if chosen.len() >= need {
                                    break;
                                }
                                chosen.push(extra.clone());
                            }
                            assigned_blockers.insert(dom.blocker.clone());
                            assignments.push(BlockerAssignment {
                                blocker: dom.blocker.clone(),
                                attackers: chosen,
                            });
                            count += 1;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            // Drop any under-satisfied `minimum_if_blocked` (e.g. Menace when fewer than 2
            // blockers exist or `single_blocker` forbids recruiting a second blocker).
            for group in minimum_if_blocked {
                let group_min = rules_count_to_usize(&group.minimum);
                let count = assignments
                    .iter()
                    .filter(|row| row.attackers.contains(&group.attacker))
                    .count();
                if count > 0 && count < group_min {
                    for row in &mut assignments {
                        row.attackers.retain(|a| a != &group.attacker);
                    }
                }
            }
            assignments.retain(|row| !row.attackers.is_empty());
            if domain.permits_blocks(&assignments) {
                Some(PlayerChoice::Blockers { assignments })
            } else {
                allow_restart.then_some(PlayerChoice::Decline {})
            }
        }

        PlayerDomain::CombatDamage { sources } => {
            let mut assignments = Vec::new();
            for src in sources {
                if !src.total.as_rules_integer().is_positive() {
                    continue;
                }
                if src.trample_lethal.is_empty()
                    || src.single_recipient_only
                    || src.alternative.is_some()
                {
                    let allocation = src
                        .targets
                        .iter()
                        .map(|target| CombatAllocation {
                            source: src.source.clone(),
                            target: target.clone(),
                            amount: src.total.clone(),
                        })
                        .find(|row| src.permits_trample(std::slice::from_ref(row)))?;
                    assignments.push(allocation);
                    continue;
                }
                let mut remaining = src.total.as_rules_integer().clone();
                for min in &src.trample_lethal {
                    if !remaining.is_positive() {
                        break;
                    }
                    let take = if min.amount.as_rules_integer() <= &remaining {
                        min.amount.as_rules_integer().clone()
                    } else {
                        remaining.clone()
                    };
                    if take.is_positive() {
                        assignments.push(CombatAllocation {
                            source: src.source.clone(),
                            target: PlayerTarget::Object {
                                handle: min.blocker.clone(),
                            },
                            amount: rules_count_from_int(take.clone())?,
                        });
                        remaining = remaining.minus(&take);
                    }
                }
                if remaining.is_positive() {
                    let excess_target = src
                        .targets
                        .iter()
                        .find(|t| matches!(t, PlayerTarget::Seat { .. }))
                        .or_else(|| src.targets.iter().find(|target|
                            matches!(target, PlayerTarget::Object { handle } if Some(handle) == src.defending_object.as_ref())))?
                        .clone();
                    assignments.push(CombatAllocation {
                        source: src.source.clone(),
                        target: excess_target,
                        amount: rules_count_from_int(remaining)?,
                    });
                }
            }
            Some(PlayerChoice::CombatDamage { assignments })
        }

        PlayerDomain::Prevention { attempts, required } => {
            let mut remaining = required.as_rules_integer().clone();
            let mut allocations = Vec::new();
            for att in attempts {
                if !remaining.is_positive() {
                    break;
                }
                let take = if att.maximum.as_rules_integer() <= &remaining {
                    att.maximum.as_rules_integer().clone()
                } else {
                    remaining.clone()
                };
                if take.is_positive() {
                    allocations.push(PreventionAllocation {
                        attempt: att.attempt.clone(),
                        amount: rules_count_from_int(take.clone())?,
                    });
                    remaining = remaining.minus(&take);
                }
            }
            if remaining.is_positive() {
                return None;
            }
            Some(PlayerChoice::Prevention { allocations })
        }

        PlayerDomain::PromptChoice { prompt, .. } => {
            let reply = fallback_prompt_reply(prompt)?;
            Some(PlayerChoice::PromptChoice { reply })
        }
    }
}

fn fallback_prompt_reply(prompt: &PlayerPromptDomain) -> Option<PlayerPromptReply> {
    match prompt {
        PlayerPromptDomain::Objects {
            candidates,
            minimum,
            hidden,
            rules,
            ..
        } => {
            use crate::player_wire::PlayerSelectionRule;
            let min = minimum.as_rules_integer().to_usize()?;
            if candidates.len() < min {
                return None;
            }
            // Use only values explicitly disclosed by the engine. Among the same
            // number of picks, the cheapest first maximizes room under a ceiling.
            let mut indices: Vec<_> = (0..candidates.len()).collect();
            if !hidden {
                for rule in rules {
                    if let PlayerSelectionRule::MaxTotalManaValue { values, .. } = rule
                        && values.len() == candidates.len()
                    {
                        indices.sort_by_key(|&i| &values[i]);
                    }
                }
                for rule in rules {
                    if let PlayerSelectionRule::DistinctManaValues { values } = rule
                        && values.len() == candidates.len()
                    {
                        let mut seen = BTreeSet::new();
                        indices.retain(|&i| seen.insert(&values[i]));
                    }
                }
            }
            if indices.len() < min {
                return None;
            }
            indices.truncate(min);
            indices.sort_unstable();
            Some(PlayerPromptReply::Objects {
                objects: indices.into_iter().map(|i| candidates[i].clone()).collect(),
            })
        }
        PlayerPromptDomain::Players { seats, minimum, .. } => {
            let min = usize::from(*minimum);
            if seats.len() < min {
                return None;
            }
            Some(PlayerPromptReply::Players {
                seats: seats.iter().take(min).copied().collect(),
            })
        }
        PlayerPromptDomain::Options {
            options,
            minimum,
            allow_repeat,
            ..
        } => {
            let min = usize::from(*minimum);
            if min == 0 {
                return Some(PlayerPromptReply::Options {
                    options: Vec::new(),
                });
            }
            if options.len() >= min {
                Some(PlayerPromptReply::Options {
                    options: options.iter().take(min).map(|o| o.handle.clone()).collect(),
                })
            } else if *allow_repeat && let Some(first) = options.first() {
                Some(PlayerPromptReply::Options {
                    options: vec![first.handle.clone(); min],
                })
            } else {
                None
            }
        }
        PlayerPromptDomain::Number { minimum, .. } => Some(PlayerPromptReply::Number {
            value: minimum.clone(),
        }),
        PlayerPromptDomain::CardName { suggested_name, .. } => suggested_name
            .as_ref()
            .map(|name| PlayerPromptReply::CardName { name: name.clone() }),
        PlayerPromptDomain::Partition {
            candidates,
            pile_count,
            ..
        } => {
            let count = usize::from(*pile_count);
            if count < 2 {
                return None;
            }
            let mut piles: Vec<Vec<PlayerHandle>> = vec![Vec::new(); count];
            for (idx, handle) in candidates.iter().enumerate() {
                piles[idx % count].push(handle.clone());
            }
            Some(PlayerPromptReply::Partition { piles })
        }
        PlayerPromptDomain::Distribute { candidates, total } => {
            if *total == 0 {
                return Some(PlayerPromptReply::Distribution {
                    allocations: Vec::new(),
                });
            }
            Some(PlayerPromptReply::Distribution {
                allocations: vec![(candidates.first()?.clone(), *total)],
            })
        }
        PlayerPromptDomain::Text { .. } => Some(PlayerPromptReply::Text {
            value: "Pass".to_owned(),
        }),
        PlayerPromptDomain::Artist => Some(PlayerPromptReply::Text {
            value: "Rebecca Guay".to_owned(),
        }),
        PlayerPromptDomain::ArtistExcluding { excluded } => {
            let choice = if excluded.trim().eq_ignore_ascii_case("Rebecca Guay") {
                "John Avon"
            } else {
                "Rebecca Guay"
            };
            Some(PlayerPromptReply::Text {
                value: choice.to_owned(),
            })
        }
        PlayerPromptDomain::Targets {
            candidates,
            minimum,
            ..
        } => {
            let min = rules_count_to_usize(minimum);
            if candidates.len() < min {
                return None;
            }
            Some(PlayerPromptReply::Targets {
                targets: candidates.iter().take(min).cloned().collect(),
            })
        }
    }
}

fn select_trigger_modes(
    modes: &[PlayerImpulseMode],
    start: usize,
    needed: usize,
    allow_repeat: bool,
    distinct_targets: bool,
    used_targets: &mut BTreeSet<PlayerTarget>,
    chosen: &mut Vec<PlayerCastMode>,
) -> bool {
    if chosen.len() == needed {
        return true;
    }
    if start >= modes.len() || (!allow_repeat && modes.len() - start < needed - chosen.len()) {
        return false;
    }
    for idx in start..modes.len() {
        let mode = &modes[idx];
        let next_idx = if allow_repeat { idx } else { idx + 1 };
        let available: Vec<&PlayerTarget> = mode
            .targets
            .iter()
            .filter(|t| !distinct_targets || !used_targets.contains(*t))
            .collect();
        if let Some([m_min, _m_max]) = mode.multiple {
            if available.len() < m_min {
                continue;
            }
            let mut subset = Vec::with_capacity(m_min);
            if select_multiple_mode_targets(
                &available,
                0,
                m_min,
                &mut subset,
                mode.index,
                modes,
                next_idx,
                needed,
                allow_repeat,
                distinct_targets,
                used_targets,
                chosen,
            ) {
                return true;
            }
        } else if mode.target_required {
            for target_ref in available {
                let picked = target_ref.clone();
                used_targets.insert(picked.clone());
                chosen.push(PlayerCastMode {
                    mode: mode.index,
                    target: Some(picked.clone()),
                    targets: Vec::new(),
                });
                if select_trigger_modes(
                    modes,
                    next_idx,
                    needed,
                    allow_repeat,
                    distinct_targets,
                    used_targets,
                    chosen,
                ) {
                    return true;
                }
                chosen.pop();
                used_targets.remove(&picked);
            }
        } else {
            chosen.push(PlayerCastMode {
                mode: mode.index,
                target: None,
                targets: Vec::new(),
            });
            if select_trigger_modes(
                modes,
                next_idx,
                needed,
                allow_repeat,
                distinct_targets,
                used_targets,
                chosen,
            ) {
                return true;
            }
            chosen.pop();
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn select_multiple_mode_targets(
    available: &[&PlayerTarget],
    start: usize,
    m_min: usize,
    subset: &mut Vec<PlayerTarget>,
    mode_index: u8,
    modes: &[PlayerImpulseMode],
    next_mode_idx: usize,
    needed: usize,
    allow_repeat: bool,
    distinct_targets: bool,
    used_targets: &mut BTreeSet<PlayerTarget>,
    chosen: &mut Vec<PlayerCastMode>,
) -> bool {
    if subset.len() == m_min {
        for t in subset.iter() {
            used_targets.insert(t.clone());
        }
        chosen.push(PlayerCastMode {
            mode: mode_index,
            target: None,
            targets: subset.clone(),
        });
        if select_trigger_modes(
            modes,
            next_mode_idx,
            needed,
            allow_repeat,
            distinct_targets,
            used_targets,
            chosen,
        ) {
            return true;
        }
        chosen.pop();
        for t in subset.iter() {
            used_targets.remove(t);
        }
        return false;
    }
    if start >= available.len() || available.len() - start < m_min - subset.len() {
        return false;
    }
    for i in start..available.len() {
        subset.push(available[i].clone());
        if select_multiple_mode_targets(
            available,
            i + 1,
            m_min,
            subset,
            mode_index,
            modes,
            next_mode_idx,
            needed,
            allow_repeat,
            distinct_targets,
            used_targets,
            chosen,
        ) {
            return true;
        }
        subset.pop();
    }
    false
}

fn rules_count_to_usize(val: &RulesCount) -> usize {
    String::from(val.clone()).parse::<usize>().unwrap_or(0)
}

fn rules_count_from_int(val: RulesInteger) -> Option<RulesCount> {
    RulesCount::try_from(String::from(val)).ok()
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

    #[test]
    fn has_non_pass_play_respects_sound_flag() {
        let mut aff = PriorityAffordances::default();
        assert!(!aff.has_non_pass_play());
        aff.has_any_legal_non_pass = true;
        assert!(aff.has_non_pass_play());
    }

    #[test]
    fn fallback_observes_disclosed_mana_value_constraints_without_hidden_lookups() {
        use crate::player_wire::PlayerSelectionRule;
        let ids = ["a", "b", "c"].map(|s| PlayerHandle::try_from(s.to_string()).unwrap());
        let run = |rule| {
            let domain = PlayerPromptDomain::Objects {
                candidates: ids.to_vec(),
                minimum: RulesCount::try_from("2".to_owned()).unwrap(),
                maximum: RulesCount::try_from("2".to_owned()).unwrap(),
                hidden: false,
                rules: vec![rule],
            };
            let Some(PlayerPromptReply::Objects { objects }) = fallback_prompt_reply(&domain)
            else {
                panic!("expected an object selection");
            };
            objects
        };
        let values = vec![3.into(), 3.into(), 1.into()];
        let pair = vec![ids[0].clone(), ids[2].clone()];
        assert!(
            run(PlayerSelectionRule::DistinctManaValues {
                values: values.clone()
            }) == pair
        );
        assert!(run(PlayerSelectionRule::MaxTotalManaValue { values, maximum: 4 }) == pair);
        assert!(run(PlayerSelectionRule::DistinctManaValues { values: vec![] }) == ids[..2]);
    }

    #[test]
    fn fallback_command_satisfies_every_player_domain_and_prompt_subdomain() {
        use crate::player_wire::{
            AttackerDomain, BlockMinimum, BlockerDomain, CombatDamageDomain, DecisionVisibility,
            LegendDomain, NativeRevision, PlayerCounterKind, PlayerCounterQuantity, PlayerDecision,
            PlayerOption, PlayerPromptCategory, PlayerSeatView, PreventionDomain, TrampleMinimum,
        };

        let h = |id: u128| {
            PlayerHandle::try_from(format!("n1.{}", Uuid::from_u128(id))).expect("valid handle")
        };
        let rc = |n: &str| RulesCount::try_from(n.to_owned()).expect("valid count");
        let ri = |n: &str| RulesInteger::try_from(n.to_owned()).expect("valid int");

        let viewer = Uuid::from_u128(1001);
        let opp = Uuid::from_u128(1002);
        let roster = [viewer, opp];
        let basis = PlayerBasis {
            game_id: Uuid::from_u128(1003),
            context_id: Uuid::from_u128(1004),
            epoch: NativeRevision::from(0_u64),
            revision: NativeRevision::from(1_u64),
        };
        let opt1 = PlayerOption {
            take_effect: None,
            option_object: None,
            copy_choice: None,
            handle: h(1101),
            label: "Card A".into(),
        };
        let opt2 = PlayerOption {
            take_effect: None,
            option_object: None,
            copy_choice: None,
            handle: h(1102),
            label: "Card B".into(),
        };
        let t_opp = PlayerTarget::Seat { seat_id: opp };
        let t_obj1 = PlayerTarget::Object { handle: h(1103) };
        let t_obj2 = PlayerTarget::Object { handle: h(1104) };

        let cases: Vec<(&str, DecisionKind, PlayerDomain)> = vec![
            (
                "split-cast",
                DecisionKind::OptionalEffect,
                PlayerDomain::SplitCast {
                    left: None,
                    right: Box::new(PlayerDomain::CascadeCast {
                        target_slots: None,
                        allows_x: false,
                        spell: h(1101),
                        target_required: false,
                        targets: vec![],
                    }),
                },
            ),
            (
                "adventure-cast",
                DecisionKind::OptionalEffect,
                PlayerDomain::AdventureCast {
                    normal: None,
                    adventure: Box::new(PlayerDomain::ReboundCast {
                        target_slots: None,
                        allows_x: false,
                        spell: h(1101),
                        target_required: false,
                        targets: vec![],
                    }),
                },
            ),
            (
                "counter-removal",
                DecisionKind::CounterRemoval,
                PlayerDomain::CounterRemoval {
                    permanent: h(1103),
                    maximum: 2,
                    available: vec![PlayerCounterQuantity {
                        kind: PlayerCounterKind::PlusOne,
                        count: 2,
                    }],
                },
            ),
            (
                "trigger-modes-distinct",
                DecisionKind::Modes,
                PlayerDomain::TriggerModes {
                    source: None,
                    minimum: 2,
                    maximum: 2,
                    distinct_targets: true,
                    allow_repeat: false,
                    modes: vec![
                        PlayerImpulseMode {
                            label: None,
                            multiple: None,
                            index: 0,
                            target_required: true,
                            targets: vec![t_obj1.clone(), t_obj2.clone()],
                        },
                        PlayerImpulseMode {
                            label: None,
                            multiple: None,
                            index: 1,
                            target_required: true,
                            targets: vec![t_obj1.clone()],
                        },
                    ],
                },
            ),
            (
                "madness-cast",
                DecisionKind::OptionalEffect,
                PlayerDomain::MadnessCast {
                    target_slots: None,
                    allows_x: false,
                    x_mana_symbols: None,
                    spell: h(1101),
                    generic: rc("1"),
                    generic_offset: None,
                    minimum_total: None,
                    required: vec![],
                    mana_spend: None,
                    target_required: false,
                    targets: vec![],
                },
            ),
            (
                "impulse-cast",
                DecisionKind::OptionalEffect,
                PlayerDomain::ImpulseCast {
                    spell: h(1101),
                    hybrid_symbols: vec![],
                    allows_x: false,
                    x_mana_symbols: None,
                    allows_alternative: false,
                    alternative_targetless: false,
                    alternative_price: None,
                    modes: None,
                    permanent_targets: None,
                    fixed_targets: None,
                    target_slots: None,
                    generic: rc("0"),
                    generic_offset: None,
                    minimum_total: None,
                    required: vec![],
                    mana_spend: None,
                    target_required: false,
                    targets: vec![],
                },
            ),
            (
                "cascade-cast",
                DecisionKind::OptionalEffect,
                PlayerDomain::CascadeCast {
                    target_slots: None,
                    allows_x: false,
                    spell: h(1101),
                    target_required: false,
                    targets: vec![],
                },
            ),
            (
                "rebound-cast",
                DecisionKind::OptionalEffect,
                PlayerDomain::ReboundCast {
                    target_slots: None,
                    allows_x: false,
                    spell: h(1101),
                    target_required: false,
                    targets: vec![],
                },
            ),
            (
                "suspended-cast",
                DecisionKind::OptionalEffect,
                PlayerDomain::SuspendedCast {
                    target_slots: None,
                    allows_x: false,
                    spell: h(1101),
                    target_required: false,
                    targets: vec![],
                },
            ),
            (
                "library-search-single-required",
                DecisionKind::LibrarySearch,
                PlayerDomain::LibrarySearch {
                    shared_land_type: false,
                    restriction: None,
                    forest_and_plains: false,
                    mode: PlayerSearchMode::Single,
                    maximum: None,
                    cast_offers: vec![],
                    entry_color_offers: vec![],
                    entry_reveal_offers: vec![],
                    required: true,
                    inspected: vec!["Card A".into()],
                    eligible: vec![opt1.clone()],
                },
            ),
            (
                "library-search-required-timestamp-order",
                DecisionKind::LibrarySearch,
                PlayerDomain::LibrarySearch {
                    shared_land_type: false,
                    restriction: None,
                    forest_and_plains: false,
                    mode: PlayerSearchMode::BattlefieldTimestampOrder,
                    maximum: Some(4),
                    cast_offers: vec![],
                    entry_color_offers: vec![],
                    entry_reveal_offers: vec![],
                    required: true,
                    inspected: vec!["Card A".into(), "Card B".into()],
                    eligible: vec![opt1.clone(), opt2.clone()],
                },
            ),
            (
                "library-search-hand-graveyard",
                DecisionKind::LibrarySearch,
                PlayerDomain::LibrarySearch {
                    shared_land_type: false,
                    restriction: None,
                    forest_and_plains: false,
                    mode: PlayerSearchMode::HandGraveyard,
                    maximum: None,
                    cast_offers: vec![],
                    entry_color_offers: vec![],
                    entry_reveal_offers: vec![],
                    required: true,
                    inspected: vec!["Card A".into(), "Card B".into()],
                    eligible: vec![opt1.clone(), opt2.clone()],
                },
            ),
            (
                "library-search-battlefield-or-hand-required",
                DecisionKind::LibrarySearch,
                PlayerDomain::LibrarySearch {
                    shared_land_type: false,
                    restriction: None,
                    forest_and_plains: false,
                    mode: PlayerSearchMode::BattlefieldOrHand,
                    maximum: None,
                    cast_offers: vec![],
                    entry_color_offers: vec![],
                    entry_reveal_offers: vec![],
                    required: true,
                    inspected: vec!["Card A".into()],
                    eligible: vec![opt1.clone()],
                },
            ),
            (
                "library-top-scry",
                DecisionKind::Scry,
                PlayerDomain::LibraryTop {
                    inspected: vec![opt1.clone(), opt2.clone()],
                },
            ),
            (
                "library-top-surveil",
                DecisionKind::Surveil,
                PlayerDomain::LibraryTop {
                    inspected: vec![opt1.clone(), opt2.clone()],
                },
            ),
            (
                "options",
                DecisionKind::Mulligan,
                PlayerDomain::Options {
                    options: vec![opt1.clone(), opt2.clone()],
                    query: None,
                },
            ),
            (
                "objects",
                DecisionKind::Discard,
                PlayerDomain::Objects {
                    prior_votes: vec![],
                    prior_choices: vec![],
                    objects: vec![h(1101), h(1102)],
                    minimum: rc("1"),
                    maximum: rc("2"),
                    untap_constraints: None,
                },
            ),
            (
                "ordering",
                DecisionKind::OrderTriggers,
                PlayerDomain::Ordering {
                    oldest_first: false,
                    objects: vec![h(1101), h(1102)],
                    labels: vec![opt1.clone().into(), opt2.clone().into()],
                },
            ),
            (
                "number",
                DecisionKind::Number,
                PlayerDomain::Number {
                    minimum: ri("2"),
                    maximum: ri("5"),
                    mana_split: None,
                    piles: None,
                },
            ),
            (
                "target-list-flat",
                DecisionKind::Proliferate,
                PlayerDomain::TargetList {
                    targets: vec![t_opp.clone(), t_obj1.clone()],
                    minimum: rc("1"),
                    maximum: rc("2"),
                    secondary_targets: vec![],
                    target_slots: None,
                },
            ),
            (
                "target-list-slots",
                DecisionKind::TriggerTarget,
                PlayerDomain::TargetList {
                    targets: vec![],
                    minimum: rc("0"),
                    maximum: rc("0"),
                    secondary_targets: vec![],
                    target_slots: Some(vec![crate::player_wire::PlayerTargetSlotDomain {
                        slot_index: 0,
                        minimum: 1,
                        maximum: 1,
                        targets: vec![t_obj1.clone()],
                        per_player_seat_id: None,
                        division_total: None,
                    }]),
                },
            ),
            (
                "targets",
                DecisionKind::TriggerTarget,
                PlayerDomain::Targets {
                    targets: vec![t_opp.clone()],
                },
            ),
            (
                "legend",
                DecisionKind::KeepLegend,
                PlayerDomain::Legend {
                    conflicts: vec![LegendDomain {
                        conflict: h(1109),
                        objects: vec![h(1103), h(1104)],
                    }],
                },
            ),
            (
                "payment-optional",
                DecisionKind::ResolutionPayment,
                PlayerDomain::Payment {
                    payer_seat_id: None,
                    minimum_spend: vec![],
                    maximum_spend: vec![ManaSpend {
                        color: ManaColor::Red,
                        amount: rc("2"),
                    }],
                    total: rc("2"),
                    allow_decline: true,
                    up_to: false,
                    mana_spend: None,
                },
            ),
            (
                "payment-mandatory",
                DecisionKind::ResolutionPayment,
                PlayerDomain::Payment {
                    payer_seat_id: None,
                    minimum_spend: vec![ManaSpend {
                        color: ManaColor::Red,
                        amount: rc("1"),
                    }],
                    maximum_spend: vec![
                        ManaSpend {
                            color: ManaColor::Red,
                            amount: rc("2"),
                        },
                        ManaSpend {
                            color: ManaColor::Green,
                            amount: rc("2"),
                        },
                    ],
                    total: rc("3"),
                    allow_decline: false,
                    up_to: false,
                    mana_spend: None,
                },
            ),
            (
                "distribution",
                DecisionKind::Distribution,
                PlayerDomain::Distribution {
                    targets: vec![t_opp.clone(), t_obj1.clone()],
                    required: rc("3"),
                    minimum_per_target: rc("1"),
                },
            ),
            (
                "attack-cost",
                DecisionKind::DeclareAttackers,
                PlayerDomain::AttackCost {
                    generic: rc("2"),
                    white_phyrexian: rc("0"),
                    life_budget: None,
                    life: None,
                    extra_costs: vec![],
                    activations: vec![],
                    mana_spend: None,
                },
            ),
            (
                "attackers-required",
                DecisionKind::DeclareAttackers,
                PlayerDomain::Attackers {
                    staged_plan: vec![],
                    capped_defenders: vec![],
                    prices: vec![],
                    single_attacker: false,
                    attack_limits: vec![],
                    max_attackers: None,
                    forbid_odd_attack_count: None,
                    requires_attack: false,
                    allow_restart: false,
                    choices: vec![AttackerDomain {
                        prices: vec![],
                        band_qualities: vec![],
                        bands_with_other: vec![],
                        banding: false,
                        attacker: h(1103),
                        defenders: vec![t_opp.clone()],
                    }],
                    required: vec![h(1103)],
                },
            ),
            (
                "blockers-required-with-menace",
                DecisionKind::DeclareBlockers,
                PlayerDomain::Blockers {
                    defending_seat_id: Some(viewer),
                    single_blocker: false,
                    max_blockers: None,
                    staged_attackers: vec![],
                    staged_plan: vec![],
                    allow_restart: false,
                    choices: vec![
                        BlockerDomain {
                            free_single_block: None,
                            blocker: h(1103),
                            attackers: vec![h(1105)],
                            minimum: rc("1"),
                            maximum: rc("1"),
                        },
                        BlockerDomain {
                            free_single_block: None,
                            blocker: h(1104),
                            attackers: vec![h(1105)],
                            minimum: rc("0"),
                            maximum: rc("1"),
                        },
                    ],
                    required: vec![h(1103)],
                    at_most_one_blocker: vec![],
                    block_limits: vec![],
                    requires_block: false,
                    minimum_if_blocked: vec![BlockMinimum {
                        attacker: h(1105),
                        minimum: rc("2"),
                    }],
                },
            ),
            (
                "combat-damage-trample",
                DecisionKind::AssignCombatDamage,
                PlayerDomain::CombatDamage {
                    sources: vec![CombatDamageDomain {
                        source: h(1103),
                        targets: vec![t_obj2.clone(), t_opp.clone()],
                        total: rc("5"),
                        single_recipient_only: false,
                        alternative: None,
                        defending_object: None,
                        trample_lethal: vec![TrampleMinimum {
                            blocker: h(1104),
                            amount: rc("2"),
                        }],
                    }],
                },
            ),
            (
                "combat-damage-trample-to-permanent",
                DecisionKind::AssignCombatDamage,
                PlayerDomain::CombatDamage {
                    sources: vec![CombatDamageDomain {
                        source: h(1103),
                        targets: vec![t_obj2.clone(), PlayerTarget::Object { handle: h(1105) }],
                        total: rc("5"),
                        single_recipient_only: false,
                        alternative: None,
                        defending_object: Some(h(1105)),
                        trample_lethal: vec![TrampleMinimum {
                            blocker: h(1104),
                            amount: rc("2"),
                        }],
                    }],
                },
            ),
            (
                "prevention",
                DecisionKind::AllocatePrevention,
                PlayerDomain::Prevention {
                    attempts: vec![
                        PreventionDomain {
                            attempt: h(1106),
                            maximum: rc("2"),
                            label: "Dmg 1".into(),
                        },
                        PreventionDomain {
                            attempt: h(1107),
                            maximum: rc("3"),
                            label: "Dmg 2".into(),
                        },
                    ],
                    required: rc("4"),
                },
            ),
            // All 10 PlayerPromptDomain sub-domains:
            (
                "prompt-objects",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::Generic,
                    prompt: PlayerPromptDomain::Objects {
                        candidates: vec![h(1101), h(1102)],
                        rules: Vec::new(),
                        minimum: rc("1"),
                        maximum: rc("2"),
                        hidden: false,
                    },
                },
            ),
            (
                "prompt-players",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::Generic,
                    prompt: PlayerPromptDomain::Players {
                        seats: vec![viewer, opp],
                        minimum: 1,
                        maximum: 1,
                    },
                },
            ),
            (
                "prompt-options",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::Modal,
                    prompt: PlayerPromptDomain::Options {
                        per_player_seat_id: None,
                        options: vec![opt1.clone()],
                        minimum: 2,
                        maximum: 2,
                        allow_repeat: true,
                    },
                },
            ),
            (
                "prompt-number",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::Generic,
                    prompt: PlayerPromptDomain::Number {
                        minimum: ri("1"),
                        maximum: ri("10"),
                    },
                },
            ),
            (
                "prompt-card-name",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::Generic,
                    prompt: PlayerPromptDomain::CardName {
                        nonland_only: true,
                        creature_only: false,
                        name_filter: None,
                        suggested_name: Some("Lightning Bolt".into()),
                    },
                },
            ),
            (
                "prompt-partition",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::PileSplit,
                    prompt: PlayerPromptDomain::Partition {
                        candidates: vec![h(1101), h(1102), h(1103)],
                        pile_count: 2,
                        min_per_pile: 1,
                    },
                },
            ),
            (
                "prompt-distribute",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::Generic,
                    prompt: PlayerPromptDomain::Distribute {
                        candidates: vec![h(1101), h(1102)],
                        total: 3,
                    },
                },
            ),
            (
                "prompt-text",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::TabletopHonorSystem,
                    prompt: PlayerPromptDomain::Text {
                        prompt: "Choose a word".into(),
                    },
                },
            ),
            (
                "prompt-artist",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::Generic,
                    prompt: PlayerPromptDomain::Artist,
                },
            ),
            (
                "trigger-modes-multiple-backtrack",
                DecisionKind::Modes,
                PlayerDomain::TriggerModes {
                    source: None,
                    minimum: 2,
                    maximum: 2,
                    distinct_targets: true,
                    allow_repeat: false,
                    modes: vec![
                        PlayerImpulseMode {
                            label: None,
                            multiple: Some([1, 2]),
                            index: 0,
                            target_required: true,
                            targets: vec![t_obj1.clone(), t_obj2.clone()],
                        },
                        PlayerImpulseMode {
                            label: None,
                            multiple: None,
                            index: 1,
                            target_required: true,
                            targets: vec![t_obj1.clone()],
                        },
                    ],
                },
            ),
            (
                "attackers-capped-defenders-ordering",
                DecisionKind::DeclareAttackers,
                PlayerDomain::Attackers {
                    staged_plan: vec![],
                    capped_defenders: vec![opp],
                    prices: vec![],
                    single_attacker: false,
                    attack_limits: vec![],
                    max_attackers: None,
                    forbid_odd_attack_count: None,
                    requires_attack: false,
                    allow_restart: false,
                    choices: vec![
                        AttackerDomain {
                            prices: vec![],
                            band_qualities: vec![],
                            bands_with_other: vec![],
                            banding: false,
                            attacker: h(1103),
                            defenders: vec![t_opp.clone(), t_obj1.clone()],
                        },
                        AttackerDomain {
                            prices: vec![],
                            band_qualities: vec![],
                            bands_with_other: vec![],
                            banding: false,
                            attacker: h(1104),
                            defenders: vec![t_opp.clone()],
                        },
                    ],
                    required: vec![h(1103), h(1104)],
                },
            ),
            (
                "blockers-menace-spare-capacity",
                DecisionKind::DeclareBlockers,
                PlayerDomain::Blockers {
                    defending_seat_id: Some(viewer),
                    single_blocker: false,
                    max_blockers: None,
                    staged_attackers: vec![],
                    staged_plan: vec![],
                    allow_restart: false,
                    choices: vec![
                        BlockerDomain {
                            free_single_block: None,
                            blocker: h(1103),
                            attackers: vec![h(1105)],
                            minimum: rc("1"),
                            maximum: rc("1"),
                        },
                        BlockerDomain {
                            free_single_block: None,
                            blocker: h(1104),
                            attackers: vec![h(1106), h(1105)],
                            minimum: rc("1"),
                            maximum: rc("2"),
                        },
                    ],
                    required: vec![h(1103), h(1104)],
                    at_most_one_blocker: vec![],
                    block_limits: vec![],
                    requires_block: false,
                    minimum_if_blocked: vec![BlockMinimum {
                        attacker: h(1105),
                        minimum: rc("2"),
                    }],
                },
            ),
            (
                "prompt-artist-excluding-default",
                DecisionKind::PromptChoice,
                PlayerDomain::PromptChoice {
                    category: PlayerPromptCategory::Generic,
                    prompt: PlayerPromptDomain::ArtistExcluding {
                        excluded: "Rebecca Guay".into(),
                    },
                },
            ),
        ];

        let seat_view = |seat_id: Uuid| PlayerSeatView {
            shared_team_life: false,
            other_commander_damage: vec![],
            phased_out: vec![],
            emblems: vec![],
            monarch: false,
            city_blessing: false,
            speed: 0,
            search_reveal: None,
            search_reveals: vec![],
            face_down_reveals: vec![],
            cascade_reveals: vec![],
            seat_id,
            team_id: None,
            team_position: None,
            emperor_position: None,
            kingdoms_role: None,
            kingdoms_revealed: false,
            life: ri("20"),
            poison: rc("0"),
            counters: vec![],
            mana_pool: vec![],
            restricted_mana: vec![],
            mana_lots: vec![],
            hand_count: rc("0"),
            library_count: rc("40"),
            eliminated: false,
        };

        for (label, kind, domain) in cases {
            let decision = PlayerDecision {
                sector_subject: None,
                copy_preview: None,
                decision: h(1199),
                subject_label: None,
                casting_source: None,
                basis: basis.clone(),
                responding_seat_ids: vec![viewer],
                visibility: DecisionVisibility::RespondingSeat,
                kind,
                domain,
                deadline_at: None,
            };
            let snap = PlayerSnapshot {
                basis: basis.clone(),
                through_event_sequence: 1_u64.into(),
                viewer_seat_id: viewer,
                turn: None,
                players: vec![seat_view(viewer), seat_view(opp)],
                zones: vec![],
                visible_objects: vec![],
                stack: vec![],
                decisions: vec![decision.clone()],
                combat: None,
                cast_offers: None,
                action_offers: Vec::new(),
                land_play_offers: None,
                has_priority_action: None,
                planechase: None,
                archenemy: None,
            };
            let cmd = fallback_command(&snap)
                .unwrap_or_else(|| panic!("fallback_command returned None for {label}"));
            decision
                .validate_response(&cmd, viewer, &roster, &[])
                .unwrap_or_else(|err| {
                    panic!("fallback_command failed validate_response for {label}: {err}")
                });
        }
    }
}
