//! Mana ability activation, payment, and production.
use super::*;
use crate::mana::ManaSacrificeCost;

impl EffectWindow {
    /// Describe the selectable output of an evaluated mana ability. The
    /// domain and execution consult the same current storage counter total.
    pub fn mana_bundle_domain(
        &self,
        source: ObjectId,
        output: &ManaOutput,
    ) -> Option<crate::mana::ManaBundleDomain> {
        use crate::mana::{CounterManaYield, ManaBundleDomain, SpecialColorYield};
        let mut output = output;
        while let ManaOutput::Modified { output: inner, .. } = output {
            output = inner;
        }
        let (colors, total, distinct) = match output {
            ManaOutput::SpecialColor(SpecialColorYield::HybridFilter { colors }) => {
                (BTreeSet::from(*colors), 2, false)
            }
            ManaOutput::TwoColors { distinct } => (ManaOutput::all_colors(), 2, *distinct),
            ManaOutput::SpecialColor(SpecialColorYield::ColorCombination { amount, colors }) => {
                (colors.clone(), i64::from(*amount), false)
            }
            ManaOutput::CounterBased(CounterManaYield::RemoveStorageCounters) => {
                return Some(ManaBundleDomain {
                    colors: BTreeSet::from([ManaType::Colourless]),
                    minimum: 0.into(),
                    maximum: self
                        .characteristics
                        .storage
                        .get(&source)
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                    distinct: false,
                });
            }
            _ => return None,
        };
        Some(ManaBundleDomain {
            colors,
            minimum: total.into(),
            maximum: total.into(),
            distinct,
        })
    }

    /// Resolve a tentative activation through its actual costs, stopping before
    /// adding mana. A dynamic output can change with tapping, lot payment or
    /// other continuous effects. Never use a pre-payment snapshot to price it.
    ///
    /// # Errors
    /// Propagates the same legality and cost errors as a submitted activation.
    pub fn mana_bundle_after_payment(
        &self,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        payment: Option<&ManaPayment>,
        restricted: &[crate::mana::RestrictedManaSpend],
        cost_objects: Option<&[ObjectId]>,
    ) -> Result<Option<crate::mana::ManaBundleDomain>, EffectError> {
        match self.begin_mana_with_parent_inner(
            self.revision(),
            actor,
            source,
            ability,
            None,
            ManaActivationChoices {
                payment,
                restricted: Some(restricted),
                cost_objects: cost_objects.filter(|objs| !objs.is_empty()),
                ..ManaActivationChoices::default()
            },
        ) {
            Err(EffectError::ManaBundleRequired(domain)) => Ok(Some(*domain)),
            Err(other) => Err(other),
            Ok(_) => Ok(None),
        }
    }

