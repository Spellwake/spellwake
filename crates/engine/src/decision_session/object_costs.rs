//! Domain 4a: Engine-owned multi-step object cost (`object_payment`) discovery and
//! step-by-step interactive legality queries (activated abilities, mana abilities,
//! and turn-face-up special actions).
use super::{DecisionSession, types::*};
use crate::{
    activated::{
        CostExileZone, DiscardCostMode, ExtraActivationCost as Cost, GraveyardExileCost,
        ObjectDemand, SelectedSacrificeFilter, SourceCost, object_payment,
    },
    object_identity::{ObjectId, ObjectZone},
};
use std::collections::BTreeSet;

#[derive(Default, Debug, Clone)]
pub(crate) struct ObjectCostSelections {
    pub examples: Vec<Vec<ObjectId>>,
    pub candidates: Vec<ObjectId>,
    pub steps: Vec<ObjectCostStep>,
    pub sacrifice: bool,
}

pub(crate) fn cost_object_choices<T: Clone>(items: Vec<T>, count: usize) -> (Vec<Vec<T>>, Vec<T>) {
    if count == 0 || count > items.len() || items.len() > MAX_DECISION_ITEMS {
        return (Vec::new(), Vec::new());
    }
    if items.len() > count && (items.len() > 8 || count > 1) {
        return (vec![items[..count].to_vec()], items);
    }
    if count == items.len() {
        return (vec![items], Vec::new());
    }
    (
        items.into_iter().map(|item| vec![item]).collect(),
        Vec::new(),
    )
}

