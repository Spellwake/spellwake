//! Counter placement by a resolving permanent ability.
use super::*;
use crate::stack_window::StackEntry;
use crate::{
    characteristics::{PowerToughnessCounters, WorldEvalCtx},
    occurrence::{EventCause, RulesOccurrence},
};

fn double_count(
    current: &crate::characteristics::EvaluatedCharacteristics,
    controller: SeatId,
) -> usize {
    let base = current.controlled_rules(controller, |ability| {
        matches!(
            ability,
            crate::characteristics::StaticContinuousAbility::Modifier {
                rule: crate::characteristics::StaticModifierRule::DoublePlacedCounters,
                ..
            }
        )
    });
    if base == 0 {
        return 0;
    }
    let meta = current
        .objects
        .values()
        .filter(|p| p.zone == ObjectZone::Battlefield)
        .map(|p| {
            p.active_battlefield_rules()
                .filter(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::DoubleDoublingEffects,
                            ..
                        }
                    )
                })
                .count()
        })
        .sum::<usize>();
    base.saturating_mul(meta.saturating_add(1))
}

fn doubling_factor(count: usize) -> RulesInteger {
    (0..count).fold(1.into(), |multiplier: RulesInteger, _| {
        multiplier.plus(&multiplier)
    })
}

/// One factor of two per applicable live replacement, from the pre-placement cut.
pub(super) fn controlled_counter_multiplier(
    current: &crate::characteristics::EvaluatedCharacteristics,
    controller: SeatId,
) -> RulesInteger {
    doubling_factor(double_count(current, controller))
}

pub(super) fn effect_counter_multiplier(
    current: &crate::characteristics::EvaluatedCharacteristics,
    object: ObjectId,
) -> RulesInteger {
    current
        .get(object)
        .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
        .and_then(|permanent| permanent.controller)
        .map_or_else(
            || 1.into(),
            |controller| controlled_counter_multiplier(current, controller),
        )
}

impl EffectWindow {
    pub(super) fn loyalty_transfer_source(
        &self,
        entry: &StackEntry,
    ) -> Result<Option<ObjectId>, EffectError> {
        let StackKind::TriggeredAbility { source } = entry.kind() else {
            return Err(EffectError::InconsistentProgram);
        };
        let source = source.id();
        Ok(self
            .current_characteristics(source)?
            .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
            .filter(|_| {
                self.counters_of_kind(source, CounterKind::Loyalty)
                    .is_positive()
            })
            .map(|_| source))
    }

