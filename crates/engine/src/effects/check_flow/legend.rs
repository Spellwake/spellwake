//! Frozen common-name cohorts and the final unique simultaneous movement union.
use super::*;
use crate::program::Supertype;
use spellwake_contracts::names::EnglishCardName;

impl EffectWindow {
    pub(super) fn collect_legend_conflicts(
        &self,
        current: &EvaluatedCharacteristics,
        event: CheckEventId,
    ) -> Result<Vec<StagedLegend>, EffectError> {
        let mut conflicts = Vec::new();
        let global_legend_exempt = current.objects.values().any(|source| {
            source.zone == ObjectZone::Battlefield
                && source.has_battlefield_rule(|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::IgnoreLegendRule,
                            ..
                        }
                    )
                })
        });
        if global_legend_exempt {
            return Ok(conflicts);
        }
        for controller in self.window.apnap_players()? {
            let mut by_name: BTreeMap<EnglishCardName, BTreeSet<ObjectId>> = BTreeMap::new();
            let exempt_selectors: Vec<(ObjectId, SeatId, &crate::characteristics::PermanentSelector)> =
                current
                    .objects
                    .iter()
                    .filter(|(_, o)| o.zone == ObjectZone::Battlefield)
                    .filter_map(|(&src_id, source)| {
                        if source.phased_out {
                            return None;
                        }
                        let src_ctrl = source.controller?;
                        Some((src_id, src_ctrl, source))
                    })
                    .flat_map(|(src_id, src_ctrl, source)| {
                        source
                            .printed_text
                            .continuous
                            .as_deref()
                            .into_iter()
                            .chain(&source.printed_text.additional_battlefield_abilities)
                            .filter_map(move |rule| {
                                let (id, selector) = match rule {
                                    crate::characteristics::StaticContinuousAbility::Modifier {
                                        id,
                                        rule:
                                            crate::characteristics::StaticModifierRule::IgnoreLegendForSelector(
                                                selector,
                                            ),
                                    } => (id, selector.as_ref()),
                                    crate::characteristics::StaticContinuousAbility::Modifier {
                                        id,
                                        rule:
                                            crate::characteristics::StaticModifierRule::StateBasedActionsDontApply {
                                                selector: Some(selector),
                                                ..
                                            },
                                    } => (id, selector.as_ref()),
                                    _ => return None,
                                };
                                (source.abilities.continuous == Some(*id)
                                    || source
                                        .abilities
                                        .additional_battlefield_abilities
                                        .contains(id))
                                .then_some((src_id, src_ctrl, selector))
                            })
                    })
                    .chain(self.temporary_rules.iter().filter_map(|active| {
                        let rule = self.active_temporary_static(active, current)?;
                        let selector = match rule {
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule:
                                    crate::characteristics::StaticModifierRule::IgnoreLegendForSelector(
                                        selector,
                                    ),
                                ..
                            } => selector.as_ref(),
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule:
                                    crate::characteristics::StaticModifierRule::StateBasedActionsDontApply {
                                        selector: Some(selector),
                                        ..
                                    },
                                ..
                            } => selector.as_ref(),
                            _ => return None,
                        };
                        Some((
                            active.source_object.unwrap_or(ObjectId::SENTINEL),
                            active.controller,
                            selector,
                        ))
                    }))
                    .chain(current.emblem_rules.iter().filter_map(|(seat, rule)| {
                        let selector = match rule {
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule:
                                    crate::characteristics::StaticModifierRule::IgnoreLegendForSelector(
                                        selector,
                                    ),
                                ..
                            } => selector.as_ref(),
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule:
                                    crate::characteristics::StaticModifierRule::StateBasedActionsDontApply {
                                        selector: Some(selector),
                                        ..
                                    },
                                ..
                            } => selector.as_ref(),
                            _ => return None,
                        };
                        Some((ObjectId::SENTINEL, *seat, selector))
                    }))
                    .collect();
            for (id, traits) in &current.objects {
                if traits.zone != ObjectZone::Battlefield
                    || traits.phased_out
                    || traits.controller != Some(controller)
                    || !traits.current_supertypes.contains(&Supertype::Legendary)
                    || traits.cant_leave_battlefield
                {
                    continue;
                }
                if exempt_selectors
                    .iter()
                    .any(|&(src_id, src_ctrl, selector)| {
                        crate::characteristics::selector_matches_permanent(
                            self.window.cards(),
                            current,
                            src_id,
                            src_ctrl,
                            selector,
                            *id,
                            &self.name_rules,
                        )
                    })
                {
                    continue;
                }
                for name in self.name_rules.comparison_forms(&traits.current_names) {
                    by_name.entry(name.clone()).or_default().insert(*id);
                }
            }
            // A name witnesses a common-name object cohort. Identical witnesses
            // are one action; strict subsets are covered by the maximal cohort.
            let mut cohorts: BTreeMap<BTreeSet<ObjectId>, BTreeSet<EnglishCardName>> =
                BTreeMap::new();
            for (name, members) in by_name {
                if members.len() >= 2 {
                    cohorts.entry(members).or_default().insert(name);
                }
            }
            let maximal: Vec<_> = cohorts
                .iter()
                .filter(|(members, _)| {
                    !cohorts
                        .keys()
                        .any(|other| members.len() < other.len() && members.is_subset(other))
                })
                .collect();
            for (ordinal, (members, names)) in maximal.into_iter().enumerate() {
                let ordinal =
                    u64::try_from(ordinal).map_err(|_| CheckError::ConflictCountExhausted)?;
                conflicts.push(StagedLegend {
                    conflict: LegendConflict {
                        id: LegendConflictId {
                            event,
                            controller,
                            ordinal,
                        },
                        comparison_names: names.clone(),
                        domain: members.iter().copied().collect(),
                    },
                    keep: None,
                });
            }
        }
        Ok(conflicts)
    }

    pub(super) fn state_dead_union(
        &self,
        actions: &StateActions,
    ) -> Result<BTreeMap<ObjectId, StateBasedMoveReasons>, EffectError> {
        let mut dead = actions.dead.clone();
        for staged in &actions.legends {
            let keep = staged.keep.ok_or(EffectError::WrongPhase)?;
            if !staged.conflict.domain.contains(&keep) {
                return Err(CheckError::WrongFrame.into());
            }
            for object in staged
                .conflict
                .domain
                .iter()
                .copied()
                .filter(|o| *o != keep)
            {
                dead.entry(object)
                    .and_modify(|causes| causes.insert(StateBasedMoveReason::Legend))
                    .or_insert_with(|| StateBasedMoveReasons::new(StateBasedMoveReason::Legend));
            }
        }
        for id in dead.keys() {
            if !self
                .window
                .cards()
                .get(*id)
                .is_some_and(|object| object.zone() == ObjectZone::Battlefield)
            {
                return Err(EffectError::InconsistentProgram);
            }
        }
        Ok(dead)
    }
    pub(super) fn determine_state_movements(
        &self,
        actions: &StateActions,
    ) -> Result<StateMovements, EffectError> {
        let dead = self.state_dead_union(actions)?;
        let process = self.check_process()?;
        let intents = dead
            .iter()
            .map(|(before, reasons)| ZoneMoveIntent {
                before: *before,
                reason: ZoneReason::StateBased(*reasons),
            })
            .collect();
        let moves = self.new_check_moves(
            intents,
            EventCause::StateBasedActions {
                event: process.event,
                boundary: process.boundary,
            },
            crate::program::ZoneActionKind::StateBased,
        )?;
        Ok(StateMovements { dead, moves })
    }
}
