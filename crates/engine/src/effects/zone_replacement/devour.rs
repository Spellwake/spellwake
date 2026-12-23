//! Devour choices belong to the prospective entry. Sacrifices retain their own
//! replaceable destinations, owner ordering, and pre-entry occurrence cut.
use super::*;
use crate::occurrence::RulesOccurrence;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::effects) struct DevourSpec {
    pub(in crate::effects) filter: Option<crate::program::ObjectFilter>,
    pub(in crate::effects) multiplier: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::effects) struct AmplifySpec {
    pub(in crate::effects) multiplier: u8,
    pub(in crate::effects) subtypes: BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>,
    pub(in crate::effects) all_creature_types: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::effects) struct Devour {
    pub(super) rules: BTreeMap<EntryCopySubject, (SeatId, Vec<DevourSpec>)>,
    fodder: BTreeMap<ObjectId, GameObject>,
    done: BTreeSet<(EntryCopySubject, usize)>,
    selected: BTreeMap<ObjectId, (EntryCopySubject, usize)>,
    ordered: BTreeMap<SeatId, Vec<ObjectId>>,
    pub(super) amplify_rules: BTreeMap<EntryCopySubject, (SeatId, Vec<AmplifySpec>)>,
    amplify_hand: BTreeMap<ObjectId, GameObject>,
    amplify_done: BTreeSet<(EntryCopySubject, usize)>,
    amplify_selected: BTreeMap<(EntryCopySubject, usize), Vec<ObjectId>>,
    pub(super) replies: Vec<(usize, ZoneReplacementReply)>,
}

pub(in crate::effects) fn amplify_multipliers(program: &Program) -> Vec<u8> {
    program
        .entry_counter_abilities
        .iter()
        .filter_map(|rule| match rule {
            crate::program::EntryCounterAbility::Amplify(n) if *n > 0 => Some(*n),
            _ => None,
        })
        .collect()
}

pub(in crate::effects) fn amplify_specs(
    program: &Program,
    evaluated_subtypes: Option<&BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>>,
) -> Vec<AmplifySpec> {
    let mults = amplify_multipliers(program);
    if mults.is_empty() {
        return Vec::new();
    }
    let all_creature_types = program
        .printed_keywords
        .contains(&crate::characteristics::KeywordAbility::Changeling);
    let subtypes = evaluated_subtypes
        .cloned()
        .unwrap_or_else(|| program.creature_subtypes.clone());
    if !all_creature_types && subtypes.is_empty() {
        return Vec::new();
    }
    mults
        .into_iter()
        .map(|multiplier| AmplifySpec {
            multiplier,
            subtypes: subtypes.clone(),
            all_creature_types,
        })
        .collect()
}

pub(in crate::effects) fn multipliers(program: &Program) -> Vec<DevourSpec> {
    program
        .entry_counter_abilities
        .iter()
        .filter_map(|rule| match rule {
            crate::program::EntryCounterAbility::Devour(n) => Some(DevourSpec {
                filter: None,
                multiplier: Some(*n),
            }),
            crate::program::EntryCounterAbility::DevourFiltered { filter, multiplier } => {
                Some(DevourSpec {
                    filter: Some(**filter),
                    multiplier: *multiplier,
                })
            }
            _ => None,
        })
        .collect()
}

pub(in crate::effects) fn multiplier(program: &Program) -> Option<DevourSpec> {
    multipliers(program).into_iter().next()
}

impl ZoneReplacementBatch {
    pub(in crate::effects) fn enable_devour(
        &mut self,
        window: &EffectWindow,
        rules: BTreeMap<EntryCopySubject, (SeatId, Vec<DevourSpec>)>,
    ) {
        self.devour.rules = rules;
        self.devour.fodder = window
            .window
            .cards()
            .iter()
            .filter(|card| {
                self.evaluated
                    .get(card.id())
                    .is_some_and(|obj| obj.zone == ObjectZone::Battlefield)
                    && !self.evaluated.sacrifice_prohibited(card.id())
            })
            .map(|card| (card.id(), card.clone()))
            .collect();
    }