    pub(super) fn adjusted_pt_counters(
        &mut self,
        battlefield_before: &crate::characteristics::EvaluatedCharacteristics,
        object: ObjectId,
        mut counters: PowerToughnessCounters,
        entering: Option<&ObjectCharacteristics>,
    ) -> Result<PowerToughnessCounters, EffectError> {
        let Some(permanent) = entering
            .or_else(|| battlefield_before.get(object))
            .filter(|permanent| permanent.zone == ObjectZone::Battlefield)
        else {
            return Ok(counters);
        };
        let controller = permanent
            .controller
            .ok_or(EffectError::InconsistentProgram)?;
        let doublers = double_count(battlefield_before, controller);
        let additional = counters.plus_one.is_positive() && permanent.has_battlefield_rule(|ability| {
            matches!(ability, crate::characteristics::StaticContinuousAbility::Modifier { rule: crate::characteristics::StaticModifierRule::AdditionalSelfPlusOneCounter, .. })
        });
        let selector_eval = if let Some(entering_obj) = entering
            && !battlefield_before.objects.contains_key(&object)
        {
            let mut with_entering = battlefield_before.clone();
            with_entering.objects.insert(object, entering_obj.clone());
            std::borrow::Cow::Owned(with_entering)
        } else {
            std::borrow::Cow::Borrowed(battlefield_before)
        };
        if counters.plus_one.is_positive() {
            if self.permanent_counter_prevented(&selector_eval, object, CounterKind::PlusOne) {
                counters.plus_one = 0.into();
            } else {
                let (non_eff_add, mut static_factors, eff_add, eff_factors, halve_count) = self
                    .collect_static_counter_modifiers(
                        &selector_eval,
                        object,
                        CounterKind::PlusOne,
                        entering.is_some(),
                    );
                let static_add = non_eff_add.plus(&RulesInteger::from(eff_add));
                static_factors.extend(eff_factors);
                let total_add = static_add.plus(&RulesInteger::from(i64::from(additional)));
                let double_doublers = self.count_double_doubling_effects(&selector_eval);
                let mut mult_factors: Vec<usize> =
                    Vec::with_capacity(doublers.saturating_add(static_factors.len()));
                mult_factors.resize(doublers, 2);
                for factor in static_factors {
                    mult_factors.push(Self::adjust_doubling_factor(
                        usize::from(factor),
                        double_doublers,
                    ));
                }
                let has_add_delta = total_add != RulesInteger::from(0);
                let mults_before_addition =
                    if (has_add_delta || halve_count > 0) && !mult_factors.is_empty() {
                        self.counter_replacement_order(
                            controller,
                            object,
                            counters.clone(),
                            mult_factors.len(),
                        )?
                    } else {
                        mult_factors.len()
                    };
                if mult_factors.is_empty() && has_add_delta && halve_count > 0 {
                    // CR 616.1e + CR 614.7: Affected permanent's controller chooses the order
                    // between additive replacements (e.g. Hardened Scales / Vizier of Remedies)
                    // and opposing halvers (e.g. Vorinclex): `halves_before_addition` halvers
                    // apply first, then if at least 1 counter remains (CR 614.7), `+total_add`
                    // applies (clamped >= 0), then any remaining halvers apply.
                    let halves_before_addition = self.counter_replacement_order(
                        controller,
                        object,
                        counters.clone(),
                        halve_count,
                    )?;
                    for _ in 0..halves_before_addition {
                        counters.plus_one = counters.plus_one.nonnegative_half_rounded_down();
                    }
                    if counters.plus_one.is_positive() {
                        counters.plus_one = counters.plus_one.plus(&total_add).max(0.into());
                    }
                    for _ in halves_before_addition..halve_count {
                        counters.plus_one = counters.plus_one.nonnegative_half_rounded_down();
                    }
                } else {
                    for &factor in &mult_factors[..mults_before_addition] {
                        counters.plus_one = counters.plus_one.times(&RulesInteger::from(
                            i64::try_from(factor).unwrap_or(i64::MAX),
                        ));
                    }
                    if total_add != RulesInteger::from(0) {
                        counters.plus_one = counters.plus_one.plus(&total_add).max(0.into());
                    } else if halve_count > 0 {
                        for _ in 0..halve_count {
                            counters.plus_one = counters.plus_one.nonnegative_half_rounded_down();
                        }
                    }
                    for &factor in &mult_factors[mults_before_addition..] {
                        counters.plus_one = counters.plus_one.times(&RulesInteger::from(
                            i64::try_from(factor).unwrap_or(i64::MAX),
                        ));
                    }
                    if total_add != RulesInteger::from(0) {
                        for _ in 0..halve_count {
                            counters.plus_one = counters.plus_one.nonnegative_half_rounded_down();
                        }
                    }
                }
            }
        }
        if counters.minus_one.is_positive() {
            let multiplier = doubling_factor(doublers);
            counters.minus_one = counters.minus_one.times(&multiplier);
            counters.minus_one = self.apply_static_counter_modifiers(
                battlefield_before,
                object,
                CounterKind::MinusOne,
                counters.minus_one,
                entering,
            );
        }
        Ok(counters)
    }

