//! Domain 4b: Engine-owned mana-input / restricted-lot allocation steps, explicit
//! mana ability choice probing, and dynamic mana output quoting.
use super::{DecisionSession, mana_solver::build_spend_vec, types::*};
use crate::{
    activated::ActivatedAbility,
    characteristics::{ActivationTerms, ObjectCharacteristics},
    game::{GameCommand, GameError},
    mana::{
        DynamicManaYield, ManaAbilityRef, ManaBundleDomain, ManaCost, ManaOutput,
        ManaOutputModifier, ManaPayment, ManaSacrificeCost, ManaSpend, ManaType,
        RestrictedManaSpend, SpecialColorYield,
    },
    object_identity::{ObjectId, ObjectZone},
    program::CardType,
};
use spellwake_contracts::RulesInteger;
use std::collections::BTreeMap;

fn quantity_payment(colors: &[ManaType]) -> ManaPayment {
    let mut counts = BTreeMap::new();
    for &color in colors {
        *counts.entry(color).or_default() += 1u32;
    }
    ManaPayment {
        from_lots: BTreeMap::new(),
        spend: build_spend_vec(counts),
    }
}

fn bundle_map_from_colors(colors: &[ManaType]) -> BTreeMap<ManaType, RulesInteger> {
    let mut counts = BTreeMap::new();
    for &color in colors {
        let entry = counts.entry(color).or_insert_with(|| RulesInteger::from(0));
        *entry = entry.plus(&1.into());
    }
    counts
}

fn bundle_map_from_payment(payment: &ManaPayment) -> BTreeMap<ManaType, RulesInteger> {
    payment
        .spend
        .iter()
        .filter(|s| s.amount.is_positive())
        .map(|s| (s.mana_type, s.amount.clone()))
        .collect()
}

fn output_choice(
    domain: Option<ManaBundleDomain>,
) -> Option<(ManaPayment, Option<ManaBundleRange>)> {
    let mut bundle = ManaPayment::default();
    let range = if let Some(domain) = domain {
        let first = *domain.colors.first()?;
        if domain.minimum.is_positive() {
            bundle.spend.push(ManaSpend {
                mana_type: first,
                amount: domain.minimum.clone(),
            });
        }
        Some(ManaBundleRange {
            colors: domain.colors.into_iter().collect(),
            minimum: domain.minimum,
            maximum: domain.maximum,
        })
    } else {
        None
    };
    Some((bundle, range))
}