    fn adjust_mana_ability_price(
        &self,
        actor: SeatId,
        current: &ObjectCharacteristics,
        evaluated: &EvaluatedCharacteristics,
        quoted: ManaCost,
        consumed_first_each_turn: &mut Vec<(ObjectId, crate::characteristics::StaticAbilityId)>,
    ) -> ManaCost {
        let source = current.object;
        use crate::characteristics::{
            ActivatedCostScope, StaticContinuousAbility, StaticModifierRule,
        };
        let controller_matches = |rel: crate::program::PlayerRelation, rule_ctrl: SeatId| match rel
        {
            crate::program::PlayerRelation::Controller => rule_ctrl == actor,
            crate::program::PlayerRelation::Opponent => self
                .opponents_of(rule_ctrl)
                .is_ok_and(|opps| opps.contains(&actor)),
            crate::program::PlayerRelation::OtherPlayer => rule_ctrl != actor,
            crate::program::PlayerRelation::AnyParticipant => true,
        };
        let scope_matches =
            |scope: &ActivatedCostScope, rule_ctrl: SeatId, rule_source: Option<ObjectId>| {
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
                                evaluated,
                            )
                    }
                    _ => false,
                }
            };
        let mut increases: Vec<RulesInteger> = Vec::new();
        let mut reductions: Vec<(RulesInteger, u8)> = Vec::new();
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
                            except_mana: false,
                            first_each_turn,
                            zero_cost: _,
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
            if let Some(ability) = self.active_temporary_static(active, evaluated) {
                collect_modifier(ability, active.controller, active.source_object);
            }
        }
        let mut adjusted = quoted;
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
        adjusted
    }

    /// Quote the input before choosing a colour allocation. This does not
    /// consume any once-per-turn reduction or authorize the activation.
    pub fn mana_ability_input_price(
        &self,
        actor: SeatId,
        current: &ObjectCharacteristics,
        ability: crate::mana::ManaAbilityRef,
    ) -> Result<Option<ManaCost>, EffectError> {
        use crate::mana::{ManaOutputModifier, SpecialColorYield};
        let raw = current
            .mana_output(ability)
            .ok_or(EffectError::UnknownManaAbility)?;
        let mut cursor = raw.as_ref();
        let mut cost = None;
        let mut sacrifice = false;
        while let ManaOutput::Modified { modifier, output } = cursor {
            match modifier {
                ManaOutputModifier::PayMana(value) => cost = Some(value.clone()),
                ManaOutputModifier::Sacrifice(_) => sacrifice = true,
                _ => {}
            }
            cursor = output;
        }
        if sacrifice {
            return Ok(cost);
        }
        if matches!(
            cursor,
            ManaOutput::SpecialColor(SpecialColorYield::HybridFilter { .. })
        ) {
            return Ok(Some(ManaCost::generic(1.into())));
        }
        let Some(quoted) = cost else { return Ok(None) };
        let evaluated = self.evaluated_characteristics_shared()?;
        Ok(Some(self.adjust_mana_ability_price(
            actor,
            current,
            &evaluated,
            quoted,
            &mut Vec::new(),
        )))
    }

    /// All input colour allocations for this mana ability are the points
    /// inside these intervals whose sum equals the quoted price.
    pub fn mana_ability_inputs(
        &self,
        actor: SeatId,
        current: &ObjectCharacteristics,
        cost: &ManaCost,
    ) -> Result<Vec<crate::mana::ManaInputBand>, EffectError> {
        let permits = |rule: &crate::mana::ManaRestriction| {
            self.restriction_allows_ability(rule, current, cost, false, None)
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
        self.mana_input_bands(&effective_cost, actor, compatible)
    }

    /// Match an announced input allocation to compatible restricted pools.
    /// Eligibility and the coloured-only cap use the same concrete cost as
    /// execution. The caller must still submit the resulting payment.
    pub fn mana_ability_input_lots(
        &self,
        actor: SeatId,
        current: &ObjectCharacteristics,
        cost: &ManaCost,
        payment: &ManaPayment,
    ) -> Result<Vec<crate::mana::RestrictedManaSpend>, EffectError> {
        let permits = |rule: &crate::mana::ManaRestriction| {
            self.restriction_allows_ability(rule, current, cost, false, None)
        };
        let compatible = |rule: &crate::mana::ManaRestriction| rule.permits_spend(&permits);
        let spend_policy = self.activation_mana_spend_policy(actor, current.object);
        let mut effective_cost = cost.clone();
        if !spend_policy.is_default() {
            let avail = self.available_compatible_mana(actor, compatible);
            let no_generic = self.no_generic_compatible_mana(actor, compatible);
            let mut pinned: [RulesInteger; 6] = std::array::from_fn(|_| 0.into());
            for (i, &kind) in ManaType::ALL.iter().enumerate() {
                let paid = payment
                    .spend
                    .iter()
                    .filter(|s| s.mana_type == kind)
                    .fold(RulesInteger::from(0), |acc, s| acc.plus(&s.amount));
                if paid.is_positive() && no_generic[i].is_positive() {
                    let generic_cap = avail[i].minus(&no_generic[i]).max(0.into());
                    let forced_no_generic = paid.minus(&generic_cap).max(0.into());
                    if forced_no_generic.is_positive() {
                        pinned[i] = forced_no_generic;
                    }
                }
            }
            crate::mana::apply_mana_spend_policy_with_pinning(
                &mut effective_cost,
                &spend_policy,
                Some(payment),
                |kind| avail[ManaType::ALL.iter().position(|&m| m == kind).unwrap()].clone(),
                &pinned,
            )?;
        }
        let (_, lots) =
            self.allocate_compatible_mana(&effective_cost, Some(payment), actor, compatible)?;
        self.prepare_restricted_mana_payment_with_policy(
            cost,
            &spend_policy,
            Some(payment),
            actor,
            &lots,
            permits,
        )?;
        Ok(lots)
    }

    /// Check the object part of a mana sacrifice before enumerating announcements.
    /// Source costs take no object selection. The full activation still checks timing,
    /// source availability, payment and any activation restrictions.
    pub fn mana_sacrifice_candidate(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
        cost: ManaSacrificeCost,
        object: ObjectId,
    ) -> bool {
        let Some(candidate) = evaluated.get(object) else {
            return false;
        };
        let matches = match cost {
            ManaSacrificeCost::Source { .. } => false,
            ManaSacrificeCost::ControlledCreature { .. } => candidate.is_creature(),
            ManaSacrificeCost::ControlledSubtype { subtype, .. } => {
                candidate.current_creature_subtypes.contains(&subtype)
            }
            ManaSacrificeCost::ControlledCardType { card_type, .. } => {
                candidate.has_type(card_type)
            }
            ManaSacrificeCost::ControlledLandType { land_type, .. } => {
                candidate.current_land_subtypes.contains(&land_type)
            }
        };
        matches
            && candidate.zone == ObjectZone::Battlefield
            && candidate.controller == Some(actor)
            && !evaluated.sacrifice_prohibited(object)
            && !self.cost_sacrifice_prohibited_at(evaluated, object, true)
    }

    #[inline(never)]
    pub(super) fn begin_mana_with_parent_inner(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        authorized_parent: Option<ManaParent>,
        choices: ManaActivationChoices<'_>,
    ) -> Result<ManaActivationProgress, EffectError> {
        let ManaActivationChoices {
            payment,
            bundle,
            cost_objects,
            recipient,
            restricted,
        } = choices;
        let restricted = restricted.unwrap_or(&[]);
        let revision = self.next_revision(expected)?;
        if !self.is_paying_attack_cost()
            && !matches!(
                self.pending_work,
                Some(PendingWork::ResolutionPayment(_) | PendingWork::CastRecovery(_))
            )
        {
            self.ensure_resolution_or_idle()?;
        }
        if let crate::mana::ManaAbilityRef::PayLifeRule(rule_id) = ability {
            return self.activate_pay_life_mana_rule(revision, actor, source, rule_id);
        }
        if let crate::mana::ManaAbilityRef::Emblem(emblem_id, ability_id) = ability {
            return self.activate_emblem_mana_ability(
                revision,
                actor,
                emblem_id,
                ability_id,
                authorized_parent,
                choices,
            );
        }
        let card = self
            .window
            .cards()
            .get(source)
            .ok_or(EffectError::UnknownObject)?;
        let evaluated = self.evaluated_characteristics_shared()?;
        let current = evaluated
            .get(source)
            .ok_or(EffectError::InconsistentProgram)?;
        self.check_opponents_turn_restriction(actor, &evaluated, Some(current))?;
        Self::check_artifact_activation_restriction(&evaluated, current)?;
        if current.suppressed_activations
            == Some(crate::characteristics::ActivationSuppression::All)
            || self.temporary_rules.iter().any(|active| {
                if active.consumed {
                    return false;
                }
                if let crate::program::TemporaryRuleKind::CantActivateAbilities {
                    nonmana_only: false,
                    ..
                } = &active.rule
                {
                    active.resolved_players.contains(&actor)
                } else if let Some(crate::characteristics::StaticContinuousAbility::Restriction {
                    rule,
                    ..
                }) = self.active_temporary_static(active, &evaluated)
                {
                    let src = active.source_object.unwrap_or(ObjectId::SENTINEL);
                    match rule {
                        crate::characteristics::StaticRestriction::PreventMatchingActivations {
                            selector,
                            tap_cost_only: false,
                            players,
                            player_condition,
                        } => {
                            let cond_ok = self.activation_player_condition_matches(
                                &evaluated,
                                src,
                                active.controller,
                                actor,
                                player_condition.as_deref(),
                            );
                            if !cond_ok {
                                false
                            } else if let Some(rel) = players {
                                self.static_player_relation_matches(*rel, active.controller, actor)
                            } else {
                                crate::characteristics::selector_matches_permanent_with_state(
                                    self.window.cards(),
                                    &evaluated,
                                    src,
                                    active.controller,
                                    selector,
                                    source,
                                    &self.name_rules,
                                    Some(&self.characteristics),
                                )
                            }
                        }
                        crate::characteristics::StaticRestriction::PreventMatchingManaActivations {
                            selector,
                        } => crate::characteristics::selector_matches_permanent_with_state(
                            self.window.cards(),
                            &evaluated,
                            src,
                            active.controller,
                            selector,
                            source,
                            &self.name_rules,
                            Some(&self.characteristics),
                        ),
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
                Self::permanent_has_restriction(permanent, |rule| match rule {
                    crate::characteristics::StaticRestriction::PreventMatchingActivations {
                        selector,
                        tap_cost_only: false,
                        players,
                        player_condition,
                    } => {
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
                            crate::characteristics::selector_matches_permanent_with_state(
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
                    crate::characteristics::StaticRestriction::PreventMatchingManaActivations {
                        selector,
                    } => crate::characteristics::selector_matches_permanent_with_state(
                        self.window.cards(),
                        &evaluated,
                        permanent.object,
                        perm_ctrl,
                        selector,
                        source,
                        &self.name_rules,
                        Some(&self.characteristics),
                    ),
                    _ => false,
                })
            })
        {
            return Err(EffectError::ManaActivationConditionNotMet);
        }
        if current.abilities.mana.is_empty()
            && current.intrinsic_mana.is_empty()
            && current.granted_any_color_mana.is_empty()
            && current.granted_fixed_mana.is_empty()
            && current.inherited_mana.is_empty()
        {
            return Err(EffectError::NotManaSource);
        }
        // Availability and semantic output come from the same evaluated cut.
        // Intrinsic output is temporary query data, never an authored definition.
        use crate::mana::{
            ChosenTypeManaScope, CounterManaYield, DynamicManaYield, ManaOutputModifier,
            ManaOutputRestriction, ManaSideEffect, SpecialColorYield,
        };
        let raw_selected = current
            .mana_output(ability)
            .ok_or(EffectError::UnknownManaAbility)?;
        let mana_taps_source = raw_selected.taps_source();
        let mut cursor = raw_selected.into_owned();
        let mut mana_cost: Option<ManaCost> = None;
        let mut sacrifice: Option<ManaSacrificeCost> = None;
        let mut tap_controlled_artifact = false;
        let mut tap_controlled_permanents: Option<(crate::program::ObjectFilter, u8, bool)> = None;
        let mut discard_hand = false;
        let mut pay_life: Option<RulesInteger> = None;
        let mut remove_self_counters: Vec<(crate::effects::CounterKind, u32)> = Vec::new();
        let mut skip_source_tap = false;
        let mut restriction: Option<ManaOutputRestriction> = None;
        let mut side_effect: Option<ManaSideEffect> = None;
        let mut activation_conditions: Vec<crate::activated::ActivationRestriction> = Vec::new();
        while let ManaOutput::Modified { modifier, output } = cursor {
            match modifier {
                ManaOutputModifier::RequirePermanents { selector, minimum } => {
                    let count = crate::characteristics::count_permanents(
                        self.window.cards(),
                        &evaluated,
                        source,
                        actor,
                        &selector,
                        &self.name_rules,
                        Some(&self.characteristics),
                        Some(self.window.participants()),
                    );
                    if count < minimum {
                        return Err(EffectError::ManaActivationConditionNotMet);
                    }
                    cursor = *output;
                }
                ManaOutputModifier::PayMana(cost) => {
                    mana_cost = Some(cost);
                    cursor = *output;
                }
                ManaOutputModifier::Sacrifice(cost) => {
                    sacrifice = Some(cost);
                    cursor = *output;
                    break;
                }
                ManaOutputModifier::TapControlledArtifact => {
                    tap_controlled_artifact = true;
                    cursor = *output;
                }
                ManaOutputModifier::TapControlledPermanents {
                    filter,
                    count,
                    tap_source,
                } => {
                    tap_controlled_permanents = Some((*filter, count, tap_source));
                    cursor = *output;
                }
                ManaOutputModifier::DiscardHand => {
                    discard_hand = true;
                    cursor = *output;
                }
                ManaOutputModifier::PayLife(amount) => {
                    pay_life = Some(match pay_life {
                        Some(prev) => prev.plus(&amount),
                        None => amount,
                    });
                    cursor = *output;
                }
                ManaOutputModifier::RemoveSelfCounters { kind, count } => {
                    remove_self_counters.push((kind, count));
                    cursor = *output;
                }
                ManaOutputModifier::SkipSourceTap => {
                    skip_source_tap = true;
                    cursor = *output;
                }
                ManaOutputModifier::Restrict(rule) => {
                    restriction = Some(rule);
                    cursor = *output;
                }
                ManaOutputModifier::SpendEffect(_) => {
                    cursor = *output;
                }
                ManaOutputModifier::SideEffect(effect) => {
                    side_effect = Some(effect);
                    cursor = *output;
                }
                ManaOutputModifier::ActivationCondition(cond) => {
                    activation_conditions.push(*cond);
                    cursor = *output;
                }
            }
        }
        let (mana_ordinal, mana_origin) = match ability {
            crate::mana::ManaAbilityRef::Printed(id) => (id.0, None),
            crate::mana::ManaAbilityRef::BasicLand(land) => (10_000 + u64::from(land as u8), None),
            crate::mana::ManaAbilityRef::GrantedAnyColor(effect) => (20_000, Some(effect)),
            crate::mana::ManaAbilityRef::GrantedFixedColor(effect, color) => {
                (30_000 + u64::from(color as u8), Some(effect))
            }
            crate::mana::ManaAbilityRef::Inherited(effect) => (40_000, Some(effect)),
            crate::mana::ManaAbilityRef::PayLifeRule(id) => (50_000 + id.0, None),
            crate::mana::ManaAbilityRef::Emblem(emblem, id) => {
                (60_000 + emblem.sequence().saturating_mul(128) + id.0, None)
            }
        };
        let mana_synth_id =
            crate::activated::ActivatedAbilityId(u64::MAX.saturating_sub(mana_ordinal));
        let mana_exhaust_key = (
            source,
            self.characteristics
                .copied_definition(source)
                .map(|(_, stamp)| stamp)
                .max(evaluated.get(source).and_then(|v| v.text_box_timestamp)),
            mana_synth_id,
            crate::characteristics::ActivationOriginPath::direct(mana_synth_id, mana_origin),
        );
        let mut pending_restrictions: Vec<&crate::activated::ActivationRestriction> =
            activation_conditions.iter().collect();
        while let Some(cond) = pending_restrictions.pop() {
            match cond {
                crate::activated::ActivationRestriction::All(items) => {
                    pending_restrictions.extend(items.iter());
                }
                crate::activated::ActivationRestriction::Instant => {
                    // CR 605.3a: "Activate only as an instant" forbids activating during
                    // casting (601.2g), attack-cost payment, or resolution payment prompts.
                    if authorized_parent.is_some()
                        || self.pending_work.is_some()
                        || self.deferred_mana_cast.is_some()
                        || self.is_paying_attack_cost()
                    {
                        return Err(EffectError::ManaActivationConditionNotMet);
                    }
                    self.window
                        .validate_action_actor(actor)
                        .map_err(|_| EffectError::ManaActivationConditionNotMet)?;
                }
                crate::activated::ActivationRestriction::Sorcery => {
                    if !self.is_active_seat(actor)
                        || !self.window.entries().is_empty()
                        || !matches!(
                            self.current_step,
                            Some(
                                crate::turn::Step::PrecombatMain
                                    | crate::turn::Step::PostcombatMain
                            )
                        )
                    {
                        return Err(EffectError::ManaActivationConditionNotMet);
                    }
                }
                other => {
                    self.check_activation_restriction(
                        other,
                        actor,
                        source,
                        card,
                        &evaluated,
                        None,
                        &mana_exhaust_key,
                    )
                    .map_err(|_| EffectError::ManaActivationConditionNotMet)?;
                }
            }
        }
        if mana_taps_source
            && (self.temporary_rules.iter().any(|active| {
                !active.consumed
                    && matches!(
                        self.active_temporary_static(active, &evaluated),
                        Some(crate::characteristics::StaticContinuousAbility::Restriction {
                            rule: crate::characteristics::StaticRestriction::PreventMatchingActivations {
                                selector,
                                tap_cost_only: true,
                                players,
                                player_condition,
                            },
                            ..
                        }) if self.activation_player_condition_matches(
                            &evaluated,
                            active.source_object.unwrap_or(ObjectId::SENTINEL),
                            active.controller,
                            actor,
                            player_condition.as_deref(),
                        ) && players.map_or_else(
                            || crate::characteristics::selector_matches_permanent_with_state(
                                self.window.cards(),
                                &evaluated,
                                active.source_object.unwrap_or(ObjectId::SENTINEL),
                                active.controller,
                                selector,
                                source,
                                &self.name_rules,
                                Some(&self.characteristics),
                            ),
                            |rel| self.static_player_relation_matches(rel, active.controller, actor),
                        )
                    )
            }) || evaluated.objects.values().any(|permanent| {
                permanent.zone == ObjectZone::Battlefield
                    && permanent.controller.is_some_and(|perm_ctrl| {
                        Self::permanent_has_restriction(permanent, |rule| {
                            matches!(
                                rule,
                                crate::characteristics::StaticRestriction::PreventMatchingActivations {
                                    selector,
                                    tap_cost_only: true,
                                    players,
                                    player_condition,
                                } if self.activation_player_condition_matches(
                                    &evaluated,
                                    permanent.object,
                                    perm_ctrl,
                                    actor,
                                    player_condition.as_deref(),
                                ) && players.map_or_else(
                                    || crate::characteristics::selector_matches_permanent_with_state(
                                        self.window.cards(),
                                        &evaluated,
                                        permanent.object,
                                        perm_ctrl,
                                        selector,
                                        source,
                                        &self.name_rules,
                                        Some(&self.characteristics),
                                    ),
                                    |rel| self.static_player_relation_matches(rel, perm_ctrl, actor),
                                )
                            )
                        })
                    })
            }))
        {
            return Err(EffectError::ManaActivationConditionNotMet);
        }
        if let Some(sac_cost) = sacrifice {
            let inner = cursor;
            let parent = match authorized_parent {
                Some(parent) => parent,
                None => self.mana_activation_parent(actor)?,
            };
            Self::validate_current_source(actor, card)?;
            if recipient.is_some() {
                return Err(EffectError::InvalidCastResource);
            }
            if bundle.is_some() {
                return Err(EffectError::InvalidManaPayment(
                    ManaPaymentError::WrongTotal,
                ));
            }
            let sac_spend = if let Some(ref cost) = mana_cost {
                let spend_policy =
                    self.collect_activation_mana_spend_policy(&evaluated, actor, source, current);
                self.prepare_restricted_mana_payment_with_policy(
                    cost,
                    &spend_policy,
                    payment,
                    actor,
                    restricted,
                    |rule| self.restriction_allows_ability(rule, current, cost, false, None),
                )?
            } else {
                if payment.is_some() || !restricted.is_empty() {
                    return Err(EffectError::InvalidManaPayment(
                        ManaPaymentError::WrongTotal,
                    ));
                }
                Vec::new()
            };
            return match sac_cost {
                ManaSacrificeCost::Source { tap } => {
                    if cost_objects.is_some_and(|objects| !objects.is_empty()) {
                        return Err(EffectError::InvalidManaPayment(
                            ManaPaymentError::WrongTotal,
                        ));
                    }
                    if evaluated.sacrifice_prohibited(card.id())
                        || self.cost_sacrifice_prohibited_at(&evaluated, card.id(), true)
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                    if tap {
                        if current.cant_become_tapped_except_attacking {
                            return Err(EffectError::CreatureTapRestricted);
                        }
                        Self::validate_creature_tap_history(card, current)?;
                    }
                    self.begin_sacrifice_mana(
                        revision,
                        actor,
                        card.clone(),
                        card.clone(),
                        ability,
                        parent,
                        tap,
                        discard_hand,
                        pay_life,
                        current.has_type(CardType::Land),
                        inner,
                        &sac_spend,
                        payment,
                        restricted,
                    )
                }
                ManaSacrificeCost::ControlledCreature { tap }
                | ManaSacrificeCost::ControlledSubtype { tap, .. }
                | ManaSacrificeCost::ControlledCardType { tap, .. }
                | ManaSacrificeCost::ControlledLandType { tap, .. } => {
                    let Some([object]) = cost_objects else {
                        return Err(EffectError::InvalidCastResource);
                    };
                    if !self.mana_sacrifice_candidate(&evaluated, actor, sac_cost, *object) {
                        return Err(EffectError::InvalidCastResource);
                    }
                    if tap {
                        if current.cant_become_tapped_except_attacking {
                            return Err(EffectError::CreatureTapRestricted);
                        }
                        Self::validate_creature_tap_history(card, current)?;
                    }
                    let sacrificed = self
                        .window
                        .cards()
                        .get(*object)
                        .ok_or(EffectError::InvalidCastResource)?
                        .clone();
                    let resolved_inner =
                        self.resolve_sacrificed_producible_output(inner, *object)?;
                    self.begin_sacrifice_mana(
                        revision,
                        actor,
                        card.clone(),
                        sacrificed,
                        ability,
                        parent,
                        tap,
                        discard_hand,
                        pay_life,
                        current.has_type(CardType::Land),
                        resolved_inner,
                        &sac_spend,
                        payment,
                        restricted,
                    )
                }
            };
        }
        let selected = match cursor {
            ManaOutput::Triggered(_) => return Err(EffectError::UnknownManaAbility),
            ManaOutput::SpecialColor(SpecialColorYield::EntryChosenColor { fixed }) => {
                // A permanent can acquire this ability after it entered. In that case
                // no color was chosen for it, but its printed fixed color still works.
                match (fixed, self.entry_color_choices.get(&source).copied()) {
                    (Some(f), Some(chosen)) if f != chosen => ManaOutput::ChooseColor {
                        amount: 1.into(),
                        colors: BTreeSet::from([f, chosen]),
                    },
                    (Some(f), _) => ManaOutput::Fixed(BTreeMap::from([(f, 1.into())])),
                    (None, Some(chosen)) => ManaOutput::Fixed(BTreeMap::from([(chosen, 1.into())])),
                    (None, None) => ManaOutput::Fixed(BTreeMap::new()),
                }
            }
            ManaOutput::SpecialColor(SpecialColorYield::EntryChosenColorOnly { amount }) => {
                match self.entry_color_choices.get(&source).copied() {
                    Some(chosen) => {
                        ManaOutput::Fixed(BTreeMap::from([(chosen, i64::from(amount).into())]))
                    }
                    None => ManaOutput::Fixed(BTreeMap::new()),
                }
            }
            other => other,
        };
        if matches!(
            selected,
            ManaOutput::SpecialColor(SpecialColorYield::ChosenPlayerColor)
        ) {
            if !recipient.is_some_and(|player| self.window.participants().contains(&player)) {
                return Err(EffectError::InvalidCastResource);
            }
        } else if recipient.is_some() {
            return Err(EffectError::InvalidCastResource);
        }
        let commander_colors = if matches!(
            selected,
            ManaOutput::SpecialColor(SpecialColorYield::CommanderColorIdentity)
        ) {
            Some(self.commander_mana_colors(actor)?)
        } else {
            None
        };
        let parent = match authorized_parent {
            Some(parent) => parent,
            None => self.mana_activation_parent(actor)?,
        };
        let mut external_tap_mana = false;
        let mut external_tap_mana_restriction: Option<crate::mana::ManaRestriction> = None;
        if card.zone() == ObjectZone::Battlefield
            && card.controller() != Some(actor)
            && mana_taps_source
        {
            if let Some(res) = self.tap_filter_for_mana_permission(actor, source, &evaluated) {
                external_tap_mana = true;
                external_tap_mana_restriction = res;
            } else {
                Self::validate_current_source(actor, card)?;
            }
        } else {
            Self::validate_current_source(actor, card)?;
        }
        if let ManaOutput::CounterBased(CounterManaYield::RemoveCounter { kind, mana_type }) =
            selected
        {
            if payment.is_some()
                || bundle.is_some()
                || !restricted.is_empty()
                || cost_objects.is_some_and(|objects| !objects.is_empty())
            {
                return Err(EffectError::InvalidCastResource);
            }
            let count = self.characteristics.permanent_counter_count(source, kind);
            if !count.is_positive() {
                return Err(EffectError::InvalidCastResource);
            }
            let remaining = count.minus(&1.into());
            let mut next = self.clone();
            next.revision = revision;
            let map = next
                .characteristics
                .named_permanent_counters_mut(kind)
                .ok_or(EffectError::InconsistentProgram)?;
            if remaining.is_positive() {
                map.insert(source, remaining.clone());
            } else {
                map.remove(&source);
            }
            if !remaining.is_positive() && kind.keyword_counter_ability().is_some() {
                next.characteristics
                    .clear_keyword_counter_grant(source, kind);
            }
            let mut append = RulesJournal::default();
            let before = self.rules_snapshot(None)?;
            next.emit_from(
                crate::occurrence::EventCause::ManaAbilityCost { source, ability },
                &before,
                None,
                &mut append,
                |_, _, _| {
                    Ok(vec![
                        crate::occurrence::RulesOccurrence::PermanentCounterChanged {
                            object: source,
                            kind,
                            before: count,
                            after: remaining,
                        },
                    ])
                },
            )?;
            let before = next.rules_snapshot(None)?;
            next.emit_from(
                crate::occurrence::EventCause::ManaAbilityActivated { source, ability },
                &before,
                None,
                &mut append,
                |_, _, _| {
                    Ok(vec![crate::occurrence::RulesOccurrence::ManaAbility {
                        source: card.clone(),
                        ability,
                        controller: actor,
                    }])
                },
            )?;
            let production = next.credit_mana_at_cut(
                source,
                ability,
                (actor, actor),
                BTreeMap::from([(mana_type, 1.into())]),
                None,
                false,
                None,
                &mut append,
            )?;
            return Ok(ManaActivationProgress::new(
                next,
                ManaActivationResult::Complete { production },
                append,
            ));
        }
        if selected == ManaOutput::CounterBased(CounterManaYield::RemoveChargeForColor) {
            if payment.is_some()
                || bundle.is_some()
                || !restricted.is_empty()
                || cost_objects.is_some_and(|objects| !objects.is_empty())
            {
                return Err(EffectError::InvalidCastResource);
            }
            let count = self
                .characteristics
                .charge
                .get(&source)
                .cloned()
                .filter(RulesInteger::is_positive)
                .ok_or(EffectError::InvalidCastResource)?;
            let remaining = count.minus(&1.into());
            let mut next = self.clone();
            next.revision = revision;
            if remaining.is_positive() {
                next.characteristics
                    .charge
                    .insert(source, remaining.clone());
            } else {
                next.characteristics.charge.remove(&source);
            }
            let mut append = RulesJournal::default();
            let before = self.rules_snapshot(None)?;
            next.emit_from(
                crate::occurrence::EventCause::ManaAbilityCost { source, ability },
                &before,
                None,
                &mut append,
                |_, _, _| {
                    Ok(vec![
                        crate::occurrence::RulesOccurrence::ChargeCountersChanged {
                            object: source,
                            before: count,
                            after: remaining,
                        },
                    ])
                },
            )?;
            let before = next.rules_snapshot(None)?;
            next.emit_from(
                crate::occurrence::EventCause::ManaAbilityActivated { source, ability },
                &before,
                None,
                &mut append,
                |_, _, _| {
                    Ok(vec![crate::occurrence::RulesOccurrence::ManaAbility {
                        source: card.clone(),
                        ability,
                        controller: actor,
                    }])
                },
            )?;
            let frame = ManaColorChoice {
                revision,
                source,
                ability,
                chooser: parent.color_chooser(actor),
                recipient: actor,
                amount: 1.into(),
                colors: ManaOutput::all_colors(),
            };
            next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                frame: frame.clone(),
                parent,
                controller_damage: None,
                triggered: false,
                activation_controller: None,
                restriction: None,
                sacrificed_source: None,
            })));
            return Ok(ManaActivationProgress::new(
                next,
                ManaActivationResult::Pending { frame },
                append,
            ));
        }
        let paid_objects: Vec<&GameObject> = if tap_controlled_artifact {
            let Some([object]) = cost_objects else {
                return Err(EffectError::InvalidCastResource);
            };
            let target = evaluated
                .get(*object)
                .ok_or(EffectError::InvalidCastResource)?;
            if target.zone != ObjectZone::Battlefield
                || target.controller != Some(actor)
                || !target.has_type(CardType::Artifact)
                || target.cant_become_tapped_except_attacking
            {
                return Err(EffectError::InvalidCastResource);
            }
            vec![
                self.window
                    .cards()
                    .get(*object)
                    .ok_or(EffectError::InvalidCastResource)?,
            ]
        } else if let Some((ref filter, count, tap_source)) = tap_controlled_permanents {
            let Some(objects) = cost_objects else {
                return Err(EffectError::InvalidCastResource);
            };
            if objects.len() != usize::from(count) {
                return Err(EffectError::InvalidCastResource);
            }
            let mut seen = BTreeSet::new();
            let mut to_tap = Vec::with_capacity(objects.len() + usize::from(tap_source));
            if tap_source {
                if current.cant_become_tapped_except_attacking {
                    return Err(EffectError::CreatureTapRestricted);
                }
                Self::validate_creature_tap_history(card, current)?;
                seen.insert(source);
                to_tap.push(card);
            }
            let empty_subtypes = BTreeSet::new();
            for &object in objects {
                if !seen.insert(object) {
                    return Err(EffectError::InvalidCastResource);
                }
                let target = evaluated
                    .get(object)
                    .ok_or(EffectError::InvalidCastResource)?;
                if target.zone != ObjectZone::Battlefield
                    || target.controller != Some(actor)
                    || target.cant_become_tapped_except_attacking
                    || !self.matches_object_filter(
                        *filter,
                        target,
                        actor,
                        Some(source),
                        &empty_subtypes,
                        &evaluated,
                    )
                {
                    return Err(EffectError::InvalidCastResource);
                }
                let obj_card = self
                    .window
                    .cards()
                    .get(object)
                    .ok_or(EffectError::InvalidCastResource)?;
                if obj_card.tapped() != Some(false) {
                    return Err(EffectError::InvalidCastResource);
                }
                to_tap.push(obj_card);
            }
            to_tap
        } else {
            if cost_objects.is_some_and(|objects| !objects.is_empty()) {
                return Err(EffectError::InvalidCastResource);
            }
            if !skip_source_tap {
                if current.cant_become_tapped_except_attacking {
                    return Err(EffectError::CreatureTapRestricted);
                }
                Self::validate_creature_tap_history(card, current)?;
            }
            vec![card]
        };
        let mut consumed_first_each_turn: Vec<(ObjectId, crate::characteristics::StaticAbilityId)> =
            Vec::new();
        let mana_cost = mana_cost.map(|quoted| {
            self.adjust_mana_ability_price(
                actor,
                current,
                &evaluated,
                quoted,
                &mut consumed_first_each_turn,
            )
        });
        let spend_policy =
            self.collect_activation_mana_spend_policy(&evaluated, actor, source, current);
        let pay = |cost: &ManaCost| {
            self.prepare_restricted_mana_payment_with_policy(
                cost,
                &spend_policy,
                payment,
                actor,
                restricted,
                |rule| self.restriction_allows_ability(rule, current, cost, false, None),
            )
        };
        let spend = match (&mana_cost, &selected) {
            (_, ManaOutput::SpecialColor(SpecialColorYield::HybridFilter { colors })) => {
                let spend = pay(&ManaCost::generic(1.into()))?;
                if spend.len() != 1
                    || !colors
                        .iter()
                        .any(|&color| spend_policy.can_pay_pip(spend[0].mana_type, color))
                {
                    return Err(EffectError::IllegalHybridManaPayment);
                }
                spend
            }
            (Some(cost), _) => pay(cost)?,
            (None, _) => {
                if payment.is_some() || !restricted.is_empty() {
                    return Err(EffectError::InvalidManaPayment(
                        ManaPaymentError::WrongTotal,
                    ));
                }
                Vec::new()
            }
        };
        if !matches!(
            selected,
            ManaOutput::Dynamic(DynamicManaYield::GreatestCreaturePower)
        ) {
            match (self.mana_bundle_domain(source, &selected), bundle) {
                (Some(domain), Some(values)) if domain.accepts(values) => {}
                (None, None) => {}
                _ => return Err(EffectError::IllegalManaBundle),
            }
        }
        let mut next = self.clone();
        next.revision = revision;
        let mut pre_turn_up_append = RulesJournal::default();
        if !skip_source_tap {
            for paid_object in &paid_objects {
                next.turn_face_up_if_pending_before_event(
                    paid_object.id(),
                    crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                    crate::occurrence::EventCause::MechanismUnit,
                    &mut pre_turn_up_append,
                )?;
            }
        }
        let window = if skip_source_tap {
            match &parent {
                ManaParent::Priority => next
                    .window
                    .record_mana_action(next.window.revision(), actor)?,
                ManaParent::Recovery(_, None) | ManaParent::AbilityActivation => next
                    .window
                    .record_recovery_mana_action(next.window.revision())?,
                ManaParent::CombatPayment(_) => {
                    next.window
                        .record_combat_cost_taps(next.window.revision(), actor, &[])?
                        .0
                }
                ManaParent::Casting(entry) | ManaParent::Recovery(_, Some(entry)) => next
                    .window
                    .record_resolution_mana_action(next.window.revision(), *entry)?,
                ManaParent::Payment(work) => next
                    .window
                    .record_resolution_mana_action(next.window.revision(), work.cursor.entry)?,
            }
        } else {
            let tap_ids: Vec<ObjectId> = paid_objects.iter().map(|o| o.id()).collect();
            // An external grant authorizes only the source. The payer still
            // controls every helper and receives the mana in every window.
            if external_tap_mana && !tap_ids.contains(&source) {
                return Err(EffectError::InvalidCastResource);
            }
            let tap_controller = |id| {
                if external_tap_mana && id == source {
                    card.controller().unwrap_or(actor)
                } else {
                    actor
                }
            };
            match &parent {
                ManaParent::Priority if external_tap_mana => {
                    let mut w = next.window.clone();
                    for &tid in &tap_ids {
                        w = w.record_external_tap_action(
                            w.revision(),
                            actor,
                            tap_controller(tid),
                            tid,
                        )?;
                    }
                    w
                }
                ManaParent::Priority => {
                    next.window
                        .record_multi_tap_action(next.window.revision(), actor, &tap_ids)?
                }
                ManaParent::Recovery(_, None)
                | ManaParent::AbilityActivation
                | ManaParent::CombatPayment(_)
                    if external_tap_mana =>
                {
                    let mut w = next.window.clone();
                    for &tid in &tap_ids {
                        w = if matches!(&parent, ManaParent::CombatPayment(_)) {
                            w.record_combat_cost_taps(w.revision(), tap_controller(tid), &[tid])?
                                .0
                        } else {
                            w.record_recovery_multi_tap_action(
                                w.revision(),
                                tap_controller(tid),
                                &[tid],
                            )?
                        };
                    }
                    w
                }
                ManaParent::Recovery(_, None) | ManaParent::AbilityActivation => next
                    .window
                    .record_recovery_multi_tap_action(next.window.revision(), actor, &tap_ids)?,
                ManaParent::CombatPayment(_) => {
                    next.window
                        .record_combat_cost_taps(next.window.revision(), actor, &tap_ids)?
                        .0
                }
                ManaParent::Casting(entry) | ManaParent::Recovery(_, Some(entry)) => {
                    let mut w = next.window.clone();
                    for &tid in &tap_ids {
                        w = w.record_resolution_tap(
                            w.revision(),
                            *entry,
                            tap_controller(tid),
                            tid,
                        )?;
                    }
                    w
                }
                ManaParent::Payment(work) => {
                    let mut w = next.window.clone();
                    for &tid in &tap_ids {
                        w = w.record_resolution_tap(
                            w.revision(),
                            work.cursor.entry,
                            tap_controller(tid),
                            tid,
                        )?;
                    }
                    w
                }
            }
        };
        next.window = window;
        for key in consumed_first_each_turn {
            next.source_cast_uses.insert(key);
        }
        if activation_conditions
            .iter()
            .any(crate::activated::ActivationRestriction::has_turn_activation_cap)
        {
            let count = next
                .activated_this_turn
                .entry(mana_exhaust_key.clone())
                .or_insert(0);
            *count = count.saturating_add(1);
        }
        if activation_conditions
            .iter()
            .any(crate::activated::ActivationRestriction::has_exhaust)
        {
            next.characteristics
                .exhausted
                .insert(mana_exhaust_key.clone());
        }
        if activation_conditions
            .iter()
            .any(crate::activated::ActivationRestriction::is_exhaust_keyword)
        {
            next.characteristics
                .record_exhaust_activated_this_turn(actor);
        }
        let storage_change =
            if selected == ManaOutput::CounterBased(CounterManaYield::RemoveStorageCounters) {
                let amount = bundle
                    .and_then(|values| values.get(&ManaType::Colourless))
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                let old = next
                    .characteristics
                    .storage
                    .get(&source)
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                let remaining = old.minus(&amount);
                if remaining.is_positive() {
                    next.characteristics
                        .storage
                        .insert(source, remaining.clone());
                } else {
                    next.characteristics.storage.remove(&source);
                }
                Some((old, remaining))
            } else {
                None
            };
        next.debit_restricted_mana(actor, restricted)?;
        next.spend_mana_lots(
            actor,
            &spend,
            restricted,
            payment.map(|allocation| &allocation.from_lots),
        )?;
        next.debit_mana(actor, &spend);
        let mut append = pre_turn_up_append;
        for rule in current.active_battlefield_rules() {
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier:
                    crate::characteristics::SpellCostModifier::AdditionalExtraCost {
                        cost,
                        is_activation: true,
                        mana_abilities_only: true,
                        self_only: true,
                        ..
                    },
                ..
            } = rule
                && let crate::activated::ExtraActivationCost::PayLife(
                    crate::activated::ExtraLifeCost::Fixed(life),
                ) = cost.as_ref()
            {
                next.pay_life_at_cut(
                    actor,
                    RulesInteger::from(i64::from(*life)),
                    crate::occurrence::EventCause::ManaAbilityCost { source, ability },
                    None,
                    &mut append,
                )?;
            }
        }
        let before = self.rules_snapshot(None)?;
        let mut status_changes = Vec::with_capacity(paid_objects.len());
        for paid_object in &paid_objects {
            let after = next
                .window
                .cards()
                .get(paid_object.id())
                .ok_or(EffectError::InconsistentProgram)?
                .clone();
            status_changes.push(crate::object_identity::ObjectStatusChange {
                before: (*paid_object).clone(),
                after,
            });
        }
        next.emit_from(
            crate::occurrence::EventCause::ManaAbilityCost { source, ability },
            &before,
            None,
            &mut append,
            |_, _, _| {
                Ok(occurrence_flow::status_occurrences(
                    status_changes.clone(),
                    crate::occurrence::StatusReason::ManaAbilityCost,
                ))
            },
        )?;
        if let Some((before_count, after_count)) = storage_change
            && before_count != after_count
        {
            next.emit_from(
                crate::occurrence::EventCause::ManaAbilityCost { source, ability },
                &before,
                None,
                &mut append,
                |_, _, _| {
                    Ok(vec![
                        crate::occurrence::RulesOccurrence::StorageCountersChanged {
                            object: source,
                            before: before_count,
                            after: after_count,
                        },
                    ])
                },
            )?;
        }
        let activated = next.rules_snapshot(None)?;
        let ability_source = next
            .window
            .cards()
            .get(source)
            .ok_or(EffectError::InconsistentProgram)?
            .clone();
        next.emit_from(
            crate::occurrence::EventCause::ManaAbilityActivated { source, ability },
            &activated,
            None,
            &mut append,
            |_, _, _| {
                Ok(vec![crate::occurrence::RulesOccurrence::ManaAbility {
                    source: ability_source,
                    ability,
                    controller: actor,
                }])
            },
        )?;
        let source_restriction = restriction.map(|rule| match rule {
            ManaOutputRestriction::Fixed(
                crate::mana::ManaRestriction::SpellSharingWatermarkWithSource,
            ) => {
                // Bind the mark to the lot. Do not consult a moved source at spend time
                // or derive a public label from a concealed face.
                current
                    .printing_metadata
                    .as_deref()
                    .filter(|_| card.face_down().is_none())
                    .and_then(|metadata| metadata.watermark.as_deref())
                    .map(str::trim)
                    .filter(|mark| {
                        !mark.is_empty() && mark.len() <= 128 && !mark.chars().any(char::is_control)
                    })
                    .map_or(
                        crate::mana::ManaRestriction::SpellSharingWatermarkWithSource,
                        |mark| {
                            crate::mana::ManaRestriction::SpellWithMatchingWatermark(
                                mark.to_ascii_lowercase(),
                            )
                        },
                    )
            }
            ManaOutputRestriction::Fixed(r) => r,
            ManaOutputRestriction::ChosenCreatureType(scope) => {
                let kind = next.entry_creature_type_choices.get(&source).copied();
                match scope {
                    ChosenTypeManaScope::CreatureSpellOrAbility => {
                        crate::mana::ManaRestriction::CreatureSpellOrAbilityOfType(kind)
                    }
                    ChosenTypeManaScope::CreatureSpellUncounterable => {
                        crate::mana::ManaRestriction::CreatureSpellOfTypeUncounterable(kind)
                    }
                    ChosenTypeManaScope::CreatureSpell => {
                        crate::mana::ManaRestriction::CreatureSpellOfType(kind)
                    }
                }
            }
            ManaOutputRestriction::ChosenCreatureTypeOr(mut pred) => {
                if let Some(kind) = next.entry_creature_type_choices.get(&source).copied() {
                    pred.spell_clauses.push(crate::mana::SpellManaClause {
                        card_type: Some(CardType::Creature),
                        creature_type: Some(kind),
                        ..Default::default()
                    });
                    pred.canonicalize();
                }
                crate::mana::ManaRestriction::Predicate(pred)
            }
            ManaOutputRestriction::MonocoloredOfChosenColor => {
                let mut pred = crate::mana::ManaSpendPredicate::default();
                if let Some(color) = next
                    .entry_color_choices
                    .get(&source)
                    .copied()
                    .and_then(|mt| match mt {
                        ManaType::White => Some(crate::characteristics::Color::White),
                        ManaType::Blue => Some(crate::characteristics::Color::Blue),
                        ManaType::Black => Some(crate::characteristics::Color::Black),
                        ManaType::Red => Some(crate::characteristics::Color::Red),
                        ManaType::Green => Some(crate::characteristics::Color::Green),
                        ManaType::Colourless => None,
                    })
                {
                    pred.spell_clauses.push(crate::mana::SpellManaClause {
                        color_rule: Some(crate::mana::SpellColorRule::MonocoloredOf(color)),
                        ..Default::default()
                    });
                    pred.canonicalize();
                }
                crate::mana::ManaRestriction::Predicate(pred)
            }
        });
        let resolved_restriction = match (source_restriction, external_tap_mana_restriction) {
            (Some(source), Some(grant)) if source != grant => Some(
                crate::mana::ManaRestriction::Intersection(Box::new(source), Box::new(grant)),
            ),
            (source, grant) => source.or(grant),
        };
        for (kind, count) in remove_self_counters {
            let needed = RulesInteger::from(i64::from(count));
            let removed = next
                .pay_counter_delta_at_cut(
                    source,
                    kind,
                    crate::activated::CounterCostDelta::RemoveX,
                    Some(&needed),
                    crate::occurrence::EventCause::ManaAbilityCost { source, ability },
                    None,
                    &mut append,
                )
                .map_err(|_| EffectError::InvalidCastResource)?;
            if removed < needed {
                return Err(EffectError::InvalidCastResource);
            }
        }
        if let Some(cost_life) = pay_life {
            next.pay_life_at_cut(
                actor,
                cost_life,
                crate::occurrence::EventCause::ManaAbilityCost { source, ability },
                None,
                &mut append,
            )?;
        }
        let mut life_gain = None;
        let mut controller_damage = None;
        let mut sacrifice_if_no_counters = None;
        match side_effect {
            Some(ManaSideEffect::GainLife(life)) => life_gain = Some(life),
            Some(ManaSideEffect::DamageController(damage)) => controller_damage = Some(damage),
            Some(ManaSideEffect::SacrificeIfNoCounters(kind)) => {
                sacrifice_if_no_counters = Some(kind);
            }
            Some(ManaSideEffect::SkipNextUntap) => {
                next.skip_next_controller_untap.insert(source);
            }
            Some(ManaSideEffect::AddCounter { kind, count }) => {
                if let Some(nz) = std::num::NonZeroU8::new(count) {
                    next.pay_counter_delta_at_cut(
                        source,
                        kind,
                        crate::activated::CounterCostDelta::Add(nz),
                        None,
                        crate::occurrence::EventCause::ManaAbilityCost { source, ability },
                        None,
                        &mut append,
                    )?;
                }
            }
            Some(ManaSideEffect::LoseLife {
                each_player,
                amount,
            }) => {
                let targets: Vec<SeatId> = if each_player {
                    next.window.participants().to_vec()
                } else {
                    vec![actor]
                };
                let adjustments: BTreeMap<SeatId, crate::life::LifeAdjustment> = targets
                    .iter()
                    .map(|&seat| (seat, crate::life::LifeAdjustment::Lose(amount.clone())))
                    .collect();
                next.life
                    .apply_adjustments(&adjustments)
                    .map_err(|_| EffectError::InvalidCastResource)?;
                for seat in targets {
                    let lost = next
                        .characteristics
                        .life_lost_this_turn
                        .entry(seat)
                        .or_insert_with(|| 0.into());
                    *lost = lost.plus(&amount);
                }
            }
            None => {}
        }
        match selected {
            ManaOutput::Fixed(produced) => {
                let total = produced
                    .values()
                    .fold(RulesInteger::from(0), |acc, n| acc.plus(n));
                if !produced.is_empty()
                    && let Ok(eval_now) = next.evaluated_characteristics()
                    && let Some(override_amount) =
                        next.active_any_color_mana_override(&eval_now, source, actor, true, &total)
                {
                    let amount = if override_amount { 1.into() } else { total };
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount,
                        colors: ManaOutput::all_colors(),
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    return Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ));
                }
                let production = next.credit_mana_at_cut(
                    source,
                    ability,
                    (actor, actor),
                    produced,
                    resolved_restriction,
                    false,
                    None,
                    &mut append,
                )?;
                if let Some(kind) = sacrifice_if_no_counters
                    && next.counters_of_kind(source, kind) <= 0.into()
                    && let Some(current_obj) = next.window.cards().get(source).cloned()
                    && current_obj.zone() == ObjectZone::Battlefield
                {
                    let before_sac = next.rules_snapshot(None)?;
                    let (window_after, after_obj) = next.window.sacrifice_mana_source(
                        actor,
                        source,
                        ObjectDestination::Graveyard,
                    )?;
                    next.window = window_after;
                    let movement = crate::object_identity::ObjectMovement {
                        before: current_obj,
                        after: after_obj,
                    };
                    let sac_cause =
                        crate::occurrence::EventCause::ManaAbilityActivated { source, ability };
                    next.emit_from(
                        sac_cause,
                        &before_sac,
                        None,
                        &mut append,
                        |old, new, controllers| {
                            Ok(vec![zone_occurrence_at(
                                old,
                                new,
                                &movement,
                                crate::occurrence::ZoneReason::Sacrifice { player: actor },
                                controllers,
                            )?])
                        },
                    )?;
                }
                if let Some(life) = life_gain {
                    next.gain_life_from_mana(source, ability, actor, &life, &mut append)?;
                }
                if controller_damage.is_none()
                    && let Some(frame) = next.pending_life_replacement_decision()
                {
                    return Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::PendingRule { frame },
                        append,
                    ));
                }
                if let Some(damage) = controller_damage {
                    let mut damage_journal = DamageJournal::default();
                    next.install_mana_damage_batch(
                        source,
                        ability,
                        actor,
                        damage,
                        parent,
                        &mut damage_journal,
                    )?;
                    let (after_damage, rule_result, rule_append) = next
                        .progress_rules(
                            damage_journal,
                            vec![],
                            vec![],
                            DrawJournal::default(),
                            append,
                        )?
                        .into_parts();
                    return Ok(match rule_result {
                        RuleResult::Complete { .. } => ManaActivationProgress::new(
                            after_damage,
                            ManaActivationResult::Complete { production },
                            rule_append,
                        ),
                        RuleResult::Pending { frame, .. } => ManaActivationProgress::new(
                            after_damage,
                            ManaActivationResult::PendingRule { frame },
                            rule_append,
                        ),
                    });
                }
                Ok(ManaActivationProgress::new(
                    next,
                    ManaActivationResult::Complete { production },
                    append,
                ))
            }
            ManaOutput::ChooseColorHalf {
                half_amount,
                colors,
            } => {
                let frame = ManaColorChoice {
                    revision,
                    source,
                    ability,
                    chooser: parent.color_chooser(actor),
                    recipient: actor,
                    amount: half_amount,
                    colors,
                };
                next.pending_mana_color_half = true;
                next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                    frame: frame.clone(),
                    parent,
                    controller_damage,
                    triggered: false,
                    activation_controller: None,
                    restriction: resolved_restriction,
                    sacrificed_source: None,
                })));
                Ok(ManaActivationProgress::new(
                    next,
                    ManaActivationResult::Pending { frame },
                    append,
                ))
            }
            ManaOutput::ChooseColor { amount, colors } => {
                let frame = ManaColorChoice {
                    revision,
                    source,
                    ability,
                    chooser: parent.color_chooser(actor),
                    recipient: actor,
                    amount,
                    colors,
                };
                next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                    frame: frame.clone(),
                    parent,
                    controller_damage,
                    triggered: false,
                    activation_controller: None,
                    restriction: resolved_restriction,
                    sacrificed_source: None,
                })));
                Ok(ManaActivationProgress::new(
                    next,
                    ManaActivationResult::Pending { frame },
                    append,
                ))
            }
            ManaOutput::CounterBased(kind) => match kind {
                CounterManaYield::SourceChargeCounters => {
                    let produced = next
                        .characteristics
                        .charge
                        .get(&source)
                        .filter(|n| n.is_positive())
                        .map(|n| (ManaType::Colourless, n.clone()))
                        .into_iter()
                        .collect();
                    let production = next.credit_mana_at_cut(
                        source,
                        ability,
                        (actor, actor),
                        produced,
                        resolved_restriction,
                        false,
                        None,
                        &mut append,
                    )?;
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Complete { production },
                        append,
                    ))
                }
                CounterManaYield::RemoveStorageCounters => {
                    let production = next.credit_mana_at_cut(
                        source,
                        ability,
                        (actor, actor),
                        bundle.ok_or(EffectError::IllegalManaBundle)?.clone(),
                        resolved_restriction,
                        false,
                        None,
                        &mut append,
                    )?;
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Complete { production },
                        append,
                    ))
                }
                CounterManaYield::SourceCountersChosenColor(counter_kind) => {
                    let count = next
                        .characteristics
                        .permanent_counter_count(source, counter_kind);
                    if count.is_positive() {
                        let frame = ManaColorChoice {
                            revision,
                            source,
                            ability,
                            chooser: parent.color_chooser(actor),
                            recipient: actor,
                            amount: count,
                            colors: ManaOutput::all_colors(),
                        };
                        next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                            frame: frame.clone(),
                            parent,
                            controller_damage,
                            triggered: false,
                            activation_controller: None,
                            restriction: resolved_restriction,
                            sacrificed_source: None,
                        })));
                        Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Pending { frame },
                            append,
                        ))
                    } else {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ))
                    }
                }
                CounterManaYield::RemoveChargeForColor | CounterManaYield::RemoveCounter { .. } => {
                    Err(EffectError::InconsistentProgram)
                }
            },
            ManaOutput::TwoColors { .. } => {
                let production = next.credit_mana_at_cut(
                    source,
                    ability,
                    (actor, actor),
                    bundle.ok_or(EffectError::IllegalManaBundle)?.clone(),
                    resolved_restriction,
                    false,
                    None,
                    &mut append,
                )?;
                Ok(ManaActivationProgress::new(
                    next,
                    ManaActivationResult::Complete { production },
                    append,
                ))
            }
            ManaOutput::Counted {
                mana_type,
                permanents,
            } => {
                let evaluated = next.evaluated_characteristics()?;
                let amount = crate::characteristics::count_permanents(
                    next.window.cards(),
                    &evaluated,
                    source,
                    actor,
                    &permanents,
                    &next.name_rules,
                    Some(&next.characteristics),
                    Some(next.window.participants()),
                );
                match mana_type {
                    Some(kind) => {
                        let produced = if amount.is_positive() {
                            BTreeMap::from([(kind, amount)])
                        } else {
                            BTreeMap::new()
                        };
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            produced,
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ))
                    }
                    None => {
                        let amount = next.retained_mana_amount(source, ability).unwrap_or(amount);
                        if !amount.is_positive() {
                            let production = next.credit_mana_at_cut(
                                source,
                                ability,
                                (actor, actor),
                                BTreeMap::new(),
                                resolved_restriction,
                                false,
                                None,
                                &mut append,
                            )?;
                            return Ok(ManaActivationProgress::new(
                                next,
                                ManaActivationResult::Complete { production },
                                append,
                            ));
                        }
                        let frame = ManaColorChoice {
                            revision,
                            source,
                            ability,
                            chooser: parent.color_chooser(actor),
                            recipient: actor,
                            amount,
                            colors: ManaOutput::all_colors(),
                        };
                        next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                            frame: frame.clone(),
                            parent,
                            controller_damage,
                            triggered: false,
                            activation_controller: None,
                            restriction: resolved_restriction,
                            sacrificed_source: None,
                        })));
                        Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Pending { frame },
                            append,
                        ))
                    }
                }
            }
            ManaOutput::SpecialColor(kind) => match kind {
                SpecialColorYield::ChosenPlayerColor => {
                    let recipient = recipient.ok_or(EffectError::InvalidCastResource)?;
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(recipient),
                        recipient,
                        amount: 1.into(),
                        colors: ManaOutput::all_colors(),
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage: None,
                        triggered: false,
                        activation_controller: Some(actor),
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::ProducibleByFilter {
                    filter,
                    include_colorless,
                } => {
                    let colors = next.producible_mana_for_filter(
                        actor,
                        Some(source),
                        &filter,
                        include_colorless,
                    )?;
                    if colors.is_empty() {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: 1.into(),
                        colors,
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::ColorsAmongZone { zone, filter } => {
                    let evaluated = next.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let colors: BTreeSet<ManaType> = evaluated
                        .objects
                        .values()
                        .filter(|obj| {
                            let zone_ok = match zone {
                                crate::program::SourceZoneFilter::Graveyard => {
                                    obj.zone == ObjectZone::Graveyard(actor)
                                }
                                crate::program::SourceZoneFilter::OpponentGraveyard => {
                                    matches!(obj.zone, ObjectZone::Graveyard(s) if next.characteristics.is_opponent_of(next.window.participants(), actor, s))
                                }
                                crate::program::SourceZoneFilter::AnyGraveyard => {
                                    matches!(obj.zone, ObjectZone::Graveyard(_))
                                }
                                crate::program::SourceZoneFilter::Exile => {
                                    obj.zone == ObjectZone::Exile
                                }
                                crate::program::SourceZoneFilter::Hand => {
                                    obj.zone == ObjectZone::Hand(actor)
                                }
                                _ => false,
                            };
                            zone_ok
                                && next.matches_object_filter(
                                    *filter,
                                    obj,
                                    actor,
                                    Some(source),
                                    &excluded,
                                    &evaluated,
                                )
                        })
                        .flat_map(|obj| {
                            obj.defined.colors.iter().map(|c| match c {
                                crate::characteristics::Color::White => ManaType::White,
                                crate::characteristics::Color::Blue => ManaType::Blue,
                                crate::characteristics::Color::Black => ManaType::Black,
                                crate::characteristics::Color::Red => ManaType::Red,
                                crate::characteristics::Color::Green => ManaType::Green,
                            })
                        })
                        .collect();
                    if colors.is_empty() {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: 1.into(),
                        colors,
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::OpponentsLandColors => {
                    let colors = next.opponents_land_colors(actor)?;
                    if colors.is_empty() {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: 1.into(),
                        colors,
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage: None,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::CommanderColorIdentity => {
                    if commander_colors.as_ref().is_some_and(BTreeSet::is_empty) {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let colors =
                        commander_colors.ok_or(EffectError::MissingCommanderColorIdentity)?;
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: 1.into(),
                        colors,
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage: None,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::ColorsAmong(selector) => {
                    let eval_world = next.evaluated_characteristics()?;
                    let colors = crate::characteristics::colors_among_permanents(
                        next.window.cards(),
                        &eval_world,
                        source,
                        actor,
                        &selector,
                        &next.name_rules,
                    );
                    if colors.is_empty() {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: 1.into(),
                        colors,
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage: None,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::ExiledWithSource => {
                    let eval_world = next.evaluated_characteristics()?;
                    let colors = next.exiled_with_source_colors(source, &eval_world);
                    if colors.is_empty() {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: 1.into(),
                        colors,
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage: None,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::DraftColorsForCardsNamed(card_name) => {
                    let mask = next
                        .characteristics
                        .draft_notes
                        .noted_colors(actor, &card_name);
                    let mut colors = BTreeSet::new();
                    for (c, mt) in [
                        (crate::characteristics::Color::White, ManaType::White),
                        (crate::characteristics::Color::Blue, ManaType::Blue),
                        (crate::characteristics::Color::Black, ManaType::Black),
                        (crate::characteristics::Color::Red, ManaType::Red),
                        (crate::characteristics::Color::Green, ManaType::Green),
                    ] {
                        if mask.contains(c) {
                            colors.insert(mt);
                        }
                    }
                    if colors.is_empty() {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: 1.into(),
                        colors,
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage: None,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::SourceCircledColors => {
                    let mask = next
                        .window
                        .cards()
                        .get(source)
                        .and_then(|card| card.card_id())
                        .map(|cid| next.characteristics.draft_notes.circled_colors(cid))
                        .unwrap_or(crate::program::ColorMask::EMPTY);
                    let mut colors = BTreeSet::new();
                    for (c, mt) in [
                        (crate::characteristics::Color::White, ManaType::White),
                        (crate::characteristics::Color::Blue, ManaType::Blue),
                        (crate::characteristics::Color::Black, ManaType::Black),
                        (crate::characteristics::Color::Red, ManaType::Red),
                        (crate::characteristics::Color::Green, ManaType::Green),
                    ] {
                        if mask.contains(c) {
                            colors.insert(mt);
                        }
                    }
                    if colors.is_empty() {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: 1.into(),
                        colors,
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage: None,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                SpecialColorYield::HybridFilter { .. }
                | SpecialColorYield::ColorCombination { .. } => {
                    let production = next.credit_mana_at_cut(
                        source,
                        ability,
                        (actor, actor),
                        bundle.ok_or(EffectError::IllegalManaBundle)?.clone(),
                        resolved_restriction,
                        false,
                        None,
                        &mut append,
                    )?;
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Complete { production },
                        append,
                    ))
                }
                SpecialColorYield::EntryChosenColor { .. }
                | SpecialColorYield::EntryChosenColorOnly { .. }
                | SpecialColorYield::SacrificedPermanentProducible => {
                    Err(EffectError::InconsistentProgram)
                }
            },
            ManaOutput::Dynamic(kind) => match kind {
                DynamicManaYield::GreatestCreaturePower => {
                    // Paying the activation cost can change continuous effects that depend on the mana pool or tapped state.
                    let amount = if let Some(issued) = next.retained_mana_amount(source, ability) {
                        issued
                    } else {
                        next.battlefield_cost_value(
                            crate::program::CastCostValue::GreatestCreaturePower,
                            actor,
                            &next.evaluated_characteristics()?,
                        )?
                    };
                    let domain = crate::mana::ManaBundleDomain {
                        colors: ManaOutput::all_colors(),
                        minimum: amount.clone(),
                        maximum: amount,
                        distinct: false,
                    };
                    if bundle.is_none() && domain.minimum.is_positive() {
                        return Err(EffectError::ManaBundleRequired(Box::new(domain)));
                    }
                    let produced = bundle.cloned().unwrap_or_default();
                    if !domain.accepts(&produced) {
                        return Err(EffectError::IllegalManaBundle);
                    }
                    let production = next.credit_mana_at_cut(
                        source,
                        ability,
                        (actor, actor),
                        produced,
                        resolved_restriction,
                        false,
                        None,
                        &mut append,
                    )?;
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Complete { production },
                        append,
                    ))
                }
                DynamicManaYield::ControlledCreaturePowerColor {
                    minimum_power,
                    otherwise,
                    matching,
                } => {
                    let evaluated = next.evaluated_characteristics()?;
                    let qualifies = evaluated.objects.values().any(|object| {
                        object.zone == ObjectZone::Battlefield
                            && object.controller == Some(actor)
                            && object.is_creature()
                            && object
                                .power_toughness
                                .as_ref()
                                .is_some_and(|pt| pt.derived.power >= minimum_power)
                    });
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: if qualifies { matching } else { otherwise },
                        colors: ManaOutput::all_colors(),
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                DynamicManaYield::ConditionalControlledLandTypes {
                    requirements,
                    normal,
                    fulfilled,
                } => {
                    let evaluated = next.evaluated_characteristics()?;
                    let qualifies = requirements.iter().all(|required| {
                        evaluated.objects.values().any(|object| {
                            object.zone == ObjectZone::Battlefield
                                && object.controller == Some(actor)
                                && object.has_type(CardType::Land)
                                && required.is_subset(&object.current_land_subtypes)
                        })
                    });
                    let produced = if qualifies { fulfilled } else { normal };
                    let production = next.credit_mana_at_cut(
                        source,
                        ability,
                        (actor, actor),
                        produced,
                        resolved_restriction,
                        false,
                        None,
                        &mut append,
                    )?;
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Complete { production },
                        append,
                    ))
                }
                DynamicManaYield::ChosenColorScaledExpr(amount) => {
                    let evaluated = next.evaluated_characteristics()?;
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: next.window.active_player(),
                        step: next.current_step,
                        participants: next.window.participants(),
                        life: Some(&next.life),
                        combat: next.combat.as_ref(),
                        cards: next.window.cards(),
                        programs: &next.programs,
                        state: &next.characteristics,
                        objects: &evaluated.objects,
                        source,
                        controller: actor,
                        trigger_subject: None,
                        name_rules: &next.name_rules,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    let qty = crate::characteristics::eval_world_value_expr(&ctx, &amount);
                    if !qty.is_positive() {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            BTreeMap::new(),
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        return Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ));
                    }
                    let frame = ManaColorChoice {
                        revision,
                        source,
                        ability,
                        chooser: parent.color_chooser(actor),
                        recipient: actor,
                        amount: qty,
                        colors: ManaOutput::all_colors(),
                    };
                    next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                        frame: frame.clone(),
                        parent,
                        controller_damage,
                        triggered: false,
                        activation_controller: None,
                        restriction: resolved_restriction,
                        sacrificed_source: None,
                    })));
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Pending { frame },
                        append,
                    ))
                }
                DynamicManaYield::ScaledExpr { mana_type, amount } => {
                    let evaluated = next.evaluated_characteristics()?;
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: next.window.active_player(),
                        step: next.current_step,
                        participants: next.window.participants(),
                        life: Some(&next.life),
                        combat: next.combat.as_ref(),
                        cards: next.window.cards(),
                        programs: &next.programs,
                        state: &next.characteristics,
                        objects: &evaluated.objects,
                        source,
                        controller: actor,
                        trigger_subject: None,
                        name_rules: &next.name_rules,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    let qty = crate::characteristics::eval_world_value_expr(&ctx, &amount);
                    let mut produced = BTreeMap::new();
                    if qty.is_positive() {
                        produced.insert(mana_type, qty);
                    }
                    let production = next.credit_mana_at_cut(
                        source,
                        ability,
                        (actor, actor),
                        produced,
                        resolved_restriction,
                        false,
                        None,
                        &mut append,
                    )?;
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Complete { production },
                        append,
                    ))
                }
                DynamicManaYield::ConditionalBundle {
                    condition,
                    normal,
                    fulfilled,
                } => {
                    let evaluated = next.evaluated_characteristics()?;
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: next.window.active_player(),
                        step: next.current_step,
                        participants: next.window.participants(),
                        life: Some(&next.life),
                        combat: next.combat.as_ref(),
                        cards: next.window.cards(),
                        programs: &next.programs,
                        state: &next.characteristics,
                        objects: &evaluated.objects,
                        source,
                        controller: actor,
                        trigger_subject: None,
                        name_rules: &next.name_rules,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    let qualifies =
                        crate::characteristics::eval_world_condition_expr(&ctx, &condition);
                    let produced = if qualifies { fulfilled } else { normal };
                    let production = next.credit_mana_at_cut(
                        source,
                        ability,
                        (actor, actor),
                        produced,
                        resolved_restriction,
                        false,
                        None,
                        &mut append,
                    )?;
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Complete { production },
                        append,
                    ))
                }
                DynamicManaYield::ConditionalAnyColor {
                    condition,
                    normal,
                    amount,
                } => {
                    let evaluated = next.evaluated_characteristics()?;
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: next.window.active_player(),
                        step: next.current_step,
                        participants: next.window.participants(),
                        life: Some(&next.life),
                        combat: next.combat.as_ref(),
                        cards: next.window.cards(),
                        programs: &next.programs,
                        state: &next.characteristics,
                        objects: &evaluated.objects,
                        source,
                        controller: actor,
                        trigger_subject: None,
                        name_rules: &next.name_rules,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    if crate::characteristics::eval_world_condition_expr(&ctx, &condition) {
                        let frame = ManaColorChoice {
                            revision,
                            source,
                            ability,
                            chooser: parent.color_chooser(actor),
                            recipient: actor,
                            amount,
                            colors: ManaOutput::all_colors(),
                        };
                        next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                            frame: frame.clone(),
                            parent,
                            controller_damage,
                            triggered: false,
                            activation_controller: None,
                            restriction: resolved_restriction,
                            sacrificed_source: None,
                        })));
                        Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Pending { frame },
                            append,
                        ))
                    } else {
                        let production = next.credit_mana_at_cut(
                            source,
                            ability,
                            (actor, actor),
                            normal,
                            resolved_restriction,
                            false,
                            None,
                            &mut append,
                        )?;
                        Ok(ManaActivationProgress::new(
                            next,
                            ManaActivationResult::Complete { production },
                            append,
                        ))
                    }
                }
                DynamicManaYield::DoubleUnspentMana => {
                    let mut produced = BTreeMap::new();
                    for (&(player, kind), amount) in &next.mana {
                        if player == actor && amount.is_positive() {
                            produced.insert(kind, amount.clone());
                        }
                    }
                    let production = next.credit_mana_at_cut(
                        source,
                        ability,
                        (actor, actor),
                        produced,
                        resolved_restriction,
                        false,
                        None,
                        &mut append,
                    )?;
                    Ok(ManaActivationProgress::new(
                        next,
                        ManaActivationResult::Complete { production },
                        append,
                    ))
                }
            },
            ManaOutput::Triggered(_) | ManaOutput::Modified { .. } => {
                Err(EffectError::InconsistentProgram)
            }
        }
    }
}

