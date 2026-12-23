//! Ordered selection domains for special actions. The wire carries one probed
//! payment plus the controller's alternatives, never the Cartesian product.
use super::*;
use crate::player_wire::{
    MAX_PLAYER_ITEMS, PlayerObjectCostKind as Kind, PlayerObjectCostStep as Step,
};
use spellwake_engine::{
    activated::{CostExileZone, ExtraActivationCost as Cost},
    object_identity::{ObjectId, ObjectZone},
};

#[derive(Default)]
pub(super) struct Selections {
    pub examples: Vec<Vec<PlayerHandle>>,
    pub candidates: Vec<PlayerHandle>,
    pub steps: Vec<Step>,
    pub sacrifice: bool,
}

/// A selected source cost uses a separate engine origin from selected extras.
/// Quote either by the same ordered domain. Leave unsupported dependencies to
/// authoritative manual validation rather than claiming interchangeable cards.
pub(super) fn activation(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    source: ObjectId,
    price: spellwake_engine::activated::SourceCost,
    extras: &[Cost],
) -> Selections {
    use spellwake_engine::activated::{DiscardCostMode, GraveyardExileCost, SourceCost};
    if !price.uses_selected_cost_origin() {
        let mut quoted = selections(scope, snapshot, source, extras, false);
        if quoted.steps.len() > 1 && quoted.steps.iter().any(|step| step.kind == Kind::Reveal) {
            // Unlike turning face up, this command requires all handles distinct.
            return Selections::default();
        }
        quoted.examples.retain(|objects| !objects.is_empty());
        return quoted;
    }
    if extras.iter().any(Cost::uses_selected_objects) {
        return Selections::default();
    }
    let (kind, count) = match price {
        SourceCost::SacrificeSelected { count, .. } => (Kind::Sacrifice, u16::from(count)),
        SourceCost::ExileGraveyard { filter, .. } | SourceCost::GraveyardExileOther { filter } => {
            match filter {
                GraveyardExileCost::Creature {
                    pay_mana_cost: false,
                } => (Kind::Exile, 1),
                GraveyardExileCost::Filtered { count, .. } => (Kind::Exile, u16::from(count.get())),
                _ => return Selections::default(),
            }
        }
        SourceCost::PayLife {
            sacrifice: Some(_), ..
        } => (Kind::Sacrifice, 1),
        SourceCost::Discard { mode, .. } | SourceCost::GraveyardDiscard { mode } => match mode {
            DiscardCostMode::SelectedOne => (Kind::Discard, 1),
            DiscardCostMode::Filtered { count, .. } => (Kind::Discard, u16::from(count.get())),
            _ => return Selections::default(),
        },
        _ => return Selections::default(),
    };
    let game = scope.source.execution();
    let actor = scope.binding.actor;
    let Ok(evaluated) = game.evaluated_characteristics_shared() else {
        return Selections::default();
    };
    let candidates = snapshot
        .visible_objects
        .iter()
        .filter_map(|object| {
            let id = scope.object(&object.handle).ok()?;
            let valid =
                match price {
                    SourceCost::SacrificeSelected { filter, .. }
                    | SourceCost::PayLife {
                        sacrifice: Some(filter),
                        ..
                    } => game
                        .matches_selected_sacrifice(&evaluated, actor, source, id, filter)
                        .ok()?,
                    SourceCost::ExileGraveyard { filter, .. }
                    | SourceCost::GraveyardExileOther { filter } => {
                        let card = game.window().cards().get(id)?;
                        card.zone() == ObjectZone::Graveyard(actor)
                            && card.card_id().is_some()
                            && (source != id
                                || !matches!(price, SourceCost::GraveyardExileOther { .. }))
                            && match filter {
                                GraveyardExileCost::Creature {
                                    pay_mana_cost: false,
                                } => evaluated.get(id)?.is_creature(),
                                GraveyardExileCost::Filtered { filter, .. } => game
                                    .object_matches_filter_preview(filter, id, actor, Some(source)),
                                _ => false,
                            }
                    }
                    SourceCost::Discard { mode, .. } | SourceCost::GraveyardDiscard { mode } => {
                        evaluated.get(id)?.zone == ObjectZone::Hand(actor)
                            && match mode {
                                DiscardCostMode::Filtered { filter, .. } => game
                                    .object_matches_filter_preview(filter, id, actor, Some(source)),
                                DiscardCostMode::SelectedOne => true,
                                _ => false,
                            }
                    }
                    _ => false,
                };
            valid.then(|| object.handle.clone())
        })
        .collect::<Vec<_>>();
    if count == 0 || usize::from(count) > candidates.len() {
        return Selections::default();
    }
    if candidates.len() > MAX_PLAYER_ITEMS {
        if let Some(error) = &scope.probe_error {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
        return Selections::default();
    }
    Selections {
        examples: vec![candidates[..usize::from(count)].to_vec()],
        steps: vec![Step {
            kind,
            count,
            candidates,
        }],
        ..Default::default()
    }
}

pub(super) fn selections(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    source: ObjectId,
    extras: &[Cost],
    turn_face_up: bool,
) -> Selections {
    if !extras.iter().any(Cost::uses_selected_objects) {
        return Selections {
            examples: vec![vec![]],
            ..Default::default()
        };
    }
    let game = scope.source.execution();
    let actor = scope.binding.actor;
    let Ok(evaluated) = game.evaluated_characteristics_shared() else {
        return Selections::default();
    };
    let mut steps = Vec::new();
    let mut total = 0;
    for cost in extras.iter().filter(|c| c.uses_selected_objects()) {
        let (kind, filter, count) = match cost {
            Cost::RevealHand {
                filter,
                count: Some(n),
                whole_hand: false,
                ..
            } => (Kind::Reveal, filter, usize::from(n.get())),
            Cost::SacrificePermanent {
                filter,
                distinct_names: false,
                ..
            } => {
                let Some(count) = game.activation_object_count(actor, source, cost) else {
                    return Selections::default();
                };
                (Kind::Sacrifice, filter, count)
            }
            Cost::TapPermanent {
                filter,
                count: Some(n),
                min_total_power: None,
                ..
            } if !turn_face_up => (Kind::Tap, filter, usize::from(n.get())),
            Cost::UntapPermanent { filter, count, .. } if !turn_face_up => {
                (Kind::Untap, filter, usize::from(count.get()))
            }
            Cost::BouncePermanent {
                filter,
                count: Some(n),
                ..
            } => (Kind::Return, filter, usize::from(n.get())),
            Cost::DiscardCards {
                filter,
                count: Some(n),
                whole_hand: false,
                random: false,
                distinct_names: false,
            } => (Kind::Discard, filter, usize::from(n.get())),
            Cost::ExileObjects {
                share_card_type: false,
                filter,
                distinct_names: false,
                ..
            } => {
                let Some(count) = game.activation_object_count(actor, source, cost) else {
                    return Selections::default();
                };
                (Kind::Exile, filter, count)
            }
            _ => return Selections::default(),
        };
        if count == 0 {
            continue;
        }
        if count > MAX_PLAYER_ITEMS - total {
            if let Some(error) = &scope.probe_error {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
            return Selections::default();
        }
        total += count;
        let candidates = snapshot
            .visible_objects
            .iter()
            .filter_map(|object| {
                let view = native_characteristics(scope, Some(&evaluated), &object.handle)?;
                let controlled =
                    view.zone == ObjectZone::Battlefield && view.controller == Some(actor);
                let hand = view.zone == ObjectZone::Hand(actor);
                let grave = view.zone == ObjectZone::Graveyard(actor);
                let eligible = match cost {
                    Cost::RevealHand {
                        allow_controlled, ..
                    } => view.object != source && (hand || (*allow_controlled && controlled)),
                    Cost::SacrificePermanent { .. } => {
                        let rule =
                            spellwake_engine::activated::SelectedSacrificeFilter::Matching(*filter);
                        return ((!turn_face_up || view.object != source)
                            && game
                                .matches_selected_sacrifice(
                                    &evaluated,
                                    actor,
                                    source,
                                    view.object,
                                    rule,
                                )
                                .ok()?)
                        .then(|| object.handle.clone());
                    }
                    Cost::BouncePermanent { .. }
                    | Cost::TapPermanent { .. }
                    | Cost::UntapPermanent { .. } => {
                        return ((!turn_face_up || view.object != source)
                            && game.matches_status_or_return_cost(
                                &evaluated,
                                actor,
                                Some(source),
                                view.object,
                                cost,
                            ))
                        .then(|| object.handle.clone());
                    }
                    Cost::DiscardCards { .. } => view.object != source && hand,
                    Cost::ExileObjects {
                        zone,
                        exclude_source,
                        ..
                    } => {
                        (!(turn_face_up || *exclude_source) || view.object != source)
                            && match zone {
                                CostExileZone::Hand => hand,
                                CostExileZone::Graveyard => grave,
                                CostExileZone::Battlefield => controlled,
                                CostExileZone::BattlefieldOrGraveyard => controlled || grave,
                                CostExileZone::OutsideTheGame => {
                                    view.zone == ObjectZone::OutsideTheGame(actor)
                                }
                                CostExileZone::GraveyardTopMatching => false,
                            }
                    }
                    _ => false,
                };
                (eligible
                    && game.object_matches_filter_preview(
                        *filter,
                        view.object,
                        actor,
                        Some(source),
                    ))
                .then(|| object.handle.clone())
            })
            .collect::<Vec<_>>();
        if count > candidates.len() {
            return Selections::default();
        }
        if candidates.len() > MAX_PLAYER_ITEMS {
            if let Some(error) = &scope.probe_error {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
            return Selections::default();
        }
        steps.push(Step {
            kind,
            count: count as u16,
            candidates,
        });
    }

    if turn_face_up && steps.len() == 1 && matches!(steps[0].kind, Kind::Reveal | Kind::Sacrifice) {
        let Step {
            kind,
            count,
            candidates,
        } = steps.remove(0);
        let count = usize::from(count);
        if kind == Kind::Sacrifice {
            return Selections {
                examples: vec![candidates[..count].to_vec()],
                candidates,
                sacrifice: true,
                ..Default::default()
            };
        }
        let (examples, candidates) =
            mana_choices::cost_object_choices_checked(scope, candidates, count);
        return Selections {
            examples,
            candidates,
            ..Default::default()
        };
    }
    let Some(example) = witness(&steps) else {
        return Selections::default();
    };
    Selections {
        examples: vec![example],
        steps,
        ..Default::default()
    }
}

fn witness(steps: &[Step]) -> Option<Vec<PlayerHandle>> {
    use spellwake_engine::activated::{ObjectDemand, object_payment};
    let demands = steps
        .iter()
        .map(|step| ObjectDemand {
            candidates: &step.candidates,
            count: usize::from(step.count),
            reveal: step.kind == Kind::Reveal,
        })
        .collect::<Vec<_>>();
    object_payment(&demands)
}
