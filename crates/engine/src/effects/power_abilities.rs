//! Chosen creatures pay crew and saddle together before either ability resolves.
use super::*;
use crate::{
    activated::{PowerAbility, SourceCost},
    characteristics::{
        ResolvedDuration, ResolvedPart, ResolvedParts, StaticContinuousAbility, StaticModifierRule,
        SubtypeOperation, TypeChange, TypeOperation, selector_matches_permanent,
    },
    occurrence::{EventCause, RulesOccurrence},
};
impl EffectWindow {
    fn power_ability_contribution(
        &self,
        kind: PowerAbility,
        source: ObjectId,
        contributor: ObjectId,
        current: &EvaluatedCharacteristics,
    ) -> (bool, RulesInteger, RulesInteger) {
        let matches_kind = |abilities: u8| -> bool {
            match kind {
                PowerAbility::Crew => (abilities & 1) != 0,
                PowerAbility::Saddle => (abilities & 2) != 0,
                PowerAbility::Station => {
                    (abilities & 4) != 0
                        || ((abilities & 8) != 0
                            && current.get(source).is_some_and(|s| {
                                s.current_artifact_subtypes
                                    .contains(&crate::program::ArtifactSubtype::Spacecraft)
                            }))
                }
            }
        };
        let mut use_toughness = false;
        let mut total_bonus = RulesInteger::from(0);
        let mut total_multiplier = RulesInteger::from(1);
        let mut apply_rule = |src: ObjectId, ctrl: SeatId, rule: &StaticContinuousAbility| {
            if let StaticContinuousAbility::Modifier {
                rule:
                    StaticModifierRule::CrewAndSaddlePowerBonus {
                        selector,
                        abilities,
                        contribution,
                    },
                ..
            } = rule
                && matches_kind(*abilities)
                && selector_matches_permanent(
                    self.window.cards(),
                    current,
                    src,
                    ctrl,
                    selector,
                    contributor,
                    &self.name_rules,
                )
            {
                match contribution {
                    crate::characteristics::PowerAbilityContribution::Bonus(bonus) => {
                        total_bonus = total_bonus.plus(&RulesInteger::from(i64::from(*bonus)));
                    }
                    crate::characteristics::PowerAbilityContribution::UseToughness => {
                        use_toughness = true;
                    }
                    crate::characteristics::PowerAbilityContribution::Multiply(factor) => {
                        total_multiplier =
                            total_multiplier.times(&RulesInteger::from(i64::from(*factor)));
                    }
                }
            }
        };
        for perm in current.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for rule in perm.active_battlefield_rules() {
                apply_rule(perm.object, perm_ctrl, rule);
            }
        }
        for active in &self.temporary_rules {
            if let Some(ab) = self.active_temporary_static(active, current) {
                apply_rule(
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    ab,
                );
            }
        }
        for (owner, rule) in &current.emblem_rules {
            apply_rule(ObjectId::SENTINEL, *owner, rule);
        }
        (use_toughness, total_bonus, total_multiplier)
    }

    /// Check whether `contributors` (a single permanent) can pay an active
    /// `StaticContinuousAbility::AlternativePowerCost` on `source` instead of normal crew/saddle.
    pub fn matching_alternative_power_cost(
        &self,
        kind: PowerAbility,
        source: ObjectId,
        actor: SeatId,
        contributors: &[ObjectId],
        current: &EvaluatedCharacteristics,
    ) -> Option<(crate::effects::CounterKind, u8)> {
        let [target] = contributors else {
            return None;
        };
        let target_view = current.get(*target)?;
        if target_view.zone != ObjectZone::Battlefield {
            return None;
        }
        let source_view = current.get(source)?;
        let source_ctrl = source_view.controller?;
        if source_ctrl != actor {
            return None;
        }
        for rule in source_view.active_battlefield_rules() {
            if let StaticContinuousAbility::AlternativePowerCost {
                kind: rule_kind,
                remove_counter,
                amount,
                from_filter,
                ..
            } = rule
                && *rule_kind == kind
                && self.matches_object_filter(
                    **from_filter,
                    target_view,
                    actor,
                    Some(source),
                    &BTreeSet::new(),
                    current,
                )
                && self.counters_of_kind(*target, *remove_counter)
                    >= RulesInteger::from(i64::from(*amount))
            {
                return Some((*remove_counter, *amount));
            }
        }
        None
    }

    /// Evaluate one contributor with the same restrictions and modifiers used
    /// for payment. The caller checks timing, distinctness and the group total.
    pub fn normal_power_contribution(
        &self,
        kind: PowerAbility,
        source: ObjectId,
        actor: SeatId,
        member: ObjectId,
        current: &EvaluatedCharacteristics,
    ) -> Result<RulesInteger, EffectError> {
        let view = current
            .get(member)
            .ok_or(EffectError::InvalidPowerContributors)?;
        if member == source
            || view.zone != ObjectZone::Battlefield
            || view.controller != Some(actor)
            || !view.is_creature()
            || (kind == PowerAbility::Crew
                && view
                    .blocking_restrictions
                    .contains(&crate::characteristics::BlockingRestriction::CannotCrewVehicles))
            || !self
                .window
                .cards()
                .get(member)
                .is_some_and(|object| object.tapped() == Some(false))
        {
            return Err(EffectError::InvalidPowerContributors);
        }
        let stats = &view
            .power_toughness
            .as_ref()
            .ok_or(EffectError::InconsistentProgram)?
            .derived;
        let (use_toughness, bonus, multiplier) =
            self.power_ability_contribution(kind, source, member, current);
        let base_stat = if use_toughness {
            &stats.toughness
        } else {
            &stats.power
        };
        Ok(base_stat.times(&multiplier).plus(&bonus))
    }

    pub(super) fn validate_normal_power_contributors(
        &self,
        cost: SourceCost,
        source: ObjectId,
        actor: SeatId,
        contributors: &[ObjectId],
        current: &EvaluatedCharacteristics,
        turn: Option<&TurnScheduler>,
    ) -> Result<(), EffectError> {
        let (kind, minimum) = cost.power_cost().ok_or(EffectError::NotAbilitySource)?;
        if kind == PowerAbility::Station && contributors.len() != 1 {
            return Err(EffectError::InvalidPowerContributors);
        }
        if matches!(kind, PowerAbility::Saddle | PowerAbility::Station) {
            validate_main_phase(&self.window, turn, actor)?;
        }
        let mut seen = BTreeSet::new();
        let mut power = RulesInteger::from(0);
        for &member in contributors {
            if !seen.insert(member) {
                return Err(EffectError::InvalidPowerContributors);
            }
            power =
                power.plus(&self.normal_power_contribution(kind, source, actor, member, current)?);
        }
        let required = RulesInteger::try_from(minimum.to_string())
            .map_err(|_| EffectError::InconsistentProgram)?;
        if kind != PowerAbility::Station && power < required {
            return Err(EffectError::InvalidPowerContributors);
        }
        Ok(())
    }

    pub(super) fn validate_power_contributors(
        &self,
        cost: SourceCost,
        source: ObjectId,
        actor: SeatId,
        contributors: &[ObjectId],
        current: &EvaluatedCharacteristics,
        turn: Option<&TurnScheduler>,
    ) -> Result<(), EffectError> {
        let (kind, _) = cost.power_cost().ok_or(EffectError::NotAbilitySource)?;
        if self
            .validate_normal_power_contributors(cost, source, actor, contributors, current, turn)
            .is_ok()
        {
            return Ok(());
        }
        if matches!(kind, PowerAbility::Saddle | PowerAbility::Station) {
            validate_main_phase(&self.window, turn, actor)?;
        }
        if self
            .matching_alternative_power_cost(kind, source, actor, contributors, current)
            .is_some()
        {
            return Ok(());
        }
        Err(EffectError::InvalidPowerContributors)
    }

    pub(super) fn resolve_power_ability(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        kind: PowerAbility,
        instruction: usize,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let StackKind::ActivatedAbility { source } = entry.kind() else {
            return Err(EffectError::InconsistentProgram);
        };
        let source = source.id();
        if !self
            .window
            .cards()
            .get(source)
            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
        {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        let mut charge_placed = None;
        let effect = match kind {
            PowerAbility::Station => {
                let [contributor] = entry.power_contributors() else {
                    return Err(EffectError::InconsistentProgram);
                };
                let evaluated = self.evaluated_characteristics()?;
                let (use_toughness, bonus, multiplier) = self.power_ability_contribution(
                    PowerAbility::Station,
                    source,
                    *contributor,
                    &evaluated,
                );
                let power = self.growth_stats(*contributor, &evaluated).map_or_else(
                    || 0.into(),
                    |pair| {
                        let base = if use_toughness {
                            pair.toughness
                        } else {
                            pair.power
                        };
                        base.times(&multiplier).plus(&bonus).max(0.into())
                    },
                );
                let added = power.times(&super::permanent_counters::effect_counter_multiplier(
                    &before.view().evaluated,
                    source,
                ));
                if added.is_positive() {
                    let counters = self
                        .characteristics
                        .charge
                        .entry(source)
                        .or_insert_with(|| 0.into());
                    *counters = counters.plus(&added);
                }
                charge_placed = Some(added);
                None
            }
            PowerAbility::Crew => Some(self.characteristics.add_effect(
                entry.id(),
                source,
                ResolvedParts(vec![ResolvedPart::Type(TypeChange {
                    types: TypeOperation::Add(BTreeSet::from([
                        CardType::Artifact,
                        CardType::Creature,
                    ])),
                    supertypes: TypeOperation::Keep,
                    subtypes: SubtypeOperation::Keep,
                    land_subtypes: SubtypeOperation::Keep,
                })]),
                ResolvedDuration::UntilEndOfTurn,
            )?),
            PowerAbility::Saddle => {
                self.characteristics.saddled.insert(source);
                None
            }
        };
        self.emit_from(
            EventCause::Instruction {
                entry: entry.id(),
                instruction,
            },
            &before,
            None,
            append,
            |previous, current, _| {
                let mut facts = Vec::new();
                if let Some(effect) = effect {
                    let appearances = occurrence_flow::characteristic_appearance_changes(
                        previous,
                        current,
                        [source],
                    )?;
                    facts.push(RulesOccurrence::ContinuousEffectCreated {
                        effect,
                        appearances,
                    });
                }
                facts.push(RulesOccurrence::PowerAbilityResolved {
                    source,
                    kind,
                    contributors: entry.power_contributors().to_vec(),
                    charge_placed,
                });
                Ok(facts)
            },
        )
    }
}