    pub(in crate::effects) fn enable_amplify(
        &mut self,
        window: &EffectWindow,
        rules: BTreeMap<EntryCopySubject, (SeatId, Vec<AmplifySpec>)>,
    ) {
        self.devour.amplify_rules = rules;
        self.devour.amplify_hand = window
            .window
            .cards()
            .iter()
            .filter(|card| matches!(card.zone(), ObjectZone::Hand(_)) && card.card_id().is_some())
            .map(|card| (card.id(), card.clone()))
            .collect();
    }

    pub(super) fn devour_choice(&self) -> Option<(SeatId, ZoneReplacementRequest)> {
        self.devour_choice_with_instance()
            .map(|(player, _, req)| (player, req))
    }

    fn devour_choice_with_instance(&self) -> Option<(SeatId, usize, ZoneReplacementRequest)> {
        for &player in &self.apnap {
            for (&entrant, (controller, specs)) in &self.devour.rules {
                let controller = match entrant {
                    EntryCopySubject::Card(id) => {
                        if self.destination(id) != Ok(PublicZoneDestination::Battlefield) {
                            continue;
                        }
                        self.entry_controller(id).unwrap_or(*controller)
                    }
                    EntryCopySubject::Token(_) => *controller,
                };
                if controller != player {
                    continue;
                }
                for (instance_idx, spec) in specs.iter().enumerate() {
                    if self.devour.done.contains(&(entrant, instance_idx)) {
                        continue;
                    }
                    let choices: Vec<_> = self
                        .devour
                        .fodder
                        .keys()
                        .copied()
                        .filter(|id| {
                            !self.devour.selected.contains_key(id)
                                && self.evaluated.get(*id).is_some_and(|obj| {
                                    obj.controller == Some(player)
                                        && match &spec.filter {
                                            None => obj.is_creature(),
                                            Some(flt) => (*flt).matches_static_characteristics(
                                                obj,
                                                &BTreeSet::new(),
                                                || Some(obj.defined.mana_value.clone()),
                                            ),
                                        }
                                })
                        })
                        .collect();
                    if !choices.is_empty() {
                        return Some((
                            player,
                            instance_idx,
                            ZoneReplacementRequest::Devour { entrant, choices },
                        ));
                    }
                }
            }
        }
        for &owner in &self.apnap {
            let ordered = self.devour.ordered.get(&owner);
            let choices: Vec<_> = self
                .devour
                .selected
                .keys()
                .copied()
                .filter(|id| {
                    self.devour
                        .fodder
                        .get(id)
                        .is_some_and(|card| card.owner() == owner && card.card_id().is_some())
                        && self.destination(*id) == Ok(PublicZoneDestination::Graveyard)
                        && !ordered.is_some_and(|order| order.contains(id))
                })
                .collect();
            if choices.len() > 1 {
                return Some((
                    owner,
                    0,
                    ZoneReplacementRequest::DevourGraveyardOrder { choices },
                ));
            }
        }
        for &player in &self.apnap {
            for (&entrant, (controller, specs)) in &self.devour.amplify_rules {
                let (controller, entrant_id) = match entrant {
                    EntryCopySubject::Card(id) => {
                        if self.destination(id) != Ok(PublicZoneDestination::Battlefield) {
                            continue;
                        }
                        (self.entry_controller(id).unwrap_or(*controller), Some(id))
                    }
                    EntryCopySubject::Token(_) => (*controller, None),
                };
                if controller != player {
                    continue;
                }
                for (instance_idx, spec) in specs.iter().enumerate() {
                    if self.devour.amplify_done.contains(&(entrant, instance_idx)) {
                        continue;
                    }
                    let already = self.devour.amplify_selected.get(&(entrant, instance_idx));
                    let choices: Vec<ObjectId> = self
                        .devour
                        .amplify_hand
                        .iter()
                        .filter(|&(&id, card)| {
                            Some(id) != entrant_id
                                && !self.candidates.values().any(|c| c.before.id() == id)
                                && card.zone() == ObjectZone::Hand(player)
                                && !already.is_some_and(|picked| picked.contains(&id))
                                && self.evaluated.get(id).is_some_and(|obj| {
                                    if spec.all_creature_types {
                                        !obj.current_creature_subtypes.is_empty()
                                    } else {
                                        !obj.current_creature_subtypes.is_disjoint(&spec.subtypes)
                                    }
                                })
                        })
                        .map(|(&id, _)| id)
                        .collect();
                    if !choices.is_empty() {
                        return Some((
                            player,
                            instance_idx,
                            ZoneReplacementRequest::Amplify { entrant, choices },
                        ));
                    }
                }
            }
        }
        None
    }

