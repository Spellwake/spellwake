//! Explicit mana announcements. Never include these choices in automatic taps.
use super::*;
use spellwake_engine::{
    mana::{ManaOutput, ManaOutputModifier, ManaSacrificeCost, SpecialColorYield},
    object_identity::ObjectZone,
};

// A short list fits the ability picker. For larger independent costs,
// project one validated action plus the whole visible domain. The submitted
// objects still go through the engine, including distinctness and payment.
pub(super) fn cost_object_choices<T: Clone>(items: Vec<T>, count: usize) -> (Vec<Vec<T>>, Vec<T>) {
    if count == 0 || count > items.len() || items.len() > crate::player_wire::MAX_PLAYER_ITEMS {
        return (vec![], vec![]);
    }
    if items.len() > count && (items.len() > 8 || count > 1) {
        return (vec![items[..count].to_vec()], items);
    }
    if count == items.len() {
        return (vec![items], vec![]);
    }
    (items.into_iter().map(|item| vec![item]).collect(), vec![])
}

pub(super) fn cost_object_choices_checked<T: Clone>(
    scope: &NativeScope<'_>,
    items: Vec<T>,
    count: usize,
) -> (Vec<Vec<T>>, Vec<T>) {
    if count > 0 && count <= items.len() && items.len() > crate::player_wire::MAX_PLAYER_ITEMS {
        if let Some(error) = &scope.probe_error {
            error.get_or_init(|| NativeBridgeError::TargetCapacity);
        }
        return (vec![], vec![]);
    }
    cost_object_choices(items, count)
}

#[test]
fn cost_domains_keep_every_object_beyond_the_proposal_budget() {
    for (size, count, expected) in [(129, 1, 129), (17, 2, 136), (11, 3, 165)] {
        let (sample, domain) = cost_object_choices((0..size).collect(), count);
        assert_eq!(sample, vec![(0..count).collect::<Vec<_>>()]);
        assert_eq!(domain, (0..size).collect::<Vec<_>>());
        assert_eq!(
            (0..count).fold(1, |n, i| n * (domain.len() - i) / (i + 1)),
            expected
        );
    }
}

fn quantity(colors: &[ManaColor]) -> PlayerPayment {
    let mut counts = BTreeMap::new();
    for &color in colors {
        *counts.entry(color).or_default() += 1;
    }
    PlayerPayment {
        spend: build_spend_vec(counts).unwrap_or_default(),
        ..empty_payment()
    }
}

fn project_payment(
    scope: &NativeScope<'_>,
    payment: &spellwake_engine::mana::ManaPayment,
    lots: &[spellwake_engine::mana::RestrictedManaSpend],
) -> Option<PlayerPayment> {
    Some(PlayerPayment {
        spend: payment
            .spend
            .iter()
            .map(|row| {
                Some(ManaSpend {
                    color: wire_mana_color(row.mana_type),
                    amount: RulesCount::try_from(String::from(row.amount.clone())).ok()?,
                })
            })
            .collect::<Option<_>>()?,
        restricted_mana: project_lots(scope, lots)?,
        ..empty_payment()
    })
}

pub(super) fn activation_payment(
    scope: &NativeScope<'_>,
    current: &ObjectCharacteristics,
    selected: &spellwake_engine::activated::ActivatedAbility,
    terms: &spellwake_engine::characteristics::ActivationTerms,
    price: &ParsedManaCost,
    has_x: bool,
) -> Option<ManaPlan> {
    let game = scope.source.execution();
    if !price.hybrid.is_empty() || price.snow != 0 || game.restricted_mana().is_empty() {
        return None;
    }
    let cost = price.concrete_price();
    let (payment, lots) = game
        .activation_floating_payment(scope.binding.actor, current, selected, terms, &cost, has_x)
        .ok()?;
    Some(ManaPlan {
        payment: project_payment(scope, &payment, &lots)?,
        ..ManaPlan::free()
    })
}