impl DecisionSession<'_> {
    pub(crate) fn cost_object_choices_checked<T: Clone>(
        &self,
        items: Vec<T>,
        count: usize,
    ) -> (Vec<Vec<T>>, Vec<T>) {
        if count > 0 && count <= items.len() && items.len() > MAX_DECISION_ITEMS {
            self.record_capacity_exceeded();
            return (Vec::new(), Vec::new());
        }
        cost_object_choices(items, count)
    }

    /// Engine-owned step-by-step legality and remaining requirements for a multi-step
    /// object cost (`object_payment`) given already-selected objects.
    #[must_use]
    pub fn query_object_payment_step(
        &self,
        steps: &[ObjectCostStep],
        selected: &[ObjectId],
    ) -> ObjectPaymentStepQuery {
        let mut per_step_remaining = Vec::with_capacity(steps.len());
        let mut cursor = 0usize;
        let mut current_step_index = None;
        let mut removed_so_far: BTreeSet<ObjectId> = BTreeSet::new();
        let mut invalid_prefix = false;

        for (step_idx, step) in steps.iter().enumerate() {
            let need = usize::from(step.count);
            let taken = selected.len().saturating_sub(cursor).min(need);
            let slice = &selected[cursor..cursor + taken];
            let mut seen_in_step = BTreeSet::new();
            for &obj in slice {
                if !step.candidates.contains(&obj)
                    || !seen_in_step.insert(obj)
                    || removed_so_far.contains(&obj)
                {
                    invalid_prefix = true;
                }
                if step.kind != ObjectCostKind::Reveal {
                    removed_so_far.insert(obj);
                }
            }
            cursor += taken;
            let rem = need.saturating_sub(taken);
            per_step_remaining.push(rem);
            if rem > 0 && current_step_index.is_none() {
                current_step_index = Some(step_idx);
            }
        }
        if selected.len() > cursor {
            invalid_prefix = true;
        }

        let total_remaining: usize = per_step_remaining.iter().sum();
        if invalid_prefix {
            return ObjectPaymentStepQuery {
                complete: false,
                can_submit: false,
                current_step_index,
                remaining_in_current_step: current_step_index
                    .map_or(0, |idx| per_step_remaining[idx]),
                total_remaining,
                per_step_remaining,
                legal_next_candidates: Vec::new(),
            };
        }

        if total_remaining == 0 {
            return ObjectPaymentStepQuery {
                complete: true,
                can_submit: true,
                current_step_index: None,
                remaining_in_current_step: 0,
                total_remaining: 0,
                per_step_remaining,
                legal_next_candidates: Vec::new(),
            };
        }

        let active_idx = current_step_index.expect("total_remaining > 0");
        let active_step = &steps[active_idx];
        let step_start: usize = steps[..active_idx]
            .iter()
            .map(|s| usize::from(s.count))
            .sum();
        let already_in_active: BTreeSet<ObjectId> =
            selected[step_start..].iter().copied().collect();

        // Filter candidates for the active step to those that preserve at least one
        // valid bipartite completion across all remaining steps via `object_payment`.
        let mut legal_next_candidates = Vec::new();
        for &cand in &active_step.candidates {
            if already_in_active.contains(&cand) || removed_so_far.contains(&cand) {
                continue;
            }
            let mut next_removed = removed_so_far.clone();
            if active_step.kind != ObjectCostKind::Reveal {
                next_removed.insert(cand);
            }
            let mut remaining_pools: Vec<(Vec<ObjectId>, usize, bool)> = Vec::new();
            for (idx, step) in steps.iter().enumerate().skip(active_idx) {
                let rem = if idx == active_idx {
                    per_step_remaining[idx].saturating_sub(1)
                } else {
                    per_step_remaining[idx]
                };
                if rem == 0 {
                    continue;
                }
                let pool: Vec<ObjectId> = step
                    .candidates
                    .iter()
                    .copied()
                    .filter(|id| {
                        !next_removed.contains(id)
                            && (idx != active_idx
                                || (*id != cand && !already_in_active.contains(id)))
                    })
                    .collect();
                remaining_pools.push((pool, rem, step.kind == ObjectCostKind::Reveal));
            }
            let demands: Vec<ObjectDemand<'_, ObjectId>> = remaining_pools
                .iter()
                .map(|(pool, count, reveal)| ObjectDemand {
                    candidates: pool.as_slice(),
                    count: *count,
                    reveal: *reveal,
                })
                .collect();
            if demands.is_empty() || object_payment(&demands).is_some() {
                legal_next_candidates.push(cand);
            }
        }

        ObjectPaymentStepQuery {
            complete: false,
            can_submit: false,
            current_step_index: Some(active_idx),
            remaining_in_current_step: per_step_remaining[active_idx],
            total_remaining,
            per_step_remaining,
            legal_next_candidates,
        }
    }

    /// Engine-owned step-by-step legality for combat declaration extra object costs
    /// (`AttackCost` tap / sacrifice / return-to-hand), where taps and zone-removals
    /// reserve independently while removed permanents are excluded from later steps.
    pub fn query_combat_object_cost_step(
        &self,
        selected: &[ObjectId],
    ) -> Result<Option<(ObjectPaymentStepQuery, Vec<ObjectCostStep>)>, DecisionSessionError> {
        let Some(pending) = self.state.pending_decision() else {
            return Ok(None);
        };
        if pending.chooser() != self.actor {
            return Ok(None);
        }
        let cost = match pending.frame() {
            crate::game::RuleFrame::Combat(crate::combat::CombatDecision::Attackers(f)) => {
                f.payment()
            }
            crate::game::RuleFrame::Combat(crate::combat::CombatDecision::Blockers(f)) => {
                f.payment()
            }
            _ => None,
        };
        let Some(cost) = cost else {
            return Ok(None);
        };
        if cost.extra_costs.is_empty() {
            return Ok(None);
        }
        let Ok(options) = self.state.execution().combat_payment_options() else {
            return Ok(None);
        };
        let mut steps = Vec::with_capacity(cost.extra_costs.len());
        for (extra, candidates) in cost.extra_costs.iter().zip(options.candidates) {
            let (kind, count) = match extra {
                Cost::TapPermanent { count: Some(n), .. } => {
                    (ObjectCostKind::Tap, u16::from(n.get()))
                }
                Cost::SacrificePermanent { count: Some(n), .. } => {
                    (ObjectCostKind::Sacrifice, u16::from(n.get()))
                }
                Cost::BouncePermanent { count: Some(n), .. } => {
                    (ObjectCostKind::Return, u16::from(n.get()))
                }
                _ => return Ok(None),
            };
            steps.push(ObjectCostStep {
                kind,
                count,
                candidates,
            });
        }

        let mut per_step_remaining = Vec::with_capacity(steps.len());
        let mut cursor = 0usize;
        let mut current_step_index = None;
        let mut tapped = BTreeSet::new();
        let mut removed = BTreeSet::new();
        let mut invalid = false;

        for (step_idx, step) in steps.iter().enumerate() {
            let need = usize::from(step.count);
            let taken = selected.len().saturating_sub(cursor).min(need);
            let slice = &selected[cursor..cursor + taken];
            let is_tap = step.kind == ObjectCostKind::Tap;
            let mut seen_in_step = BTreeSet::new();
            for &obj in slice {
                if !step.candidates.contains(&obj)
                    || !seen_in_step.insert(obj)
                    || removed.contains(&obj)
                    || (is_tap && tapped.contains(&obj))
                {
                    invalid = true;
                }
                if is_tap {
                    tapped.insert(obj);
                } else {
                    removed.insert(obj);
                }
            }
            cursor += taken;
            let rem = need.saturating_sub(taken);
            per_step_remaining.push(rem);
            if rem > 0 && current_step_index.is_none() {
                current_step_index = Some(step_idx);
            }
        }
        if selected.len() > cursor {
            invalid = true;
        }
        let total_remaining: usize = per_step_remaining.iter().sum();
        if invalid {
            return Ok(Some((
                ObjectPaymentStepQuery {
                    complete: false,
                    can_submit: false,
                    current_step_index,
                    remaining_in_current_step: current_step_index
                        .map_or(0, |idx| per_step_remaining[idx]),
                    total_remaining,
                    per_step_remaining,
                    legal_next_candidates: Vec::new(),
                },
                steps,
            )));
        }
        if total_remaining == 0 {
            return Ok(Some((
                ObjectPaymentStepQuery {
                    complete: true,
                    can_submit: true,
                    current_step_index: None,
                    remaining_in_current_step: 0,
                    total_remaining: 0,
                    per_step_remaining,
                    legal_next_candidates: Vec::new(),
                },
                steps,
            )));
        }

        let active_idx = current_step_index.expect("total_remaining > 0");
        let active_step = &steps[active_idx];
        let is_tap = active_step.kind == ObjectCostKind::Tap;
        let step_start: usize = steps[..active_idx]
            .iter()
            .map(|s| usize::from(s.count))
            .sum();
        let already_in_active: BTreeSet<ObjectId> =
            selected[step_start..].iter().copied().collect();

        let mut legal_next_candidates = Vec::new();
        for &cand in &active_step.candidates {
            if already_in_active.contains(&cand)
                || removed.contains(&cand)
                || (is_tap && tapped.contains(&cand))
            {
                continue;
            }
            let mut next_tapped = tapped.clone();
            let mut next_removed = removed.clone();
            if is_tap {
                next_tapped.insert(cand);
            } else {
                next_removed.insert(cand);
            }
            // Check remaining steps of the same conflict class (taps vs removals) via `object_payment`.
            let mut remaining_pools: Vec<(Vec<ObjectId>, usize)> = Vec::new();
            for (idx, step) in steps.iter().enumerate().skip(active_idx) {
                if (step.kind == ObjectCostKind::Tap) != is_tap {
                    continue;
                }
                let rem = if idx == active_idx {
                    per_step_remaining[idx].saturating_sub(1)
                } else {
                    per_step_remaining[idx]
                };
                if rem == 0 {
                    continue;
                }
                let pool: Vec<ObjectId> = step
                    .candidates
                    .iter()
                    .copied()
                    .filter(|id| {
                        !next_removed.contains(id)
                            && (!is_tap || !next_tapped.contains(id))
                            && (idx != active_idx
                                || (*id != cand && !already_in_active.contains(id)))
                    })
                    .collect();
                remaining_pools.push((pool, rem));
            }
            let demands: Vec<ObjectDemand<'_, ObjectId>> = remaining_pools
                .iter()
                .map(|(pool, count)| ObjectDemand {
                    candidates: pool.as_slice(),
                    count: *count,
                    reveal: false,
                })
                .collect();
            if demands.is_empty() || object_payment(&demands).is_some() {
                legal_next_candidates.push(cand);
            }
        }

        Ok(Some((
            ObjectPaymentStepQuery {
                complete: false,
                can_submit: false,
                current_step_index: Some(active_idx),
                remaining_in_current_step: per_step_remaining[active_idx],
                total_remaining,
                per_step_remaining,
                legal_next_candidates,
            },
            steps,
        )))
    }

    pub(crate) fn activation_object_selections(
        &self,
        source: ObjectId,
        price: SourceCost,
        extras: &[Cost],
    ) -> ObjectCostSelections {
        if !price.uses_selected_cost_origin() {
            let mut quoted = self.extra_cost_object_selections(source, extras, false);
            if quoted.steps.len() > 1
                && quoted
                    .steps
                    .iter()
                    .any(|step| step.kind == ObjectCostKind::Reveal)
            {
                return ObjectCostSelections::default();
            }
            quoted.examples.retain(|objects| !objects.is_empty());
            return quoted;
        }
        if extras.iter().any(Cost::uses_selected_objects) {
            return ObjectCostSelections::default();
        }
        let (kind, count) = match price {
            SourceCost::SacrificeSelected { count, .. } => {
                (ObjectCostKind::Sacrifice, u16::from(count))
            }
            SourceCost::ExileGraveyard { filter, .. }
            | SourceCost::GraveyardExileOther { filter } => match filter {
                GraveyardExileCost::Creature {
                    pay_mana_cost: false,
                } => (ObjectCostKind::Exile, 1),
                GraveyardExileCost::Filtered { count, .. } => {
                    (ObjectCostKind::Exile, u16::from(count.get()))
                }
                _ => return ObjectCostSelections::default(),
            },
            SourceCost::PayLife {
                sacrifice: Some(_), ..
            } => (ObjectCostKind::Sacrifice, 1),
            SourceCost::Discard { mode, .. } | SourceCost::GraveyardDiscard { mode } => {
                match mode {
                    DiscardCostMode::SelectedOne => (ObjectCostKind::Discard, 1),
                    DiscardCostMode::Filtered { count, .. } => {
                        (ObjectCostKind::Discard, u16::from(count.get()))
                    }
                    _ => return ObjectCostSelections::default(),
                }
            }
            _ => return ObjectCostSelections::default(),
        };
        let game = self.state.execution();
        let actor = self.actor;
        let Ok(evaluated) = self.evaluated() else {
            return ObjectCostSelections::default();
        };
        let candidates: Vec<ObjectId> =
            self.visible_object_ids()
                .into_iter()
                .filter(|&id| match price {
                    SourceCost::SacrificeSelected { filter, .. }
                    | SourceCost::PayLife {
                        sacrifice: Some(filter),
                        ..
                    } => game
                        .matches_selected_sacrifice(&evaluated, actor, source, id, filter)
                        .unwrap_or(false),
                    SourceCost::ExileGraveyard { filter, .. }
                    | SourceCost::GraveyardExileOther { filter } => {
                        let Some(card) = game.window().cards().get(id) else {
                            return false;
                        };
                        card.zone() == ObjectZone::Graveyard(actor)
                            && card.card_id().is_some()
                            && (source != id
                                || !matches!(price, SourceCost::GraveyardExileOther { .. }))
                            && match filter {
                                GraveyardExileCost::Creature {
                                    pay_mana_cost: false,
                                } => evaluated.get(id).is_some_and(|v| v.is_creature()),
                                GraveyardExileCost::Filtered { filter, .. } => game
                                    .object_matches_filter_preview(filter, id, actor, Some(source)),
                                _ => false,
                            }
                    }
                    SourceCost::Discard { mode, .. } | SourceCost::GraveyardDiscard { mode } => {
                        evaluated
                            .get(id)
                            .is_some_and(|v| v.zone == ObjectZone::Hand(actor))
                            && match mode {
                                DiscardCostMode::Filtered { filter, .. } => game
                                    .object_matches_filter_preview(filter, id, actor, Some(source)),
                                DiscardCostMode::SelectedOne => true,
                                _ => false,
                            }
                    }
                    _ => false,
                })
                .collect();
        if count == 0 || usize::from(count) > candidates.len() {
            return ObjectCostSelections::default();
        }
        if candidates.len() > MAX_DECISION_ITEMS {
            self.record_capacity_exceeded();
            return ObjectCostSelections::default();
        }
        ObjectCostSelections {
            examples: vec![candidates[..usize::from(count)].to_vec()],
            steps: vec![ObjectCostStep {
                kind,
                count,
                candidates,
            }],
            ..Default::default()
        }
    }

    pub(crate) fn extra_cost_object_selections(
        &self,
        source: ObjectId,
        extras: &[Cost],
        turn_face_up: bool,
    ) -> ObjectCostSelections {
        if !extras.iter().any(Cost::uses_selected_objects) {
            return ObjectCostSelections {
                examples: vec![Vec::new()],
                ..Default::default()
            };
        }
        let game = self.state.execution();
        let actor = self.actor;
        let Ok(evaluated) = self.evaluated() else {
            return ObjectCostSelections::default();
        };
        let visible = self.visible_object_ids();
        let mut steps = Vec::new();
        let mut total = 0usize;
        for cost in extras.iter().filter(|c| c.uses_selected_objects()) {
            let (kind, filter, count) = match cost {
                Cost::RevealHand {
                    filter,
                    count: Some(n),
                    whole_hand: false,
                    ..
                } => (ObjectCostKind::Reveal, filter, usize::from(n.get())),
                Cost::SacrificePermanent {
                    filter,
                    distinct_names: false,
                    ..
                } => {
                    let Some(count) = game.activation_object_count(actor, source, cost) else {
                        return ObjectCostSelections::default();
                    };
                    (ObjectCostKind::Sacrifice, filter, count)
                }
                Cost::TapPermanent {
                    filter,
                    count: Some(n),
                    min_total_power: None,
                    ..
                } if !turn_face_up => (ObjectCostKind::Tap, filter, usize::from(n.get())),
                Cost::UntapPermanent { filter, count, .. } if !turn_face_up => {
                    (ObjectCostKind::Untap, filter, usize::from(count.get()))
                }
                Cost::BouncePermanent {
                    filter,
                    count: Some(n),
                    ..
                } => (ObjectCostKind::Return, filter, usize::from(n.get())),
                Cost::DiscardCards {
                    filter,
                    count: Some(n),
                    whole_hand: false,
                    random: false,
                    distinct_names: false,
                } => (ObjectCostKind::Discard, filter, usize::from(n.get())),
                Cost::ExileObjects {
                    share_card_type: false,
                    filter,
                    distinct_names: false,
                    ..
                } => {
                    let Some(count) = game.activation_object_count(actor, source, cost) else {
                        return ObjectCostSelections::default();
                    };
                    (ObjectCostKind::Exile, filter, count)
                }
                _ => return ObjectCostSelections::default(),
            };
            if count == 0 {
                continue;
            }
            if count > MAX_DECISION_ITEMS - total {
                self.record_capacity_exceeded();
                return ObjectCostSelections::default();
            }
            total += count;
            let candidates: Vec<ObjectId> = visible
                .iter()
                .copied()
                .filter(|&id| {
                    let Some(view) = evaluated.get(id) else {
                        return false;
                    };
                    let controlled =
                        view.zone == ObjectZone::Battlefield && view.controller == Some(actor);
                    let hand = view.zone == ObjectZone::Hand(actor);
                    let grave = view.zone == ObjectZone::Graveyard(actor);
                    match cost {
                        Cost::SacrificePermanent { .. } => {
                            let rule = SelectedSacrificeFilter::Matching(*filter);
                            (!turn_face_up || id != source)
                                && game
                                    .matches_selected_sacrifice(&evaluated, actor, source, id, rule)
                                    .unwrap_or(false)
                        }
                        Cost::BouncePermanent { .. }
                        | Cost::TapPermanent { .. }
                        | Cost::UntapPermanent { .. } => {
                            (!turn_face_up || id != source)
                                && game.matches_status_or_return_cost(
                                    &evaluated,
                                    actor,
                                    Some(source),
                                    id,
                                    cost,
                                )
                        }
                        _ => {
                            let eligible = match cost {
                                Cost::RevealHand {
                                    allow_controlled, ..
                                } => id != source && (hand || (*allow_controlled && controlled)),
                                Cost::DiscardCards { .. } => id != source && hand,
                                Cost::ExileObjects {
                                    zone,
                                    exclude_source,
                                    ..
                                } => {
                                    (!(turn_face_up || *exclude_source) || id != source)
                                        && match zone {
                                            CostExileZone::Hand => hand,
                                            CostExileZone::Graveyard => grave,
                                            CostExileZone::Battlefield => controlled,
                                            CostExileZone::BattlefieldOrGraveyard => {
                                                controlled || grave
                                            }
                                            CostExileZone::OutsideTheGame => {
                                                view.zone == ObjectZone::OutsideTheGame(actor)
                                            }
                                            CostExileZone::GraveyardTopMatching => false,
                                        }
                                }
                                _ => false,
                            };
                            eligible
                                && game.object_matches_filter_preview(
                                    *filter,
                                    id,
                                    actor,
                                    Some(source),
                                )
                        }
                    }
                })
                .collect();
            if count > candidates.len() {
                return ObjectCostSelections::default();
            }
            if candidates.len() > MAX_DECISION_ITEMS {
                self.record_capacity_exceeded();
                return ObjectCostSelections::default();
            }
            steps.push(ObjectCostStep {
                kind,
                count: count as u16,
                candidates,
            });
        }

        if turn_face_up
            && steps.len() == 1
            && matches!(
                steps[0].kind,
                ObjectCostKind::Reveal | ObjectCostKind::Sacrifice
            )
        {
            let ObjectCostStep {
                kind,
                count,
                candidates,
            } = steps.remove(0);
            let count = usize::from(count);
            if kind == ObjectCostKind::Sacrifice {
                return ObjectCostSelections {
                    examples: vec![candidates[..count].to_vec()],
                    candidates,
                    sacrifice: true,
                    ..Default::default()
                };
            }
            let (examples, candidates) = self.cost_object_choices_checked(candidates, count);
            return ObjectCostSelections {
                examples,
                candidates,
                ..Default::default()
            };
        }
        let Some(example) = object_cost_witness(&steps) else {
            return ObjectCostSelections::default();
        };
        ObjectCostSelections {
            examples: vec![example],
            steps,
            ..Default::default()
        }
    }
}

pub(crate) fn object_cost_witness(steps: &[ObjectCostStep]) -> Option<Vec<ObjectId>> {
    let demands: Vec<ObjectDemand<'_, ObjectId>> = steps
        .iter()
        .map(|step| ObjectDemand {
            candidates: &step.candidates,
            count: usize::from(step.count),
            reveal: step.kind == ObjectCostKind::Reveal,
        })
        .collect();
    object_payment(&demands)
}
