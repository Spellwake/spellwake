//! Activated ability validation, cost payment, and stack placement.
use super::*;

impl EffectWindow {
    fn ability_spend_kind(
        selected: &crate::activated::ActivatedAbility,
        restriction: Option<&crate::activated::ActivationRestriction>,
    ) -> Option<crate::mana::AbilitySpendKind> {
        if restriction.is_some_and(crate::activated::ActivationRestriction::has_power_up) {
            Some(crate::mana::AbilitySpendKind::PowerUp)
        } else if selected.body.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::MutateObject(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::ObjectMutation::StateMarker(
                            crate::toolbox::ObjectStateMarkerOp::AdvanceClassLevel(_)
                        )
                    )
            )
        }) {
            Some(crate::mana::AbilitySpendKind::GainClassLevel)
        } else if selected.body.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::MutateObject(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::ObjectMutation::Attach(
                            crate::toolbox::AttachOp::ToObject {
                                ability: Some(crate::attachment::AttachAbility::Equip),
                                ..
                            }
                        )
                    )
            )
        }) {
            Some(crate::mana::AbilitySpendKind::Equip)
        } else {
            None
        }
    }

    /// Evaluate the active engine mana-spend policy (`SpendManaAsAnyColor` + `ManaSpendConversion`)
    /// for `actor` activating an ability on `source`.
    pub fn activation_mana_spend_policy(
        &self,
        actor: SeatId,
        source: ObjectId,
    ) -> crate::mana::ManaSpendPolicy {
        let Ok(evaluated) = self.evaluated_characteristics() else {
            return crate::mana::ManaSpendPolicy::default();
        };
        let Some(current) = evaluated.get(source) else {
            return self.general_mana_spend_policy_at(&evaluated, actor);
        };
        self.collect_activation_mana_spend_policy(&evaluated, actor, source, current)
    }

    /// Evaluate the active player-wide mana-spend policy (not scoped to a specific spell or
    /// source filter), e.g. for special actions or general mana probing.
    pub fn general_mana_spend_policy(&self, actor: SeatId) -> crate::mana::ManaSpendPolicy {
        let Ok(evaluated) = self.evaluated_characteristics() else {
            return crate::mana::ManaSpendPolicy::default();
        };
        self.general_mana_spend_policy_at(&evaluated, actor)
    }

    fn general_mana_spend_policy_at(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
    ) -> crate::mana::ManaSpendPolicy {
        let spend_mana_any_color = evaluated
            .objects
            .values()
            .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
            .filter_map(|permanent| {
                let perm_ctrl = permanent.controller?;
                permanent
                    .active_battlefield_rules()
                    .filter_map(move |rule| {
                        let crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                                    player,
                                    filter: None,
                                    ability_source: None,
                                    any_type,
                                },
                            ..
                        } = rule
                        else {
                            return None;
                        };
                        let ok = match player {
                            crate::program::PlayerRelation::Controller => perm_ctrl == actor,
                            crate::program::PlayerRelation::Opponent => self
                                .opponents_of(perm_ctrl)
                                .is_ok_and(|ops| ops.contains(&actor)),
                            crate::program::PlayerRelation::OtherPlayer => perm_ctrl != actor,
                            crate::program::PlayerRelation::AnyParticipant => true,
                        };
                        ok.then_some(*any_type)
                    })
                    .reduce(|a, b| a || b)
            })
            .chain(evaluated.emblem_rules.iter().filter_map(|(seat, rule)| {
                let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                            player,
                            filter: None,
                            ability_source: None,
                            any_type,
                        },
                    ..
                } = rule
                else {
                    return None;
                };
                let ok = match player {
                    crate::program::PlayerRelation::Controller => *seat == actor,
                    crate::program::PlayerRelation::Opponent => self
                        .opponents_of(*seat)
                        .is_ok_and(|ops| ops.contains(&actor)),
                    crate::program::PlayerRelation::OtherPlayer => *seat != actor,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                ok.then_some(*any_type)
            }))
            .chain(self.temporary_rules.iter().filter_map(|active| {
                let rule = self.active_temporary_static(active, evaluated)?;
                let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                            player,
                            filter: None,
                            ability_source: None,
                            any_type,
                        },
                    ..
                } = rule
                else {
                    return None;
                };
                let ok = match player {
                    crate::program::PlayerRelation::Controller => active.controller == actor,
                    crate::program::PlayerRelation::Opponent => self
                        .opponents_of(active.controller)
                        .is_ok_and(|ops| ops.contains(&actor)),
                    crate::program::PlayerRelation::OtherPlayer => active.controller != actor,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                ok.then_some(*any_type)
            }))
            .reduce(|a, b| a || b);
        let conversions = evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield && p.controller == Some(actor))
            .flat_map(|p| p.active_battlefield_rules())
            .chain(
                evaluated
                    .emblem_rules
                    .iter()
                    .filter_map(|(seat, rule)| (*seat == actor).then_some(rule)),
            )
            .chain(self.temporary_rules.iter().filter_map(|active| {
                (active.controller == actor)
                    .then(|| self.active_temporary_static(active, evaluated))
                    .flatten()
            }))
            .filter_map(|rule| match rule {
                crate::characteristics::StaticContinuousAbility::ManaSpendConversion {
                    from,
                    to,
                    colorless_only,
                    self_activations_only: false,
                    ..
                } => Some(crate::mana::ManaSpendConversionRule {
                    from: from.clone(),
                    to: to.clone(),
                    colorless_only: *colorless_only,
                }),
                _ => None,
            })
            .collect();
        crate::mana::ManaSpendPolicy {
            any_color: spend_mana_any_color,
            conversions,
        }
    }

    pub(super) fn collect_activation_mana_spend_policy(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
        source: ObjectId,
        current: &ObjectCharacteristics,
    ) -> crate::mana::ManaSpendPolicy {
        let spend_mana_any_color: Option<bool> = evaluated
            .objects
            .values()
            .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
            .filter_map(|permanent| {
                let perm_ctrl = permanent.controller?;
                permanent
                    .active_battlefield_rules()
                    .filter_map(move |rule| {
                        let crate::characteristics::StaticContinuousAbility::Modifier {
                            rule:
                                crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                                    player,
                                    filter: None,
                                    ability_source,
                                    any_type,
                                },
                            ..
                        } = rule
                        else {
                            return None;
                        };
                        let ok = match player {
                            crate::program::PlayerRelation::Controller => perm_ctrl == actor,
                            crate::program::PlayerRelation::Opponent => self
                                .opponents_of(perm_ctrl)
                                .is_ok_and(|ops| ops.contains(&actor)),
                            crate::program::PlayerRelation::OtherPlayer => perm_ctrl != actor,
                            crate::program::PlayerRelation::AnyParticipant => true,
                        };
                        if !ok {
                            return None;
                        }
                        if let Some(src_filter) = ability_source
                            && (current.zone != ObjectZone::Battlefield
                                || !self.matches_object_filter(
                                    **src_filter,
                                    current,
                                    perm_ctrl,
                                    Some(permanent.object),
                                    &BTreeSet::new(),
                                    evaluated,
                                ))
                        {
                            return None;
                        }
                        Some(*any_type)
                    })
                    .reduce(|a, b| a || b)
            })
            .chain(evaluated.emblem_rules.iter().filter_map(|(seat, rule)| {
                let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                            player,
                            filter: None,
                            ability_source,
                            any_type,
                        },
                    ..
                } = rule
                else {
                    return None;
                };
                let ok = match player {
                    crate::program::PlayerRelation::Controller => *seat == actor,
                    crate::program::PlayerRelation::Opponent => self
                        .opponents_of(*seat)
                        .is_ok_and(|ops| ops.contains(&actor)),
                    crate::program::PlayerRelation::OtherPlayer => *seat != actor,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                if !ok {
                    return None;
                }
                if let Some(src_filter) = ability_source
                    && (current.zone != ObjectZone::Battlefield
                        || !self.matches_object_filter(
                            **src_filter,
                            current,
                            *seat,
                            None,
                            &BTreeSet::new(),
                            evaluated,
                        ))
                {
                    return None;
                }
                Some(*any_type)
            }))
            .chain(self.temporary_rules.iter().filter_map(|active| {
                let rule = self.active_temporary_static(active, evaluated)?;
                let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::SpendManaAsAnyColor {
                            player,
                            filter: None,
                            ability_source,
                            any_type,
                        },
                    ..
                } = rule
                else {
                    return None;
                };
                let ok = match player {
                    crate::program::PlayerRelation::Controller => active.controller == actor,
                    crate::program::PlayerRelation::Opponent => self
                        .opponents_of(active.controller)
                        .is_ok_and(|ops| ops.contains(&actor)),
                    crate::program::PlayerRelation::OtherPlayer => active.controller != actor,
                    crate::program::PlayerRelation::AnyParticipant => true,
                };
                if !ok {
                    return None;
                }
                if let Some(src_filter) = ability_source
                    && (current.zone != ObjectZone::Battlefield
                        || !self.matches_object_filter(
                            **src_filter,
                            current,
                            active.controller,
                            active.source_object,
                            &BTreeSet::new(),
                            evaluated,
                        ))
                {
                    return None;
                }
                Some(*any_type)
            }))
            .reduce(|a, b| a || b);
        let conversions = evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield && p.controller == Some(actor))
            .flat_map(|p| {
                let perm_id = p.object;
                p.active_battlefield_rules()
                    .filter_map(move |rule| match rule {
                        crate::characteristics::StaticContinuousAbility::ManaSpendConversion {
                            from,
                            to,
                            colorless_only,
                            self_activations_only,
                            ..
                        } if !self_activations_only || perm_id == source => {
                            Some(crate::mana::ManaSpendConversionRule {
                                from: from.clone(),
                                to: to.clone(),
                                colorless_only: *colorless_only,
                            })
                        }
                        _ => None,
                    })
            })
            .chain(evaluated.emblem_rules.iter().filter_map(|(seat, rule)| {
                (*seat == actor)
                    .then_some(rule)
                    .and_then(|rule| match rule {
                        crate::characteristics::StaticContinuousAbility::ManaSpendConversion {
                            from,
                            to,
                            colorless_only,
                            self_activations_only: false,
                            ..
                        } => Some(crate::mana::ManaSpendConversionRule {
                            from: from.clone(),
                            to: to.clone(),
                            colorless_only: *colorless_only,
                        }),
                        _ => None,
                    })
            }))
            .chain(self.temporary_rules.iter().filter_map(|active| {
                if active.controller != actor {
                    return None;
                }
                let rule = self.active_temporary_static(active, evaluated)?;
                match rule {
                    crate::characteristics::StaticContinuousAbility::ManaSpendConversion {
                        from,
                        to,
                        colorless_only,
                        self_activations_only,
                        ..
                    } if !self_activations_only || active.source_object == Some(source) => {
                        Some(crate::mana::ManaSpendConversionRule {
                            from: from.clone(),
                            to: to.clone(),
                            colorless_only: *colorless_only,
                        })
                    }
                    _ => None,
                }
            }))
            .collect();
        crate::mana::ManaSpendPolicy {
            any_color: spend_mana_any_color,
            conversions,
        }
    }

    /// Return all currently floating restricted mana lots owned by `actor` that are
    /// legally compatible with activating `selected` on `current` at `cost`.
    #[must_use]
    pub fn activation_compatible_restricted_lots(
        &self,
        actor: SeatId,
        current: &ObjectCharacteristics,
        selected: &crate::activated::ActivatedAbility,
        terms: &crate::characteristics::ActivationTerms,
        cost: &ManaCost,
        has_x: bool,
    ) -> Vec<crate::mana::RestrictedManaSpend> {
        let kind = Self::ability_spend_kind(selected, terms.restriction.as_ref());
        let permits = |rule: &crate::mana::ManaRestriction| {
            self.restriction_allows_ability(rule, current, cost, has_x, kind)
        };
        let mut out = Vec::new();
        for ((seat, color, rule), amount) in &self.restricted_mana {
            if *seat != actor || !amount.is_positive() {
                continue;
            }
            if rule.permits_spend(&permits) {
                out.push(crate::mana::RestrictedManaSpend {
                    mana_type: *color,
                    restriction: rule.clone(),
                    amount: amount.clone(),
                });
            }
        }
        out
    }

    /// Price a concrete activation against the full floating pool. The proposal
    /// still checks the selected targets, activation timing and other costs.
    /// # Errors
    /// Returns the payment failure if the eligible lots cannot cover this price.
    pub fn activation_floating_payment(
        &self,
        actor: SeatId,
        current: &ObjectCharacteristics,
        selected: &crate::activated::ActivatedAbility,
        terms: &crate::characteristics::ActivationTerms,
        cost: &ManaCost,
        has_x: bool,
    ) -> Result<(ManaPayment, Vec<crate::mana::RestrictedManaSpend>), EffectError> {
        let kind = Self::ability_spend_kind(selected, terms.restriction.as_ref());
        let permits = |rule: &crate::mana::ManaRestriction| {
            self.restriction_allows_ability(rule, current, cost, has_x, kind)
        };
        let compatible = |rule: &crate::mana::ManaRestriction| rule.permits_spend(&permits);
        let spend_policy = self.activation_mana_spend_policy(actor, current.object);
        let mut effective_cost = cost.clone();
        if !spend_policy.is_default() {
            let total_avail = self.available_compatible_mana(actor, compatible);
            let no_generic_avail = self.no_generic_compatible_mana(actor, compatible);
            crate::mana::apply_mana_spend_policy_with_no_generic(
                &mut effective_cost,
                &spend_policy,
                &total_avail,
                &no_generic_avail,
                true,
            )?;
        }
        let bands = self.mana_input_bands(&effective_cost, actor, compatible)?;
        let payment = Self::mana_input_witness(&effective_cost, &bands);
        let (_, lots) =
            self.allocate_compatible_mana(&effective_cost, Some(&payment), actor, compatible)?;
        self.prepare_restricted_mana_payment_with_policy(
            cost,
            &spend_policy,
            Some(&payment),
            actor,
            &lots,
            permits,
        )?;
        Ok((payment, lots))
    }

    fn legal_activation_object(
        &self,
        actor: SeatId,
        current: &ObjectCharacteristics,
        body: &ExecutableBody,
        bound_target: &BodyTarget,
        target: TargetRef,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let source = current.object;
        if (matches!(*body.target,
            BodyTarget::Object { zone: crate::program::TargetZone::Battlefield, filter }
            | BodyTarget::SpellOrPermanent { permanent: filter, .. }
            if filter.excludes_ability_source()
        ) && target == TargetRef::Object(source))
            || self.protected_target_in_window(
                target,
                &protection::ProtectionSource::from(current).with_ability_controller(actor),
                evaluated,
            )
        {
            return false;
        }
        let ctx = TargetSourceContext {
            id: Some(source),
            names: Some(&current.current_names),
            related_player: None,
        };
        if bound_target == body.target.as_ref() {
            self.legal_body_target_in_with_source(body, target, actor, ctx, evaluated)
        } else {
            self.legal_target_kind_with_source(bound_target, target, actor, ctx, evaluated)
        }
    }

    /// Independent object picks for a fixed or optional activation. The
    /// ability can target its own source unless the predicate forbids it.
    /// Correlated clauses and variable payments need joint validation.
    pub fn independent_activation_objects(
        &self,
        actor: SeatId,
        source: ObjectId,
        body: &ExecutableBody,
    ) -> Option<BTreeSet<TargetRef>> {
        let (minimum, maximum) = body.permanent_target_bounds()?;
        if maximum < 2
            || body.has_x_target_count()
            || body.has_up_to_x_target_count()
            || body.has_multi_target_constraints()
            || body.target_division_total().is_some()
            || body.unpaid_target_bounds.is_some()
            || !matches!(*body.target, BodyTarget::Object { .. })
            || body
                .instructions
                .iter()
                .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
        {
            return None;
        }
        let evaluated = self.evaluated_characteristics_shared().ok()?;
        let current = evaluated.get(source)?;
        if minimum != maximum
            && evaluated.objects.values().any(|o| {
                o.active_battlefield_rules().any(|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::CostModifier {
                            modifier:
                                crate::characteristics::SpellCostModifier::AdditionalExtraCost {
                                    is_activation: true,
                                    scale: crate::characteristics::AdditionalCostScale::PerTarget,
                                    ..
                                },
                            ..
                        }
                    )
                })
            })
        {
            return None;
        }
        let bound = body.target.clone().with_ability_source(source);
        Some(
            self.window
                .cards()
                .iter()
                .map(|card| TargetRef::Object(card.id()))
                .filter(|&target| {
                    self.legal_activation_object(actor, current, body, &bound, target, &evaluated)
                })
                .collect(),
        )
    }

    /// Combine printed and battlefield costs at announcement. Both client offers
    /// and authoritative payment use these terms. A prior payment cannot change
    /// a quantity already determined from the announcing player's board.
    pub fn activation_extra_costs(
        &self,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
        current: &ObjectCharacteristics,
        selected: &crate::activated::ActivatedAbility,
        target_count: usize,
        mut costs: Vec<crate::activated::ExtraActivationCost>,
    ) -> Result<Vec<crate::activated::ExtraActivationCost>, EffectError> {
        use crate::activated::ExtraActivationCost;
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for rule in perm.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::CostModifier {
                    modifier:
                        crate::characteristics::SpellCostModifier::AdditionalExtraCost {
                            filter,
                            cost: extra_cost,
                            is_activation: true,
                            mana_abilities_only: false,
                            self_only,
                            scale,
                        },
                    ..
                } = rule
                else {
                    continue;
                };
                // The subject of an activation surcharge is the ability source.
                // A card outside the battlefield may have no controller, while
                // its activated ability still has an announcing player.
                let mut controlled;
                let subject = if current.controller.is_none() {
                    controlled = current.clone();
                    controlled.controller = Some(actor);
                    &controlled
                } else {
                    current
                };
                if (*self_only && perm.object != current.object)
                    || !self.matches_object_filter(
                        **filter,
                        subject,
                        perm_ctrl,
                        Some(perm.object),
                        &BTreeSet::new(),
                        evaluated,
                    )
                {
                    continue;
                }
                let mult = match scale {
                    crate::characteristics::AdditionalCostScale::Fixed => 1usize,
                    crate::characteristics::AdditionalCostScale::PerTarget => target_count,
                    crate::characteristics::AdditionalCostScale::PerManaSymbol(mt) => selected
                        .mana_cost
                        .required
                        .get(mt)
                        .and_then(RulesInteger::to_usize)
                        .unwrap_or(0),
                };
                for _ in 0..mult {
                    costs.push((**extra_cost).clone());
                }
            }
        }
        for cost in &mut costs {
            if let ExtraActivationCost::SacrificePermanent {
                count_expr: Some(expr),
                ..
            }
            | ExtraActivationCost::ExileObjects {
                count_expr: Some(expr),
                ..
            } = cost
            {
                let amount =
                    self.resolve_value_expr_with_source(actor, expr, None, Some(current.object))?;
                **expr = crate::program::ValueExpr::Literal(amount.max(0.into()));
            }
        }
        Ok(costs)
    }

    /// Use the same filter and sacrifice prohibitions for previews and payment.
    pub fn matches_selected_sacrifice(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
        source: ObjectId,
        id: ObjectId,
        filter: crate::activated::SelectedSacrificeFilter,
    ) -> Result<bool, EffectError> {
        use crate::activated::SelectedSacrificeFilter;
        let candidate = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
        Ok(!evaluated.sacrifice_prohibited(id)
            && !self.cost_sacrifice_prohibited(evaluated, id)
            && candidate.zone == ObjectZone::Battlefield
            && candidate.controller == Some(actor)
            && match filter {
                SelectedSacrificeFilter::Subtype(kind) => {
                    candidate.current_creature_subtypes.contains(&kind)
                }
                SelectedSacrificeFilter::Artifact => candidate.has_type(CardType::Artifact),
                SelectedSacrificeFilter::OtherEnchantment => {
                    id != source && candidate.has_type(CardType::Enchantment)
                }
                SelectedSacrificeFilter::OtherCreature => id != source && candidate.is_creature(),
                SelectedSacrificeFilter::Creature => candidate.is_creature(),
                SelectedSacrificeFilter::CreatureOrEnchantment => {
                    candidate.is_creature() || candidate.has_type(CardType::Enchantment)
                }
                SelectedSacrificeFilter::ArtifactOrCreature => {
                    candidate.is_creature() || candidate.has_type(CardType::Artifact)
                }
                SelectedSacrificeFilter::Desert => {
                    candidate.has_type(CardType::Land)
                        && candidate
                            .current_land_subtypes
                            .contains(&crate::land::LandType::Desert)
                }
                SelectedSacrificeFilter::GrantingPermanent => false,
                SelectedSacrificeFilter::Matching(obj_filter) => {
                    let empty = BTreeSet::new();
                    self.matches_object_filter(
                        obj_filter,
                        candidate,
                        actor,
                        Some(source),
                        &empty,
                        evaluated,
                    )
                }
            })
    }

    /// Quote the effective mana cost of a printed activated ability on `source`, accounting for
    /// its printed `cost_reduction`, `mana_cost_reductions`, and `cost_increases` (CR 602.2b).
    #[must_use]
    pub fn effective_activated_ability_mana_cost(
        &self,
        source: ObjectId,
        ability_id: ActivatedAbilityId,
        actor: SeatId,
        target: Option<TargetRef>,
    ) -> Option<ManaCost> {
        let evaluated = self.evaluated_characteristics_shared().ok()?;
        let current = evaluated.get(source)?;
        let selected = current
            .printed_text
            .activated
            .iter()
            .find(|ab| ab.id == ability_id)?;
        let terms = current.activation_terms(ability_id, None);
        Some(self.activation_base_price(
            &evaluated,
            current,
            selected,
            &terms,
            actor,
            (target, &0.into()),
        ))
    }

    fn initial_activation_price(
        &self,
        evaluated: &EvaluatedCharacteristics,
        current: &ObjectCharacteristics,
        selected: &crate::activated::ActivatedAbility,
        terms: &crate::characteristics::ActivationTerms,
        actor: SeatId,
        chosen_x: &RulesInteger,
    ) -> ManaCost {
        if let Some(symbols) = selected
            .source_cost
            .generic_x_symbols()
            .or_else(|| (terms.x_mana_symbols > 0).then_some(terms.x_mana_symbols))
        {
            let mut cost = selected.mana_cost.clone();
            cost.generic = cost
                .generic
                .plus(&chosen_x.times(&i64::from(symbols).into()));
            cost
        } else if terms
            .restriction
            .as_ref()
            .is_some_and(|r| r.has_legendary_discount())
        {
            let mut price = selected.mana_cost.clone();
            let count = evaluated
                .objects
                .values()
                .filter(|p| {
                    p.zone == ObjectZone::Battlefield
                        && p.controller == Some(actor)
                        && p.current_supertypes
                            .contains(&crate::program::Supertype::Legendary)
                        && (p.is_creature() || p.has_type(CardType::Planeswalker))
                })
                .count();
            price.generic = price
                .generic
                .minus(&RulesInteger::from_usize(count))
                .max(0.into());
            price
        } else if terms.restriction.as_ref().is_some_and(|r| r.has_power_up()) {
            self.power_up_mana_cost(current.object, &selected.mana_cost)
        } else {
            selected.mana_cost.clone()
        }
    }

    /// Shared quote including X before optional choices, object payments and target discounts.
    #[must_use]
    pub fn activation_base_price(
        &self,
        evaluated: &EvaluatedCharacteristics,
        current: &ObjectCharacteristics,
        selected: &crate::activated::ActivatedAbility,
        terms: &crate::characteristics::ActivationTerms,
        actor: SeatId,
        (target, chosen_x): (Option<TargetRef>, &RulesInteger),
    ) -> ManaCost {
        let source = current.object;
        let trigger_subject = match target {
            Some(TargetRef::Object(id)) => Some(id),
            _ => None,
        };
        let ctx = crate::characteristics::WorldEvalCtx {
            active_player: self.window.active_player(),
            step: self.current_step,
            participants: self.window.participants(),
            life: Some(&self.life),
            combat: self.combat.as_ref(),
            cards: self.window.cards(),
            programs: &self.programs,
            state: &self.characteristics,
            objects: &evaluated.objects,
            source,
            controller: actor,
            name_rules: &self.name_rules,
            trigger_subject,
            related_player: None,
            defending_player: None,
            mana: Some(&self.mana),
        };
        Self::adjust_activation_price(
            self.initial_activation_price(evaluated, current, selected, terms, actor, chosen_x),
            terms,
            ctx,
        )
    }

    fn adjust_activation_price(
        mut quoted: ManaCost,
        terms: &crate::characteristics::ActivationTerms,
        mut ctx: crate::characteristics::WorldEvalCtx<'_>,
    ) -> ManaCost {
        if let Some(reduction_expr) = terms.cost_reduction.as_ref() {
            let discount =
                crate::characteristics::eval_world_value_expr(&ctx, reduction_expr).max(0.into());
            quoted.generic = quoted.generic.minus(&discount).max(0.into());
        }
        ctx.trigger_subject = None;
        if let Some((discount_mana, cond)) = terms.details.mana_discount.as_deref() {
            let applies = match cond {
                None => true,
                Some(rc) => {
                    let lhs = crate::characteristics::eval_world_value_expr(&ctx, &rc.left);
                    let rhs = crate::characteristics::eval_world_value_expr(&ctx, &rc.right);
                    rc.comparison.evaluate(&lhs, &rhs)
                }
            };
            if applies {
                quoted.generic = quoted.generic.minus(&discount_mana.generic).max(0.into());
                for (color, amt) in &discount_mana.required {
                    if let Some(cur) = quoted.required.get_mut(color) {
                        let next = cur.minus(amt).max(0.into());
                        if next == 0.into() {
                            quoted.required.remove(color);
                        } else {
                            *cur = next;
                        }
                    }
                }
            }
        }
        if let Some(increase_expr) = terms.details.increase.as_deref() {
            let increase =
                crate::characteristics::eval_world_value_expr(&ctx, increase_expr).max(0.into());
            quoted.generic = quoted.generic.plus(&increase);
        }
        quoted
    }

    #[inline(never)]
    pub(crate) fn activate_ability_on_turn_restricted(
        &self,
        expected: u64,
        actor: SeatId,
        request: ActivationRequest,
        payment: Option<ManaPayment>,
        restricted: &[crate::mana::RestrictedManaSpend],
        turn: Option<&TurnScheduler>,
    ) -> Result<AbilityActivationTransition, EffectError> {
        self.activate_ability_on_turn_restricted_inner(
            expected, actor, request, payment, restricted, turn, false,
        )
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn activate_ability_on_turn_restricted_inner(
        &self,
        expected: u64,
        actor: SeatId,
        request: ActivationRequest,
        payment: Option<ManaPayment>,
        restricted: &[crate::mana::RestrictedManaSpend],
        turn: Option<&TurnScheduler>,
        used_inline_mana_abilities: bool,
    ) -> Result<AbilityActivationTransition, EffectError> {
        let ActivationRequest {
            granting_effect,
            chosen_x,
            source,
            ability,
            origin,
        } = request;
        if let crate::activated::ActivationOrigin::WithManaAbilities {
            inner,
            mana_abilities,
        } = origin
        {
            if !mana_abilities.is_empty() {
                let mut staged = self.clone();
                let mut pre_journal = RulesJournal::default();
                let mut staged_expected = expected;
                for activation in &mana_abilities {
                    let (mut next, result, journal) = staged
                        .begin_mana_with_parent(
                            staged_expected,
                            actor,
                            activation.source,
                            activation.ability,
                            Some(super::ManaParent::AbilityActivation),
                            ManaActivationChoices {
                                payment: activation.payment.as_ref(),
                                bundle: activation.bundle.as_ref(),
                                cost_objects: Some(&activation.cost_objects),
                                recipient: activation.recipient,
                                restricted: Some(&activation.restricted_mana),
                            },
                        )?
                        .into_parts();
                    pre_journal.append(journal);
                    match (result, activation.color) {
                        (ManaActivationResult::Complete { .. }, None) => {}
                        (ManaActivationResult::Pending { frame }, Some(color)) => {
                            let (chosen, _, cj) = next
                                .resume_mana_color(next.revision, &frame, actor, color)?
                                .into_parts();
                            next = chosen;
                            pre_journal.append(cj);
                        }
                        _ => return Err(EffectError::InvalidCastResource),
                    }
                    staged_expected = next.revision;
                    staged = next;
                }
                let (next_state, act_res, act_journal) = staged
                    .activate_ability_on_turn_restricted_inner(
                        staged_expected,
                        actor,
                        ActivationRequest {
                            granting_effect,
                            chosen_x,
                            source,
                            ability,
                            origin: *inner,
                        },
                        payment,
                        restricted,
                        turn,
                        true,
                    )?
                    .into_parts();
                pre_journal.append(act_journal);
                return Ok(AbilityActivationTransition::new(
                    next_state,
                    act_res,
                    pre_journal,
                ));
            }
            return self.activate_ability_on_turn_restricted_inner(
                expected,
                actor,
                ActivationRequest {
                    granting_effect,
                    chosen_x,
                    source,
                    ability,
                    origin: *inner,
                },
                payment,
                restricted,
                turn,
                used_inline_mana_abilities,
            );
        }
        let target = match &origin {
            crate::activated::ActivationOrigin::Targeted(t) => Some(*t),
            crate::activated::ActivationOrigin::SelectedCost { target, .. } => *target,
            _ => None,
        };
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let card = self
            .window
            .cards()
            .get(source)
            .ok_or(EffectError::UnknownObject)?;
        let evaluated = self.evaluated_characteristics_shared()?;
        let current = evaluated
            .get(source)
            .ok_or(EffectError::InconsistentProgram)?;
        self.window.validate_action_actor(actor)?;
        self.check_opponents_turn_restriction(actor, &evaluated, Some(current))?;
        Self::check_artifact_activation_restriction(&evaluated, current)?;
        let selected = if let Some(effect) = granting_effect {
            current
                .granted_activated
                .get(&effect)
                .filter(|selected| selected.id == ability)
                .ok_or(EffectError::UnknownActivatedAbility)?
        } else {
            if current.abilities.activated.is_empty() {
                return Err(EffectError::NotAbilitySource);
            }
            if !current.abilities.activated.contains(&ability) {
                return Err(EffectError::UnknownActivatedAbility);
            }
            current
                .printed_text
                .activated
                .iter()
                .find(|entry| entry.id == ability)
                .ok_or(EffectError::UnknownActivatedAbility)?
        };
        use crate::activated::{
            ActivationOrigin, CounterCostDelta, DiscardCostMode, GraveyardExileCost,
            HandDiscardKeyword, LifeCostAmount, SelectedSacrificeFilter, SourceCost, TapCostCount,
            TapCostFilter,
        };
        let matches_sacrifice_filter =
            |id, filter| self.matches_selected_sacrifice(&evaluated, actor, source, id, filter);
        let pay_with_counter = matches!(origin, ActivationOrigin::PowerCounter(_));
        let origin = if let ActivationOrigin::PowerCounter(member) = origin {
            let (kind, _) = selected
                .source_cost
                .power_cost()
                .ok_or(EffectError::InvalidPowerContributors)?;
            if self
                .matching_alternative_power_cost(kind, source, actor, &[member], &evaluated)
                .is_none()
            {
                return Err(EffectError::InvalidPowerContributors);
            }
            ActivationOrigin::Contributors(vec![member])
        } else {
            origin
        };
        let matches_tap_filter =
            |id: ObjectId, filter: TapCostFilter, exclude_source: bool| -> bool {
                if exclude_source && id == source {
                    return false;
                }
                if self.window.cards().get(id).and_then(GameObject::tapped) != Some(false) {
                    return false;
                }
                evaluated.get(id).is_some_and(|candidate| {
                    candidate.zone == ObjectZone::Battlefield
                        && candidate.controller == Some(actor)
                        && match filter {
                            TapCostFilter::Creature => candidate.is_creature(),
                            TapCostFilter::Artifact => candidate.has_type(CardType::Artifact),
                            TapCostFilter::Legendary => candidate
                                .current_supertypes
                                .contains(&crate::program::Supertype::Legendary),
                            TapCostFilter::Subtype(kind) => {
                                candidate.current_creature_subtypes.contains(&kind)
                            }
                            TapCostFilter::Matching(obj_filter) => {
                                let empty = BTreeSet::new();
                                self.matches_object_filter(
                                    obj_filter,
                                    candidate,
                                    actor,
                                    Some(source),
                                    &empty,
                                    &evaluated,
                                )
                            }
                        }
                })
            };
        let granting_damage_source = if matches!(
            selected.source_cost,
            SourceCost::SacrificeSelected {
                filter: SelectedSacrificeFilter::GrantingPermanent,
                ..
            }
        ) {
            let Some(crate::characteristics::EffectInstanceKey::Static {
                source: grantor, ..
            }) = granting_effect
            else {
                return Err(EffectError::InvalidCastResource);
            };
            let object = self
                .window
                .cards()
                .get(grantor)
                .filter(|object| {
                    object.zone() == ObjectZone::Battlefield
                        && object.controller() == Some(actor)
                        && self.attached_to(grantor) == Some(TargetRef::Object(source))
                })
                .ok_or(EffectError::InvalidCastResource)?;
            if evaluated.sacrifice_prohibited(grantor)
                || self.cost_sacrifice_prohibited(&evaluated, grantor)
            {
                return Err(EffectError::InvalidCastResource);
            }
            Some(DamageSource::Object {
                object: object.clone(),
                controller: actor,
            })
        } else {
            None
        };
        let origin = if let Some(DamageSource::Object { object, .. }) = &granting_damage_source {
            let ActivationOrigin::Targeted(target) = origin else {
                return Err(EffectError::TargetRequired);
            };
            ActivationOrigin::SelectedCost {
                target: Some(target),
                objects: vec![object.id()],
            }
        } else if matches!(
            selected.source_cost,
            SourceCost::Discard {
                mode: DiscardCostMode::WholeHand,
                ..
            } | SourceCost::GraveyardDiscard {
                mode: DiscardCostMode::WholeHand,
            }
        ) {
            match origin {
                ActivationOrigin::Untargeted | ActivationOrigin::Targeted(_) => {
                    let target = if let ActivationOrigin::Targeted(target) = origin {
                        Some(target)
                    } else {
                        None
                    };
                    let objects = self
                        .window
                        .cards()
                        .iter()
                        .filter(|card| card.zone() == ObjectZone::Hand(actor))
                        .map(GameObject::id)
                        .collect();
                    ActivationOrigin::SelectedCost { objects, target }
                }
                other => other,
            }
        } else {
            origin
        };
        let mut terms = current.activation_terms(ability, granting_effect);
        let (restriction, loyalty_cost, variable_loyalty) = (
            terms.restriction.clone(),
            terms.loyalty,
            terms.variable_loyalty,
        );
        let counter_cost_plan = if let Some((kind, delta)) = selected.source_cost.counter_cost() {
            let current_count = self.counters_of_kind(source, kind);
            let (change, paid) = match delta {
                CounterCostDelta::Add(count) => {
                    // CR 118.3: A cost to place a counter on a permanent can't be paid if an
                    // effect prevents counters from being placed on that permanent (e.g. Solemnity).
                    if self.permanent_counter_prevented(&evaluated, source, kind) {
                        return Err(EffectError::InvalidCastResource);
                    }
                    (RulesInteger::from(i64::from(count.get())), None)
                }
                CounterCostDelta::Remove(count) => {
                    let amount = RulesInteger::from(i64::from(count.get()));
                    if amount > current_count {
                        return Err(EffectError::InvalidCastResource);
                    }
                    (RulesInteger::from(0).minus(&amount), Some(amount))
                }
                CounterCostDelta::RemoveX => {
                    let amount = chosen_x
                        .as_ref()
                        .filter(|x| **x >= RulesInteger::from(0))
                        .ok_or(EffectError::InvalidCastResource)?
                        .clone();
                    if amount > current_count {
                        return Err(EffectError::InvalidCastResource);
                    }
                    (RulesInteger::from(0).minus(&amount), Some(amount))
                }
                CounterCostDelta::RemoveAll => (
                    RulesInteger::from(0).minus(&current_count),
                    Some(current_count),
                ),
            };
            Some((kind, change, paid))
        } else {
            None
        };
        let mut bound_ability;
        let mut selected_tap_count = if matches!(
            selected.source_cost,
            SourceCost::ExileGraveyard {
                filter: GraveyardExileCost::AnyCountX,
                ..
            } | SourceCost::GraveyardExileOther {
                filter: GraveyardExileCost::AnyCountX,
            }
        ) {
            let ActivationOrigin::SelectedCost { objects, .. } = &origin else {
                return Err(EffectError::InvalidCastResource);
            };
            Some(RulesInteger::from_usize(objects.len()))
        } else {
            None
        };
        let selected = if matches!(
            selected.source_cost,
            SourceCost::TapPermanents {
                count: TapCostCount::ChosenX,
                ..
            }
        ) {
            let ActivationOrigin::SelectedCost { objects, .. } = &origin else {
                return Err(EffectError::InvalidCastResource);
            };
            let count = objects.len();
            selected_tap_count = Some(RulesInteger::from_usize(count));
            if let BodyTarget::Object {
                zone: crate::program::TargetZone::Battlefield,
                filter,
            } = *selected.body.target
                && filter.has_power_at_most_x()
            {
                bound_ability = selected.clone();
                *bound_ability.body.target = BodyTarget::filtered_permanent(
                    filter.bind_power_at_most_x(u16::try_from(count).unwrap_or(u16::MAX)),
                );
                &bound_ability
            } else {
                selected
            }
        } else {
            selected
        };
        let exhausted_id = self.activation_instance(current, ability, &terms);
        let modal_spec = terms.details.modes.as_deref();
        let modal_activation = if let Some(spec) = modal_spec {
            let (ActivationOrigin::Modal(chosen_modes)
            | ActivationOrigin::ModalWithCostObjects {
                modes: chosen_modes,
                ..
            }) = &origin
            else {
                return Err(EffectError::InvalidCastResource);
            };
            let used_modes: Option<&BTreeSet<u8>> = match spec.uniqueness {
                crate::program::ModalUniqueness::None => None,
                crate::program::ModalUniqueness::OncePerTurn => {
                    self.chosen_activated_modal_modes_turn.get(&exhausted_id)
                }
                crate::program::ModalUniqueness::OncePerGame => {
                    self.chosen_activated_modal_modes_ever.get(&exhausted_id)
                }
            };
            if let Some(used) = used_modes
                && chosen_modes
                    .iter()
                    .any(|choice| used.contains(&choice.mode))
            {
                return Err(EffectError::ActivationConditionNotMet);
            }
            let bodies = std::iter::once(&selected.body)
                .chain(&spec.additional)
                .collect::<Vec<_>>();
            let (effective_bounds, effective_allow_repeat) =
                if let Some(no_repeat) = self.choose_any_number_of_modes_for(&evaluated, actor) {
                    (
                        (1usize.min(bodies.len()), bodies.len()),
                        if no_repeat { false } else { spec.allow_repeat },
                    )
                } else {
                    (
                        (usize::from(spec.minimum), usize::from(spec.maximum)),
                        spec.allow_repeat,
                    )
                };
            let empty_kicker_counts = BTreeMap::new();
            let multi_ctx = super::modes::ModalMultiTargetContext {
                mode_slots: None,
                actor,
                source_ctx: TargetSourceContext {
                    id: Some(source),
                    names: Some(&current.current_names),
                    related_player: None,
                },
                protection: protection::ProtectionSource::from(current)
                    .with_ability_controller(actor),
                chosen_x: chosen_x.as_ref(),
                kicker_count: 0,
                kicker_counts: &empty_kicker_counts,
                target_division: &[],
                evaluated: &evaluated,
                excluding_stack_entry: None,
            };
            let (body, segments, choices, mode_multi) = self.compose_modes_with_wrap(
                &bodies,
                chosen_modes,
                effective_bounds,
                effective_allow_repeat,
                spec.prefix.as_deref(),
                spec.suffix.as_deref(),
                Some(&multi_ctx),
                |_, mode_body, target| {
                    let bound = mode_body.target.clone().with_ability_source(source);
                    let source_ctx = TargetSourceContext {
                        id: Some(source),
                        names: Some(&current.current_names),
                        related_player: None,
                    };
                    let legal_target = if bound == *mode_body.target {
                        self.legal_body_target_in_with_source(
                            mode_body, target, actor, source_ctx, &evaluated,
                        )
                    } else {
                        self.legal_target_kind_with_source(
                            &bound, target, actor, source_ctx, &evaluated,
                        )
                    };
                    !(matches!(*mode_body.target,
                        BodyTarget::Object {
                            zone: crate::program::TargetZone::Battlefield,
                            filter,
                        }
                        | BodyTarget::SpellOrPermanent {
                            permanent: filter,
                            ..
                        } if filter.excludes_ability_source()
                    ) && target == TargetRef::Object(source))
                        && !self.protected_target_in_window(
                            target,
                            &protection::ProtectionSource::from(current)
                                .with_ability_controller(actor),
                            &evaluated,
                        )
                        && legal_target
                },
            )?;
            if spec.distinct_targets
                && choices
                    .iter()
                    .map(|choice| choice.target)
                    .collect::<BTreeSet<_>>()
                    .len()
                    != choices.len()
            {
                return Err(EffectError::InvalidCastResource);
            }
            let mut extra_cost = ManaCost::free();
            if !spec.mode_costs.is_empty() {
                for c in chosen_modes {
                    let price = spec
                        .mode_costs
                        .get(usize::from(c.mode))
                        .ok_or(EffectError::InvalidCastResource)?;
                    extra_cost.generic = extra_cost.generic.plus(&price.generic);
                    for (&color, amt) in &price.required {
                        let slot = extra_cost.required.entry(color).or_insert_with(|| 0.into());
                        *slot = slot.plus(amt);
                    }
                }
            }
            Some((body, segments, choices, extra_cost, mode_multi))
        } else {
            if matches!(
                origin,
                ActivationOrigin::Modal(_) | ActivationOrigin::ModalWithCostObjects { .. }
            ) {
                return Err(EffectError::InvalidCastResource);
            }
            None
        };
        let fixed_activation = if modal_activation.is_none()
            && selected
                .body
                .instructions
                .iter()
                .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
        {
            let empty = Vec::new();
            let targets: &[TargetRef] = match &origin {
                ActivationOrigin::PermanentTargets(targets)
                | ActivationOrigin::SelectedCostWithTargets { targets, .. } => targets,
                ActivationOrigin::Untargeted => &empty,
                ActivationOrigin::Targeted(target) => std::slice::from_ref(target),
                ActivationOrigin::Modal(_)
                | ActivationOrigin::ModalWithCostObjects { .. }
                | ActivationOrigin::SlotTargets { .. }
                | ActivationOrigin::SelectedCost { .. }
                | ActivationOrigin::Contributors(_)
                | ActivationOrigin::PowerCounter(_)
                | ActivationOrigin::Ninjutsu(_)
                | ActivationOrigin::Cycling
                | ActivationOrigin::Transmute
                | ActivationOrigin::WithManaAbilities { .. } => {
                    return Err(EffectError::TargetRequired);
                }
            };
            Some(self.expand_fixed_clauses(&selected.body, targets, actor, &evaluated, current)?)
        } else {
            None
        };
        let multi_target_activation = if modal_activation.is_none()
            && fixed_activation.is_none()
            && let BodyTarget::MultiTarget(multi_spec) = &*selected.body.target
        {
            let empty_slots: Vec<Vec<TargetRef>> = Vec::new();
            let single_slot: [Vec<TargetRef>; 1];
            let slot_targets: &[Vec<TargetRef>] = match &origin {
                ActivationOrigin::SlotTargets { slot_targets, .. } => slot_targets,
                ActivationOrigin::Targeted(t) if multi_spec.slots.len() == 1 => {
                    single_slot = [vec![*t]];
                    &single_slot
                }
                ActivationOrigin::SelectedCost {
                    target: Some(t), ..
                } if multi_spec.slots.len() == 1 => {
                    single_slot = [vec![*t]];
                    &single_slot
                }
                ActivationOrigin::Untargeted => &empty_slots,
                _ => return Err(EffectError::TargetRequired),
            };
            let bound_spec = multi_spec.as_ref().clone().with_ability_source(source);
            let protection =
                protection::ProtectionSource::from(current).with_ability_controller(actor);
            let source_ctx = TargetSourceContext {
                id: Some(source),
                names: Some(&current.current_names),
                related_player: None,
            };
            let empty_kicker_counts = BTreeMap::new();
            Some(self.validate_and_capture_multi_targets(
                &bound_spec,
                slot_targets,
                &[],
                actor,
                source_ctx,
                &protection,
                chosen_x.as_ref(),
                0,
                &empty_kicker_counts,
                &evaluated,
                None,
            )?)
        } else {
            if matches!(origin, ActivationOrigin::SlotTargets { .. }) {
                return Err(EffectError::UnexpectedTarget);
            }
            None
        };
        let selected_targets_at_random = multi_target_activation
            .as_ref()
            .is_some_and(|captured| captured.selected_at_random);
        let target_count = match &origin {
            ActivationOrigin::Targeted(_)
            | ActivationOrigin::SelectedCost {
                target: Some(_), ..
            } => 1,
            ActivationOrigin::PermanentTargets(t)
            | ActivationOrigin::SelectedCostWithTargets { targets: t, .. } => t.len(),
            ActivationOrigin::SlotTargets { slot_targets, .. } => {
                slot_targets.iter().map(Vec::len).sum()
            }
            ActivationOrigin::Modal(modes)
            | ActivationOrigin::ModalWithCostObjects { modes, .. } => modes
                .iter()
                .map(|m| m.targets.len().max(usize::from(m.target.is_some())))
                .sum(),
            _ => 0,
        };
        let extra_activation_costs_owned = self.activation_extra_costs(
            actor,
            &evaluated,
            current,
            selected,
            target_count,
            std::mem::take(&mut terms.extra_costs),
        )?;
        let extra_activation_costs: &[crate::activated::ExtraActivationCost] =
            extra_activation_costs_owned.as_slice();
        let table_x_symbols = terms.x_mana_symbols;
        let source_cost_uses_x = selected.source_cost.uses_chosen_x() || table_x_symbols > 0;
        let extra_uses_x = extra_activation_costs
            .iter()
            .any(crate::activated::ExtraActivationCost::uses_chosen_x);
        let extra_requires_x = extra_activation_costs
            .iter()
            .any(extra_cost_requires_explicit_x);
        let allows_x = variable_loyalty || source_cost_uses_x || extra_uses_x;
        let requires_x = variable_loyalty || source_cost_uses_x || extra_requires_x;
        if (chosen_x.is_some() && !allows_x)
            || (chosen_x.is_none() && requires_x)
            || chosen_x.as_ref().is_some_and(|x| x < &0.into())
        {
            return Err(EffectError::InvalidCastResource);
        }
        if loyalty_cost.is_some()
            && current.has_type(CardType::Planeswalker)
            && (evaluated.objects.values().any(|permanent| {
                permanent.zone == ObjectZone::Battlefield
                    && Self::permanent_has_restriction(permanent, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::PreventLoyaltyActivations
                        )
                    })
            }) || self.temporary_rules.iter().any(|active| {
                (!active.consumed
                    && matches!(
                        active.rule,
                        crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                            kind: crate::program::TempPlayerRestrictionKind::CantActivateLoyaltyAbilities,
                            ..
                        }
                    )
                    && active.resolved_players.contains(&actor))
                    || self
                        .active_temporary_static(active, &evaluated)
                        .is_some_and(|effect| {
                            matches!(
                                effect,
                                crate::characteristics::StaticContinuousAbility::Restriction {
                                    rule: crate::characteristics::StaticRestriction::PreventLoyaltyActivations,
                                    ..
                                }
                            )
                        })
            }))
        {
            return Err(EffectError::ActivationConditionNotMet);
        }
        let is_loyalty = loyalty_cost.is_some() || variable_loyalty;
        let cost_moves_library = extra_activation_costs
            .iter()
            .any(crate::activated::ExtraActivationCost::moves_library_cards)
            || terms.details.put_zone_costs.iter().any(|pzc| {
                matches!(
                    pzc.to_dest,
                    crate::object_identity::ObjectDestination::LibraryTop
                        | crate::object_identity::ObjectDestination::LibraryBottom
                        | crate::object_identity::ObjectDestination::LibraryFromTop(_)
                )
            });
        let is_mana_ability = if granting_effect.is_none() {
            current.is_printed_activated_mana_ability(selected)
        } else {
            selected.is_mana_ability(is_loyalty) && !cost_moves_library
        };
        let matches_category_filter = |kind: crate::program::ActivatedAbilityKindFilter| -> bool {
            use crate::program::ActivatedAbilityKindFilter;
            match kind {
                ActivatedAbilityKindFilter::Any => true,
                ActivatedAbilityKindFilter::Loyalty => is_loyalty,
                ActivatedAbilityKindFilter::WithoutTapCost => !selected.source_cost.taps_source(),
                ActivatedAbilityKindFilter::WithTapCost { non_mana_only } => {
                    selected.source_cost.taps_source() && (!non_mana_only || !is_mana_ability)
                }
                ActivatedAbilityKindFilter::Boast => restriction
                    .as_ref()
                    .is_some_and(crate::activated::ActivationRestriction::is_boast),
                ActivatedAbilityKindFilter::PowerUp => restriction
                    .as_ref()
                    .is_some_and(crate::activated::ActivationRestriction::has_power_up),
                ActivatedAbilityKindFilter::Exhaust => restriction
                    .as_ref()
                    .is_some_and(crate::activated::ActivationRestriction::is_exhaust_keyword),
                ActivatedAbilityKindFilter::Ninjutsu => selected.source_cost.is_ninjutsu(),
                ActivatedAbilityKindFilter::Unearth => {
                    matches!(
                        selected.source_cost,
                        SourceCost::GraveyardSelf { unearth: true }
                    ) || selected.body.instructions.iter().any(|op| {
                        matches!(
                            op,
                            Instruction::MutateObject(spec)
                                if matches!(spec.op, crate::toolbox::ObjectMutation::Unearth)
                        )
                    })
                }
                ActivatedAbilityKindFilter::EternalizeOrEmbalm => {
                    matches!(
                        selected.source_cost,
                        SourceCost::Exile {
                            from_graveyard: true,
                            ..
                        }
                    ) && selected.body.instructions.iter().any(|op| {
                        matches!(
                            op,
                            Instruction::MutateObject(spec)
                                if matches!(
                                    &spec.op,
                                    crate::toolbox::ObjectMutation::TokenAttach(
                                        crate::toolbox::TokenAttachOp::CreateCopy(copy)
                                    ) if copy.mod_ext.from_embalm
                                )
                        )
                    })
                }
                ActivatedAbilityKindFilter::Equip => selected.body.instructions.iter().any(|op| {
                    matches!(
                        op,
                        Instruction::MutateObject(spec)
                            if matches!(
                                spec.op,
                                crate::toolbox::ObjectMutation::Attach(
                                    crate::toolbox::AttachOp::ToObject {
                                        ability: Some(crate::attachment::AttachAbility::Equip),
                                        ..
                                    },
                                )
                            )
                    )
                }),
                ActivatedAbilityKindFilter::Encore => selected.body.instructions.iter().any(|op| {
                    matches!(
                        op,
                        Instruction::StackOp(spec)
                            if matches!(spec.op, crate::toolbox::StackOpKind::Encore)
                    )
                }),
                ActivatedAbilityKindFilter::Outlast => false,
                ActivatedAbilityKindFilter::ManaAbility => is_mana_ability,
                ActivatedAbilityKindFilter::HasXInCost => allows_x,
                ActivatedAbilityKindFilter::HasXManaInCost => {
                    table_x_symbols > 0 || selected.source_cost.generic_x_symbols().is_some()
                }
            }
        };
        if evaluated.objects.values().any(|permanent| {
            permanent.zone == ObjectZone::Battlefield
                && Self::permanent_has_restriction(permanent, |rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticRestriction::PreventCategoryActivations(kind)
                            if matches_category_filter(*kind)
                    )
                })
        }) || self.temporary_rules.iter().any(|active| {
            !active.consumed
                && self
                    .active_temporary_static(active, &evaluated)
                    .is_some_and(|effect| {
                        matches!(
                            effect,
                            crate::characteristics::StaticContinuousAbility::Restriction {
                                rule: crate::characteristics::StaticRestriction::PreventCategoryActivations(kind),
                                ..
                            } if matches_category_filter(*kind)
                        )
                    })
        }) {
            return Err(EffectError::ActivationConditionNotMet);
        }
        if current.suppressed_activations.is_some()
            || self.temporary_rules.iter().any(|active| {
                if active.consumed {
                    return false;
                }
                if let crate::program::TemporaryRuleKind::CantActivateAbilities { .. } =
                    &active.rule
                {
                    self.temporary_rule_applies_to_player(active, actor)
                } else if let Some(crate::characteristics::StaticContinuousAbility::Restriction {
                    rule,
                    ..
                }) = self.active_temporary_static(active, &evaluated)
                {
                    match rule {
                        crate::characteristics::StaticRestriction::PreventMatchingActivations {
                            selector,
                            tap_cost_only,
                            players,
                            player_condition,
                        } if !*tap_cost_only || selected.source_cost.taps_source() => {
                            let cond_ok = self.activation_player_condition_matches(
                                &evaluated,
                                active.source_object.unwrap_or(ObjectId::SENTINEL),
                                active.controller,
                                actor,
                                player_condition.as_deref(),
                            );
                            if !cond_ok {
                                false
                            } else if let Some(rel) = players {
                                self.static_player_relation_matches(*rel, active.controller, actor)
                            } else {
                                crate::characteristics::selector_matches_activation_source_with_state(
                                    self.window.cards(),
                                    &evaluated,
                                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                                    active.controller,
                                    selector,
                                    source,
                                    &self.name_rules,
                                    Some(&self.characteristics),
                                )
                            }
                        }
                        crate::characteristics::StaticRestriction::PreventMatchingNonManaActivations {
                            selector,
                            players,
                            enchanted_player,
                            allow_loyalty,
                            player_condition,
                        } => {
                            let cond_ok = self.activation_player_condition_matches(
                                &evaluated,
                                active.source_object.unwrap_or(ObjectId::SENTINEL),
                                active.controller,
                                actor,
                                player_condition.as_deref(),
                            );
                            if is_mana_ability
                                || !cond_ok
                                || (*allow_loyalty && loyalty_cost.is_some())
                            {
                                false
                            } else if *enchanted_player {
                                active.source_object.is_some_and(|src| {
                                    evaluated.get(src).is_some_and(|view| {
                                        view.attached_to == Some(TargetRef::Player(actor))
                                    })
                                })
                            } else if let Some(rel) = players {
                                self.static_player_relation_matches(*rel, active.controller, actor)
                            } else {
                                crate::characteristics::selector_matches_activation_source_with_state(
                                    self.window.cards(),
                                    &evaluated,
                                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                                    active.controller,
                                    selector,
                                    source,
                                    &self.name_rules,
                                    Some(&self.characteristics),
                                )
                            }
                        }
                        _ => false,
                    }
                } else {
                    false
                }
            })
            || evaluated.objects.values().any(|permanent| {
                if permanent.zone != ObjectZone::Battlefield {
                    return false;
                }
                let Some(perm_ctrl) = permanent.controller else {
                    return false;
                };
                Self::permanent_has_restriction(permanent, |rule| {
                    match rule {
                        crate::characteristics::StaticRestriction::PreventMatchingActivations {
                            selector,
                            tap_cost_only,
                            players,
                            player_condition,
                        } if !*tap_cost_only || selected.source_cost.taps_source() => {
                            let cond_ok = self.activation_player_condition_matches(
                                &evaluated,
                                permanent.object,
                                perm_ctrl,
                                actor,
                                player_condition.as_deref(),
                            );
                            if !cond_ok {
                                false
                            } else if let Some(rel) = players {
                                self.static_player_relation_matches(*rel, perm_ctrl, actor)
                            } else {
                                crate::characteristics::selector_matches_activation_source_with_state(
                                    self.window.cards(),
                                    &evaluated,
                                    permanent.object,
                                    perm_ctrl,
                                    selector,
                                    source,
                                    &self.name_rules,
                                    Some(&self.characteristics),
                                )
                            }
                        }
                        crate::characteristics::StaticRestriction::PreventMatchingNonManaActivations {
                            selector,
                            players,
                            enchanted_player,
                            allow_loyalty,
                            player_condition,
                        } => {
                            let cond_ok = self.activation_player_condition_matches(
                                &evaluated,
                                permanent.object,
                                perm_ctrl,
                                actor,
                                player_condition.as_deref(),
                            );
                            if is_mana_ability
                                || !cond_ok
                                || (*allow_loyalty && loyalty_cost.is_some())
                            {
                                false
                            } else if *enchanted_player {
                                permanent.attached_to == Some(TargetRef::Player(actor))
                            } else if let Some(rel) = players {
                                self.static_player_relation_matches(*rel, perm_ctrl, actor)
                            } else {
                                crate::characteristics::selector_matches_activation_source_with_state(
                                    self.window.cards(),
                                    &evaluated,
                                    permanent.object,
                                    perm_ctrl,
                                    selector,
                                    source,
                                    &self.name_rules,
                                    Some(&self.characteristics),
                                )
                            }
                        }
                        _ => false,
                    }
                })
            })
        {
            return Err(EffectError::ActivationConditionNotMet);
        }
        let mut uses_extra_loyalty = false;
        if let Some(cost) = loyalty_cost {
            let instant_timing = self.characteristics.emblems.values().any(|emblem| {
                emblem.controller == actor
                    && match &emblem.definition {
                        crate::emblem::EmblemDefinition::LoyaltyAnyTurn => true,
                        crate::emblem::EmblemDefinition::Authored { continuous, .. } => {
                            continuous.iter().any(|ab| {
                                matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::CastPermission {
                                        permission:
                                            crate::characteristics::CastPermissionRule::LoyaltyAsInstant {
                                                selector: None,
                                            },
                                        ..
                                    }
                                )
                            })
                        }
                        _ => false,
                    }
            }) || evaluated.objects.values().any(|obj| {
                if !matches!(obj.zone, ObjectZone::Battlefield | ObjectZone::Command)
                    || obj.controller != Some(actor)
                {
                    return false;
                }
                obj.active_battlefield_rules().any(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission: crate::characteristics::CastPermissionRule::LoyaltyAsInstant {
                                selector: None,
                            },
                            ..
                        }
                    ) || matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission: crate::characteristics::CastPermissionRule::LoyaltyAsInstant {
                                selector: Some(sel),
                            },
                            ..
                        } if crate::characteristics::selector_matches_permanent_with_state(
                            self.window.cards(),
                            &evaluated,
                            obj.object,
                            actor,
                            sel,
                            source,
                            &self.name_rules,
                            Some(&self.characteristics),
                        )
                    )
                })
            }) || self.temporary_rules.iter().any(|active| {
                active.controller == actor
                    && self
                        .active_temporary_static(active, &evaluated)
                        .is_some_and(|ab| match ab {
                            crate::characteristics::StaticContinuousAbility::CastPermission {
                                permission:
                                    crate::characteristics::CastPermissionRule::LoyaltyAsInstant {
                                        selector: None,
                                    },
                                ..
                            } => true,
                            crate::characteristics::StaticContinuousAbility::CastPermission {
                                permission:
                                    crate::characteristics::CastPermissionRule::LoyaltyAsInstant {
                                        selector: Some(sel),
                                    },
                                ..
                            } => crate::characteristics::selector_matches_permanent_with_state(
                                self.window.cards(),
                                &evaluated,
                                active.source_object.unwrap_or(source),
                                actor,
                                sel,
                                source,
                                &self.name_rules,
                                Some(&self.characteristics),
                            ),
                            _ => false,
                        })
            });
            if !instant_timing {
                validate_main_phase(&self.window, turn, actor)?;
            }
            if selected.source_cost != crate::activated::SourceCost::None {
                return Err(EffectError::InconsistentProgram);
            }
            let walker = current.has_type(CardType::Planeswalker);
            let normal_limit = if walker
                && (evaluated.controlled_rules(actor, |ability| {
                    matches!(
                        ability,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::TwiceLoyaltyPerTurn {
                                self_only: false,
                                boast_selector: None,
                            },
                            ..
                        }
                    )
                }) > 0
                    || current.has_battlefield_rule(|ability| {
                        matches!(
                            ability,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule: crate::characteristics::StaticModifierRule::TwiceLoyaltyPerTurn {
                                    self_only: true,
                                    boast_selector: None,
                                },
                                ..
                            }
                        )
                    })
                    || self.temporary_rules.iter().any(|active| {
                        active.controller == actor
                            && self
                                .active_temporary_static(active, &evaluated)
                                .is_some_and(|ab| {
                                    match ab {
                                        crate::characteristics::StaticContinuousAbility::Modifier {
                                            rule:
                                                crate::characteristics::StaticModifierRule::TwiceLoyaltyPerTurn {
                                                    self_only,
                                                    boast_selector: None,
                                                },
                                            ..
                                        } => !self_only || active.source_object == Some(source),
                                        _ => false,
                                    }
                                })
                    }))
            {
                2.into()
            } else {
                1.into()
            };
            uses_extra_loyalty = self
                .characteristics
                .loyalty_used
                .get(&source)
                .is_some_and(|count| count >= &normal_limit);
            if uses_extra_loyalty {
                let global_available = self
                    .characteristics
                    .extra_loyalty_activations
                    .get(&actor)
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                let source_available = self
                    .characteristics
                    .extra_loyalty_activations_for_object
                    .get(&source)
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                let available = global_available.plus(&source_available);
                let used = self
                    .characteristics
                    .extra_loyalty_used
                    .get(&(source, actor))
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                if !walker || used >= available {
                    return Err(EffectError::LoyaltyAlreadyActivated);
                }
            }
            let is_spark =
                !walker && current.has_keyword(crate::characteristics::KeywordAbility::Spark);
            let before = if is_spark {
                let spark_kind = crate::effects::CounterKind::Custom(
                    crate::effects::CustomCounterKey::from_label("spark").expect("valid label"),
                );
                self.characteristics
                    .player_counters
                    .get(&spark_kind)
                    .and_then(|m| m.get(&actor))
                    .cloned()
                    .unwrap_or_else(|| 0.into())
            } else {
                self.characteristics
                    .loyalty
                    .get(&source)
                    .cloned()
                    .unwrap_or_else(|| 0.into())
            };
            let extra_loyalty_delta = if walker {
                self.loyalty_cost_delta(&evaluated, actor)
            } else {
                0
            };
            let effective_after = if let Some(x) = chosen_x.as_ref() {
                before.minus(x).plus(&i64::from(extra_loyalty_delta).into())
            } else {
                before.plus(&(i64::from(cost) + i64::from(extra_loyalty_delta)).into())
            };
            if effective_after < 0.into() {
                return Err(EffectError::InsufficientLoyalty);
            }
        }
        // Lock the Equipment's mana value and the announced damage shares
        // before any costs are paid. Do not read the host's mana value.
        let unattach_division = extra_activation_costs.iter().any(|cost| {
            matches!(
                cost,
                crate::activated::ExtraActivationCost::Unattach { self_source: false }
            )
        }) && matches!(
            selected.body.target_division_expr(),
            Some(crate::program::ValueExpr::ObjectStat {
                subject: crate::program::ValueObjectRef::AbilitySource,
                stat: crate::program::ObjectStatKind::ManaValue
            })
        );
        let mut activation_shares = BTreeMap::new();
        let mut divided_amount = None;
        let origin = if unattach_division {
            let (targets, objects, mut shares) = match origin {
                ActivationOrigin::SelectedCost { target, objects } => {
                    (target.into_iter().collect::<Vec<_>>(), objects, Vec::new())
                }
                ActivationOrigin::SelectedCostWithTargets {
                    targets,
                    objects,
                    extra_objects,
                    target_division,
                } if objects.is_empty() || extra_objects.is_empty() => (
                    targets,
                    if objects.is_empty() {
                        extra_objects
                    } else {
                        objects
                    },
                    target_division,
                ),
                _ => return Err(EffectError::InvalidCastResource),
            };
            if targets.is_empty() {
                return Err(EffectError::TargetRequired);
            }
            let [equipment] = objects.as_slice() else {
                return Err(EffectError::InvalidCastResource);
            };
            if self.characteristics.attachments.get(equipment) != Some(&TargetRef::Object(source))
                || !evaluated.get(*equipment).is_some_and(|o| {
                    o.current_artifact_subtypes
                        .contains(&crate::program::ArtifactSubtype::Equipment)
                })
            {
                return Err(EffectError::InvalidCastResource);
            }
            let amount = self
                .permanent_mana_value(*equipment)
                .ok_or(EffectError::InvalidCastResource)?;
            if targets.len() == 1 && shares.is_empty() {
                shares.push(amount.clone());
            }
            if !amount.is_divided_between(targets.len(), &shares) {
                return Err(EffectError::InvalidCastResource);
            }
            for (i, share) in shares.iter().cloned().enumerate() {
                activation_shares.insert(
                    TargetId(u32::try_from(i).map_err(|_| EffectError::IllegalTarget)?),
                    share,
                );
            }
            divided_amount = Some(amount);
            ActivationOrigin::SelectedCostWithTargets {
                targets,
                objects: Vec::new(),
                extra_objects: objects,
                target_division: shares,
            }
        } else {
            if matches!(&origin,ActivationOrigin::SelectedCostWithTargets {target_division,..} if !target_division.is_empty())
            {
                return Err(EffectError::InvalidCastResource);
            }
            origin
        };
        let extra_selected_count = extra_activation_costs
            .iter()
            .filter(|c| c.uses_selected_objects())
            .count();
        let extra_has_any_number = extra_activation_costs.iter().any(|c| {
            matches!(
                c,
                crate::activated::ExtraActivationCost::SacrificeAnyNumber(_)
                    | crate::activated::ExtraActivationCost::ExileAnyNumber { .. }
            )
        });
        let derived_any_number_x = if chosen_x.is_none()
            && selected_tap_count.is_none()
            && extra_has_any_number
            && extra_selected_count == 1
        {
            match &origin {
                ActivationOrigin::SelectedCost { objects, .. }
                    if !selected.source_cost.uses_selected_cost_origin() =>
                {
                    Some(RulesInteger::from_usize(objects.len()))
                }
                _ => Some(0.into()),
            }
        } else {
            None
        };
        let effective_x = chosen_x
            .as_ref()
            .or(selected_tap_count.as_ref())
            .or(derived_any_number_x.as_ref());
        let defer_x_nonzero = effective_x.is_none() && extra_has_any_number;
        let origin_target = match &origin {
            ActivationOrigin::Targeted(target) => Some(*target),
            ActivationOrigin::SelectedCost { target, .. } => *target,
            ActivationOrigin::PermanentTargets(targets)
            | ActivationOrigin::SelectedCostWithTargets { targets, .. } => targets.first().copied(),
            ActivationOrigin::SlotTargets { slot_targets, .. } => {
                slot_targets.iter().flatten().next().copied()
            }
            _ => None,
        };
        if let Some(ref res) = restriction {
            self.check_activation_restriction_with_x(
                res,
                actor,
                source,
                card,
                &evaluated,
                turn,
                &exhausted_id,
                effective_x,
                defer_x_nonzero,
                origin_target,
            )?;
        }
        let returned_attacker = if selected.source_cost.is_ninjutsu() {
            if !selected.source_cost.can_activate_ninjutsu(card, actor) {
                return Err(EffectError::NotOwnHand);
            }
            let crate::activated::ActivationOrigin::Ninjutsu(attacker) = origin else {
                return Err(EffectError::InvalidCastResource);
            };
            Some((
                attacker,
                self.unblocked_defender(attacker, actor, &evaluated)?,
            ))
        } else {
            None
        };
        if let SourceCost::SacrificeSelected {
            filter,
            count,
            from_graveyard: true,
            ..
        } = selected.source_cost
        {
            if card.zone() != ObjectZone::Graveyard(actor) {
                return Err(EffectError::NotAbilitySource);
            }
            let ActivationOrigin::SelectedCost {
                target: None,
                objects,
            } = &origin
            else {
                return Err(EffectError::InvalidCastResource);
            };
            if count == 0
                || objects.len() != usize::from(count)
                || objects.iter().copied().collect::<BTreeSet<_>>().len() != objects.len()
            {
                return Err(EffectError::InvalidCastResource);
            }
            for id in objects {
                if !matches_sacrifice_filter(*id, filter)? {
                    return Err(EffectError::InvalidCastResource);
                }
            }
        } else if matches!(
            selected.source_cost,
            SourceCost::Exile {
                from_graveyard: true,
                ..
            }
        ) {
            if card.zone() != ObjectZone::Graveyard(actor) {
                return Err(EffectError::NotAbilitySource);
            }
            match (&origin, selected.body.target.as_ref()) {
                (ActivationOrigin::Untargeted, BodyTarget::None) => {}
                (ActivationOrigin::Targeted(_), target) if *target != BodyTarget::None => {}
                (ActivationOrigin::PermanentTargets(_), _)
                    if selected
                        .body
                        .permanent_target_bounds()
                        .or_else(|| selected.body.graveyard_target_bounds())
                        .is_some() => {}
                (ActivationOrigin::SelectedCost { target, objects }, body_target)
                    if !extra_activation_costs.is_empty() =>
                {
                    let optional_single = selected.body.is_up_to_one_target()
                        || selected.body.permanent_target_bounds() == Some((0, 1));
                    if (*body_target == BodyTarget::None && target.is_some())
                        || (*body_target != BodyTarget::None
                            && target.is_none()
                            && !optional_single)
                    {
                        return Err(if target.is_some() {
                            EffectError::UnexpectedTarget
                        } else {
                            EffectError::TargetRequired
                        });
                    }
                    let unique = objects.iter().copied().collect::<BTreeSet<_>>();
                    if unique.len() != objects.len() {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                (
                    ActivationOrigin::SelectedCostWithTargets { .. }
                    | ActivationOrigin::SlotTargets { .. },
                    _,
                ) if !extra_activation_costs.is_empty() => {}
                _ => return Err(EffectError::InvalidCastResource),
            }
        } else if let SourceCost::GraveyardSelf { unearth } = selected.source_cost {
            if card.zone() != ObjectZone::Graveyard(actor) {
                return Err(EffectError::NotAbilitySource);
            }
            match (&origin, selected.body.target.as_ref()) {
                (ActivationOrigin::Untargeted, BodyTarget::None) => {}
                (ActivationOrigin::Targeted(_), target) if *target != BodyTarget::None => {}
                (ActivationOrigin::PermanentTargets(_), _)
                    if selected
                        .body
                        .permanent_target_bounds()
                        .or_else(|| selected.body.graveyard_target_bounds())
                        .is_some() => {}
                (ActivationOrigin::SelectedCost { target, objects }, body_target)
                    if !extra_activation_costs.is_empty() =>
                {
                    let optional_single = selected.body.is_up_to_one_target()
                        || selected.body.permanent_target_bounds() == Some((0, 1));
                    if (*body_target == BodyTarget::None && target.is_some())
                        || (*body_target != BodyTarget::None
                            && target.is_none()
                            && !optional_single)
                    {
                        return Err(if target.is_some() {
                            EffectError::UnexpectedTarget
                        } else {
                            EffectError::TargetRequired
                        });
                    }
                    let unique = objects.iter().copied().collect::<BTreeSet<_>>();
                    if unique.len() != objects.len() {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                (
                    ActivationOrigin::SelectedCostWithTargets { .. }
                    | ActivationOrigin::SlotTargets { .. },
                    _,
                ) if !extra_activation_costs.is_empty() => {}
                (ActivationOrigin::Untargeted, _) => return Err(EffectError::TargetRequired),
                _ => return Err(EffectError::UnexpectedTarget),
            }
            if unearth {
                validate_main_phase(&self.window, turn, actor)?;
            }
        } else if let SourceCost::HandDiscardSelf(keyword) = selected.source_cost {
            if card.zone() != ObjectZone::Hand(actor) {
                return Err(EffectError::NotOwnHand);
            }
            match (keyword, &origin) {
                (HandDiscardKeyword::Reinforce, ActivationOrigin::Targeted(_)) => {}
                (HandDiscardKeyword::Reinforce, _) => return Err(EffectError::TargetRequired),
                (HandDiscardKeyword::Cycling, ActivationOrigin::Cycling) => {
                    let cycling_prohibited = evaluated.objects.values().any(|permanent| {
                        permanent.zone == ObjectZone::Battlefield
                            && permanent.has_battlefield_rule(|rule| match rule {
                                crate::characteristics::StaticContinuousAbility::Restriction {
                                    rule:
                                        crate::characteristics::StaticRestriction::PlayersCantCycle(
                                            rel,
                                        ),
                                    ..
                                } => match rel {
                                    crate::program::PlayerRelation::AnyParticipant => true,
                                    crate::program::PlayerRelation::Controller => {
                                        permanent.controller == Some(actor)
                                    }
                                    crate::program::PlayerRelation::Opponent => {
                                        permanent.controller.is_some_and(|ctrl| {
                                            self.opponents_of(ctrl)
                                                .is_ok_and(|opps| opps.contains(&actor))
                                        })
                                    }
                                    crate::program::PlayerRelation::OtherPlayer => {
                                        permanent.controller.is_some_and(|ctrl| ctrl != actor)
                                    }
                                },
                                _ => false,
                            })
                    });
                    if cycling_prohibited {
                        return Err(EffectError::OpponentActionProhibited);
                    }
                }
                (HandDiscardKeyword::Channel, ActivationOrigin::Untargeted)
                    if *selected.body.target == BodyTarget::None => {}
                (HandDiscardKeyword::Channel, ActivationOrigin::Targeted(_))
                    if *selected.body.target != BodyTarget::None
                        && selected.body.permanent_target_bounds().is_none() => {}
                (HandDiscardKeyword::Channel, ActivationOrigin::PermanentTargets(_))
                    if selected.body.permanent_target_bounds().is_some() => {}
                (HandDiscardKeyword::Channel, ActivationOrigin::Untargeted) => {
                    return Err(EffectError::TargetRequired);
                }
                (HandDiscardKeyword::Transmute, ActivationOrigin::Transmute) => {
                    validate_main_phase(&self.window, turn, actor)?;
                }
                (_, ActivationOrigin::Targeted(_)) => return Err(EffectError::UnexpectedTarget),
                _ => return Err(EffectError::UnknownActivatedAbility),
            }
        } else if returned_attacker.is_none() {
            let extra_from_gy = extra_activation_costs
                .iter()
                .any(crate::activated::ExtraActivationCost::is_from_graveyard);
            let extra_from_hand = extra_activation_costs
                .iter()
                .any(crate::activated::ExtraActivationCost::is_from_hand);
            if restriction
                .as_ref()
                .is_some_and(|r| r.is_anywhere_anytime())
            {
                let owned_or_controlled = card.owner() == actor
                    || (card.zone() == ObjectZone::Battlefield && card.controller() == Some(actor));
                if !owned_or_controlled {
                    return Err(EffectError::NotAbilitySource);
                }
            } else if restriction.as_ref().is_some_and(|r| r.is_any_zone()) {
                if card.owner() != actor
                    && evaluated.get(source).and_then(|p| p.controller) != Some(actor)
                    && !restriction.as_ref().is_some_and(|r| r.is_any_player())
                {
                    return Err(EffectError::NotAbilitySource);
                }
            } else if restriction.as_ref().is_some_and(|r| r.is_only_from_exile()) {
                if card.zone() != ObjectZone::Exile || card.owner() != actor {
                    return Err(EffectError::NotAbilitySource);
                }
            } else if restriction
                .as_ref()
                .is_some_and(|r| r.is_only_from_command_zone())
            {
                if card.zone() != ObjectZone::Command || card.owner() != actor {
                    return Err(EffectError::NotAbilitySource);
                }
            } else if restriction.as_ref().is_some_and(|r| r.is_only_from_stack()) {
                if card.zone() != ObjectZone::Stack {
                    return Err(EffectError::NotAbilitySource);
                }
                if !restriction.as_ref().is_some_and(|r| r.is_any_player()) {
                    let on_stack_controller = self
                        .window
                        .entries()
                        .iter()
                        .find(|e| matches!(e.kind(), StackKind::CardSpell(id) if *id == source))
                        .map(crate::stack_window::StackEntry::controller);
                    if on_stack_controller != Some(actor) {
                        return Err(EffectError::NotAbilitySource);
                    }
                }
            } else if selected.source_cost.is_from_graveyard() || extra_from_gy {
                if card.zone() != ObjectZone::Graveyard(actor) {
                    return Err(EffectError::NotAbilitySource);
                }
            } else if restriction.as_ref().is_some_and(|r| r.is_only_from_hand()) || extra_from_hand
            {
                if card.zone() != ObjectZone::Hand(actor) {
                    return Err(EffectError::NotOwnHand);
                }
            } else if let Some(only_rp) = restriction.as_ref().and_then(|r| r.only_player()) {
                if card.zone() != ObjectZone::Battlefield {
                    return Err(EffectError::ActivationConditionNotMet);
                }
                let allowed = match only_rp {
                    crate::program::ResolvingPlayer::Controller => match granting_effect {
                        Some(crate::characteristics::EffectInstanceKey::Resolved(effect_id)) => {
                            self.characteristics
                                .effect_creator_controller(effect_id)
                                .is_some_and(|grantor| grantor == actor)
                        }
                        Some(crate::characteristics::EffectInstanceKey::TemporaryStatic(id)) => {
                            self.temporary_rules
                                .iter()
                                .find(|rule| rule.id == id)
                                .is_some_and(|rule| rule.controller == actor)
                        }
                        Some(crate::characteristics::EffectInstanceKey::Static {
                            source: grantor,
                            ..
                        }) => {
                            self.window
                                .cards()
                                .get(grantor)
                                .and_then(GameObject::controller)
                                == Some(actor)
                        }
                        Some(
                            crate::characteristics::EffectInstanceKey::Emblem(emblem_id)
                            | crate::characteristics::EffectInstanceKey::EmblemStatic {
                                emblem: emblem_id,
                                ..
                            },
                        ) => self
                            .characteristics
                            .emblems
                            .get(&emblem_id)
                            .is_some_and(|emblem| emblem.controller == actor),
                        _ => card.controller() == Some(actor),
                    },
                    crate::program::ResolvingPlayer::SourceOwner => card.owner() == actor,
                    crate::program::ResolvingPlayer::AttachedHostController
                    | crate::program::ResolvingPlayer::EnchantedPlayer => {
                        self.characteristics
                            .attachments
                            .get(&source)
                            .copied()
                            .and_then(|att| match att {
                                TargetRef::Player(seat) => Some(seat),
                                TargetRef::Object(host) => self
                                    .window
                                    .cards()
                                    .get(host)
                                    .and_then(GameObject::controller),
                                TargetRef::Stack(_) => None,
                            })
                            == Some(actor)
                    }
                    crate::program::ResolvingPlayer::DefendingPlayer => {
                        self.combat.as_ref().is_some_and(|c| {
                            c.attackers()
                                .any(|a| a.combatant().object() == source && a.defender() == actor)
                        })
                    }
                    _ => card.controller() == Some(actor),
                };
                if !allowed {
                    return Err(EffectError::ActivationConditionNotMet);
                }
            } else if restriction.as_ref().is_some_and(|r| r.is_only_opponents()) {
                if card.zone() != ObjectZone::Battlefield
                    || !card.controller().is_some_and(|controller| {
                        self.opponents_of(controller)
                            .is_ok_and(|opponents| opponents.contains(&actor))
                    })
                {
                    return Err(EffectError::ActivationConditionNotMet);
                }
            } else if matches!(card.zone(), ObjectZone::Hand(_))
                && card.base_program(&self.programs).is_some_and(|prog| {
                    self.source_allows_hand_activation(source, actor, card, prog)
                })
            {
                // Permitted by active `MayActivateAbilitiesFromHand` static rule (e.g. `X`).
            } else if !restriction.as_ref().is_some_and(|r| r.is_any_player())
                || card.zone() != ObjectZone::Battlefield
            {
                Self::validate_current_source(actor, card)?;
            }
            match (&origin, selected.body.target.as_ref()) {
                (ActivationOrigin::SelectedCost { target, objects }, body_target) => {
                    let optional_single = selected.body.is_up_to_one_target()
                        || selected.body.permanent_target_bounds() == Some((0, 1));
                    if selected
                        .body
                        .permanent_target_bounds()
                        .is_some_and(|bounds| bounds != (1, 1) && bounds != (0, 1))
                    {
                        return Err(EffectError::InconsistentProgram);
                    }
                    if (*body_target == BodyTarget::None && target.is_some())
                        || (*body_target != BodyTarget::None
                            && target.is_none()
                            && !optional_single)
                    {
                        return Err(if target.is_some() {
                            EffectError::UnexpectedTarget
                        } else {
                            EffectError::TargetRequired
                        });
                    }
                    let unique = objects.iter().copied().collect::<BTreeSet<_>>();
                    if unique.len() != objects.len() {
                        return Err(EffectError::InvalidCastResource);
                    }
                    match selected.source_cost {
                        SourceCost::SacrificeSelected {
                            filter: SelectedSacrificeFilter::GrantingPermanent,
                            ..
                        } => {
                            if !matches!(granting_damage_source.as_ref(), Some(DamageSource::Object { object, .. }) if objects.as_slice() == [object.id()])
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::SacrificeSelected {
                            filter,
                            count,
                            from_graveyard: false,
                            ..
                        } => {
                            if objects.len() != usize::from(count) || count == 0 {
                                return Err(EffectError::InvalidCastResource);
                            }
                            for id in objects {
                                if !matches_sacrifice_filter(*id, filter)? {
                                    return Err(EffectError::InvalidCastResource);
                                }
                            }
                        }
                        SourceCost::TapPermanents {
                            filter,
                            count,
                            tap_source,
                            exclude_source,
                        } if selected.source_cost.uses_selected_cost_origin() => {
                            if let TapCostCount::Fixed(required) = count
                                && objects.len() != usize::from(required.get())
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                            if (tap_source && card.tapped() != Some(false))
                                || objects
                                    .iter()
                                    .any(|id| !matches_tap_filter(*id, filter, exclude_source))
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::ExileGraveyard {
                            filter: GraveyardExileCost::AnyCountX,
                            ..
                        }
                        | SourceCost::GraveyardExileOther {
                            filter: GraveyardExileCost::AnyCountX,
                        } => {
                            if objects.iter().any(|id| {
                                self.window.cards().get(*id).is_none_or(|card| {
                                    card.zone() != ObjectZone::Graveyard(actor)
                                        || card.card_id().is_none()
                                })
                            }) {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::ExileGraveyard {
                            filter: GraveyardExileCost::Creature { .. },
                            ..
                        }
                        | SourceCost::GraveyardExileOther {
                            filter: GraveyardExileCost::Creature { .. },
                        } => {
                            let [object] = objects.as_slice() else {
                                return Err(EffectError::InvalidCastResource);
                            };
                            if evaluated.get(*object).is_none_or(|card| {
                                card.zone != ObjectZone::Graveyard(actor) || !card.is_creature()
                            }) || self
                                .window
                                .cards()
                                .get(*object)
                                .is_none_or(|card| card.card_id().is_none())
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::ExileGraveyard {
                            filter: GraveyardExileCost::Filtered { filter, count },
                            ..
                        }
                        | SourceCost::GraveyardExileOther {
                            filter: GraveyardExileCost::Filtered { filter, count },
                        } => {
                            let excluded = BTreeSet::new();
                            if objects.len() != usize::from(count.get())
                                || objects.iter().any(|object| {
                                    evaluated.get(*object).is_none_or(|card| {
                                        card.zone != ObjectZone::Graveyard(actor)
                                            || !self.matches_object_filter(
                                                filter,
                                                card,
                                                actor,
                                                Some(source),
                                                &excluded,
                                                &evaluated,
                                            )
                                    }) || self
                                        .window
                                        .cards()
                                        .get(*object)
                                        .is_none_or(|card| card.card_id().is_none())
                                })
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::ExileGraveyard {
                            filter:
                                GraveyardExileCost::FilteredWithMinColorSymbols {
                                    filter,
                                    colors,
                                    min_symbols,
                                },
                            ..
                        }
                        | SourceCost::GraveyardExileOther {
                            filter:
                                GraveyardExileCost::FilteredWithMinColorSymbols {
                                    filter,
                                    colors,
                                    min_symbols,
                                },
                        } => {
                            let excluded = BTreeSet::new();
                            let mut total_symbols = 0usize;
                            for object in objects {
                                if evaluated.get(*object).is_none_or(|card| {
                                    card.zone != ObjectZone::Graveyard(actor)
                                        || !self.matches_object_filter(
                                            filter,
                                            card,
                                            actor,
                                            Some(source),
                                            &excluded,
                                            &evaluated,
                                        )
                                }) || self
                                    .window
                                    .cards()
                                    .get(*object)
                                    .is_none_or(|card| card.card_id().is_none())
                                {
                                    return Err(EffectError::InvalidCastResource);
                                }
                                if let Some(prog) = self.copiable_program(*object) {
                                    total_symbols = total_symbols.saturating_add(
                                        crate::characteristics::world_eval::program_color_mana_symbols(prog, colors),
                                    );
                                }
                            }
                            if total_symbols < usize::from(min_symbols) {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::PayLife {
                            amount,
                            sacrifice: Some(filter),
                            ..
                        } => {
                            let needed = match amount {
                                LifeCostAmount::Fixed(life) => RulesInteger::from(i64::from(life)),
                                LifeCostAmount::CommanderColors => RulesInteger::from_usize(
                                    self.commander_mana_colors(actor)?.len(),
                                ),
                                LifeCostAmount::ChosenX => chosen_x
                                    .as_ref()
                                    .filter(|x| **x >= RulesInteger::from(0))
                                    .ok_or(EffectError::InvalidCastResource)?
                                    .clone(),
                            };
                            if objects.len() != 1
                                || (needed.is_positive()
                                    && self.life.get(actor).is_none_or(|total| *total < needed))
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                            if !matches_sacrifice_filter(objects[0], filter)? {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::Discard {
                            mode: DiscardCostMode::WholeHand,
                            ..
                        }
                        | SourceCost::GraveyardDiscard {
                            mode: DiscardCostMode::WholeHand,
                        } => {
                            let hand = self
                                .window
                                .cards()
                                .iter()
                                .filter(|c| c.zone() == ObjectZone::Hand(actor))
                                .map(GameObject::id)
                                .collect::<BTreeSet<_>>();
                            if unique != hand {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::Discard {
                            mode:
                                DiscardCostMode::SelectedOne
                                | DiscardCostMode::MatchingTargetSpellManaValue,
                            ..
                        }
                        | SourceCost::GraveyardDiscard {
                            mode:
                                DiscardCostMode::SelectedOne
                                | DiscardCostMode::MatchingTargetSpellManaValue,
                        } => {
                            if objects.len() != 1
                                || self.window.cards().get(objects[0]).is_none_or(|object| {
                                    object.zone() != ObjectZone::Hand(actor)
                                        || object.card_id().is_none()
                                })
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        SourceCost::Discard {
                            mode: DiscardCostMode::Filtered { filter, count },
                            ..
                        }
                        | SourceCost::GraveyardDiscard {
                            mode: DiscardCostMode::Filtered { filter, count },
                        } => {
                            let excluded = BTreeSet::new();
                            if objects.len() != usize::from(count.get())
                                || objects.iter().any(|object| {
                                    evaluated.get(*object).is_none_or(|card| {
                                        card.zone != ObjectZone::Hand(actor)
                                            || !self.matches_object_filter(
                                                filter,
                                                card,
                                                actor,
                                                Some(source),
                                                &excluded,
                                                &evaluated,
                                            )
                                    }) || self
                                        .window
                                        .cards()
                                        .get(*object)
                                        .is_none_or(|card| card.card_id().is_none())
                                })
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        _ if !extra_activation_costs.is_empty() => {}
                        _ if restriction
                            .as_ref()
                            .and_then(|r| r.tap_to_pay_mana_filter())
                            .is_some()
                            && matches!(*selected.body.target, BodyTarget::None) =>
                        {
                            let tap_filter = restriction
                                .as_ref()
                                .and_then(|r| r.tap_to_pay_mana_filter())
                                .expect("checked above");
                            let unique = objects.iter().copied().collect::<BTreeSet<_>>();
                            if unique.len() != objects.len() {
                                return Err(EffectError::InvalidCastResource);
                            }
                            let taps_source = selected.source_cost.taps_source();
                            for &id in objects {
                                if taps_source && id == source {
                                    return Err(EffectError::InvalidCastResource);
                                }
                                let Some(card) = self.window.cards().get(id) else {
                                    return Err(EffectError::InvalidCastResource);
                                };
                                if card.zone() != ObjectZone::Battlefield
                                    || card.controller() != Some(actor)
                                    || card.tapped() != Some(false)
                                {
                                    return Err(EffectError::InvalidCastResource);
                                }
                                let Some(ev) = evaluated.get(id) else {
                                    return Err(EffectError::InvalidCastResource);
                                };
                                if !self.matches_object_filter(
                                    *tap_filter,
                                    ev,
                                    actor,
                                    Some(source),
                                    &BTreeSet::new(),
                                    &evaluated,
                                ) {
                                    return Err(EffectError::InvalidCastResource);
                                }
                            }
                        }
                        _ => return Err(EffectError::InvalidCastResource),
                    }
                }
                (_, _) if selected.source_cost.uses_selected_cost_origin() => {
                    return Err(EffectError::InvalidCastResource);
                }
                (ActivationOrigin::Contributors(objects), BodyTarget::None)
                    if selected.source_cost.uses_contributors_origin()
                        && selected.source_cost.power_cost().is_none() =>
                {
                    let SourceCost::TapPermanents {
                        filter,
                        count: TapCostCount::Fixed(required),
                        exclude_source,
                        ..
                    } = selected.source_cost
                    else {
                        return Err(EffectError::InvalidPowerContributors);
                    };
                    let unique = objects.iter().copied().collect::<BTreeSet<_>>();
                    if objects.len() != usize::from(required.get())
                        || unique.len() != objects.len()
                        || objects
                            .iter()
                            .any(|id| !matches_tap_filter(*id, filter, exclude_source))
                    {
                        return Err(EffectError::InvalidPowerContributors);
                    }
                }
                (_, _)
                    if selected.source_cost.uses_contributors_origin()
                        && selected.source_cost.power_cost().is_none() =>
                {
                    return Err(EffectError::InvalidPowerContributors);
                }
                (ActivationOrigin::Contributors(objects), BodyTarget::None)
                    if selected.source_cost.power_cost().is_some() =>
                {
                    self.validate_power_contributors(
                        selected.source_cost,
                        source,
                        actor,
                        objects,
                        &evaluated,
                        turn,
                    )?
                }
                (_, _) if selected.source_cost.power_cost().is_some() => {
                    return Err(EffectError::InvalidPowerContributors);
                }
                (ActivationOrigin::Contributors(objects), BodyTarget::None)
                    if restriction
                        .as_ref()
                        .and_then(|r| r.tap_to_pay_mana_filter())
                        .is_some() =>
                {
                    let tap_filter = restriction
                        .as_ref()
                        .and_then(|r| r.tap_to_pay_mana_filter())
                        .expect("checked above");
                    let unique = objects.iter().copied().collect::<BTreeSet<_>>();
                    if unique.len() != objects.len() {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let taps_source = selected.source_cost.taps_source();
                    for &id in objects {
                        if taps_source && id == source {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let Some(card) = self.window.cards().get(id) else {
                            return Err(EffectError::InvalidCastResource);
                        };
                        if card.zone() != ObjectZone::Battlefield
                            || card.controller() != Some(actor)
                            || card.tapped() != Some(false)
                        {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let Some(ev) = evaluated.get(id) else {
                            return Err(EffectError::InvalidCastResource);
                        };
                        if !self.matches_object_filter(
                            *tap_filter,
                            ev,
                            actor,
                            Some(source),
                            &BTreeSet::new(),
                            &evaluated,
                        ) {
                            return Err(EffectError::InvalidCastResource);
                        }
                    }
                }
                (ActivationOrigin::Modal(_) | ActivationOrigin::ModalWithCostObjects { .. }, _)
                    if modal_activation.is_some() => {}
                (ActivationOrigin::SlotTargets { .. } | ActivationOrigin::Untargeted, _)
                    if multi_target_activation.is_some() => {}
                (
                    ActivationOrigin::PermanentTargets(_)
                    | ActivationOrigin::SelectedCostWithTargets { .. },
                    _,
                ) if fixed_activation.is_some() => {}
                (
                    ActivationOrigin::PermanentTargets(targets)
                    | ActivationOrigin::SelectedCostWithTargets { targets, .. },
                    _,
                ) if selected
                    .body
                    .permanent_target_bounds()
                    .or_else(|| selected.body.graveyard_target_bounds())
                    .is_some() =>
                {
                    if selected.body.has_x_target_count()
                        && chosen_x.clone().unwrap_or_else(|| 0.into())
                            != RulesInteger::from_usize(targets.len())
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                    if selected.body.has_up_to_x_target_count()
                        && RulesInteger::from_usize(targets.len())
                            > chosen_x.clone().unwrap_or_else(|| 0.into())
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let (min, max) = selected
                        .body
                        .permanent_target_bounds()
                        .or_else(|| selected.body.graveyard_target_bounds())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let mut bound_target = selected.body.target.clone().with_ability_source(source);
                    if let Some(ref x_val) = chosen_x
                        && let Some(x_usize) = x_val.to_usize()
                    {
                        let x_u32 = u32::try_from(x_usize).unwrap_or(u32::MAX);
                        bound_target = bound_target.with_chosen_x(x_u32);
                    }
                    if !(min..=max).contains(&targets.len())
                        || targets.iter().copied().collect::<BTreeSet<_>>().len() != targets.len()
                        || targets.iter().any(|target| {
                            !self.legal_activation_object(
                                actor,
                                current,
                                &selected.body,
                                &bound_target,
                                *target,
                                &evaluated,
                            )
                        })
                    {
                        return Err(EffectError::IllegalTarget);
                    }
                    self.validate_multi_target_constraints(&selected.body, targets, &evaluated)?;
                    let mut bound_target = selected.body.target.clone().with_ability_source(source);
                    if let Some(ref x_val) = chosen_x
                        && let Some(x_usize) = x_val.to_usize()
                    {
                        let x_u32 = u32::try_from(x_usize).unwrap_or(u32::MAX);
                        bound_target = bound_target.with_chosen_x(x_u32);
                    }
                    self.enforce_must_target_rules(
                        actor,
                        targets,
                        &bound_target,
                        &protection::ProtectionSource::from(current).with_ability_controller(actor),
                        &evaluated,
                    )?;
                }
                (_, _)
                    if selected
                        .body
                        .permanent_target_bounds()
                        .or_else(|| selected.body.graveyard_target_bounds())
                        .is_some() =>
                {
                    return Err(EffectError::TargetRequired);
                }
                (ActivationOrigin::Untargeted, BodyTarget::None) => {}
                (ActivationOrigin::Targeted(_), BodyTarget::None) => {
                    return Err(EffectError::UnexpectedTarget);
                }
                (ActivationOrigin::Targeted(_), _) => {}
                _ => return Err(EffectError::TargetRequired),
            }
        }
        let spell_target_mana_value = if matches!(
            selected.source_cost,
            SourceCost::Discard {
                mode: DiscardCostMode::MatchingTargetSpellManaValue,
                ..
            } | SourceCost::GraveyardDiscard {
                mode: DiscardCostMode::MatchingTargetSpellManaValue,
            }
        ) {
            let ActivationOrigin::SelectedCost {
                objects,
                target: Some(TargetRef::Stack(spell)),
            } = &origin
            else {
                return Err(EffectError::TargetRequired);
            };
            let [card] = objects.as_slice() else {
                return Err(EffectError::InvalidCastResource);
            };
            let value = self
                .base_program(*card)
                .ok_or(EffectError::InvalidCastResource)?
                .mana_value();
            if self.entry_spell_mana_value(*spell).as_ref() != Some(&value) {
                return Err(EffectError::IllegalTarget);
            }
            Some(value)
        } else {
            None
        };
        self.validate_attach_activation(&selected.body, source, actor, turn, target, &evaluated)?;
        if (selected.source_cost.taps_source()
            || extra_activation_costs.iter().any(|c| c.taps_source()))
            && current.cant_become_tapped_except_attacking
        {
            return Err(EffectError::CreatureTapRestricted);
        }
        if selected.source_cost.taps_source()
            || selected.source_cost.untaps_source()
            || extra_activation_costs
                .iter()
                .any(|c| c.taps_source() || c.untaps_source())
        {
            Self::validate_creature_tap_history(card, current)?;
        }
        if let Some(energy_cost) = selected.source_cost.energy_cost() {
            let available = self.player_counters_of_kind(actor, CounterKind::Energy);
            if available < i64::from(energy_cost).into() {
                return Err(EffectError::InvalidCastResource);
            }
        }
        if !is_mana_ability {
            self.check_split_second(&evaluated)?;
        }
        if *selected.body.target == same_name_ability_target()
            && !target.is_some_and(|target| {
                self.target_shares_ability_source_name(source, target, &evaluated)
            })
        {
            return Err(EffectError::IllegalTarget);
        }
        if multi_target_activation.is_none()
            && let Some(target) = target
        {
            let mut bound_target = selected.body.target.clone().with_ability_source(source);
            if let Some(ref x_val) = chosen_x
                && let Some(x_usize) = x_val.to_usize()
            {
                let x_u32 = u32::try_from(x_usize).unwrap_or(u32::MAX);
                bound_target = bound_target.with_chosen_x(x_u32);
            }
            let source_ctx = TargetSourceContext {
                id: Some(source),
                names: Some(&current.current_names),
                related_player: None,
            };
            let legal_target = if bound_target == *selected.body.target {
                self.legal_body_target_in_with_source(
                    &selected.body,
                    target,
                    actor,
                    source_ctx,
                    &evaluated,
                )
            } else {
                self.legal_target_kind_with_source(
                    &bound_target,
                    target,
                    actor,
                    source_ctx,
                    &evaluated,
                )
            };
            if (matches!(*selected.body.target,
                BodyTarget::Object {
                    zone: crate::program::TargetZone::Battlefield,
                    filter,
                }
                | BodyTarget::SpellOrPermanent {
                    permanent: filter,
                    ..
                } if filter.excludes_ability_source()
            ) && target == TargetRef::Object(source))
                || self.protected_target_in_window(
                    target,
                    &protection::ProtectionSource::from(current).with_ability_controller(actor),
                    &evaluated,
                )
                || !legal_target
            {
                return Err(EffectError::IllegalTarget);
            }
            self.enforce_must_target_rules(
                actor,
                &[target],
                &bound_target,
                &protection::ProtectionSource::from(current).with_ability_controller(actor),
                &evaluated,
            )?;
        }
        let quoted = self.initial_activation_price(
            &evaluated,
            current,
            selected,
            &terms,
            actor,
            chosen_x.as_ref().unwrap_or(&0.into()),
        );
        let mut quoted = if let Some((_, _, _, extra, _)) = &modal_activation {
            let mut merged = quoted;
            merged.generic = merged.generic.plus(&extra.generic);
            for (&color, amt) in &extra.required {
                let slot = merged.required.entry(color).or_insert_with(|| 0.into());
                *slot = slot.plus(amt);
            }
            merged
        } else {
            quoted
        };
        if let Some(extra_expr) = restriction.as_ref().and_then(|r| r.extra_generic_mana()) {
            let extra_val = if extra_expr.is_world_evaluable() {
                let ctx = crate::characteristics::WorldEvalCtx {
                    active_player: self.window.active_player(),
                    step: turn.map(|t| t.position().step).or(self.current_step),
                    participants: self.window.participants(),
                    life: Some(&self.life),
                    combat: self.combat.as_ref(),
                    cards: self.window.cards(),
                    programs: &self.programs,
                    state: &self.characteristics,
                    objects: &evaluated.objects,
                    source,
                    controller: actor,
                    name_rules: &self.name_rules,
                    trigger_subject: None,
                    related_player: None,
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                crate::characteristics::eval_world_value_expr(&ctx, extra_expr)
            } else {
                self.resolve_value_expr_with_source(
                    actor,
                    extra_expr,
                    self.resolution_cursor(),
                    Some(source),
                )?
            };
            quoted.generic = quoted.generic.plus(&extra_val.max(0.into()));
        }
        let first_target_obj = match target.or_else(|| match &origin {
            ActivationOrigin::PermanentTargets(targets)
            | ActivationOrigin::SelectedCostWithTargets { targets, .. }
                if targets.len() == 1 =>
            {
                targets.first().copied()
            }
            _ => None,
        }) {
            Some(TargetRef::Object(id)) => Some(id),
            _ => None,
        };
        let ctx = crate::characteristics::WorldEvalCtx {
            active_player: self.window.active_player(),
            step: self.current_step,
            participants: self.window.participants(),
            life: Some(&self.life),
            combat: self.combat.as_ref(),
            cards: self.window.cards(),
            programs: &self.programs,
            state: &self.characteristics,
            objects: &evaluated.objects,
            source,
            controller: actor,
            name_rules: &self.name_rules,
            trigger_subject: first_target_obj,
            related_player: None,
            defending_player: None,
            mana: Some(&self.mana),
        };
        let quoted = Self::adjust_activation_price(quoted, &terms, ctx);
        let quoted = if let Some(reduction) = terms.details.target_discount.as_deref() {
            let mut targeted_objects: BTreeSet<ObjectId> = BTreeSet::new();
            if let Some(TargetRef::Object(id)) = target {
                targeted_objects.insert(id);
            }
            match &origin {
                ActivationOrigin::Targeted(TargetRef::Object(id)) => {
                    targeted_objects.insert(*id);
                }
                ActivationOrigin::SelectedCost {
                    target: Some(TargetRef::Object(id)),
                    ..
                } => {
                    targeted_objects.insert(*id);
                }
                ActivationOrigin::PermanentTargets(targets)
                | ActivationOrigin::SelectedCostWithTargets { targets, .. } => {
                    for t in targets {
                        if let TargetRef::Object(id) = t {
                            targeted_objects.insert(*id);
                        }
                    }
                }
                ActivationOrigin::SlotTargets { slot_targets, .. } => {
                    for slot in slot_targets {
                        for t in slot {
                            if let TargetRef::Object(id) = t {
                                targeted_objects.insert(*id);
                            }
                        }
                    }
                }
                ActivationOrigin::Modal(modes)
                | ActivationOrigin::ModalWithCostObjects { modes, .. } => {
                    for mode in modes {
                        if let Some(TargetRef::Object(id)) = mode.target {
                            targeted_objects.insert(id);
                        }
                        for t in &mode.targets {
                            if let TargetRef::Object(id) = t {
                                targeted_objects.insert(*id);
                            }
                        }
                    }
                }
                _ => {}
            }
            let matched = targeted_objects
                .into_iter()
                .filter(|&target_id| {
                    evaluated.get(target_id).is_some_and(|target_view| {
                        self.matches_object_filter(
                            reduction.filter,
                            target_view,
                            actor,
                            Some(source),
                            &BTreeSet::new(),
                            &evaluated,
                        )
                    })
                })
                .count();
            if matched >= usize::from(reduction.min_targets.get()) {
                let mut reduced = quoted;
                reduced.generic = reduced
                    .generic
                    .minus(&i64::from(reduction.discount).into())
                    .max(0.into());
                reduced
            } else {
                quoted
            }
        } else {
            quoted
        };
        let quoted = if let Some(obj_cost_src) = terms.details.object_price.as_ref() {
            let ref_obj = match obj_cost_src {
                crate::activated::ObjectManaCostSource::EnchantedObject => {
                    match current.attached_to {
                        Some(TargetRef::Object(host)) => Some(host),
                        _ => None,
                    }
                }
                crate::activated::ObjectManaCostSource::ExiledCostCard => match &origin {
                    ActivationOrigin::SelectedCost { objects, .. }
                    | ActivationOrigin::SelectedCostWithTargets { objects, .. } => {
                        objects.first().copied()
                    }
                    _ => None,
                },
            };
            if let Some(ref_id) = ref_obj
                && let Some(extra_mana) =
                    self.copiable_program(ref_id).and_then(|p| match &p.kind {
                        crate::program::ProgramKind::Permanent(perm) => perm.casting_cost.clone(),
                        crate::program::ProgramKind::Spell(spell) => Some(spell.cost.clone()),
                    })
            {
                let mut combined = quoted;
                combined.generic = combined.generic.plus(&extra_mana.generic);
                for (mt, qty) in extra_mana.required {
                    let entry = combined.required.entry(mt).or_insert_with(|| 0.into());
                    *entry = entry.plus(&qty);
                }
                combined
            } else {
                quoted
            }
        } else {
            quoted
        };
        let (quoted, consumed_first_each_turn) = {
            use crate::characteristics::{
                ActivatedCostScope, StaticContinuousAbility, StaticModifierRule,
            };
            let scope_matches = |scope: &ActivatedCostScope,
                                 rule_ctrl: SeatId,
                                 rule_source: Option<ObjectId>|
             -> bool {
                match scope {
                    ActivatedCostScope::Any => true,
                    ActivatedCostScope::PermanentFilter(filter) => {
                        current.zone == ObjectZone::Battlefield
                            && self.matches_object_filter(
                                **filter,
                                current,
                                rule_ctrl,
                                rule_source,
                                &BTreeSet::new(),
                                &evaluated,
                            )
                    }
                    ActivatedCostScope::Equip => selected.body.instructions.iter().any(|op| {
                        matches!(
                            op,
                            Instruction::MutateObject(spec)
                                if matches!(
                                    spec.op,
                                    crate::toolbox::ObjectMutation::Attach(
                                        crate::toolbox::AttachOp::ToObject {
                                            ability: Some(crate::attachment::AttachAbility::Equip),
                                            ..
                                        },
                                    )
                                )
                        )
                    }),
                    ActivatedCostScope::Boast => restriction
                        .as_ref()
                        .is_some_and(crate::activated::ActivationRestriction::is_boast),
                    ActivatedCostScope::Cycling => matches!(
                        selected.source_cost,
                        SourceCost::HandDiscardSelf(crate::activated::HandDiscardKeyword::Cycling)
                    ),
                    ActivatedCostScope::Ninjutsu => selected.source_cost.is_ninjutsu(),
                    ActivatedCostScope::Unearth => selected.body.instructions.iter().any(|op| {
                        matches!(
                            op,
                            Instruction::MutateObject(spec)
                                if matches!(spec.op, crate::toolbox::ObjectMutation::Unearth)
                        )
                    }),
                    ActivatedCostScope::Encore => selected.body.instructions.iter().any(|op| {
                        matches!(
                            op,
                            Instruction::StackOp(spec)
                                if matches!(spec.op, crate::toolbox::StackOpKind::Encore)
                        )
                    }),
                    ActivatedCostScope::Loyalty => loyalty_cost.is_some(),
                    ActivatedCostScope::Targeting(filter) => {
                        let mut targeted_objects: Vec<ObjectId> = Vec::new();
                        match &origin {
                            ActivationOrigin::Targeted(crate::targets::TargetRef::Object(id)) => {
                                targeted_objects.push(*id);
                            }
                            ActivationOrigin::PermanentTargets(targets)
                            | ActivationOrigin::SelectedCostWithTargets { targets, .. } => {
                                for target in targets {
                                    if let crate::targets::TargetRef::Object(id) = target {
                                        targeted_objects.push(*id);
                                    }
                                }
                            }
                            ActivationOrigin::SelectedCost {
                                target: Some(crate::targets::TargetRef::Object(id)),
                                ..
                            } => {
                                targeted_objects.push(*id);
                            }
                            ActivationOrigin::Modal(modes)
                            | ActivationOrigin::ModalWithCostObjects { modes, .. } => {
                                for mode in modes {
                                    if let Some(crate::targets::TargetRef::Object(id)) = mode.target
                                    {
                                        targeted_objects.push(id);
                                    }
                                    for target in &mode.targets {
                                        if let crate::targets::TargetRef::Object(id) = target {
                                            targeted_objects.push(*id);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                        targeted_objects.into_iter().any(|tid| {
                            evaluated.get(tid).is_some_and(|target_view| {
                                target_view.zone == ObjectZone::Battlefield
                                    && self.matches_object_filter(
                                        **filter,
                                        target_view,
                                        rule_ctrl,
                                        rule_source,
                                        &BTreeSet::new(),
                                        &evaluated,
                                    )
                            })
                        })
                    }
                    ActivatedCostScope::EquipTargeting(filter) => {
                        let is_equip = selected.body.instructions.iter().any(|op| {
                            matches!(
                                op,
                                Instruction::MutateObject(spec)
                                    if matches!(
                                        spec.op,
                                        crate::toolbox::ObjectMutation::Attach(
                                            crate::toolbox::AttachOp::ToObject {
                                                ability: Some(
                                                    crate::attachment::AttachAbility::Equip,
                                                ),
                                                ..
                                            },
                                        )
                                    )
                            )
                        });
                        if !is_equip {
                            false
                        } else {
                            let target_obj = match &origin {
                                ActivationOrigin::Targeted(crate::targets::TargetRef::Object(
                                    id,
                                )) => Some(*id),
                                _ => None,
                            };
                            target_obj.is_some_and(|tid| {
                                evaluated.get(tid).is_some_and(|tv| {
                                    tv.zone == ObjectZone::Battlefield
                                        && self.matches_object_filter(
                                            **filter,
                                            tv,
                                            rule_ctrl,
                                            rule_source,
                                            &BTreeSet::new(),
                                            &evaluated,
                                        )
                                })
                            })
                        }
                    }
                    ActivatedCostScope::PermanentAndTargeting {
                        source: src_filter,
                        target: tgt_filter,
                    } => {
                        let src_ok = current.zone == ObjectZone::Battlefield
                            && self.matches_object_filter(
                                **src_filter,
                                current,
                                rule_ctrl,
                                rule_source,
                                &BTreeSet::new(),
                                &evaluated,
                            );
                        if !src_ok {
                            false
                        } else {
                            let target_obj = match &origin {
                                ActivationOrigin::Targeted(crate::targets::TargetRef::Object(
                                    id,
                                )) => Some(*id),
                                _ => None,
                            };
                            target_obj.is_some_and(|tid| {
                                evaluated.get(tid).is_some_and(|tv| {
                                    tv.zone == ObjectZone::Battlefield
                                        && self.matches_object_filter(
                                            **tgt_filter,
                                            tv,
                                            rule_ctrl,
                                            rule_source,
                                            &BTreeSet::new(),
                                            &evaluated,
                                        )
                                })
                            })
                        }
                    }
                    ActivatedCostScope::Exhaust => matches!(
                        restriction,
                        Some(crate::activated::ActivationRestriction::Exhaust)
                    ),
                    ActivatedCostScope::PowerUp => restriction
                        .as_ref()
                        .is_some_and(crate::activated::ActivationRestriction::has_power_up),
                    ActivatedCostScope::GraveyardCardFilter(filter) => {
                        current.zone == ObjectZone::Graveyard(rule_ctrl)
                            && self.matches_object_filter(
                                **filter,
                                current,
                                rule_ctrl,
                                rule_source,
                                &BTreeSet::new(),
                                &evaluated,
                            )
                    }
                    ActivatedCostScope::SelfEquip => {
                        rule_source == Some(source)
                            && selected.body.instructions.iter().any(|op| {
                                matches!(
                                    op,
                                    Instruction::MutateObject(spec)
                                        if matches!(
                                            spec.op,
                                            crate::toolbox::ObjectMutation::Attach(
                                                crate::toolbox::AttachOp::ToObject {
                                                    ability: Some(
                                                        crate::attachment::AttachAbility::Equip
                                                    ),
                                                    ..
                                                },
                                            )
                                        )
                                )
                            })
                    }
                    ActivatedCostScope::UnlockRoom => {
                        matches!(
                            selected.body.instructions.as_slice(),
                            [Instruction::MutateObject(spec)]
                                if matches!(spec.source, crate::toolbox::ObjectQuery::Source)
                                    && matches!(spec.selection, crate::toolbox::ZoneSelection::All)
                                    && matches!(
                                        spec.op,
                                        crate::toolbox::ObjectMutation::StateMarker(
                                            crate::toolbox::ObjectStateMarkerOp::UnlockDoor {
                                                door: Some(_),
                                                allow_lock: false,
                                            }
                                        )
                                    )
                        ) && self
                            .copiable_program(source)
                            .is_some_and(|p| p.split.is_some())
                    }
                    ActivatedCostScope::CategoryOnPermanent {
                        category,
                        source: src_filter,
                    } => {
                        let cat_ok = match category.as_ref() {
                            ActivatedCostScope::Equip => {
                                selected.body.instructions.iter().any(|op| {
                                    matches!(
                                        op,
                                        Instruction::MutateObject(spec)
                                            if matches!(
                                                spec.op,
                                                crate::toolbox::ObjectMutation::Attach(
                                                    crate::toolbox::AttachOp::ToObject {
                                                        ability: Some(
                                                            crate::attachment::AttachAbility::Equip
                                                        ),
                                                        ..
                                                    },
                                                )
                                            )
                                    )
                                })
                            }
                            ActivatedCostScope::Boast => restriction
                                .as_ref()
                                .is_some_and(crate::activated::ActivationRestriction::is_boast),
                            ActivatedCostScope::Ninjutsu => selected.source_cost.is_ninjutsu(),
                            ActivatedCostScope::Unearth => {
                                selected.body.instructions.iter().any(|op| {
                                    matches!(
                                        op,
                                        Instruction::MutateObject(spec)
                                            if matches!(
                                                spec.op,
                                                crate::toolbox::ObjectMutation::Unearth
                                            )
                                    )
                                })
                            }
                            ActivatedCostScope::Encore => {
                                selected.body.instructions.iter().any(|op| {
                                    matches!(
                                        op,
                                        Instruction::StackOp(spec)
                                            if matches!(
                                                spec.op,
                                                crate::toolbox::StackOpKind::Encore
                                            )
                                    )
                                })
                            }
                            ActivatedCostScope::Loyalty => loyalty_cost.is_some(),
                            ActivatedCostScope::Exhaust => matches!(
                                restriction,
                                Some(crate::activated::ActivationRestriction::Exhaust)
                            ),
                            ActivatedCostScope::PowerUp => restriction
                                .as_ref()
                                .is_some_and(crate::activated::ActivationRestriction::has_power_up),
                            ActivatedCostScope::UnlockRoom => {
                                matches!(
                                    selected.body.instructions.as_slice(),
                                    [Instruction::MutateObject(spec)]
                                        if matches!(spec.source, crate::toolbox::ObjectQuery::Source)
                                            && matches!(spec.selection, crate::toolbox::ZoneSelection::All)
                                            && matches!(
                                                spec.op,
                                                crate::toolbox::ObjectMutation::StateMarker(
                                                    crate::toolbox::ObjectStateMarkerOp::UnlockDoor {
                                                        door: Some(_),
                                                        allow_lock: false,
                                                    }
                                                )
                                            )
                                ) && self
                                    .copiable_program(source)
                                    .is_some_and(|p| p.split.is_some())
                            }
                            _ => false,
                        };
                        cat_ok
                            && current.zone == ObjectZone::Battlefield
                            && self.matches_object_filter(
                                **src_filter,
                                current,
                                rule_ctrl,
                                rule_source,
                                &BTreeSet::new(),
                                &evaluated,
                            )
                    }
                }
            };
            let controller_matches =
                |relation: crate::program::PlayerRelation, rule_ctrl: SeatId| -> bool {
                    match relation {
                        crate::program::PlayerRelation::Controller => actor == rule_ctrl,
                        crate::program::PlayerRelation::Opponent => self
                            .opponents_of(rule_ctrl)
                            .is_ok_and(|ops| ops.contains(&actor)),
                        crate::program::PlayerRelation::OtherPlayer => actor != rule_ctrl,
                        crate::program::PlayerRelation::AnyParticipant => true,
                    }
                };
            let mut increases: Vec<RulesInteger> = Vec::new();
            let mut reductions: Vec<(RulesInteger, u8)> = Vec::new();
            let mut zero_cost_applied = false;
            let mut consumed_first_each_turn: Vec<(
                ObjectId,
                crate::characteristics::StaticAbilityId,
            )> = Vec::new();
            let mut collect_modifier =
                |ability: &StaticContinuousAbility,
                 rule_ctrl: SeatId,
                 rule_source: Option<ObjectId>| {
                    let StaticContinuousAbility::Modifier {
                        id,
                        rule:
                            StaticModifierRule::ActivatedAbilityCost {
                                scope,
                                controller,
                                delta,
                                less,
                                scale,
                                minimum_total_mana,
                                except_mana: _,
                                first_each_turn,
                                zero_cost,
                                loyalty_delta: _,
                            },
                    } = ability
                    else {
                        return;
                    };
                    if !controller_matches(*controller, rule_ctrl)
                        || !scope_matches(scope, rule_ctrl, rule_source)
                    {
                        return;
                    }
                    if *first_each_turn && let Some(src) = rule_source {
                        if self.source_cast_uses.contains(&(src, *id)) {
                            return;
                        }
                        consumed_first_each_turn.push((src, *id));
                    }
                    if *zero_cost {
                        zero_cost_applied = true;
                        return;
                    }
                    let factor = if let Some(expr) = scale {
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &evaluated.objects,
                            source: rule_source.unwrap_or(source),
                            controller: rule_ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_value_expr(&ctx, expr).max(0.into())
                    } else {
                        RulesInteger::from(1)
                    };
                    let amount = RulesInteger::from(i64::from(*delta)).times(&factor);
                    if !amount.is_positive() {
                        return;
                    }
                    if *less {
                        reductions.push((amount, *minimum_total_mana));
                    } else {
                        increases.push(amount);
                    }
                };
            for permanent in evaluated
                .objects
                .values()
                .filter(|p| p.zone == ObjectZone::Battlefield)
            {
                let Some(rule_ctrl) = permanent.controller else {
                    continue;
                };
                for ability in permanent.active_battlefield_rules() {
                    collect_modifier(ability, rule_ctrl, Some(permanent.object));
                }
            }
            for (rule_ctrl, ability) in &evaluated.emblem_rules {
                collect_modifier(ability, *rule_ctrl, None);
            }
            for active in &self.temporary_rules {
                if let Some(ability) = self.active_temporary_static(active, &evaluated) {
                    collect_modifier(ability, active.controller, active.source_object);
                }
            }
            let mut adjusted = if zero_cost_applied {
                crate::mana::ManaCost::free()
            } else {
                quoted
            };
            for increase in increases {
                adjusted.generic = adjusted.generic.plus(&increase);
            }
            let colored_total = adjusted
                .required
                .values()
                .fold(RulesInteger::from(0), |acc, v| acc.plus(v));
            for (reduction, min_total) in reductions {
                let min_generic = RulesInteger::from(i64::from(min_total))
                    .minus(&colored_total)
                    .max(0.into())
                    .min(adjusted.generic.clone());
                adjusted.generic = adjusted.generic.minus(&reduction).max(min_generic);
            }
            (adjusted, consumed_first_each_turn)
        };
        let mut only_spend_mana_types = Vec::new();
        let entry_chosen_color = self.entry_color_choices.get(&source).copied().or_else(|| {
            self.characteristics
                .entry_color_choices
                .get(&source)
                .map(|c| match c {
                    crate::characteristics::Color::White => ManaType::White,
                    crate::characteristics::Color::Blue => ManaType::Blue,
                    crate::characteristics::Color::Black => ManaType::Black,
                    crate::characteristics::Color::Red => ManaType::Red,
                    crate::characteristics::Color::Green => ManaType::Green,
                })
        });
        if let Some(ref res) = restriction {
            collect_only_spend_mana_types(res, entry_chosen_color, &mut only_spend_mana_types);
        }
        let ability_spend_kind = Self::ability_spend_kind(selected, restriction.as_ref());
        let has_x_cost = chosen_x.is_some();
        let spend_policy =
            self.collect_activation_mana_spend_policy(&evaluated, actor, source, current);
        let pay = |cost: &ManaCost| {
            let spend = self.prepare_restricted_mana_payment_with_policy(
                cost,
                &spend_policy,
                payment.as_ref(),
                actor,
                restricted,
                |rule| {
                    self.restriction_allows_ability(
                        rule,
                        current,
                        cost,
                        has_x_cost,
                        ability_spend_kind,
                    )
                },
            )?;
            for required_type in &only_spend_mana_types {
                if spend
                    .iter()
                    .any(|unit| unit.amount.is_positive() && unit.mana_type != *required_type)
                {
                    return Err(EffectError::InvalidManaPayment(
                        ManaPaymentError::MissingRequired,
                    ));
                }
            }
            Ok(spend)
        };
        let quoted = if restriction
            .as_ref()
            .and_then(|r| r.tap_to_pay_mana_filter())
            .is_some()
            && let ActivationOrigin::Contributors(objects)
            | ActivationOrigin::SelectedCost { objects, .. } = &origin
            && !objects.is_empty()
        {
            let mut reduced = quoted;
            for &id in objects {
                let ev = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                let matched_color = ev
                    .current_colors
                    .iter()
                    .map(|c| match c {
                        crate::characteristics::Color::White => ManaType::White,
                        crate::characteristics::Color::Blue => ManaType::Blue,
                        crate::characteristics::Color::Black => ManaType::Black,
                        crate::characteristics::Color::Red => ManaType::Red,
                        crate::characteristics::Color::Green => ManaType::Green,
                    })
                    .find(|mt| {
                        reduced
                            .required
                            .get(mt)
                            .is_some_and(RulesInteger::is_positive)
                    });
                if let Some(mt) = matched_color {
                    let cur = reduced
                        .required
                        .get_mut(&mt)
                        .expect("matched positive required mana");
                    let next_amt = cur.minus(&1.into());
                    if next_amt.is_positive() {
                        *cur = next_amt;
                    } else {
                        reduced.required.remove(&mt);
                    }
                } else if reduced.generic.is_positive() {
                    reduced.generic = reduced.generic.minus(&1.into());
                } else {
                    return Err(EffectError::InvalidCastResource);
                }
            }
            reduced
        } else {
            quoted
        };
        let pay_life_subs = self.pay_life_instead_of_mana_symbols_for(&evaluated, actor);
        let (quoted, spend, selected_life) = if matches!(
            selected.source_cost,
            SourceCost::ExileGraveyard {
                filter: GraveyardExileCost::Creature {
                    pay_mana_cost: true
                },
                ..
            } | SourceCost::GraveyardExileOther {
                filter: GraveyardExileCost::Creature {
                    pay_mana_cost: true
                },
            }
        ) {
            let ActivationOrigin::SelectedCost { objects, .. } = &origin else {
                return Err(EffectError::InvalidCastResource);
            };
            let [object] = objects.as_slice() else {
                return Err(EffectError::InvalidCastResource);
            };
            let definition = self
                .copiable_program(*object)
                .ok_or(EffectError::InvalidCastResource)?;
            let price = definition
                .permanent()
                .and_then(|permanent| permanent.casting_cost.as_ref())
                .ok_or(EffectError::InvalidCastResource)?;
            price
                .hybrid_prices(&definition.hybrid_symbols)
                .into_iter()
                .find_map(|(mut mana, mut life)| {
                    if !pay_life_subs.is_empty() {
                        let sub_life = crate::mana::apply_pay_life_instead_of_mana(
                            &mut mana,
                            &pay_life_subs,
                            &spend_policy,
                            payment.as_ref(),
                            |kind| {
                                let restricted_amt = restricted
                                    .iter()
                                    .filter(|r| r.mana_type == kind)
                                    .fold(RulesInteger::from(0), |acc, r| acc.plus(&r.amount));
                                self.unrestricted_mana(actor, kind).plus(&restricted_amt)
                            },
                        );
                        if sub_life.is_positive() {
                            life = life.plus(&sub_life);
                        }
                    }
                    if life.is_positive()
                        && (evaluated.life_and_creature_costs_prohibited()
                            || !self.can_pay_life_at(&evaluated, actor, &life))
                    {
                        return None;
                    }
                    let spend = pay(&mana).ok()?;
                    Some((mana, spend, life.is_positive().then_some(life)))
                })
                .ok_or(EffectError::InvalidCastResource)?
        } else if let Some(hybrids) =
            (!terms.hybrid_symbols.is_empty()).then_some(terms.hybrid_symbols.as_slice())
        {
            quoted
                .hybrid_prices(hybrids)
                .into_iter()
                .find_map(|(mut mana, mut life)| {
                    if !pay_life_subs.is_empty() {
                        let sub_life = crate::mana::apply_pay_life_instead_of_mana(
                            &mut mana,
                            &pay_life_subs,
                            &spend_policy,
                            payment.as_ref(),
                            |kind| {
                                let restricted_amt = restricted
                                    .iter()
                                    .filter(|r| r.mana_type == kind)
                                    .fold(RulesInteger::from(0), |acc, r| acc.plus(&r.amount));
                                self.unrestricted_mana(actor, kind).plus(&restricted_amt)
                            },
                        );
                        if sub_life.is_positive() {
                            life = life.plus(&sub_life);
                        }
                    }
                    if life.is_positive()
                        && (evaluated.life_and_creature_costs_prohibited()
                            || !self.can_pay_life_at(&evaluated, actor, &life))
                    {
                        return None;
                    }
                    let spend = pay(&mana).ok()?;
                    Some((mana, spend, life.is_positive().then_some(life)))
                })
                .ok_or(EffectError::InvalidCastResource)?
        } else if !pay_life_subs.is_empty() {
            let mut reduced = quoted.clone();
            let sub_life = crate::mana::apply_pay_life_instead_of_mana(
                &mut reduced,
                &pay_life_subs,
                &spend_policy,
                payment.as_ref(),
                |kind| {
                    let restricted_amt = restricted
                        .iter()
                        .filter(|r| r.mana_type == kind)
                        .fold(RulesInteger::from(0), |acc, r| acc.plus(&r.amount));
                    self.unrestricted_mana(actor, kind).plus(&restricted_amt)
                },
            );
            if sub_life.is_positive() {
                if evaluated.life_and_creature_costs_prohibited()
                    || !self.can_pay_life_at(&evaluated, actor, &sub_life)
                {
                    return Err(EffectError::InvalidCastResource);
                }
                let spend = pay(&reduced)?;
                (reduced, spend, Some(sub_life))
            } else {
                let spend = pay(&quoted)?;
                (quoted, spend, None)
            }
        } else {
            let spend = pay(&quoted)?;
            (quoted, spend, None)
        };
        // CR 602.2b / CR 601.2g: A mana-ability activation window during ability activation is
        // only granted when the total cost includes a mana payment.
        if used_inline_mana_abilities
            && !quoted.generic.is_positive()
            && !quoted.required.values().any(RulesInteger::is_positive)
        {
            return Err(EffectError::InvalidCastResource);
        }
        if let [Instruction::MutateObject(spec)] = selected.body.instructions.as_slice()
            && self
                .copiable_program(source)
                .is_some_and(|p| p.split.is_some())
            && matches!(spec.source, crate::toolbox::ObjectQuery::Source)
            && matches!(spec.selection, crate::toolbox::ZoneSelection::All)
            && let crate::toolbox::ObjectMutation::StateMarker(
                crate::toolbox::ObjectStateMarkerOp::UnlockDoor {
                    door: Some(half),
                    allow_lock: false,
                },
            ) = spec.op
        {
            // CR 116.2m & CR 709.5e: Unlocking a locked door of a Room is a special action
            // that resolves immediately without using the stack.
            let mut next = self.clone();
            next.window = next.window.record_special_action(actor)?;
            next.revision = revision;
            let entry = StackEntryId::entry_replacement_creator();
            let activation = AbilityActivationRecord {
                granting_effect,
                entry,
                ability,
                controller: actor,
                source: card.clone(),
                source_cost: selected.source_cost,
                resulting_source: source,
            };
            let receipt = ManaPaymentRecord {
                from_lots: payment
                    .as_ref()
                    .map_or_else(Default::default, |allocation| allocation.from_lots.clone()),
                source: entry,
                payer: actor,
                cost: quoted,
                spend,
                restricted_mana: restricted.to_vec(),
            };
            let mut append = RulesJournal::default();
            next.debit_mana_at_cut(&receipt, false, None, &mut append)?;
            let doors = next
                .characteristics
                .unlocked_doors
                .entry(source)
                .or_default();
            let was_open = doors.is_unlocked(half);
            match half {
                crate::program::SplitHalf::Left => doors.left = true,
                crate::program::SplitHalf::Right => doors.right = true,
                crate::program::SplitHalf::Extra(_) => {}
            }
            let fully_unlocked = doors.fully_unlocked();
            if !was_open {
                let before = next.rules_snapshot(None)?;
                next.emit_from(
                    crate::occurrence::EventCause::MechanismUnit,
                    &before,
                    None,
                    &mut append,
                    |_, _, _| {
                        Ok(vec![crate::occurrence::RulesOccurrence::DoorUnlocked {
                            object: source,
                            player: actor,
                            half,
                            fully_unlocked,
                        }])
                    },
                )?;
            }
            return Ok(AbilityActivationTransition::new(
                next,
                crate::activated::AbilityActivationResult {
                    pending: false,
                    activation,
                    payment: receipt,
                },
                append,
            ));
        }
        let announced = if let Some((_, segments, choices, _, _)) = &modal_activation {
            if choices.is_empty() {
                self.window
                    .record_activation(self.window.revision(), actor, card.clone())?
            } else {
                let clauses = segments
                    .iter()
                    .flat_map(modes::SelectedMode::clauses)
                    .cloned()
                    .collect();
                self.window.record_targeted_activation(
                    self.window.revision(),
                    actor,
                    card.clone(),
                    clauses,
                    choices.clone(),
                )?
            }
        } else if let Some(captured) = &multi_target_activation {
            if captured.choices.is_empty() {
                self.window
                    .record_activation(self.window.revision(), actor, card.clone())?
            } else {
                self.window.record_targeted_activation(
                    self.window.revision(),
                    actor,
                    card.clone(),
                    captured.clauses.clone(),
                    captured.choices.clone(),
                )?
            }
        } else if let Some((_, _, choices)) = &fixed_activation {
            let clauses = choices
                .iter()
                .map(|choice| TargetClause {
                    id: choice.clause,
                    minimum: 1,
                    maximum: 1,
                })
                .collect();
            self.window.record_targeted_activation(
                self.window.revision(),
                actor,
                card.clone(),
                clauses,
                choices.clone(),
            )?
        } else if let crate::activated::ActivationOrigin::PermanentTargets(targets)
        | crate::activated::ActivationOrigin::SelectedCostWithTargets {
            targets, ..
        } = &origin
        {
            let (minimum, maximum) =
                if selected.body.has_x_target_count() || selected.body.has_up_to_x_target_count() {
                    (targets.len(), targets.len())
                } else {
                    selected
                        .body
                        .permanent_target_bounds()
                        .or_else(|| selected.body.graveyard_target_bounds())
                        .ok_or(EffectError::InconsistentProgram)?
                };
            let choices = targets
                .iter()
                .enumerate()
                .map(|(n, target)| {
                    Ok(TargetChoice {
                        id: TargetId(u32::try_from(n).map_err(|_| EffectError::IllegalTarget)?),
                        clause: TargetClauseId(0),
                        target: *target,
                    })
                })
                .collect::<Result<Vec<_>, EffectError>>()?;
            self.window.record_targeted_activation(
                self.window.revision(),
                actor,
                card.clone(),
                vec![TargetClause {
                    id: TargetClauseId(0),
                    minimum,
                    maximum,
                }],
                choices,
            )?
        } else if let Some(target) = target {
            self.window.record_targeted_activation(
                self.window.revision(),
                actor,
                card.clone(),
                vec![TargetClause {
                    id: TargetClauseId(0),
                    minimum: 1,
                    maximum: 1,
                }],
                vec![TargetChoice {
                    id: TargetId(0),
                    clause: TargetClauseId(0),
                    target,
                }],
            )?
        } else {
            self.window
                .record_activation(self.window.revision(), actor, card.clone())?
        };
        let entry = announced
            .entries()
            .last()
            .ok_or(EffectError::InconsistentProgram)?
            .id();
        let mut next = self.clone();
        next.revision = revision;
        next.window = announced;
        if card.face_down().is_none() {
            let wording = terms.oracle_text.clone();
            next.window.record_oracle_text(entry, wording);
        }
        if restriction
            .as_ref()
            .is_some_and(crate::activated::ActivationRestriction::is_cant_be_copied)
        {
            next.window.mark_entry_cannot_be_copied(entry);
        }
        if let Some(chosen) = self.characteristics.entry_chosen_permanent(source) {
            next.window.record_entry_chosen_permanent(entry, chosen);
        }
        for key in consumed_first_each_turn {
            next.source_cast_uses.insert(key);
        }
        let activated_count = next
            .characteristics
            .activated_sources_this_turn
            .entry(source)
            .or_insert(0);
        *activated_count = activated_count.saturating_add(1);
        if selected.source_cost.is_from_graveyard()
            || extra_activation_costs
                .iter()
                .any(crate::activated::ExtraActivationCost::is_from_graveyard)
        {
            next.characteristics
                .activated_graveyard_ability_this_turn
                .insert(actor);
        }
        if restriction
            .as_ref()
            .is_some_and(|r| r.has_turn_activation_cap())
        {
            let count = next
                .activated_this_turn
                .entry(exhausted_id.clone())
                .or_insert(0);
            *count = count.saturating_add(1);
        }
        if restriction.as_ref().is_some_and(|r| r.has_exhaust()) {
            next.characteristics.exhausted.insert(exhausted_id.clone());
        }
        if restriction.as_ref().is_some_and(|r| r.has_power_up()) {
            let count = next
                .characteristics
                .power_up_activations
                .entry(exhausted_id.clone())
                .or_insert(0);
            *count = count.saturating_add(1);
        }
        if restriction.as_ref().is_some_and(|r| r.is_exhaust_keyword()) {
            next.characteristics
                .record_exhaust_activated_this_turn(actor);
        }
        if let Some(spec) = modal_spec
            && let ActivationOrigin::Modal(chosen_modes)
            | ActivationOrigin::ModalWithCostObjects {
                modes: chosen_modes,
                ..
            } = &origin
        {
            match spec.uniqueness {
                crate::program::ModalUniqueness::OncePerTurn => {
                    let set = next
                        .chosen_activated_modal_modes_turn
                        .entry(exhausted_id)
                        .or_default();
                    for choice in chosen_modes {
                        set.insert(choice.mode);
                    }
                }
                crate::program::ModalUniqueness::OncePerGame => {
                    let set = next
                        .chosen_activated_modal_modes_ever
                        .entry(exhausted_id)
                        .or_default();
                    for choice in chosen_modes {
                        set.insert(choice.mode);
                    }
                }
                crate::program::ModalUniqueness::None => {}
            }
        }
        let (mut body, fixed_segments, modal_multi) = match (modal_activation, fixed_activation) {
            (Some((body, segments, _, _, mode_multi)), _) => (body, segments, Some(mode_multi)),
            (None, Some((body, segments, _))) => (body, segments, None),
            (None, None) => (selected.body.clone(), Vec::new(), None),
        };
        body.target = Box::new(body.target.with_ability_source(source));
        if let Some(ref x_val) = chosen_x
            && let Some(x_usize) = x_val.to_usize()
        {
            body.target = Box::new(
                body.target
                    .with_chosen_x(u32::try_from(x_usize).unwrap_or(u32::MAX)),
            );
        }
        for instruction in &mut body.instructions {
            if let Instruction::DealDamage(spec) = instruction
                && spec.recipients == crate::toolbox::DamageTargetQuery::FromGrantingPermanent
            {
                if granting_damage_source.is_none() {
                    return Err(EffectError::InconsistentProgram);
                }
                spec.recipients = crate::toolbox::DamageTargetQuery::Targets;
            }
            if let Instruction::SearchLibrary { filter } = instruction
                && filter.is_transfigure()
                && let Some(crate::program::SearchManaValue::Exact(value)) = &mut filter.mana_value
            {
                if selected.source_cost != crate::activated::SourceCost::Sacrifice {
                    return Err(EffectError::InconsistentProgram);
                }
                *value = self
                    .permanent_mana_value(source)
                    .ok_or(EffectError::InconsistentProgram)?;
            }
        }
        if let Some(x) = effective_x {
            next.window.set_chosen_x(entry, x.clone())?;
        }
        if let Some(amount) = divided_amount {
            for instruction in &mut body.instructions {
                if let Instruction::DealDamage(damage) = instruction
                    && let crate::toolbox::DamageTargetQuery::Divided { total, .. } =
                        &mut damage.recipients
                {
                    **total = crate::program::ValueExpr::Literal(amount.clone());
                }
            }
        }
        let is_mana_ability_body = !is_loyalty
            && !cost_moves_library
            && !selected.source_cost.moves_library_cards()
            && !body.requires_target()
            && body.could_add_mana()
            && !body.moves_library_cards();
        let mut payload = StackPayload::from_body(body, None);
        if let StackPayload::Instructions(value) = &mut payload {
            value.target_division = activation_shares;
            value.is_activated_mana_ability = is_mana_ability_body;
            value.tapped_source_for_mana = is_mana_ability_body
                && (selected.source_cost.taps_source()
                    || extra_activation_costs.iter().any(|c| c.taps_source()));
            value.modes = fixed_segments;
            if let Some(captured) = multi_target_activation {
                value.slot_bindings = captured.slot_bindings;
                value.slot_clauses = captured.slot_clauses;
                value.slot_target_lki = captured.slot_target_lki;
                value.target_division.extend(captured.target_division);
                value.target_controllers.extend(captured.target_controllers);
            } else if let Some(mode_multi) = modal_multi {
                value.slot_bindings = mode_multi.slot_bindings;
                value.slot_clauses = mode_multi.slot_clauses;
                value.slot_target_lki = mode_multi.slot_target_lki;
                value.target_division.extend(mode_multi.target_division);
                value
                    .target_controllers
                    .extend(mode_multi.target_controllers);
            }
            value.activated_ability = Some(terms.origin);
            value.granting_damage_source = granting_damage_source.map(Box::new);
            value.paid_named_counters = counter_cost_plan
                .as_ref()
                .and_then(|(_, _, paid)| paid.clone());
            value.activated_as_loyalty = loyalty_cost.is_some();
            if current.has_type(CardType::Planeswalker) {
                value
                    .activated_planeswalker_types
                    .clone_from(&current.current_planeswalker_subtypes);
            }
            value.spell_target_mana_value = spell_target_mana_value;
            value.source_lki = Some(Box::new(current.clone()));
            if !next.window.cards().get(source).is_some_and(|card| {
                matches!(card.zone(), ObjectZone::Battlefield | ObjectZone::Command)
            }) {
                value.departed_source_counters =
                    self.characteristics.all_permanent_counters(source);
            }
            value.is_cycling_ability = matches!(
                selected.source_cost,
                SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
            );
            value.is_exhaust_ability = restriction
                .as_ref()
                .is_some_and(crate::activated::ActivationRestriction::is_exhaust_keyword);
        }
        if let StackPayload::Instructions(value) = &mut payload
            && matches!(
                value.body.instructions.as_slice(),
                [Instruction::StackOp(spec)]
                    if matches!(spec.op, crate::toolbox::StackOpKind::Encore)
            )
        {
            value.encore_source = Some(Box::new(
                self.rules_snapshot(None)?
                    .view()
                    .appearance(source)
                    .ok_or(EffectError::InconsistentProgram)?,
            ));
        }
        if matches!(
            selected.source_cost,
            SourceCost::Exile {
                from_graveyard: true,
                ..
            }
        ) && let Some(prog) = self
            .copiable_program(source)
            .or_else(|| {
                self.window
                    .cards()
                    .get(source)
                    .and_then(|physical| physical.base_program(&self.programs))
            })
            .cloned()
        {
            next.departed_copy_sources.insert(source, prog);
        }
        next.payloads.insert(entry, payload);
        next.state_tracks.set(
            crate::toolbox::StateTrackKey::Global("last_activated_ability_life_paid".to_owned()),
            crate::toolbox::StateTrackValue::Int(0.into()),
        );
        next.state_tracks.set(
            crate::toolbox::StateTrackKey::Global(
                "last_activated_ability_permanents_sacrificed".to_owned(),
            ),
            crate::toolbox::StateTrackValue::Int(0.into()),
        );
        // The actual entry and captured body exist before any source-cost write.
        let mut cost_before = next.rules_snapshot(None)?;
        let mut append = RulesJournal::default();
        let life_cost = match selected.source_cost {
            SourceCost::PayLife {
                amount: LifeCostAmount::Fixed(life),
                ..
            }
            | SourceCost::GraveyardPayLife {
                amount: LifeCostAmount::Fixed(life),
            } => Some(RulesInteger::from(i64::from(life))),
            SourceCost::PayLife {
                amount: LifeCostAmount::CommanderColors,
                ..
            }
            | SourceCost::GraveyardPayLife {
                amount: LifeCostAmount::CommanderColors,
            } => Some(RulesInteger::from_usize(
                next.commander_mana_colors(actor)?.len(),
            )),
            SourceCost::PayLife {
                amount: LifeCostAmount::ChosenX,
                ..
            }
            | SourceCost::GraveyardPayLife {
                amount: LifeCostAmount::ChosenX,
            } => Some(
                chosen_x
                    .as_ref()
                    .filter(|x| **x >= RulesInteger::from(0))
                    .ok_or(EffectError::InvalidCastResource)?
                    .clone(),
            ),
            _ => None,
        }
        .or(selected_life);
        if let Some(life) = life_cost {
            next.state_tracks.set(
                crate::toolbox::StateTrackKey::Global(
                    "last_activated_ability_life_paid".to_owned(),
                ),
                crate::toolbox::StateTrackValue::Int(life.clone()),
            );
            next.pay_life_at_cut(
                actor,
                life,
                crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability },
                turn,
                &mut append,
            )?;
            cost_before = next.rules_snapshot(None)?;
        }
        if let Some(energy_cost) = selected.source_cost.energy_cost()
            && energy_cost > 0
        {
            let energy_paid = RulesInteger::from(i64::from(energy_cost));
            let before = next.player_counters_of_kind(actor, CounterKind::Energy);
            let after = before.minus(&energy_paid);
            let map = next
                .characteristics
                .player_counters
                .entry(CounterKind::Energy)
                .or_default();
            if after.is_positive() {
                map.insert(actor, after.clone());
            } else {
                map.remove(&actor);
            }
            if let Some(StackPayload::Instructions(value)) = next.payloads.get_mut(&entry) {
                let prev = value.paid_energy.clone().unwrap_or_else(|| 0.into());
                value.paid_energy = Some(prev.plus(&energy_paid));
            }
            next.emit_from(
                crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability },
                &cost_before,
                None,
                &mut append,
                |_, _, _| {
                    Ok(vec![
                        crate::occurrence::RulesOccurrence::PlayerCounterChanged {
                            player: actor,
                            kind: CounterKind::Energy,
                            before: before.clone(),
                            after: after.clone(),
                        },
                    ])
                },
            )?;
            cost_before = next.rules_snapshot(None)?;
        }
        if !extra_activation_costs.is_empty() {
            let extra_selected: &[ObjectId] = match &origin {
                ActivationOrigin::SelectedCost { objects, .. }
                | ActivationOrigin::ModalWithCostObjects { objects, .. }
                    if !selected.source_cost.uses_selected_cost_origin() =>
                {
                    objects.as_slice()
                }
                ActivationOrigin::SelectedCostWithTargets {
                    objects,
                    extra_objects,
                    ..
                }
                | ActivationOrigin::SlotTargets {
                    objects,
                    extra_objects,
                    ..
                } => {
                    if !extra_objects.is_empty() {
                        extra_objects.as_slice()
                    } else if !selected.source_cost.uses_selected_cost_origin() {
                        objects.as_slice()
                    } else {
                        &[]
                    }
                }
                _ => &[],
            };
            let reserved_unrestricted = Self::reserved_unrestricted_from_spend(&spend, restricted);
            let granting_object = match granting_effect {
                Some(crate::characteristics::EffectInstanceKey::Static {
                    source: grantor, ..
                }) => Some(grantor),
                _ => None,
            };
            let extra_paid_counters = next.pay_extra_costs_with_reserved_mana(
                actor,
                Some(source),
                granting_object,
                entry,
                crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability },
                extra_activation_costs,
                extra_selected,
                chosen_x.as_ref(),
                turn,
                &reserved_unrestricted,
                &spend_policy,
                &mut append,
            )?;
            if let Some(extra_removed) = extra_paid_counters
                && let Some(StackPayload::Instructions(value)) = next.payloads.get_mut(&entry)
            {
                value.paid_named_counters = Some(match &value.paid_named_counters {
                    Some(prev) => prev.plus(&extra_removed),
                    None => extra_removed,
                });
            }
            if defer_x_nonzero
                && restriction.as_ref().is_some_and(restriction_has_x_nonzero)
                && !next
                    .window
                    .entries()
                    .last()
                    .and_then(|e| e.chosen_x())
                    .is_some_and(RulesInteger::is_positive)
            {
                return Err(EffectError::ActivationConditionNotMet);
            }
            cost_before = next.rules_snapshot(None)?;
        }
        let put_zone_costs = terms.details.put_zone_costs.as_slice();
        if !put_zone_costs.is_empty() {
            let mut sel_cursor: &[ObjectId] = match &origin {
                ActivationOrigin::SelectedCost { objects, .. }
                | ActivationOrigin::ModalWithCostObjects { objects, .. }
                    if !selected.source_cost.uses_selected_cost_origin() =>
                {
                    objects.as_slice()
                }
                ActivationOrigin::SelectedCostWithTargets {
                    objects,
                    extra_objects,
                    ..
                }
                | ActivationOrigin::SlotTargets {
                    objects,
                    extra_objects,
                    ..
                } => {
                    if !extra_objects.is_empty() {
                        extra_objects.as_slice()
                    } else if !selected.source_cost.uses_selected_cost_origin() {
                        objects.as_slice()
                    } else {
                        &[]
                    }
                }
                _ => &[],
            };
            let cause = crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability };
            let excluded = BTreeSet::new();
            for pz in put_zone_costs {
                let ids: Vec<ObjectId> = if pz.self_source {
                    let card = next
                        .window
                        .cards()
                        .get(source)
                        .ok_or(EffectError::InvalidCastResource)?;
                    let zone_ok = match pz.from_zone {
                        crate::activated::CostExileZone::Hand => {
                            card.zone() == ObjectZone::Hand(actor)
                        }
                        crate::activated::CostExileZone::Graveyard
                        | crate::activated::CostExileZone::GraveyardTopMatching => {
                            card.zone() == ObjectZone::Graveyard(actor)
                        }
                        crate::activated::CostExileZone::Battlefield => {
                            card.zone() == ObjectZone::Battlefield
                        }
                        crate::activated::CostExileZone::BattlefieldOrGraveyard => {
                            card.zone() == ObjectZone::Battlefield
                                || card.zone() == ObjectZone::Graveyard(actor)
                        }
                        crate::activated::CostExileZone::OutsideTheGame => {
                            card.zone() == ObjectZone::OutsideTheGame(actor)
                        }
                    };
                    if !zone_ok {
                        return Err(EffectError::InvalidCastResource);
                    }
                    vec![source]
                } else {
                    let n = usize::from(pz.count.get());
                    if sel_cursor.len() < n {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let (picked, rest) = sel_cursor.split_at(n);
                    sel_cursor = rest;
                    let eval_now = next.evaluated_characteristics_shared()?;
                    for &id in picked {
                        let card = next
                            .window
                            .cards()
                            .get(id)
                            .ok_or(EffectError::InvalidCastResource)?;
                        if pz.from_linked_exile {
                            if card.zone() != ObjectZone::Exile
                                || !next
                                    .characteristics
                                    .linked_exiles
                                    .get(&source)
                                    .is_some_and(|v| v.contains(&id))
                            {
                                return Err(EffectError::InvalidCastResource);
                            }
                        } else {
                            let expected_zone = match pz.from_zone {
                                crate::activated::CostExileZone::Hand => ObjectZone::Hand(actor),
                                crate::activated::CostExileZone::Graveyard
                                | crate::activated::CostExileZone::GraveyardTopMatching => {
                                    ObjectZone::Graveyard(actor)
                                }
                                crate::activated::CostExileZone::Battlefield => {
                                    ObjectZone::Battlefield
                                }
                                crate::activated::CostExileZone::OutsideTheGame => {
                                    ObjectZone::OutsideTheGame(actor)
                                }
                                crate::activated::CostExileZone::BattlefieldOrGraveyard => {
                                    if card.zone() != ObjectZone::Battlefield
                                        && card.zone() != ObjectZone::Graveyard(actor)
                                    {
                                        return Err(EffectError::InvalidCastResource);
                                    }
                                    card.zone()
                                }
                            };
                            if card.zone() != expected_zone {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                        if let Some(filter) = &pz.filter {
                            let subj = eval_now.get(id).ok_or(EffectError::InvalidCastResource)?;
                            if !next.matches_object_filter(
                                *filter,
                                subj,
                                actor,
                                Some(source),
                                &excluded,
                                &eval_now,
                            ) {
                                return Err(EffectError::InvalidCastResource);
                            }
                        }
                    }
                    picked.to_vec()
                };
                let pairs: Vec<(ObjectId, crate::object_identity::ObjectDestination)> =
                    ids.into_iter().map(|id| (id, pz.to_dest)).collect();
                let before = next.rules_snapshot(turn)?;
                let (window, movements) = next.window.pay_selected_activation_costs(
                    entry,
                    actor,
                    crate::program::ZoneActionKind::ExileCost,
                    &pairs,
                )?;
                next.window = window;
                if let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&entry) {
                    for m in &movements {
                        if m.after.zone() == ObjectZone::Exile {
                            payload.exiled_cost_objects.push(m.after.id());
                        }
                    }
                }
                let is_craft_exile = pz.from_zone
                    == crate::activated::CostExileZone::BattlefieldOrGraveyard
                    && pz.to_dest == crate::object_identity::ObjectDestination::Exile;
                next.emit_from(
                    cause.clone(),
                    &before,
                    turn,
                    &mut append,
                    |old, cur, ctrls| {
                        let mut occs: Vec<crate::occurrence::RulesOccurrence> = movements
                            .iter()
                            .map(|m| {
                                zone_occurrence_at(
                                    old,
                                    cur,
                                    m,
                                    crate::occurrence::ZoneReason::ExileCost,
                                    ctrls,
                                )
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        if is_craft_exile {
                            for m in &movements {
                                if m.before.zone() == ObjectZone::Battlefield {
                                    occs.push(
                                        crate::occurrence::RulesOccurrence::KeywordCostResolved {
                                            object: m.before.id(),
                                            player: actor,
                                            keyword: crate::program::KeywordCostKind::Craft,
                                            paid: true,
                                        },
                                    );
                                }
                            }
                        }
                        Ok(occs)
                    },
                )?;
            }
            cost_before = next.rules_snapshot(None)?;
        }
        let mut inline_counter_occurrence: Option<crate::occurrence::RulesOccurrence> = None;
        if let Some((kind, change, _)) =
            counter_cost_plan.filter(|(_, change, _)| *change != 0.into())
        {
            let inline_with_tap = matches!(
                selected.source_cost,
                SourceCost::Counter {
                    tap_source: true,
                    sacrifice_source: false,
                    ..
                }
            ) && matches!(
                kind,
                CounterKind::PlusOne | CounterKind::Charge | CounterKind::Suspect
            );
            match kind {
                CounterKind::PlusOne | CounterKind::MinusOne => {
                    let before = next.characteristics.counters(source);
                    let delta_counters = if kind == CounterKind::PlusOne {
                        crate::characteristics::PowerToughnessCounters {
                            plus_one: if change.is_positive() {
                                change.clone()
                            } else {
                                RulesInteger::from(0).minus(&change)
                            },
                            minus_one: 0.into(),
                        }
                    } else {
                        crate::characteristics::PowerToughnessCounters {
                            plus_one: 0.into(),
                            minus_one: if change.is_positive() {
                                change.clone()
                            } else {
                                RulesInteger::from(0).minus(&change)
                            },
                        }
                    };
                    if change.is_positive() {
                        // CR 122.6 / 614.16: Counter-placement replacement effects (e.g. Vizier of
                        // Remedies, Hardened Scales) apply to counters placed as activation costs.
                        let cost_eval = next.evaluated_characteristics_shared()?;
                        let tba_amt = next.apply_tba_counter_modifiers(
                            &cost_eval,
                            source,
                            kind,
                            change.clone(),
                        );
                        let source_ctrl = cost_eval
                            .get(source)
                            .and_then(|p| p.controller)
                            .unwrap_or(actor);
                        let modified_amt = if tba_amt.is_positive() {
                            next.apply_put_counters_event_replacement_with_actor(
                                &cost_eval,
                                Some(source),
                                source_ctrl,
                                Some(actor),
                                kind,
                                &tba_amt,
                                false,
                                crate::occurrence::EventCause::ActivatedAbilityCost {
                                    entry,
                                    ability,
                                },
                                &mut append,
                            )?
                            .unwrap_or_else(|| 0.into())
                        } else {
                            0.into()
                        };
                        if modified_amt.is_positive() {
                            let applied_counters = if kind == CounterKind::PlusOne {
                                crate::characteristics::PowerToughnessCounters {
                                    plus_one: modified_amt,
                                    minus_one: 0.into(),
                                }
                            } else {
                                crate::characteristics::PowerToughnessCounters {
                                    plus_one: 0.into(),
                                    minus_one: modified_amt,
                                }
                            };
                            next.characteristics
                                .place_counters(source, &applied_counters)?;
                            let after = next.characteristics.counters(source);
                            next.emit_from(
                                crate::occurrence::EventCause::ActivatedAbilityCost {
                                    entry,
                                    ability,
                                },
                                &cost_before,
                                None,
                                &mut append,
                                |previous, current, _| {
                                    Ok(vec![crate::occurrence::RulesOccurrence::CountersPlaced {
                                        object: source,
                                        before: before.clone(),
                                        added: applied_counters.clone(),
                                        after: after.clone(),
                                        before_appearance: Box::new(
                                            previous
                                                .appearance(source)
                                                .ok_or(EffectError::InconsistentProgram)?,
                                        ),
                                        after_appearance: Box::new(
                                            current
                                                .appearance(source)
                                                .ok_or(EffectError::InconsistentProgram)?,
                                        ),
                                    }])
                                },
                            )?;
                            cost_before = next.rules_snapshot(None)?;
                        }
                    } else {
                        let after = next
                            .characteristics
                            .take_power_toughness_counters(source, &delta_counters)
                            .map_err(|_| EffectError::InvalidCastResource)?;
                        let occurrence =
                            crate::occurrence::RulesOccurrence::PowerToughnessCountersRemoved {
                                object: source,
                                before,
                                after,
                            };
                        if inline_with_tap {
                            inline_counter_occurrence = Some(occurrence);
                        } else {
                            next.emit_from(
                                crate::occurrence::EventCause::ActivatedAbilityCost {
                                    entry,
                                    ability,
                                },
                                &cost_before,
                                None,
                                &mut append,
                                |_, _, _| Ok(vec![occurrence.clone()]),
                            )?;
                            cost_before = next.rules_snapshot(None)?;
                        }
                    }
                }
                _ => {
                    let effective_change = if change.is_positive() {
                        let cost_eval = next.evaluated_characteristics_shared()?;
                        let tba_amt = next.apply_tba_counter_modifiers(
                            &cost_eval,
                            source,
                            kind,
                            change.clone(),
                        );
                        let source_ctrl = cost_eval
                            .get(source)
                            .and_then(|p| p.controller)
                            .unwrap_or(actor);
                        if tba_amt.is_positive() {
                            next.apply_put_counters_event_replacement_with_actor(
                                &cost_eval,
                                Some(source),
                                source_ctrl,
                                Some(actor),
                                kind,
                                &tba_amt,
                                false,
                                crate::occurrence::EventCause::ActivatedAbilityCost {
                                    entry,
                                    ability,
                                },
                                &mut append,
                            )?
                            .unwrap_or_else(|| 0.into())
                        } else {
                            0.into()
                        }
                    } else {
                        change.clone()
                    };
                    if effective_change == 0.into() {
                        // Reduced to 0 by a replacement effect (CR 614.16); cost paid, no counters placed.
                    } else {
                        let counters = next
                            .characteristics
                            .named_permanent_counters_mut(kind)
                            .ok_or(EffectError::InconsistentProgram)?;
                        let before = counters.get(&source).cloned().unwrap_or_else(|| 0.into());
                        let after = before.plus(&effective_change);
                        if after < 0.into() {
                            return Err(EffectError::InvalidCastResource);
                        }
                        if after.is_positive() {
                            counters.insert(source, after.clone());
                            if kind.keyword_counter_ability().is_some() {
                                let _ = next
                                    .characteristics
                                    .refresh_keyword_counter_grant(entry, source, kind);
                            }
                        } else {
                            counters.remove(&source);
                            if kind.keyword_counter_ability().is_some() {
                                next.characteristics
                                    .clear_keyword_counter_grant(source, kind);
                            }
                        }
                        let occurrence = match kind {
                            CounterKind::Charge => {
                                crate::occurrence::RulesOccurrence::ChargeCountersChanged {
                                    object: source,
                                    before,
                                    after,
                                }
                            }
                            CounterKind::Suspect => {
                                crate::occurrence::RulesOccurrence::SuspectCountersChanged {
                                    object: source,
                                    before,
                                    after,
                                }
                            }
                            _ => crate::occurrence::RulesOccurrence::PermanentCounterChanged {
                                object: source,
                                kind,
                                before,
                                after,
                            },
                        };
                        if inline_with_tap {
                            inline_counter_occurrence = Some(occurrence);
                        } else {
                            next.emit_from(
                                crate::occurrence::EventCause::ActivatedAbilityCost {
                                    entry,
                                    ability,
                                },
                                &cost_before,
                                None,
                                &mut append,
                                |_, _, _| Ok(vec![occurrence.clone()]),
                            )?;
                            cost_before = next.rules_snapshot(None)?;
                        }
                    }
                }
            }
        }
        let extra_loyalty_delta =
            if loyalty_cost.is_some() && current.has_type(CardType::Planeswalker) {
                self.loyalty_cost_delta(&evaluated, actor)
            } else {
                0
            };
        let is_spark = !current.has_type(CardType::Planeswalker)
            && current.has_keyword(crate::characteristics::KeywordAbility::Spark);
        let loyalty_change = loyalty_cost.map(|cost| {
            let spark_kind = crate::effects::CounterKind::Custom(
                crate::effects::CustomCounterKey::from_label("spark").expect("valid label"),
            );
            let before = if is_spark {
                next.characteristics
                    .player_counters
                    .get(&spark_kind)
                    .and_then(|m| m.get(&actor))
                    .cloned()
                    .unwrap_or_else(|| 0.into())
            } else {
                next.characteristics
                    .loyalty
                    .get(&source)
                    .cloned()
                    .unwrap_or_else(|| 0.into())
            };
            let after = if let Some(x) = chosen_x.as_ref() {
                before.minus(x).plus(&i64::from(extra_loyalty_delta).into())
            } else {
                before.plus(&(i64::from(cost) + i64::from(extra_loyalty_delta)).into())
            };
            let value = if uses_extra_loyalty {
                next.characteristics
                    .extra_loyalty_used
                    .entry((source, actor))
                    .or_insert_with(|| 0.into())
            } else {
                next.characteristics
                    .loyalty_used
                    .entry(source)
                    .or_insert_with(|| 0.into())
            };
            *value = value.plus(&1.into());
            if current.has_type(CardType::Planeswalker) || is_spark {
                next.characteristics.loyalty_activators.insert(actor);
            }
            if is_spark {
                if after.is_positive() {
                    next.characteristics
                        .player_counters
                        .entry(spark_kind)
                        .or_default()
                        .insert(actor, after.clone());
                } else if let Some(m) = next.characteristics.player_counters.get_mut(&spark_kind) {
                    m.remove(&actor);
                }
            } else if after.is_positive() {
                next.characteristics.loyalty.insert(source, after.clone());
            } else {
                next.characteristics.loyalty.remove(&source);
            }
            (before, after)
        });
        let tapped_source = if selected.source_cost.taps_source_before_move() {
            next.turn_face_up_if_pending_before_event(
                source,
                crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability },
                &mut append,
            )?;
            let (window, tapped) = next.window.pay_announced_source_cost(
                entry,
                actor,
                source,
                SourceCost::Tap,
                false,
            )?;
            next.window = window;
            next.emit_from(
                crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability },
                &cost_before,
                None,
                &mut append,
                |_, _, _| {
                    Ok(vec![crate::occurrence::RulesOccurrence::StatusChange {
                        change: crate::object_identity::ObjectStatusChange {
                            before: card.clone(),
                            after: tapped.clone(),
                        },
                        reason: crate::occurrence::StatusReason::ActivatedAbilityCost,
                    }])
                },
            )?;
            cost_before = next.rules_snapshot(None)?;
            Some(tapped)
        } else {
            None
        };
        let selected_objects = match &origin {
            _ if matches!(selected.source_cost, SourceCost::Mill { .. }) => {
                let SourceCost::Mill { count, .. } = selected.source_cost else {
                    return Err(EffectError::InconsistentProgram);
                };
                let library = next.window.cards().library(actor);
                let needed = usize::from(count.get());
                if library.len() < needed {
                    return Err(EffectError::InvalidCastResource);
                }
                Some(library[..needed].to_vec())
            }
            ActivationOrigin::SelectedCost { objects, .. }
            | ActivationOrigin::SelectedCostWithTargets { objects, .. }
            | ActivationOrigin::SlotTargets { objects, .. }
            | ActivationOrigin::ModalWithCostObjects { objects, .. }
                if !matches!(selected.source_cost, SourceCost::TapPermanents { .. })
                    && (selected.source_cost.uses_selected_cost_origin()
                        || matches!(
                            selected.source_cost,
                            SourceCost::Discard {
                                mode: DiscardCostMode::WholeHand,
                                ..
                            } | SourceCost::GraveyardDiscard {
                                mode: DiscardCostMode::WholeHand,
                            }
                        )) =>
            {
                Some(objects.clone())
            }
            _ => None,
        };
        if selected.source_cost.sacrifices_source()
            && (evaluated.sacrifice_prohibited(source)
                || self.cost_sacrifice_prohibited(&evaluated, source))
        {
            return Err(EffectError::InvalidCastResource);
        }
        if ((selected.source_cost.exiles_source() && card.zone() == ObjectZone::Battlefield)
            || selected.source_cost.returns_source_to_hand())
            && current.cant_leave_battlefield
        {
            return Err(EffectError::InvalidCastResource);
        }
        if let Some(objects) = selected_objects {
            let (action, reason) = match selected.source_cost {
                SourceCost::Mill { .. } => (
                    crate::program::ZoneActionKind::MillCost,
                    crate::occurrence::ZoneReason::Mill { player: actor },
                ),
                SourceCost::Discard { .. } | SourceCost::GraveyardDiscard { .. } => (
                    crate::program::ZoneActionKind::DiscardCost,
                    crate::occurrence::ZoneReason::Discard { player: actor },
                ),
                SourceCost::ExileGraveyard { .. } | SourceCost::GraveyardExileOther { .. } => (
                    crate::program::ZoneActionKind::ExileCost,
                    crate::occurrence::ZoneReason::ExileCost,
                ),
                _ => (
                    crate::program::ZoneActionKind::SacrificeCost,
                    crate::occurrence::ZoneReason::SacrificeCost,
                ),
            };
            if action == crate::program::ZoneActionKind::SacrificeCost
                && objects.iter().any(|&id| {
                    evaluated.sacrifice_prohibited(id)
                        || self.cost_sacrifice_prohibited(&evaluated, id)
                })
            {
                return Err(EffectError::InvalidCastResource);
            }
            let mut batch =
                next.begin_zone_replacements(zone_replacement::AuthorizedZoneBatch {
                    cause: crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability },
                    action,
                    intents: objects
                        .iter()
                        .map(|id| zone_replacement::ZoneMoveIntent {
                            before: *id,
                            reason,
                        })
                        .collect(),
                })?;
            batch.progress(next.revision)?;
            let activation = AbilityActivationRecord {
                granting_effect,
                entry,
                ability,
                controller: actor,
                source: card.clone(),
                source_cost: selected.source_cost,
                resulting_source: source,
            };
            let receipt = ManaPaymentRecord {
                from_lots: payment
                    .as_ref()
                    .map_or_else(Default::default, |allocation| allocation.from_lots.clone()),
                source: entry,
                payer: actor,
                cost: quoted.clone(),
                spend: spend.clone(),
                restricted_mana: restricted.to_vec(),
            };
            next.pending_work = Some(PendingWork::SelectedActivationCost(Box::new(
                selected_activation_cost::SelectedActivationCostWork {
                    batch,
                    objects,
                    graveyard_orders: BTreeMap::new(),
                    owner: selected_activation_cost::SelectedActivationOwner::Permanent(Box::new(
                        activation.clone(),
                    )),
                    receipt: receipt.clone(),
                    action,
                },
            )));
            let (mut state, _, more) = next.progress_selected_activation_cost(turn)?.into_parts();
            append.append(more);
            let pending = state.has_deferred_payment();
            let (receipt, activation) = match state.take_completed_deferred_receipts() {
                Some((receipt, Some(activation))) => (receipt, activation),
                _ => (receipt, activation),
            };
            return Ok(AbilityActivationTransition::new(
                state,
                crate::activated::AbilityActivationResult {
                    pending,
                    activation,
                    payment: receipt,
                },
                append,
            ));
        }
        let mut madness = selected.source_cost.discards_source()
            && next
                .copiable_program(source)
                .is_some_and(|p| p.madness.is_some());
        let mut sacrifice_destination = None;
        if (selected.source_cost.sacrifices_source()
            || selected.source_cost.exiles_source()
            || selected.source_cost.discards_source())
            && !next.zone_replacement_sources()?.sources.is_empty()
        {
            let cause = crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability };
            let exiling = selected.source_cost.exiles_source();
            let discarding = selected.source_cost.discards_source();
            let action = if exiling {
                crate::program::ZoneActionKind::ExileCost
            } else if discarding {
                crate::program::ZoneActionKind::DiscardCost
            } else {
                crate::program::ZoneActionKind::SacrificeCost
            };
            let reason = match selected.source_cost {
                SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling) => {
                    crate::occurrence::ZoneReason::CycleDiscard { player: actor }
                }
                SourceCost::HandDiscardSelf(HandDiscardKeyword::Transmute) => {
                    crate::occurrence::ZoneReason::TransmuteDiscard { player: actor }
                }
                SourceCost::HandDiscardSelf(_) => {
                    crate::occurrence::ZoneReason::Discard { player: actor }
                }
                _ if exiling => crate::occurrence::ZoneReason::ExileCost,
                _ => crate::occurrence::ZoneReason::SacrificeCost,
            };
            let mut batch =
                next.begin_zone_replacements(zone_replacement::AuthorizedZoneBatch {
                    cause,
                    action,
                    intents: vec![zone_replacement::ZoneMoveIntent {
                        before: source,
                        reason,
                    }],
                })?;
            if batch.progress(next.revision)?.is_some() {
                let activation = AbilityActivationRecord {
                    granting_effect,
                    entry,
                    ability,
                    controller: actor,
                    source: card.clone(),
                    source_cost: selected.source_cost,
                    resulting_source: source,
                };
                let receipt = ManaPaymentRecord {
                    from_lots: payment
                        .as_ref()
                        .map_or_else(Default::default, |allocation| allocation.from_lots.clone()),
                    source: entry,
                    payer: actor,
                    cost: quoted.clone(),
                    spend: spend.clone(),
                    restricted_mana: restricted.to_vec(),
                };
                next.pending_work =
                    Some(PendingWork::ActivationCost(Box::new(ActivationCostWork {
                        batch,
                        activation: activation.clone(),
                        movement_before: tapped_source.clone().unwrap_or_else(|| card.clone()),
                        receipt: receipt.clone(),
                    })));
                return Ok(AbilityActivationTransition::new(
                    next,
                    crate::activated::AbilityActivationResult {
                        pending: true,
                        activation,
                        payment: receipt,
                    },
                    append,
                ));
            }
            if discarding {
                madness = batch.used_madness(source);
            }
            sacrifice_destination = Some(batch.destination(source)?);
        }
        let (window, source_after) = if selected.source_cost.power_cost().is_some()
            || selected.source_cost == SourceCost::None
            || matches!(
                selected.source_cost,
                SourceCost::PayLife {
                    tap_source: false,
                    sacrifice: None,
                    ..
                } | SourceCost::GenericX {
                    tap_source: false,
                    ..
                } | SourceCost::PayEnergy {
                    tap_source: false,
                    ..
                } | SourceCost::GraveyardPayLife { .. }
                    | SourceCost::GraveyardSelf { .. }
            ) {
            (next.window.clone(), card.clone())
        } else if let Some(destination) = sacrifice_destination {
            next.window.pay_announced_source_to(
                entry,
                actor,
                source,
                destination
                    .physical(None)
                    .ok_or(EffectError::InconsistentProgram)?,
            )?
        } else {
            let step_cost = if selected.source_cost.sacrifices_source() {
                SourceCost::Sacrifice
            } else if selected.source_cost.exiles_source() {
                SourceCost::Exile {
                    tap_source: false,
                    from_graveyard: selected.source_cost.is_from_graveyard(),
                }
            } else if selected.source_cost.returns_source_to_hand() {
                SourceCost::ReturnSelfToHand { tap_source: false }
            } else {
                selected.source_cost
            };
            if step_cost.taps_source() {
                next.turn_face_up_if_pending_before_event(
                    source,
                    crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                    crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability },
                    &mut append,
                )?;
            }
            next.window.pay_announced_source_cost_with_permission(
                entry,
                actor,
                source,
                step_cost,
                madness,
                restriction.as_ref(),
            )?
        };
        next.window = window;
        if selected.source_cost.sacrifices_source()
            && let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&entry)
        {
            payload.sacrificed_cost_objects.push(source_after.id());
        }
        if selected.source_cost.exiles_source()
            && source_after.zone() == ObjectZone::Exile
            && let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&entry)
        {
            payload.exiled_cost_objects.push(source_after.id());
        }
        let returned = if let Some((object, defender)) = returned_attacker {
            next.window.note_attacking_defender(entry, defender)?;
            let (changed, before, after) = next.window.pay_cast_resource(
                entry,
                crate::mana::CastResource::Sneak(object),
                false,
            )?;
            next.window = changed;
            Some(crate::object_identity::ObjectMovement { before, after })
        } else {
            None
        };
        let cost_taps = if let ActivationOrigin::Contributors(mut objects)
        | ActivationOrigin::SelectedCost { mut objects, .. }
        | ActivationOrigin::SelectedCostWithTargets { mut objects, .. }
        | ActivationOrigin::SlotTargets { mut objects, .. }
        | ActivationOrigin::ModalWithCostObjects { mut objects, .. } = origin
            && (selected.source_cost.power_cost().is_some()
                || matches!(selected.source_cost, SourceCost::TapPermanents { .. })
                || (restriction
                    .as_ref()
                    .and_then(|r| r.tap_to_pay_mana_filter())
                    .is_some()
                    && !objects.is_empty()))
        {
            if matches!(
                selected.source_cost,
                SourceCost::TapPermanents {
                    tap_source: true,
                    ..
                }
            ) {
                objects.push(source);
            }
            let counter_cost = if let Some((kind, _)) = selected.source_cost.power_cost()
                && (pay_with_counter
                    || self
                        .validate_normal_power_contributors(
                            selected.source_cost,
                            source,
                            actor,
                            &objects,
                            &evaluated,
                            turn,
                        )
                        .is_err())
            {
                Some(
                    next.matching_alternative_power_cost(kind, source, actor, &objects, &evaluated)
                        .ok_or(EffectError::InvalidPowerContributors)?,
                )
            } else {
                None
            };
            if let Some((counter_kind, amount)) = counter_cost {
                let target = objects[0];
                let remove_amt = RulesInteger::from(i64::from(amount));
                if matches!(
                    counter_kind,
                    crate::effects::CounterKind::PlusOne | crate::effects::CounterKind::MinusOne
                ) {
                    let delta = crate::characteristics::PowerToughnessCounters {
                        plus_one: if counter_kind == crate::effects::CounterKind::PlusOne {
                            remove_amt.clone()
                        } else {
                            0.into()
                        },
                        minus_one: if counter_kind == crate::effects::CounterKind::MinusOne {
                            remove_amt.clone()
                        } else {
                            0.into()
                        },
                    };
                    next.characteristics
                        .take_power_toughness_counters(target, &delta)
                        .map_err(|_| EffectError::InconsistentProgram)?;
                } else if let Some(map) = next
                    .characteristics
                    .named_permanent_counters_mut(counter_kind)
                {
                    let cur = map.get(&target).cloned().unwrap_or_else(|| 0.into());
                    let after = cur.minus(&remove_amt).max(0.into());
                    if after.is_positive() {
                        map.insert(target, after);
                        if counter_kind.keyword_counter_ability().is_some() {
                            let _ = next.characteristics.refresh_keyword_counter_grant(
                                entry,
                                target,
                                counter_kind,
                            );
                        }
                    } else {
                        map.remove(&target);
                        if counter_kind.keyword_counter_ability().is_some() {
                            next.characteristics
                                .clear_keyword_counter_grant(target, counter_kind);
                        }
                    }
                }
                Vec::new()
            } else {
                if objects.iter().any(|id| {
                    evaluated
                        .get(*id)
                        .is_some_and(|o| o.cant_become_tapped_except_attacking)
                }) {
                    return Err(EffectError::CreatureTapRestricted);
                }
                let (window, taps) = next.window.pay_power_contributors(entry, &objects)?;
                next.window = window;
                taps
            }
        } else {
            Vec::new()
        };
        if selected.source_cost.exiles_source()
            && source_after.zone() == ObjectZone::Exile
            && let Some(StackPayload::Instructions(payload)) = next.payloads.get_mut(&entry)
        {
            payload.exiled_source_object = Some(source_after.id());
        }
        let activation = AbilityActivationRecord {
            granting_effect,
            entry,
            ability,
            controller: actor,
            source: card.clone(),
            source_cost: selected.source_cost,
            resulting_source: source_after.id(),
        };
        let receipt = ManaPaymentRecord {
            from_lots: payment
                .as_ref()
                .map_or_else(Default::default, |allocation| allocation.from_lots.clone()),
            source: entry,
            payer: actor,
            cost: quoted,
            spend,
            restricted_mana: restricted.to_vec(),
        };
        {
            let mut counts: [RulesInteger; 6] =
                [0.into(), 0.into(), 0.into(), 0.into(), 0.into(), 0.into()];
            let mut tally = |mt: ManaType, amt: &RulesInteger| match mt {
                ManaType::White => counts[0] = counts[0].plus(amt),
                ManaType::Blue => counts[1] = counts[1].plus(amt),
                ManaType::Black => counts[2] = counts[2].plus(amt),
                ManaType::Red => counts[3] = counts[3].plus(amt),
                ManaType::Green => counts[4] = counts[4].plus(amt),
                ManaType::Colourless => counts[5] = counts[5].plus(amt),
            };
            for s in &receipt.spend {
                tally(s.mana_type, &s.amount);
            }
            for s in &receipt.restricted_mana {
                tally(s.mana_type, &s.amount);
            }
            const NAMES: [&str; 6] = [
                "act_mana_W",
                "act_mana_U",
                "act_mana_B",
                "act_mana_R",
                "act_mana_G",
                "act_mana_C",
            ];
            for (name, count) in NAMES.iter().zip(counts) {
                next.state_tracks.set(
                    crate::toolbox::StateTrackKey::Object(source_after.id(), (*name).to_owned()),
                    crate::toolbox::StateTrackValue::Int(count),
                );
            }
        }
        let activation_chosen_x = next
            .window
            .entries()
            .iter()
            .find(|e| e.id() == entry)
            .and_then(|e| e.chosen_x().cloned());
        next.emit_from(
            crate::occurrence::EventCause::ActivatedAbilityCost { entry, ability },
            &cost_before,
            None,
            &mut append,
            |previous, current, controllers| {
                let cost = selected.source_cost;
                if matches!(
                    cost,
                    SourceCost::SacrificeSelected { .. }
                        | SourceCost::Discard { .. }
                        | SourceCost::GraveyardDiscard { .. }
                        | SourceCost::ExileGraveyard { .. }
                        | SourceCost::GraveyardExileOther { .. }
                        | SourceCost::Mill { .. }
                        | SourceCost::PayLife {
                            sacrifice: Some(_),
                            ..
                        }
                ) {
                    return Err(EffectError::InconsistentProgram);
                }
                if cost.is_ninjutsu() {
                    return Ok(vec![zone_occurrence_at(
                        previous,
                        current,
                        returned.as_ref().ok_or(EffectError::InconsistentProgram)?,
                        crate::occurrence::ZoneReason::ReturnToOwnersHand,
                        controllers,
                    )?]);
                }
                if cost.power_cost().is_some() || matches!(cost, SourceCost::TapPermanents { .. }) {
                    return Ok(occurrence_flow::status_occurrences(
                        cost_taps,
                        crate::occurrence::StatusReason::ActivatedAbilityCost,
                    ));
                }
                if cost.sacrifices_source() || cost.exiles_source() || cost.discards_source() {
                    let is_cycling = matches!(
                        cost,
                        SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
                    );
                    let reason = match cost {
                        SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling) => {
                            crate::occurrence::ZoneReason::CycleDiscard { player: actor }
                        }
                        SourceCost::HandDiscardSelf(HandDiscardKeyword::Transmute) => {
                            crate::occurrence::ZoneReason::TransmuteDiscard { player: actor }
                        }
                        SourceCost::HandDiscardSelf(_) => {
                            crate::occurrence::ZoneReason::Discard { player: actor }
                        }
                        SourceCost::Exile { .. } => crate::occurrence::ZoneReason::ExileCost,
                        _ => crate::occurrence::ZoneReason::SacrificeCost,
                    };
                    let mut occ = occurrence_flow::madness_replaced(
                        zone_occurrence_at(
                            previous,
                            current,
                            &crate::object_identity::ObjectMovement {
                                before: tapped_source
                                    .clone()
                                    .unwrap_or_else(|| activation.source.clone()),
                                after: source_after.clone(),
                            },
                            reason,
                            controllers,
                        )?,
                        madness,
                    );
                    if is_cycling
                        && let Some(ref x) = activation_chosen_x
                        && let crate::occurrence::RulesOccurrence::ZoneChange(ref mut zc) = occ
                    {
                        zc.before.spell_x = Some(x.clone());
                    }
                    return Ok(vec![occ]);
                }
                if cost.returns_source_to_hand() {
                    return Ok(vec![zone_occurrence_at(
                        previous,
                        current,
                        &crate::object_identity::ObjectMovement {
                            before: tapped_source
                                .clone()
                                .unwrap_or_else(|| activation.source.clone()),
                            after: source_after.clone(),
                        },
                        crate::occurrence::ZoneReason::ReturnToOwnersHand,
                        controllers,
                    )?]);
                }
                if cost.taps_source() || cost.untaps_source() {
                    let mut out = vec![crate::occurrence::RulesOccurrence::StatusChange {
                        change: crate::object_identity::ObjectStatusChange {
                            before: activation.source.clone(),
                            after: source_after.clone(),
                        },
                        reason: crate::occurrence::StatusReason::ActivatedAbilityCost,
                    }];
                    if let Some(occurrence) = inline_counter_occurrence.clone() {
                        out.push(occurrence);
                    }
                    return Ok(out);
                }
                Ok(loyalty_change
                    .filter(|(before, after)| before != after)
                    .map(|(before, after)| {
                        crate::occurrence::RulesOccurrence::LoyaltyCountersChanged {
                            object: source,
                            before,
                            after,
                        }
                    })
                    .into_iter()
                    .collect())
            },
        )?;
        if next.linked_return_work.is_some() {
            next.deferred_activation = Some(DeferredActivation {
                activation: activation.clone(),
                receipt: receipt.clone(),
            });
            return Ok(AbilityActivationTransition::new(
                next,
                crate::activated::AbilityActivationResult {
                    pending: true,
                    activation,
                    payment: receipt,
                },
                append,
            ));
        }
        next.debit_mana_at_cut(&receipt, false, None, &mut append)?;
        let complete = next.rules_snapshot(None)?;
        let modal_choice =
            next.record_modal_choice_if_any(entry, actor, Some(activation.source.id()));
        next.emit_from(
            crate::occurrence::EventCause::ActivatedAbilityCompleted { entry, ability },
            &complete,
            None,
            &mut append,
            |_, _, _| {
                let mut events = if is_mana_ability_body {
                    let mut evs = vec![crate::occurrence::RulesOccurrence::ManaAbility {
                        source: activation.source.clone(),
                        ability: crate::mana::ManaAbilityRef::Printed(crate::mana::ManaAbilityId(
                            ability.0,
                        )),
                        controller: actor,
                    }];
                    if restriction
                        .as_ref()
                        .is_some_and(crate::activated::ActivationRestriction::is_exhaust_keyword)
                    {
                        evs.push(crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                            player: actor,
                            action: crate::program::PlayerTriggerAction::Exhausted,
                        });
                    }
                    evs
                } else {
                    vec![crate::occurrence::RulesOccurrence::ActivatedAbility {
                        entry,
                        source: activation.source.clone(),
                        ability,
                    }]
                };
                if let Some(choice) = modal_choice {
                    events.push(choice);
                }
                if selected_targets_at_random {
                    events.push(crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                        player: actor,
                        action: crate::program::PlayerTriggerAction::SelectedTargetsAtRandom,
                    });
                }
                Ok(events)
            },
        )?;
        if is_mana_ability_body {
            next.window = next
                .window
                .promote_top_to_immediate_mana_resolution(next.window.revision(), entry)?;
        }
        Ok(AbilityActivationTransition::new(
            next,
            crate::activated::AbilityActivationResult {
                pending: false,
                activation,
                payment: receipt,
            },
            append,
        ))
    }

    // Public-to-module wrapper preserving the existing signature for sibling callers such as mana_activation.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_activation_restriction(
        &self,
        restriction: &crate::activated::ActivationRestriction,
        actor: SeatId,
        source: ObjectId,
        card: &GameObject,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
        turn: Option<&TurnScheduler>,
        exhausted_id: &ActivationInstance,
    ) -> Result<(), EffectError> {
        self.check_activation_restriction_with_x(
            restriction,
            actor,
            source,
            card,
            evaluated,
            turn,
            exhausted_id,
            None,
            false,
            None,
        )
    }

    // Recursive helper forwards activation context references rather than cloning into a wrapper struct.
    #[allow(clippy::too_many_arguments)]
    fn check_activation_restriction_with_x(
        &self,
        restriction: &crate::activated::ActivationRestriction,
        actor: SeatId,
        source: ObjectId,
        _card: &GameObject,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
        turn: Option<&TurnScheduler>,
        exhausted_id: &ActivationInstance,
        chosen_x: Option<&RulesInteger>,
        defer_x_nonzero: bool,
        origin_target: Option<TargetRef>,
    ) -> Result<(), EffectError> {
        use crate::activated::ActivationRestriction;
        match restriction {
            ActivationRestriction::OwnTurnBeforeAttackers => {
                let turn = turn.ok_or(TimingError::TurnRequired)?;
                if !self.is_active_seat(actor) {
                    return Err(TimingError::NotActivePlayer.into());
                }
                if !matches!(
                    turn.position().step,
                    crate::turn::Step::Untap
                        | crate::turn::Step::Upkeep
                        | crate::turn::Step::Draw
                        | crate::turn::Step::PrecombatMain
                        | crate::turn::Step::BeginningCombat
                ) {
                    return Err(TimingError::BeforeAttackersRequired.into());
                }
            }
            ActivationRestriction::MaxPerTurn(limit)
                if self
                    .activated_this_turn
                    .get(exhausted_id)
                    .copied()
                    .unwrap_or(0)
                    >= *limit =>
            {
                return Err(EffectError::ActivationConditionNotMet);
            }
            ActivationRestriction::MaxPerTurnValue(expr) => {
                let limit = if expr.is_world_evaluable() {
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: turn.map(|t| t.position().step).or(self.current_step),
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &evaluated.objects,
                        source,
                        controller: actor,
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    crate::characteristics::eval_world_value_expr(&ctx, expr)
                } else {
                    self.resolve_value_expr_with_source(
                        actor,
                        expr,
                        self.resolution_cursor(),
                        Some(source),
                    )?
                };
                let used = RulesInteger::from(i64::from(
                    self.activated_this_turn
                        .get(exhausted_id)
                        .copied()
                        .unwrap_or(0),
                ));
                if !limit.is_positive() || used >= limit {
                    return Err(EffectError::ActivationConditionNotMet);
                }
            }
            ActivationRestriction::Sorcery => {
                let ignore_sorcery = evaluated.objects.values().any(|perm| {
                    perm.zone == ObjectZone::Battlefield
                        && perm.controller.is_some_and(|rule_ctrl| {
                            perm.active_battlefield_rules().any(|ab| {
                                matches!(
                                    ab,
                                    crate::characteristics::StaticContinuousAbility::Modifier {
                                        rule: crate::characteristics::StaticModifierRule::IgnoreSorceryActivationRestriction { player },
                                        ..
                                    } if match player {
                                        crate::program::PlayerRelation::Controller => rule_ctrl == actor,
                                        crate::program::PlayerRelation::Opponent => self
                                            .opponents_of(rule_ctrl)
                                            .is_ok_and(|ops| ops.contains(&actor)),
                                        crate::program::PlayerRelation::OtherPlayer => rule_ctrl != actor,
                                        crate::program::PlayerRelation::AnyParticipant => true,
                                    }
                                )
                            })
                        })
                });
                if !ignore_sorcery {
                    validate_main_phase(&self.window, turn, actor)?;
                }
            }
            ActivationRestriction::DuringYourTurn if !self.is_active_seat(actor) => {
                return Err(TimingError::NotActivePlayer.into());
            }
            ActivationRestriction::Exhaust
                if self.characteristics.exhausted.contains(exhausted_id) =>
            {
                let bypass = evaluated.objects.values().any(|permanent| {
                    permanent.zone == ObjectZone::Battlefield
                        && permanent.controller == Some(actor)
                        && permanent.has_battlefield_rule(|rule| {
                            let crate::characteristics::StaticContinuousAbility::Modifier {
                                id,
                                rule: crate::characteristics::StaticModifierRule::ActivateExhaustAsThoughNotActivated,
                            } = rule
                            else {
                                return false;
                            };
                            permanent
                                .printed_text
                                .static_conditions
                                .get(id)
                                .is_none_or(|cond| {
                                    let wctx = crate::characteristics::WorldEvalCtx {
                                        active_player: self.window.active_player(),
                                        step: turn.map(|t| t.position().step).or(self.current_step),
                                        participants: self.window.participants(),
                                        life: Some(&self.life),
                                        combat: self.combat.as_ref(),
                                        cards: self.window.cards(),
                                        programs: &self.programs,
                                        state: &self.characteristics,
                                        objects: &evaluated.objects,
                                        source: permanent.object,
                                        controller: actor,
                                        name_rules: &self.name_rules,
                                        trigger_subject: None,
                                        related_player: None,
                                        defending_player: None,
                                        mana: Some(&self.mana),
                                    };
                                    crate::characteristics::eval_world_condition_expr(&wctx, cond)
                                })
                        })
                });
                if !bypass {
                    return Err(EffectError::AlreadyExhausted);
                }
            }
            ActivationRestriction::PowerUp => {
                let used = self
                    .characteristics
                    .power_up_activations
                    .get(exhausted_id)
                    .copied()
                    .unwrap_or_else(|| {
                        u32::from(self.characteristics.exhausted.contains(exhausted_id))
                    });
                let extra = evaluated
                    .get(source)
                    .map_or(0, |view| view.extra_power_up_activations);
                let limit = 1u32.saturating_add(extra);
                if used >= limit {
                    return Err(EffectError::AlreadyExhausted);
                }
            }
            ActivationRestriction::Condition(cond) => {
                let defending_player = self.combat.as_ref().and_then(|combat| {
                    combat
                        .attacker(source)
                        .map(|a| a.defender())
                        .or_else(|| combat.attackers().next().map(|a| a.defender()))
                });
                let met = if cond.is_world_evaluable() {
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: turn.map(|t| t.position().step).or(self.current_step),
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &evaluated.objects,
                        source,
                        controller: actor,
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: None,
                        defending_player,
                        mana: Some(&self.mana),
                    };
                    crate::characteristics::eval_world_condition_expr(&ctx, cond)
                } else {
                    let step = turn.map(|t| t.position().step).or(self.current_step);
                    self.eval_condition_expr_with_source(
                        actor,
                        None,
                        cond,
                        None,
                        Some(source),
                        step,
                    )?
                };
                if !met {
                    return Err(EffectError::ActivationConditionNotMet);
                }
            }
            ActivationRestriction::XNonZero
                if !defer_x_nonzero && !chosen_x.is_some_and(RulesInteger::is_positive) =>
            {
                return Err(EffectError::ActivationConditionNotMet);
            }
            ActivationRestriction::XEqualsAnyOpponentValue(expr) => {
                let x = chosen_x.cloned().unwrap_or_else(|| RulesInteger::from(0));
                let mut matched = false;
                for &seat in self.window.participants() {
                    if seat == actor {
                        continue;
                    }
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: turn.map(|t| t.position().step).or(self.current_step),
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &evaluated.objects,
                        source,
                        controller: seat,
                        name_rules: &self.name_rules,
                        trigger_subject: None,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    if crate::characteristics::eval_world_value_expr(&ctx, expr) == x {
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    return Err(EffectError::ActivationConditionNotMet);
                }
            }
            ActivationRestriction::XEqualsTargetManaValue { multiplier } => {
                let x = chosen_x.cloned().unwrap_or_else(|| RulesInteger::from(0));
                let mv = match origin_target {
                    Some(TargetRef::Stack(entry_id)) => self.entry_spell_mana_value(entry_id),
                    Some(TargetRef::Object(obj_id)) => {
                        evaluated.get(obj_id).map(|o| o.defined.mana_value.clone())
                    }
                    _ => None,
                };
                let Some(mv) = mv else {
                    return Err(EffectError::ActivationConditionNotMet);
                };
                let expected = mv.times(&RulesInteger::from(i64::from(*multiplier)));
                if x != expected {
                    return Err(EffectError::ActivationConditionNotMet);
                }
            }
            ActivationRestriction::Boast => {
                if !self.triggers.attacked_this_turn(source) {
                    return Err(EffectError::ActivationConditionNotMet);
                }
                let max_boast = self.boast_activation_limit(source, evaluated);
                if self
                    .activated_this_turn
                    .get(exhausted_id)
                    .copied()
                    .unwrap_or(0)
                    >= max_boast
                {
                    return Err(EffectError::ActivationConditionNotMet);
                }
            }
            ActivationRestriction::All(items) => {
                for item in items {
                    self.check_activation_restriction_with_x(
                        item,
                        actor,
                        source,
                        _card,
                        evaluated,
                        turn,
                        exhausted_id,
                        chosen_x,
                        defer_x_nonzero,
                        origin_target,
                    )?;
                }
            }
            ActivationRestriction::TabletopHonorTimeOfDay { daytime } => {
                let is_day = self.tabletop_honor_daytime.unwrap_or(!matches!(
                    self.day_night(),
                    crate::day_night::DayNight::Night
                ));
                if is_day != *daytime {
                    return Err(EffectError::ActivationConditionNotMet);
                }
            }
            ActivationRestriction::AnyPlayer
            | ActivationRestriction::OnlyOpponents
            | ActivationRestriction::OnlyFromExile
            | ActivationRestriction::OnlyFromCommandZone
            | ActivationRestriction::OnlyFromHand
            | ActivationRestriction::AnyZone
            | ActivationRestriction::OnlyFromStack
            | ActivationRestriction::AnywhereAnytime
            | ActivationRestriction::Instant
            | ActivationRestriction::OnlyPlayer(_)
            | ActivationRestriction::DiscountLegendaryCreaturesAndPlaneswalkers
            | ActivationRestriction::OnlySpendManaType(_)
            | ActivationRestriction::OnlySpendEntryChosenColor
            | ActivationRestriction::MaxPerTurn(_)
            | ActivationRestriction::DuringYourTurn
            | ActivationRestriction::Exhaust
            | ActivationRestriction::ExtraGenericMana(_)
            | ActivationRestriction::TapToPayMana(_)
            | ActivationRestriction::XNonZero
            | ActivationRestriction::CantBeCopied => {}
        }
        Ok(())
    }
}

fn collect_only_spend_mana_types(
    restriction: &crate::activated::ActivationRestriction,
    entry_chosen_color: Option<ManaType>,
    out: &mut Vec<ManaType>,
) {
    match restriction {
        crate::activated::ActivationRestriction::OnlySpendManaType(mt) => out.push(*mt),
        crate::activated::ActivationRestriction::OnlySpendEntryChosenColor => {
            if let Some(mt) = entry_chosen_color {
                out.push(mt);
            }
        }
        crate::activated::ActivationRestriction::All(items) => {
            for item in items {
                collect_only_spend_mana_types(item, entry_chosen_color, out);
            }
        }
        _ => {}
    }
}

fn restriction_has_x_nonzero(restriction: &crate::activated::ActivationRestriction) -> bool {
    match restriction {
        crate::activated::ActivationRestriction::XNonZero => true,
        crate::activated::ActivationRestriction::All(items) => {
            items.iter().any(restriction_has_x_nonzero)
        }
        _ => false,
    }
}

fn extra_cost_requires_explicit_x(cost: &crate::activated::ExtraActivationCost) -> bool {
    use crate::activated::ExtraActivationCost;
    match cost {
        ExtraActivationCost::SacrificeAnyNumber(_) | ExtraActivationCost::ExileAnyNumber { .. } => {
            false
        }
        ExtraActivationCost::Either(a, b) => {
            extra_cost_requires_explicit_x(a) && extra_cost_requires_explicit_x(b)
        }
        other => other.uses_chosen_x(),
    }
}

impl EffectWindow {
    pub(super) fn static_player_relation_matches(
        &self,
        relation: crate::program::PlayerRelation,
        rule_ctrl: SeatId,
        actor: SeatId,
    ) -> bool {
        match relation {
            crate::program::PlayerRelation::Controller => actor == rule_ctrl,
            crate::program::PlayerRelation::Opponent => self
                .opponents_of(rule_ctrl)
                .is_ok_and(|ops| ops.contains(&actor)),
            crate::program::PlayerRelation::OtherPlayer => actor != rule_ctrl,
            crate::program::PlayerRelation::AnyParticipant => true,
        }
    }

    /// Sum signed additional loyalty cost deltas from active static rules for `actor`
    /// (CR 606.4, e.g. Carth the Lion).
    fn loyalty_cost_delta(&self, evaluated: &EvaluatedCharacteristics, actor: SeatId) -> i32 {
        let mut total: i32 = 0;
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ActivatedAbilityCost {
                            scope: crate::characteristics::ActivatedCostScope::Loyalty,
                            controller,
                            loyalty_delta,
                            ..
                        },
                    ..
                } = ab
                    && *loyalty_delta != 0
                    && self.static_player_relation_matches(*controller, perm_ctrl, actor)
                {
                    total = total.saturating_add(i32::from(*loyalty_delta));
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::ActivatedAbilityCost {
                        scope: crate::characteristics::ActivatedCostScope::Loyalty,
                        controller,
                        loyalty_delta,
                        ..
                    },
                ..
            }) = self.active_temporary_static(active, evaluated)
                && *loyalty_delta != 0
                && self.static_player_relation_matches(*controller, active.controller, actor)
            {
                total = total.saturating_add(i32::from(*loyalty_delta));
            }
        }
        total
    }

    /// Maximum boast activations permitted this turn for `source` (CR 702.142, e.g. Birgi).
    fn boast_activation_limit(&self, source: ObjectId, evaluated: &EvaluatedCharacteristics) -> u8 {
        let doubled = evaluated.objects.values().any(|perm| {
            if perm.zone != ObjectZone::Battlefield {
                return false;
            }
            let Some(perm_ctrl) = perm.controller else {
                return false;
            };
            if !self.is_active_seat(perm_ctrl) {
                return false;
            }
            perm.active_battlefield_rules().any(|ab| {
                matches!(
                    ab,
                    crate::characteristics::StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::TwiceLoyaltyPerTurn {
                            boast_selector: Some(sel),
                            ..
                        },
                        ..
                    } if crate::characteristics::selector_matches_permanent_with_state(
                        self.window.cards(),
                        evaluated,
                        perm.object,
                        perm_ctrl,
                        sel,
                        source,
                        &self.name_rules,
                        Some(&self.characteristics),
                    )
                )
            })
        }) || self.temporary_rules.iter().any(|active| {
            self.is_active_seat(active.controller)
                && matches!(
                    self.active_temporary_static(active, evaluated),
                    Some(crate::characteristics::StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::TwiceLoyaltyPerTurn {
                            boast_selector: Some(sel),
                            ..
                        },
                        ..
                    }) if crate::characteristics::selector_matches_permanent_with_state(
                        self.window.cards(),
                        evaluated,
                        active.source_object.unwrap_or(ObjectId::SENTINEL),
                        active.controller,
                        sel,
                        source,
                        &self.name_rules,
                        Some(&self.characteristics),
                    )
                )
        });
        if doubled { 2 } else { 1 }
    }

    pub(super) fn activation_player_condition_matches(
        &self,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
        rule_source: ObjectId,
        rule_controller: SeatId,
        actor: SeatId,
        player_condition: Option<&crate::program::ResolutionCondition>,
    ) -> bool {
        player_condition.is_none_or(|cond| {
            let ctx = crate::characteristics::WorldEvalCtx {
                active_player: self.window.active_player(),
                step: self.current_step,
                participants: self.window.participants(),
                life: Some(&self.life),
                combat: self.combat.as_ref(),
                cards: self.window.cards(),
                programs: &self.programs,
                state: &self.characteristics,
                objects: &evaluated.objects,
                source: rule_source,
                controller: rule_controller,
                name_rules: &self.name_rules,
                trigger_subject: None,
                related_player: Some(actor),
                defending_player: None,
                mana: Some(&self.mana),
            };
            crate::characteristics::eval_world_condition(&ctx, cond)
        })
    }
}
