//! CR 502.2, 702.145, and 731. Transform all eligible permanents in one cut.
use super::*;
use crate::{
    day_night::DayNight,
    occurrence::{RulesOccurrence, RulesView},
};

impl EffectWindow {
    pub(super) fn transform_or_face_up_prohibited(
        &self,
        evaluated: &EvaluatedCharacteristics,
        target: ObjectId,
        face_up: bool,
    ) -> bool {
        let active_seat = self.window.active_player();
        let matches_rule =
            |source_id: ObjectId,
             perm_ctrl: SeatId,
             rule: &crate::characteristics::StaticRestriction| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::PreventControlledTransform {
                        selector,
                        face_up_only,
                        during_controller_turn_only,
                    } if *face_up_only == face_up
                        && (!*during_controller_turn_only || active_seat == perm_ctrl)
                        && crate::characteristics::selector_matches_permanent(
                            self.window.cards(),
                            evaluated,
                            source_id,
                            perm_ctrl,
                            selector,
                            target,
                            &self.name_rules,
                        )
                )
            };
        evaluated.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.controller.is_some_and(|perm_ctrl| {
                    Self::permanent_has_restriction(perm, |rule| {
                        matches_rule(perm.object, perm_ctrl, rule)
                    })
                })
        }) || self.temporary_rules.iter().any(|active| {
            !active.consumed
                && matches!(
                    self.active_temporary_static(active, evaluated),
                    Some(crate::characteristics::StaticContinuousAbility::Restriction {
                        rule,
                        ..
                    }) if matches_rule(
                        active.source_object.unwrap_or(ObjectId::SENTINEL),
                        active.controller,
                        rule,
                    )
                )
        })
    }

    /// Transform every qualifying double-faced or flip permanent in `ids` (CR 701.28).
    pub(super) fn transform_objects(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        instruction: usize,
        ids: Vec<ObjectId>,
        append: &mut crate::occurrence::RulesJournal,
    ) -> Result<(), EffectError> {
        let cause = crate::occurrence::EventCause::Instruction {
            entry: entry.id(),
            instruction,
        };
        let _ = self.transform_objects_with_cause(Some(entry), cause, ids, append)?;
        Ok(())
    }

    /// Transform every qualifying double-faced or flip permanent in `ids` (CR 701.28)
    /// and return how many objects actually transformed.
    pub(super) fn transform_objects_with_cause(
        &mut self,
        entry: Option<&crate::stack_window::StackEntry>,
        cause: crate::occurrence::EventCause,
        ids: Vec<ObjectId>,
        append: &mut crate::occurrence::RulesJournal,
    ) -> Result<usize, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut transformable = Vec::new();
        for id in ids {
            let Some(current) = self.window.cards().get(id) else {
                continue;
            };
            let Some(front) = current.front_program(&self.programs) else {
                continue;
            };
            let effective_prog = self.copiable_program(id).unwrap_or(front);
            let can_flip = (front.flip_back.is_some() || effective_prog.flip_back.is_some())
                && !current.transformed();
            // CR 701.27f: If an activated or non-delayed triggered ability of a permanent
            // instructs it to transform, it does so only if it hasn't transformed since that
            // ability was put onto the stack.
            if !can_flip && let Some(e) = entry {
                let same_source_non_delayed = match e.kind() {
                    crate::stack_window::StackKind::ActivatedAbility { source } => {
                        source.id() == id
                    }
                    crate::stack_window::StackKind::TriggeredAbility { source } => {
                        source.id() == id && e.triggered_ability_id().is_some()
                    }
                    _ => false,
                };
                if same_source_non_delayed
                    && current.last_transformed_at() != e.source_last_transformed_at
                {
                    continue;
                }
            }
            let can_transform_modal = front
                .modal_back
                .as_deref()
                .is_some_and(|back| matches!(back.kind, crate::program::ProgramKind::Permanent(_)));
            let has_dynamic_back = self
                .characteristics
                .ext
                .dynamic_back_faces
                .contains_key(&id);
            if current.zone() != ObjectZone::Battlefield
                || current.face_down().is_some()
                || (front.reverse_face().is_none()
                    && front.disturb.is_none()
                    && !can_transform_modal
                    && !can_flip
                    && !has_dynamic_back)
            {
                continue;
            }
            let Some(view) = evaluated.get(id) else {
                continue;
            };
            if !can_flip
                && (view.has_keyword(KeywordAbility::Daybound)
                    || view.has_keyword(KeywordAbility::Nightbound)
                    || self.transform_or_face_up_prohibited(&evaluated, view.object, false))
            {
                continue;
            }
            if !transformable.contains(&id) {
                transformable.push(id);
            }
        }
        if transformable.is_empty() {
            return Ok(0);
        }
        let before = self.rules_snapshot(None)?;
        self.characteristics
            .restamp_transformations(&transformable)?;
        for &id in &transformable {
            self.window.transform(id)?;
        }
        for &id in &transformable {
            if let Some(controller) = self.window.cards().get(id).and_then(|obj| obj.controller()) {
                let _ = self.apply_as_enters_spec(id, controller, entry, cause.clone(), append)?;
            }
        }
        let clock = self.day_night();
        self.emit_from(cause, &before, None, append, |old, new, _| {
            Self::day_change_occurrences(clock, clock, &transformable, old, new)
        })?;
        Ok(transformable.len())
    }

    fn subtype_transform_groups(
        &self,
        kind: spellwake_contracts::creature_types::CreatureTypeId,
    ) -> Result<BTreeMap<SeatId, Vec<ObjectId>>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut groups = BTreeMap::<SeatId, Vec<ObjectId>>::new();
        for object in self.window.cards().iter().filter(|object| {
            object.zone() == ObjectZone::Battlefield
                && object.face_down().is_none()
                && object
                    .front_program(&self.programs)
                    .is_some_and(|front| front.reverse_face().is_some() || front.disturb.is_some())
        }) {
            let Some(view) = evaluated.get(object.id()) else {
                continue;
            };
            if let Some(controller) = view.controller
                && view.current_creature_subtypes.contains(&kind)
                && !view.has_keyword(KeywordAbility::Daybound)
                && !view.has_keyword(KeywordAbility::Nightbound)
                && !self.transform_or_face_up_prohibited(&evaluated, view.object, false)
            {
                groups.entry(controller).or_default().push(object.id());
            }
        }
        Ok(groups)
    }

    pub(super) fn resolution_transform_order(
        &self,
        kind: spellwake_contracts::creature_types::CreatureTypeId,
    ) -> Result<Option<crate::day_night::TransformOrder>, EffectError> {
        let mut groups = self.subtype_transform_groups(kind)?;
        for controller in self.window.apnap_players()? {
            if let Some(objects) = groups.remove(&controller)
                && objects.len() > 1
                && !self.transform_orders.contains_key(&controller)
            {
                return Ok(Some(crate::day_night::TransformOrder {
                    controller,
                    objects,
                    clock: self.day_night(),
                }));
            }
        }
        Ok(None)
    }

    pub(super) fn choose_resolution_transform_order(
        &mut self,
        frame: &crate::day_night::TransformOrder,
        objects: Vec<ObjectId>,
    ) -> Result<(), EffectError> {
        let Instruction::MutateObject(spec) = self.current_instruction()? else {
            return Err(EffectError::WrongResolutionFrame);
        };
        if !matches!(
            spec.op,
            crate::toolbox::ObjectMutation::Orientation(crate::toolbox::OrientationOp::Transform)
        ) {
            return Err(EffectError::WrongResolutionFrame);
        }
        let crate::toolbox::ObjectQuery::ZoneScan { filter, .. } = &spec.source else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let crate::program::ObjectFilter::Clause(clause) = filter.as_ref() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let crate::program::SubtypeFilter::Has(kind) = clause.subtypes else {
            return Err(EffectError::WrongResolutionFrame);
        };
        if self.resolution_transform_order(kind)?.as_ref() != Some(frame)
            || objects.len() != frame.objects.len()
            || objects.iter().collect::<BTreeSet<_>>() != frame.objects.iter().collect()
        {
            return Err(EffectError::IllegalTimestampOrder);
        }
        self.transform_orders.insert(frame.controller, objects);
        Ok(())
    }

    pub fn day_night(&self) -> DayNight {
        self.window.cards().day_night
    }
    pub(crate) fn next_transform_order(
        &self,
    ) -> Result<Option<crate::day_night::TransformOrder>, EffectError> {
        let Some(clock) = self
            .previous_active_spells
            .and_then(|count| self.day_night().untap(count))
        else {
            return Ok(None);
        };
        let evaluated = self.evaluated_characteristics()?;
        for controller in self.window.apnap_players()? {
            if self.transform_orders.contains_key(&controller) {
                continue;
            }
            let objects = self
                .window
                .cards()
                .iter()
                .filter(|o| {
                    o.zone() == ObjectZone::Battlefield
                        && o.face_down().is_none()
                        && (o
                            .card_id()
                            .is_some_and(|id| self.window.cards().daybound_cards.contains(&id))
                            || self
                                .characteristics
                                .ext
                                .dynamic_back_faces
                                .contains_key(&o.id()))
                        && evaluated.get(o.id()).is_some_and(|v| {
                            v.controller == Some(controller)
                                && !self
                                    .transform_or_face_up_prohibited(&evaluated, v.object, false)
                                && match clock {
                                    DayNight::Night => {
                                        !o.transformed() && v.has_keyword(KeywordAbility::Daybound)
                                    }
                                    DayNight::Day => {
                                        o.transformed() && v.has_keyword(KeywordAbility::Nightbound)
                                    }
                                    DayNight::Neither => false,
                                }
                        })
                })
                .map(GameObject::id)
                .collect::<Vec<_>>();
            if objects.len() > 1 {
                return Ok(Some(crate::day_night::TransformOrder {
                    controller,
                    objects,
                    clock,
                }));
            }
        }
        Ok(None)
    }
    pub(crate) fn choose_transform_order(
        &mut self,
        frame: &crate::day_night::TransformOrder,
        objects: Vec<ObjectId>,
    ) -> Result<(), EffectError> {
        if self.next_transform_order()?.as_ref() != Some(frame)
            || objects.len() != frame.objects.len()
            || objects.iter().collect::<BTreeSet<_>>() != frame.objects.iter().collect()
        {
            return Err(EffectError::IllegalTimestampOrder);
        }
        self.transform_orders.insert(frame.controller, objects);
        Ok(())
    }
    pub(super) fn reconcile_day_night(
        &mut self,
        requested: Option<DayNight>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<(DayNight, Vec<ObjectId>), EffectError> {
        let previous = self.day_night();
        // Any copiable instance of either keyword can establish the designation.

        let mut faces = vec![];
        let mut day = false;
        let mut night = false;
        for object in self
            .window
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield)
        {
            let current = evaluated
                .get(object.id())
                .ok_or(EffectError::InconsistentProgram)?;
            let has_day = current.has_keyword(KeywordAbility::Daybound);
            let has_night = current.has_keyword(KeywordAbility::Nightbound);
            let becomes_day = current.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::BecomesDayIfNeither,
                        ..
                    }
                )
            });
            day |= has_day || becomes_day;
            night |= has_night;
            if object.face_down().is_none()
                && !self.transform_or_face_up_prohibited(evaluated, current.object, false)
                && object
                    .card_id()
                    .is_some_and(|id| self.window.cards().daybound_cards.contains(&id))
            {
                faces.push((object.id(), object.transformed(), has_day, has_night));
            }
        }
        let clock = requested.unwrap_or(match previous {
            DayNight::Neither if day => DayNight::Day,
            DayNight::Neither if night => DayNight::Night,
            _ => previous,
        });
        let wanted = faces
            .into_iter()
            .filter_map(|(id, back, day, night)| {
                ((clock == DayNight::Day && back && night)
                    || (clock == DayNight::Night && !back && day))
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        if wanted.is_empty() {
            if previous != clock {
                self.window.set_day_faces(clock, &[])?;
            }
            return Ok((clock, vec![]));
        }
        let mut to_flip = Vec::new();
        for controller in self.window.apnap_players()? {
            let group = wanted
                .iter()
                .copied()
                .filter(|id| {
                    evaluated
                        .get(*id)
                        .is_some_and(|p| p.controller == Some(controller))
                })
                .collect::<Vec<_>>();
            if group.len() > 1 {
                let selected = self
                    .transform_orders
                    .get(&controller)
                    .ok_or(EffectError::TransformTimestampOrderRequired)?;
                if selected.len() != group.len()
                    || selected.iter().collect::<BTreeSet<_>>() != group.iter().collect()
                {
                    return Err(EffectError::IllegalTimestampOrder);
                }
                to_flip.extend_from_slice(selected);
            } else {
                to_flip.extend(group);
            }
        }
        if !to_flip.is_empty() {
            self.characteristics.restamp_transformations(&to_flip)?;
        }
        if previous != clock || !to_flip.is_empty() {
            self.window.set_day_faces(clock, &to_flip)?;
        }
        Ok((clock, to_flip))
    }
    pub(super) fn day_change_occurrences(
        before: DayNight,
        after: DayNight,
        faces: &[ObjectId],
        old: &RulesView<'_>,
        new: &RulesView<'_>,
    ) -> Result<Vec<RulesOccurrence>, EffectError> {
        let mut values = vec![];
        if before != after {
            values.push(RulesOccurrence::DayNightChanged { before, after });
        }
        for &id in faces {
            if let (Some(before), Some(after)) = (old.appearance(id), new.appearance(id)) {
                values.push(RulesOccurrence::Transformed {
                    before: Box::new(before),
                    after: Box::new(after),
                });
            }
        }
        Ok(values)
    }
}