    fn collect_static_counter_modifiers(
        &self,
        selector_eval: &crate::characteristics::EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
        is_entering: bool,
    ) -> (RulesInteger, Vec<u8>, i64, Vec<u8>, usize) {
        let mut non_effect_add = RulesInteger::from(0);
        let mut non_effect_factors: Vec<u8> = Vec::new();
        let mut effect_only_add = 0i64;
        let mut effect_only_factors: Vec<u8> = Vec::new();
        let mut halve_count: usize = 0;
        let excluded_subtypes = BTreeSet::new();
        let target_ctrl = selector_eval.get(object).and_then(|p| p.controller);
        // CR 122.6: If a permanent enters the battlefield with counters on it, the player who
        // controls that permanent is the one who puts those counters on it (even if an opponent's
        // spell or ability caused it to enter).
        let putting_actor = if is_entering {
            target_ctrl
        } else {
            self.window
                .resolving()
                .map(|e| e.controller())
                .or(target_ctrl)
        };
        for source in selector_eval
            .objects
            .values()
            .filter(|perm| perm.zone == ObjectZone::Battlefield)
        {
            let Some(source_ctrl) = source.controller else {
                continue;
            };
            for ability in source
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
            {
                let active = source.abilities.continuous == Some(ability.id())
                    || source
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id());
                if !active {
                    continue;
                }
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::DoubleActorPlacedCounters,
                    ..
                } = ability
                    && putting_actor == Some(source_ctrl)
                {
                    non_effect_factors.push(2);
                }
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::HalveOpponentCounters,
                    ..
                } = ability
                    && putting_actor.is_some_and(|c| c != source_ctrl)
                {
                    halve_count += 1;
                }
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ModifyCounters {
                            selector,
                            counter_kind,
                            add,
                            multiply,
                            effect_only,
                        },
                    ..
                } = ability
                    && counter_kind.is_none_or(|k| k == kind)
                    && crate::characteristics::selector_matches_permanent_with_state(
                        self.window.cards(),
                        selector_eval,
                        source.object,
                        source_ctrl,
                        selector,
                        object,
                        &self.name_rules,
                        Some(&self.characteristics),
                    )
                {
                    if *effect_only {
                        effect_only_add = effect_only_add.saturating_add(i64::from(*add));
                        if *multiply > 1 {
                            effect_only_factors.push(*multiply);
                        }
                    } else {
                        non_effect_add = non_effect_add.plus(&RulesInteger::from(i64::from(*add)));
                        if *multiply > 1 {
                            non_effect_factors.push(*multiply);
                        }
                    }
                }
                // CR 122.6 / 614.1c: Entering-with-counters paths evaluate static counter
                // modifiers directly (without calling `apply_put_counters_event_replacement`),
                // so `EventReplacement::PutCounters` modifiers such as Lae'zel, Vlaakith's
                // Champion must also apply here when `is_entering` is true.
                if is_entering
                    && let crate::characteristics::StaticContinuousAbility::EventReplacement {
                        event:
                            crate::characteristics::ReplaceableEvent::PutCounters {
                                selector: Some(filter),
                                kind: req_kind,
                                modular_only: false,
                                ..
                            },
                        condition,
                        action:
                            crate::characteristics::StaticReplacementAction::ModifyAmount {
                                add,
                                multiply,
                            },
                        ..
                    } = ability
                    && req_kind.is_none_or(|req| req == kind)
                    && selector_eval.get(object).is_some_and(|perm| {
                        self.matches_object_filter(
                            *filter,
                            perm,
                            source_ctrl,
                            Some(source.object),
                            &excluded_subtypes,
                            selector_eval,
                        )
                    })
                    && condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            selector_eval,
                            cond,
                            Some(source.object),
                            source_ctrl,
                            target_ctrl,
                        )
                    })
                {
                    let add_val = if let crate::program::ValueExpr::Literal(v) = add.as_ref() {
                        v.clone()
                    } else {
                        let ctx = WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &selector_eval.objects,
                            source: source.object,
                            controller: source_ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: Some(object),
                            related_player: target_ctrl,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_value_expr(&ctx, add)
                    };
                    non_effect_add = non_effect_add.plus(&add_val);
                    if *multiply > 1 {
                        non_effect_factors.push(*multiply);
                    }
                }
            }
        }
        for active in &self.temporary_rules {
            if active.consumed {
                continue;
            }
            let crate::program::TemporaryRuleKind::TemporaryStatic { ability, .. } = &active.rule
            else {
                continue;
            };
            let source_ctrl = active.controller;
            if let crate::characteristics::StaticContinuousAbility::Modifier {
                rule: crate::characteristics::StaticModifierRule::DoubleActorPlacedCounters,
                ..
            } = ability.as_ref()
                && putting_actor == Some(source_ctrl)
            {
                non_effect_factors.push(2);
            }
            if let crate::characteristics::StaticContinuousAbility::Modifier {
                rule: crate::characteristics::StaticModifierRule::HalveOpponentCounters,
                ..
            } = ability.as_ref()
                && putting_actor.is_some_and(|c| c != source_ctrl)
            {
                halve_count += 1;
            }
            if let crate::characteristics::StaticContinuousAbility::Modifier {
                rule:
                    crate::characteristics::StaticModifierRule::ModifyCounters {
                        selector,
                        counter_kind,
                        add,
                        multiply,
                        effect_only,
                    },
                ..
            } = ability.as_ref()
                && counter_kind.is_none_or(|k| k == kind)
                && crate::characteristics::selector_matches_permanent_with_state(
                    self.window.cards(),
                    selector_eval,
                    active.source_object.unwrap_or(object),
                    source_ctrl,
                    selector,
                    object,
                    &self.name_rules,
                    Some(&self.characteristics),
                )
            {
                if *effect_only {
                    effect_only_add = effect_only_add.saturating_add(i64::from(*add));
                    if *multiply > 1 {
                        effect_only_factors.push(*multiply);
                    }
                } else {
                    non_effect_add = non_effect_add.plus(&RulesInteger::from(i64::from(*add)));
                    if *multiply > 1 {
                        non_effect_factors.push(*multiply);
                    }
                }
            }
            if is_entering
                && let crate::characteristics::StaticContinuousAbility::EventReplacement {
                    event:
                        crate::characteristics::ReplaceableEvent::PutCounters {
                            selector: Some(filter),
                            kind: req_kind,
                            modular_only: false,
                            ..
                        },
                    condition,
                    action:
                        crate::characteristics::StaticReplacementAction::ModifyAmount { add, multiply },
                    ..
                } = ability.as_ref()
                && req_kind.is_none_or(|req| req == kind)
                && selector_eval.get(object).is_some_and(|perm| {
                    self.matches_object_filter(
                        *filter,
                        perm,
                        source_ctrl,
                        active.source_object,
                        &excluded_subtypes,
                        selector_eval,
                    )
                })
                && condition.as_deref().is_none_or(|cond| {
                    self.eval_static_source_condition_at(
                        selector_eval,
                        cond,
                        active.source_object,
                        source_ctrl,
                        target_ctrl,
                    )
                })
            {
                let add_val = if let crate::program::ValueExpr::Literal(v) = add.as_ref() {
                    v.clone()
                } else {
                    let ctx = WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: self.current_step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &selector_eval.objects,
                        source: active.source_object.unwrap_or(ObjectId::SENTINEL),
                        controller: source_ctrl,
                        name_rules: &self.name_rules,
                        trigger_subject: Some(object),
                        related_player: target_ctrl,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    crate::characteristics::eval_world_value_expr(&ctx, add)
                };
                non_effect_add = non_effect_add.plus(&add_val);
                if *multiply > 1 {
                    non_effect_factors.push(*multiply);
                }
            }
        }
        (
            non_effect_add,
            non_effect_factors,
            effect_only_add,
            effect_only_factors,
            halve_count,
        )
    }

    /// Apply counter replacement modifiers for effect-driven non-`+1/+1` placements,
    /// applying additive replacements (e.g. Winding Constrictor / Pir) before multiplicative
    /// replacements (e.g. Doubling Season / Vorinclex) and before halving per CR 616.1e.
    pub(super) fn apply_effect_counter_modifiers(
        &self,
        battlefield_before: &crate::characteristics::EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
        amount: RulesInteger,
        entering: Option<&ObjectCharacteristics>,
    ) -> RulesInteger {
        self.apply_static_counter_modifiers_with_origin(
            battlefield_before,
            object,
            kind,
            amount,
            entering,
            true,
            true,
        )
    }

    pub(super) fn apply_static_counter_modifiers(
        &self,
        battlefield_before: &crate::characteristics::EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
        amount: RulesInteger,
        entering: Option<&ObjectCharacteristics>,
    ) -> RulesInteger {
        self.apply_static_counter_modifiers_with_origin(
            battlefield_before,
            object,
            kind,
            amount,
            entering,
            true,
            false,
        )
    }

    /// CR 609.1 / 614.16 / 714.3c: Apply counter-placement replacement effects to a non-effect
    /// turn-based action (such as a Saga's precombat main lore counter). Non-`effect_only` rules
    /// (e.g., Level 3 Innkeeper's Talent, Vorinclex) apply directly; if any effect modifies the
    /// placement, CR 614.16 causes `effect_only` rules (e.g., Doubling Season) to apply as well.
    pub(super) fn apply_tba_counter_modifiers(
        &self,
        current: &crate::characteristics::EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
        amount: RulesInteger,
    ) -> RulesInteger {
        self.apply_static_counter_modifiers_with_origin(
            current, object, kind, amount, None, false, true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_static_counter_modifiers_with_origin(
        &self,
        battlefield_before: &crate::characteristics::EvaluatedCharacteristics,
        object: ObjectId,
        kind: CounterKind,
        mut amount: RulesInteger,
        entering: Option<&ObjectCharacteristics>,
        is_effect: bool,
        include_effect_multiplier: bool,
    ) -> RulesInteger {
        if !amount.is_positive() {
            return 0.into();
        }
        let selector_eval = if let Some(entering_obj) = entering
            && !battlefield_before.objects.contains_key(&object)
        {
            let mut with_entering = battlefield_before.clone();
            with_entering.objects.insert(object, entering_obj.clone());
            std::borrow::Cow::Owned(with_entering)
        } else {
            std::borrow::Cow::Borrowed(battlefield_before)
        };
        if self.permanent_counter_prevented(&selector_eval, object, kind) {
            return 0.into();
        }
        let mut modified_by_effect = is_effect;
        let (non_eff_add, non_eff_factors, eff_add, eff_factors, halve_count) =
            self.collect_static_counter_modifiers(&selector_eval, object, kind, entering.is_some());
        let double_doublers = self.count_double_doubling_effects(&selector_eval);
        let mut remaining_halves = halve_count;
        let zero = RulesInteger::from(0);
        if non_eff_add != zero || !non_eff_factors.is_empty() {
            modified_by_effect = true;
        } else if !is_effect && remaining_halves > 0 {
            // CR 614.16 / 715.3c: For a non-effect TBA (e.g. Saga lore counter) with only an
            // opposing halver (e.g. Vorinclex) and `effect_only` doublers (e.g. Doubling Season),
            // the halver must modify the event first; if halving reduces the placement to 0,
            // no counters are placed and Doubling Season never applies.
            for _ in 0..remaining_halves {
                amount = amount.nonnegative_half_rounded_down();
            }
            remaining_halves = 0;
            if !amount.is_positive() {
                return 0.into();
            }
            modified_by_effect = true;
        }
        if non_eff_add != zero {
            amount = amount.plus(&non_eff_add).max(0.into());
        }
        if modified_by_effect && eff_add != 0 {
            amount = amount.plus(&RulesInteger::from(eff_add)).max(0.into());
        }
        if !amount.is_positive() {
            return 0.into();
        }
        for factor in non_eff_factors {
            let eff = Self::adjust_doubling_factor(usize::from(factor), double_doublers);
            amount = amount.times(&RulesInteger::from(i64::try_from(eff).unwrap_or(i64::MAX)));
        }
        if modified_by_effect {
            // CR 614.16 / 715.3c / 616.1e: Apply `effect_only` multipliers (e.g. Doubling Season)
            // after additive replacements (e.g. Winding Constrictor) and before opposing halvers.
            if include_effect_multiplier {
                let mult = effect_counter_multiplier(&selector_eval, object);
                if mult > 1.into() {
                    amount = amount.times(&mult);
                }
            }
            for factor in eff_factors {
                let eff = Self::adjust_doubling_factor(usize::from(factor), double_doublers);
                amount = amount.times(&RulesInteger::from(i64::try_from(eff).unwrap_or(i64::MAX)));
            }
        }
        for _ in 0..remaining_halves {
            amount = amount.nonnegative_half_rounded_down();
        }
        amount
    }

    /// Place counters moved from another permanent onto `destination`, applying replacement modifiers
    /// and emitting counter-placed occurrences under the originating instruction cause.
    pub(super) fn place_moved_counters(
        &mut self,
        entry: StackEntryId,
        instruction: usize,
        destination: ObjectId,
        moved: &BTreeMap<CounterKind, RulesInteger>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if moved.is_empty()
            || !self
                .window
                .cards()
                .get(destination)
                .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
        {
            return Ok(());
        }
        let cause = EventCause::Instruction { entry, instruction };
        let before = self.rules_snapshot(None)?;
        let mut pt_raw = PowerToughnessCounters::default();
        let mut named: Vec<(CounterKind, RulesInteger)> = Vec::new();
        for (&kind, amount) in moved {
            if !amount.is_positive()
                || self.permanent_counter_prevented(&before.view().evaluated, destination, kind)
            {
                continue;
            }
            match kind {
                CounterKind::PlusOne => pt_raw.plus_one = pt_raw.plus_one.plus(amount),
                CounterKind::MinusOne => pt_raw.minus_one = pt_raw.minus_one.plus(amount),
                other => named.push((other, amount.clone())),
            }
        }
        let mut pt_record = None;
        if pt_raw.valid_placement() {
            let added =
                self.adjusted_pt_counters(&before.view().evaluated, destination, pt_raw, None)?;
            if added.valid_placement() {
                let previous = self.characteristics.counters(destination);
                self.characteristics.place_counters(destination, &added)?;
                let after = self.characteristics.counters(destination);
                pt_record = Some((previous, added, after));
            }
        }
        let mut named_occurrences = Vec::with_capacity(named.len());
        for (kind, amount) in named {
            let old = self.counters_of_kind(destination, kind);
            let added = self.apply_effect_counter_modifiers(
                &before.view().evaluated,
                destination,
                kind,
                amount,
                None,
            );
            if !added.is_positive() {
                continue;
            }
            let after = old.plus(&added);
            self.characteristics
                .named_permanent_counters_mut(kind)
                .ok_or(EffectError::InconsistentProgram)?
                .insert(destination, after.clone());
            if kind.keyword_counter_ability().is_some() {
                self.characteristics
                    .refresh_keyword_counter_grant(entry, destination, kind)?;
            }
            named_occurrences.push(match kind {
                CounterKind::Loyalty => RulesOccurrence::LoyaltyCountersChanged {
                    object: destination,
                    before: old,
                    after,
                },
                CounterKind::Charge => RulesOccurrence::ChargeCountersChanged {
                    object: destination,
                    before: old,
                    after,
                },
                CounterKind::Storage => RulesOccurrence::StorageCountersChanged {
                    object: destination,
                    before: old,
                    after,
                },
                CounterKind::Suspect => RulesOccurrence::SuspectCountersChanged {
                    object: destination,
                    before: old,
                    after,
                },
                _ => RulesOccurrence::PermanentCounterChanged {
                    object: destination,
                    kind,
                    before: old,
                    after,
                },
            });
        }
        if pt_record.is_none() && named_occurrences.is_empty() {
            return Ok(());
        }
        self.emit_from(cause, &before, None, append, |old, new, _| {
            let mut occurrences =
                Vec::with_capacity(named_occurrences.len() + usize::from(pt_record.is_some()));
            if let Some((prev, added, after)) = pt_record.clone() {
                occurrences.push(RulesOccurrence::CountersPlaced {
                    object: destination,
                    before_appearance: Box::new(
                        old.appearance(destination)
                            .ok_or(EffectError::InconsistentProgram)?,
                    ),
                    after_appearance: Box::new(
                        new.appearance(destination)
                            .ok_or(EffectError::InconsistentProgram)?,
                    ),
                    before: prev,
                    added,
                    after,
                });
            }
            occurrences.extend(named_occurrences.clone());
            Ok(occurrences)
        })
    }

    pub(super) fn place_plus_one_counter_amount(
        &mut self,
        selected: Vec<ObjectId>,
        amount: RulesInteger,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.place_divided_plus_one_counters(
            selected
                .into_iter()
                .map(|object| (object, amount.clone()))
                .collect(),
            cause,
            append,
        )
    }

    pub(super) fn place_divided_plus_one_counters(
        &mut self,
        selected: Vec<(ObjectId, RulesInteger)>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.place_divided_counters(CounterKind::PlusOne, selected, cause, append)
    }

    pub(super) fn place_divided_counters(
        &mut self,
        kind: CounterKind,
        selected: Vec<(ObjectId, RulesInteger)>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let _ = self.place_divided_counters_recorded(kind, selected, cause, append)?;
        Ok(())
    }

    pub(super) fn place_divided_counters_recorded(
        &mut self,
        kind: CounterKind,
        selected: Vec<(ObjectId, RulesInteger)>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<Vec<(ObjectId, RulesInteger)>, EffectError> {
        let selected: Vec<(ObjectId, RulesInteger)> = selected
            .into_iter()
            .filter(|(id, amount)| amount.is_positive() && self.window.cards().get(*id).is_some())
            .collect();
        if selected.is_empty() {
            return Ok(Vec::new());
        }
        let cause_source = match cause {
            EventCause::Instruction { entry: eid, .. } => self
                .window
                .entries()
                .iter()
                .find(|e| e.id() == eid)
                .and_then(|e| self.entry_source_object(Some(e))),
            _ => None,
        };
        let before = self.rules_snapshot(None)?;
        if matches!(kind, CounterKind::PlusOne | CounterKind::MinusOne) {
            let selected = selected
                .into_iter()
                .map(|(object, amount)| {
                    let added = if kind == CounterKind::PlusOne {
                        PowerToughnessCounters {
                            plus_one: amount,
                            minus_one: 0.into(),
                        }
                    } else {
                        PowerToughnessCounters {
                            plus_one: 0.into(),
                            minus_one: amount,
                        }
                    };
                    self.adjusted_pt_counters(&before.view().evaluated, object, added, None)
                        .map(|counters| (object, counters))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let selected: Vec<_> = selected
                .into_iter()
                .filter(|(_, added)| added.valid_placement())
                .collect();
            for (object, added) in &selected {
                self.characteristics.place_counters(*object, added)?;
                if let Some(src) = cause_source {
                    if added.plus_one.is_positive() {
                        self.characteristics.record_counter_put_by_source(
                            src,
                            CounterKind::PlusOne,
                            *object,
                        );
                    }
                    if added.minus_one.is_positive() {
                        self.characteristics.record_counter_put_by_source(
                            src,
                            CounterKind::MinusOne,
                            *object,
                        );
                    }
                }
            }
            let recorded: Vec<(ObjectId, RulesInteger)> = selected
                .iter()
                .filter_map(|(object, added)| {
                    let amt = if kind == CounterKind::PlusOne {
                        &added.plus_one
                    } else {
                        &added.minus_one
                    };
                    amt.is_positive().then(|| (*object, amt.clone()))
                })
                .collect();
            self.emit_from(cause, &before, None, append, |old, new, _| {
                selected
                    .into_iter()
                    .map(|(object, added)| {
                        Ok(RulesOccurrence::CountersPlaced {
                            object,
                            before: old.characteristics.counters(object),
                            after: new.characteristics.counters(object),
                            added,
                            before_appearance: Box::new(
                                old.appearance(object)
                                    .ok_or(EffectError::InconsistentProgram)?,
                            ),
                            after_appearance: Box::new(
                                new.appearance(object)
                                    .ok_or(EffectError::InconsistentProgram)?,
                            ),
                        })
                    })
                    .collect()
            })?;
            return Ok(recorded);
        }
        let mut occurrences = Vec::with_capacity(selected.len());
        let mut recorded = Vec::with_capacity(selected.len());
        for (object, amount) in selected {
            let old = self.counters_of_kind(object, kind);
            let mut added = self.apply_effect_counter_modifiers(
                &before.view().evaluated,
                object,
                kind,
                amount,
                None,
            );
            if let Some(max) =
                self.permanent_counter_max_cap(&before.view().evaluated, object, kind)
            {
                let room = RulesInteger::from(i64::from(max)).minus(&old);
                if !room.is_positive() {
                    added = 0.into();
                } else if added > room {
                    added = room;
                }
            }
            if !added.is_positive() {
                continue;
            }
            recorded.push((object, added.clone()));
            let after = old.plus(&added);
            self.characteristics
                .named_permanent_counters_mut(kind)
                .ok_or(EffectError::InconsistentProgram)?
                .insert(object, after.clone());
            if let Some(src) = cause_source {
                self.characteristics
                    .record_counter_put_by_source(src, kind, object);
            }
            if kind.keyword_counter_ability().is_some()
                && let EventCause::Instruction { entry: eid, .. } = cause
            {
                self.characteristics
                    .refresh_keyword_counter_grant(eid, object, kind)?;
            }
            occurrences.push(if kind == CounterKind::Loyalty {
                RulesOccurrence::LoyaltyCountersChanged {
                    object,
                    before: old,
                    after,
                }
            } else {
                RulesOccurrence::PermanentCounterChanged {
                    object,
                    kind,
                    before: old,
                    after,
                }
            });
        }
        self.emit_from(cause, &before, None, append, |_, _, _| Ok(occurrences))?;
        Ok(recorded)
    }
}