    pub(super) fn select_devour(&mut self, reply: ZoneReplacementReply) -> Result<(), EffectError> {
        let (actor, instance_idx, request) = self
            .devour_choice_with_instance()
            .ok_or(ZoneReplacementError::WrongFrame)?;
        match (request, &reply) {
            (
                ZoneReplacementRequest::Devour { entrant, choices },
                ZoneReplacementReply::Devour(Some(id)),
            ) if choices.contains(id) => {
                let before = self
                    .devour
                    .fodder
                    .get(id)
                    .ok_or(ZoneReplacementError::InconsistentBatch)?
                    .clone();
                let key = match self.cause {
                    EventCause::Instruction { entry, instruction } => ZoneEventKey::Instruction {
                        entry,
                        instruction,
                        before: *id,
                    },
                    EventCause::ResolutionCompleted { entry, .. } => {
                        ZoneEventKey::PermanentEntry { entry, before: *id }
                    }
                    EventCause::LandPlay { .. } => ZoneEventKey::LandPlay { before: *id },
                    EventCause::MechanismUnit => ZoneEventKey::LinkedReturn { before: *id },
                    _ => return Err(ZoneReplacementError::InconsistentBatch.into()),
                };
                let grave = PublicZoneDestination::Graveyard;
                let candidate = ZoneCandidate {
                    key,
                    before,
                    action: ZoneActionKind::EffectSacrifice,
                    reason: ZoneReason::Sacrifice { player: actor },
                    original: grave,
                    current: grave,
                    entry_prohibited: false,
                    entering_controller: None,
                };
                if self.candidates.insert(key, candidate).is_some() {
                    return Err(ZoneReplacementError::InconsistentBatch.into());
                }
                self.devour.selected.insert(*id, (entrant, instance_idx));
            }
            (
                ZoneReplacementRequest::Devour { entrant, .. },
                ZoneReplacementReply::Devour(None),
            ) => {
                self.devour.done.insert((entrant, instance_idx));
            }
            (
                ZoneReplacementRequest::DevourGraveyardOrder { choices },
                ZoneReplacementReply::DevourGraveyardOrder(id),
            ) if choices.contains(id) => {
                self.devour.ordered.entry(actor).or_default().push(*id);
            }
            (
                ZoneReplacementRequest::Amplify { entrant, choices },
                ZoneReplacementReply::Amplify(Some(id)),
            ) if choices.contains(id) => {
                self.devour
                    .amplify_selected
                    .entry((entrant, instance_idx))
                    .or_default()
                    .push(*id);
            }
            (
                ZoneReplacementRequest::Amplify { entrant, .. },
                ZoneReplacementReply::Amplify(None),
            ) => {
                self.devour.amplify_done.insert((entrant, instance_idx));
            }
            _ => return Err(EffectError::IllegalTarget),
        }
        self.bump()?;
        self.devour.replies.push((self.history.len(), reply));
        Ok(())
    }

    fn devour_counters(&self, entrant: EntryCopySubject) -> usize {
        self.devour.rules.get(&entrant).map_or(0, |(_, specs)| {
            specs
                .iter()
                .enumerate()
                .map(|(instance_idx, spec)| {
                    let count = self
                        .devour
                        .selected
                        .values()
                        .filter(|&&(key, idx)| key == entrant && idx == instance_idx)
                        .count();
                    match spec.multiplier {
                        Some(factor) => usize::from(factor).saturating_mul(count),
                        None => count.saturating_mul(count),
                    }
                })
                .fold(0usize, usize::saturating_add)
        })
    }

    pub(in crate::effects) fn amplify_counters(&self, entrant: EntryCopySubject) -> usize {
        self.devour
            .amplify_rules
            .get(&entrant)
            .map_or(0, |(_, specs)| {
                specs
                    .iter()
                    .enumerate()
                    .map(|(instance_idx, spec)| {
                        let count = self
                            .devour
                            .amplify_selected
                            .get(&(entrant, instance_idx))
                            .map_or(0, Vec::len);
                        usize::from(spec.multiplier).saturating_mul(count)
                    })
                    .fold(0usize, usize::saturating_add)
            })
    }

