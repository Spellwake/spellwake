//! Resolving a targetless activated ability changes its original source (CR 113.7a).
use super::*;
use crate::{
    characteristics::{ResolvedDuration, ResolvedParts},
    occurrence::{EventCause, RulesOccurrence},
    stack_window::StackEntry,
};
impl EffectWindow {
    pub(super) fn effect_group(
        &self,
        entry: &StackEntry,
        group: crate::program::EffectSubject,
    ) -> Result<BTreeSet<ObjectId>, EffectError> {
        use crate::program::EffectSubject;
        let view = self.evaluated_characteristics()?;
        match group {
            EffectSubject::TriggeringAttacker
            | EffectSubject::TriggeringAttackGroup
            | EffectSubject::TriggeringTarget => {
                let binding = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .ok_or(EffectError::InconsistentProgram)?;
                let [cause] = binding.causes.members() else {
                    return Err(EffectError::InconsistentProgram);
                };
                let triggering = match &cause.related {
                    crate::occurrence::TriggerRelated::AttackedAlone(id)
                    | crate::occurrence::TriggerRelated::Combatant(id) => std::slice::from_ref(id),
                    crate::occurrence::TriggerRelated::AttackGroup { creatures, .. } => {
                        creatures.as_slice()
                    }
                    crate::occurrence::TriggerRelated::TargetedPermanent(id) => {
                        std::slice::from_ref(id)
                    }
                    _ => return Err(EffectError::InconsistentProgram),
                };
                Ok(view
                    .objects
                    .values()
                    .filter(|p| p.zone == ObjectZone::Battlefield && triggering.contains(&p.object))
                    .map(|p| p.object)
                    .collect())
            }
            EffectSubject::TriggerSubject => {
                let Some(binding) = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                else {
                    return Ok(BTreeSet::new());
                };
                let ids: BTreeSet<ObjectId> = binding
                    .causes
                    .members()
                    .iter()
                    .filter_map(|m| m.subject_object_id())
                    .collect();
                Ok(view
                    .objects
                    .values()
                    .filter(|p| p.zone == ObjectZone::Battlefield && ids.contains(&p.object))
                    .map(|p| p.object)
                    .collect())
            }
            EffectSubject::AbilitySource => Ok(view
                .objects
                .values()
                .filter(|p| {
                    p.zone == ObjectZone::Battlefield
                        && matches!(
                            entry.kind(),
                            StackKind::TriggeredAbility { source }
                                | StackKind::ActivatedAbility { source }
                                if source.id() == p.object
                        )
                })
                .map(|p| p.object)
                .collect()),
            EffectSubject::TargetObject => {
                if let Ok(target) = self.instruction_target(entry) {
                    if let TargetRef::Object(id) = target.choice().target
                        && view
                            .get(id)
                            .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                    {
                        return Ok(BTreeSet::from([id]));
                    }
                    return Ok(BTreeSet::new());
                }
                if let Ok(selected) = self.legal_permanent_targets() {
                    return Ok(selected
                        .into_iter()
                        .filter(|id| {
                            view.get(*id)
                                .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                        })
                        .collect());
                }
                Ok(BTreeSet::new())
            }
            EffectSubject::CreatedTokens => Ok(self
                .resolution_cursor()
                .map(|cursor| {
                    cursor
                        .last_created_tokens
                        .iter()
                        .copied()
                        .filter(|id| {
                            view.get(*id)
                                .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                        })
                        .collect()
                })
                .unwrap_or_default()),
            EffectSubject::LinkedFirst => Ok(self
                .legal_linked_targets()?
                .into_iter()
                .map(|(first, _)| first)
                .filter(|id| {
                    view.get(*id)
                        .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                })
                .collect()),
            EffectSubject::EntryChosenPermanent => {
                let source_id = match entry.kind() {
                    StackKind::TriggeredAbility { source }
                    | StackKind::ActivatedAbility { source } => Some(source.id()),
                    _ => None,
                };
                let chosen = entry.entry_chosen_permanent.or_else(|| {
                    source_id.and_then(|src| self.characteristics.entry_chosen_permanent(src))
                });
                Ok(chosen
                    .into_iter()
                    .filter(|id| {
                        view.get(*id)
                            .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                    })
                    .collect())
            }
            EffectSubject::LastMoved => Ok(self
                .resolution_cursor()
                .map(|cursor| {
                    let mut ids: BTreeSet<ObjectId> = cursor
                        .results
                        .last_moved_objects
                        .iter()
                        .copied()
                        .filter(|id| {
                            view.get(*id)
                                .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                        })
                        .collect();
                    if let Some(id) = cursor.results.returned_target_permanent
                        && view
                            .get(id)
                            .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                    {
                        ids.insert(id);
                    }
                    ids
                })
                .unwrap_or_default()),
            EffectSubject::Matching(filter) => {
                let mut excluded = BTreeSet::new();
                if let Some(slot) = filter.chosen_type_slot() {
                    let kind = *self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.values.get(&slot))
                        .ok_or(EffectError::InconsistentProgram)?;
                    excluded.insert(kind);
                } else if filter.uses_outside_named_slots()
                    && let Some(cursor) = self.resolution_cursor()
                {
                    excluded.extend(cursor.values.values().copied());
                    excluded.extend(cursor.chosen_creature_types.iter().copied());
                }
                let ability_source = match entry.kind() {
                    StackKind::TriggeredAbility { source }
                    | StackKind::ActivatedAbility { source } => Some(source.id()),
                    _ => None,
                };
                Ok(view
                    .objects
                    .values()
                    .filter(|p| {
                        p.zone == ObjectZone::Battlefield
                            && self.matches_object_filter(
                                filter,
                                p,
                                entry.controller(),
                                ability_source,
                                &excluded,
                                &view,
                            )
                    })
                    .map(|p| p.object)
                    .collect())
            }
            EffectSubject::TargetAndSameNameMatching(filter) => {
                let targets: Vec<ObjectId> = if let Ok(target) = self.instruction_target(entry) {
                    if let TargetRef::Object(id) = target.choice().target
                        && view
                            .get(id)
                            .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                    {
                        vec![id]
                    } else {
                        Vec::new()
                    }
                } else if let Ok(selected) = self.legal_permanent_targets() {
                    selected
                        .into_iter()
                        .filter(|id| {
                            view.get(*id)
                                .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                if targets.is_empty() {
                    return Ok(BTreeSet::new());
                }
                let mut excluded = BTreeSet::new();
                if let Some(slot) = filter.chosen_type_slot() {
                    let kind = *self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.values.get(&slot))
                        .ok_or(EffectError::InconsistentProgram)?;
                    excluded.insert(kind);
                } else if filter.uses_outside_named_slots()
                    && let Some(cursor) = self.resolution_cursor()
                {
                    excluded.extend(cursor.values.values().copied());
                    excluded.extend(cursor.chosen_creature_types.iter().copied());
                }
                let ability_source = match entry.kind() {
                    StackKind::TriggeredAbility { source }
                    | StackKind::ActivatedAbility { source } => Some(source.id()),
                    _ => None,
                };
                let mut affected: BTreeSet<ObjectId> = targets.iter().copied().collect();
                for &target_id in &targets {
                    let Some(target_view) = view.get(target_id) else {
                        continue;
                    };
                    for p in view.objects.values() {
                        if p.zone == ObjectZone::Battlefield
                            && p.object != target_id
                            && self
                                .name_rules
                                .shares_name(&target_view.current_names, &p.current_names)
                            && self.matches_object_filter(
                                filter,
                                p,
                                entry.controller(),
                                ability_source,
                                &excluded,
                                &view,
                            )
                        {
                            affected.insert(p.object);
                        }
                    }
                }
                Ok(affected)
            }
            EffectSubject::MatchingOtherThanTarget(filter) => {
                let mut excluded_targets = BTreeSet::new();
                if let Ok(target) = self.instruction_target(entry) {
                    if let TargetRef::Object(id) = target.choice().target {
                        excluded_targets.insert(id);
                    }
                } else if let Ok(selected) = self.legal_permanent_targets() {
                    excluded_targets.extend(selected);
                }
                let mut excluded = BTreeSet::new();
                if let Some(slot) = filter.chosen_type_slot() {
                    let kind = *self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.values.get(&slot))
                        .ok_or(EffectError::InconsistentProgram)?;
                    excluded.insert(kind);
                } else if filter.uses_outside_named_slots()
                    && let Some(cursor) = self.resolution_cursor()
                {
                    excluded.extend(cursor.values.values().copied());
                    excluded.extend(cursor.chosen_creature_types.iter().copied());
                }
                let ability_source = match entry.kind() {
                    StackKind::TriggeredAbility { source }
                    | StackKind::ActivatedAbility { source } => Some(source.id()),
                    _ => None,
                };
                Ok(view
                    .objects
                    .values()
                    .filter(|p| {
                        p.zone == ObjectZone::Battlefield
                            && !excluded_targets.contains(&p.object)
                            && self.matches_object_filter(
                                filter,
                                p,
                                entry.controller(),
                                ability_source,
                                &excluded,
                                &view,
                            )
                    })
                    .map(|p| p.object)
                    .collect())
            }
            EffectSubject::TargetAndSharingColorMatching(filter) => {
                let targets: Vec<ObjectId> = if let Ok(target) = self.instruction_target(entry) {
                    if let TargetRef::Object(id) = target.choice().target
                        && view
                            .get(id)
                            .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                    {
                        vec![id]
                    } else {
                        Vec::new()
                    }
                } else if let Ok(selected) = self.legal_permanent_targets() {
                    selected
                        .into_iter()
                        .filter(|id| {
                            view.get(*id)
                                .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                if targets.is_empty() {
                    return Ok(BTreeSet::new());
                }
                let mut excluded = BTreeSet::new();
                if let Some(slot) = filter.chosen_type_slot() {
                    let kind = *self
                        .resolution_cursor()
                        .and_then(|cursor| cursor.values.get(&slot))
                        .ok_or(EffectError::InconsistentProgram)?;
                    excluded.insert(kind);
                } else if filter.uses_outside_named_slots()
                    && let Some(cursor) = self.resolution_cursor()
                {
                    excluded.extend(cursor.values.values().copied());
                    excluded.extend(cursor.chosen_creature_types.iter().copied());
                }
                let ability_source = match entry.kind() {
                    StackKind::TriggeredAbility { source }
                    | StackKind::ActivatedAbility { source } => Some(source.id()),
                    _ => None,
                };
                let mut affected: BTreeSet<ObjectId> = targets.iter().copied().collect();
                for &target_id in &targets {
                    let Some(target_view) = view.get(target_id) else {
                        continue;
                    };
                    for p in view.objects.values() {
                        if p.zone == ObjectZone::Battlefield
                            && p.object != target_id
                            && !target_view.current_colors.is_disjoint(&p.current_colors)
                            && self.matches_object_filter(
                                filter,
                                p,
                                entry.controller(),
                                ability_source,
                                &excluded,
                                &view,
                            )
                        {
                            affected.insert(p.object);
                        }
                    }
                }
                Ok(affected)
            }
        }
    }

    pub(super) fn modify_objects_for_duration(
        &mut self,
        entry: &StackEntry,
        index: usize,
        affected: BTreeSet<ObjectId>,
        parts: ResolvedParts,
        duration: ResolvedDuration,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if affected.is_empty() {
            return Ok(());
        }
        let Some(duration) = self.resolve_duration(entry, duration)? else {
            return Ok(());
        };
        let before = self.rules_snapshot(None)?;
        let related_player = self
            .resolving_player(crate::program::ResolvingPlayer::UniqueRelatedPlayer)
            .ok();
        let trigger_subject = self
            .execution_bindings(entry.id())
            .and_then(|b| b.trigger.as_ref())
            .and_then(|t| {
                t.causes
                    .members()
                    .iter()
                    .find_map(crate::occurrence::TriggerCauseMember::subject_object_id)
            });
        // CR 113.11: If an effect states that an object "can't gain" an ability (e.g. Archetype of
        // Courage), any keyword-granting part of a resolving spell or ability cannot grant that
        // keyword to that object and must not retroactively apply if the suppression later leaves.
        let has_keyword_grants = parts.0.iter().any(|part| {
            matches!(
                part,
                crate::characteristics::ResolvedPart::Abilities(change)
                    if !change.granted_keywords.is_empty()
            )
        });
        let grouped: Vec<(BTreeSet<ObjectId>, ResolvedParts)> = if has_keyword_grants {
            let evaluated = self.evaluated_characteristics()?;
            let mut per_parts: Vec<(BTreeSet<ObjectId>, ResolvedParts)> = Vec::new();
            for obj in affected {
                let suppressed = evaluated.get(obj).map(|v| &v.suppressed_keywords);
                let mut filtered_parts = Vec::with_capacity(parts.0.len());
                for part in &parts.0 {
                    match part {
                        crate::characteristics::ResolvedPart::Abilities(change)
                            if !change.granted_keywords.is_empty()
                                && suppressed.is_some_and(|s| {
                                    change.granted_keywords.iter().any(|kw| s.contains(kw))
                                }) =>
                        {
                            let mut next_change = change.clone();
                            if let Some(s) = suppressed {
                                next_change.granted_keywords.retain(|kw| !s.contains(kw));
                            }
                            if next_change != crate::characteristics::AbilityChange::default() {
                                filtered_parts.push(
                                    crate::characteristics::ResolvedPart::Abilities(next_change),
                                );
                            }
                        }
                        other => filtered_parts.push(other.clone()),
                    }
                }
                if filtered_parts.is_empty() {
                    continue;
                }
                let candidate = ResolvedParts(filtered_parts);
                if let Some((objs, _)) = per_parts.iter_mut().find(|(_, p)| *p == candidate) {
                    objs.insert(obj);
                } else {
                    let mut objs = BTreeSet::new();
                    objs.insert(obj);
                    per_parts.push((objs, candidate));
                }
            }
            per_parts
        } else {
            vec![(affected, parts)]
        };
        if grouped.is_empty() {
            return Ok(());
        }
        let mut created_effects = Vec::with_capacity(grouped.len());
        for (objs, eff_parts) in grouped {
            let mut effect = self.characteristics.add_effect_for_objects(
                entry.id(),
                objs,
                eff_parts,
                duration.clone(),
            )?;
            self.characteristics
                .set_effect_creator_controller(effect.id, entry.controller());
            if related_player.is_some() || trigger_subject.is_some() {
                self.characteristics.set_effect_trigger_context(
                    effect.id,
                    related_player,
                    trigger_subject,
                );
                effect.related_player = related_player;
                effect.trigger_subject = trigger_subject;
            }
            created_effects.push(effect);
        }
        self.emit_from(
            EventCause::Instruction {
                entry: entry.id(),
                instruction: index,
            },
            &before,
            None,
            append,
            |previous, current, _| {
                let mut out = Vec::with_capacity(created_effects.len());
                for effect in &created_effects {
                    let appearances = occurrence_flow::characteristic_appearance_changes(
                        previous,
                        current,
                        effect.affected.iter().copied(),
                    )?;
                    out.push(RulesOccurrence::ContinuousEffectCreated {
                        effect: effect.clone(),
                        appearances,
                    });
                }
                Ok(out)
            },
        )
    }
}