/// Return one verified colour allocation and the engine's full interval
/// for each input. Never expand their Cartesian product.
fn input_choices(
    scope: &NativeScope<'_>,
    current: &ObjectCharacteristics,
    cost: &ManaCost,
) -> Option<(PlayerPayment, Vec<crate::player_wire::PlayerManaInput>)> {
    let game = scope.source.execution();
    let actor = scope
        .source
        .mana_activation_actor(scope.binding.actor)
        .ok()?;
    let bands = game.mana_ability_inputs(actor, current, cost).ok()?;
    let witness = spellwake_engine::effects::EffectWindow::mana_input_witness(cost, &bands);
    let lots = game
        .mana_ability_input_lots(actor, current, cost, &witness)
        .ok()?;
    let payment = project_payment(scope, &witness, &lots)?;
    let mut options = Vec::new();
    let mut flexible = 0;
    let mut has_lot_choice = false;
    let mut slack = spellwake_contracts::RulesInteger::from(0);
    let mut min_sum = spellwake_contracts::RulesInteger::from(0);
    let count = |n: spellwake_contracts::RulesInteger| RulesCount::try_from(String::from(n)).ok();
    for row in bands {
        let color = wire_mana_color(row.mana_type);
        min_sum = min_sum.plus(&row.minimum);
        if row.maximum > row.minimum {
            flexible += 1;
            slack = slack.plus(&row.maximum.minus(&row.minimum));
        }
        if !row.restricted.is_empty()
            && (row.unrestricted.is_positive() || row.restricted.len() > 1)
        {
            has_lot_choice = true;
        }
        let restricted = project_lots(scope, &row.restricted)?;
        options.push(crate::player_wire::PlayerManaInput {
            color,
            minimum: count(row.minimum)?,
            maximum: count(row.maximum)?,
            unrestricted: count(row.unrestricted)?,
            restricted,
        });
    }
    let flex = cost.total().minus(&min_sum);
    if !has_lot_choice && (!flex.is_positive() || slack <= flex || flexible < 2) {
        options.clear();
    }
    Some((payment, options))
}

/// Quote a dynamic output using the same paid lots and cost objects as the eventual command.
pub(super) fn output_after_payment(
    scope: &NativeScope<'_>,
    source: spellwake_engine::object_identity::ObjectId,
    ability: spellwake_engine::mana::ManaAbilityRef,
    payment: Option<&PlayerPayment>,
    cost_objects: Option<&[spellwake_engine::object_identity::ObjectId]>,
) -> Result<Option<spellwake_engine::mana::ManaBundleDomain>, NativeBridgeError> {
    let lots = payment
        .map(|price| scope.restricted_payment(price))
        .transpose()?
        .unwrap_or_default();
    let price = payment.map(crate::native_game::translate::payment);
    let actor = scope
        .source
        .mana_activation_actor(scope.binding.actor)
        .map_err(|e| NativeBridgeError::Native(Box::new(e)))?;
    scope
        .source
        .execution()
        .mana_bundle_after_payment(actor, source, ability, price.as_ref(), &lots, cost_objects)
        .map_err(|error| {
            let cause = spellwake_engine::game::GameError::Effect(error);
            scope.observe_fault(&cause);
            NativeBridgeError::Native(Box::new(cause))
        })
}

// Keep the player's exact input colours and output bundle. The engine
// allocates compatible lots in a single pass over the actual mana pool.
fn fund_from_lots(
    scope: &NativeScope<'_>,
    current: &ObjectCharacteristics,
    cost: Option<&ManaCost>,
    action: &mut PlayerAction,
) -> bool {
    let Some(cost) = cost else { return false };
    let (PlayerAction::ActivateManaWithPayment { payment, .. }
    | PlayerAction::ActivateHybridMana { payment, .. }) = action
    else {
        return false;
    };
    attach_input_lots(scope, current, cost, payment) && propose_single(scope, action).is_ok()
}

fn attach_input_lots(
    scope: &NativeScope<'_>,
    current: &ObjectCharacteristics,
    cost: &ManaCost,
    payment: &mut PlayerPayment,
) -> bool {
    let game = scope.source.execution();
    let Ok(actor) = scope.source.mana_activation_actor(scope.binding.actor) else {
        return false;
    };
    let Ok(lots) = game.mana_ability_input_lots(
        actor,
        current,
        cost,
        &crate::native_game::translate::payment(payment),
    ) else {
        return false;
    };
    if lots.is_empty() {
        return false;
    }
    let Some(rows) = project_lots(scope, &lots) else {
        return false;
    };
    payment.restricted_mana = rows;
    true
}