    pub(in crate::effects) fn commit_devour(
        &self,
        window: &mut EffectWindow,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if !self.devour.amplify_selected.is_empty() {
            let mut revealed_objects: Vec<GameObject> = Vec::new();
            for ids in self.devour.amplify_selected.values() {
                for id in ids {
                    if let Some(card) = self.devour.amplify_hand.get(id) {
                        revealed_objects.push(card.clone());
                    }
                }
            }
            if !revealed_objects.is_empty() {
                let before = window.rules_snapshot(None)?;
                window.emit_from(self.cause.clone(), &before, None, append, |_, _, _| {
                    Ok(revealed_objects
                        .iter()
                        .cloned()
                        .map(|object| RulesOccurrence::HandCardRevealed { object })
                        .collect())
                })?;
            }
            for &subject in self.devour.amplify_rules.keys() {
                if let EntryCopySubject::Card(id) = subject {
                    let count = self.amplify_counters(subject);
                    if count > 0 {
                        window.prospective_amplify_counters.insert(id, count);
                    }
                }
            }
        }
        if self.devour.selected.is_empty() {
            return Ok(());
        }
        let objects: Vec<_> = self.devour.selected.keys().copied().collect();
        let orders = window
            .zone_arrival_groups(&objects, Some(self))?
            .into_iter()
            .map(|group| {
                let mut top_to_bottom = self
                    .devour
                    .ordered
                    .get(&group.owner)
                    .cloned()
                    .unwrap_or_default();
                let remaining: Vec<_> = group
                    .entrants
                    .into_iter()
                    .filter(|id| !top_to_bottom.contains(id))
                    .collect();
                if remaining.len() > 1 {
                    return Err(EffectError::InconsistentProgram);
                }
                top_to_bottom.extend(remaining);
                Ok(ZoneOwnerOrder {
                    owner: group.owner,
                    top_to_bottom,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let plan = window.zone_move_plan(&objects, &orders, Some(self))?;
        let moves = plan
            .application
            .into_iter()
            .map(|(id, dest)| {
                Ok((
                    id,
                    dest.physical(None)
                        .ok_or(EffectError::InconsistentProgram)?,
                ))
            })
            .collect::<Result<Vec<_>, EffectError>>()?;
        let before = window.rules_snapshot(None)?;
        let (next, movements) = window.window.record_linked_return_moves(&moves)?;
        window.window = next;
        window.emit_from(
            self.cause.clone(),
            &before,
            None,
            append,
            |old, current, controllers| {
                movements
                    .iter()
                    .map(|movement| {
                        let player = self
                            .evaluated
                            .get(movement.before.id())
                            .and_then(|obj| obj.controller)
                            .ok_or(EffectError::InconsistentProgram)?;
                        zone_occurrence_at(
                            old,
                            current,
                            movement,
                            ZoneReason::Sacrifice { player },
                            controllers,
                        )
                    })
                    .collect()
            },
        )?;
        for &subject in self.devour.rules.keys() {
            if let EntryCopySubject::Card(id) = subject {
                self.record_devour(window, subject, id)?;
            }
        }
        Ok(())
    }

    /// Cards have a prospective identity at sacrifice time. Tokens acquire one
    /// only after admission. Both use the same pre-sacrifice characteristics.
    pub(in crate::effects) fn record_devour(
        &self,
        window: &mut EffectWindow,
        subject: EntryCopySubject,
        id: ObjectId,
    ) -> Result<(), EffectError> {
        if !self.devour.rules.contains_key(&subject) {
            return Ok(());
        }
        let mut devoured = Vec::new();
        for (&object, &(entrant, _)) in &self.devour.selected {
            if entrant == subject {
                let before = self
                    .evaluated
                    .get(object)
                    .ok_or(EffectError::InconsistentProgram)?;
                devoured.push(before.clone());
            }
        }
        if !devoured.is_empty() {
            window.devoured_objects.insert(id, devoured);
            window
                .prospective_devour_counters
                .insert(id, self.devour_counters(subject));
        }
        Ok(())
    }
}