struct ExternalManaTap<'a> {
    source: Option<ObjectId>,
    filter: &'a crate::program::ObjectFilter,
    restriction: Option<&'a crate::mana::ManaRestriction>,
}

impl EffectWindow {
    fn external_mana_tap_rules<'a>(
        &'a self,
        actor: SeatId,
        evaluated: &'a EvaluatedCharacteristics,
    ) -> impl Iterator<Item = ExternalManaTap<'a>> {
        use crate::characteristics::{CastPermissionRule, StaticContinuousAbility};

        let temporary = self.temporary_rules.iter().filter_map(move |active| {
            let applies = if active.resolved_players.is_empty() {
                active.controller == actor
            } else {
                active.resolved_players.contains(&actor)
            };
            if !applies {
                return None;
            }
            Some((
                active.source_object,
                self.active_temporary_static(active, evaluated)?,
            ))
        });
        let static_rules = evaluated
            .objects
            .values()
            .filter(move |perm| {
                perm.zone == ObjectZone::Battlefield && perm.controller == Some(actor)
            })
            .flat_map(|perm| {
                perm.active_battlefield_rules()
                    .map(move |rule| (Some(perm.object), rule))
            });
        temporary.chain(static_rules).filter_map(|(source, rule)| {
            let StaticContinuousAbility::CastPermission {
                permission:
                    CastPermissionRule::TapFilterForMana {
                        filter,
                        restriction,
                    },
                ..
            } = rule
            else {
                return None;
            };
            Some(ExternalManaTap {
                source,
                filter,
                restriction: restriction.as_deref(),
            })
        })
    }

    /// Candidate permanents controlled by other players. The full activation
    /// must still check the ability, restrictions, timing and costs.
    pub fn external_mana_tap_candidates(
        &self,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> BTreeSet<ObjectId> {
        let mut candidates = BTreeSet::new();
        for rule in self.external_mana_tap_rules(actor, evaluated) {
            for object in evaluated.objects.values() {
                if object.zone == ObjectZone::Battlefield
                    && object.controller != Some(actor)
                    && self.object_passes_filter(
                        object.object,
                        *rule.filter,
                        actor,
                        rule.source,
                        evaluated,
                    )
                {
                    candidates.insert(object.object);
                }
            }
        }
        candidates
    }

    fn tap_filter_for_mana_permission(
        &self,
        actor: SeatId,
        source: ObjectId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<Option<crate::mana::ManaRestriction>> {
        self.external_mana_tap_rules(actor, evaluated)
            .find(|rule| {
                self.object_passes_filter(source, *rule.filter, actor, rule.source, evaluated)
            })
            .map(|rule| rule.restriction.cloned())
    }

    /// Active CR 605 pay-life mana rules currently usable by `player` (`(source_object, static_id, life, add)`).
    pub fn active_pay_life_mana_rules(
        &self,
        player: SeatId,
    ) -> Vec<(
        ObjectId,
        crate::characteristics::StaticAbilityId,
        u16,
        ManaCost,
    )> {
        let Ok(evaluated) = self.evaluated_characteristics_shared() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::PayLifeAsManaAbility {
                id,
                life,
                add,
            }) = self.active_temporary_static(active, &evaluated)
            {
                let applies = if active.resolved_players.is_empty() {
                    active.controller == player
                } else {
                    active.resolved_players.contains(&player)
                };
                if applies {
                    out.push((
                        active.source_object.unwrap_or(ObjectId::SENTINEL),
                        *id,
                        *life,
                        add.clone(),
                    ));
                }
            }
        }
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield || perm.controller != Some(player) {
                continue;
            }
            for rule in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::PayLifeAsManaAbility {
                    id,
                    life,
                    add,
                } = rule
                {
                    out.push((perm.object, *id, *life, add.clone()));
                }
            }
        }
        out
    }

    fn check_player_wide_mana_activation_restrictions(
        &self,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<(), EffectError> {
        self.check_opponents_turn_restriction(actor, evaluated, None)?;
        if self.temporary_rules.iter().any(|active| {
            if active.consumed {
                return false;
            }
            if matches!(
                active.rule,
                crate::program::TemporaryRuleKind::CantActivateAbilities {
                    nonmana_only: false,
                    ..
                }
            ) && active.resolved_players.contains(&actor)
            {
                return true;
            }
            if let Some(crate::characteristics::StaticContinuousAbility::Restriction {
                rule:
                    crate::characteristics::StaticRestriction::PreventMatchingActivations {
                        tap_cost_only: false,
                        players: Some(rel),
                        player_condition,
                        ..
                    },
                ..
            }) = self.active_temporary_static(active, evaluated)
            {
                return self.static_player_relation_matches(*rel, active.controller, actor)
                    && self.activation_player_condition_matches(
                        evaluated,
                        active.source_object.unwrap_or(ObjectId::SENTINEL),
                        active.controller,
                        actor,
                        player_condition.as_deref(),
                    );
            }
            false
        }) || evaluated.objects.values().any(|permanent| {
            permanent.zone == ObjectZone::Battlefield
                && permanent.controller.is_some_and(|perm_ctrl| {
                    Self::permanent_has_restriction(permanent, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticRestriction::PreventMatchingActivations {
                                tap_cost_only: false,
                                players: Some(rel),
                                player_condition,
                                ..
                            } if self.static_player_relation_matches(*rel, perm_ctrl, actor)
                                && self.activation_player_condition_matches(
                                    evaluated,
                                    permanent.object,
                                    perm_ctrl,
                                    actor,
                                    player_condition.as_deref(),
                                )
                        )
                    })
                })
        }) {
            return Err(EffectError::ManaActivationConditionNotMet);
        }
        Ok(())
    }

    /// Active command-zone emblem mana abilities currently controlled by `player`
    /// (`(sentinel_source, emblem_id, ability_id)`).
    pub fn active_emblem_mana_abilities(
        &self,
        player: SeatId,
    ) -> Vec<(
        ObjectId,
        crate::emblem::EmblemId,
        crate::mana::ManaAbilityId,
    )> {
        let mut out = Vec::new();
        for emblem in self.characteristics.emblems.values() {
            if emblem.controller != player {
                continue;
            }
            if let crate::emblem::EmblemDefinition::Authored { mana, .. } = &emblem.definition {
                for ab in mana {
                    out.push((ObjectId::SENTINEL, emblem.id, ab.id));
                }
            }
        }
        out
    }

    fn activate_emblem_mana_ability(
        &self,
        revision: u64,
        actor: SeatId,
        emblem_id: crate::emblem::EmblemId,
        ability_id: crate::mana::ManaAbilityId,
        authorized_parent: Option<ManaParent>,
        choices: ManaActivationChoices<'_>,
    ) -> Result<ManaActivationProgress, EffectError> {
        let ManaActivationChoices {
            payment,
            bundle,
            cost_objects,
            recipient,
            restricted,
        } = choices;
        if bundle.is_some()
            || recipient.is_some()
            || restricted.is_some_and(|r| !r.is_empty())
            || cost_objects.is_some_and(|objs| !objs.is_empty())
        {
            return Err(EffectError::InvalidCastResource);
        }
        let evaluated = self.evaluated_characteristics_shared()?;
        self.check_player_wide_mana_activation_restrictions(actor, &evaluated)?;
        let parent = match authorized_parent {
            Some(parent) => parent,
            None => self.mana_activation_parent(actor)?,
        };
        let emblem = self
            .characteristics
            .emblems
            .get(&emblem_id)
            .ok_or(EffectError::UnknownManaAbility)?;
        if emblem.controller != actor {
            return Err(EffectError::UnknownManaAbility);
        }
        let crate::emblem::EmblemDefinition::Authored { mana, .. } = &emblem.definition else {
            return Err(EffectError::UnknownManaAbility);
        };
        let mana_ab = mana
            .iter()
            .find(|ab| ab.id == ability_id)
            .ok_or(EffectError::UnknownManaAbility)?;

        let mut skip_source_tap = false;
        let mut pay_life: Option<RulesInteger> = None;
        let mut pay_mana: Option<ManaCost> = None;
        let mut restriction: Option<crate::mana::ManaRestriction> = None;
        let mut cursor = mana_ab.output.clone();
        while let ManaOutput::Modified { output, modifier } = cursor {
            match modifier {
                crate::mana::ManaOutputModifier::SkipSourceTap => {
                    skip_source_tap = true;
                    cursor = *output;
                }
                crate::mana::ManaOutputModifier::PayLife(amount) => {
                    pay_life = Some(match pay_life {
                        Some(prev) => prev.plus(&amount),
                        None => amount,
                    });
                    cursor = *output;
                }
                crate::mana::ManaOutputModifier::PayMana(cost) => {
                    pay_mana = Some(match pay_mana {
                        Some(mut prev) => {
                            prev.generic = prev.generic.plus(&cost.generic);
                            for (k, v) in cost.required {
                                let e = prev.required.entry(k).or_insert_with(|| 0.into());
                                *e = e.plus(&v);
                            }
                            prev
                        }
                        None => cost,
                    });
                    cursor = *output;
                }
                crate::mana::ManaOutputModifier::Restrict(
                    crate::mana::ManaOutputRestriction::Fixed(rule),
                ) => {
                    restriction = Some(rule);
                    cursor = *output;
                }
                _ => return Err(EffectError::UnknownManaAbility),
            }
        }
        if !skip_source_tap {
            return Err(EffectError::UnknownManaAbility);
        }
        if let Some(cost_life) = &pay_life
            && (!self.can_pay_life_at(&evaluated, actor, cost_life)
                || evaluated.mana_ability_life_costs_prohibited())
        {
            return Err(EffectError::InvalidCastResource);
        }
        let mana_spend = if let Some(cost) = &pay_mana {
            let spend_policy = self.general_mana_spend_policy(actor);
            let mut effective_cost = cost.clone();
            if !spend_policy.is_default() {
                crate::mana::apply_mana_spend_policy(
                    &mut effective_cost,
                    &spend_policy,
                    payment,
                    |kind| self.unrestricted_mana(actor, kind),
                )?;
            }
            Some((
                cost.clone(),
                self.prepare_mana_payment(&effective_cost, payment, actor)?,
            ))
        } else if payment.is_some() {
            return Err(EffectError::InvalidCastResource);
        } else {
            None
        };

        let ability = crate::mana::ManaAbilityRef::Emblem(emblem_id, ability_id);
        let mut next = self.clone();
        next.revision = revision;
        let mut append = RulesJournal::default();
        if let Some(cost_life) = pay_life {
            next.pay_life_at_cut(
                actor,
                cost_life,
                crate::occurrence::EventCause::ManaAbilityCost {
                    source: ObjectId::SENTINEL,
                    ability,
                },
                None,
                &mut append,
            )?;
        }
        if let Some((_cost, spend)) = mana_spend {
            next.spend_mana_lots(
                actor,
                &spend,
                &[],
                payment.map(|allocation| &allocation.from_lots),
            )?;
            next.debit_mana(actor, &spend);
        }
        match cursor {
            ManaOutput::Fixed(produced) => {
                let production = next.credit_mana_at_cut(
                    ObjectId::SENTINEL,
                    ability,
                    (actor, actor),
                    produced,
                    restriction,
                    false,
                    None,
                    &mut append,
                )?;
                Ok(ManaActivationProgress::new(
                    next,
                    ManaActivationResult::Complete { production },
                    append,
                ))
            }
            ManaOutput::ChooseColorHalf {
                half_amount,
                colors,
            } => {
                if colors.is_empty() {
                    return Err(EffectError::UnknownManaAbility);
                }
                let frame = ManaColorChoice {
                    revision,
                    source: ObjectId::SENTINEL,
                    ability,
                    chooser: parent.color_chooser(actor),
                    recipient: actor,
                    amount: half_amount,
                    colors,
                };
                next.pending_mana_color_half = true;
                next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                    frame: frame.clone(),
                    parent,
                    controller_damage: None,
                    triggered: false,
                    activation_controller: Some(actor),
                    restriction,
                    sacrificed_source: None,
                })));
                Ok(ManaActivationProgress::new(
                    next,
                    ManaActivationResult::Pending { frame },
                    append,
                ))
            }
            ManaOutput::ChooseColor { amount, colors } => {
                if colors.is_empty() {
                    return Err(EffectError::UnknownManaAbility);
                }
                let frame = ManaColorChoice {
                    revision,
                    source: ObjectId::SENTINEL,
                    ability,
                    chooser: parent.color_chooser(actor),
                    recipient: actor,
                    amount,
                    colors,
                };
                next.pending_work = Some(PendingWork::ManaColor(Box::new(ManaColorWork {
                    frame: frame.clone(),
                    parent,
                    controller_damage: None,
                    triggered: false,
                    activation_controller: Some(actor),
                    restriction,
                    sacrificed_source: None,
                })));
                Ok(ManaActivationProgress::new(
                    next,
                    ManaActivationResult::Pending { frame },
                    append,
                ))
            }
            _ => Err(EffectError::UnknownManaAbility),
        }
    }

    fn activate_pay_life_mana_rule(
        &self,
        revision: u64,
        actor: SeatId,
        source: ObjectId,
        rule_id: crate::characteristics::StaticAbilityId,
    ) -> Result<ManaActivationProgress, EffectError> {
        let evaluated = self.evaluated_characteristics_shared()?;
        self.check_player_wide_mana_activation_restrictions(actor, &evaluated)?;
        let Some((matched_src, _, life, add)) = self
            .active_pay_life_mana_rules(actor)
            .into_iter()
            .find(|(src, id, _, _)| {
                *id == rule_id && (*src == source || source == ObjectId::SENTINEL)
            })
        else {
            return Err(EffectError::UnknownManaAbility);
        };
        let cost_life = RulesInteger::from(i64::from(life));
        if !self
            .life
            .get(actor)
            .is_some_and(|current_life| *current_life >= cost_life)
        {
            return Err(EffectError::InvalidCastResource);
        }
        let mut next = self.clone();
        next.revision = revision;
        let mut append = RulesJournal::default();
        let ability = crate::mana::ManaAbilityRef::PayLifeRule(rule_id);
        next.pay_life_at_cut(
            actor,
            cost_life,
            crate::occurrence::EventCause::ManaAbilityCost {
                source: matched_src,
                ability,
            },
            None,
            &mut append,
        )?;
        let mut produced = add.required.clone();
        if add.generic.is_positive() {
            let entry = produced
                .entry(ManaType::Colourless)
                .or_insert_with(|| 0.into());
            *entry = entry.plus(&add.generic);
        }
        let production = next.credit_mana_at_cut(
            matched_src,
            ability,
            (actor, actor),
            produced,
            None,
            false,
            None,
            &mut append,
        )?;
        Ok(ManaActivationProgress::new(
            next,
            ManaActivationResult::Complete { production },
            append,
        ))
    }

    /// Active CR 116.2 temporary instant-speed payment actions currently available to `player`
    /// (`(rule_id, mana_cost)`). Returns empty when `player` does not currently have priority.
    pub fn active_instant_payment_actions(&self, player: SeatId) -> Vec<(u64, ManaCost)> {
        if self.ensure_resolution_or_idle().is_err()
            || self.window.validate_action_actor(player).is_err()
        {
            return Vec::new();
        }
        self.temporary_rules
            .iter()
            .filter_map(|active| {
                if active.consumed {
                    return None;
                }
                let crate::program::TemporaryRuleKind::PayCostAnyTimeAsInstant {
                    mana_cost, ..
                } = &active.rule
                else {
                    return None;
                };
                let applies = if active.resolved_players.is_empty() {
                    active.controller == player
                } else {
                    active.resolved_players.contains(&player)
                };
                applies.then(|| (active.id, mana_cost.clone()))
            })
            .collect()
    }

    /// Take a CR 116.2 / CR 611.2 temporary instant-speed payment special action (e.g. Guardian
    /// Angel's "Until end of turn, you may pay {1} any time you could cast an instant. If you do,
    /// prevent the next 1 damage that would be dealt to that permanent or player this turn.").
    ///
    /// Does not use the stack; requires `actor` to have priority and pay the rule's mana cost.
    pub fn take_instant_payment_action(
        &self,
        expected: u64,
        actor: SeatId,
        rule_id: u64,
        payment: Option<&ManaPayment>,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        self.window.validate_action_actor(actor)?;
        let Some(active) = self.temporary_rules.iter().find(|r| {
            !r.consumed
                && r.id == rule_id
                && matches!(
                    r.rule,
                    crate::program::TemporaryRuleKind::PayCostAnyTimeAsInstant { .. }
                )
                && if r.resolved_players.is_empty() {
                    r.controller == actor
                } else {
                    r.resolved_players.contains(&actor)
                }
        }) else {
            return Err(EffectError::ActivationConditionNotMet);
        };
        let crate::program::TemporaryRuleKind::PayCostAnyTimeAsInstant {
            mana_cost, action, ..
        } = &active.rule
        else {
            unreachable!()
        };
        let (spend, restricted_spend) = self.prepare_special_action_mana_payment(
            mana_cost,
            payment,
            actor,
            crate::mana::ManaSpecialAction::TemporaryInstantAction,
        )?;
        let mut next = self.clone();
        next.revision = revision;
        next.window = next.window.record_special_action(actor)?;
        let mut append = RulesJournal::default();
        next.spend_mana_lots(
            actor,
            &spend,
            &restricted_spend,
            payment.map(|allocation| &allocation.from_lots),
        )?;
        next.debit_restricted_mana(actor, &restricted_spend)?;
        next.debit_mana(actor, &spend);
        match action {
            crate::program::TemporaryInstantAction::PreventNextDamageToCapturedTarget {
                amount,
            } => {
                let target = active.target.ok_or(EffectError::InconsistentProgram)?;
                let protected = match target {
                    TargetRef::Object(id) => crate::damage::DamageEffectTarget::Permanent(id),
                    TargetRef::Player(seat) => crate::damage::DamageEffectTarget::Player(seat),
                    TargetRef::Stack(_) => return Err(EffectError::InconsistentProgram),
                };
                let source_entry = active
                    .source_entry
                    .ok_or(EffectError::InconsistentProgram)?;
                let shield = next.damage_state.add_shield(
                    source_entry,
                    protected,
                    RulesInteger::from(i64::from(*amount)),
                )?;
                let before = self.rules_snapshot(None)?;
                let created = crate::damage::DamageEffectCreation::Prevention {
                    shield,
                    instruction: 0,
                };
                next.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: source_entry,
                        instruction: 0,
                    },
                    &before,
                    None,
                    &mut append,
                    |_, _, _| {
                        Ok(vec![
                            crate::occurrence::RulesOccurrence::DamageEffectCreated(created),
                        ])
                    },
                )?;
            }
            crate::program::TemporaryInstantAction::ReturnCapturedObjectToOwnersHand => {
                let captured_obj = active
                    .resolved_objects
                    .iter()
                    .copied()
                    .next()
                    .or(match active.target {
                        Some(TargetRef::Object(id)) => Some(id),
                        _ => None,
                    });
                let Some(obj_id) = captured_obj else {
                    return Err(EffectError::ActivationConditionNotMet);
                };
                let Some(card) = next.window.cards().get(obj_id) else {
                    return Err(EffectError::ActivationConditionNotMet);
                };
                if card.owner() != actor {
                    return Err(EffectError::ActivationConditionNotMet);
                }
                let _ = next.move_zone_op_batch(&[(obj_id, ObjectDestination::Hand)])?;
                next.temporary_rules.retain(|r| r.id != active.id);
                next.sync_stoned_players();
            }
        }
        Ok(RulesTransition::new(next, (), append))
    }

    fn resolve_sacrificed_producible_output(
        &self,
        output: ManaOutput,
        sacrificed: ObjectId,
    ) -> Result<ManaOutput, EffectError> {
        match output {
            ManaOutput::SpecialColor(
                crate::mana::SpecialColorYield::SacrificedPermanentProducible,
            ) => {
                let types = self.producible_mana_for_object(sacrificed, true)?;
                Ok(match types.len() {
                    0 => ManaOutput::Fixed(BTreeMap::new()),
                    1 => {
                        let only = *types.iter().next().expect("checked non-empty");
                        ManaOutput::Fixed(BTreeMap::from([(only, 1.into())]))
                    }
                    _ => ManaOutput::ChooseColor {
                        amount: 1.into(),
                        colors: types,
                    },
                })
            }
            ManaOutput::Modified { modifier, output } => Ok(ManaOutput::Modified {
                modifier,
                output: Box::new(self.resolve_sacrificed_producible_output(*output, sacrificed)?),
            }),
            other => Ok(other),
        }
    }
}