fn project_lots(
    scope: &NativeScope<'_>,
    lots: &[spellwake_engine::mana::RestrictedManaSpend],
) -> Option<Vec<crate::player_wire::PlayerRestrictedManaSpend>> {
    let game = scope.source.execution();
    lots.iter()
        .map(|lot| {
            crate::native_game::projection::project_restricted_mana_spend(
                lot.mana_type,
                &lot.restriction,
                &lot.amount,
                game.creature_vocabulary(),
                |seat| {
                    scope
                        .binding
                        .seats
                        .iter()
                        .find(|entry| entry.native_seat == seat)
                        .map(|entry| entry.seat_id)
                        .ok_or(crate::native_game::NativeProjectionError::MissingNativeValue)
                },
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .ok()
}

pub(super) fn probe(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    ability: &PlayerHandle,
    current: &ObjectCharacteristics,
    out: &mut LegalActionSurface,
) {
    let Ok(NativeReference::ManaAbility { ability: id, .. }) = scope.reference(ability) else {
        return;
    };
    let Some(raw) = current.mana_output(id) else {
        return;
    };
    let mut output = raw.as_ref();
    let mut selected = None;
    let Ok(actor) = scope.source.mana_activation_actor(scope.binding.actor) else {
        return;
    };
    let Ok(cost) = scope
        .source
        .execution()
        .mana_ability_input_price(actor, current, id)
    else {
        return;
    };
    while let ManaOutput::Modified {
        modifier,
        output: inner,
    } = output
    {
        match modifier {
            ManaOutputModifier::TapControlledArtifact => selected = Some((modifier, 1)),
            ManaOutputModifier::TapControlledPermanents { count, .. } => {
                selected = Some((modifier, usize::from(*count)))
            }
            ManaOutputModifier::Sacrifice(value)
                if !matches!(value, ManaSacrificeCost::Source { .. }) =>
            {
                selected = Some((modifier, 1));
                break;
            }
            _ => {}
        }
        output = inner;
    }
    let source = &object.handle;
    let mut proposals = vec![];
    let mut bundle_domain = None;
    let mut mana_inputs = Vec::new();
    let mut candidates = Vec::new();
    if let Some((modifier, count)) = selected {
        // The budget counts eligible combinations. A land or an opponent's
        // creature must never crowd a legal sacrifice out of the search.
        let game = scope.source.execution();
        let Ok(evaluated) = game.evaluated_characteristics_shared() else {
            return;
        };
        let own: Vec<_> = snapshot
            .visible_objects
            .iter()
            .filter(|o| {
                let Some(view) = native_characteristics(scope, Some(&evaluated), &o.handle) else {
                    return false;
                };
                if view.zone != ObjectZone::Battlefield || view.controller != Some(actor) {
                    return false;
                }
                if let ManaOutputModifier::Sacrifice(cost) = modifier {
                    return game.mana_sacrifice_candidate(&evaluated, actor, *cost, view.object);
                }
                if view.cant_become_tapped_except_attacking
                    || !game
                        .window()
                        .cards()
                        .get(view.object)
                        .is_some_and(|c| c.tapped() == Some(false))
                {
                    return false;
                }
                match modifier {
                    ManaOutputModifier::TapControlledArtifact => view.has_type(CardType::Artifact),
                    ManaOutputModifier::TapControlledPermanents {
                        filter, tap_source, ..
                    } => {
                        (!tap_source || view.object != current.object)
                            && game.object_matches_filter_preview(
                                **filter,
                                view.object,
                                actor,
                                Some(current.object),
                            )
                    }
                    _ => false,
                }
            })
            .map(|o| o.handle.clone())
            .collect();
        let payment = if let Some(cost) = cost.as_ref() {
            let Some((sample, inputs)) = input_choices(scope, current, cost) else {
                return;
            };
            mana_inputs = inputs;
            Some(sample)
        } else {
            None
        };
        let (samples, domain) = cost_object_choices_checked(scope, own, count);
        candidates = domain;
        if matches!(
            output,
            ManaOutput::Dynamic(spellwake_engine::mana::DynamicManaYield::GreatestCreaturePower)
        ) {
            for objects in samples {
                if out.action_offers.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                    if let Some(error) = &scope.probe_error {
                        error.get_or_init(|| NativeBridgeError::TargetCapacity);
                    }
                    return;
                }
                let Ok(native_objects) = scope.objects(&objects) else {
                    continue;
                };
                let mut input = payment.clone();
                let mut result = output_after_payment(
                    scope,
                    current.object,
                    id,
                    input.as_ref(),
                    Some(&native_objects),
                );
                if result.is_err()
                    && let (Some(price), Some(cost)) = (&mut input, cost.as_ref())
                    && attach_input_lots(scope, current, cost, price)
                {
                    result = output_after_payment(
                        scope,
                        current.object,
                        id,
                        Some(price),
                        Some(&native_objects),
                    );
                }
                let Ok(domain) = result else { continue };
                let Some((bundle, range)) = output_choice(domain) else {
                    continue;
                };
                let action = PlayerAction::ActivateManaWithCostObjects {
                    payment: input,
                    bundle: range.is_some().then_some(bundle),
                    source: source.clone(),
                    ability: ability.clone(),
                    objects,
                };
                if propose_single(scope, &action).is_ok() {
                    if !offer_special(
                        scope,
                        &mut out.action_offers,
                        &mut out.special_actions,
                        action,
                        vec![],
                    ) {
                        return;
                    }
                    if let Some(offer) = out.action_offers.last_mut() {
                        offer.object_candidates.clone_from(&candidates);
                        offer.mana_bundle = range;
                        offer.quote_mana_output = !mana_inputs.is_empty() || !candidates.is_empty();
                        offer.mana_inputs.clone_from(&mana_inputs);
                    }
                }
            }
            return;
        }
        if let Some(domain) = scope
            .source
            .execution()
            .mana_bundle_domain(current.object, output)
        {
            let colors: Vec<_> = domain.colors.into_iter().map(wire_mana_color).collect();
            let Some(&first) = colors.first() else { return };
            let count_fn = |n: spellwake_contracts::RulesInteger| {
                RulesCount::try_from(String::from(n)).expect("nonnegative mana quantity")
            };
            let minimum = count_fn(domain.minimum);
            let maximum = count_fn(domain.maximum);
            let mut sample = empty_payment();
            if minimum.as_rules_integer().is_positive() {
                sample.spend.push(crate::player_wire::ManaSpend {
                    color: first,
                    amount: minimum.clone(),
                });
            }
            if minimum != maximum || colors.len() > 1 {
                bundle_domain = Some(crate::player_wire::PlayerManaBundle {
                    colors,
                    minimum,
                    maximum,
                });
            }
            for objects in samples {
                proposals.push(PlayerAction::ActivateManaWithCostObjects {
                    payment: payment.clone(),
                    bundle: Some(sample.clone()),
                    source: source.clone(),
                    ability: ability.clone(),
                    objects,
                });
            }
        } else {
            for objects in samples {
                proposals.push(PlayerAction::ActivateManaWithCostObjects {
                    payment: payment.clone(),
                    bundle: None,
                    source: source.clone(),
                    ability: ability.clone(),
                    objects,
                });
            }
        }
    } else if matches!(
        output,
        ManaOutput::SpecialColor(SpecialColorYield::ChosenPlayerColor)
    ) {
        for player in &snapshot.players {
            proposals.push(PlayerAction::ActivateManaForPlayer {
                source: source.clone(),
                ability: ability.clone(),
                recipient_seat_id: player.seat_id,
            });
        }
    } else {
        let pool = native_actor_pool(scope.source, actor);
        let mut payments = Vec::new();
        if let ManaOutput::SpecialColor(SpecialColorYield::HybridFilter { colors }) = output {
            let act_policy = scope
                .source
                .execution()
                .activation_mana_spend_policy(actor, current.object);
            let to_native = |c: ManaColor| match c {
                ManaColor::White => ManaType::White,
                ManaColor::Blue => ManaType::Blue,
                ManaColor::Black => ManaType::Black,
                ManaColor::Red => ManaType::Red,
                ManaColor::Green => ManaType::Green,
                ManaColor::Colourless => ManaType::Colourless,
            };
            payments = pool
                .iter()
                .filter(|&(_, &n)| n > 0)
                .map(|(&color, _)| color)
                .filter(|&pool_color| {
                    colors
                        .iter()
                        .any(|&req| act_policy.can_pay_pip(to_native(pool_color), req))
                })
                .map(|color| quantity(&[color]))
                .collect();
        } else if let Some(cost) = cost.as_ref() {
            let Some((sample, inputs)) = input_choices(scope, current, cost) else {
                return;
            };
            mana_inputs = inputs;
            payments.push(sample);
        }
        if matches!(
            output,
            ManaOutput::Dynamic(spellwake_engine::mana::DynamicManaYield::GreatestCreaturePower)
        ) {
            let inputs = if cost.is_some() {
                payments.into_iter().map(Some).collect()
            } else {
                vec![None]
            };
            for mut input in inputs {
                if out.action_offers.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
                    if let Some(error) = &scope.probe_error {
                        error.get_or_init(|| NativeBridgeError::TargetCapacity);
                    }
                    return;
                }
                let mut result =
                    output_after_payment(scope, current.object, id, input.as_ref(), None);
                if result.is_err()
                    && let (Some(price), Some(cost)) = (&mut input, cost.as_ref())
                    && attach_input_lots(scope, current, cost, price)
                {
                    result = output_after_payment(scope, current.object, id, Some(price), None);
                }
                let Ok(domain) = result else { continue };
                let Some((bundle, range)) = output_choice(domain) else {
                    continue;
                };
                let action = match (input, range.is_some()) {
                    (Some(payment), true) => PlayerAction::ActivateHybridMana {
                        source: source.clone(),
                        ability: ability.clone(),
                        payment,
                        bundle,
                    },
                    (None, true) => PlayerAction::ActivateManaWithBundle {
                        source: source.clone(),
                        ability: ability.clone(),
                        bundle,
                    },
                    (Some(payment), false) => PlayerAction::ActivateManaWithPayment {
                        source: source.clone(),
                        ability: ability.clone(),
                        payment,
                    },
                    (None, false) => continue,
                };
                if propose_single(scope, &action).is_ok() {
                    if !offer_special(
                        scope,
                        &mut out.action_offers,
                        &mut out.special_actions,
                        action,
                        vec![],
                    ) {
                        return;
                    }
                    if let Some(offer) = out.action_offers.last_mut() {
                        offer.mana_bundle = range;
                        offer.quote_mana_output = !mana_inputs.is_empty();
                        offer.mana_inputs.clone_from(&mana_inputs);
                    }
                }
            }
            return;
        }
        if let Some(domain) = scope
            .source
            .execution()
            .mana_bundle_domain(current.object, output)
        {
            let colors: Vec<_> = domain.colors.into_iter().map(wire_mana_color).collect();
            let Some(&first) = colors.first() else { return };
            let mut bundles = Vec::new();
            if domain.maximum == 2.into() && domain.minimum == domain.maximum {
                // The exact pair domain has at most fifteen entries.
                for (i, &left) in colors.iter().enumerate() {
                    for &right in &colors[i + usize::from(domain.distinct)..] {
                        bundles.push(quantity(&[left, right]));
                    }
                }
            } else {
                let count = |n: spellwake_contracts::RulesInteger| {
                    RulesCount::try_from(String::from(n)).expect("nonnegative mana quantity")
                };
                let minimum = count(domain.minimum);
                let maximum = count(domain.maximum);
                let mut sample = empty_payment();
                if minimum.as_rules_integer().is_positive() {
                    sample.spend.push(crate::player_wire::ManaSpend {
                        color: first,
                        amount: minimum.clone(),
                    });
                }
                if minimum != maximum || colors.len() > 1 {
                    bundle_domain = Some(crate::player_wire::PlayerManaBundle {
                        colors,
                        minimum,
                        maximum,
                    });
                }
                bundles.push(sample);
            }
            for bundle in bundles {
                if cost.is_none() {
                    proposals.push(PlayerAction::ActivateManaWithBundle {
                        source: source.clone(),
                        ability: ability.clone(),
                        bundle,
                    });
                } else {
                    for payment in &payments {
                        proposals.push(PlayerAction::ActivateHybridMana {
                            source: source.clone(),
                            ability: ability.clone(),
                            payment: payment.clone(),
                            bundle: bundle.clone(),
                        });
                    }
                }
            }
        } else {
            for payment in payments {
                proposals.push(PlayerAction::ActivateManaWithPayment {
                    source: source.clone(),
                    ability: ability.clone(),
                    payment,
                });
            }
        }
    }
    for mut action in proposals {
        if out.action_offers.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
            if let Some(error) = &scope.probe_error {
                error.get_or_init(|| NativeBridgeError::TargetCapacity);
            }
            return;
        }
        if propose_single(scope, &action).is_ok()
            || fund_from_lots(scope, current, cost.as_ref(), &mut action)
        {
            if !offer_special(
                scope,
                &mut out.action_offers,
                &mut out.special_actions,
                action,
                vec![],
            ) {
                return;
            }
            if let Some(offer) = out.action_offers.last_mut() {
                offer.object_candidates.clone_from(&candidates);
                offer.mana_bundle.clone_from(&bundle_domain);
                offer.mana_inputs.clone_from(&mana_inputs);
            }
        }
    }
}