impl DecisionSession<'_> {
    pub(crate) fn activation_floating_plan(
        &self,
        current: &ObjectCharacteristics,
        selected: &ActivatedAbility,
        terms: &ActivationTerms,
        price: &ParsedManaCost,
        has_x: bool,
    ) -> Option<ManaPlan> {
        let game = self.state.execution();
        if !price.hybrid.is_empty() || price.snow != 0 || game.restricted_mana().is_empty() {
            return None;
        }
        let cost = price.concrete_price();
        let (payment, lots) = game
            .activation_floating_payment(self.actor, current, selected, terms, &cost, has_x)
            .ok()?;
        Some(ManaPlan {
            payment: NativePayment {
                payment,
                restricted_mana: lots,
                ..NativePayment::default()
            },
            ..ManaPlan::free()
        })
    }

    /// Step-by-step legality and remaining requirements for a mana-input &
    /// restricted-lot allocation (Domain 4).
    pub fn query_mana_input_step(
        &self,
        source: ObjectId,
        ability: ManaAbilityRef,
        selected_spend: &BTreeMap<ManaType, RulesInteger>,
        selected_lots: &[RestrictedManaSpend],
        cost_objects: Option<&[ObjectId]>,
    ) -> Result<Option<ManaInputStepQuery>, DecisionSessionError> {
        let evaluated = self.evaluated()?;
        let Some(current) = evaluated.get(source) else {
            return Ok(None);
        };
        let Ok(actor) = self.state.mana_activation_actor(self.actor) else {
            return Ok(None);
        };
        let game = self.state.execution();
        let Ok(Some(cost)) = game.mana_ability_input_price(actor, current, ability) else {
            return Ok(None);
        };
        let Ok(bands) = game.mana_ability_inputs(actor, current, &cost) else {
            return Ok(None);
        };
        let total_required = cost.total();
        let paid_total = selected_spend
            .values()
            .fold(RulesInteger::from(0), |acc, n| acc.plus(n));
        let remaining_total = total_required.minus(&paid_total);

        let mut inputs = Vec::with_capacity(bands.len());
        let mut valid_bounds = true;
        for band in bands {
            let chosen = selected_spend
                .get(&band.mana_type)
                .cloned()
                .unwrap_or_else(|| RulesInteger::from(0));
            if chosen > band.maximum {
                valid_bounds = false;
            }
            let restricted_spent = selected_lots
                .iter()
                .filter(|lot| lot.mana_type == band.mana_type)
                .fold(RulesInteger::from(0), |acc, lot| acc.plus(&lot.amount));
            if restricted_spent > chosen {
                valid_bounds = false;
            }
            let unrestricted_spent = chosen.minus(&restricted_spent);
            if unrestricted_spent > band.unrestricted {
                valid_bounds = false;
            }
            let remaining_min = band.minimum.minus(&chosen).max(0.into());
            let remaining_max = band.maximum.minus(&chosen).max(0.into());
            let remaining_unrestricted = band.unrestricted.minus(&unrestricted_spent).max(0.into());
            let remaining_restricted: Vec<RestrictedManaSpend> = band
                .restricted
                .into_iter()
                .filter_map(|lot| {
                    let used = selected_lots
                        .iter()
                        .filter(|s| {
                            s.mana_type == lot.mana_type && s.restriction == lot.restriction
                        })
                        .fold(RulesInteger::from(0), |acc, s| acc.plus(&s.amount));
                    if used > lot.amount {
                        valid_bounds = false;
                        return None;
                    }
                    let left = lot.amount.minus(&used);
                    left.is_positive().then_some(RestrictedManaSpend {
                        mana_type: lot.mana_type,
                        restriction: lot.restriction,
                        amount: left,
                    })
                })
                .collect();
            inputs.push(ManaInputRange {
                color: band.mana_type,
                minimum: remaining_min,
                maximum: remaining_max,
                unrestricted: remaining_unrestricted,
                restricted: remaining_restricted,
            });
        }

        let payment = ManaPayment {
            from_lots: BTreeMap::new(),
            spend: selected_spend
                .iter()
                .filter(|(_, amt)| amt.is_positive())
                .map(|(&mana_type, amount)| ManaSpend {
                    mana_type,
                    amount: amount.clone(),
                })
                .collect(),
        };
        let can_submit = valid_bounds
            && remaining_total == RulesInteger::from(0)
            && inputs.iter().all(|i| !i.minimum.is_positive());

        let output_bundle = if can_submit {
            game.mana_bundle_after_payment(
                actor,
                source,
                ability,
                Some(&payment),
                selected_lots,
                cost_objects,
            )
            .ok()
            .flatten()
            .map(|domain| ManaBundleRange {
                colors: domain.colors.into_iter().collect(),
                minimum: domain.minimum,
                maximum: domain.maximum,
            })
        } else {
            None
        };

        Ok(Some(ManaInputStepQuery {
            source,
            ability,
            total_required,
            remaining_total: remaining_total.max(0.into()),
            can_submit,
            inputs,
            output_bundle,
        }))
    }

    fn input_choices(
        &self,
        current: &ObjectCharacteristics,
        cost: &ManaCost,
    ) -> Option<(NativePayment, Vec<ManaInputRange>)> {
        let game = self.state.execution();
        let actor = self.state.mana_activation_actor(self.actor).ok()?;
        let bands = game.mana_ability_inputs(actor, current, cost).ok()?;
        let witness = crate::effects::EffectWindow::mana_input_witness(cost, &bands);
        let lots = game
            .mana_ability_input_lots(actor, current, cost, &witness)
            .ok()?;
        let payment = NativePayment {
            payment: witness,
            restricted_mana: lots,
            ..NativePayment::default()
        };
        let mut options = Vec::new();
        let mut flexible = 0usize;
        let mut has_lot_choice = false;
        let mut slack = RulesInteger::from(0);
        let mut min_sum = RulesInteger::from(0);
        for row in bands {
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
            options.push(ManaInputRange {
                color: row.mana_type,
                minimum: row.minimum,
                maximum: row.maximum,
                unrestricted: row.unrestricted,
                restricted: row.restricted,
            });
        }
        let flex = cost.total().minus(&min_sum);
        if !has_lot_choice && (!flex.is_positive() || slack <= flex || flexible < 2) {
            options.clear();
        }
        Some((payment, options))
    }

    fn output_after_payment(
        &self,
        source: ObjectId,
        ability: ManaAbilityRef,
        payment: Option<&NativePayment>,
        cost_objects: Option<&[ObjectId]>,
    ) -> Result<Option<ManaBundleDomain>, DecisionSessionError> {
        let actor = self
            .state
            .mana_activation_actor(self.actor)
            .map_err(|e| DecisionSessionError::Native(Box::new(e)))?;
        let lots = payment.map(|p| p.restricted_mana.as_slice()).unwrap_or(&[]);
        let mana_payment = payment.map(|p| &p.payment);
        self.state
            .execution()
            .mana_bundle_after_payment(actor, source, ability, mana_payment, lots, cost_objects)
            .map_err(|error| {
                let cause = GameError::Effect(error);
                self.observe_game_error(&cause);
                DecisionSessionError::Native(Box::new(cause))
            })
    }

    fn attach_input_lots(
        &self,
        current: &ObjectCharacteristics,
        cost: &ManaCost,
        payment: &mut NativePayment,
    ) -> bool {
        let game = self.state.execution();
        let Ok(actor) = self.state.mana_activation_actor(self.actor) else {
            return false;
        };
        let Ok(lots) = game.mana_ability_input_lots(actor, current, cost, &payment.payment) else {
            return false;
        };
        if lots.is_empty() {
            return false;
        }
        payment.restricted_mana = lots;
        true
    }

    fn build_mana_command(
        source: ObjectId,
        ability: ManaAbilityRef,
        payment: Option<&NativePayment>,
        bundle: Option<&ManaPayment>,
        cost_objects: Option<&[ObjectId]>,
    ) -> GameCommand {
        let has_restricted = payment.is_some_and(|p| !p.restricted_mana.is_empty());
        let objects = cost_objects.unwrap_or(&[]).to_vec();
        let bundle_map = bundle.map(bundle_map_from_payment);
        if has_restricted || (!objects.is_empty() && (payment.is_some() || bundle_map.is_some())) {
            return GameCommand::ActivateManaWithRestrictedPayment {
                source,
                ability,
                cost_objects: objects,
                payment: payment.map(|p| p.payment.clone()).unwrap_or_default(),
                restricted_mana: payment
                    .map(|p| p.restricted_mana.clone())
                    .unwrap_or_default(),
                bundle: bundle_map,
            };
        }
        if !objects.is_empty() {
            return GameCommand::ActivateManaWithCostObjects {
                source,
                ability,
                objects,
            };
        }
        match (payment, bundle_map) {
            (Some(p), Some(b)) => GameCommand::ActivateHybridMana {
                source,
                ability,
                payment: p.payment.clone(),
                bundle: b,
            },
            (None, Some(b)) => GameCommand::ActivateManaWithBundle {
                source,
                ability,
                bundle: b,
            },
            (Some(p), None) => GameCommand::ActivateManaWithPayment {
                source,
                ability,
                payment: p.payment.clone(),
            },
            (None, None) => GameCommand::ActivateMana { source, ability },
        }
    }

    pub(crate) fn probe_explicit_mana_ability(
        &self,
        source: ObjectId,
        ability: ManaAbilityRef,
        current: &ObjectCharacteristics,
        out: &mut PrioritySurface,
    ) {
        let Some(raw) = current.mana_output(ability) else {
            return;
        };
        let mut output = raw.as_ref();
        let mut selected = None;
        let Ok(actor) = self.state.mana_activation_actor(self.actor) else {
            return;
        };
        let Ok(cost) = self
            .state
            .execution()
            .mana_ability_input_price(actor, current, ability)
        else {
            return;
        };
        while let ManaOutput::Modified {
            modifier,
            output: inner,
        } = output
        {
            match modifier {
                ManaOutputModifier::TapControlledArtifact => selected = Some((modifier, 1usize)),
                ManaOutputModifier::TapControlledPermanents { count, .. } => {
                    selected = Some((modifier, usize::from(*count)));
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

        let mut proposals: Vec<(GameCommand, Option<NativePayment>)> = Vec::new();
        let mut bundle_domain = None;
        let mut mana_inputs = Vec::new();
        let mut candidates = Vec::new();

        if let Some((modifier, count)) = selected {
            let game = self.state.execution();
            let Ok(evaluated) = self.evaluated() else {
                return;
            };
            let own: Vec<ObjectId> = self
                .visible_object_ids()
                .into_iter()
                .filter(|&id| {
                    let Some(view) = evaluated.get(id) else {
                        return false;
                    };
                    if view.zone != ObjectZone::Battlefield || view.controller != Some(actor) {
                        return false;
                    }
                    if let ManaOutputModifier::Sacrifice(sac) = modifier {
                        return game.mana_sacrifice_candidate(&evaluated, actor, *sac, id);
                    }
                    if view.cant_become_tapped_except_attacking
                        || !game
                            .window()
                            .cards()
                            .get(id)
                            .is_some_and(|c| c.tapped() == Some(false))
                    {
                        return false;
                    }
                    match modifier {
                        ManaOutputModifier::TapControlledArtifact => {
                            view.has_type(CardType::Artifact)
                        }
                        ManaOutputModifier::TapControlledPermanents {
                            filter, tap_source, ..
                        } => {
                            (!tap_source || id != current.object)
                                && game.object_matches_filter_preview(
                                    **filter,
                                    id,
                                    actor,
                                    Some(current.object),
                                )
                        }
                        _ => false,
                    }
                })
                .collect();
            let payment = if let Some(cost) = cost.as_ref() {
                let Some((sample, inputs)) = self.input_choices(current, cost) else {
                    return;
                };
                mana_inputs = inputs;
                Some(sample)
            } else {
                None
            };
            let (samples, domain) = self.cost_object_choices_checked(own, count);
            candidates = domain;

            if matches!(
                output,
                ManaOutput::Dynamic(DynamicManaYield::GreatestCreaturePower)
            ) {
                for objects in samples {
                    if out.action_offers.len() >= MAX_DECISION_ITEMS {
                        self.record_capacity_exceeded();
                        return;
                    }
                    let mut input = payment.clone();
                    let mut result = self.output_after_payment(
                        current.object,
                        ability,
                        input.as_ref(),
                        Some(&objects),
                    );
                    if result.is_err()
                        && let (Some(price), Some(cost)) = (&mut input, cost.as_ref())
                        && self.attach_input_lots(current, cost, price)
                    {
                        result = self.output_after_payment(
                            current.object,
                            ability,
                            Some(price),
                            Some(&objects),
                        );
                    }
                    let Ok(domain) = result else { continue };
                    let Some((bundle, range)) = output_choice(domain) else {
                        continue;
                    };
                    let cmd = Self::build_mana_command(
                        source,
                        ability,
                        input.as_ref(),
                        range.is_some().then_some(&bundle),
                        Some(&objects),
                    );
                    if self.validate_command(&cmd).is_ok()
                        && !self.push_action_offer(
                            &mut out.action_offers,
                            &mut out.special_commands,
                            ActionOffer {
                                command: cmd,
                                taps: Vec::new(),
                                quote_mana_output: !mana_inputs.is_empty()
                                    || !candidates.is_empty(),
                                mana_inputs: mana_inputs.clone(),
                                mana_bundle: range,
                                object_candidates: candidates.clone(),
                                object_cost_steps: Vec::new(),
                                sacrifice_to_turn_up: false,
                                payment: input,
                            },
                        )
                    {
                        return;
                    }
                }
                return;
            }

            if let Some(domain) = self
                .state
                .execution()
                .mana_bundle_domain(current.object, output)
            {
                let Some(&first) = domain.colors.first() else {
                    return;
                };
                let mut sample = ManaPayment::default();
                if domain.minimum.is_positive() {
                    sample.spend.push(ManaSpend {
                        mana_type: first,
                        amount: domain.minimum.clone(),
                    });
                }
                if domain.minimum != domain.maximum || domain.colors.len() > 1 {
                    bundle_domain = Some(ManaBundleRange {
                        colors: domain.colors.into_iter().collect(),
                        minimum: domain.minimum,
                        maximum: domain.maximum,
                    });
                }
                for objects in samples {
                    let cmd = Self::build_mana_command(
                        source,
                        ability,
                        payment.as_ref(),
                        Some(&sample),
                        Some(&objects),
                    );
                    proposals.push((cmd, payment.clone()));
                }
            } else {
                for objects in samples {
                    let cmd = Self::build_mana_command(
                        source,
                        ability,
                        payment.as_ref(),
                        None,
                        Some(&objects),
                    );
                    proposals.push((cmd, payment.clone()));
                }
            }
        } else if matches!(
            output,
            ManaOutput::SpecialColor(SpecialColorYield::ChosenPlayerColor)
        ) {
            for &seat in self.state.execution().window().original_participants() {
                proposals.push((
                    GameCommand::ActivateManaForPlayer {
                        source,
                        ability,
                        recipient: seat,
                    },
                    None,
                ));
            }
        } else {
            let pool = Self::pool_of(self.state, actor);
            let mut payments: Vec<NativePayment> = Vec::new();
            if let ManaOutput::SpecialColor(SpecialColorYield::HybridFilter { colors }) = output {
                let act_policy = self
                    .state
                    .execution()
                    .activation_mana_spend_policy(actor, current.object);
                payments = pool
                    .iter()
                    .filter(|&(_, &n)| n > 0)
                    .map(|(&color, _)| color)
                    .filter(|&pool_color| {
                        colors
                            .iter()
                            .any(|&req| act_policy.can_pay_pip(pool_color, req))
                    })
                    .map(|color| NativePayment {
                        payment: quantity_payment(&[color]),
                        ..NativePayment::default()
                    })
                    .collect();
            } else if let Some(cost) = cost.as_ref() {
                let Some((sample, inputs)) = self.input_choices(current, cost) else {
                    return;
                };
                mana_inputs = inputs;
                payments.push(sample);
            }

            if matches!(
                output,
                ManaOutput::Dynamic(DynamicManaYield::GreatestCreaturePower)
            ) {
                let inputs: Vec<Option<NativePayment>> = if cost.is_some() {
                    payments.into_iter().map(Some).collect()
                } else {
                    vec![None]
                };
                for mut input in inputs {
                    if out.action_offers.len() >= MAX_DECISION_ITEMS {
                        self.record_capacity_exceeded();
                        return;
                    }
                    let mut result =
                        self.output_after_payment(current.object, ability, input.as_ref(), None);
                    if result.is_err()
                        && let (Some(price), Some(cost)) = (&mut input, cost.as_ref())
                        && self.attach_input_lots(current, cost, price)
                    {
                        result =
                            self.output_after_payment(current.object, ability, Some(price), None);
                    }
                    let Ok(domain) = result else { continue };
                    let Some((bundle, range)) = output_choice(domain) else {
                        continue;
                    };
                    if input.is_none() && range.is_none() {
                        continue;
                    }
                    let cmd = Self::build_mana_command(
                        source,
                        ability,
                        input.as_ref(),
                        range.is_some().then_some(&bundle),
                        None,
                    );
                    if self.validate_command(&cmd).is_ok()
                        && !self.push_action_offer(
                            &mut out.action_offers,
                            &mut out.special_commands,
                            ActionOffer {
                                command: cmd,
                                taps: Vec::new(),
                                quote_mana_output: !mana_inputs.is_empty(),
                                mana_inputs: mana_inputs.clone(),
                                mana_bundle: range,
                                object_candidates: Vec::new(),
                                object_cost_steps: Vec::new(),
                                sacrifice_to_turn_up: false,
                                payment: input,
                            },
                        )
                    {
                        return;
                    }
                }
                return;
            }

            if let Some(domain) = self
                .state
                .execution()
                .mana_bundle_domain(current.object, output)
            {
                let colors: Vec<ManaType> = domain.colors.iter().copied().collect();
                let Some(&first) = colors.first() else {
                    return;
                };
                let mut bundles = Vec::new();
                if domain.maximum == 2.into() && domain.minimum == domain.maximum {
                    for (i, &left) in colors.iter().enumerate() {
                        for &right in &colors[i + usize::from(domain.distinct)..] {
                            bundles.push(bundle_map_from_colors(&[left, right]));
                        }
                    }
                } else {
                    let mut sample = BTreeMap::new();
                    if domain.minimum.is_positive() {
                        sample.insert(first, domain.minimum.clone());
                    }
                    if domain.minimum != domain.maximum || colors.len() > 1 {
                        bundle_domain = Some(ManaBundleRange {
                            colors,
                            minimum: domain.minimum,
                            maximum: domain.maximum,
                        });
                    }
                    bundles.push(sample);
                }
                for bundle in bundles {
                    if cost.is_none() {
                        proposals.push((
                            GameCommand::ActivateManaWithBundle {
                                source,
                                ability,
                                bundle,
                            },
                            None,
                        ));
                    } else {
                        for payment in &payments {
                            let cmd = if payment.restricted_mana.is_empty() {
                                GameCommand::ActivateHybridMana {
                                    source,
                                    ability,
                                    payment: payment.payment.clone(),
                                    bundle: bundle.clone(),
                                }
                            } else {
                                GameCommand::ActivateManaWithRestrictedPayment {
                                    source,
                                    ability,
                                    cost_objects: Vec::new(),
                                    payment: payment.payment.clone(),
                                    restricted_mana: payment.restricted_mana.clone(),
                                    bundle: Some(bundle.clone()),
                                }
                            };
                            proposals.push((cmd, Some(payment.clone())));
                        }
                    }
                }
            } else {
                for payment in payments {
                    let cmd = Self::build_mana_command(source, ability, Some(&payment), None, None);
                    proposals.push((cmd, Some(payment)));
                }
            }
        }

        for (mut cmd, mut payment) in proposals {
            if out.action_offers.len() >= MAX_DECISION_ITEMS {
                self.record_capacity_exceeded();
                return;
            }
            let accepted = self.validate_command(&cmd).is_ok()
                || if let (Some(cost), Some(price)) = (cost.as_ref(), payment.as_mut())
                    && self.attach_input_lots(current, cost, price)
                {
                    let (bundle, objects) = match &cmd {
                        GameCommand::ActivateHybridMana { bundle, .. } => {
                            (Some(bundle.clone()), Vec::new())
                        }
                        GameCommand::ActivateManaWithRestrictedPayment {
                            bundle,
                            cost_objects,
                            ..
                        } => (bundle.clone(), cost_objects.clone()),
                        _ => (None, Vec::new()),
                    };
                    cmd = GameCommand::ActivateManaWithRestrictedPayment {
                        source,
                        ability,
                        cost_objects: objects,
                        payment: price.payment.clone(),
                        restricted_mana: price.restricted_mana.clone(),
                        bundle,
                    };
                    self.validate_command(&cmd).is_ok()
                } else {
                    false
                };
            if accepted
                && !self.push_action_offer(
                    &mut out.action_offers,
                    &mut out.special_commands,
                    ActionOffer {
                        command: cmd,
                        taps: Vec::new(),
                        quote_mana_output: false,
                        mana_inputs: mana_inputs.clone(),
                        mana_bundle: bundle_domain.clone(),
                        object_candidates: candidates.clone(),
                        object_cost_steps: Vec::new(),
                        sacrifice_to_turn_up: false,
                        payment,
                    },
                )
            {
                return;
            }
        }
    }

    /// Reprice a dynamic mana output after the player selects input mana and/or cost objects.
    pub fn quote_mana_output(
        &self,
        source: ObjectId,
        ability: ManaAbilityRef,
        payment: Option<&NativePayment>,
        cost_objects: Option<&[ObjectId]>,
    ) -> Result<Option<ActionOffer>, DecisionSessionError> {
        let domain = match self.output_after_payment(source, ability, payment, cost_objects) {
            Ok(domain) => domain,
            Err(error) => {
                self.check_error()?;
                if error.is_resource_limit() {
                    return Err(error);
                }
                return Ok(None);
            }
        };
        self.check_error()?;
        let Some((bundle, range)) = output_choice(domain) else {
            return Ok(None);
        };
        let cmd = Self::build_mana_command(
            source,
            ability,
            payment,
            range.is_some().then_some(&bundle),
            cost_objects,
        );
        match self.validate_command(&cmd) {
            Ok(_) => {
                self.check_error()?;
                Ok(Some(ActionOffer {
                    command: cmd,
                    taps: Vec::new(),
                    quote_mana_output: false,
                    mana_inputs: Vec::new(),
                    mana_bundle: range,
                    object_candidates: Vec::new(),
                    object_cost_steps: Vec::new(),
                    sacrifice_to_turn_up: false,
                    payment: payment.cloned(),
                }))
            }
            Err(error) => {
                self.check_error()?;
                if error.is_resource_limit() {
                    Err(error)
                } else {
                    Ok(None)
                }
            }
        }
    }

    /// Authoritatively plan an atomic cast/action batch starting from uncommitted
    /// reversible mana taps staged by the player (up to `MAX_CAST_BATCH_TAPS`, zero
    /// 32-tap cap, zero client mana-rule math).
    pub fn plan_staged_mana_commands(
        &self,
        staged_taps: &[PlannedTap],
        action: &GameCommand,
        auto_tap: bool,
    ) -> Result<Option<Vec<GameCommand>>, DecisionSessionError> {
        if staged_taps.is_empty() || staged_taps.len() > MAX_CAST_BATCH_TAPS {
            return Ok(None);
        }
        let mut seen_sources = std::collections::BTreeSet::new();
        for tap in staged_taps {
            if tap.chosen_color.is_some() || !seen_sources.insert(tap.source) {
                return Ok(None);
            }
        }
        let Some(post_state) = self.resolve_post_tap_state(staged_taps) else {
            self.check_error()?;
            return Ok(None);
        };
        let mut commands: Vec<GameCommand> = staged_taps
            .iter()
            .map(|tap| GameCommand::ActivateMana {
                source: tap.source,
                ability: tap.ability,
            })
            .collect();

        if let GameCommand::ActivateMana { source, ability } = action {
            let last = staged_taps.last().expect("non-empty staged_taps");
            if last.source == *source && last.ability == *ability {
                self.check_error()?;
                return Ok(Some(commands));
            }
            if seen_sources.contains(source) || commands.len() >= MAX_CAST_BATCH_TAPS {
                return Ok(None);
            }
            if self.validate_command_on(&post_state, action).is_ok() {
                commands.push(action.clone());
                self.check_error()?;
                return Ok(Some(commands));
            }
            self.check_error()?;
            return Ok(None);
        }

        // First try executing `action` directly on the post-tap state (floating mana).
        let post_session = DecisionSession::new(&post_state, self.actor);
        if post_session.validate_command(action).is_ok() {
            commands.push(action.clone());
            self.check_error()?;
            return Ok(Some(commands));
        }

        // Solve exact payment (and optional auto-tap completion) on the post-tap state.
        let post_surface = post_session.query_priority()?;
        let mut candidate_plans: Vec<(ManaPlan, bool)> = Vec::new();
        for spell in &post_surface.castable_spells {
            let mut push_plan = |taps: &[PlannedTap], payment: Option<&NativePayment>| {
                if !auto_tap && !taps.is_empty() {
                    return;
                }
                if taps.iter().any(|t| t.chosen_color.is_some()) {
                    return;
                }
                if commands.len() + taps.len() > MAX_CAST_BATCH_TAPS {
                    return;
                }
                candidate_plans.push((
                    ManaPlan {
                        taps: taps.to_vec(),
                        payment: payment.cloned().unwrap_or_default(),
                        hybrid_choices: Vec::new(),
                        requires_color_choice: false,
                    },
                    true,
                ));
            };
            push_plan(&spell.taps, spell.payment.as_ref());
            for x in spell.x_choices.iter().flatten() {
                push_plan(&x.taps, x.payment.as_ref());
            }
            for k in spell.kicker_options.iter().flatten() {
                push_plan(&k.taps, k.payment.as_ref());
            }
            for o in spell.cost_options.iter().flatten() {
                push_plan(&o.taps, o.payment.as_ref());
            }
        }
        for (_, act) in &post_surface.activation_offers {
            if (auto_tap || act.taps.is_empty())
                && !act.taps.iter().any(|t| t.chosen_color.is_some())
                && commands.len() + act.taps.len() <= MAX_CAST_BATCH_TAPS
            {
                candidate_plans.push((
                    ManaPlan {
                        taps: act.taps.clone(),
                        payment: act.payment.clone().unwrap_or_default(),
                        hybrid_choices: Vec::new(),
                        requires_color_choice: false,
                    },
                    true,
                ));
            }
        }
        for offer in &post_surface.action_offers {
            if (auto_tap || offer.taps.is_empty())
                && !offer.taps.iter().any(|t| t.chosen_color.is_some())
                && commands.len() + offer.taps.len() <= MAX_CAST_BATCH_TAPS
            {
                candidate_plans.push((
                    ManaPlan {
                        taps: offer.taps.clone(),
                        payment: offer.payment.clone().unwrap_or_default(),
                        hybrid_choices: Vec::new(),
                        requires_color_choice: false,
                    },
                    true,
                ));
            }
        }

        let refs: Vec<(&ManaPlan, bool)> = candidate_plans.iter().map(|(p, a)| (p, *a)).collect();
        let mana_sources = if auto_tap {
            post_surface.mana_sources.as_slice()
        } else {
            &[]
        };
        if let Some((verified_cmd, extra_taps)) =
            post_session.verify_action_and_taps(action, mana_sources, &refs)?
        {
            if (!auto_tap && !extra_taps.is_empty())
                || extra_taps.iter().any(|t| t.chosen_color.is_some())
                || commands.len() + extra_taps.len() > MAX_CAST_BATCH_TAPS
            {
                return Ok(None);
            }
            for tap in extra_taps {
                commands.push(GameCommand::ActivateMana {
                    source: tap.source,
                    ability: tap.ability,
                });
            }
            commands.push(verified_cmd);
            return Ok(Some(commands));
        }

        Ok(None)
    }
}