fn output_choice(
    domain: Option<spellwake_engine::mana::ManaBundleDomain>,
) -> Option<(PlayerPayment, Option<crate::player_wire::PlayerManaBundle>)> {
    let mut bundle = empty_payment();
    let range = if let Some(domain) = domain {
        let colors: Vec<_> = domain.colors.into_iter().map(wire_mana_color).collect();
        let first = *colors.first()?;
        let minimum = RulesCount::try_from(String::from(domain.minimum)).ok()?;
        let maximum = RulesCount::try_from(String::from(domain.maximum)).ok()?;
        bundle.spend.push(ManaSpend {
            color: first,
            amount: minimum.clone(),
        });
        Some(crate::player_wire::PlayerManaBundle {
            colors,
            minimum,
            maximum,
        })
    } else {
        None
    };

    Some((bundle, range))
}

/// A read-only quote, restricted to an already issued variable payment.
/// Use the same post-cost state and final action validation as the first offer.
pub(crate) fn quote_mana_output(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    viewer: Uuid,
    command: &PlayerCommand,
) -> Result<Option<crate::player_wire::PlayerActionOffer>, NativeBridgeError> {
    if viewer != snapshot.viewer_seat_id
        || viewer != scope.viewer_seat_id()
        || command.basis != snapshot.basis
        || &command.basis != scope.basis()
        || command.validate().is_err()
    {
        return Ok(None);
    }
    let (source, ability, payment, cost_objects) = match &command.action {
        PlayerAction::ActivateManaWithPayment {
            source,
            ability,
            payment,
        } => (source, ability, Some(payment), None),
        PlayerAction::ActivateManaWithCostObjects {
            source,
            ability,
            objects,
            payment,
            bundle: None,
        } => (source, ability, payment.as_ref(), Some(objects.as_slice())),
        _ => return Ok(None),
    };
    let Some(offer) = snapshot.action_offers.iter().find(|offer| {
        offer.quote_mana_output
            && offer.taps.is_empty()
            && match &offer.action {
                PlayerAction::ActivateManaWithPayment {
                    source: s,
                    ability: a,
                    ..
                }
                | PlayerAction::ActivateHybridMana {
                    source: s,
                    ability: a,
                    ..
                } => {
                    cost_objects.is_none()
                        && !offer.mana_inputs.is_empty()
                        && s == source
                        && a == ability
                }
                PlayerAction::ActivateManaWithCostObjects {
                    source: s,
                    ability: a,
                    ..
                } => {
                    cost_objects.is_some()
                        && (!offer.mana_inputs.is_empty() || !offer.object_candidates.is_empty())
                        && s == source
                        && a == ability
                }
                _ => false,
            }
    }) else {
        return Ok(None);
    };
    let staged = scope.staged_probe();
    let Ok(NativeReference::ManaAbility {
        source: object,
        ability: id,
    }) = staged.reference(ability)
    else {
        return Ok(None);
    };
    let Ok(native_objects) = cost_objects
        .map(|handles| staged.objects(handles))
        .transpose()
    else {
        return Ok(None);
    };
    let domain = match output_after_payment(&staged, object, id, payment, native_objects.as_deref())
    {
        Ok(domain) => domain,
        Err(error) => {
            if let Some(cause) = error.native_error() {
                staged.observe_fault(cause);
            }
            staged.checked_probe()?;
            if error.probe_unavailable() {
                return Err(error);
            }
            return Ok(None);
        }
    };
    staged.checked_probe()?;
    let Some((bundle, range)) = output_choice(domain) else {
        return Ok(None);
    };
    let action = match &command.action {
        PlayerAction::ActivateManaWithPayment {
            source,
            ability,
            payment,
        } => {
            if range.is_some() {
                PlayerAction::ActivateHybridMana {
                    source: source.clone(),
                    ability: ability.clone(),
                    payment: payment.clone(),
                    bundle,
                }
            } else {
                command.action.clone()
            }
        }
        PlayerAction::ActivateManaWithCostObjects {
            source,
            ability,
            objects,
            payment,
            ..
        } => PlayerAction::ActivateManaWithCostObjects {
            source: source.clone(),
            ability: ability.clone(),
            objects: objects.clone(),
            payment: payment.clone(),
            bundle: range.is_some().then_some(bundle),
        },
        _ => return Ok(None),
    };
    if let Err(error) = propose_single(&staged, &action) {
        if let Some(cause) = error.native_error() {
            staged.observe_fault(cause);
        }
        staged.checked_probe()?;
        if error.probe_unavailable() {
            return Err(error);
        }
        return Ok(None);
    }
    staged.checked_probe()?;
    Ok(Some(crate::player_wire::PlayerActionOffer {
        action,
        mana_bundle: range,
        quote_mana_output: false,
        mana_inputs: vec![],
        object_candidates: vec![],
        ..offer.clone()
    }))
}
