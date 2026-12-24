//! Actual-cut snapshots and the single local occurrence/discovery publisher.
use super::*;
use crate::{
    combat::Combatant,
    object_identity::{ControllerChange, ObjectMovement, ObjectStatusChange},
    occurrence::{
        CharacteristicAppearanceChange, DrawOrigin, EventCause, RulesJournal, RulesOccurrence,
        RulesView, SupportedAppearance, ZoneOccurrence, ZoneReason,
    },
    stack_window::DrawBatchProgress,
};

type EmitFromBuild<'a> = dyn FnMut(
        &RulesView<'_>,
        &RulesView<'_>,
        &[ControllerChange],
    ) -> Result<Vec<RulesOccurrence>, EffectError>
    + 'a;

type LandEffectManaBonus = (
    ObjectId,
    crate::mana::ManaAbilityId,
    SeatId,
    SeatId,
    BTreeMap<ManaType, RulesInteger>,
);

/// Short-lived relevant state before an operation; never an accepted history/outbox.
pub(super) struct RulesSnapshot {
    window: StackWindow,
    programs: Arc<BTreeMap<CardId, Program>>,
    vocabulary: Arc<CreatureTypeVocabulary>,
    name_rules: Arc<spellwake_contracts::names::NameRules>,
    characteristics: CharacteristicState,
    evaluated: Arc<EvaluatedCharacteristics>,
    marks: BTreeMap<ObjectId, RulesInteger>,
    mana: BTreeMap<(SeatId, ManaType), RulesInteger>,
    entry_creature_types: BTreeMap<ObjectId, spellwake_contracts::creature_types::CreatureTypeId>,
    life: crate::life::LifeState,
    combat: Option<CombatState>,
    step: Option<crate::turn::Step>,
    turn: Option<TurnScheduler>,
    previous_turn_casts: Option<crate::program::PreviousTurnCastCondition>,
    emperor: Option<crate::variants::EmperorState>,
    range_of_influence: Option<u8>,
    teams: BTreeMap<SeatId, crate::variants::TeamId>,
    active_planes: Vec<ObjectId>,
}
impl RulesSnapshot {
    pub(super) fn view(&self) -> RulesView<'_> {
        self.view_with_evaluated(self.window.cards(), self.evaluated.clone())
    }
    /// Evaluate an actual registry overlay using this captured mutable context,
    /// never the latest EffectWindow state or a reconstructed journal world.
    #[cfg(test)]
    pub(super) fn view_with_cards<'a>(
        &'a self,
        cards: &'a GameObjects,
    ) -> Result<RulesView<'a>, EffectError> {
        self.view_with_cards_and_state(cards, &self.characteristics)
    }
    pub(super) fn view_with_cards_and_state<'a>(
        &'a self,
        cards: &'a GameObjects,
        state: &'a CharacteristicState,
    ) -> Result<RulesView<'a>, EffectError> {
        let evaluated = Arc::new(evaluate(CharacteristicWorld {
            active_player: self.window.active_player(),
            active_planes: &self.active_planes,
            participants: self.window.participants(),
            life: Some(&self.life),
            entry_creature_types: &self.entry_creature_types,
            mana: &self.mana,
            combat: self.combat.as_ref(),
            cards,
            programs: &self.programs,
            state,
            vocabulary: &self.vocabulary,
            name_rules: &self.name_rules,
            step: self.step,
        })?);
        Ok(RulesView {
            name_rules: &self.name_rules,
            window: &self.window,
            cards,
            programs: &self.programs,
            characteristics: state,
            evaluated,
            marks: &self.marks,
            mana: &self.mana,
            life: &self.life,
            combat: self.combat.as_ref(),
            step: self.step,
            turn: self.turn.as_ref(),
            previous_turn_casts: self.previous_turn_casts,
            emperor: self.emperor.as_ref(),
            range_of_influence: self.range_of_influence,
            active_planes: self.active_planes.clone(),
            teams: &self.teams,
        })
    }
    fn view_with_evaluated<'a>(
        &'a self,
        cards: &'a GameObjects,
        evaluated: Arc<EvaluatedCharacteristics>,
    ) -> RulesView<'a> {
        RulesView {
            name_rules: &self.name_rules,
            window: &self.window,
            cards,
            programs: &self.programs,
            characteristics: &self.characteristics,
            evaluated,
            marks: &self.marks,
            mana: &self.mana,
            life: &self.life,
            combat: self.combat.as_ref(),
            step: self.step,
            turn: self.turn.as_ref(),
            previous_turn_casts: self.previous_turn_casts,
            emperor: self.emperor.as_ref(),
            range_of_influence: self.range_of_influence,
            active_planes: self.active_planes.clone(),
            teams: &self.teams,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SagaSource {
    final_chapter: u8,
    controller: SeatId,
    mana_value: RulesInteger,
}

impl RulesView<'_> {
    fn saga_source(&self, object: ObjectId) -> Option<SagaSource> {
        let current = self.evaluated.get(object)?;
        let final_chapter = current.final_saga_chapter()?;
        let controller = current.controller?;
        let physical = self.cards.get(object)?;
        let mana_value = if physical.face_down().is_some() {
            0.into()
        } else if physical.transformed()
            && self.characteristics.copied_definition(object).is_none()
            && physical
                .front_program(self.programs)
                .is_some_and(|front| front.modal_back.is_none())
        {
            physical.front_program(self.programs)?.mana_value()
        } else {
            self.characteristics
                .copiable_definition(physical, self.programs)?
                .0
                .mana_value()
        };
        Some(SagaSource {
            final_chapter,
            controller,
            mana_value,
        })
    }
}

impl EffectWindow {
    fn spell_has_self_resolution_exit(
        &self,
        entry: &crate::stack_window::StackEntry,
        completion: crate::occurrence::EntryCompletion,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if entry.has_exile_cast() {
            return true;
        }
        if completion != crate::occurrence::EntryCompletion::Resolved {
            return false;
        }
        let rebound = matches!(
            entry.kind(),
            StackKind::CardSpell(object)
                if entry.cast_from_controllers_hand()
                    && evaluated.get(*object).is_some_and(|current| {
                        current.has_keyword(KeywordAbility::Rebound)
                            || self.spell_has_granted_keyword(
                                evaluated,
                                current,
                                entry.controller(),
                                KeywordAbility::Rebound,
                            )
                    })
        );
        if rebound {
            return true;
        }
        self.stack_copiable_spell_subtypes(entry.id())
            .is_some_and(|types| {
                types.contains(&crate::program::SpellSubtype::Adventure)
                    || types.contains(&crate::program::SpellSubtype::Omen)
                    || types.contains(&crate::program::SpellSubtype::Vengeance)
            })
    }

    fn apply_shuffle_transformed_card(
        &mut self,
        shuffle_transformed_card: Option<(SeatId, CardId)>,
    ) {
        if let Some((owner, cid)) = shuffle_transformed_card {
            let lib_obj = self
                .window
                .cards()
                .library(owner)
                .iter()
                .copied()
                .find(|&oid| {
                    self.window
                        .cards()
                        .get(oid)
                        .is_some_and(|o| o.card_id() == Some(cid))
                });
            if let Some(oid) = lib_obj {
                let _ = self.window.set_transformed_in_zone(oid, true);
            }
        }
    }

    /// CR 608.2m & CR 614.6: Route resolving or fizzling card spells leaving the stack
    /// for a graveyard through the native `ZoneReplacementBatch` pipeline so competing
    /// replacements (CR 616.1), `MatchingEnchantedPlayer`, `library_placement`,
    /// `exile_counters`, and replacement followups all execute identically to other moves.
    pub(super) fn begin_or_complete_resolution_exit(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        completion: crate::occurrence::EntryCompletion,
        shuffle_transformed_card: Option<(SeatId, CardId)>,
        append: &mut RulesJournal,
    ) -> Result<Option<EffectDecision>, EffectError> {
        let raw_destination = self.entry_exit(
            entry,
            completion == crate::occurrence::EntryCompletion::Resolved,
        );
        if raw_destination == Some(ObjectDestination::Graveyard)
            && let StackKind::CardSpell(spell_obj) = entry.kind()
        {
            let evaluated = self.evaluated_characteristics()?;
            if !self.spell_has_self_resolution_exit(entry, completion, &evaluated) {
                let reason = match completion {
                    crate::occurrence::EntryCompletion::AllTargetsIllegal => {
                        crate::occurrence::ZoneReason::AllTargetsIllegalExit
                    }
                    crate::occurrence::EntryCompletion::Resolved
                    | crate::occurrence::EntryCompletion::InterveningIfFalse => {
                        crate::occurrence::ZoneReason::ResolutionExit
                    }
                };
                let batch = self.begin_zone_replacements_with_entry(
                    zone_replacement::AuthorizedZoneBatch {
                        cause: EventCause::ResolutionCompleted {
                            entry: entry.id(),
                            completion,
                        },
                        action: crate::program::ZoneActionKind::ResolutionExit,
                        intents: vec![zone_replacement::ZoneMoveIntent {
                            before: *spell_obj,
                            reason,
                        }],
                    },
                    None,
                )?;
                return self.finish_or_suspend_resolution_exit(
                    ResolutionExitWork {
                        entry: entry.clone(),
                        completion,
                        shuffle_transformed_card,
                        batch,
                    },
                    append,
                );
            }
        }
        self.complete_at_cut(entry, completion, raw_destination, append)?;
        self.apply_shuffle_transformed_card(shuffle_transformed_card);
        self.pending_work = None;
        Ok(None)
    }

    pub(super) fn finish_or_suspend_resolution_exit(
        &mut self,
        mut work: ResolutionExitWork,
        append: &mut RulesJournal,
    ) -> Result<Option<EffectDecision>, EffectError> {
        if let Some(frame) = work.batch.progress(self.revision)? {
            self.pending_work = Some(PendingWork::ResolutionExit(Box::new(work)));
            return Ok(Some(frame));
        }
        let StackKind::CardSpell(spell_obj) = work.entry.kind() else {
            return Err(EffectError::InconsistentProgram);
        };
        let cause = EventCause::ResolutionCompleted {
            entry: work.entry.id(),
            completion: work.completion,
        };
        let mut shuffle_owner: Option<SeatId> = None;
        let resolved_dest = match work.batch.destination(*spell_obj)? {
            crate::program::PublicZoneDestination::Graveyard => ObjectDestination::Graveyard,
            crate::program::PublicZoneDestination::Command => ObjectDestination::Command,
            crate::program::PublicZoneDestination::Exile => ObjectDestination::Exile,
            crate::program::PublicZoneDestination::Hand => ObjectDestination::Hand,
            crate::program::PublicZoneDestination::Battlefield => {
                let owner = self
                    .window
                    .cards()
                    .get(*spell_obj)
                    .map(GameObject::owner)
                    .ok_or(EffectError::InconsistentProgram)?;
                ObjectDestination::Battlefield { controller: owner }
            }
            crate::program::PublicZoneDestination::Library => {
                match self.library_placement_for(&work.batch, *spell_obj) {
                    Some(
                        crate::program::LibraryPlacement::Bottom
                        | crate::program::LibraryPlacement::BottomRandom,
                    ) => ObjectDestination::LibraryBottom,
                    Some(crate::program::LibraryPlacement::Top) => ObjectDestination::LibraryTop,
                    Some(crate::program::LibraryPlacement::FromTop(offset)) => {
                        ObjectDestination::LibraryFromTop(offset)
                    }
                    None | Some(crate::program::LibraryPlacement::ChoiceTopOrBottom { .. }) => {
                        shuffle_owner = self.window.cards().get(*spell_obj).map(GameObject::owner);
                        ObjectDestination::LibraryTop
                    }
                }
            }
        };
        let movement =
            self.complete_at_cut(&work.entry, work.completion, Some(resolved_dest), append)?;
        if let Some(owner) = shuffle_owner {
            self.pending_post_resolution_shuffles
                .push_back((owner, cause.clone()));
        }
        if let Some(mv) = movement {
            self.apply_zone_replacement_extras_from_movements(
                Some(&work.batch),
                &[mv],
                cause,
                append,
            )?;
        }
        self.apply_shuffle_transformed_card(work.shuffle_transformed_card);
        self.pending_work = None;
        Ok(None)
    }

    fn final_saga_chapter_completed(
        &self,
        entry: StackEntryId,
        before: &RulesSnapshot,
    ) -> Option<RulesOccurrence> {
        use crate::occurrence::TriggerRelated;
        let binding = self.execution_bindings(entry)?.trigger.as_ref()?;
        let [cause] = binding.causes.members() else {
            return None;
        };
        let TriggerRelated::SagaChapter { number } = cause.related else {
            return None;
        };
        let saga = binding.source.object.id();
        let source = if before.evaluated.get(saga).is_some() {
            before.view().saga_source(saga)?
        } else {
            self.departed_saga_sources.as_ref()?.get(&saga)?.clone()
        };
        (number == source.final_chapter).then_some(RulesOccurrence::FinalSagaChapterCompleted {
            saga,
            controller: source.controller,
            mana_value: source.mana_value,
        })
    }

    /// Complete through the sole stack mutator and consume its actual exit receipt.
    pub(super) fn complete_at_cut(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        completion: crate::occurrence::EntryCompletion,
        destination: Option<ObjectDestination>,
        append: &mut RulesJournal,
    ) -> Result<Option<ObjectMovement>, EffectError> {
        let before = self.rules_snapshot(None)?;
        let activated_mana_completion = (completion
            == crate::occurrence::EntryCompletion::Resolved)
            .then(|| {
                let StackKind::ActivatedAbility { source } = entry.kind() else {
                    return None;
                };
                let StackPayload::Instructions(payload) = self.payloads.get(&entry.id())? else {
                    return None;
                };
                if !payload.is_activated_mana_ability
                    || (payload.produced_mana.is_empty() && !payload.tapped_source_for_mana)
                {
                    return None;
                }
                let ability_id = payload
                    .activated_ability
                    .as_ref()
                    .map(|origin| crate::mana::ManaAbilityId(origin.original_id().0))
                    .unwrap_or(crate::mana::ManaAbilityId(0));
                Some((
                    source.id(),
                    ability_id,
                    entry.controller(),
                    payload.tapped_source_for_mana,
                    payload.produced_mana.clone(),
                    payload.source_lki.clone(),
                ))
            })
            .flatten();
        if let Some((source_id, _, _, _, ref produced, _)) = activated_mana_completion {
            self.characteristics
                .last_mana_produced_by_source
                .insert(source_id, produced.keys().copied().collect());
        }
        let track_tapped = self.track_artifact_tapped_for_mana;
        let saga_completion = (completion == crate::occurrence::EntryCompletion::Resolved)
            .then(|| self.final_saga_chapter_completed(entry.id(), &before))
            .flatten();
        let rebound_source = match entry.kind() {
            StackKind::CardSpell(object)
                if completion == crate::occurrence::EntryCompletion::Resolved
                    && destination == Some(ObjectDestination::Graveyard)
                    && entry.cast_from_controllers_hand()
                    && before.evaluated.get(*object).is_some_and(|current| {
                        current.has_keyword(KeywordAbility::Rebound)
                            || self.spell_has_granted_keyword(
                                &before.evaluated,
                                current,
                                entry.controller(),
                                KeywordAbility::Rebound,
                            )
                    }) =>
            {
                before.view().appearance(*object)
            }
            _ => None,
        };
        let payload_exile_if_gy = matches!(
            self.payloads.get(&entry.id()),
            Some(StackPayload::Instructions(p)) if p.exile_if_graveyard
        );
        let adventure_over_flashback = (entry.cast_with_flashback()
            || entry.exiles_if_put_into_graveyard()
            || payload_exile_if_gy)
            && matches!(
                self.payloads.get(&entry.id()),
                Some(StackPayload::Instructions(p)) if p.rebound_over_buyback != Some(false)
            );
        let adventure = completion == crate::occurrence::EntryCompletion::Resolved
            && (destination == Some(ObjectDestination::Graveyard) || adventure_over_flashback)
            && self
                .stack_copiable_spell_subtypes(entry.id())
                .is_some_and(|types| types.contains(&crate::program::SpellSubtype::Adventure));
        let omen = completion == crate::occurrence::EntryCompletion::Resolved
            && destination == Some(ObjectDestination::Graveyard)
            && self
                .stack_copiable_spell_subtypes(entry.id())
                .is_some_and(|types| types.contains(&crate::program::SpellSubtype::Omen));
        let vengeance = completion == crate::occurrence::EntryCompletion::Resolved
            && destination == Some(ObjectDestination::Graveyard)
            && self
                .stack_copiable_spell_subtypes(entry.id())
                .is_some_and(|types| types.contains(&crate::program::SpellSubtype::Vengeance));
        let destination = if rebound_source.is_some() || adventure || vengeance {
            Some(ObjectDestination::Exile)
        } else if omen {
            Some(ObjectDestination::LibraryTop)
        } else {
            destination
        };
        let (window, mut exit) = match completion {
            crate::occurrence::EntryCompletion::Resolved
            | crate::occurrence::EntryCompletion::InterveningIfFalse => self
                .window
                .finish_resolution_with_exit(self.window.revision(), entry.id(), destination)?,
            crate::occurrence::EntryCompletion::AllTargetsIllegal => self
                .window
                .finish_unresolved_with_exit(self.window.revision(), entry.id(), destination)?,
        };
        self.window = window;
        let finished_id = entry.id();
        self.resolution_player_controls
            .retain(|(eid, _, _)| *eid != finished_id);
        if completion != crate::occurrence::EntryCompletion::Resolved {
            self.characteristics
                .pending_turn_face_up_before_events
                .remove(&finished_id);
        }
        let mut movement = match &exit {
            Some(crate::stack_window::StackExit::Object(movement)) => Some(movement.clone()),
            _ => None,
        };
        if let Some(crate::stack_window::StackExit::Copy { after, .. }) = &exit
            && after.zone == ObjectZone::Battlefield
            && let Some(token_id) = after.permanent_object
        {
            let mut summary = entry.cast_summary().clone();
            if summary.chosen_x.is_none() {
                summary.chosen_x = entry.chosen_x().cloned();
            }
            self.characteristics
                .cast_summaries
                .insert(token_id, summary);
        }
        if adventure
            && let Some(moved) = movement.as_ref()
            && moved.after.zone() == ObjectZone::Exile
            && moved.after.card_id().is_some()
        {
            self.adventured
                .insert((moved.after.id(), entry.controller()));
        }
        if omen {
            let shuffle_owner = movement
                .as_ref()
                .and_then(|moved| match moved.after.zone() {
                    ObjectZone::Library(owner) if moved.after.card_id().is_some() => Some(owner),
                    _ => None,
                })
                .or(match &exit {
                    Some(crate::stack_window::StackExit::Copy { after, .. }) => match after.zone {
                        ObjectZone::Library(owner) => Some(owner),
                        _ => None,
                    },
                    _ => None,
                });
            if let Some(owner) = shuffle_owner {
                self.pending_post_resolution_shuffles.push_back((
                    owner,
                    EventCause::ResolutionCompleted {
                        entry: entry.id(),
                        completion,
                    },
                ));
            }
        }
        if let (Some(source), Some(moved)) = (rebound_source, movement.as_ref())
            && moved.after.zone() == ObjectZone::Exile
        {
            self.triggers
                .delay_rebound(source, moved.after.id(), entry.controller());
        }
        let mut entry_counters = None;
        let mut entry_door_unlocked = None;
        if let Some(movement) = &mut movement
            && movement.after.zone() == ObjectZone::Battlefield
            && movement.before.zone() != ObjectZone::Battlefield
        {
            if !matches!(
                movement.before.origin(),
                crate::object_identity::ObjectOrigin::PermanentSpellCopy { .. }
            ) && let Some(half) = movement.before.split_half()
            {
                let doors = self
                    .characteristics
                    .unlocked_doors
                    .entry(movement.after.id())
                    .or_default();
                match half {
                    crate::program::SplitHalf::Left => doors.left = true,
                    crate::program::SplitHalf::Right => doors.right = true,
                    crate::program::SplitHalf::Extra(_) => {}
                }
                let fully_unlocked = doors.fully_unlocked();
                entry_door_unlocked = Some((
                    movement.after.id(),
                    entry.controller(),
                    half,
                    fully_unlocked,
                ));
            }
            self.stage_resolution_entry_choice(movement.before.id(), movement.after.id())?;
            self.characteristics
                .remap_resolved_effects_object(movement.before.id(), movement.after.id());
            self.characteristics
                .register_battlefield_entry(movement.after.id())?;
            if self
                .characteristics
                .flash_sac_cleanup_spells
                .remove(&movement.before.id())
                && let Some(entered_appearance) = self
                    .rules_snapshot(None)?
                    .view()
                    .appearance(movement.after.id())
            {
                let sac_body = crate::program::ExecutableBody::new(
                    crate::program::BodyTarget::None,
                    vec![crate::program::Instruction::ZoneOp(Box::new(
                        crate::toolbox::ZoneOpSpec::sacrifice_delayed_objects(vec![
                            movement.after.id(),
                        ]),
                    ))],
                );
                self.triggers.delay_event_trigger(
                    entered_appearance,
                    movement.after.controller().unwrap_or(entry.controller()),
                    crate::program::TriggerSpec::step_began(
                        crate::turn::Step::Cleanup,
                        crate::program::PlayerRelation::AnyParticipant,
                    ),
                    Vec::new(),
                    sac_body,
                    crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                    true,
                    None,
                    None,
                    None,
                    Vec::new(),
                );
            }
            // Check the spell's own pre-replacement program before entry copy replacements
            // (e.g. Mystic Reflection) can overwrite `copiable_program` (CR 702.176a).
            let spell_paid_impending = entry.paid_conditional_cost()
                && matches!(
                    self.copiable_program(movement.after.id())
                        .and_then(|p| p.conditional_cost.as_ref()),
                    Some(crate::program::ConditionalCastCost::Impending { .. })
                );
            self.apply_battlefield_entry_replacements(&[movement.after.id()])?;
            if self
                .characteristics
                .bestowed_spells
                .remove(&movement.before.id())
            {
                self.characteristics
                    .enter_bestowed(entry.id(), movement.after.id())?;
            }
            if !entry.kicker_choices().is_empty() {
                self.characteristics.kicked.insert(movement.after.id());
                self.characteristics
                    .kicker_counts
                    .insert(movement.after.id(), entry.kicker_choices().clone());
            }
            self.characteristics
                .kicker_counts
                .remove(&movement.before.id());
            if entry.paid_conditional_cost() || entry.cast_summary().paid_alternative {
                self.characteristics
                    .paid_alternative_objects
                    .insert(movement.after.id());
            }
            if spell_paid_impending {
                self.characteristics
                    .impending_paid
                    .insert(movement.after.id());
            }
            if let Some(emerge_pt) = self
                .characteristics
                .emerge_sacrificed_pt
                .remove(&movement.before.id())
            {
                self.characteristics
                    .emerge_sacrificed_pt
                    .insert(movement.after.id(), emerge_pt);
            }
            if let Some(escape_kws) = self
                .characteristics
                .escape_exiled_creature_keywords
                .remove(&movement.before.id())
            {
                self.characteristics
                    .escape_exiled_creature_keywords
                    .insert(movement.after.id(), escape_kws);
            }
            if let Some(delve_exiled) = self
                .characteristics
                .linked_exiles
                .remove(&movement.before.id())
            {
                let linked = self
                    .characteristics
                    .linked_exiles
                    .entry(movement.after.id())
                    .or_default();
                for exiled_id in delve_exiled {
                    if !linked.contains(&exiled_id) {
                        linked.push(exiled_id);
                    }
                    self.characteristics
                        .linked_exile_no_auto_return
                        .insert(exiled_id);
                }
            }
            let mut summary = entry.cast_summary().clone();
            if summary.chosen_x.is_none() {
                summary.chosen_x = entry.chosen_x().cloned();
            }
            self.characteristics
                .cast_summaries
                .insert(movement.after.id(), summary);
            let convoked_key = crate::toolbox::StateTrackKey::Object(
                movement.before.id(),
                "convoked_count".to_owned(),
            );
            if let Some(val) = self.state_tracks.clear(&convoked_key) {
                self.state_tracks.set(
                    crate::toolbox::StateTrackKey::Object(
                        movement.after.id(),
                        "convoked_count".to_owned(),
                    ),
                    val,
                );
            }
            self.characteristics
                .transfer_object_state_track_ints(movement.before.id(), movement.after.id());
            let granted_evoke_entry = self.granted_evoke_entries.remove(&entry.id());
            if granted_evoke_entry
                || (entry.paid_conditional_cost()
                    && self.copiable_program(movement.after.id()).is_some_and(|p| {
                        matches!(
                            p.conditional_cost,
                            Some(
                                crate::program::ConditionalCastCost::Evoke(_)
                                    | crate::program::ConditionalCastCost::EvokeExtra { .. }
                            )
                        )
                    }))
            {
                self.characteristics.evoked.insert(movement.after.id());
            }
            let granted_dash_entry = self.granted_dash_entries.remove(&entry.id());
            let granted_blitz_entry = self.granted_blitz_entries.remove(&entry.id());
            if let Some(kind) = if granted_dash_entry {
                Some(crate::program::EndStepCast::Dash)
            } else if granted_blitz_entry {
                Some(crate::program::EndStepCast::Blitz)
            } else if entry.paid_conditional_cost()
                && let Some(
                    crate::program::ConditionalCastCost::EndStep { kind, .. }
                    | crate::program::ConditionalCastCost::EndStepExtra { kind, .. },
                ) = self
                    .copiable_program(movement.after.id())
                    .and_then(|p| p.conditional_cost.as_ref())
            {
                Some(*kind)
            } else {
                None
            } {
                let spell = before
                    .view()
                    .appearance(movement.before.id())
                    .ok_or(EffectError::InconsistentProgram)?;
                self.characteristics
                    .end_step_casts
                    .insert(movement.after.id(), kind);
                self.triggers
                    .delay_cast(spell, movement.after.id(), kind, entry.controller());
            }
            let mut extra = PowerToughnessCounters::default();
            if let Some(card) = movement.before.card_id() {
                extra.plus_one =
                    self.take_commander_mana_entry_counters(movement.before.id(), card);
            }
            if let Some(mana_plus_one) = self
                .floating_mana
                .spell_entry_plus_one
                .remove(&movement.before.id())
            {
                extra.plus_one = extra.plus_one.plus(&mana_plus_one);
            }
            if let Some(grants) = self
                .floating_mana
                .spell_entry_keywords
                .remove(&movement.before.id())
            {
                for (keyword, dur) in grants {
                    let parts = crate::characteristics::ResolvedParts(vec![
                        crate::characteristics::ResolvedPart::Abilities(
                            crate::characteristics::AbilityChange::grant_keywords([keyword]),
                        ),
                    ]);
                    let resolved_dur = match dur {
                        mana_provenance::ManaEntryKeywordDuration::Permanent => {
                            crate::characteristics::ResolvedDuration::NoStatedDuration
                        }
                        mana_provenance::ManaEntryKeywordDuration::UntilEndOfTurn => {
                            crate::characteristics::ResolvedDuration::UntilEndOfTurn
                        }
                        mana_provenance::ManaEntryKeywordDuration::UntilControllerNextTurn => {
                            crate::characteristics::ResolvedDuration::UntilControllerNextTurn
                        }
                    };
                    self.characteristics.add_effect(
                        entry.id(),
                        movement.after.id(),
                        parts,
                        resolved_dur,
                    )?;
                }
            }
            if let Some(riot_count) = self
                .floating_mana
                .spell_entry_riot
                .remove(&movement.before.id())
                && riot_count > 0
            {
                let printed_entry_tap = self
                    .copiable_program(movement.after.id())
                    .and_then(|p| p.permanent())
                    .and_then(|p| p.entry_tap);
                match printed_entry_tap {
                    None => match self.entry_choices.get(&movement.after.id()).cloned() {
                        Some(crate::land::EntryChoice::OptionIndex(0)) => {
                            extra.plus_one =
                                extra.plus_one.plus(&RulesInteger::from_usize(riot_count));
                        }
                        Some(crate::land::EntryChoice::OptionIndex(1)) => {
                            let parts = crate::characteristics::ResolvedParts(vec![
                                crate::characteristics::ResolvedPart::Abilities(
                                    crate::characteristics::AbilityChange::grant_keywords([
                                        KeywordAbility::Haste,
                                    ]),
                                ),
                            ]);
                            self.characteristics.add_effect(
                                entry.id(),
                                movement.after.id(),
                                parts,
                                crate::characteristics::ResolvedDuration::NoStatedDuration,
                            )?;
                            if riot_count > 1 {
                                extra.plus_one = extra
                                    .plus_one
                                    .plus(&RulesInteger::from_usize(riot_count - 1));
                            }
                        }
                        _ => {}
                    },
                    Some(_) => {
                        // Printed entry_tap owns entry_choices (including printed Riot already
                        // applied in entry_counters.rs, or ChooseOptions / Unleash / Always).
                        // Never misinterpret its choice as mana-granted Riot; apply +1/+1
                        // counters for each mana-granted Riot instance (CR 702.136b).
                        extra.plus_one = extra.plus_one.plus(&RulesInteger::from_usize(riot_count));
                    }
                }
            }
            if let Some((controller, _)) = self
                .characteristics
                .suspend_haste
                .remove(&movement.before.id())
            {
                let parts = crate::characteristics::ResolvedParts(vec![
                    crate::characteristics::ResolvedPart::Abilities(
                        crate::characteristics::AbilityChange::grant_keywords([
                            KeywordAbility::Haste,
                        ]),
                    ),
                ]);
                let effect = self.characteristics.add_effect(
                    entry.id(),
                    movement.after.id(),
                    parts,
                    crate::characteristics::ResolvedDuration::NoStatedDuration,
                )?;
                self.characteristics
                    .suspend_haste
                    .insert(movement.after.id(), (controller, Some(effect.id)));
            }
            if entry.paid_conditional_cost()
                && matches!(entry.kind(), StackKind::CardSpell(_))
                && let Some(crate::program::ConditionalCastCost::Escape { entry_counters, .. }) =
                    movement
                        .after
                        .card_id()
                        .and_then(|id| self.programs.get(&id))
                        .and_then(|p| p.conditional_cost.as_ref())
            {
                extra.plus_one = extra.plus_one.plus(&i64::from(*entry_counters).into());
            }
            let added = self.apply_spell_entry_counters(
                &before,
                movement.after.id(),
                extra,
                entry.sunburst_colors(),
                Some(entry),
            )?;
            if let Some(defender) = entry.attacking_defender() {
                movement.after = self.put_attacking(movement.after.id(), defender)?;
            } else {
                movement.after = self
                    .window
                    .cards()
                    .get(movement.after.id())
                    .ok_or(EffectError::InconsistentProgram)?
                    .clone();
            }
            if let Some(crate::stack_window::StackExit::Object(moved)) = &mut exit {
                moved.after = movement.after.clone();
            }
            if added.valid_placement() {
                entry_counters = Some((movement.before.id(), movement.after.id(), added));
            }
            if let Some(exiled_ids) = self.independent_exile_links.remove(&(
                movement.before.id(),
                crate::program::LinkedExileGroup::SourceLinked,
            )) {
                let linked = self
                    .independent_exile_links
                    .entry((
                        movement.after.id(),
                        crate::program::LinkedExileGroup::SourceLinked,
                    ))
                    .or_default();
                linked.extend(exiled_ids);
            }
            if let Some(exiled_ids) = self
                .characteristics
                .linked_exiles
                .remove(&movement.before.id())
            {
                let linked = self
                    .characteristics
                    .linked_exiles
                    .entry(movement.after.id())
                    .or_default();
                for exiled_id in exiled_ids {
                    if !linked.contains(&exiled_id) {
                        linked.push(exiled_id);
                    }
                    self.object_tags.set(
                        exiled_id,
                        crate::toolbox::TagKey::LinkedSource(movement.after.id()),
                        crate::toolbox::TagValue::Object(movement.after.id()),
                    );
                }
            }
            if let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry.id())
                && let Some((exiled_id, _)) = payload.exiled_cost_creature
            {
                self.independent_exile_links
                    .entry((
                        movement.after.id(),
                        crate::program::LinkedExileGroup::SourceLinked,
                    ))
                    .or_default()
                    .insert(exiled_id);
            }
            if let Some(host) = self.resolution_aura_choices.remove(&movement.before.id()) {
                self.characteristics
                    .attach(movement.after.id(), host, true)?;
                self.queue_as_becomes_attached_choices_now(movement.after.id());
            } else if let [bound] = entry.targets().targets()
                && matches!(
                    self.attachment_kind(movement.after.id()),
                    Some(crate::attachment::AttachmentKind::Aura(_))
                )
            {
                self.characteristics
                    .attach(movement.after.id(), bound.choice().target, true)?;
                self.queue_as_becomes_attached_choices_now(movement.after.id());
            }
        }
        let reason = if matches!(destination, Some(ObjectDestination::Battlefield { .. })) {
            ZoneReason::PermanentResolution
        } else if completion == crate::occurrence::EntryCompletion::AllTargetsIllegal {
            ZoneReason::AllTargetsIllegalExit
        } else if matches!(self.payloads.get(&entry.id()), Some(StackPayload::Instructions(payload)) if payload.exile_on_resolve || payload.exile_if_graveyard)
        {
            let exile_riders = if let Some(StackPayload::Instructions(payload)) =
                self.payloads.get(&entry.id())
                && let Some(crate::stack_window::StackExit::Object(moved)) = &exit
                && moved.after.zone() == ObjectZone::Exile
            {
                if let Some(link_source) = payload.exile_on_resolve_link {
                    let linked = self
                        .characteristics
                        .linked_exiles
                        .entry(link_source)
                        .or_default();
                    if !linked.contains(&moved.after.id()) {
                        linked.push(moved.after.id());
                    }
                }
                if payload.exile_on_resolve && !payload.exile_on_resolve_riders.is_empty() {
                    Some((moved.after.id(), payload.exile_on_resolve_riders.clone()))
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((exiled_id, riders)) = exile_riders {
                for (appearance, rider_ctrl, rider_body) in riders {
                    for ins in rider_body.instructions {
                        if let Instruction::ScheduleDelayedStepTrigger {
                            step,
                            own_step_only,
                            step_owner,
                            skip_current_turn,
                            expires_end_of_turn,
                            mut body,
                        } = ins
                        {
                            let resolved_step_owner = match step_owner {
                                Some(crate::program::ResolvingPlayer::Controller) => {
                                    Some(rider_ctrl)
                                }
                                Some(other) => self
                                    .eval_player_selector_at(
                                        rider_ctrl,
                                        Some(entry),
                                        &crate::toolbox::PlayerSelector::Resolving(other),
                                        None,
                                    )
                                    .ok()
                                    .and_then(|v| v.into_iter().next()),
                                None => None,
                            };
                            let min_turn = skip_current_turn
                                .then(|| self.current_turn_number.saturating_add(1));
                            let max_turn = expires_end_of_turn.then_some(self.current_turn_number);
                            super::progress_rules::materialize_last_moved_in_body(
                                &mut body,
                                &[exiled_id],
                            );
                            for b_ins in &mut body.instructions {
                                if let Instruction::ZoneOp(zspec) = b_ins
                                    && matches!(
                                        zspec.source,
                                        crate::toolbox::ObjectQuery::TriggerSubject
                                    )
                                {
                                    zspec.source =
                                        crate::toolbox::ObjectQuery::Fixed(vec![exiled_id]);
                                }
                            }
                            self.triggers.delay_step_body_with_owner(
                                appearance.clone(),
                                rider_ctrl,
                                step,
                                own_step_only,
                                resolved_step_owner,
                                min_turn,
                                max_turn,
                                body,
                            );
                        }
                    }
                }
            }
            ZoneReason::ExiledByEffect
        } else {
            ZoneReason::ResolutionExit
        };
        self.emit_from(
            EventCause::ResolutionCompleted {
                entry: entry.id(),
                completion,
            },
            &before,
            None,
            append,
            |previous, current, controllers| {
                let value = if let Some(exit) = exit {
                    exit_occurrence_at(previous, current, exit, reason, controllers)?
                } else {
                    RulesOccurrence::EntryCompleted {
                        entry: entry.id(),
                        controller: entry.controller(),
                        kind: entry.kind().clone(),
                        completion,
                    }
                };
                let mut rows = vec![value];
                rows.extend(saga_completion);
                if let Some((
                    source_id,
                    ability_id,
                    controller,
                    tapped_source,
                    produced,
                    source_lki,
                )) = activated_mana_completion
                {
                    let produced_types: BTreeSet<ManaType> = produced.keys().copied().collect();
                    if !produced.is_empty() {
                        let after_pool = current
                            .mana_pool(controller)
                            .ok_or(EffectError::InconsistentProgram)?;
                        rows.push(RulesOccurrence::ManaProduced {
                            production: ManaProductionRecord {
                                source: source_id,
                                ability: crate::mana::ManaAbilityRef::Printed(ability_id),
                                controller,
                                recipient: None,
                                produced,
                                restriction: None,
                            },
                            before: previous
                                .mana_pool(controller)
                                .ok_or(EffectError::InconsistentProgram)?,
                            after: after_pool,
                        });
                    }
                    if tapped_source && track_tapped {
                        let was_artifact = previous
                            .evaluated
                            .get(source_id)
                            .filter(|obj| obj.zone == ObjectZone::Battlefield)
                            .or(source_lki.as_deref())
                            .is_some_and(|obj| obj.has_type(crate::program::CardType::Artifact));
                        if was_artifact {
                            rows.push(RulesOccurrence::ArtifactTappedForMana {
                                source: source_id,
                                actor: controller,
                            });
                        }
                        if let Some(appearance) =
                            previous.appearance_with_lki(source_id, source_lki.as_deref())
                        {
                            rows.push(RulesOccurrence::PermanentTappedForMana {
                                source: source_id,
                                actor: controller,
                                appearance: Box::new(appearance),
                                produced_types,
                            });
                        }
                    }
                }
                if let Some((object, player, half, fully_unlocked)) = entry_door_unlocked {
                    rows.push(RulesOccurrence::DoorUnlocked {
                        object,
                        player,
                        half,
                        fully_unlocked,
                    });
                }
                if let Some((source, object, added)) = entry_counters {
                    rows.push(RulesOccurrence::CountersPlaced {
                        object,
                        before: previous.characteristics.counters(object),
                        added,
                        after: current.characteristics.counters(object),
                        before_appearance: Box::new(
                            previous
                                .appearance(source)
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                        after_appearance: Box::new(
                            current
                                .appearance(object)
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                    });
                }
                Ok(rows)
            },
        )?;
        if let Some(movement) = &mut movement {
            movement.after = self
                .window
                .cards()
                .get(movement.after.id())
                .ok_or(EffectError::InconsistentProgram)?
                .clone();
        }
        Ok(movement)
    }

    pub(crate) fn begin_retained_mana(&mut self, issued: &[ManaProductionRecord]) {
        self.retained_mana = Some(issued.iter().cloned().collect());
    }
    pub(crate) fn finish_retained_mana(&mut self) -> Result<(), EffectError> {
        if self
            .retained_mana
            .take()
            .is_some_and(|records| !records.is_empty())
        {
            return Err(EffectError::InconsistentProgram);
        }
        Ok(())
    }
    pub(super) fn retained_mana_amount(
        &self,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
    ) -> Option<RulesInteger> {
        self.retained_mana
            .as_ref()?
            .front()
            .filter(|p| p.source == source && p.ability == ability)
            .map(|p| {
                p.produced
                    .values()
                    .fold(0.into(), |sum: RulesInteger, count| sum.plus(count))
            })
    }
    // Internal mana-credit helper passing source, restriction, and journal context explicitly.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn credit_mana_at_cut(
        &mut self,
        source: ObjectId,
        ability: crate::mana::ManaAbilityRef,
        players: (SeatId, SeatId),
        produced: BTreeMap<ManaType, RulesInteger>,
        restriction: Option<crate::mana::ManaRestriction>,
        triggered: bool,
        sacrificed_source: Option<SacrificedManaSource>,
        append: &mut RulesJournal,
    ) -> Result<ManaProductionRecord, EffectError> {
        let (controller, recipient) = players;
        let produced = if let Some(records) = &mut self.retained_mana {
            let original = records
                .pop_front()
                .filter(|p| {
                    p.source == source
                        && p.ability == ability
                        && p.controller == controller
                        && p.recipient.unwrap_or(controller) == recipient
                        && p.restriction == restriction
                })
                .ok_or(EffectError::InconsistentProgram)?;
            original.produced
        } else {
            produced
        };

        // A counted mana ability may legally resolve producing nothing. Its tap
        // and activation facts already exist; CR 106.12a requires real produced
        // mana before a tapped-for-mana occurrence can arise.
        if produced.is_empty() {
            return Ok(self.credit_mana(
                source,
                ability,
                (controller, recipient),
                produced,
                restriction,
            ));
        }
        let before = self.rules_snapshot(None)?;
        let output = before
            .evaluated
            .get(source)
            .and_then(|p| p.mana_output(ability));
        let tap_mana = !triggered
            && !matches!(
                ability,
                crate::mana::ManaAbilityRef::PayLifeRule(_)
                    | crate::mana::ManaAbilityRef::Emblem(_, _)
            )
            && sacrificed_source
                .as_ref()
                .is_none_or(|source| source.tapped)
            && !output
                .as_deref()
                .is_some_and(crate::mana::ManaOutput::skips_source_tap);
        let produced = if self.retained_mana.is_some() {
            produced
        } else {
            self.apply_mana_production_replacements(
                &before.evaluated,
                source,
                sacrificed_source.as_ref().and_then(|s| s.lki.as_deref()),
                controller,
                tap_mana,
                produced,
            )
        };
        let was_artifact = sacrificed_source
            .as_ref()
            .map(|source| source.was_artifact)
            .unwrap_or_else(|| {
                before.evaluated.get(source).is_some_and(|object| {
                    object.zone == ObjectZone::Battlefield && object.has_type(CardType::Artifact)
                })
            });
        let spend_effect = output
            .as_deref()
            .and_then(crate::mana::ManaOutput::spend_effect_rule)
            .or_else(|| sacrificed_source.as_ref().and_then(|s| s.spend_effect));
        if !triggered && let Some(effect) = spend_effect {
            let appearance = before
                .view()
                .appearance(source)
                .or_else(|| {
                    sacrificed_source
                        .as_ref()
                        .and_then(|s| s.source_appearance.as_deref().cloned())
                })
                .ok_or(EffectError::InconsistentProgram)?;
            self.record_mana_lots(appearance, recipient, &produced, effect)?;
        }
        let source_traits = sacrificed_source
            .as_ref()
            .map(|source| source.source_traits.clone())
            .unwrap_or_else(|| {
                before
                    .evaluated
                    .get(source)
                    .map(super::mana_provenance::mana_source_traits_for_evaluated)
                    .unwrap_or_default()
            });
        self.record_mana_source_traits(recipient, source, &produced, &source_traits);
        let all_players_add = self.has_all_players_add_mana(&before.evaluated);
        let production = self.credit_mana(
            source,
            ability,
            (controller, recipient),
            produced.clone(),
            restriction.clone(),
        );
        if all_players_add {
            let other_seats: Vec<SeatId> = self
                .window
                .participants()
                .iter()
                .copied()
                .filter(|&s| s != recipient)
                .collect();
            for other in other_seats {
                let _ = self.credit_mana(
                    source,
                    ability,
                    (controller, other),
                    produced.clone(),
                    restriction.clone(),
                );
            }
        }
        let total_mana_produced = production
            .produced
            .values()
            .fold(RulesInteger::from(0), |acc, n| acc.plus(n));
        self.state_tracks.set(
            crate::toolbox::StateTrackKey::Object(source, "last_mana_produced".to_owned()),
            crate::toolbox::StateTrackValue::Int(total_mana_produced),
        );
        let record_artifact_tap = tap_mana && was_artifact && self.track_artifact_tapped_for_mana;
        let record_perm_tap = tap_mana && self.track_artifact_tapped_for_mana;
        self.emit_from(
            EventCause::ManaProduced { source, ability },
            &before,
            None,
            append,
            |previous, current, _| {
                let mut values = vec![RulesOccurrence::ManaProduced {
                    production: production.clone(),
                    before: previous
                        .mana_pool(recipient)
                        .ok_or(EffectError::InconsistentProgram)?,
                    after: current
                        .mana_pool(recipient)
                        .ok_or(EffectError::InconsistentProgram)?,
                }];
                if record_artifact_tap {
                    values.push(RulesOccurrence::ArtifactTappedForMana {
                        source,
                        actor: controller,
                    });
                }
                if record_perm_tap && let Some(appearance) = previous.appearance(source) {
                    values.push(RulesOccurrence::PermanentTappedForMana {
                        source,
                        actor: controller,
                        appearance: Box::new(appearance),
                        produced_types: production.produced.keys().copied().collect(),
                    });
                }
                Ok(values)
            },
        )?;
        // Triggered mana abilities resolve immediately after the land ability,
        // without using the stack. Capture each surviving instance at this cut.
        // CR 605.1b / 605.4a: If a Land's own triggered mana ability (e.g. a Land Caged Sun)
        // adds mana of its chosen color, it triggers itself in an uninterruptible mandatory loop
        // that concludes the game in a draw under CR 104.4b / 732.4.
        let was_land_ability = sacrificed_source
            .as_ref()
            .map(|source| source.was_land)
            .unwrap_or_else(|| {
                before.evaluated.get(source).is_some_and(|object| {
                    object.zone == ObjectZone::Battlefield
                        && object.has_type(crate::program::CardType::Land)
                })
            });
        if tap_mana || was_land_ability {
            if triggered && self.triggered_mana_chain_depth >= 16 {
                self.triggered_mana_loop_draw = true;
                return Ok(production);
            }
            let current = self.evaluated_characteristics()?;
            let was_land = sacrificed_source
                .as_ref()
                .map(|source| source.was_land)
                .unwrap_or_else(|| {
                    current.get(source).is_some_and(|object| {
                        object.zone == ObjectZone::Battlefield
                            && object.has_type(crate::program::CardType::Land)
                    })
                });
            let names = sacrificed_source
                .as_ref()
                .map(|source| &source.names)
                .or_else(|| before.evaluated.get(source).map(|land| &land.current_names));
            let mut immediate_triggered_mana: Vec<(
                ObjectId,
                crate::mana::ManaAbilityId,
                SeatId,
                BTreeMap<ManaType, RulesInteger>,
            )> = Vec::new();
            for object in current
                .objects
                .values()
                .filter(|object| object.zone == ObjectZone::Battlefield)
            {
                let Some(mana_controller) = object.controller else {
                    continue;
                };
                for mana in &object.printed_text.mana {
                    if !object.abilities.mana.contains(&mana.id) {
                        continue;
                    }
                    let crate::mana::ManaOutput::Triggered(rule) = &mana.output else {
                        continue;
                    };
                    if !tap_mana
                        && !matches!(
                            rule,
                            crate::mana::TriggeredManaRule::LandTappedChosenColor { .. }
                        )
                    {
                        continue;
                    }
                    let allow_any_controller = matches!(
                        rule,
                        crate::mana::TriggeredManaRule::ImprintedLandTappedSameType
                            | crate::mana::TriggeredManaRule::LandTappedBonus {
                                controller_only: false,
                                ..
                            }
                            | crate::mana::TriggeredManaRule::LandTappedChosenColor {
                                controller_only: false
                            }
                            | crate::mana::TriggeredManaRule::EnchantedLandTapped { .. }
                    );
                    if !allow_any_controller && mana_controller != controller {
                        continue;
                    }
                    if let crate::mana::TriggeredManaRule::EnchantedLandTapped { extra } = rule {
                        let attached_to_source = object.attached_to
                            == Some(crate::targets::TargetRef::Object(source))
                            || before.evaluated.get(object.object).is_some_and(|prev| {
                                prev.attached_to == Some(crate::targets::TargetRef::Object(source))
                            });
                        if !was_land || !attached_to_source {
                            continue;
                        }
                        if self.retained_mana.as_ref().is_some_and(|records| {
                            !records.iter().any(|record| {
                                record.source == object.object
                                    && record.ability
                                        == crate::mana::ManaAbilityRef::Printed(mana.id)
                            })
                        }) {
                            continue;
                        }
                        match extra {
                            crate::mana::EnchantedLandManaBonus::Fixed(pool) => {
                                immediate_triggered_mana.push((
                                    object.object,
                                    mana.id,
                                    mana_controller,
                                    pool.clone(),
                                ));
                            }
                            crate::mana::EnchantedLandManaBonus::ChosenColor => {
                                let Some(chosen) =
                                    self.entry_color_choices.get(&object.object).copied()
                                else {
                                    continue;
                                };
                                immediate_triggered_mana.push((
                                    object.object,
                                    mana.id,
                                    mana_controller,
                                    BTreeMap::from([(chosen, 1.into())]),
                                ));
                            }
                            crate::mana::EnchantedLandManaBonus::AnyColor { count }
                            | crate::mana::EnchantedLandManaBonus::AnyCombination { count } => {
                                let colors: BTreeSet<ManaType> = ManaType::ALL
                                    .into_iter()
                                    .filter(|kind| *kind != ManaType::Colourless)
                                    .collect();
                                for _ in 0..*count {
                                    self.triggered_mana_queue.push((
                                        object.object,
                                        mana.id,
                                        mana_controller,
                                        controller,
                                        colors.clone(),
                                    ));
                                }
                            }
                        }
                        continue;
                    }
                    let colors = match rule {
                        crate::mana::TriggeredManaRule::ImprintedLandTappedSameType
                            if was_land
                                && names.is_some_and(|names| {
                                    self.characteristics
                                        .imprinted_cards
                                        .get(&object.object)
                                        .into_iter()
                                        .flatten()
                                        .filter_map(|id| current.get(*id))
                                        .any(|card| {
                                            card.zone == ObjectZone::Exile
                                                && self
                                                    .name_rules
                                                    .shares_name(names, &card.current_names)
                                        })
                                }) =>
                        {
                            production.produced.keys().copied().collect()
                        }
                        crate::mana::TriggeredManaRule::LandTappedWhileMonarch
                            if was_land && self.characteristics.monarch == Some(controller) =>
                        {
                            ManaType::ALL
                                .into_iter()
                                .filter(|kind| *kind != ManaType::Colourless)
                                .collect()
                        }
                        crate::mana::TriggeredManaRule::LandTappedBonus {
                            land_subtype,
                            bonus,
                            ..
                        } if was_land
                            && land_subtype.is_none_or(|sub| {
                                current
                                    .get(source)
                                    .or_else(|| before.evaluated.get(source))
                                    .is_some_and(|land| land.current_land_subtypes.contains(&sub))
                            }) =>
                        {
                            match bonus {
                                Some(mt) => {
                                    if !self.retained_mana.as_ref().is_some_and(|records| {
                                        !records.iter().any(|record| {
                                            record.source == object.object
                                                && record.ability
                                                    == crate::mana::ManaAbilityRef::Printed(mana.id)
                                        })
                                    }) {
                                        immediate_triggered_mana.push((
                                            object.object,
                                            mana.id,
                                            mana_controller,
                                            BTreeMap::from([(*mt, 1.into())]),
                                        ));
                                    }
                                    continue;
                                }
                                None => production.produced.keys().copied().collect(),
                            }
                        }
                        crate::mana::TriggeredManaRule::LandTappedChosenColor { .. }
                            if was_land =>
                        {
                            let Some(chosen) =
                                self.entry_color_choices.get(&object.object).copied()
                            else {
                                continue;
                            };
                            if !production.produced.contains_key(&chosen) {
                                continue;
                            }
                            if !self.retained_mana.as_ref().is_some_and(|records| {
                                !records.iter().any(|record| {
                                    record.source == object.object
                                        && record.ability
                                            == crate::mana::ManaAbilityRef::Printed(mana.id)
                                })
                            }) {
                                immediate_triggered_mana.push((
                                    object.object,
                                    mana.id,
                                    mana_controller,
                                    BTreeMap::from([(chosen, 1.into())]),
                                ));
                            }
                            continue;
                        }
                        crate::mana::TriggeredManaRule::PermanentTappedForColorless
                            if production.produced.contains_key(&ManaType::Colourless) =>
                        {
                            BTreeSet::from([ManaType::Colourless])
                        }
                        _ => continue,
                    };
                    if self.retained_mana.as_ref().is_some_and(|records| {
                        !records.iter().any(|record| {
                            record.source == object.object
                                && record.ability == crate::mana::ManaAbilityRef::Printed(mana.id)
                        })
                    }) {
                        continue;
                    }
                    self.triggered_mana_queue.push((
                        object.object,
                        mana.id,
                        mana_controller,
                        controller,
                        colors,
                    ));
                }
            }
            for (trig_source, trig_id, trig_controller, pool) in immediate_triggered_mana {
                self.triggered_mana_chain_depth = self.triggered_mana_chain_depth.saturating_add(1);
                let res = self.credit_mana_at_cut(
                    trig_source,
                    crate::mana::ManaAbilityRef::Printed(trig_id),
                    (trig_controller, controller),
                    pool,
                    None,
                    true,
                    None,
                    append,
                );
                self.triggered_mana_chain_depth = self.triggered_mana_chain_depth.saturating_sub(1);
                res?;
                if self.triggered_mana_loop_draw {
                    break;
                }
            }
        }
        Ok(production)
    }
    pub(super) fn debit_mana_at_cut(
        &mut self,
        payment: &ManaPaymentRecord,
        casting: bool,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if payment.spend.is_empty() {
            return if payment.from_lots.is_empty() {
                Ok(())
            } else {
                Err(EffectError::InvalidManaPayment(
                    ManaPaymentError::WrongTotal,
                ))
            };
        }
        let before = self.rules_snapshot(turn)?;
        self.debit_restricted_mana(payment.payer, &payment.restricted_mana)?;
        let (spent, spent_with_types) = self.spend_mana_lots_with_types(
            payment.payer,
            &payment.spend,
            &payment.restricted_mana,
            Some(&payment.from_lots),
        )?;
        let (spent_traits, spent_sources) =
            self.consume_mana_source_traits(payment.payer, &payment.spend, &spent_with_types);
        self.window.record_cast_mana_summary(
            payment.source,
            &payment.spend,
            spent_traits,
            spent_sources,
        )?;
        let mut expend_thresholds: Vec<u16> = Vec::new();
        if casting {
            let spent_total: u64 = payment.spend.iter().fold(0u64, |acc, s| {
                acc.saturating_add(s.amount.to_usize().map_or(0, |v| v as u64))
            });
            if spent_total > 0 {
                let total_ref = self
                    .characteristics
                    .spell_mana_spent_this_turn
                    .entry(payment.payer)
                    .or_insert(0);
                let before_spent = *total_ref;
                let after_spent = before_spent.saturating_add(spent_total);
                *total_ref = after_spent;
                let mut active_n = BTreeSet::new();
                fn collect_expend_n(ev: &crate::program::TriggerEvent, out: &mut BTreeSet<u16>) {
                    match ev {
                        crate::program::TriggerEvent::PlayerAction {
                            action: crate::program::PlayerTriggerAction::Expend(n),
                            ..
                        } => {
                            out.insert(*n);
                        }
                        crate::program::TriggerEvent::AnyOf(list) => {
                            for inner in list {
                                collect_expend_n(inner, out);
                            }
                        }
                        _ => {}
                    }
                }
                for (&obj_id, obj_chars) in &before.view().evaluated.objects {
                    if let Some(prog) = self.copiable_program(obj_id) {
                        for trig in &prog.triggered {
                            collect_expend_n(&trig.condition.event, &mut active_n);
                        }
                    }
                    for trigs in obj_chars.granted_triggers.values() {
                        for trig in trigs {
                            collect_expend_n(&trig.condition.event, &mut active_n);
                        }
                    }
                }
                for event in self.triggers.delayed_event_trigger_events() {
                    collect_expend_n(event, &mut active_n);
                }
                for n in active_n {
                    let threshold = u64::from(n);
                    if before_spent < threshold && threshold <= after_spent {
                        expend_thresholds.push(n);
                    }
                }
            }
            self.floating_mana.remember_cast(payment.source, spent);
        }
        self.debit_mana(payment.payer, &payment.spend);
        self.emit_from(
            EventCause::ManaDebited {
                entry: payment.source,
            },
            &before,
            turn,
            append,
            |previous, current, _| {
                let before_pool = previous
                    .mana_pool(payment.payer)
                    .ok_or(EffectError::InconsistentProgram)?;
                let after_pool = current
                    .mana_pool(payment.payer)
                    .ok_or(EffectError::InconsistentProgram)?;
                let mut occs: Vec<RulesOccurrence> = payment
                    .spend
                    .iter()
                    .map(|spend| RulesOccurrence::ManaDebited {
                        payment: payment.clone(),
                        mana_type: spend.mana_type,
                        amount: spend.amount.clone(),
                        before: before_pool[&spend.mana_type].clone(),
                        after: after_pool[&spend.mana_type].clone(),
                    })
                    .collect();
                for &n in &expend_thresholds {
                    occs.push(RulesOccurrence::KeywordActionPerformed {
                        player: payment.payer,
                        action: crate::program::PlayerTriggerAction::Expend(n),
                    });
                }
                Ok(occs)
            },
        )
    }
    /// Draw inside the enclosing tentative call without allocating another executor revision.
    pub(super) fn draw_at_cuts(
        &mut self,
        player: SeatId,
        amount: RulesInteger,
        origin: DrawOrigin,
        append: &mut RulesJournal,
    ) -> Result<DrawJournal, EffectError> {
        self.draw_at_cuts_from_library(player, player, amount, origin, append)
    }

    /// Draw inside the enclosing tentative call from `library_owner`'s library into `player`'s hand.
    pub(super) fn draw_at_cuts_from_library(
        &mut self,
        player: SeatId,
        library_owner: SeatId,
        amount: RulesInteger,
        origin: DrawOrigin,
        append: &mut RulesJournal,
    ) -> Result<DrawJournal, EffectError> {
        self.draw_at_cuts_from_library_inner(
            player,
            library_owner,
            amount,
            origin,
            true,
            None,
            append,
        )
    }

    /// Draw after `draw_replacement.rs` has already interactively applied battlefield draw-amount
    /// modifiers (`StaticDrawRule::ModifyDraw` and battlefield `ModifyAmount` event replacements).
    pub(super) fn draw_at_cuts_from_library_post_modifiers(
        &mut self,
        player: SeatId,
        library_owner: SeatId,
        amount: RulesInteger,
        origin: DrawOrigin,
        excluded_bodies: Option<
            &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        >,
        append: &mut RulesJournal,
    ) -> Result<DrawJournal, EffectError> {
        self.draw_at_cuts_from_library_inner(
            player,
            library_owner,
            amount,
            origin,
            false,
            excluded_bodies,
            append,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_at_cuts_from_library_inner(
        &mut self,
        player: SeatId,
        library_owner: SeatId,
        amount: RulesInteger,
        origin: DrawOrigin,
        apply_battlefield_amount_modifiers: bool,
        excluded_bodies: Option<
            &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
        >,
        append: &mut RulesJournal,
    ) -> Result<DrawJournal, EffectError> {
        #[cfg(test)]
        super::characteristic_observations::requested(self, player, origin, &amount);
        // This batch changes only the physical registry and failed-draw memory.
        // Its preceding after-result remains exact for the next unchanged before-cut.
        let mut context = self.rules_snapshot(None)?;
        let mut amount = amount;
        if amount.is_positive()
            && matches!(origin, DrawOrigin::Turn { .. })
            && self.should_skip_step(player, crate::turn::Step::Draw)?
        {
            amount = 0.into();
        }
        if amount.is_positive() && !matches!(origin, DrawOrigin::Opening) {
            let opponents = self.opponents_of(player)?;
            let draw_prohibited = context.evaluated.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield
                    && perm.has_battlefield_rule(|rule| match rule {
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule: crate::characteristics::StaticDrawRule::PlayersCannotDraw,
                            ..
                        } => perm
                            .controller
                            .is_some_and(|c| self.seats_within_range_of_influence(c, player)),
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule: crate::characteristics::StaticDrawRule::OpponentsCannotDraw,
                            ..
                        } => perm.controller.is_some_and(|c| opponents.contains(&c)),
                        _ => false,
                    })
            });
            if draw_prohibited
                || (self
                    .cards_drawn_this_turn
                    .get(&player)
                    .is_some_and(RulesInteger::is_positive)
                    && self.player_draw_capped_at_one(&context.evaluated, player)?)
            {
                amount = 0.into();
            }
        }
        if amount.is_positive() && !matches!(origin, DrawOrigin::Opening) {
            // Apply StaticDrawRule::ModifyDraw (Teferi's Ageless Insight, Thought Reflection, Phial of Galadriel).
            let hand_empty = self
                .window
                .cards()
                .iter()
                .all(|obj| obj.zone() != ObjectZone::Hand(player));
            let is_first_draw_step = self.is_first_draw_in_own_draw_step(player, origin);
            let mut total_add = 0i64;
            let mut factors: Vec<u8> = Vec::new();
            let mut skip_first_any = false;
            let mut skip_draw = false;
            let mut body_replacements: Vec<(
                super::event_replacement::EventBodyReplacement,
                Option<usize>,
            )> = Vec::new();
            let opponents = self.opponents_of(player)?;
            for perm in context
                .evaluated
                .objects
                .values()
                .filter(|p| p.zone == ObjectZone::Battlefield)
            {
                let Some(perm_ctrl) = perm.controller else {
                    continue;
                };
                for ability in perm
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&perm.printed_text.additional_battlefield_abilities)
                {
                    let active = perm.abilities.continuous == Some(ability.id())
                        || perm
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id());
                    if !active {
                        continue;
                    }
                    match ability {
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule:
                                crate::characteristics::StaticDrawRule::ModifyDraw {
                                    add,
                                    multiply,
                                    skip_first_draw_step,
                                    require_empty_hand,
                                },
                            ..
                        } if perm_ctrl == player && apply_battlefield_amount_modifiers => {
                            if *require_empty_hand && !hand_empty {
                                continue;
                            }
                            if *skip_first_draw_step && is_first_draw_step {
                                if amount <= 1.into() {
                                    continue;
                                }
                                skip_first_any = true;
                            }
                            total_add = total_add.saturating_add(i64::from(*add));
                            if *multiply > 1 {
                                factors.push(*multiply);
                            }
                        }
                        crate::characteristics::StaticContinuousAbility::EventReplacement {
                            id,
                            event:
                                event @ (crate::characteristics::ReplaceableEvent::Draw { .. }
                                | crate::characteristics::ReplaceableEvent::DrawFiltered {
                                    ..
                                }),
                            condition,
                            action,
                        } => {
                            let rel = match event {
                                crate::characteristics::ReplaceableEvent::Draw { player: rel } => {
                                    rel
                                }
                                crate::characteristics::ReplaceableEvent::DrawFiltered {
                                    player: rel,
                                    except_first_in_draw_step,
                                    only_first_each_turn,
                                    only_on_opponent_turn,
                                } => {
                                    let draws_so_far = self
                                        .cards_drawn_this_turn
                                        .get(&player)
                                        .cloned()
                                        .unwrap_or_else(|| 0.into());
                                    let is_first = !draws_so_far.is_positive();
                                    let is_first_draw_step_now = is_first_draw_step;
                                    if *except_first_in_draw_step && *only_first_each_turn {
                                        let extra_so_far = self
                                            .extra_draws_this_turn
                                            .get(&player)
                                            .cloned()
                                            .unwrap_or_else(|| 0.into());
                                        let is_first_extra = !extra_so_far.is_positive();
                                        if !is_first_extra
                                            || (is_first_draw_step_now && amount <= 1.into())
                                            || (*only_on_opponent_turn
                                                && !opponents
                                                    .iter()
                                                    .any(|s| self.is_active_seat(*s)))
                                        {
                                            continue;
                                        }
                                    } else if (*except_first_in_draw_step && is_first_draw_step_now)
                                        || (*only_first_each_turn && !is_first)
                                        || (*only_on_opponent_turn
                                            && !opponents.iter().any(|s| self.is_active_seat(*s)))
                                    {
                                        continue;
                                    }
                                    rel
                                }
                                _ => continue,
                            };
                            let applies = match rel {
                                crate::program::AffectedPlayers::BoundSlot(_) => false,
                                crate::program::AffectedPlayers::One(
                                    crate::program::ResolvingPlayer::Controller,
                                ) => player == perm_ctrl,
                                crate::program::AffectedPlayers::EachOpponent
                                | crate::program::AffectedPlayers::EachOtherPlayer => {
                                    opponents.contains(&perm_ctrl)
                                }
                                crate::program::AffectedPlayers::YourTeam => {
                                    crate::variants::are_teammates(
                                        &self.seat_teams,
                                        perm_ctrl,
                                        player,
                                    )
                                }
                                crate::program::AffectedPlayers::StonedPlayers => {
                                    self.is_player_stoned(player)
                                }
                                crate::program::AffectedPlayers::EachPlayer
                                | crate::program::AffectedPlayers::One(_)
                                | crate::program::AffectedPlayers::OpponentsOf(_)
                                | crate::program::AffectedPlayers::EachPlayerExcept(_) => true,
                            };
                            if !applies {
                                continue;
                            }
                            let ctx = crate::characteristics::WorldEvalCtx {
                                active_player: self.window.active_player(),
                                step: self.current_step,
                                participants: self.window.participants(),
                                life: Some(&self.life),
                                combat: self.combat.as_ref(),
                                cards: self.window.cards(),
                                programs: &self.programs,
                                state: &self.characteristics,
                                objects: &context.evaluated.objects,
                                source: perm.object,
                                controller: perm_ctrl,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            let cond_ok = condition.as_deref().is_none_or(|cond| {
                                self.eval_static_source_condition_at(
                                    &context.evaluated,
                                    cond,
                                    Some(perm.object),
                                    perm_ctrl,
                                    Some(player),
                                )
                            });
                            if !cond_ok {
                                continue;
                            }
                            match action {
                                crate::characteristics::StaticReplacementAction::ModifyAmount {
                                    add,
                                    multiply,
                                } if apply_battlefield_amount_modifiers => {
                                    let val =
                                        crate::characteristics::eval_world_value_expr(&ctx, add);
                                    if val.is_positive()
                                        && let Some(u) = val.to_usize()
                                    {
                                        total_add = total_add
                                            .saturating_add(i64::try_from(u).unwrap_or(i64::MAX));
                                    }
                                    if *multiply > 1 {
                                        factors.push(*multiply);
                                    }
                                }
                                crate::characteristics::StaticReplacementAction::ModifyAmount {
                                    ..
                                } => {}
                                crate::characteristics::StaticReplacementAction::Skip => {
                                    skip_draw = true;
                                }
                                crate::characteristics::StaticReplacementAction::ReplaceTokensWith { .. }
                                | crate::characteristics::StaticReplacementAction::ReplaceTokensWithCopyOf { .. }
                                | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreLowest
                                | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreHighest
                                | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreChosen
                        | crate::characteristics::StaticReplacementAction::PlaneswalkLookReorder { .. }
                        | crate::characteristics::StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                        | crate::characteristics::StaticReplacementAction::ModifyDieRollResult { .. }
                        | crate::characteristics::StaticReplacementAction::RerollDieResult { .. }
                        | crate::characteristics::StaticReplacementAction::RollMultipleDiceTakeTotal {
                            ..
                        }
                                | crate::characteristics::StaticReplacementAction::EnterUnderRuleController
                                        | crate::characteristics::StaticReplacementAction::EnterThenSacrificeExcess { .. }
                                | crate::characteristics::StaticReplacementAction::RemoveAllMarkedDamage
                        | crate::characteristics::StaticReplacementAction::ExileAndPlayWithoutPaying
                        | crate::characteristics::StaticReplacementAction::FlipTwoCoinsIgnoreOne
                        | crate::characteristics::StaticReplacementAction::ForceCoinFlipWin { .. }
                        | crate::characteristics::StaticReplacementAction::CapPerTurn { .. }
                        | crate::characteristics::StaticReplacementAction::ExileTopInstead
                        | crate::characteristics::StaticReplacementAction::SearchTopN(_)
                        | crate::characteristics::StaticReplacementAction::ControlSearch
                        | crate::characteristics::StaticReplacementAction::NoteStatOnZoneChange { .. }
                        | crate::characteristics::StaticReplacementAction::ExileSearchedCards { .. }
                        | crate::characteristics::StaticReplacementAction::InvertToLifeLoss { .. }
                        | crate::characteristics::StaticReplacementAction::RemoveAllCountersInstead(_)
                        | crate::characteristics::StaticReplacementAction::PutCountersInstead { .. } => {}
                                crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                                    optional,
                                    body,
                                } => {
                                    let key = (Some(perm.object), *id);
                                    if !optional
                                        && !self.active_event_replacements.contains(&key)
                                        && !excluded_bodies.is_some_and(|ex| ex.contains(&key))
                                    {
                                        skip_draw = true;
                                        body_replacements.push((
                                            super::event_replacement::EventBodyReplacement {
                                                source: Some(perm.object),
                                                ability: *id,
                                                controller: perm_ctrl,
                                                affected_player: player,
                                                optional: false,
                                                body: (**body).clone(),
                                            },
                                            None,
                                        ));
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            for (rule_idx, active) in self.temporary_rules.iter().enumerate() {
                if let Some(ab) = self.active_temporary_static(active, &context.evaluated)
                    && let crate::characteristics::StaticContinuousAbility::EventReplacement {
                        id,
                        event:
                            event @ (crate::characteristics::ReplaceableEvent::Draw { .. }
                            | crate::characteristics::ReplaceableEvent::DrawFiltered { .. }),
                        condition,
                        action,
                    } = ab
                {
                    let rel = match event {
                        crate::characteristics::ReplaceableEvent::Draw { player: rel } => rel,
                        crate::characteristics::ReplaceableEvent::DrawFiltered {
                            player: rel,
                            except_first_in_draw_step,
                            only_first_each_turn,
                            only_on_opponent_turn,
                        } => {
                            let draws_so_far = self
                                .cards_drawn_this_turn
                                .get(&player)
                                .cloned()
                                .unwrap_or_else(|| 0.into());
                            let is_first = !draws_so_far.is_positive();
                            let is_first_draw_step_now = is_first_draw_step;
                            if *except_first_in_draw_step && *only_first_each_turn {
                                let extra_so_far = self
                                    .extra_draws_this_turn
                                    .get(&player)
                                    .cloned()
                                    .unwrap_or_else(|| 0.into());
                                let is_first_extra = !extra_so_far.is_positive();
                                if !is_first_extra
                                    || (is_first_draw_step_now && amount <= 1.into())
                                    || (*only_on_opponent_turn
                                        && !opponents.iter().any(|s| self.is_active_seat(*s)))
                                {
                                    continue;
                                }
                            } else if (*except_first_in_draw_step && is_first_draw_step_now)
                                || (*only_first_each_turn && !is_first)
                                || (*only_on_opponent_turn
                                    && !opponents.iter().any(|s| self.is_active_seat(*s)))
                            {
                                continue;
                            }
                            rel
                        }
                        _ => continue,
                    };
                    let applies = match rel {
                        crate::program::AffectedPlayers::BoundSlot(_) => false,
                        crate::program::AffectedPlayers::One(
                            crate::program::ResolvingPlayer::Controller,
                        ) => player == active.controller,
                        crate::program::AffectedPlayers::One(
                            crate::program::ResolvingPlayer::ActivePlayer,
                        ) => self.is_active_seat(player),
                        crate::program::AffectedPlayers::One(
                            crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                        ) => {
                            if !active.resolved_players.is_empty() {
                                active.resolved_players.contains(&player)
                            } else {
                                self.is_active_seat(player)
                            }
                        }
                        crate::program::AffectedPlayers::EachOpponent
                        | crate::program::AffectedPlayers::EachOtherPlayer => {
                            opponents.contains(&active.controller)
                        }
                        crate::program::AffectedPlayers::YourTeam => {
                            crate::variants::are_teammates(
                                &self.seat_teams,
                                active.controller,
                                player,
                            )
                        }
                        crate::program::AffectedPlayers::StonedPlayers => {
                            self.is_player_stoned(player)
                        }
                        crate::program::AffectedPlayers::EachPlayer
                        | crate::program::AffectedPlayers::One(_)
                        | crate::program::AffectedPlayers::OpponentsOf(_)
                        | crate::program::AffectedPlayers::EachPlayerExcept(_) => true,
                    };
                    if !applies {
                        continue;
                    }
                    let cond_ok = condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            &context.evaluated,
                            cond,
                            active.source_object,
                            active.controller,
                            Some(player),
                        )
                    });
                    if !cond_ok {
                        continue;
                    }
                    let is_one_shot = matches!(
                        &active.rule,
                        crate::program::TemporaryRuleKind::TemporaryStatic { one_shot: true, .. }
                    );
                    match action {
                        crate::characteristics::StaticReplacementAction::ModifyAmount {
                            add,
                            multiply,
                        } => {
                            if let crate::program::ValueExpr::Literal(v) = add.as_ref()
                                && let Some(u) = v.to_usize()
                            {
                                total_add =
                                    total_add.saturating_add(i64::try_from(u).unwrap_or(i64::MAX));
                            }
                            if *multiply > 1 {
                                factors.push(*multiply);
                            }
                        }
                        crate::characteristics::StaticReplacementAction::Skip => {
                            skip_draw = true;
                        }
                        crate::characteristics::StaticReplacementAction::ReplaceTokensWith {
                            ..
                        }
                        | crate::characteristics::StaticReplacementAction::ReplaceTokensWithCopyOf {
                            ..
                        }
                        | crate::characteristics::StaticReplacementAction::EnterUnderRuleController
                                        | crate::characteristics::StaticReplacementAction::EnterThenSacrificeExcess { .. }
                        | crate::characteristics::StaticReplacementAction::RemoveAllMarkedDamage
                        | crate::characteristics::StaticReplacementAction::ExileAndPlayWithoutPaying
                        | crate::characteristics::StaticReplacementAction::FlipTwoCoinsIgnoreOne
                        | crate::characteristics::StaticReplacementAction::ForceCoinFlipWin { .. }
                        | crate::characteristics::StaticReplacementAction::CapPerTurn { .. }
                        | crate::characteristics::StaticReplacementAction::ExileTopInstead
                        | crate::characteristics::StaticReplacementAction::SearchTopN(_)
                        | crate::characteristics::StaticReplacementAction::ControlSearch
                        | crate::characteristics::StaticReplacementAction::NoteStatOnZoneChange { .. }
                        | crate::characteristics::StaticReplacementAction::ExileSearchedCards { .. }
                        | crate::characteristics::StaticReplacementAction::InvertToLifeLoss { .. }
                        | crate::characteristics::StaticReplacementAction::RemoveAllCountersInstead(_)
                        | crate::characteristics::StaticReplacementAction::PutCountersInstead { .. } => {}
                        crate::characteristics::StaticReplacementAction::ReplaceWithBody {
                            optional,
                            body,
                        } => {
                            let key = (active.source_object, *id);
                            if !optional
                                && !self.active_event_replacements.contains(&key)
                                && !excluded_bodies.is_some_and(|ex| ex.contains(&key))
                            {
                                skip_draw = true;
                                body_replacements.push((
                                    super::event_replacement::EventBodyReplacement {
                                        source: active.source_object,
                                        ability: *id,
                                        controller: active.controller,
                                        affected_player: player,
                                        optional: false,
                                        body: (**body).clone(),
                                    },
                                    is_one_shot.then_some(rule_idx),
                                ));
                            }
                        }
                        crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreLowest
                        | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreHighest
                        | crate::characteristics::StaticReplacementAction::RollExtraDieIgnoreChosen
                        | crate::characteristics::StaticReplacementAction::PlaneswalkLookReorder { .. }
                        | crate::characteristics::StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                        | crate::characteristics::StaticReplacementAction::ModifyDieRollResult { .. }
                        | crate::characteristics::StaticReplacementAction::RerollDieResult { .. }
                        | crate::characteristics::StaticReplacementAction::RollMultipleDiceTakeTotal {
                            ..
                        } => {}
                    }
                }
            }
            if !body_replacements.is_empty() {
                let draws = amount.to_usize().unwrap_or(1);
                let cause = EventCause::Draw { player, origin };
                let prior_inline_draws = std::mem::take(&mut self.inline_replacement_draw_events);
                let mut combined = DrawJournal::default();
                if let Some((rep, one_shot_idx)) = body_replacements.into_iter().next() {
                    if let Some(idx) = one_shot_idx {
                        if let Some(rule) = self.temporary_rules.get_mut(idx) {
                            rule.consumed = true;
                        }
                        if draws > 0 {
                            let res = self.execute_inline_replacement_body(&rep, cause, append);
                            combined
                                .events
                                .append(&mut self.inline_replacement_draw_events);
                            if let Err(err) = res {
                                self.inline_replacement_draw_events = prior_inline_draws;
                                return Err(err);
                            }
                        }
                        if draws > 1 {
                            let remaining = RulesInteger::from_usize(draws - 1);
                            let res = self.draw_at_cuts(player, remaining, origin, append);
                            self.inline_replacement_draw_events = prior_inline_draws;
                            let mut rest = res?;
                            combined.events.append(&mut rest.events);
                            return Ok(combined);
                        }
                    } else {
                        for _ in 0..draws {
                            let res =
                                self.execute_inline_replacement_body(&rep, cause.clone(), append);
                            combined
                                .events
                                .append(&mut self.inline_replacement_draw_events);
                            if let Err(err) = res {
                                self.inline_replacement_draw_events = prior_inline_draws;
                                return Err(err);
                            }
                        }
                    }
                }
                self.inline_replacement_draw_events = prior_inline_draws;
                return Ok(combined);
            }
            if skip_draw {
                amount = 0.into();
            } else if total_add != 0 || !factors.is_empty() {
                if skip_first_any {
                    let mut rest = amount.minus(&1.into());
                    if total_add != 0 {
                        rest = rest.plus(&RulesInteger::from(total_add)).max(0.into());
                    }
                    for f in factors {
                        rest = rest.times(&RulesInteger::from(i64::from(f)));
                    }
                    amount = rest.plus(&1.into());
                } else {
                    if total_add != 0 {
                        amount = amount.plus(&RulesInteger::from(total_add)).max(0.into());
                    }
                    for f in factors {
                        amount = amount.times(&RulesInteger::from(i64::from(f)));
                    }
                }
            }
            if amount.is_positive() && self.player_draw_capped_at_one(&context.evaluated, player)? {
                let already_drawn = self
                    .cards_drawn_this_turn
                    .get(&player)
                    .is_some_and(RulesInteger::is_positive);
                amount = if already_drawn {
                    0.into()
                } else {
                    amount.min(1.into())
                };
            }
        }
        let mut before_evaluated = context.evaluated.clone();
        let mut batch = if matches!(origin, DrawOrigin::Instruction { .. })
            && matches!(
                context.window.phase(),
                WindowPhase::Priority(PriorityPhase::RequiresChecks { .. })
            ) {
            context.window.begin_draw_batch_from_library_in_checks(
                context.window.revision(),
                player,
                library_owner,
                amount,
            )?
        } else {
            context.window.begin_draw_batch_from_library(
                context.window.revision(),
                player,
                library_owner,
                amount,
            )?
        };
        loop {
            let draw_from_anywhere = before_evaluated.controlled_rules(player, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule: crate::characteristics::StaticDrawRule::DrawFromAnywhereInLibrary,
                        ..
                    }
                )
            }) > 0;
            let draw_from_bottom = before_evaluated.controlled_rules(player, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule: crate::characteristics::StaticDrawRule::DrawFromBottom,
                        ..
                    }
                )
            }) > 0;
            let progress = if draw_from_anywhere
                && let Some(chosen_card) = self.preferred_library_draw.remove(&player)
            {
                batch.next_draw_specific(chosen_card)?
            } else {
                batch.next_draw_with_bottom(draw_from_bottom)?
            };
            match progress {
                DrawBatchProgress::Drawn {
                    before,
                    next,
                    movement,
                } => {
                    #[cfg(test)]
                    super::characteristic_observations::drawn(
                        self,
                        player,
                        origin,
                        &before,
                        next.cards(),
                        &movement,
                    );
                    let ordinal = self
                        .cards_drawn_this_turn
                        .get(&player)
                        .map_or_else(|| 1.into(), |count| count.plus(&1.into()));
                    let draw_count = self
                        .characteristics
                        .cards_drawn_this_turn_counts
                        .entry(player)
                        .or_insert(0);
                    *draw_count = draw_count.saturating_add(1);
                    if !matches!(origin, DrawOrigin::Opening)
                        && self.current_step == Some(crate::turn::Step::Draw)
                    {
                        let draw_step_count = self
                            .characteristics
                            .cards_drawn_in_draw_step_counts
                            .entry(player)
                            .or_insert(0);
                        *draw_step_count = draw_step_count.saturating_add(1);
                    }
                    if !matches!(origin, DrawOrigin::Opening) {
                        self.characteristics
                            .objects_drawn_this_turn
                            .insert(movement.after.id());
                    }
                    let updated_characteristics = self.characteristics.clone();
                    let (after_evaluated, state, records) = {
                        let previous = context.view_with_evaluated(&before, before_evaluated);
                        let current = context
                            .view_with_cards_and_state(next.cards(), &updated_characteristics)?;
                        let value = zone_occurrence_at(
                            &previous,
                            &current,
                            &movement,
                            ZoneReason::Draw { player },
                            &[],
                        )?;
                        let mut values = vec![value];
                        if !matches!(origin, DrawOrigin::Opening) {
                            let reveal_drawn = current.evaluated.objects.values().any(|perm| {
                                perm.zone == ObjectZone::Battlefield
                                    && perm.controller.is_some_and(|ctrl| {
                                        perm.has_battlefield_rule(|rule| match rule {
                                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                                rule:
                                                    crate::characteristics::StaticDrawRule::RevealEachCardDrawn {
                                                        player: rel,
                                                        chosen_player,
                                                    },
                                                ..
                                            } => {
                                                if *chosen_player {
                                                    self.characteristics
                                                        .entry_player_choices
                                                        .get(&perm.object)
                                                        == Some(&player)
                                                        || self
                                                            .characteristics
                                                            .chosen_entry_players
                                                            .get(&perm.object)
                                                            .is_some_and(|pair| pair[0] == player)
                                                } else {
                                                    rel.is_some_and(|r| match r {
                                                        crate::program::PlayerRelation::Controller => {
                                                            ctrl == player
                                                        }
                                                        crate::program::PlayerRelation::Opponent => {
                                                            self.opponents_of(ctrl)
                                                                .is_ok_and(|opps| opps.contains(&player))
                                                        }
                                                        crate::program::PlayerRelation::OtherPlayer => {
                                                            ctrl != player
                                                        }
                                                        crate::program::PlayerRelation::AnyParticipant => {
                                                            true
                                                        }
                                                    })
                                                }
                                            }
                                            _ => false,
                                        })
                                    })
                            });
                            if reveal_drawn {
                                values.push(RulesOccurrence::HandCardRevealed {
                                    object: movement.after.clone(),
                                });
                            }
                        }
                        if current.evaluated.objects.values().any(|source| {
                            source.zone == ObjectZone::Battlefield
                                && source.controller.is_some_and(|ctrl| {
                                    source.printed_text.triggered.iter().any(|ability| {
                                        source.abilities.triggered.contains(&ability.id)
                                            && ability.condition.event.any_leaf(&mut |ev| match ev {
                                                crate::program::TriggerEvent::PlayerAction {
                                                    player: rel,
                                                    action:
                                                        crate::program::PlayerTriggerAction::DrewCard {
                                                            nth_each_turn: Some(number),
                                                        },
                                                } if ordinal == i64::from(number.get()).into() => {
                                                    match rel {
                                                        crate::program::PlayerRelation::Controller => {
                                                            ctrl == player
                                                        }
                                                        crate::program::PlayerRelation::Opponent => {
                                                            self.opponents_of(ctrl)
                                                                .is_ok_and(|opps| opps.contains(&player))
                                                        }
                                                        crate::program::PlayerRelation::OtherPlayer => {
                                                            ctrl != player
                                                        }
                                                        crate::program::PlayerRelation::AnyParticipant => {
                                                            true
                                                        }
                                                    }
                                                }
                                                crate::program::TriggerEvent::ScopedPlayerAction {
                                                    player: scope,
                                                    action:
                                                        crate::program::PlayerTriggerAction::DrewCard {
                                                            nth_each_turn: Some(number),
                                                        },
                                                } if ordinal == i64::from(number.get()).into() => {
                                                    match scope {
                                                        crate::program::TriggerPlayerScope::Relation(rel) => match rel {
                                                            crate::program::PlayerRelation::Controller => ctrl == player,
                                                            crate::program::PlayerRelation::Opponent => self
                                                                .opponents_of(ctrl)
                                                                .is_ok_and(|opps| opps.contains(&player)),
                                                            crate::program::PlayerRelation::OtherPlayer => ctrl != player,
                                                            crate::program::PlayerRelation::AnyParticipant => true,
                                                        },
                                                        crate::program::TriggerPlayerScope::EnchantedPlayer => {
                                                            source.attached_to == Some(TargetRef::Player(player))
                                                        }
                                                        crate::program::TriggerPlayerScope::AttachedHostController => {
                                                            matches!(
                                                                source.attached_to,
                                                                Some(TargetRef::Object(host))
                                                                    if current.evaluated.get(host).and_then(|v| v.controller) == Some(player)
                                                            )
                                                        }
                                                        crate::program::TriggerPlayerScope::Monarch => {
                                                            current.characteristics.monarch == Some(player)
                                                        }
                                                        crate::program::TriggerPlayerScope::ChallengeDeck => {
                                                            current.characteristics.challenge_deck_seat == Some(player)
                                                        }
                                                        crate::program::TriggerPlayerScope::ChosenPlayer => {
                                                            current
                                                                .characteristics
                                                                .entry_player_choices
                                                                .get(&source.object)
                                                                == Some(&player)
                                                        }
                                                        crate::program::TriggerPlayerScope::Specific(seat) => {
                                                            *seat == Some(player)
                                                        }
                                                        crate::program::TriggerPlayerScope::ExiledCardOwner => {
                                                            current
                                                                .characteristics
                                                                .linked_exiles
                                                                .get(&source.object)
                                                                .is_some_and(|exiled| {
                                                                    exiled.iter().any(|&id| {
                                                                        current
                                                                            .cards
                                                                            .get(id)
                                                                            .is_some_and(|c| c.owner() == player)
                                                                    })
                                                                })
                                                        }
                                                        crate::program::TriggerPlayerScope::OpponentsTeam => {
                                                            self.characteristics.is_opponent_of(
                                                                self.window.participants(),
                                                                ctrl,
                                                                player,
                                                            )
                                                        }
                                                    }
                                                }
                                                _ => false,
                                            })
                                    })
                                })
                        }) {
                            values.push(RulesOccurrence::CardDrawOrdinal {
                                player,
                                number: ordinal.clone(),
                                card: movement.after.id(),
                            });
                        }
                        let triggers = std::mem::take(&mut self.triggers);
                        let (state, _, records) = triggers
                            .publish(
                                EventCause::Draw { player, origin },
                                values,
                                &previous,
                                &current,
                            )?
                            .into_parts();
                        (current.evaluated.clone(), state, records)
                    };
                    // Advance the batch snapshot's draw counters so subsequent draws in the
                    // same multi-draw loop (CR 121.2) see accurate per-card before/after counts.
                    context.characteristics = *updated_characteristics;
                    let is_turn_first_draw_step = matches!(origin, DrawOrigin::Turn { .. })
                        && self.current_step == Some(crate::turn::Step::Draw)
                        && self.is_active_seat(player)
                        && self
                            .characteristics
                            .cards_drawn_in_draw_step_counts
                            .get(&player)
                            .copied()
                            .unwrap_or(0)
                            == 1;
                    if !is_turn_first_draw_step {
                        let extra = self
                            .extra_draws_this_turn
                            .entry(player)
                            .or_insert_with(|| 0.into());
                        *extra = extra.plus(&1.into());
                    }
                    self.cards_drawn_this_turn.insert(player, ordinal);
                    *self.triggers = state;
                    append.append(records);
                    before_evaluated = after_evaluated;
                    batch = next;
                }
                DrawBatchProgress::Complete {
                    window,
                    mut journal,
                } => {
                    if matches!(journal.events.last(), Some(DrawEvent::EmptyLibrary { .. }))
                        && let Some(source) = before_evaluated
                            .controlled_rule_sources(player, |rule| {
                                matches!(
                                    rule,
                                    crate::characteristics::StaticContinuousAbility::DrawRule {
                                        rule: crate::characteristics::StaticDrawRule::EmptyDrawWins,
                                        ..
                                    }
                                )
                            })
                            .next()
                    {
                        // The first impossible draw is replaced. Later draws never occur.
                        journal.events.pop();
                        self.window = window;
                        if !self.player_cannot_win(&before_evaluated, player)? {
                            let _ = self.record_effect_win(
                                player,
                                source,
                                EventCause::Draw { player, origin },
                                None,
                                append,
                            )?;
                        }
                        return Ok(journal);
                    } else if matches!(journal.events.last(), Some(DrawEvent::EmptyLibrary { .. }))
                        && let Some((source, kind, count)) = before_evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield && p.controller == Some(player)
                            })
                            .find_map(|p| {
                                p.printed_text
                                    .continuous
                                    .as_deref()
                                    .into_iter()
                                    .chain(&p.printed_text.additional_battlefield_abilities)
                                    .find_map(|ab| {
                                        let active = p.abilities.continuous == Some(ab.id())
                                            || p.abilities
                                                .additional_battlefield_abilities
                                                .contains(&ab.id());
                                        if !active {
                                            return None;
                                        }
                                        if let crate::characteristics::StaticContinuousAbility::DrawRule {
                                            rule:
                                                crate::characteristics::StaticDrawRule::EmptyDrawPutCounters {
                                                    kind,
                                                    amount,
                                                },
                                            ..
                                        } = ab
                                        {
                                            Some((p.object, *kind, *amount))
                                        } else {
                                            None
                                        }
                                    })
                            })
                    {
                        journal.events.pop();
                        self.window = window;
                        if kind == CounterKind::PlusOne {
                            let added = PowerToughnessCounters {
                                plus_one: i64::from(count).into(),
                                minus_one: 0.into(),
                            };
                            let _ = self.characteristics.place_counters(source, &added);
                        } else if let Some(map) =
                            self.characteristics.named_permanent_counters_mut(kind)
                        {
                            let entry = map.entry(source).or_insert_with(|| 0.into());
                            *entry = entry.plus(&i64::from(count).into());
                        }
                        return Ok(journal);
                    }
                    if let Some(DrawEvent::EmptyLibrary { player, attempts }) =
                        journal.events.last()
                    {
                        self.failed_draws.insert(*player);
                        let view = context.view_with_evaluated(window.cards(), before_evaluated);
                        let triggers = std::mem::take(&mut self.triggers);
                        let (state, _, records) = triggers
                            .publish(
                                EventCause::Draw {
                                    player: *player,
                                    origin,
                                },
                                vec![RulesOccurrence::FailedDraw {
                                    player: *player,
                                    attempts: attempts.clone(),
                                }],
                                &view,
                                &view,
                            )?
                            .into_parts();
                        *self.triggers = state;
                        append.append(records);
                    }
                    self.window = window;
                    #[cfg(test)]
                    super::characteristic_observations::completed(self, player, origin, &journal);
                    return Ok(journal);
                }
            }
        }
    }
    pub(super) fn rules_snapshot(
        &self,
        turn: Option<&TurnScheduler>,
    ) -> Result<RulesSnapshot, EffectError> {
        Ok(RulesSnapshot {
            evaluated: self.evaluated_characteristics_shared()?,
            window: self.window.clone(),
            programs: self.programs.clone(),
            vocabulary: self.creature_vocabulary.clone(),
            name_rules: self.name_rules.clone(),
            characteristics: (*self.characteristics).clone(),
            marks: self.damage.clone(),
            mana: self.mana.clone(),
            entry_creature_types: self.entry_creature_type_choices.clone(),
            life: self.life.clone(),
            combat: self.combat.clone(),
            step: turn.map(|turn| turn.position().step).or(self.current_step),
            turn: turn.cloned(),
            previous_turn_casts: self.previous_turn_casts,
            emperor: self.emperor.clone(),
            range_of_influence: self.range_of_influence,
            teams: self.seat_teams.clone(),
            active_planes: self
                .planechase
                .as_ref()
                .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
                .unwrap_or_default(),
        })
    }
    fn rules_view_with_evaluated<'a>(
        &'a self,
        turn: Option<&'a TurnScheduler>,
        evaluated: Arc<EvaluatedCharacteristics>,
    ) -> RulesView<'a> {
        RulesView {
            name_rules: &self.name_rules,
            window: &self.window,
            cards: self.window.cards(),
            programs: &self.programs,
            characteristics: &self.characteristics,
            evaluated,
            marks: &self.damage,
            mana: &self.mana,
            life: &self.life,
            combat: self.combat.as_ref(),
            step: turn.map(|turn| turn.position().step).or(self.current_step),
            turn,
            previous_turn_casts: self.previous_turn_casts,
            emperor: self.emperor.as_ref(),
            range_of_influence: self.range_of_influence,
            active_planes: self
                .planechase
                .as_ref()
                .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
                .unwrap_or_default(),
            teams: &self.seat_teams,
        }
    }
    /// Actual operations alone call this seam. Scratch layer/probe changes never
    /// alter canonical membership or emit removal evidence.
    /// Commit the layer-2 result once per actual cut. Pure evaluation never
    /// changes epochs, taps, timestamps or the physical controller baseline.
    pub(super) fn synchronize_controllers(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<Vec<ControllerChange>, EffectError> {
        // CR 702.26d / 702.26f / 514.2: Also reconcile phased-out permanents whose temporary
        // Layer 2 control effect (e.g. Threaten) expired while phased out.
        let mut phased_updates = BTreeMap::new();
        for card in self.window.cards().physical_objects() {
            if card.zone() == ObjectZone::Battlefield
                && self.window.cards().phased_out_under(card.id()).is_some()
                && let Some(default_ctrl) = card.default_controller()
            {
                let target_ctrl = self
                    .characteristics
                    .resolved_controller_for_phased_out(card.id(), default_ctrl);
                if card.controller() != Some(target_ctrl) {
                    phased_updates.insert(card.id(), target_ctrl);
                }
            }
        }
        if !phased_updates.is_empty() {
            self.window = self
                .window
                .reconcile_phased_out_controllers(self.window.revision(), &phased_updates)?;
        }
        let desired = desired_controllers(self.window.cards(), evaluated)?;
        if desired.is_empty() {
            return Ok(vec![]);
        }
        let (window, changes) = self
            .window
            .reconcile_controllers(self.window.revision(), &desired)?;
        self.window = window;
        Ok(changes)
    }
    fn reconcile_characteristic_boundary(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
    ) -> Vec<Combatant> {
        let mut removed = Vec::new();
        let mut removed_on_bf = Vec::new();
        let mut cleared_attacked_permanents = Vec::new();
        if let Some(combat) = self.combat.as_mut() {
            let cards = self.window.cards();
            combat.reconcile(|participant, defender| {
                let defender_current = defender.is_none_or(|(id, defender_seat, perm_control)| {
                    cards.get(id).is_some_and(|card| {
                        card.zone() == ObjectZone::Battlefield
                            && perm_control.is_none_or(|(ctrl, epoch)| {
                                card.controller() == Some(ctrl)
                                    && card.control_epoch() == Some(epoch)
                            })
                            && evaluated.get(id).is_some_and(|view| {
                                if view.has_type(CardType::Battle) {
                                    self.characteristics.battle_protectors.get(&id)
                                        == Some(&defender_seat)
                                } else {
                                    view.has_type(CardType::Planeswalker)
                                        && view.controller == Some(defender_seat)
                                }
                            })
                    })
                });
                let on_battlefield = cards
                    .get(participant.object())
                    .is_some_and(|card| card.zone() == ObjectZone::Battlefield);
                // CR 506.4 & 310.7: A permanent that leaves the battlefield, changes controllers,
                // stops being a creature, or becomes a battle is removed from combat.
                let retained = cards.get(participant.object()).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && card.controller() == Some(participant.controller())
                        && card.control_epoch() == Some(participant.control_epoch())
                        && evaluated.get(card.id()).is_some_and(|view| {
                            view.is_creature() && !view.has_type(CardType::Battle)
                        })
                });
                if !retained {
                    removed.push(participant);
                    if on_battlefield {
                        removed_on_bf.push(participant.object());
                    }
                } else if !defender_current {
                    // CR 506.4c: When an attacked planeswalker or battle leaves the battlefield,
                    // stops being a planeswalker/battle, or changes controller/protector, the
                    // attacking creature remains attacking (and blockable) with no attacked
                    // recipient.
                    cleared_attacked_permanents.push(participant.object());
                }
                retained
            });
            for id in removed_on_bf {
                combat.mark_removed_from_combat(id);
            }
            for id in cleared_attacked_permanents {
                combat.mark_attacked_permanent_removed(id);
            }
        }
        removed
    }
    fn needs_departed_copy_source(&self, object: ObjectId) -> bool {
        if self
            .characteristics
            .permanents_controlled_at_loss
            .values()
            .any(|snaps| snaps.iter().any(|snap| snap.object == object))
        {
            return true;
        }
        let refers_to = |source: ObjectId,
                         causes: &crate::occurrence::TriggerCauseSet,
                         body: &ExecutableBody| {
            let has_create_copy = body.instructions.iter().any(|op| {
                matches!(
                    op,
                    Instruction::MutateObject(spec)
                        if matches!(
                            spec.op,
                            crate::toolbox::ObjectMutation::Myriad
                                | crate::toolbox::ObjectMutation::TokenAttach(
                                    crate::toolbox::TokenAttachOp::CreateCopy(_)
                                )
                        )
                )
            });
            (has_create_copy
                && (source == object
                    || causes.members().iter().any(|member| {
                        matches!(
                            &member.related,
                            crate::occurrence::TriggerRelated::ZoneChange { before, .. }
                                if before.object.id() == object
                        )
                    })))
                || (body.instructions.iter().any(|op| {
                    matches!(
                        op,
                        Instruction::DealDamage(spec)
                            if matches!(
                                spec.recipients,
                                crate::toolbox::DamageTargetQuery::FromGrantingPermanent
                            )
                    )
                }) && causes.members().iter().any(|member| {
                    matches!(&member.related, crate::occurrence::TriggerRelated::ZoneChange { after, .. }
                        | crate::occurrence::TriggerRelated::TokenCreated { after, .. } if after.object.id() == object)
                }))
        };
        self.triggers.waiting().values().any(|waiting| refers_to(waiting.source.object.id(), &waiting.causes, &waiting.body))
            || self.payloads.values().any(|payload| matches!(payload, StackPayload::Instructions(p)
                if p.bindings.trigger.as_ref().is_some_and(|b| refers_to(b.source.object.id(), &b.causes, &p.body))))
            || self.window.entries().iter().chain(self.window.resolving()).chain(self.window.checking_targets())
                .any(|entry| matches!(entry.kind(), StackKind::ActivatedAbility { source } if source.id() == object)
                    && self.payloads.get(&entry.id()).and_then(StackPayload::instructions).is_some_and(|body| body.iter().any(|op| matches!(
                        op,
                        Instruction::MutateObject(spec)
                            if matches!(
                                spec.op,
                                crate::toolbox::ObjectMutation::TokenAttach(
                                    crate::toolbox::TokenAttachOp::CreateCopy(_)
                                )
                            )
                    ))))
    }

    fn needs_departed_ability_source(&self, object: ObjectId) -> bool {
        if self
            .temporary_rules
            .iter()
            .any(|rule| rule.source_object == Some(object))
        {
            return true;
        }
        if self
            .triggers
            .waiting()
            .values()
            .any(|waiting| waiting.source.object.id() == object)
            || self.payloads.values().any(|payload| {
                matches!(
                    payload,
                    StackPayload::Instructions(p)
                        if p.bindings
                            .trigger
                            .as_ref()
                            .is_some_and(|b| b.source.object.id() == object)
                )
            })
        {
            return true;
        }
        self.window
            .entries()
            .iter()
            .chain(self.window.resolving())
            .chain(self.window.checking_targets())
            .any(|entry| {
                matches!(
                    entry.kind(),
                    StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source }
                        if source.id() == object
                )
            })
    }

    // Phased-out sources and departed sources both need their last known characteristics.
    fn apply_zone_change_stat_noting_replacements(
        &mut self,
        before: &RulesSnapshot,
        values: &[RulesOccurrence],
    ) -> Result<(), EffectError> {
        let mut watchers: Vec<(
            ObjectId,
            SeatId,
            crate::program::PublicZoneDestination,
            crate::program::ObjectFilter,
            crate::program::ObjectStatKind,
        )> = Vec::new();
        for perm in before.view().evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::EventReplacement {
                    event: crate::characteristics::ReplaceableEvent::ZoneChange { to, filter },
                    condition,
                    action:
                        crate::characteristics::StaticReplacementAction::NoteStatOnZoneChange { stat },
                    ..
                } = ab
                {
                    let cond_ok = condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            &before.view().evaluated,
                            cond,
                            Some(perm.object),
                            ctrl,
                            None,
                        )
                    });
                    if cond_ok {
                        watchers.push((perm.object, ctrl, *to, *filter, *stat));
                    }
                }
            }
        }
        if watchers.is_empty() {
            return Ok(());
        }
        let evaluated = self.evaluated_characteristics()?;
        for value in values {
            let RulesOccurrence::ZoneChange(change) = value else {
                continue;
            };
            // Tokens are not cards (CR 111.6).
            if change.after.object.card_id().is_none() {
                continue;
            }
            let after_id = change.after.object.id();
            let after_zone = change.after.object.zone();
            for &(watcher_id, watcher_ctrl, dest, filter, stat) in &watchers {
                let zone_ok = match dest {
                    crate::program::PublicZoneDestination::Exile => after_zone == ObjectZone::Exile,
                    crate::program::PublicZoneDestination::Graveyard => {
                        matches!(after_zone, ObjectZone::Graveyard(_))
                    }
                    crate::program::PublicZoneDestination::Battlefield => {
                        after_zone == ObjectZone::Battlefield
                    }
                    crate::program::PublicZoneDestination::Hand => {
                        matches!(after_zone, ObjectZone::Hand(_))
                    }
                    crate::program::PublicZoneDestination::Library => {
                        matches!(after_zone, ObjectZone::Library(_))
                    }
                    crate::program::PublicZoneDestination::Command => {
                        after_zone == ObjectZone::Command
                    }
                };
                if !zone_ok {
                    continue;
                }
                if filter != crate::program::ObjectFilter::any()
                    && !self.object_passes_filter(
                        after_id,
                        filter,
                        watcher_ctrl,
                        Some(watcher_id),
                        &evaluated,
                    )
                {
                    continue;
                }
                let Some(obj_chars) = evaluated.get(after_id) else {
                    continue;
                };
                let noted = match stat {
                    crate::program::ObjectStatKind::ManaValue => {
                        obj_chars.defined.mana_value.clone()
                    }
                    crate::program::ObjectStatKind::Power => obj_chars
                        .power_toughness
                        .as_ref()
                        .map_or_else(|| 0.into(), |pt| pt.derived.power.clone()),
                    crate::program::ObjectStatKind::Toughness => obj_chars
                        .power_toughness
                        .as_ref()
                        .map_or_else(|| 0.into(), |pt| pt.derived.toughness.clone()),
                    _ => continue,
                };
                let existing = self
                    .characteristics
                    .object_state_track_int(watcher_id, "noted_number_this_turn");
                let next_max = if noted > existing { noted } else { existing };
                self.characteristics.set_object_state_track_int(
                    watcher_id,
                    "noted_number_this_turn".to_owned(),
                    next_max.clone(),
                );
                self.state_tracks.set(
                    crate::toolbox::StateTrackKey::Object(
                        watcher_id,
                        "noted_number_this_turn".to_owned(),
                    ),
                    crate::toolbox::StateTrackValue::Int(next_max),
                );
            }
        }
        Ok(())
    }

    fn retain_source_appearance(
        &mut self,
        appearance: &SupportedAppearance,
        before: &RulesSnapshot,
    ) {
        let source_id = appearance.object.id();
        if let Some(departed) = &mut self.departed_saga_sources
            && let Some(source) = before.view().saga_source(source_id)
        {
            departed.insert(source_id, source);
        }
        let is_source_quest_require = |op: &Instruction| {
            matches!(
                op,
                Instruction::MutatePlayer(spec)
                    if matches!(
                        spec.op,
                        crate::toolbox::PlayerMutation::RequireCondition(
                            crate::program::InterveningCondition::SourceQuestCounters(_)
                        )
                    )
            )
        };
        if let Some(count) = before.characteristics.quest_counters.get(&source_id)
            && (self.triggers.waiting().values().any(|w| {
                w.source.object.id() == source_id
                    && w.body.instructions.iter().any(is_source_quest_require)
            }) || self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .chain(self.window.checking_targets())
                .any(|entry| {
                    matches!(entry.kind(), StackKind::TriggeredAbility { source } if source.id() == source_id)
                        && self
                            .stack_body(entry.id())
                            .is_some_and(|body| body.instructions.iter().any(is_source_quest_require))
                }))
        {
            self.departed_quest_counts.insert(source_id, count.clone());
        }
        for entry in self
            .window
            .entries()
            .iter()
            .chain(self.window.resolving())
            .chain(self.window.checking_targets())
        {
            if matches!(entry.kind(), StackKind::ActivatedAbility {source} | StackKind::TriggeredAbility {source} if source.id()==source_id)
                && let Some(StackPayload::Instructions(payload)) =
                    self.payloads.get_mut(&entry.id())
            {
                if payload.departed_source_counters.is_empty() {
                    payload.departed_source_counters =
                        before.characteristics.all_permanent_counters(source_id);
                }
                if payload.source_lki.is_none()
                    && let Some(lki) = before.view().evaluated.get(source_id)
                {
                    payload.source_lki = Some(Box::new(lki.clone()));
                }
            }
        }
        if self.needs_departed_copy_source(source_id)
            && let Some((definition, _)) = before
                .characteristics
                .copiable_definition(&appearance.object, &before.programs)
        {
            self.departed_copy_sources
                .insert(source_id, definition.clone());
            let overwritten_by_copy = appearance.object.zone() == ObjectZone::Battlefield
                && (before
                    .characteristics
                    .copied_definition(source_id)
                    .is_some()
                    || before.characteristics.entry_copies.contains_key(&source_id));
            if appearance.object.face_down().is_none()
                && !overwritten_by_copy
                && let Some(front) = appearance.object.front_program(&before.programs)
                && (front.transform_back.is_some() || front.nightbound_back.is_some())
            {
                self.departed_transforming_copy_sources
                    .insert(source_id, (front.clone(), appearance.object.transformed()));
            }
        }
        if self.needs_departed_ability_source(source_id) {
            self.departed_reflexive_sources
                .insert(source_id, appearance.clone());
        }
        let keywords: BTreeSet<_> = [
            KeywordAbility::Deathtouch,
            KeywordAbility::Lifelink,
            KeywordAbility::Infect,
            KeywordAbility::Wither,
        ]
        .into_iter()
        .filter(|key| appearance.keywords.contains(key))
        .collect();
        // If current and captured colors equal the immutable card/token baseline,
        // future abilities can recover the exact value without retaining another object.
        let source = appearance.object.id();
        let colors = &appearance.colors;
        let different_capture = self
            .triggers
            .waiting()
            .values()
            .any(|t| t.source.object.id() == source && t.source.colors != *colors)
            || self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .chain(self.window.checking_targets())
                .any(|entry| {
                    self.execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .is_some_and(|t| {
                            t.source.object.id() == source && t.source.colors != *colors
                        })
                });
        let refers_to_combatant = |causes: &crate::occurrence::TriggerCauseSet| {
            causes.members().iter().any(|member| {
                matches!(member.related, crate::occurrence::TriggerRelated::Combatant(id) if id == source)
                    || matches!(&member.related, crate::occurrence::TriggerRelated::AttackGroup { creatures, .. } if creatures.contains(&source))
                    || matches!(&member.related, crate::occurrence::TriggerRelated::ZoneChange { after, .. } | crate::occurrence::TriggerRelated::TokenCreated { after, .. } if after.object.id() == source)
            })
        };
        let held_as_combatant=self.triggers.waiting().values().any(|trigger|refers_to_combatant(&trigger.causes))
            || self.payloads.values().any(|payload|matches!(payload,StackPayload::Instructions(p) if
                p.bindings.trigger.as_ref().is_some_and(|trigger|refers_to_combatant(&trigger.causes))));
        let attached_equipment = before.view().evaluated.equipment_attached_to(source);
        let attached_auras_and_equipment = before
            .view()
            .evaluated
            .auras_and_equipment_attached_to(source);
        let granting_damage_source = self.payloads.values().any(|payload| {
            matches!(payload,
            StackPayload::Instructions(p) if p.granting_damage_source.as_ref().is_some_and(|grant|
                grant.id() == crate::damage::DamageSourceId::Object(source)))
        });
        if granting_damage_source
            || held_as_combatant
            || attached_auras_and_equipment.is_positive()
            || appearance.types.contains(&CardType::Creature)
            || !keywords.is_empty()
            || !appearance.creature_subtypes.is_empty()
            || *colors != self.printed_source_colors(&appearance.object)
            || different_capture
        {
            self.departed_damage_sources.insert(
                appearance.object.id(),
                crate::damage::DepartedDamageSource {
                    attached_equipment,
                    attached_auras_and_equipment,
                    power: appearance
                        .current_power_toughness
                        .as_ref()
                        .map(|pt| pt.power.clone()),
                    was_creature: appearance.types.contains(&CardType::Creature),
                    creature_subtypes: appearance.creature_subtypes.clone(),
                    card_types: appearance.types.clone(),
                    colors: appearance.colors.clone(),
                    object: appearance.object.clone(),
                    keywords,
                },
            );
        }
    }

    /// Call only on the enclosing transaction's owned tentative successor.
    /// Complete evaluation and combat reconciliation precede all after appearances
    /// and discovery. A propagated failure drops the entire tentative prefix.
    pub(super) fn emit_from(
        &mut self,
        cause: EventCause,
        before: &RulesSnapshot,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
        build: impl FnOnce(
            &RulesView<'_>,
            &RulesView<'_>,
            &[ControllerChange],
        ) -> Result<Vec<RulesOccurrence>, EffectError>,
    ) -> Result<(), EffectError> {
        let mut build = Some(build);
        self.emit_from_inner(
            cause,
            before,
            turn,
            append,
            &mut |before, current, controllers| {
                let Some(build) = build.take() else {
                    return Err(EffectError::InconsistentProgram);
                };
                build(before, current, controllers)
            },
        )
    }

    fn emit_from_inner(
        &mut self,
        cause: EventCause,
        before: &RulesSnapshot,
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
        build: &mut EmitFromBuild<'_>,
    ) -> Result<(), EffectError> {
        // Execute any mandatory entry-time life-payment replacements (e.g. Enduring Angel
        // triggered by paying 2 life for a shockland at 2 life) BEFORE evaluating the post-entry
        // board and publishing entry triggers, so intervening-if conditions observe the replaced
        // life total and transformed permanent (CR 603.4 / 603.10 / 614.6 / 614.12a / 616.1g).
        if !self.pending_entry_life_replacements.is_empty() {
            let entry_life_reps = std::mem::take(&mut self.pending_entry_life_replacements);
            let saved_reveals = std::mem::take(&mut self.pending_entry_reveals);
            let saved_exiles = std::mem::take(&mut self.pending_entry_exile_movements);
            let saved_life = std::mem::take(&mut self.pending_entry_life_changes);
            for (rep, event_amount) in entry_life_reps {
                self.execute_inline_replacement_body_with_amount(
                    &rep,
                    event_amount,
                    cause.clone(),
                    append,
                )?;
            }
            self.pending_entry_reveals = saved_reveals;
            self.pending_entry_exile_movements = saved_exiles;
            self.pending_entry_life_changes = saved_life;
        }
        // If a revealed cost card leaves hand, its characteristics immediately before
        // that move supply the resolving spell’s last known information.
        for payload in self.payloads.values_mut() {
            if let StackPayload::Instructions(payload) = payload
                && let Some(revealed) = &mut payload.revealed_cost_card
                && self.window.cards().get(revealed.object).is_none()
                && let Some(stats) = before
                    .evaluated
                    .get(revealed.object)
                    .and_then(|o| o.power_toughness.as_ref())
            {
                revealed.last_power = stats.derived.power.clone();
            }
        }
        for payload in self.payloads.values_mut() {
            if let StackPayload::Instructions(payload) = payload
                && let Some((object, power)) = &mut payload.exiled_cost_creature
                && self.window.cards().get(*object).is_none()
                && let Some(stats) = before
                    .evaluated
                    .get(*object)
                    .and_then(|card| card.power_toughness.as_ref())
            {
                *power = stats.derived.power.clone();
            }
        }
        self.independent_exile_links.retain(|_, objects| {
            objects.retain(|id| {
                self.window.cards().get(*id).is_some_and(|card| {
                    card.zone() == ObjectZone::Exile && card.card_id().is_some()
                })
            });
            !objects.is_empty()
        });
        self.granted_flashback.retain(|id| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|card| matches!(card.zone(), ObjectZone::Graveyard(_)))
        });
        self.granted_flashback_costs.retain(|id, _| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|card| matches!(card.zone(), ObjectZone::Graveyard(_)))
        });
        self.characteristics.foretold.retain(|id, _| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|o| o.zone() == ObjectZone::Exile)
        });
        self.characteristics
            .haunting_target
            .retain(|haunter, haunted| {
                self.window
                    .cards()
                    .get(*haunter)
                    .is_some_and(|o| o.zone() == ObjectZone::Exile)
                    && self
                        .window
                        .cards()
                        .get(*haunted)
                        .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
            });
        self.characteristics.granted_suspend.retain(|id| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|o| o.zone() == ObjectZone::Exile)
        });
        self.characteristics
            .foretold_granted_discount
            .retain(|id, _| {
                self.window
                    .cards()
                    .get(*id)
                    .is_some_and(|o| o.zone() == ObjectZone::Exile)
            });
        self.any_type_exile_cast.retain(|(id, _)| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|object| object.zone() == ObjectZone::Exile)
        });
        let mut consumed_groups: Vec<u64> = Vec::new();
        let mut consumed_objects: Vec<(ObjectId, SeatId)> = Vec::new();
        self.card_play_permissions.retain(|grant| {
            let still_in_zone = self
                .window
                .cards()
                .get(grant.object)
                .is_some_and(|object| grant.zone.allows(object.zone()));
            if !still_in_zone
                && let Some(gid) = grant.one_shot_group
                && !consumed_objects.contains(&(grant.object, grant.player))
            {
                consumed_objects.push((grant.object, grant.player));
                if !consumed_groups.contains(&gid) {
                    consumed_groups.push(gid);
                }
            }
            still_in_zone
        });
        if !consumed_groups.is_empty() {
            let mut evicted_free = Vec::new();
            self.card_play_permissions.retain(|grant| {
                let keep = grant
                    .one_shot_group
                    .is_none_or(|gid| !consumed_groups.contains(&gid));
                if !keep && grant.free && grant.zone == CardPlayZone::Exile {
                    evicted_free.push((grant.object, grant.player));
                }
                keep
            });
            for pair in evicted_free {
                let still_free = self.card_play_permissions.iter().any(|g| {
                    g.object == pair.0
                        && g.player == pair.1
                        && g.free
                        && g.zone == CardPlayZone::Exile
                });
                if !still_free {
                    self.free_exiled_cards.remove(&pair);
                }
            }
        }
        self.exile_play_until_next.retain(|_, (id, _)| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|object| object.zone() == ObjectZone::Exile)
        });
        self.face_down_exile.retain(|id, _| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|object| object.zone() == ObjectZone::Exile)
        });
        self.warped.retain(|id, _| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|object| object.zone() == ObjectZone::Exile)
        });
        self.plotted.retain(|id, _| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|o| o.zone() == ObjectZone::Exile)
        });
        self.characteristics.bestowed_spells.retain(|id| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|o| o.zone() == ObjectZone::Stack)
        });
        self.characteristics.kicker_counts.retain(|id, _| {
            self.characteristics.entered_objects_this_turn.contains(id)
                || self.window.cards().get(*id).is_some_and(|o| {
                    matches!(o.zone(), ObjectZone::Battlefield | ObjectZone::Stack)
                })
                || self.window.cards().phased_out_under(*id).is_some()
        });
        for old_obj in before.window.cards().physical_objects() {
            let old_id = old_obj.id();
            if old_obj.zone() == ObjectZone::Battlefield
                && self
                    .window
                    .cards()
                    .get(old_id)
                    .is_none_or(|o| o.zone() != ObjectZone::Battlefield)
                && self.window.cards().phased_out_under(old_id).is_none()
                && let Some(old_eval) = before.evaluated.objects.get(&old_id)
                && !old_eval
                    .printed_text
                    .continues_until_eot_if_leaves
                    .is_empty()
                && let Some(controller) = old_eval.controller
            {
                let original_ts = self
                    .characteristics
                    .object_timestamp(old_id)
                    .or_else(|| before.characteristics.object_timestamp(old_id));
                for ability in old_eval
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&old_eval.printed_text.additional_battlefield_abilities)
                {
                    let is_active = old_eval.abilities.continuous == Some(ability.id())
                        || old_eval
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id());
                    if is_active
                        && old_eval
                            .printed_text
                            .continues_until_eot_if_leaves
                            .contains(&ability.id())
                        && matches!(
                            ability,
                            crate::characteristics::StaticContinuousAbility::Battlefield { .. }
                        )
                    {
                        if let Some(ts) = original_ts {
                            self.characteristics.add_temporary_static_with_timestamp(
                                controller,
                                None,
                                ts,
                                crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                                ability.clone(),
                                None,
                            )?;
                        } else {
                            self.characteristics.add_temporary_static_locked(
                                controller,
                                None,
                                crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                                ability.clone(),
                                None,
                            )?;
                        }
                    }
                }
            }
            if self.window.cards().get(old_id).is_some() {
                continue;
            }
            let Some(card_id) = old_obj.card_id() else {
                continue;
            };
            let Some(new_obj) = self
                .window
                .cards()
                .physical_objects()
                .find(|o| o.card_id() == Some(card_id))
            else {
                continue;
            };
            let new_id = new_obj.id();
            if new_id != old_id
                && self.program_retains_counters_on_zone_change(new_id, new_obj.zone())
            {
                self.characteristics.migrate_counters(old_id, new_id);
            }
        }
        self.prune_non_battlefield_state();
        let old_clock = self.day_night();
        let mut evaluated = self.evaluated_characteristics_shared()?;
        let (clock, flipped) = self.reconcile_day_night(None, &evaluated)?;
        if !flipped.is_empty() {
            evaluated = self.evaluated_characteristics_shared()?;
        }
        let mut ended_control_effects = Vec::new();
        let mut control_exiles = Vec::new();
        loop {
            let expired = self
                .characteristics
                .expire_source_control(self.window.cards(), &evaluated);
            if !expired.is_empty() {
                ended_control_effects.extend(expired);
                evaluated = self.evaluated_characteristics_shared()?;
                continue;
            }
            if self.window.participants().len() == self.window.original_participants().len() {
                break;
            }
            // CR 800.4c: a surviving object cannot revert to a departed default controller.
            let exile = evaluated
                .objects
                .values()
                .filter(|object| {
                    object.zone == ObjectZone::Battlefield
                        && object.controller.is_some_and(|seat| {
                            !self.window.participants().contains(&seat)
                                && self
                                    .window
                                    .cards()
                                    .get(object.object)
                                    .and_then(GameObject::default_controller)
                                    == Some(seat)
                        })
                })
                .map(|object| (object.object, ObjectDestination::Exile))
                .collect::<Vec<_>>();
            if exile.is_empty() {
                break;
            }
            let (window, changes) = self.window.record_linked_return_moves(&exile)?;
            self.window = window;
            control_exiles.extend(changes);
            self.prune_non_battlefield_state();
            evaluated = self.evaluated_characteristics_shared()?;
        }
        let world_changes = self.characteristics.reconcile_world_tenures(&evaluated)?;
        let controllers = self.synchronize_controllers(&evaluated)?;
        // CR 611.2b: Permanently expire `WhileSourceControlled` / `WhileSourceOnBattlefield`
        // exile play permissions as soon as the source leaves the battlefield or changes control.
        self.card_play_permissions
            .retain(|grant| match grant.duration {
                CardPlayDuration::WhileSourceControlled {
                    source,
                    controller,
                    epoch,
                } => self.window.cards().get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && card.controller() == Some(controller)
                        && epoch.is_none_or(|e| card.control_epoch() == Some(e))
                }),
                CardPlayDuration::WhileSourceOnBattlefield(source) => self
                    .window
                    .cards()
                    .get(source)
                    .is_some_and(|card| card.zone() == ObjectZone::Battlefield),
                _ => true,
            });
        self.untap_locks.retain(|&(target, source, epoch)| {
            (self
                .window
                .cards()
                .get(target)
                .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                || self.window.cards().phased_out_under(target).is_some())
                && self.window.cards().get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield && card.control_epoch() == Some(epoch)
                })
        });
        let expired_haste = self
            .characteristics
            .expire_suspend_haste(self.window.cards());
        let broke_pair = self.reconcile_pairs(&evaluated, &controllers);
        let evaluated = if expired_haste || broke_pair {
            self.evaluated_characteristics_shared()?
        } else {
            evaluated
        };
        let removed = self.reconcile_characteristic_boundary(&evaluated);
        let blessing = self.update_city_blessing(&evaluated);
        let current = self.rules_view_with_evaluated(turn, evaluated.clone());
        let mut values = build(&before.view(), &current, &controllers)?;
        let mut lki_pt_updates: Vec<(ObjectId, crate::characteristics::PowerToughness)> =
            Vec::new();
        let mut land_effect_mana_bonuses: Vec<LandEffectManaBonus> = Vec::new();
        for occ in &values {
            match occ {
                RulesOccurrence::ZoneChange(change)
                    if change.before.object.zone() == ObjectZone::Battlefield =>
                {
                    if let Some(pt) = &change.before.current_power_toughness {
                        lki_pt_updates.push((change.before.object.id(), pt.clone()));
                    }
                }
                RulesOccurrence::ManaAddedByEffect {
                    entry: entry_id,
                    player,
                    produced,
                    ..
                } if !produced.is_empty() => {
                    // CR 605.1b / 605.4a: Triggered mana rules like Caged Sun ("Whenever a
                    // land's ability causes you to add one or more mana of the chosen color")
                    // also trigger when a land's non-mana ability (e.g. Branch of Vitu-Ghazi)
                    // resolves and adds mana.
                    let land_source = self
                        .window
                        .stack_entry_by_id(*entry_id)
                        .and_then(|e| match e.kind() {
                            crate::stack_window::StackKind::ActivatedAbility { source }
                            | crate::stack_window::StackKind::TriggeredAbility { source, .. } => {
                                Some(source.id())
                            }
                            _ => None,
                        })
                        .filter(|&src_id| {
                            evaluated
                                .get(src_id)
                                .or_else(|| before.evaluated.get(src_id))
                                .is_some_and(|o| o.has_type(crate::program::CardType::Land))
                        });
                    if land_source.is_some() {
                        for object in evaluated
                            .objects
                            .values()
                            .filter(|object| object.zone == ObjectZone::Battlefield)
                        {
                            let Some(mana_controller) = object.controller else {
                                continue;
                            };
                            for mana in &object.printed_text.mana {
                                if !object.abilities.mana.contains(&mana.id) {
                                    continue;
                                }
                                if let crate::mana::ManaOutput::Triggered(
                                    crate::mana::TriggeredManaRule::LandTappedChosenColor {
                                        controller_only,
                                    },
                                ) = &mana.output
                                    && (!*controller_only || mana_controller == *player)
                                    && let Some(chosen) =
                                        self.entry_color_choices.get(&object.object).copied()
                                    && produced.contains_key(&chosen)
                                {
                                    land_effect_mana_bonuses.push((
                                        object.object,
                                        mana.id,
                                        mana_controller,
                                        *player,
                                        BTreeMap::from([(chosen, 1.into())]),
                                    ));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for change in &control_exiles {
            values.push(zone_occurrence_at(
                &before.view(),
                &current,
                change,
                ZoneReason::PlayerDeparture,
                &controllers,
            )?);
        }
        let mut cast_spend_events = Vec::new();
        for occurrence in &values {
            if let Some(permanent) = occurrence.departing_permanent() {
                self.source_created_tokens.retain(|_, tokens| {
                    tokens.remove(&permanent.object.id());
                    !tokens.is_empty()
                });
            }
            if let RulesOccurrence::CastCompleted(cast) = occurrence {
                if self
                    .window
                    .entries()
                    .iter()
                    .any(|entry| entry.id() == cast.entry() && entry.cast_from_command)
                    && let Some(record) = cast
                        .spell()
                        .object
                        .card_id()
                        .and_then(|id| self.commanders.get_mut(&id))
                {
                    record.record_cast();
                    let seat_casts = self
                        .characteristics
                        .commander_casts_by_seat
                        .entry(cast.controller())
                        .or_insert_with(|| 0.into());
                    *seat_casts = seat_casts.plus(&1.into());
                }
                cast_spend_events.extend(self.mana_spend_effects(
                    cast.entry(),
                    cast.controller(),
                    &evaluated,
                )?);
            }
            if let RulesOccurrence::ZoneChange(change) = occurrence {
                if change.before.object.zone() == ObjectZone::Stack {
                    self.forget_departed_commander_mana(change.before.object.id());
                }
                // CR 123.3d: Stickers remain on an object moving between public zones
                // (battlefield, graveyard, stack, exile, command) and fall off when moving
                // to a hidden zone (hand, library).
                let is_public = |z: ObjectZone| {
                    matches!(
                        z,
                        ObjectZone::Battlefield
                            | ObjectZone::Graveyard(_)
                            | ObjectZone::Stack
                            | ObjectZone::Exile
                            | ObjectZone::Command
                    )
                };
                if is_public(change.before.object.zone()) && is_public(change.after.object.zone()) {
                    self.characteristics
                        .transfer_stickers(change.before.object.id(), change.after.object.id());
                    self.object_tags
                        .transfer_sticker_tags(change.before.object.id(), change.after.object.id());
                } else if !is_public(change.after.object.zone()) {
                    self.characteristics
                        .clear_stickers(change.before.object.id());
                }
            }
        }
        values.extend(cast_spend_events);
        values.extend(
            blessing
                .into_iter()
                .map(|player| RulesOccurrence::CityBlessingGained { player }),
        );
        for (&object, after) in &self.characteristics.lore {
            let old = before
                .characteristics
                .lore
                .get(&object)
                .cloned()
                .unwrap_or_else(|| 0.into());
            if old != *after {
                values.push(RulesOccurrence::LoreCountersChanged {
                    object,
                    before: old,
                    after: after.clone(),
                    exact_chapter_only: object >= self.turn_start_incarnation
                        && evaluated.get(object).is_some_and(|view| {
                            matches!(
                                view.abilities.entry_tap,
                                Some(crate::land::EntryTap::ReadAhead { .. })
                            )
                        }),
                });
            }
        }
        if !self.pending_entry_reveals.is_empty()
            || !self.pending_entry_exile_movements.is_empty()
            || !self.pending_entry_life_changes.is_empty()
        {
            let mut prefix = Vec::new();
            if !self.pending_entry_reveals.is_empty() {
                prefix.extend(
                    std::mem::take(&mut self.pending_entry_reveals)
                        .into_iter()
                        .map(|object| RulesOccurrence::HandCardRevealed { object }),
                );
            }
            if !self.pending_entry_exile_movements.is_empty() {
                let exile_movements = std::mem::take(&mut self.pending_entry_exile_movements);
                let before_view = before.view();
                let after_view = self.rules_view_with_evaluated(turn, evaluated.clone());
                for movement in exile_movements {
                    prefix.push(zone_occurrence_at(
                        &before_view,
                        &after_view,
                        &movement,
                        ZoneReason::ExiledByEffect,
                        &controllers,
                    )?);
                }
            }
            if !self.pending_entry_life_changes.is_empty() {
                prefix.extend(
                    std::mem::take(&mut self.pending_entry_life_changes)
                        .into_iter()
                        .map(RulesOccurrence::LifeChanged),
                );
            }
            prefix.append(&mut values);
            values = prefix;
        }
        if old_clock != clock || !flipped.is_empty() {
            values.extend(Self::day_change_occurrences(
                old_clock,
                clock,
                &flipped,
                &before.view(),
                &self.rules_view_with_evaluated(turn, evaluated.clone()),
            )?);
        }
        for value in &values {
            if let RulesOccurrence::CastCompleted(cast) = value {
                let count = self
                    .spells_cast_by_player
                    .entry(cast.controller())
                    .or_default();
                *count = (*count + 1).min(2);
                if let Some(stack_entry) = self
                    .window
                    .entries()
                    .iter()
                    .find(|e| e.id() == cast.entry())
                {
                    self.characteristics
                        .cast_summaries
                        .insert(cast.spell().object.id(), stack_entry.cast_summary().clone());
                    if stack_entry.paid_conditional_cost()
                        && self
                            .copiable_program(cast.spell().object.id())
                            .is_some_and(|prog| {
                                matches!(
                                    prog.conditional_cost,
                                    Some(
                                        crate::program::ConditionalCastCost::EndStep {
                                            kind: crate::program::EndStepCast::Warp,
                                            ..
                                        } | crate::program::ConditionalCastCost::EndStepExtra {
                                            kind: crate::program::EndStepCast::Warp,
                                            ..
                                        },
                                    )
                                )
                            })
                    {
                        self.characteristics.any_spell_warped_this_turn = true;
                    }
                }
            }
        }
        for event in &values {
            if let RulesOccurrence::ZoneChange(change) = event {
                let mut arrival_objs = vec![change.after.object.clone()];
                for &oid in change.after.object.other_arrival_ids() {
                    if let Some(obj) = self.window.cards().get(oid) {
                        arrival_objs.push(obj.clone());
                    }
                }
                for after in &arrival_objs {
                    if let Some(record) =
                        after.card_id().and_then(|id| self.commanders.get_mut(&id))
                    {
                        record.return_eligible =
                            matches!(after.zone(), ObjectZone::Exile | ObjectZone::Graveyard(_))
                                .then_some(after.id());
                    }
                }
            }
        }
        let reveals = values
            .iter()
            .filter_map(|value| {
                let RulesOccurrence::ZoneChange(change) = value else {
                    return None;
                };
                let object = &change.before.object;
                ((before.characteristics.foretold.contains_key(&object.id())
                    && change.reason == ZoneReason::CastAnnouncement)
                    || object.face_down().is_some()
                        && (object.zone() == ObjectZone::Battlefield
                            || (object.zone() == ObjectZone::Stack
                                && change.after.object.zone() != ObjectZone::Battlefield)))
                    .then(|| RulesOccurrence::FaceDownRevealed {
                        object: object.clone(),
                    })
            })
            .collect::<Vec<_>>();
        values.extend(reveals);
        let mut derived_keyword_actions = Vec::new();
        let exhaust_grew =
            self.characteristics.exhausted.len() > before.characteristics.exhausted.len();
        for value in &values {
            match value {
                RulesOccurrence::CastCompleted(cast) => {
                    if let Some(summary) = self
                        .characteristics
                        .cast_summaries
                        .get(&cast.spell().object.id())
                    {
                        if summary.evidence_collected {
                            derived_keyword_actions.push(RulesOccurrence::KeywordActionPerformed {
                                player: cast.controller(),
                                action: crate::program::PlayerTriggerAction::CollectedEvidence,
                            });
                        }
                        if summary.gift_promised {
                            derived_keyword_actions.push(RulesOccurrence::KeywordActionPerformed {
                                player: cast.controller(),
                                action: crate::program::PlayerTriggerAction::GaveGift,
                            });
                        }
                    }
                    if let Some(prog) = self.copiable_program(cast.spell().object.id())
                        && prog.extra_cast_costs.iter().any(|c| {
                            matches!(c, crate::activated::ExtraActivationCost::Waterbend { .. })
                        })
                    {
                        derived_keyword_actions.push(RulesOccurrence::KeywordActionPerformed {
                            player: cast.controller(),
                            action: crate::program::PlayerTriggerAction::Waterbended,
                        });
                    }
                }
                RulesOccurrence::ActivatedAbility {
                    entry,
                    source,
                    ability,
                } => {
                    let actor = self
                        .window
                        .entries()
                        .iter()
                        .chain(self.window.resolving())
                        .find(|item| item.id() == *entry)
                        .map(crate::stack_window::StackEntry::controller)
                        .unwrap_or_else(|| source.controller().unwrap_or_else(|| source.owner()));
                    let is_exhaust = exhaust_grew
                        || self.payloads.get(entry).is_some_and(
                            |p| matches!(p, StackPayload::Instructions(v) if v.is_exhaust_ability),
                        );
                    if is_exhaust {
                        derived_keyword_actions.push(RulesOccurrence::KeywordActionPerformed {
                            player: actor,
                            action: crate::program::PlayerTriggerAction::Exhausted,
                        });
                    }
                    if let Some(prog) = self.copiable_program(source.id())
                        && let Some(extras) = prog.activation_tables.extra_costs.get(ability)
                    {
                        if extras.iter().any(|c| {
                            matches!(c, crate::activated::ExtraActivationCost::Waterbend { .. })
                        }) {
                            derived_keyword_actions.push(RulesOccurrence::KeywordActionPerformed {
                                player: actor,
                                action: crate::program::PlayerTriggerAction::Waterbended,
                            });
                        }
                        if extras.iter().any(|c| {
                            matches!(c, crate::activated::ExtraActivationCost::CollectEvidence(_))
                        }) {
                            derived_keyword_actions.push(RulesOccurrence::KeywordActionPerformed {
                                player: actor,
                                action: crate::program::PlayerTriggerAction::CollectedEvidence,
                            });
                        }
                    }
                }
                RulesOccurrence::ManaAbility { controller, .. } if exhaust_grew => {
                    derived_keyword_actions.push(RulesOccurrence::KeywordActionPerformed {
                        player: *controller,
                        action: crate::program::PlayerTriggerAction::Exhausted,
                    });
                }
                _ => {}
            }
        }
        values.extend(derived_keyword_actions);
        let mut target_events = Vec::new();
        if let EventCause::CastAnnouncement { entry }
        | EventCause::ActivatedAbilityCompleted { entry, .. }
        | EventCause::TriggerTargetsBound { entry } = cause
        {
            target_events.extend(self.permanent_target_events(entry, &evaluated)?);
            let extra = self.extra_targeted_by_controller_events(entry, &evaluated, &target_events);
            target_events.extend(extra);
            if let Some(se) = self.window.entries().iter().find(|s| s.id() == entry)
                && !se.targets().targets().is_empty()
            {
                target_events.push(RulesOccurrence::TargetsChosen {
                    entry,
                    actor: se.controller(),
                    suppress_source_name: None,
                });
            }
        }
        for occurrence in &values {
            match occurrence {
                RulesOccurrence::AbilityCopied { entry, .. }
                | RulesOccurrence::CopyCreated { entry, .. } => {
                    target_events.extend(self.permanent_target_events(*entry, &evaluated)?);
                    let extra = self.extra_targeted_by_controller_events(
                        *entry,
                        &evaluated,
                        &target_events,
                    );
                    target_events.extend(extra);
                }
                RulesOccurrence::StackTargetsChanged {
                    entry,
                    actor,
                    before,
                    suppress_source_name,
                    ..
                } => {
                    target_events.push(RulesOccurrence::TargetsChosen {
                        entry: *entry,
                        actor: *actor,
                        suppress_source_name: suppress_source_name.clone(),
                    });
                    let previous: BTreeSet<_> = before.iter().map(|bound| bound.target).collect();
                    target_events.extend(
                        self.permanent_target_events(*entry, &evaluated)?
                            .into_iter()
                            .filter(|event| match event {
                                RulesOccurrence::PermanentTargeted { object, .. } => {
                                    !previous.contains(&TargetRef::Object(*object))
                                }
                                RulesOccurrence::PlayerTargeted { player, .. } => {
                                    !previous.contains(&TargetRef::Player(*player))
                                }
                                RulesOccurrence::StackEntryTargeted { target_entry, .. } => {
                                    !previous.contains(&TargetRef::Stack(*target_entry))
                                }
                                _ => false,
                            }),
                    );
                    let extra: Vec<_> = self
                        .extra_targeted_by_controller_events(*entry, &evaluated, &target_events)
                        .into_iter()
                        .filter(|event| {
                            matches!(
                                event,
                                RulesOccurrence::PermanentTargeted { object, .. }
                                    if !previous.contains(&TargetRef::Object(*object))
                            )
                        })
                        .collect();
                    target_events.extend(extra);
                }
                _ => {}
            }
        }
        values.extend(target_events);
        if !ended_control_effects.is_empty() {
            values.push(RulesOccurrence::SourceControlEffectsEnded {
                effects: ended_control_effects,
            });
        }
        values.extend(
            world_changes
                .into_iter()
                .map(RulesOccurrence::WorldTenureChanged),
        );
        values.extend(
            controllers
                .into_iter()
                .map(RulesOccurrence::ControllerChanged),
        );
        if !removed.is_empty() {
            values.push(RulesOccurrence::CombatantsRemoved {
                participants: removed,
            });
        }
        // A state trigger can trigger again as soon as its previous instance
        // leaves the stack. Freeze each relevant controller/subtype count once.
        use crate::program::{SpellTargetShape, StateThresholdKind, TriggerEvent};
        let mut subtype_counts = BTreeMap::new();
        for current in evaluated
            .objects
            .values()
            .filter(|object| object.zone == ObjectZone::Battlefield)
        {
            let object = current.object;
            let Some(controller) = current.controller else {
                continue;
            };
            let printed = current
                .printed_text
                .triggered
                .iter()
                .filter(|definition| current.abilities.triggered.contains(&definition.id))
                .map(|definition| (None, definition));
            let granted = current.granted_triggers.iter().flat_map(|(grant, defs)| {
                defs.iter()
                    .map(move |definition| (Some(*grant), definition))
            });
            for (grant, definition) in printed.chain(granted) {
                let candidate =
                    match &*definition.condition.event {
                        TriggerEvent::StateThreshold(StateThresholdKind::SourceCounters {
                            kind,
                            comparison,
                            amount,
                        }) if comparison.evaluate(
                            &self.counters_of_kind(object, *kind),
                            &i64::from(*amount).into(),
                        ) =>
                        {
                            RulesOccurrence::CounterThresholdMet {
                                object,
                                definition: definition.id,
                                grant,
                                kind: *kind,
                            }
                        }
                        TriggerEvent::StateThreshold(StateThresholdKind::ControlledSubtype {
                            subtype,
                            minimum,
                        }) => {
                            let count = subtype_counts
                                .entry((controller, *subtype))
                                .or_insert_with(|| {
                                    evaluated
                                        .objects
                                        .values()
                                        .filter(|object| {
                                            object.zone == ObjectZone::Battlefield
                                                && object.controller == Some(controller)
                                                && object
                                                    .current_creature_subtypes
                                                    .contains(subtype)
                                        })
                                        .count()
                                });
                            if *count < usize::from(*minimum) {
                                continue;
                            }
                            RulesOccurrence::SubtypeThresholdMet {
                                object,
                                definition: definition.id,
                                grant,
                            }
                        }
                        TriggerEvent::StateThreshold(StateThresholdKind::Eval(cond)) => {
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
                                source: object,
                                controller,
                                name_rules: &self.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(&self.mana),
                            };
                            if !crate::characteristics::eval_world_condition(&ctx, cond) {
                                continue;
                            }
                            RulesOccurrence::StateConditionMet {
                                object,
                                definition: definition.id,
                                grant,
                            }
                        }
                        TriggerEvent::StateThreshold(
                            StateThresholdKind::SharedStartingLetter { min_count, filter },
                        ) => {
                            let threshold = usize::from(*min_count);
                            let mut letter_counts = [0usize; 26];
                            let mut matched = false;
                            for candidate in evaluated.objects.values() {
                                if candidate.zone != ObjectZone::Battlefield {
                                    continue;
                                }
                                if !self.matches_object_filter(
                                    **filter,
                                    candidate,
                                    controller,
                                    Some(object),
                                    &BTreeSet::new(),
                                    &evaluated,
                                ) {
                                    continue;
                                }
                                let mut seen_for_object = 0u32;
                                for name in candidate.current_names.iter() {
                                    if let Some(b) = name
                                        .as_str()
                                        .bytes()
                                        .find(u8::is_ascii_alphabetic)
                                        .map(|c| c.to_ascii_lowercase())
                                    {
                                        let idx = usize::from(b - b'a');
                                        let bit = 1u32 << idx;
                                        if (seen_for_object & bit) == 0 {
                                            seen_for_object |= bit;
                                            letter_counts[idx] += 1;
                                            if letter_counts[idx] >= threshold {
                                                matched = true;
                                                break;
                                            }
                                        }
                                    }
                                }
                                if matched {
                                    break;
                                }
                            }
                            if !matched {
                                continue;
                            }
                            RulesOccurrence::StateConditionMet {
                                object,
                                definition: definition.id,
                                grant,
                            }
                        }
                        _ => continue,
                    };
                let pending = self.triggers.waiting().values().any(|waiting| {
                    waiting.source.object.id() == object
                        && waiting.definition == definition.id
                        && waiting.granting_effect == grant
                }) || self
                    .window
                    .entries()
                    .iter()
                    .chain(self.window.resolving())
                    .chain(self.window.checking_targets())
                    .filter_map(|entry| {
                        self.execution_bindings(entry.id())
                            .and_then(|bindings| bindings.trigger.as_ref())
                    })
                    .any(|bound| {
                        bound.source.object.id() == object
                            && bound.definition == definition.id
                            && bound.granting_effect == grant
                    });
                if !pending {
                    values.push(candidate);
                }
            }
        }
        if values.is_empty() {
            return Ok(());
        }
        if !self.adventured.is_empty() {
            for event in &values {
                if let RulesOccurrence::ZoneChange(change) = event
                    && change.before.object.zone() == ObjectZone::Exile
                {
                    self.adventured
                        .retain(|(id, _)| *id != change.before.object.id());
                }
            }
        }
        if !self.linked_search_results.is_empty()
            || !self.characteristics.imprinted_cards.is_empty()
        {
            for event in &values {
                if let RulesOccurrence::ZoneChange(change) = event
                    && change.before.object.zone() == ObjectZone::Stack
                    && let Some(linked) = self
                        .linked_search_results
                        .remove(&change.before.object.id())
                    && change.after.object.zone() == ObjectZone::Battlefield
                    && change.reason == ZoneReason::PermanentResolution
                {
                    self.linked_search_results
                        .insert(change.after.object.id(), linked);
                }
            }
            let departed: BTreeSet<_> = values
                .iter()
                .filter_map(|value| match value {
                    RulesOccurrence::ZoneChange(change)
                        if change.before.object.zone() == ObjectZone::Exile =>
                    {
                        Some(change.before.object.id())
                    }
                    _ => None,
                })
                .collect();
            if !departed.is_empty() {
                self.linked_search_results.retain(|_, results| {
                    results.retain(|id| !departed.contains(id));
                    !results.is_empty()
                });
                self.characteristics.imprinted_cards.retain(|_, cards| {
                    cards.retain(|id| !departed.contains(id));
                    !cards.is_empty()
                });
            }
        }
        // CR 608.2h / 707.10b: Capture LKI `copy_source` for cast spells that may be copied by a
        // cast-triggered ability (either targeting-only-source like Zada/Ink-Treader, or any
        // untargeted triggering-spell copy trigger like Tomb of Horrors Adventurer / Thousand-Year
        // Storm) so the copy still succeeds if the original spell leaves the stack first.
        let body_copies_triggering_spell = |body: &ExecutableBody| -> bool {
            fn walk(ins: &[Instruction]) -> bool {
                ins.iter().any(|op| match op {
                    Instruction::StackOp(spec) => matches!(
                        (&spec.target, &spec.op),
                        (
                            crate::toolbox::StackTargetSelector::CopyTarget(
                                crate::program::StackCopyTarget::TriggeringSpell
                            ),
                            crate::toolbox::StackOpKind::Copy { .. }
                        )
                    ),
                    Instruction::EmitReflexiveTrigger { body }
                    | Instruction::ForEachPlayerQuery { body, .. } => walk(&body.instructions),
                    _ => false,
                })
            }
            walk(&body.instructions)
        };
        let has_triggering_spell_copier = evaluated.objects.values().any(|view| {
            view.zone == ObjectZone::Battlefield
                && (view.printed_text.triggered.iter().any(|trigger| {
                    view.abilities.triggered.contains(&trigger.id)
                        && matches!(&*trigger.condition.event, TriggerEvent::SpellCast { .. })
                        && body_copies_triggering_spell(&trigger.body)
                }) || view.granted_triggers.values().flatten().any(|trigger| {
                    matches!(&*trigger.condition.event, TriggerEvent::SpellCast { .. })
                        && body_copies_triggering_spell(&trigger.body)
                }))
        });
        for event in &mut values {
            let RulesOccurrence::CastCompleted(cast) = event else {
                continue;
            };
            if cast.copy_source.is_some() {
                continue;
            }
            if has_triggering_spell_copier
                && let Ok(src) = self.capture_copy_source(cast.entry(), 0.into())
            {
                cast.copy_source = Some(Box::new(src));
                continue;
            }
            if !crate::program::SpellFilter::instant_or_sorcery()
                .matches_spell_appearance(cast.spell())
            {
                continue;
            }
            let Some(entry) = self
                .window
                .entries()
                .iter()
                .find(|entry| entry.id() == cast.entry())
            else {
                continue;
            };
            let targets = entry.targets().targets();
            let Some(TargetRef::Object(id)) = targets.first().map(|bound| bound.choice().target)
            else {
                continue;
            };
            let is_targeting_only_source = |trigger: &crate::program::TriggeredAbility| {
                matches!(&*trigger.condition.event,
                    TriggerEvent::SpellCast {
                        caster: crate::program::TriggerPlayerScope::Relation(crate::program::PlayerRelation::Controller),
                        filter,
                        self_cast: false,
                        include_copy: false,
                        min_mana_value: None,
                    } if filter.target_shape == SpellTargetShape::TargetingOnlySource
                )
            };
            if targets
                .iter()
                .all(|bound| bound.choice().target == TargetRef::Object(id))
                && evaluated.get(id).is_some_and(|view| {
                    view.zone == ObjectZone::Battlefield
                        && view.controller == Some(cast.controller())
                        && (view.printed_text.triggered.iter().any(|trigger| {
                            view.abilities.triggered.contains(&trigger.id)
                                && is_targeting_only_source(trigger)
                        }) || view
                            .granted_triggers
                            .values()
                            .flatten()
                            .any(is_targeting_only_source))
                })
            {
                cast.copy_source =
                    Some(Box::new(self.capture_copy_source(cast.entry(), 0.into())?));
            }
        }
        if let Some(history) = &mut self.spell_cast_positions {
            for event in &values {
                if let RulesOccurrence::CastCompleted(cast) = event {
                    history.count = history
                        .count
                        .checked_add(1)
                        .ok_or(EffectError::InconsistentProgram)?;
                    history.positions.insert(cast.entry(), history.count);
                }
            }
        }
        for event in &mut values {
            if let RulesOccurrence::CastCompleted(cast) = event {
                if let Some(ordinals) = self.spell_ordinals.as_mut() {
                    let count = ordinals
                        .entry(cast.controller())
                        .or_insert_with(|| 0.into());
                    *count = count.plus(&1.into());
                    cast.ordinal_this_turn = Some(count.clone());
                }
                let traits: Vec<crate::program::ManaSourceTrait> = self
                    .window
                    .entries()
                    .iter()
                    .find(|e| e.id() == cast.entry())
                    .map(|e| {
                        e.cast_summary
                            .mana_by_source_trait
                            .iter()
                            .filter(|(_, amt)| amt.is_positive())
                            .map(|(t, _)| *t)
                            .collect()
                    })
                    .unwrap_or_default();
                for trait_kind in traits {
                    let ord = self
                        .characteristics
                        .spells_cast_with_mana_trait_this_turn
                        .entry((cast.controller(), trait_kind))
                        .or_insert(0);
                    *ord = ord.saturating_add(1);
                    cast.mana_trait_ordinals_this_turn.insert(trait_kind, *ord);
                }
            }
        }
        let cause_actor = match &cause {
            EventCause::TurnFaceUp { actor, .. } => Some(*actor),
            EventCause::Instruction { entry, .. }
            | EventCause::CounterSpell { entry, .. }
            | EventCause::ActivatedAbilityCost { entry, .. } => self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .find(|item| item.id() == *entry)
                .map(crate::stack_window::StackEntry::controller),
            _ => None,
        };
        let cause_source_object = match &cause {
            EventCause::Instruction { entry, .. } => self
                .window
                .entries()
                .iter()
                .chain(self.window.resolving())
                .find(|item| item.id() == *entry)
                .and_then(|item| match item.kind() {
                    crate::stack_window::StackKind::ActivatedAbility { source }
                    | crate::stack_window::StackKind::TriggeredAbility { source } => {
                        Some(source.id())
                    }
                    _ => None,
                }),
            _ => None,
        };
        let departing_link_sources = values
            .iter()
            .filter_map(RulesOccurrence::departing_permanent)
            .map(|previous| previous.object.id())
            .collect::<Vec<_>>();
        let mut batch_creature_damage: BTreeMap<ObjectId, RulesInteger> = BTreeMap::new();
        let mut batch_pw_damage: BTreeMap<ObjectId, RulesInteger> = BTreeMap::new();
        let mut batch_battle_damage: BTreeMap<ObjectId, RulesInteger> = BTreeMap::new();
        let mut crime_entries_counted: BTreeSet<(SeatId, StackEntryId)> = BTreeSet::new();
        let is_crime_cause = matches!(
            cause,
            EventCause::CastAnnouncement { .. }
                | EventCause::ActivatedAbilityCompleted { .. }
                | EventCause::TriggerTargetsBound { .. }
        );
        for value in &values {
            if let Some(permanent) = value.departing_permanent()
                && let Some(defenders) = self.departed_attack_defenders.as_mut()
                && let Some(attacker) = before
                    .combat
                    .as_ref()
                    .and_then(|combat| combat.attacker(permanent.object.id()))
            {
                defenders.insert(
                    permanent.object.id(),
                    (attacker.defender(), attacker.defending_planeswalker()),
                );
            }
            match value {
                RulesOccurrence::ZoneChange(change) => {
                    if change.before.object.zone() == ObjectZone::Stack
                        && change.reason == crate::occurrence::ZoneReason::Countered
                        && let Some(ctrl) = change.before.object.controller()
                        && cause_actor.is_some_and(|actor| actor != ctrl)
                    {
                        let mut types = crate::program::CardTypeMask::EMPTY;
                        for &kind in &change.before.types {
                            types = types.with(kind);
                        }
                        let mut colors = crate::program::ColorMask::EMPTY;
                        for &color in &change.before.colors {
                            colors = colors.with(color);
                        }
                        let mut supertypes = crate::program::SupertypeMask::EMPTY;
                        for &sup in &change.before.current_supertypes {
                            supertypes = supertypes
                                .union(crate::program::SupertypeMask::from_supertype(sup));
                        }
                        self.characteristics
                            .spells_countered_by_opponent_records_this_turn
                            .entry(ctrl)
                            .or_default()
                            .push(crate::characteristics::ZoneMoveTurnRecord {
                                owner: change.before.object.owner(),
                                previous_controller: Some(ctrl),
                                from_battlefield: false,
                                is_token: change.before.object.is_token(),
                                from_zone: Some(crate::program::SourceZoneKind::Stack),
                                types,
                                colors,
                                supertypes,
                                subtypes: change.before.creature_subtypes.clone(),
                                artifact_subtypes: change.before.artifact_subtypes.clone(),
                            });
                    }
                    if matches!(change.before.object.zone(), ObjectZone::Library(_))
                        && change.after.object.zone() != ObjectZone::Stack
                        && let Some(deferred) = self.deferred_mana_cast.as_mut()
                    {
                        deferred.library_moved_non_stack = true;
                    }
                    if matches!(change.after.object.zone(), ObjectZone::Graveyard(_)) {
                        self.characteristics
                            .put_into_gy_this_turn
                            .insert(change.after.object.id());
                        if matches!(change.before.object.zone(), ObjectZone::Library(_)) {
                            self.characteristics
                                .put_into_gy_from_library_this_turn
                                .insert(change.after.object.id());
                        }
                    }
                    if change.before.object.zone() == ObjectZone::Battlefield
                        && matches!(change.after.object.zone(), ObjectZone::Graveyard(_))
                    {
                        let before_id = change.before.object.id();
                        let after_id = change.after.object.id();
                        self.characteristics.died_this_turn.insert(after_id);
                        if let Some(pairs) = &mut self.characteristics.creature_damage_pairs {
                            let dealers: Vec<ObjectId> = pairs
                                .iter()
                                .filter_map(|&(dealer, recip)| {
                                    (recip == before_id).then_some(dealer)
                                })
                                .collect();
                            for dealer in dealers {
                                pairs.insert((dealer, after_id));
                            }
                        }
                    }
                    if change.before.object.zone() == ObjectZone::Battlefield
                        && change.before.is_creature()
                        && matches!(change.after.object.zone(), ObjectZone::Graveyard(_))
                    {
                        self.creatures_died_this_turn =
                            self.creatures_died_this_turn.plus(&1.into());
                        self.characteristics.creatures_died_this_turn_count = self
                            .characteristics
                            .creatures_died_this_turn_count
                            .saturating_add(1);
                        if let Some(ctrl) = change.before.object.controller() {
                            let count = self
                                .characteristics
                                .controlled_creatures_died_this_turn
                                .entry(ctrl)
                                .or_insert(0);
                            *count = count.saturating_add(1);
                        }
                    }
                    if change.before.object.zone() == ObjectZone::Battlefield
                        && matches!(
                            change.reason,
                            crate::occurrence::ZoneReason::Sacrifice { .. }
                                | crate::occurrence::ZoneReason::SacrificeCost
                        )
                        && matches!(cause, EventCause::ActivatedAbilityCost { .. })
                    {
                        self.state_tracks.add_int(
                            crate::toolbox::StateTrackKey::Global(
                                "last_activated_ability_permanents_sacrificed".to_owned(),
                            ),
                            &1.into(),
                        );
                    }
                    if change.after.object.zone() == ObjectZone::Battlefield
                        && change.before.object.zone() != ObjectZone::Battlefield
                    {
                        if let Some(src) = cause_source_object {
                            self.characteristics
                                .linked_put_onto_battlefield
                                .entry(src)
                                .or_default()
                                .push(change.after.object.id());
                        }
                        self.characteristics
                            .entered_objects_this_turn
                            .insert(change.after.object.id());
                        self.characteristics
                            .came_under_control_this_turn
                            .insert(change.after.object.id());
                        if change
                            .after
                            .battlefield_total_counters
                            .as_ref()
                            .is_some_and(RulesInteger::is_positive)
                        {
                            self.characteristics
                                .counters_put_on_objects_this_turn
                                .insert(change.after.object.id());
                        }
                        if matches!(change.before.object.zone(), ObjectZone::Graveyard(_)) {
                            self.characteristics
                                .entered_from_graveyard
                                .insert(change.after.object.id());
                        }
                        let origin_zone = match change.before.object.zone() {
                            ObjectZone::Hand(_) => Some(crate::program::SourceZoneFilter::Hand),
                            ObjectZone::Graveyard(owner) => {
                                if Some(owner) == change.after.object.controller() {
                                    Some(crate::program::SourceZoneFilter::Graveyard)
                                } else if change.after.object.controller().is_some_and(|ctrl| {
                                    self.characteristics.is_opponent_of(
                                        self.window.participants(),
                                        ctrl,
                                        owner,
                                    )
                                }) {
                                    Some(crate::program::SourceZoneFilter::OpponentGraveyard)
                                } else {
                                    None
                                }
                            }
                            ObjectZone::Exile => {
                                if Some(change.before.object.owner())
                                    == change.after.object.controller()
                                {
                                    Some(crate::program::SourceZoneFilter::Exile)
                                } else if change.after.object.controller().is_some_and(|ctrl| {
                                    self.characteristics.is_opponent_of(
                                        self.window.participants(),
                                        ctrl,
                                        change.before.object.owner(),
                                    )
                                }) {
                                    Some(crate::program::SourceZoneFilter::OpponentExile)
                                } else {
                                    None
                                }
                            }
                            ObjectZone::Library(_) => {
                                Some(crate::program::SourceZoneFilter::YourLibrary)
                            }
                            _ => None,
                        };
                        if let Some(zone_filter) = origin_zone {
                            self.characteristics
                                .entered_from_zone
                                .insert(change.after.object.id(), zone_filter);
                        }
                        if change.before.object.zone() == ObjectZone::Stack
                            && let Some(snap) = self
                                .characteristics
                                .blurry_cast_glasses_seats
                                .remove(&change.before.object.id())
                        {
                            self.characteristics
                                .blurry_cast_glasses_seats
                                .insert(change.after.object.id(), snap);
                        }
                        if change.before.object.zone() == ObjectZone::Stack
                            && let Some((caster, from_hand)) = change.before.cast_origin
                        {
                            if change.after.object.controller() == Some(caster) {
                                self.characteristics
                                    .cast_by_controller_objects
                                    .insert(change.after.object.id());
                            }
                            if from_hand {
                                self.characteristics
                                    .cast_from_hand_objects
                                    .insert(change.after.object.id());
                                self.characteristics.played_from_zone.insert(
                                    change.after.object.id(),
                                    crate::program::SourceZoneFilter::Hand,
                                );
                            } else if let Some(summary) = self
                                .characteristics
                                .cast_summaries
                                .get(&change.after.object.id())
                            {
                                let origin = if summary.cast_from_graveyard {
                                    if Some(change.after.object.owner())
                                        == change.after.object.controller()
                                    {
                                        Some(crate::program::SourceZoneFilter::Graveyard)
                                    } else if change.after.object.controller().is_some_and(|ctrl| {
                                        self.characteristics.is_opponent_of(
                                            self.window.participants(),
                                            ctrl,
                                            change.after.object.owner(),
                                        )
                                    }) {
                                        Some(crate::program::SourceZoneFilter::OpponentGraveyard)
                                    } else {
                                        None
                                    }
                                } else if summary.cast_from_exile {
                                    if Some(change.after.object.owner())
                                        == change.after.object.controller()
                                    {
                                        Some(crate::program::SourceZoneFilter::Exile)
                                    } else if change.after.object.controller().is_some_and(|ctrl| {
                                        self.characteristics.is_opponent_of(
                                            self.window.participants(),
                                            ctrl,
                                            change.after.object.owner(),
                                        )
                                    }) {
                                        Some(crate::program::SourceZoneFilter::OpponentExile)
                                    } else {
                                        Some(crate::program::SourceZoneFilter::Exile)
                                    }
                                } else {
                                    None
                                };
                                if let Some(zone_filter) = origin {
                                    self.characteristics
                                        .played_from_zone
                                        .insert(change.after.object.id(), zone_filter);
                                }
                            }
                        }
                        if let Some(ctrl) = change.after.object.controller() {
                            let entered = self
                                .characteristics
                                .permanents_entered_this_turn
                                .entry(ctrl)
                                .or_insert(0);
                            *entered = entered.saturating_add(1);
                            if change.after.object.card_id().is_some() {
                                self.characteristics
                                    .nontoken_permanents_entered_this_turn
                                    .insert(ctrl);
                            }
                            let by_type = self
                                .characteristics
                                .entered_types_this_turn
                                .entry(ctrl)
                                .or_default();
                            for &kind in &change.after.types {
                                let entry = by_type.entry(kind).or_insert(0);
                                *entry = entry.saturating_add(1);
                            }
                            if change.after.is_creature() {
                                let count = self
                                    .characteristics
                                    .creatures_entered_this_turn
                                    .entry(ctrl)
                                    .or_insert(0);
                                *count = count.saturating_add(1);
                            }
                            if change.after.types.contains(&CardType::Land) {
                                let count = self
                                    .characteristics
                                    .lands_entered_this_turn
                                    .entry(ctrl)
                                    .or_insert(0);
                                *count = count.saturating_add(1);
                            }
                            if change.after.object.face_down().is_some() {
                                self.characteristics
                                    .players_entered_face_down_this_turn
                                    .insert(ctrl);
                            }
                            let is_scary = change.after.types.contains(&CardType::Enchantment)
                                || (change.after.object.face_down().is_some()
                                    && change.after.is_creature())
                                || change.after.creature_subtypes.iter().any(|&st| {
                                    self.creature_vocabulary.label(st).is_some_and(|l| {
                                        l.eq_ignore_ascii_case("Horror")
                                            || l.eq_ignore_ascii_case("Nightmare")
                                    })
                                });
                            if is_scary {
                                for &seat in self.window.participants() {
                                    if !crate::variants::are_teammates(&self.seat_teams, ctrl, seat)
                                    {
                                        self.characteristics
                                            .players_afraid_of_this_turn
                                            .insert((seat, ctrl));
                                    }
                                }
                            }
                            if change.reason == crate::occurrence::ZoneReason::LandPlay {
                                let count = self
                                    .characteristics
                                    .lands_played_this_turn
                                    .entry(ctrl)
                                    .or_insert(0);
                                *count = count.saturating_add(1);
                                if change.before.object.zone() == ObjectZone::Exile {
                                    self.characteristics
                                        .played_from_exile_this_turn
                                        .insert(ctrl);
                                }
                            }
                        }
                    }
                    if change.before.object.zone() == ObjectZone::Battlefield
                        && change.after.object.zone() != ObjectZone::Battlefield
                        && let Some(ctrl) = change.before.object.controller()
                    {
                        let count = self
                            .characteristics
                            .permanents_left_battlefield_this_turn
                            .entry(ctrl)
                            .or_insert(0);
                        *count = count.saturating_add(1);
                        if !change.before.types.contains(&CardType::Land) {
                            let nonland = self
                                .characteristics
                                .nonland_permanents_left_battlefield_this_turn
                                .entry(ctrl)
                                .or_insert(0);
                            *nonland = nonland.saturating_add(1);
                        }
                        if change.before.is_creature() {
                            let left_creatures = self
                                .characteristics
                                .creatures_left_bf_this_turn
                                .entry(ctrl)
                                .or_insert(0);
                            *left_creatures = left_creatures.saturating_add(1);
                        }
                        if matches!(change.after.object.zone(), ObjectZone::Hand(_)) {
                            let bounced = self
                                .characteristics
                                .returned_to_hand_from_bf_this_turn
                                .entry(ctrl)
                                .or_insert(0);
                            *bounced = bounced.saturating_add(1);
                        }
                        if change.reason == crate::occurrence::ZoneReason::Destroyed
                            && let Some(actor) = cause_actor
                        {
                            let destroyed = self
                                .characteristics
                                .destroyed_by_controller_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *destroyed = destroyed.saturating_add(1);
                        }
                    }
                    if let ObjectZone::Graveyard(owner) = change.before.object.zone()
                        && change.after.object.zone() != ObjectZone::Graveyard(owner)
                        && change.before.object.card_id().is_some()
                    {
                        let count = self
                            .characteristics
                            .cards_left_graveyard_this_turn
                            .entry(owner)
                            .or_insert(0);
                        *count = count.saturating_add(1);
                        self.characteristics
                            .cards_left_graveyard_records_this_turn
                            .push(appearance_to_zone_move_record(change, &change.before));
                    }
                    match change.reason {
                        crate::occurrence::ZoneReason::Discard { player }
                        | crate::occurrence::ZoneReason::CycleDiscard { player }
                        | crate::occurrence::ZoneReason::TransmuteDiscard { player } => {
                            let count = self
                                .characteristics
                                .cards_discarded_this_turn
                                .entry(player)
                                .or_insert(0);
                            *count = count.saturating_add(1);
                            if matches!(
                                change.reason,
                                crate::occurrence::ZoneReason::CycleDiscard { .. }
                            ) {
                                let cycled = self
                                    .characteristics
                                    .cards_cycled_this_turn
                                    .entry(player)
                                    .or_insert(0);
                                *cycled = cycled.saturating_add(1);
                            }
                        }
                        crate::occurrence::ZoneReason::Sacrifice { player } => {
                            let count = self
                                .characteristics
                                .permanents_sacrificed_this_turn
                                .entry(player)
                                .or_insert(0);
                            *count = count.saturating_add(1);
                            self.characteristics
                                .sacrificed_this_turn
                                .entry(player)
                                .or_default()
                                .push(appearance_to_zone_move_record(change, &change.before));
                        }
                        crate::occurrence::ZoneReason::SacrificeCost => {
                            if let Some(ctrl) = change.before.object.controller() {
                                let count = self
                                    .characteristics
                                    .permanents_sacrificed_this_turn
                                    .entry(ctrl)
                                    .or_insert(0);
                                *count = count.saturating_add(1);
                                self.characteristics
                                    .sacrificed_this_turn
                                    .entry(ctrl)
                                    .or_default()
                                    .push(appearance_to_zone_move_record(change, &change.before));
                            }
                        }
                        crate::occurrence::ZoneReason::StateBased(reasons)
                            if reasons.contains(
                                crate::occurrence::StateBasedMoveReason::CompletedSaga,
                            ) =>
                        {
                            if let Some(ctrl) = change.before.object.controller() {
                                self.characteristics
                                    .sacrificed_this_turn
                                    .entry(ctrl)
                                    .or_default()
                                    .push(appearance_to_zone_move_record(change, &change.before));
                            }
                        }
                        crate::occurrence::ZoneReason::Mill { .. } => {
                            self.characteristics
                                .milled_this_turn
                                .insert(change.after.object.id());
                        }
                        crate::occurrence::ZoneReason::Surveil { .. } => {
                            self.characteristics
                                .surveilled_this_turn
                                .insert(change.after.object.id());
                        }
                        _ => {}
                    }
                    if change.after.object.zone() == ObjectZone::Exile
                        && change.before.object.zone() != ObjectZone::Exile
                    {
                        if change.after.object.card_id().is_some() {
                            self.characteristics.cards_exiled_this_turn = self
                                .characteristics
                                .cards_exiled_this_turn
                                .saturating_add(1);
                        }
                        if change.before.is_creature()
                            && change.before.object.zone() == ObjectZone::Battlefield
                        {
                            let victim = change
                                .before
                                .object
                                .controller()
                                .unwrap_or_else(|| change.before.object.owner());
                            let opponents: Vec<SeatId> = self
                                .window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&seat| {
                                    seat != victim
                                        && !crate::variants::are_teammates(
                                            &self.seat_teams,
                                            seat,
                                            victim,
                                        )
                                })
                                .collect();
                            for seat in opponents {
                                let count = self
                                    .characteristics
                                    .opponents_creatures_exiled_this_turn
                                    .entry(seat)
                                    .or_insert(0);
                                *count = count.saturating_add(1);
                            }
                        }
                    }
                    for extra in &change.additional_arrivals {
                        if extra.object.zone() == ObjectZone::Exile
                            && extra.object.card_id().is_some()
                        {
                            self.characteristics.cards_exiled_this_turn = self
                                .characteristics
                                .cards_exiled_this_turn
                                .saturating_add(1);
                        }
                    }
                    if let ObjectZone::Graveyard(owner) = change.after.object.zone()
                        && change.before.object.zone() != ObjectZone::Graveyard(owner)
                    {
                        if change.after.object.card_id().is_some() {
                            let count = self
                                .characteristics
                                .cards_entered_graveyard_this_turn
                                .entry(owner)
                                .or_insert(0);
                            *count = count.saturating_add(1);
                        }
                        let from_battlefield =
                            change.before.object.zone() == ObjectZone::Battlefield;
                        if from_battlefield || change.after.object.card_id().is_some() {
                            let app = if from_battlefield {
                                &change.before
                            } else {
                                &change.after
                            };
                            self.characteristics
                                .cards_put_into_graveyard_this_turn
                                .push(appearance_to_zone_move_record(change, app));
                        }
                    }
                    for extra in &change.additional_arrivals {
                        if matches!(extra.object.zone(), ObjectZone::Graveyard(_))
                            && extra.object.card_id().is_some()
                        {
                            self.characteristics
                                .cards_put_into_graveyard_this_turn
                                .push(appearance_to_zone_move_record(change, extra));
                        }
                    }
                    if let ObjectZone::Graveyard(owner) = change.after.object.zone()
                        && change.before.object.card_id().is_some()
                        && change.before.types.iter().any(|t| {
                            matches!(
                                t,
                                CardType::Artifact
                                    | CardType::Battle
                                    | CardType::Creature
                                    | CardType::Enchantment
                                    | CardType::Land
                                    | CardType::Planeswalker
                            )
                        })
                    {
                        self.characteristics.descended_this_turn.insert(owner);
                    }
                }
                RulesOccurrence::LifeChanged(change) => match change.kind {
                    crate::life::LifeChangeKind::Loss => {
                        let lost = self
                            .characteristics
                            .life_lost_this_turn
                            .entry(change.player)
                            .or_insert_with(|| 0.into());
                        *lost = lost.plus(&change.amount);
                    }
                    crate::life::LifeChangeKind::Gain => {
                        let gained = self
                            .characteristics
                            .life_gained_this_turn
                            .entry(change.player)
                            .or_insert_with(|| 0.into());
                        *gained = gained.plus(&change.amount);
                    }
                },
                RulesOccurrence::CastCompleted(cast) => {
                    let ctrl = cast.controller();
                    for &seat in self.window.participants() {
                        self.characteristics
                            .spells_cast_since_last_turn_ended
                            .entry(seat)
                            .or_default()
                            .insert(ctrl);
                    }
                    let count = self
                        .characteristics
                        .spells_cast_this_turn
                        .entry(ctrl)
                        .or_insert(0);
                    *count = count.saturating_add(1);
                    let game_count = self
                        .characteristics
                        .spells_cast_by_player_this_game
                        .entry(ctrl)
                        .or_insert(0);
                    *game_count = game_count.saturating_add(1);
                    for name in cast.spell().current_names.iter() {
                        let name_count = self
                            .characteristics
                            .spells_cast_names_this_game
                            .entry((ctrl, name.as_str().to_string()))
                            .or_insert(0);
                        *name_count = name_count.saturating_add(1);
                    }
                    let by_type = self
                        .characteristics
                        .cast_spell_types_this_turn
                        .entry(ctrl)
                        .or_default();
                    let mut type_mask = crate::program::CardTypeMask::EMPTY;
                    for &kind in &cast.spell().types {
                        type_mask = type_mask.with(kind);
                        let entry = by_type.entry(kind).or_insert(0);
                        *entry = entry.saturating_add(1);
                    }
                    self.characteristics.expire_on_spell_cast(type_mask);
                    let mut color_mask = crate::program::ColorMask::EMPTY;
                    for &color in &cast.spell().colors {
                        color_mask = color_mask.with(color);
                    }
                    let mut supertype_mask = crate::program::SupertypeMask::EMPTY;
                    for &sup in &cast.spell().current_supertypes {
                        supertype_mask = supertype_mask
                            .union(crate::program::SupertypeMask::from_supertype(sup));
                    }
                    let from_hand = cast
                        .spell()
                        .cast_origin
                        .is_some_and(|(_, from_hand)| from_hand);
                    let summary = self
                        .characteristics
                        .cast_summaries
                        .get(&cast.spell().object.id());
                    let from_graveyard = summary.is_some_and(|s| s.cast_from_graveyard);
                    let from_exile = summary.is_some_and(|s| s.cast_from_exile);
                    if from_exile {
                        self.characteristics
                            .played_from_exile_this_turn
                            .insert(ctrl);
                    }
                    let cast_seq = self.characteristics.next_cast_seq_this_turn;
                    self.characteristics.next_cast_seq_this_turn = cast_seq.saturating_add(1);
                    self.characteristics
                        .cast_spells_this_turn
                        .entry(ctrl)
                        .or_default()
                        .push(crate::characteristics::CastSpellTurnRecord {
                            object: cast.spell().object.id(),
                            cast_seq,
                            card: cast.spell().object.card_id(),
                            name: cast
                                .spell()
                                .current_names
                                .iter()
                                .next()
                                .and_then(|n| crate::program::ExactNameKey::from_name(n.as_str())),
                            types: type_mask,
                            colors: color_mask,
                            supertypes: supertype_mask,
                            subtypes: cast.spell().creature_subtypes.clone(),
                            from_hand,
                            from_graveyard,
                            from_exile,
                        });
                    if !cast.spell().is_creature() {
                        let noncreature = self
                            .characteristics
                            .noncreature_spells_cast_this_turn
                            .entry(ctrl)
                            .or_insert(0);
                        *noncreature = noncreature.saturating_add(1);
                    }
                    if from_hand {
                        let from_hand_count = self
                            .characteristics
                            .spells_cast_from_hand_this_turn
                            .entry(ctrl)
                            .or_insert(0);
                        *from_hand_count = from_hand_count.saturating_add(1);
                    }
                    let mv = cast
                        .mana_value()
                        .to_usize()
                        .map_or(0u32, |n| u32::try_from(n).unwrap_or(u32::MAX));
                    let total_mv = self
                        .characteristics
                        .other_spells_mv_this_turn
                        .entry(ctrl)
                        .or_insert(0);
                    *total_mv = total_mv.saturating_add(mv);
                    self.characteristics.most_recent_spell_colors = cast.spell().colors.clone();
                    if !cast.spell().kicker_choices.is_empty() {
                        self.characteristics.kicker_counts.insert(
                            cast.spell().object.id(),
                            cast.spell().kicker_choices.clone(),
                        );
                    }
                }
                RulesOccurrence::ActivatedAbility { entry, source, .. } => {
                    if source.zone() == ObjectZone::Battlefield {
                        self.characteristics.activated_this_turn.insert(source.id());
                    }
                    if matches!(source.zone(), ObjectZone::Graveyard(_)) {
                        let actor = self
                            .window
                            .entries()
                            .iter()
                            .chain(self.window.resolving())
                            .find(|item| item.id() == *entry)
                            .map(crate::stack_window::StackEntry::controller)
                            .unwrap_or_else(|| source.owner());
                        self.characteristics
                            .activated_graveyard_ability_this_turn
                            .insert(actor);
                    }
                }
                RulesOccurrence::AttackersDeclared { selected, .. } => {
                    if selected.len() == 1
                        && let Some(sole) = selected.first()
                        && let Some(ctrl) = before
                            .evaluated
                            .get(sole.attacker)
                            .and_then(|v| v.controller)
                    {
                        self.characteristics
                            .attacked_alone_this_turn
                            .insert(sole.attacker, ctrl);
                    }
                    for attack in selected {
                        self.characteristics
                            .attacked_objects_this_turn
                            .insert(attack.attacker);
                        if let Some(def_id) = attack.defending_planeswalker
                            && before
                                .evaluated
                                .get(def_id)
                                .is_some_and(|v| v.current_types.contains(&CardType::Battle))
                        {
                            self.characteristics
                                .attacked_battle_this_turn
                                .insert(attack.attacker);
                        }
                        if let Some(view) = before.evaluated.get(attack.attacker)
                            && let Some(ctrl) = view.controller
                        {
                            if self.characteristics.goaded_objects.contains(&attack.attacker)
                                || view.blocking_restrictions.iter().any(|r| {
                                    matches!(
                                        r,
                                        crate::characteristics::BlockingRestriction::MustAttackEachCombatIfAble
                                    )
                                })
                            {
                                self.characteristics
                                    .forced_attackers_this_turn
                                    .insert(attack.attacker);
                            }
                            self.characteristics.attacked_this_turn_players.insert(ctrl);
                            if attack.defending_planeswalker.is_none() {
                                self.characteristics
                                    .record_attacked_player(ctrl, attack.defender);
                                self.characteristics.record_attacked_by_object_this_turn(
                                    attack.defender,
                                    attack.attacker,
                                );
                                self.characteristics
                                    .players_attacked_this_step
                                    .insert(attack.defender);
                                self.characteristics
                                    .current_combat_attacked_player_by_object
                                    .insert(attack.attacker, attack.defender);
                                let is_scary_attacker = view.has_type(CardType::Enchantment)
                                    || (view.is_creature()
                                        && self
                                            .window
                                            .cards()
                                            .get(attack.attacker)
                                            .is_some_and(|o| o.face_down().is_some()))
                                    || view.current_creature_subtypes.iter().any(|&st| {
                                        self.creature_vocabulary.label(st).is_some_and(|l| {
                                            l.eq_ignore_ascii_case("Horror")
                                                || l.eq_ignore_ascii_case("Nightmare")
                                        })
                                    });
                                if is_scary_attacker
                                    && !crate::variants::are_teammates(
                                        &self.seat_teams,
                                        ctrl,
                                        attack.defender,
                                    )
                                {
                                    self.characteristics
                                        .players_afraid_of_this_turn
                                        .insert((attack.defender, ctrl));
                                }
                            } else {
                                self.characteristics
                                    .record_attacked_planeswalker_controller(ctrl, attack.defender);
                            }
                            self.characteristics
                                .attacking_creatures_this_turn
                                .entry(ctrl)
                                .or_default()
                                .insert(attack.attacker);
                            let mut types = crate::program::CardTypeMask::EMPTY;
                            for &kind in &view.current_types {
                                types = types.with(kind);
                            }
                            let mut colors = crate::program::ColorMask::EMPTY;
                            for &color in &view.current_colors {
                                colors = colors.with(color);
                            }
                            let mut supertypes = crate::program::SupertypeMask::EMPTY;
                            for &sup in &view.current_supertypes {
                                supertypes = supertypes
                                    .union(crate::program::SupertypeMask::from_supertype(sup));
                            }
                            self.characteristics
                                .attacked_records_this_turn
                                .entry(ctrl)
                                .or_default()
                                .push(crate::characteristics::ZoneMoveTurnRecord {
                                    owner: view.owner,
                                    previous_controller: Some(ctrl),
                                    from_battlefield: true,
                                    is_token: self
                                        .window
                                        .cards()
                                        .get(attack.attacker)
                                        .is_some_and(|o| o.is_token()),
                                    from_zone: Some(crate::program::SourceZoneKind::Battlefield),
                                    types,
                                    colors,
                                    supertypes,
                                    subtypes: view.current_creature_subtypes.clone(),
                                    artifact_subtypes: view.current_artifact_subtypes.clone(),
                                });
                        }
                    }
                }
                RulesOccurrence::BlockersDeclared { selected, .. } => {
                    for pair in selected {
                        self.characteristics
                            .blocked_objects_this_turn
                            .insert(pair.blocker);
                        self.characteristics
                            .record_blocked_by_this_turn(pair.blocker, pair.attacker);
                        let blocker_obj = before.evaluated.get(pair.blocker);
                        let attacker_obj = before.evaluated.get(pair.attacker);
                        let supertypes_of = |o: Option<
                            &crate::characteristics::ObjectCharacteristics,
                        >| {
                            let mut mask = crate::program::SupertypeMask::EMPTY;
                            if let Some(obj) = o {
                                for &sup in &obj.current_supertypes {
                                    mask = mask
                                        .union(crate::program::SupertypeMask::from_supertype(sup));
                                }
                            }
                            mask
                        };
                        self.characteristics.turn_block_records.push(
                            crate::characteristics::TurnBlockRecord {
                                blocker: pair.blocker,
                                attacker: pair.attacker,
                                attacker_controller: attacker_obj.and_then(|o| o.controller),
                                blocker_supertypes: supertypes_of(blocker_obj),
                                blocker_subtypes: blocker_obj
                                    .map(|o| o.current_creature_subtypes.clone())
                                    .unwrap_or_default(),
                                attacker_supertypes: supertypes_of(attacker_obj),
                                attacker_subtypes: attacker_obj
                                    .map(|o| o.current_creature_subtypes.clone())
                                    .unwrap_or_default(),
                            },
                        );
                    }
                }
                RulesOccurrence::CardDrawOrdinal { .. } => {}
                RulesOccurrence::PermanentTargeted {
                    object,
                    entry,
                    controller,
                    ..
                } => {
                    if is_crime_cause
                        && before.evaluated.get(*object).is_some_and(|o| {
                            let victim = o.controller.unwrap_or(o.owner);
                            matches!(
                                o.zone,
                                ObjectZone::Battlefield
                                    | ObjectZone::Stack
                                    | ObjectZone::Graveyard(_)
                            ) && victim != *controller
                                && !crate::variants::are_teammates(
                                    &self.seat_teams,
                                    *controller,
                                    victim,
                                )
                        })
                        && crime_entries_counted.insert((*controller, *entry))
                    {
                        self.characteristics
                            .committed_crime_this_turn
                            .insert(*controller);
                        *self
                            .characteristics
                            .crimes_committed_this_turn
                            .entry(*controller)
                            .or_insert(0) += 1;
                    }
                }
                RulesOccurrence::PlayerTargeted {
                    player,
                    entry,
                    controller,
                    ..
                } => {
                    if is_crime_cause
                        && *player != *controller
                        && !crate::variants::are_teammates(&self.seat_teams, *controller, *player)
                        && crime_entries_counted.insert((*controller, *entry))
                    {
                        self.characteristics
                            .committed_crime_this_turn
                            .insert(*controller);
                        *self
                            .characteristics
                            .crimes_committed_this_turn
                            .entry(*controller)
                            .or_insert(0) += 1;
                    }
                }
                RulesOccurrence::StackEntryTargeted {
                    target_controller,
                    entry,
                    controller,
                    ..
                } => {
                    if is_crime_cause
                        && *target_controller != *controller
                        && !crate::variants::are_teammates(
                            &self.seat_teams,
                            *controller,
                            *target_controller,
                        )
                        && crime_entries_counted.insert((*controller, *entry))
                    {
                        self.characteristics
                            .committed_crime_this_turn
                            .insert(*controller);
                        *self
                            .characteristics
                            .crimes_committed_this_turn
                            .entry(*controller)
                            .or_insert(0) += 1;
                    }
                }
                RulesOccurrence::TokenCreated { creator, after } => {
                    self.token_creators_this_turn.insert(*creator);
                    let tok_count = self
                        .characteristics
                        .tokens_created_this_turn
                        .entry(*creator)
                        .or_insert(0);
                    *tok_count = tok_count.saturating_add(1);
                    {
                        let mut types = crate::program::CardTypeMask::EMPTY;
                        for &kind in &after.types {
                            types = types.with(kind);
                        }
                        let mut colors = crate::program::ColorMask::EMPTY;
                        for &color in &after.colors {
                            colors = colors.with(color);
                        }
                        let mut supertypes = crate::program::SupertypeMask::EMPTY;
                        for &sup in &after.current_supertypes {
                            supertypes = supertypes
                                .union(crate::program::SupertypeMask::from_supertype(sup));
                        }
                        self.characteristics
                            .tokens_created_records_this_turn
                            .entry(*creator)
                            .or_default()
                            .push(crate::characteristics::ZoneMoveTurnRecord {
                                owner: after.object.owner(),
                                previous_controller: after.object.controller(),
                                from_battlefield: false,
                                is_token: after.object.is_token(),
                                from_zone: None,
                                types,
                                colors,
                                supertypes,
                                subtypes: after.creature_subtypes.clone(),
                                artifact_subtypes: after.artifact_subtypes.clone(),
                            });
                    }
                    self.characteristics
                        .entered_objects_this_turn
                        .insert(after.object.id());
                    if let Some(ctrl) = after.object.controller() {
                        let entered = self
                            .characteristics
                            .permanents_entered_this_turn
                            .entry(ctrl)
                            .or_insert(0);
                        *entered = entered.saturating_add(1);
                        let by_type = self
                            .characteristics
                            .entered_types_this_turn
                            .entry(ctrl)
                            .or_default();
                        for &kind in &after.types {
                            let entry = by_type.entry(kind).or_insert(0);
                            *entry = entry.saturating_add(1);
                        }
                        if after.is_creature() {
                            let count = self
                                .characteristics
                                .creatures_entered_this_turn
                                .entry(ctrl)
                                .or_insert(0);
                            *count = count.saturating_add(1);
                        }
                        if after.types.contains(&CardType::Land) {
                            let count = self
                                .characteristics
                                .lands_entered_this_turn
                                .entry(ctrl)
                                .or_insert(0);
                            *count = count.saturating_add(1);
                        }
                        let is_scary = after.types.contains(&CardType::Enchantment)
                            || (after.object.face_down().is_some() && after.is_creature())
                            || after.creature_subtypes.iter().any(|&st| {
                                self.creature_vocabulary.label(st).is_some_and(|l| {
                                    l.eq_ignore_ascii_case("Horror")
                                        || l.eq_ignore_ascii_case("Nightmare")
                                })
                            });
                        if is_scary {
                            for &seat in self.window.participants() {
                                if !crate::variants::are_teammates(&self.seat_teams, ctrl, seat) {
                                    self.characteristics
                                        .players_afraid_of_this_turn
                                        .insert((seat, ctrl));
                                }
                            }
                        }
                    }
                    self.characteristics
                        .came_under_control_this_turn
                        .insert(after.object.id());
                    if after
                        .battlefield_total_counters
                        .as_ref()
                        .is_some_and(RulesInteger::is_positive)
                    {
                        self.characteristics
                            .counters_put_on_objects_this_turn
                            .insert(after.object.id());
                    }
                    if after.is_creature()
                        && let Some(total) = &after.battlefield_total_counters
                        && total.is_positive()
                    {
                        let amount = total
                            .to_usize()
                            .map_or(0u16, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        if amount > 0 {
                            let seat = after.object.controller().unwrap_or(*creator);
                            let count = self
                                .characteristics
                                .counters_placed_on_creatures_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *count = count.saturating_add(amount);
                        }
                    }
                }
                RulesOccurrence::AttractionVisited { player, .. } => {
                    let count = self
                        .characteristics
                        .attractions_visited_this_turn
                        .entry(*player)
                        .or_insert(0);
                    *count = count.saturating_add(1);
                }
                RulesOccurrence::DieRolled { player, .. }
                | RulesOccurrence::PlanarDieRolled { player, .. }
                | RulesOccurrence::KeywordActionPerformed {
                    player,
                    action: crate::program::PlayerTriggerAction::RolledDie { .. },
                } => {
                    if let RulesOccurrence::DieRolled { result, .. } = value {
                        self.characteristics.expire_on_die_roll(*result);
                    }
                    let count = self
                        .characteristics
                        .dice_rolled_this_turn
                        .entry(*player)
                        .or_insert(0);
                    *count = count.saturating_add(1);
                }
                RulesOccurrence::StatusChange { change, .. } => {
                    if change.before.zone() == ObjectZone::Battlefield
                        && change.after.zone() == ObjectZone::Battlefield
                        && change.before.id() == change.after.id()
                        && change.before.tapped() == Some(false)
                        && change.after.tapped() == Some(true)
                        && let Some(seat) = change.after.controller()
                    {
                        self.characteristics.tapped_permanent_this_turn.insert(seat);
                        let is_land = self.copiable_program(change.after.id()).is_some_and(|p| {
                            p.card_types.contains(&crate::program::CardType::Land)
                        });
                        if !is_land {
                            self.characteristics.tapped_nonland_this_turn.insert(seat);
                        }
                    }
                }
                RulesOccurrence::HandCardRevealed { object }
                | RulesOccurrence::LibraryCardRevealed { object }
                | RulesOccurrence::FaceDownRevealed { object } => {
                    let seat = object.controller().unwrap_or(object.owner());
                    let count = self
                        .characteristics
                        .cards_revealed_this_turn
                        .entry(seat)
                        .or_insert(0);
                    *count = count.saturating_add(1);
                }
                RulesOccurrence::MiracleRevealed { object } => {
                    let seat = object.object.controller().unwrap_or(object.object.owner());
                    let count = self
                        .characteristics
                        .cards_revealed_this_turn
                        .entry(seat)
                        .or_insert(0);
                    *count = count.saturating_add(1);
                }
                RulesOccurrence::PlanarEvent {
                    event:
                        crate::program::PlanarTriggerEvent::PlaneswalkToSelf
                        | crate::program::PlanarTriggerEvent::EncounterPhenomenon,
                    plane,
                    player,
                } => {
                    self.characteristics
                        .planeswalked_to_this_turn
                        .insert((*player, *plane));
                }
                RulesOccurrence::PlanarEvent {
                    event: crate::program::PlanarTriggerEvent::PlaneswalkAwayFromSelf,
                    plane,
                    ..
                } => {
                    // CR 704.6e / 901.14: Effects lasting "until a player planeswalks away from a
                    // plane" (e.g. Chaotic Aether) expire only when departing a non-phenomenon plane.
                    let is_phenomenon = self.planechase.as_ref().is_some_and(|pc| {
                        pc.planar_deck()
                            .iter()
                            .chain(pc.active_planes().iter())
                            .any(|p| p.object_id == *plane && p.is_phenomenon)
                    });
                    if !is_phenomenon {
                        let _ = self.expire_on_planeswalk();
                    }
                }
                RulesOccurrence::KeywordActionPerformed { player, action } => {
                    if matches!(action, crate::program::PlayerTriggerAction::SearchedLibrary) {
                        self.characteristics.record_searched_library(*player);
                    }
                    let bend_bit = match action {
                        crate::program::PlayerTriggerAction::Waterbended => 1u8 << 0,
                        crate::program::PlayerTriggerAction::Earthbent => 1u8 << 1,
                        crate::program::PlayerTriggerAction::Firebended => 1u8 << 2,
                        crate::program::PlayerTriggerAction::Airbended => 1u8 << 3,
                        _ => 0,
                    };
                    if bend_bit != 0 {
                        *self
                            .characteristics
                            .elemental_bends_this_turn
                            .entry(*player)
                            .or_insert(0) |= bend_bit;
                    }
                }
                RulesOccurrence::CountersPlaced {
                    object,
                    before_appearance,
                    after_appearance,
                    added,
                    ..
                } => {
                    let placer = if before_appearance.object.zone() != ObjectZone::Battlefield {
                        after_appearance.object.controller()
                    } else {
                        cause_actor.or_else(|| after_appearance.object.controller())
                    };
                    if added.plus_one.is_positive() {
                        let amount = added
                            .plus_one
                            .to_usize()
                            .map_or(u16::MAX, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        self.characteristics.record_counters_put_on_object(
                            *object,
                            CounterKind::PlusOne,
                            amount,
                            placer,
                        );
                    }
                    if added.minus_one.is_positive() {
                        let amount = added
                            .minus_one
                            .to_usize()
                            .map_or(u16::MAX, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        self.characteristics.record_counters_put_on_object(
                            *object,
                            CounterKind::MinusOne,
                            amount,
                            placer,
                        );
                    }
                    if after_appearance.is_creature() {
                        let placed = added.plus_one.plus(&added.minus_one);
                        let amount = if placed.is_positive() {
                            placed
                                .to_usize()
                                .map_or(u16::MAX, |n| u16::try_from(n).unwrap_or(u16::MAX))
                        } else {
                            0
                        };
                        if amount > 0
                            && let Some(seat) = placer
                        {
                            let count = self
                                .characteristics
                                .counters_placed_on_creatures_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *count = count.saturating_add(amount);
                        }
                    }
                }
                RulesOccurrence::PermanentCounterChanged {
                    object,
                    kind,
                    before: old_cnt,
                    after: new_cnt,
                    ..
                } => {
                    if new_cnt > old_cnt {
                        let delta = new_cnt.minus(old_cnt);
                        let amount = delta
                            .to_usize()
                            .map_or(u16::MAX, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        let placer = cause_actor
                            .or_else(|| evaluated.get(*object).and_then(|o| o.controller));
                        self.characteristics
                            .record_counters_put_on_object(*object, *kind, amount, placer);
                    }
                    if new_cnt < old_cnt
                        && let Some(ctrl) = before
                            .evaluated
                            .get(*object)
                            .and_then(|o| o.controller)
                            .or_else(|| evaluated.get(*object).and_then(|o| o.controller))
                    {
                        let delta = old_cnt.minus(new_cnt);
                        let amount = delta
                            .to_usize()
                            .map_or(0u16, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        if amount > 0 {
                            let entry = self
                                .characteristics
                                .counters_removed_by_controller_this_turn
                                .entry((*object, ctrl, *kind))
                                .or_insert(0);
                            *entry = entry.saturating_add(amount);
                        }
                    }
                    if new_cnt > old_cnt
                        && let Some(perm) = evaluated
                            .get(*object)
                            .filter(|o| o.zone == ObjectZone::Battlefield && o.is_creature())
                    {
                        let delta = new_cnt.minus(old_cnt);
                        let amount = delta
                            .to_usize()
                            .map_or(0u16, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        if amount > 0
                            && let Some(seat) = cause_actor.or(perm.controller)
                        {
                            let count = self
                                .characteristics
                                .counters_placed_on_creatures_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *count = count.saturating_add(amount);
                        }
                    }
                }
                RulesOccurrence::ChargeCountersChanged {
                    object,
                    before: old_cnt,
                    after: new_cnt,
                }
                | RulesOccurrence::LoyaltyCountersChanged {
                    object,
                    before: old_cnt,
                    after: new_cnt,
                }
                | RulesOccurrence::SuspectCountersChanged {
                    object,
                    before: old_cnt,
                    after: new_cnt,
                }
                | RulesOccurrence::StorageCountersChanged {
                    object,
                    before: old_cnt,
                    after: new_cnt,
                }
                | RulesOccurrence::LoreCountersChanged {
                    object,
                    before: old_cnt,
                    after: new_cnt,
                    ..
                }
                | RulesOccurrence::AgeCounterPlaced {
                    object,
                    before: old_cnt,
                    after: new_cnt,
                } => {
                    if new_cnt > old_cnt {
                        let delta = new_cnt.minus(old_cnt);
                        let amount = delta
                            .to_usize()
                            .map_or(u16::MAX, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        let kind = match value {
                            RulesOccurrence::ChargeCountersChanged { .. } => CounterKind::Charge,
                            RulesOccurrence::LoyaltyCountersChanged { .. } => CounterKind::Loyalty,
                            RulesOccurrence::SuspectCountersChanged { .. } => CounterKind::Suspect,
                            RulesOccurrence::StorageCountersChanged { .. } => CounterKind::Storage,
                            RulesOccurrence::LoreCountersChanged { .. } => CounterKind::Lore,
                            RulesOccurrence::AgeCounterPlaced { .. } => CounterKind::Age,
                            _ => CounterKind::Charge,
                        };
                        let placer = cause_actor
                            .or_else(|| evaluated.get(*object).and_then(|o| o.controller));
                        self.characteristics
                            .record_counters_put_on_object(*object, kind, amount, placer);
                    }
                    if new_cnt > old_cnt
                        && let Some(perm) = evaluated
                            .get(*object)
                            .filter(|o| o.zone == ObjectZone::Battlefield && o.is_creature())
                    {
                        let delta = new_cnt.minus(old_cnt);
                        let amount = delta
                            .to_usize()
                            .map_or(0u16, |n| u16::try_from(n).unwrap_or(u16::MAX));
                        if amount > 0
                            && let Some(seat) = cause_actor.or(perm.controller)
                        {
                            let count = self
                                .characteristics
                                .counters_placed_on_creatures_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *count = count.saturating_add(amount);
                        }
                    }
                }
                RulesOccurrence::PlayerCounterChanged {
                    player,
                    kind: crate::effects::CounterKind::Energy,
                    before: old_cnt,
                    after: new_cnt,
                } if new_cnt < old_cnt => {
                    let delta = old_cnt.minus(new_cnt);
                    if delta.is_positive() {
                        let entry = self
                            .characteristics
                            .energy_paid_or_lost_this_turn
                            .entry(*player)
                            .or_insert_with(|| 0.into());
                        *entry = entry.plus(&delta);
                    }
                }
                RulesOccurrence::DamageDealt { damage, kind, .. }
                    if damage.amount.is_positive() =>
                {
                    if let crate::damage::DamageSource::Object {
                        object: src_object, ..
                    } = &damage.source
                    {
                        let dealer = src_object.id();
                        let source_owner = Some(src_object.owner());
                        self.characteristics
                            .objects_that_dealt_damage_this_turn
                            .insert(dealer);
                        if let crate::damage::DamageRecipient::Player(player) = damage.target {
                            self.characteristics
                                .damage_dealt_to_players_this_turn
                                .entry(dealer)
                                .or_default()
                                .insert(player);
                            let is_combat_damage = *kind == crate::damage::DamageKind::Combat;
                            if is_combat_damage {
                                self.characteristics
                                    .combat_damage_dealt_to_player_this_turn
                                    .insert(dealer);
                            }
                            let in_combat_phase = self.combat.is_some()
                                || self
                                    .current_step
                                    .is_some_and(|step| step.phase() == crate::turn::Phase::Combat);
                            if is_combat_damage || in_combat_phase {
                                self.characteristics.record_damage_to_player_this_combat(
                                    dealer,
                                    player,
                                    is_combat_damage,
                                );
                            }
                        }
                        let (source_controller, source_types, source_colors, source_subtypes) =
                            if let Some(obj) = before.evaluated.get(dealer) {
                                let mut tm = crate::program::CardTypeMask::EMPTY;
                                for ct in &obj.current_types {
                                    tm = tm.with(*ct);
                                }
                                let mut cm = crate::program::ColorMask::EMPTY;
                                for c in &obj.current_colors {
                                    cm = cm.with(*c);
                                }
                                (
                                    obj.controller,
                                    tm,
                                    cm,
                                    obj.current_creature_subtypes.clone(),
                                )
                            } else if let Some(dep) = self.departed_damage_sources.get(&dealer) {
                                let mut tm = crate::program::CardTypeMask::EMPTY;
                                for ct in &dep.card_types {
                                    tm = tm.with(*ct);
                                }
                                let mut cm = crate::program::ColorMask::EMPTY;
                                for c in &dep.colors {
                                    cm = cm.with(*c);
                                }
                                (
                                    dep.object.controller(),
                                    tm,
                                    cm,
                                    dep.creature_subtypes.clone(),
                                )
                            } else {
                                (
                                    None,
                                    crate::program::CardTypeMask::EMPTY,
                                    crate::program::ColorMask::EMPTY,
                                    BTreeSet::new(),
                                )
                            };
                        let (
                            target_player,
                            target_object,
                            target_object_controller,
                            target_object_owner,
                            target_object_protector,
                        ) = match damage.target {
                            crate::damage::DamageRecipient::Player(player) => {
                                (Some(player), None, None, None, None)
                            }
                            crate::damage::DamageRecipient::Creature(id)
                            | crate::damage::DamageRecipient::Planeswalker(id)
                            | crate::damage::DamageRecipient::Battle(id) => {
                                let (ctrl, owner) = if let Some(v) = before.evaluated.get(id) {
                                    (v.controller, Some(v.owner))
                                } else if let Some(o) = self.window.cards().get(id) {
                                    (o.controller(), Some(o.owner()))
                                } else {
                                    (None, None)
                                };
                                let prot = before
                                    .characteristics
                                    .battle_protectors
                                    .get(&id)
                                    .copied()
                                    .or_else(|| {
                                        self.characteristics.battle_protectors.get(&id).copied()
                                    });
                                (None, Some(id), ctrl, owner, prot)
                            }
                        };
                        let dmg_u32 = damage
                            .amount
                            .to_usize()
                            .map_or(0u32, |n| u32::try_from(n).unwrap_or(u32::MAX));
                        let is_combat = *kind == crate::damage::DamageKind::Combat;
                        let source_protector = before
                            .characteristics
                            .battle_protectors
                            .get(&dealer)
                            .copied()
                            .or_else(|| {
                                self.characteristics.battle_protectors.get(&dealer).copied()
                            });
                        self.characteristics.turn_damage_records.push(
                            crate::characteristics::TurnDamageRecord {
                                source: dealer,
                                source_controller,
                                source_owner,
                                source_protector,
                                source_types,
                                source_colors,
                                source_subtypes,
                                target_player,
                                target_object,
                                target_object_controller,
                                target_object_owner,
                                target_object_protector,
                                combat: is_combat,
                                amount: dmg_u32,
                            },
                        );
                        if dmg_u32 > 0
                            && let Some(player) = target_player
                        {
                            self.characteristics
                                .record_player_damaged_by_source(dealer, player, is_combat);
                        }
                    }
                    if self.characteristics.track_damage_dealt_by
                        && let crate::damage::DamageSourceId::Object(dealer) = damage.source.id()
                    {
                        let dealt = self
                            .characteristics
                            .damage_dealt_this_turn_by
                            .entry(dealer)
                            .or_insert_with(|| 0.into());
                        *dealt = dealt.plus(&damage.amount);
                        if let crate::damage::DamageRecipient::Player(player) = damage.target {
                            let dealer_ctrl = before
                                .evaluated
                                .get(dealer)
                                .and_then(|o| o.controller)
                                .or_else(|| {
                                    self.departed_damage_sources
                                        .get(&dealer)
                                        .and_then(|s| s.object.controller())
                                });
                            if dealer_ctrl.is_some_and(|ctrl| {
                                self.characteristics.is_opponent_of(
                                    self.window.participants(),
                                    ctrl,
                                    player,
                                )
                            }) {
                                self.characteristics
                                    .damage_dealt_to_opponents_this_turn
                                    .entry(dealer)
                                    .or_default()
                                    .insert(player);
                            }
                            if *kind == crate::damage::DamageKind::Combat {
                                self.characteristics
                                    .combat_damage_dealt_to_player_this_turn
                                    .insert(dealer);
                            }
                        }
                    }
                    if damage.amount.is_positive()
                        && let crate::damage::DamageSourceId::Object(dealer) = damage.source.id()
                    {
                        if damage.amount
                            > self
                                .characteristics
                                .max_damage_dealt_by_single_source_this_turn
                        {
                            self.characteristics
                                .max_damage_dealt_by_single_source_this_turn =
                                damage.amount.clone();
                        }
                        if *kind == crate::damage::DamageKind::Combat {
                            self.characteristics
                                .dealt_combat_damage_this_turn
                                .insert(dealer);
                        }
                        if let crate::damage::DamageRecipient::Creature(id)
                        | crate::damage::DamageRecipient::Planeswalker(id)
                        | crate::damage::DamageRecipient::Battle(id) = damage.target
                        {
                            self.characteristics
                                .dealt_damage_by_source_this_game
                                .entry(dealer)
                                .or_default()
                                .insert(id);
                        }
                    }
                    match damage.target {
                        crate::damage::DamageRecipient::Player(player) => {
                            self.characteristics
                                .players_dealt_damage_this_turn
                                .insert(player);
                            let amt_u32 = damage
                                .amount
                                .to_usize()
                                .map_or(0u32, |n| u32::try_from(n).unwrap_or(u32::MAX));
                            let player_dmg = self
                                .characteristics
                                .damage_dealt_to_player_this_turn
                                .entry(player)
                                .or_insert(0);
                            *player_dmg = player_dmg.saturating_add(amt_u32);
                            if *kind == crate::damage::DamageKind::Noncombat {
                                self.characteristics
                                    .players_dealt_noncombat_damage_this_turn
                                    .insert(player);
                                for &seat in self.window.participants() {
                                    if self.characteristics.is_opponent_of(
                                        self.window.participants(),
                                        seat,
                                        player,
                                    ) {
                                        let opp_dmg = self
                                            .characteristics
                                            .noncombat_damage_dealt_to_opponents_this_turn
                                            .entry(seat)
                                            .or_insert(0);
                                        *opp_dmg = opp_dmg.saturating_add(amt_u32);
                                    }
                                }
                            } else {
                                self.characteristics
                                    .players_dealt_combat_damage_this_turn
                                    .insert(player);
                                self.characteristics
                                    .players_dealt_combat_damage_since_last_turn
                                    .insert(player);
                                if let crate::damage::DamageSourceId::Object(dealer) =
                                    damage.source.id()
                                    && let Some(eval_obj) = before.evaluated.get(dealer)
                                {
                                    for name in eval_obj.current_names.iter() {
                                        self.characteristics
                                            .players_dealt_combat_damage_by_name_this_game
                                            .insert((player, name.to_string()));
                                    }
                                }
                            }
                        }
                        crate::damage::DamageRecipient::Creature(id) => {
                            let total = self
                                .characteristics
                                .object_damage_taken_this_turn
                                .entry(id)
                                .or_insert_with(|| 0.into());
                            *total = total.plus(&damage.amount);
                            let batch_total =
                                batch_creature_damage.entry(id).or_insert_with(|| 0.into());
                            *batch_total = batch_total.plus(&damage.amount);
                            let before_marks =
                                before.marks.get(&id).cloned().unwrap_or_else(|| 0.into());
                            let deathtouch =
                                match damage.source.id() {
                                    crate::damage::DamageSourceId::Object(dealer) => {
                                        before.evaluated.get(dealer).is_some_and(|s| {
                                            s.has_keyword(KeywordAbility::Deathtouch)
                                        }) || self.departed_damage_sources.get(&dealer).is_some_and(
                                            |s| s.keywords.contains(&KeywordAbility::Deathtouch),
                                        )
                                    }
                                    _ => false,
                                };
                            let creature_excess: RulesInteger = if deathtouch {
                                if before_marks.is_positive() {
                                    damage.amount.clone()
                                } else {
                                    damage.amount.minus(&1.into()).max(0.into())
                                }
                            } else {
                                before
                                    .evaluated
                                    .get(id)
                                    .and_then(|o| o.power_toughness.as_ref())
                                    .map_or_else(
                                        || 0.into(),
                                        |pt| {
                                            let lethal_remaining = pt
                                                .derived
                                                .toughness
                                                .minus(&before_marks)
                                                .max(0.into());
                                            let prev_batch = batch_total.minus(&damage.amount);
                                            let rem_after_prev =
                                                lethal_remaining.minus(&prev_batch).max(0.into());
                                            damage.amount.minus(&rem_after_prev).max(0.into())
                                        },
                                    )
                            };
                            if creature_excess.is_positive() {
                                self.characteristics
                                    .excess_damage_received_this_turn
                                    .entry(id)
                                    .and_modify(|v| *v = v.plus(&creature_excess))
                                    .or_insert_with(|| creature_excess.clone());
                                if let Some(view) = before.evaluated.get(id)
                                    && let Some(ctrl) = view.controller
                                {
                                    let entry = self
                                        .characteristics
                                        .excess_damage_received_by_controller_this_turn
                                        .entry(ctrl)
                                        .or_insert(crate::program::CardTypeMask::EMPTY);
                                    *entry = entry.with(CardType::Creature);
                                    for &ct in &view.current_types {
                                        *entry = entry.with(ct);
                                    }
                                }
                                self.record_resolution_excess_damage(id, &creature_excess);
                            }
                            if let Some(pairs) = &mut self.characteristics.creature_damage_pairs
                                && let crate::damage::DamageSourceId::Object(dealer) =
                                    damage.source.id()
                            {
                                pairs.insert((dealer, id));
                            }
                        }
                        crate::damage::DamageRecipient::Planeswalker(id) => {
                            let total = self
                                .characteristics
                                .object_damage_taken_this_turn
                                .entry(id)
                                .or_insert_with(|| 0.into());
                            *total = total.plus(&damage.amount);
                            let batch_total = batch_pw_damage.entry(id).or_insert_with(|| 0.into());
                            let prev_batch = batch_total.clone();
                            *batch_total = batch_total.plus(&damage.amount);
                            let before_loyalty = before
                                .characteristics
                                .loyalty
                                .get(&id)
                                .cloned()
                                .unwrap_or_else(|| 0.into());
                            let rem = before_loyalty.minus(&prev_batch).max(0.into());
                            let pw_excess = damage.amount.minus(&rem).max(0.into());
                            if pw_excess.is_positive() {
                                self.characteristics
                                    .excess_damage_received_this_turn
                                    .entry(id)
                                    .and_modify(|v| *v = v.plus(&pw_excess))
                                    .or_insert_with(|| pw_excess.clone());
                                if let Some(view) = before.evaluated.get(id)
                                    && let Some(ctrl) = view.controller
                                {
                                    let entry = self
                                        .characteristics
                                        .excess_damage_received_by_controller_this_turn
                                        .entry(ctrl)
                                        .or_insert(crate::program::CardTypeMask::EMPTY);
                                    *entry = entry.with(CardType::Planeswalker);
                                    for &ct in &view.current_types {
                                        *entry = entry.with(ct);
                                    }
                                }
                                self.record_resolution_excess_damage(id, &pw_excess);
                            }
                        }
                        crate::damage::DamageRecipient::Battle(id) => {
                            let total = self
                                .characteristics
                                .object_damage_taken_this_turn
                                .entry(id)
                                .or_insert_with(|| 0.into());
                            *total = total.plus(&damage.amount);
                            let batch_total =
                                batch_battle_damage.entry(id).or_insert_with(|| 0.into());
                            let prev_batch = batch_total.clone();
                            *batch_total = batch_total.plus(&damage.amount);
                            let before_defense = before
                                .characteristics
                                .defense
                                .get(&id)
                                .cloned()
                                .unwrap_or_else(|| 0.into());
                            let rem = before_defense.minus(&prev_batch).max(0.into());
                            let battle_excess = damage.amount.minus(&rem).max(0.into());
                            if battle_excess.is_positive() {
                                self.characteristics
                                    .excess_damage_received_this_turn
                                    .entry(id)
                                    .and_modify(|v| *v = v.plus(&battle_excess))
                                    .or_insert_with(|| battle_excess.clone());
                                if let Some(view) = before.evaluated.get(id)
                                    && let Some(ctrl) = view.controller
                                {
                                    let entry = self
                                        .characteristics
                                        .excess_damage_received_by_controller_this_turn
                                        .entry(ctrl)
                                        .or_insert(crate::program::CardTypeMask::EMPTY);
                                    *entry = entry.with(CardType::Battle);
                                    for &ct in &view.current_types {
                                        *entry = entry.with(ct);
                                    }
                                }
                                self.record_resolution_excess_damage(id, &battle_excess);
                            }
                        }
                    }
                }
                RulesOccurrence::LibraryAction(action) => match action.kind {
                    super::library_top::LibraryActionKind::Mill => {
                        for mv in &action.public_zone_moves {
                            self.characteristics.milled_this_turn.insert(mv.after);
                        }
                    }
                    super::library_top::LibraryActionKind::Surveil => {
                        self.characteristics
                            .surveilled_players_this_turn
                            .insert(action.player);
                        for &id in &action.top_first {
                            self.characteristics.surveilled_this_turn.insert(id);
                        }
                        for mv in &action.public_zone_moves {
                            self.characteristics.surveilled_this_turn.insert(mv.after);
                        }
                    }
                    super::library_top::LibraryActionKind::Scry => {}
                },
                RulesOccurrence::ControllerChanged(change) => {
                    self.characteristics
                        .came_under_control_this_turn
                        .insert(change.after.id());
                }
                RulesOccurrence::TurnedFaceUp { after, .. }
                | RulesOccurrence::TurnedFaceUpByEffect { after, .. } => {
                    self.characteristics
                        .turned_face_up_this_turn
                        .insert(after.object.id());
                    if let Some(ctrl) = after.object.controller() {
                        self.characteristics
                            .players_turned_face_up_this_turn
                            .insert(ctrl);
                    }
                }
                RulesOccurrence::PlayerLost { player, .. } => {
                    self.characteristics.players_who_lost_game.insert(*player);
                    if let Ok(eval) = self.evaluated_characteristics() {
                        let mut snaps = Vec::new();
                        for (&obj_id, obj) in &eval.objects {
                            if obj.zone == ObjectZone::Battlefield
                                && obj.controller == Some(*player)
                            {
                                if let Some(prog) = self.copiable_program(obj_id).cloned() {
                                    self.departed_copy_sources.entry(obj_id).or_insert(prog);
                                }
                                snaps.push(crate::characteristics::LostPermanentSnapshot {
                                    object: obj_id,
                                    types: obj.defined.types.clone(),
                                    supertypes: obj.defined.supertypes.clone(),
                                    creature_subtypes: obj.current_creature_subtypes.clone(),
                                    colors: obj.defined.colors.clone(),
                                    is_token: obj.is_token,
                                });
                            }
                        }
                        self.characteristics
                            .permanents_controlled_at_loss
                            .insert(*player, snaps);
                    }
                }
                RulesOccurrence::PermanentLeftGame { before: app } => {
                    if app.is_creature()
                        && let Some(ctrl) = app.object.controller()
                    {
                        let count = self
                            .characteristics
                            .creatures_left_bf_this_turn
                            .entry(ctrl)
                            .or_insert(0);
                        *count = count.saturating_add(1);
                    }
                }
                RulesOccurrence::PermanentFought { object, opponent } => {
                    self.characteristics.fought_this_turn.insert(*object);
                    self.characteristics.fought_this_turn.insert(*opponent);
                }
                RulesOccurrence::PermanentTappedForMana {
                    source,
                    appearance,
                    produced_types,
                    ..
                } => {
                    if appearance.types.contains(&CardType::Land) {
                        self.characteristics
                            .tapped_land_for_mana_this_turn
                            .insert(*source);
                    }
                    self.characteristics
                        .last_mana_produced_by_source
                        .insert(*source, produced_types.clone());
                }
                RulesOccurrence::PowerAbilityResolved {
                    source,
                    kind,
                    contributors,
                    ..
                } => match kind {
                    crate::activated::PowerAbility::Crew => {
                        self.characteristics
                            .crewed_by_this_turn
                            .entry(*source)
                            .or_default()
                            .extend(contributors.iter().copied());
                    }
                    crate::activated::PowerAbility::Saddle => {
                        self.characteristics
                            .saddled_by_this_turn
                            .entry(*source)
                            .or_default()
                            .extend(contributors.iter().copied());
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        self.update_growth_last_known(&values);
        for occurrence in &values {
            if let RulesOccurrence::DamageDealt {
                damage,
                kind: crate::damage::DamageKind::Combat,
                ..
            } = occurrence
                && let crate::damage::DamageSourceId::Object(source) = damage.source.id()
                && let crate::damage::DamageRecipient::Player(target) = damage.target
            {
                self.combat_damaged_players_by_source
                    .entry(source)
                    .or_default()
                    .insert(target);
            }
        }
        if let Some(history) = &mut self.damage_to_players_this_turn {
            for occurrence in &values {
                if let RulesOccurrence::DamageDealt { damage, .. } = occurrence
                    && let crate::damage::DamageRecipient::Player(player) = damage.target
                {
                    let total = history.entry(player).or_insert_with(|| 0.into());
                    *total = total.plus(&damage.amount);
                }
            }
        }
        for value in &values {
            if let RulesOccurrence::CastCompleted(cast) = value
                && let Some((grant, kind)) = self.typed_exile_pending.remove(&cast.entry())
                && let Some(cohort) = self.typed_exile_cohorts.get_mut(&grant)
            {
                cohort.used.insert(kind);
            }
            if let RulesOccurrence::CastCompleted(cast) = value
                && let Some(permissions) = self.source_cast_pending.remove(&cast.entry())
            {
                self.source_cast_uses.extend(permissions);
            }
        }
        if let Some(recent) = self.recent_graveyard_cards.as_mut() {
            for value in &values {
                let RulesOccurrence::ZoneChange(change) = value else {
                    continue;
                };
                let old = &change.before.object;
                let new = &change.after.object;
                let known = recent.remove(&old.id());
                let discarded = matches!(
                    change.reason,
                    ZoneReason::Discard { .. }
                        | ZoneReason::CycleDiscard { .. }
                        | ZoneReason::TransmuteDiscard { .. }
                );
                if new.card_id().is_some()
                    && (matches!(new.zone(), ObjectZone::Graveyard(_))
                        && (matches!(old.zone(), ObjectZone::Library(_))
                            || discarded
                            || known && change.reason == ZoneReason::MadnessDeclined)
                        || discarded && new.zone() == ObjectZone::Exile)
                {
                    recent.insert(new.id());
                }
            }
        }
        if let Some(history) = &mut self.cast_history {
            for value in &values {
                match value {
                    RulesOccurrence::ZoneChange(change) if self.track_discard_prices => {
                        let old = &change.before.object;
                        let new = &change.after.object;
                        let discarded_by = match change.reason {
                            ZoneReason::CycleDiscard { player }
                            | ZoneReason::TransmuteDiscard { player }
                            | ZoneReason::Discard { player }
                                if old.zone() == ObjectZone::Hand(player) =>
                            {
                                Some(player)
                            }
                            ZoneReason::MadnessDeclined => {
                                history.discarded.get(&old.id()).copied()
                            }
                            _ => None,
                        };
                        history.discarded.remove(&old.id());
                        if let Some(player) = discarded_by
                            && matches!(new.zone(), ObjectZone::Exile | ObjectZone::Graveyard(_))
                        {
                            history.discarded.insert(new.id(), player);
                        }
                    }
                    RulesOccurrence::CastCompleted(cast) => {
                        history.casters.insert(cast.controller());
                        history.spells = history.spells.plus(&1.into());
                        history
                            .played_mana_values
                            .entry(cast.controller())
                            .or_default()
                            .insert(cast.mana_value().clone());
                        if cast.spell().keywords.contains(&KeywordAbility::Blurry) {
                            let snap = self.characteristics.wearing_glasses_seats.clone();
                            self.characteristics
                                .blurry_cast_glasses_seats
                                .insert(cast.spell().object.id(), snap);
                        }
                    }
                    RulesOccurrence::ZoneChange(change)
                        if change.reason == crate::occurrence::ZoneReason::LandPlay =>
                    {
                        if let Some(ctrl) = change.after.object.controller() {
                            history
                                .played_mana_values
                                .entry(ctrl)
                                .or_default()
                                .insert(0.into());
                        }
                    }
                    RulesOccurrence::ZoneChange(change)
                        if change.before.object.zone() == ObjectZone::Battlefield
                            && matches!(change.after.object.zone(), ObjectZone::Graveyard(_)) =>
                    {
                        history.grave_permanents = history.grave_permanents.plus(&1.into());
                    }
                    RulesOccurrence::LifeChanged(loss)
                        if loss.kind == crate::life::LifeChangeKind::Loss =>
                    {
                        history.lost_life.insert(loss.player);
                    }
                    _ => {}
                }
            }
        }
        self.apply_zone_change_stat_noting_replacements(before, &values)?;
        let mut departing_permanents: Vec<SupportedAppearance> = Vec::new();
        for value in &values {
            if let Some(permanent) = value.departing_permanent() {
                self.retain_source_appearance(permanent, before);
                departing_permanents.push(permanent.clone());
            }
            if let RulesOccurrence::Phased { objects, out: true } = value {
                for &object in objects {
                    let appearance = before
                        .view()
                        .appearance(object)
                        .ok_or(EffectError::InconsistentProgram)?;
                    self.retain_source_appearance(&appearance, before);
                }
            }
        }
        let triggers = std::mem::take(&mut self.triggers);
        let updated = triggers.publish(
            cause.clone(),
            values,
            &before.view(),
            &self.rules_view_with_evaluated(turn, evaluated),
        )?;
        let (state, _, mut records) = updated.into_parts();
        *self.triggers = state;
        // CR 608.2h / 704.5d: Preserve last-known copiable values for departing permanents
        // (including tokens that will cease to exist on the next SBA pass) referenced by
        // dies/leaves triggers newly queued by `triggers.publish` (e.g. Ratadrabik).
        for appearance in &departing_permanents {
            let source_id = appearance.object.id();
            if !self.departed_copy_sources.contains_key(&source_id)
                && self.needs_departed_copy_source(source_id)
                && let Some((definition, _)) = before
                    .characteristics
                    .copiable_definition(&appearance.object, &before.programs)
            {
                self.departed_copy_sources
                    .insert(source_id, definition.clone());
                let overwritten_by_copy = appearance.object.zone() == ObjectZone::Battlefield
                    && (before
                        .characteristics
                        .copied_definition(source_id)
                        .is_some()
                        || before.characteristics.entry_copies.contains_key(&source_id));
                if appearance.object.face_down().is_none()
                    && !overwritten_by_copy
                    && let Some(front) = appearance.object.front_program(&before.programs)
                    && (front.transform_back.is_some() || front.nightbound_back.is_some())
                {
                    self.departed_transforming_copy_sources
                        .insert(source_id, (front.clone(), appearance.object.transformed()));
                }
            }
        }
        for &departed in &departing_link_sources {
            self.characteristics.entered_from_zone.remove(&departed);
            self.characteristics.played_from_zone.remove(&departed);
            self.characteristics
                .cast_by_controller_objects
                .remove(&departed);
            self.characteristics
                .cast_from_hand_objects
                .remove(&departed);
        }
        if self.triggers.watches_ability_copies() {
            let activations = records
                .records
                .iter()
                .filter_map(|record| match record {
                    crate::occurrence::RulesRecord::Event(event) => Some(&event.occurrences),
                    _ => None,
                })
                .flatten()
                .filter_map(|row| match &row.value {
                    RulesOccurrence::ActivatedAbility { entry, source, .. } => {
                        Some((row.id, *entry, source.id()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            for (occurrence, id, source) in activations {
                let current = self.evaluated_characteristics()?;
                let captured = Arc::new(self.capture_ability(id, &current)?);
                let types = match current.get(source) {
                    Some(view) if view.zone == ObjectZone::Battlefield => {
                        &view.current_planeswalker_subtypes
                    }
                    _ => &captured.payload.activated_planeswalker_types,
                };
                self.triggers.discover_ability_copies(
                    occurrence,
                    captured.entry.controller(),
                    captured.clone(),
                    captured.payload.activated_as_loyalty,
                    types,
                    &mut records,
                )?;
            }
        }
        self.departed_quest_counts.retain(|object,_|self.triggers.waiting().values().any(|w|w.source.object.id()==*object)
            || self.window.entries().iter().chain(self.window.resolving()).chain(self.window.checking_targets())
                .any(|entry|matches!(entry.kind(),StackKind::TriggeredAbility {source} if source.id()==*object)));
        let captured_power_cohort = match &self.pending_work {
            Some(PendingWork::Damage(work)) => match &work.parent {
                DamageParent::Resolution(cursor) => cursor.results.power_damage_cohort.as_ref(),
                _ => None,
            },
            _ => self
                .resolution_cursor()
                .and_then(|cursor| cursor.results.power_damage_cohort.as_ref()),
        }
        .cloned();
        self.departed_damage_sources.retain(|source, _| {
            let refers_to_source = |causes: &crate::occurrence::TriggerCauseSet| {
                causes.members().iter().any(|member| {
                    matches!(
                        member.related,
                        crate::occurrence::TriggerRelated::SubtypeCombatDamage { creature, .. }
                            | crate::occurrence::TriggerRelated::AttachedCreatureDamaged { creature, .. }
                            | crate::occurrence::TriggerRelated::Combatant(creature)
                            if creature == *source
                    ) || matches!(
                        &member.related,
                        crate::occurrence::TriggerRelated::AttackGroup { creatures, .. }
                            if creatures.contains(source)
                    ) || matches!(
                        &member.related,
                        crate::occurrence::TriggerRelated::ZoneChange { after, .. }
                            | crate::occurrence::TriggerRelated::TokenCreated { after, .. }
                            if after.object.id() == *source
                    )
                })
            };
            captured_power_cohort.as_ref().is_some_and(|(_, subjects)| subjects.contains(source))
                || self.payloads.values().any(|payload| matches!(payload, StackPayload::Instructions(p)
                    if p.granting_damage_source.as_ref().is_some_and(|grant|
                        grant.id() == crate::damage::DamageSourceId::Object(*source))))
                || self.triggers.waiting().values().any(|trigger| trigger.source.object.id() == *source || refers_to_source(&trigger.causes))
                || self.payloads.values().any(|payload| matches!(payload, StackPayload::Instructions(p) if p.bindings.trigger.as_ref().is_some_and(|trigger| refers_to_source(&trigger.causes))))
                || self.window.entries().iter().chain(self.window.resolving()).chain(self.window.checking_targets())
                    .any(|entry| matches!(entry.kind(), StackKind::ActivatedAbility { source: object } | StackKind::TriggeredAbility { source: object } if object.id() == *source))
        });
        if let Some(mut departed) = self.departed_saga_sources.take() {
            use crate::occurrence::{TriggerCauseSet, TriggerRelated};
            let chapter = |causes: &TriggerCauseSet| {
                causes
                    .members()
                    .iter()
                    .any(|cause| matches!(cause.related, TriggerRelated::SagaChapter { .. }))
            };
            departed.retain(|&saga, _| {
                self.triggers
                    .waiting()
                    .values()
                    .any(|waiting| waiting.source.object.id() == saga && chapter(&waiting.causes))
                    || self
                        .window
                        .entries()
                        .iter()
                        .chain(self.window.resolving())
                        .chain(self.window.checking_targets())
                        .filter_map(|entry| {
                            self.execution_bindings(entry.id())
                                .and_then(|bindings| bindings.trigger.as_ref())
                        })
                        .any(|bound| bound.source.object.id() == saga && chapter(&bound.causes))
            });
            self.departed_saga_sources = Some(departed);
        }
        let live_copy_sources = self
            .departed_copy_sources
            .keys()
            .copied()
            .filter(|id| self.needs_departed_copy_source(*id))
            .collect::<BTreeSet<_>>();
        self.departed_copy_sources
            .retain(|id, _| live_copy_sources.contains(id));
        self.departed_transforming_copy_sources
            .retain(|id, _| live_copy_sources.contains(id));
        let live_ability_sources = self
            .departed_reflexive_sources
            .keys()
            .copied()
            .filter(|id| self.needs_departed_ability_source(*id))
            .collect::<BTreeSet<_>>();
        self.departed_reflexive_sources
            .retain(|id, _| live_ability_sources.contains(id));
        #[cfg(test)]
        super::characteristic_observations::published(self, &records);
        append.append(records);
        let mut linked = Vec::new();
        let mut linked_to_hand = Vec::new();
        let mut to_phase_in = Vec::new();
        let mut to_tap_on_phase_in = Vec::new();
        for source in departing_link_sources {
            if let Some(objects) = self.characteristics.linked_exiles.get_mut(&source) {
                let mut retained = Vec::new();
                for id in std::mem::take(objects) {
                    if self
                        .characteristics
                        .linked_exile_no_auto_return
                        .contains(&id)
                    {
                        retained.push(id);
                    } else if self.characteristics.linked_exile_return_to_hand.remove(&id) {
                        linked_to_hand.push(id);
                    } else {
                        linked.push(id);
                    }
                }
                if retained.is_empty() {
                    self.characteristics.linked_exiles.remove(&source);
                } else {
                    *objects = retained;
                }
            }
            if let Some(phased) = self.phased_out_until_source_leaves.remove(&source) {
                for (obj_id, tap) in phased {
                    to_phase_in.push(obj_id);
                    if tap {
                        to_tap_on_phase_in.push(obj_id);
                    }
                }
            }
        }
        if !to_phase_in.is_empty() {
            let still_locked: BTreeSet<ObjectId> = self
                .phased_out_until_source_leaves
                .values()
                .flat_map(|entries| entries.iter().map(|(id, _)| *id))
                .collect();
            to_phase_in.retain(|id| !still_locked.contains(id));
            if !to_phase_in.is_empty() {
                let before_phase = self.rules_snapshot(None)?;
                let returned = self.window.phase_in(&to_phase_in)?;
                for id in &returned {
                    if to_tap_on_phase_in.contains(id) {
                        let _ = self.window.enter_tapped(*id);
                    }
                }
                if !returned.is_empty() {
                    self.emit_from(
                        LinkedReturnOrigin::Exile.cause(),
                        &before_phase,
                        None,
                        append,
                        |_, _, _| {
                            Ok(vec![RulesOccurrence::Phased {
                                objects: returned,
                                out: false,
                            }])
                        },
                    )?;
                }
            }
        }
        if !linked_to_hand.is_empty() {
            let hand_destinations: BTreeMap<ObjectId, crate::program::PublicZoneDestination> =
                linked_to_hand
                    .iter()
                    .copied()
                    .map(|id| (id, crate::program::PublicZoneDestination::Hand))
                    .collect();
            self.return_linked_exiles(
                &linked_to_hand,
                BTreeMap::new(),
                &hand_destinations,
                LinkedReturnOrigin::Exile,
                None,
                append,
            )?;
        }
        if !linked.is_empty() {
            if let Some(work) = &mut self.linked_return_work {
                if work.origin != LinkedReturnOrigin::Exile {
                    return Err(EffectError::InconsistentProgram);
                }
                work.objects.extend(linked);
                work.orders.clear();
                work.graveyard_orders.clear();
                work.replacements = None;
            } else {
                self.linked_return_work = Some(LinkedReturnWork {
                    origin: LinkedReturnOrigin::Exile,
                    wake_entry: None,
                    objects: linked,
                    orders: BTreeMap::new(),
                    graveyard_orders: BTreeMap::new(),
                    choices: BTreeMap::new(),
                    auras: BTreeMap::new(),
                    replacements: None,
                });
            }
            self.finish_linked_return_if_ready(append)?;
        }
        for (oid, pt) in lki_pt_updates {
            self.characteristics
                .last_known_battlefield_pt
                .insert(oid, pt);
        }
        for (trig_source, trig_id, trig_controller, recipient, pool) in land_effect_mana_bonuses {
            self.triggered_mana_chain_depth = self.triggered_mana_chain_depth.saturating_add(1);
            let res = self.credit_mana_at_cut(
                trig_source,
                crate::mana::ManaAbilityRef::Printed(trig_id),
                (trig_controller, recipient),
                pool,
                None,
                true,
                None,
                append,
            );
            self.triggered_mana_chain_depth = self.triggered_mana_chain_depth.saturating_sub(1);
            res?;
            if self.triggered_mana_loop_draw {
                break;
            }
        }
        Ok(())
    }
    fn trigger_watches_targeted_by_controller(
        event: &crate::program::TriggerEvent,
        is_spell: bool,
        instant_or_sorcery: bool,
    ) -> bool {
        match event {
            crate::program::TriggerEvent::TargetedByController { source_kind, .. } => {
                match source_kind {
                    crate::program::TargetSourceKind::Any => true,
                    crate::program::TargetSourceKind::SpellOnly
                    | crate::program::TargetSourceKind::AuraSpell => is_spell,
                    crate::program::TargetSourceKind::InstantOrSorcery => instant_or_sorcery,
                    crate::program::TargetSourceKind::AbilityOnly
                    | crate::program::TargetSourceKind::BackupAbility => !is_spell,
                }
            }
            crate::program::TriggerEvent::AnyOf(events) => events.iter().any(|sub| {
                Self::trigger_watches_targeted_by_controller(sub, is_spell, instant_or_sorcery)
            }),
            _ => false,
        }
    }

    fn extra_targeted_by_controller_events(
        &self,
        id: StackEntryId,
        current: &EvaluatedCharacteristics,
        existing: &[RulesOccurrence],
    ) -> Vec<RulesOccurrence> {
        let Some(entry) = self.window.entries().iter().find(|s| s.id() == id) else {
            return Vec::new();
        };
        let is_spell = matches!(
            entry.kind(),
            StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
        );
        let instant_or_sorcery = self.stack_copiable_card_types(id).is_some_and(|types| {
            crate::program::SpellFilter::instant_or_sorcery().matches_card_types(types)
        });
        let has_watcher = current.objects.values().any(|watcher| {
            watcher.zone == ObjectZone::Battlefield
                && watcher.controller == Some(entry.controller())
                && (watcher.printed_text.triggered.iter().any(|ability| {
                    watcher.abilities.triggered.contains(&ability.id)
                        && Self::trigger_watches_targeted_by_controller(
                            &ability.condition.event,
                            is_spell,
                            instant_or_sorcery,
                        )
                }) || watcher.granted_triggers.values().flatten().any(|ability| {
                    Self::trigger_watches_targeted_by_controller(
                        &ability.condition.event,
                        is_spell,
                        instant_or_sorcery,
                    )
                }))
        });
        if !has_watcher {
            return Vec::new();
        }
        let mut objects = BTreeSet::new();
        for target in entry.targets().targets() {
            let TargetRef::Object(object) = target.choice().target else {
                continue;
            };
            let already_emitted = existing.iter().any(|occ| {
                matches!(
                    occ,
                    RulesOccurrence::PermanentTargeted {
                        object: seen,
                        entry: seen_entry,
                        ..
                    } if *seen == object && *seen_entry == id
                )
            });
            if !already_emitted
                && current
                    .get(object)
                    .is_some_and(|sheet| sheet.zone == ObjectZone::Battlefield)
            {
                objects.insert(object);
            }
        }
        objects
            .into_iter()
            .map(|object| RulesOccurrence::PermanentTargeted {
                object,
                entry: id,
                controller: entry.controller(),
                instant_or_sorcery,
            })
            .collect()
    }

    pub(super) fn face_down_entry_for(
        &self,
        id: ObjectId,
    ) -> Option<crate::face_down::FaceDownKind> {
        self.linked_return_work
            .as_ref()
            .filter(|work| work.objects.contains(&id))?
            .origin
            .face_down_entry()
    }
    pub(super) fn linked_aura_domain(
        &self,
        id: ObjectId,
        owner: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<Vec<TargetRef>> {
        if self.face_down_entry_for(id).is_some() {
            return None;
        }
        let copy = self
            .linked_return_work
            .as_ref()
            .and_then(|work| work.replacements.as_ref())
            .and_then(|batch| batch.copied_definition(id))
            .or_else(|| {
                self.prospective_entry_copies
                    .get(&id)
                    .map(|copy| copy.definition.as_ref())
            });
        self.prospective_aura_domain(id, owner, copy, None, evaluated)
    }

    pub(super) fn prospective_aura_domain(
        &self,
        id: ObjectId,
        owner: SeatId,
        copy: Option<&Program>,
        forced_host: Option<TargetRef>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<Vec<TargetRef>> {
        let apply_host = |mut candidates: Vec<TargetRef>| {
            if let Some(host) = forced_host {
                candidates.retain(|candidate| *candidate == host);
            }
            candidates
        };
        if let Some(definition) = copy {
            return self
                .token_aura_domain(definition, owner, evaluated)
                .map(apply_host);
        }
        let crate::attachment::AttachmentKind::Aura(enchant) = self
            .prospective_entry_face(id)?
            .permanent()?
            .attachment
            .as_ref()?
        else {
            return None;
        };
        let aura = evaluated.get(id)?;
        if aura.is_creature() {
            return Some(Vec::new());
        }
        Some(apply_host(self.aura_entry_domain(
            **enchant,
            owner,
            &super::protection::ProtectionSource::from(aura),
            evaluated,
        )))
    }

    pub(super) fn aura_entry_domain(
        &self,
        enchant: crate::attachment::EnchantRestriction,
        owner: SeatId,
        source: &super::protection::ProtectionSource,
        evaluated: &EvaluatedCharacteristics,
    ) -> Vec<TargetRef> {
        self.window
            .participants()
            .iter()
            .copied()
            .map(TargetRef::Player)
            .chain(
                self.window
                    .cards()
                    .iter()
                    .filter(|card| {
                        matches!(
                            card.zone(),
                            ObjectZone::Battlefield | ObjectZone::Graveyard(_)
                        )
                    })
                    .map(|card| TargetRef::Object(card.id())),
            )
            .filter(|target| {
                self.enchant_permits(enchant, *target, owner, evaluated)
                    && !self.protected_target_in_window(*target, source, evaluated)
            })
            .collect()
    }
    pub(crate) fn linked_return_decision(&self) -> Result<Option<EffectDecision>, EffectError> {
        let Some(work) = &self.linked_return_work else {
            return Ok(None);
        };
        if let Some(batch) = &work.replacements
            && let Some(frame) = batch.frame(self.revision)
        {
            return Ok(Some(EffectDecision::ZoneReplacement(frame)));
        }
        let players = self.window.apnap_players()?.collect::<Vec<_>>();
        let evaluated = self.evaluated_characteristics()?;
        for chooser in &players {
            let objects = work
                .objects
                .iter()
                .copied()
                .filter(|id| {
                    work.replacements.as_ref().is_some_and(|batch| {
                        batch.destination(*id).ok()
                            == Some(crate::program::PublicZoneDestination::Battlefield)
                    }) && self.window.cards().get(*id).is_some_and(|card| {
                        work.origin.accepts(card)
                            && work
                                .replacements
                                .as_ref()
                                .and_then(|batch| batch.entry_controller(card.id()))
                                .unwrap_or_else(|| work.origin.entry_controller(card))
                                == *chooser
                    }) && self
                        .linked_aura_domain(*id, *chooser, &evaluated)
                        .is_none_or(|domain| !domain.is_empty())
                })
                .collect::<Vec<_>>();
            if objects.len() > 1 && !work.orders.contains_key(chooser) {
                return Ok(Some(EffectDecision::LinkedReturnOrder(
                    LinkedReturnOrderFrame {
                        revision: self.revision,
                        chooser: *chooser,
                        objects,
                        destination: crate::program::PublicZoneDestination::Battlefield,
                    },
                )));
            }
            let graveyard =
                work.objects
                    .iter()
                    .filter(|_| {
                        matches!(
                            work.origin,
                            LinkedReturnOrigin::Manifest { .. }
                                | LinkedReturnOrigin::ChosenExile { .. }
                                | LinkedReturnOrigin::ExileWithCounters { .. }
                                | LinkedReturnOrigin::Exile
                                | LinkedReturnOrigin::Hand { .. }
                        )
                    })
                    .copied()
                    .filter(|id| {
                        work.replacements.as_ref().is_some_and(|batch| {
                            batch.destination(*id).ok()
                                == Some(crate::program::PublicZoneDestination::Graveyard)
                        }) && self.window.cards().get(*id).is_some_and(|card| {
                            work.origin.accepts(card) && card.owner() == *chooser
                        })
                    })
                    .collect::<Vec<_>>();
            if graveyard.len() > 1 && !work.graveyard_orders.contains_key(chooser) {
                return Ok(Some(EffectDecision::LinkedReturnOrder(
                    LinkedReturnOrderFrame {
                        revision: self.revision,
                        chooser: *chooser,
                        objects: graveyard,
                        destination: crate::program::PublicZoneDestination::Graveyard,
                    },
                )));
            }
        }
        for chooser in players {
            for id in &work.objects {
                let Some(card) = self.window.cards().get(*id) else {
                    continue;
                };
                if !work.origin.accepts(card)
                    || work
                        .replacements
                        .as_ref()
                        .and_then(|batch| batch.entry_controller(card.id()))
                        .unwrap_or_else(|| work.origin.entry_controller(card))
                        != chooser
                {
                    continue;
                }
                if work.replacements.as_ref().is_none_or(|batch| {
                    batch.destination(*id).ok()
                        != Some(crate::program::PublicZoneDestination::Battlefield)
                }) {
                    continue;
                }
                if let Some(domain) = self.linked_aura_domain(*id, chooser, &evaluated) {
                    if domain.is_empty() {
                        continue;
                    }
                    if !work.auras.contains_key(id) {
                        return Ok(Some(EffectDecision::LinkedAuraChoice(
                            LinkedAuraChoiceFrame {
                                revision: self.revision,
                                chooser,
                                object: *id,
                                domain,
                            },
                        )));
                    }
                }
                if work.choices.contains_key(id) || work.origin.face_down_entry().is_some() {
                    continue;
                }
                let Some(definition) = work
                    .replacements
                    .as_ref()
                    .and_then(|batch| batch.copied_definition(*id))
                    .or_else(|| self.copiable_program(*id))
                else {
                    continue;
                };
                if let Some(frame) =
                    self.entry_choice_for_definition(chooser, *id, definition, false)?
                {
                    return Ok(Some(EffectDecision::EntryChoice(frame)));
                }
            }
        }
        Ok(None)
    }
    pub(super) fn begin_graveyard_returns(
        &mut self,
        entry: &crate::stack_window::StackEntry,
        instruction: usize,
        player: SeatId,
        objects: Vec<ObjectId>,
        tapped: bool,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if self.linked_return_work.is_some() {
            return Err(EffectError::InconsistentProgram);
        }
        self.linked_return_work = Some(LinkedReturnWork {
            origin: LinkedReturnOrigin::Graveyard {
                player: Some(player),
                controller: None,
                subtype_counters: None,
                entry_additions: crate::program::EntryAdditions::default(),
                entry: entry.id(),
                instruction,
                tapped,
                forest: false,
                corpse: matches!(
                    self.payloads
                        .get(&entry.id())
                        .and_then(StackPayload::instructions)
                        .and_then(|ops| ops.get(instruction)),
                    Some(Instruction::ZoneOp(spec))
                        if matches!(
                            spec.destination,
                            crate::toolbox::ZoneDest::Delayed(
                                crate::toolbox::DelayedZoneAction::ReturnGraveyardCreatureWithCorpse(
                                    _
                                )
                            )
                        )
                ),
            },
            wake_entry: None,
            objects,
            orders: BTreeMap::new(),
            graveyard_orders: BTreeMap::new(),
            choices: BTreeMap::new(),
            auras: BTreeMap::new(),
            replacements: None,
        });
        self.finish_linked_return_if_ready(append)
    }

    pub(super) fn begin_linked_cohort_return(
        &mut self,
        origin: LinkedReturnOrigin,
        mut objects: Vec<ObjectId>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if self.linked_return_work.is_some() {
            return Err(EffectError::InconsistentProgram);
        }
        objects.retain(|id| {
            self.window
                .cards()
                .get(*id)
                .is_some_and(|card| origin.accepts(card))
        });
        if objects.is_empty() {
            return Ok(());
        }
        let auras = BTreeMap::new();
        self.linked_return_work = Some(LinkedReturnWork {
            origin,
            objects,
            wake_entry: None,
            orders: BTreeMap::new(),
            graveyard_orders: BTreeMap::new(),
            choices: BTreeMap::new(),
            auras,
            replacements: None,
        });
        self.finish_linked_return_if_ready(append)
    }

    pub(super) fn finish_linked_return_if_ready(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if self.linked_return_work.is_none() {
            return Ok(());
        }
        if self
            .linked_return_work
            .as_ref()
            .is_some_and(|work| work.replacements.is_none())
        {
            let work = self
                .linked_return_work
                .as_ref()
                .ok_or(EffectError::InconsistentProgram)?;
            let objects = work.objects.clone();
            let origin = work.origin;
            let controllers = objects
                .iter()
                .filter_map(|id| {
                    self.window
                        .cards()
                        .get(*id)
                        .filter(|card| work.origin.accepts(card))
                        .map(|card| (*id, work.origin.entry_controller(card)))
                })
                .collect::<BTreeMap<_, _>>();
            let intents = controllers
                .keys()
                .map(|id| {
                    let before = self
                        .window
                        .cards()
                        .get(*id)
                        .ok_or(EffectError::InconsistentProgram)?;
                    Ok(zone_replacement::ZoneMoveIntent {
                        before: *id,
                        reason: origin.reason(before.zone()),
                    })
                })
                .collect::<Result<Vec<_>, EffectError>>()?;
            let batch = self.begin_zone_replacements_with_entry(
                zone_replacement::AuthorizedZoneBatch {
                    cause: origin.cause(),
                    action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                    intents,
                },
                Some(&controllers),
            )?;
            self.linked_return_work
                .as_mut()
                .ok_or(EffectError::InconsistentProgram)?
                .replacements = Some(batch);
        }
        if let Some(work) = &mut self.linked_return_work
            && let Some(batch) = &mut work.replacements
            && batch.progress(self.revision)?.is_some()
        {
            return Ok(());
        }
        if self.linked_return_decision()?.is_some() {
            return Ok(());
        }
        let held = self
            .linked_return_work
            .as_ref()
            .ok_or(EffectError::InconsistentProgram)?;
        let origin = held.origin;
        let controllers = held
            .objects
            .iter()
            .filter_map(|id| {
                self.window
                    .cards()
                    .get(*id)
                    .filter(|card| origin.accepts(card))
                    .map(|card| (*id, origin.entry_controller(card)))
            })
            .collect::<BTreeMap<_, _>>();
        let intents = controllers
            .keys()
            .map(|id| {
                let before = self
                    .window
                    .cards()
                    .get(*id)
                    .ok_or(EffectError::InconsistentProgram)?;
                Ok(zone_replacement::ZoneMoveIntent {
                    before: *id,
                    reason: origin.reason(before.zone()),
                })
            })
            .collect::<Result<Vec<_>, EffectError>>()?;
        let fresh = self.begin_zone_replacements_with_entry(
            zone_replacement::AuthorizedZoneBatch {
                cause: origin.cause(),
                action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                intents,
            },
            Some(&controllers),
        )?;
        held.replacements
            .as_ref()
            .ok_or(EffectError::InconsistentProgram)?
            .verify_initial(fresh)?;
        let work = self
            .linked_return_work
            .take()
            .ok_or(EffectError::InconsistentProgram)?;
        let evaluated = self.evaluated_characteristics()?;
        let destinations = work
            .objects
            .iter()
            .filter_map(|id| {
                work.replacements
                    .as_ref()
                    .and_then(|batch| batch.destination(*id).ok())
                    .map(|destination| (*id, destination))
            })
            .collect::<BTreeMap<_, _>>();
        let mut ordered = Vec::new();
        for player in self.window.apnap_players()? {
            if let Some(order) = work.orders.get(&player) {
                ordered.extend(order.iter().copied());
            } else {
                ordered.extend(work.objects.iter().copied().filter(|id| {
                    destinations.get(id)
                        == Some(&crate::program::PublicZoneDestination::Battlefield)
                        && self.window.cards().get(*id).is_some_and(|card| {
                            work.origin.accepts(card)
                                && work
                                    .replacements
                                    .as_ref()
                                    .and_then(|batch| batch.entry_controller(card.id()))
                                    .unwrap_or_else(|| work.origin.entry_controller(card))
                                    == player
                        })
                        && self
                            .linked_aura_domain(*id, player, &evaluated)
                            .is_none_or(|domain| !domain.is_empty())
                }));
            }
            if let Some(order) = work.graveyard_orders.get(&player) {
                ordered.extend(order.iter().rev().copied());
            } else {
                ordered.extend(work.objects.iter().copied().filter(|id| {
                    destinations.get(id) == Some(&crate::program::PublicZoneDestination::Graveyard)
                        && self
                            .window
                            .cards()
                            .get(*id)
                            .is_some_and(|card| work.origin.accepts(card) && card.owner() == player)
                }));
            }
            ordered.extend(work.objects.iter().copied().filter(|id| {
                destinations.get(id).is_some_and(|destination| {
                    !matches!(
                        destination,
                        crate::program::PublicZoneDestination::Battlefield
                            | crate::program::PublicZoneDestination::Graveyard
                    )
                }) && self
                    .window
                    .cards()
                    .get(*id)
                    .is_some_and(|card| work.origin.accepts(card) && card.owner() == player)
            }));
        }
        work.replacements
            .as_ref()
            .ok_or(EffectError::InconsistentProgram)?
            .commit_devour(self, append)?;
        self.prospective_entry_copies.extend(
            work.replacements
                .as_ref()
                .ok_or(EffectError::InconsistentProgram)?
                .entry_copies()
                .filter(|(id, _)| ordered.contains(id)),
        );
        self.prospective_entry_controllers.extend(
            work.replacements
                .as_ref()
                .ok_or(EffectError::InconsistentProgram)?
                .entry_controllers()
                .filter(|(id, _)| ordered.contains(id)),
        );
        self.resolution_entry_choices.extend(work.choices);
        self.return_linked_exiles(
            &ordered,
            work.auras,
            &destinations,
            work.origin,
            work.wake_entry,
            append,
        )?;
        Ok(())
    }
    fn return_linked_exiles(
        &mut self,
        objects: &[ObjectId],
        auras: BTreeMap<ObjectId, TargetRef>,
        destinations: &BTreeMap<ObjectId, crate::program::PublicZoneDestination>,
        origin: LinkedReturnOrigin,
        wake_entry: Option<StackEntryId>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let mut moves = objects
            .iter()
            .filter_map(|id| {
                let card = self.window.cards().get(*id)?;
                if !origin.accepts(card) {
                    return None;
                }
                let destination = destinations
                    .get(id)?
                    .physical(Some(origin.entry_controller(card)))?;
                let same_zone = matches!(
                    (card.zone(), destination),
                    (ObjectZone::Hand(_), ObjectDestination::Hand)
                        | (ObjectZone::Exile, ObjectDestination::Exile)
                        | (ObjectZone::Graveyard(_), ObjectDestination::Graveyard)
                        | (
                            ObjectZone::Library(_),
                            ObjectDestination::LibraryTop
                                | ObjectDestination::LibraryBottom
                                | ObjectDestination::LibraryFromTop(_)
                        )
                );
                (!same_zone).then_some((*id, destination))
            })
            .collect::<Vec<_>>();
        let apnap = self.window.apnap_players()?.collect::<Vec<_>>();
        moves.sort_by_key(|(_, destination)| match destination {
            ObjectDestination::Battlefield { controller } => apnap
                .iter()
                .position(|player| player == controller)
                .unwrap_or(apnap.len()),
            _ => apnap.len(),
        });
        if moves.is_empty() {
            if let Some(entry) = wake_entry {
                let controller = self
                    .window
                    .resolving()
                    .filter(|actual| actual.id() == entry)
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .controller();
                self.delay_spell_sacrifice(entry, controller, vec![])?;
            }
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        let mut face_up_origins = BTreeMap::new();
        if let Some(kind) = origin.face_down_entry() {
            for (id, destination) in &moves {
                if matches!(destination, ObjectDestination::Battlefield { .. }) {
                    let card = self
                        .window
                        .cards()
                        .get(*id)
                        .ok_or(EffectError::InconsistentProgram)?
                        .clone();
                    face_up_origins.insert(*id, card);
                    self.window.set_orientation(*id, Some(kind))?;
                }
            }
        }
        let (window, mut movements) = self.window.record_linked_return_moves(&moves)?;
        for movement in &mut movements {
            if let Some(original) = face_up_origins.remove(&movement.before.id()) {
                movement.before = original;
            }
        }
        self.window = window;
        let ids = movements
            .iter()
            .filter(|m| m.after.zone() == ObjectZone::Battlefield)
            .map(|m| m.after.id())
            .collect::<Vec<_>>();
        self.characteristics.register_battlefield_entries(&ids)?;
        self.apply_battlefield_entry_replacements(&ids)?;
        if matches!(origin, LinkedReturnOrigin::Manifest { .. })
            && !ids.is_empty()
            && let Some(cursor) = self.resolution_cursor_mut()
        {
            cursor
                .results
                .last_moved_objects
                .extend(ids.iter().copied());
            cursor.results.last_action_succeeded = true;
            cursor.results.last_action_count = Some(RulesInteger::from_usize(
                cursor.results.last_moved_objects.len(),
            ));
        }
        if let Some(entry) = wake_entry {
            let controller = self
                .window
                .resolving()
                .filter(|actual| actual.id() == entry)
                .ok_or(EffectError::WrongResolutionFrame)?
                .controller();
            self.delay_spell_sacrifice(entry, controller, ids.clone())?;
        }
        let mut counters = Vec::new();
        let mut entry_effects = Vec::new();
        for movement in &mut movements {
            if movement.after.zone() != ObjectZone::Battlefield {
                continue;
            }
            if matches!(movement.before.zone(), ObjectZone::Graveyard(_)) {
                self.characteristics
                    .entered_from_graveyard
                    .insert(movement.after.id());
            }
            if let LinkedReturnOrigin::Graveyard {
                entry,
                entry_additions,
                ..
            } = origin
            {
                use crate::characteristics::{
                    ColorOperation, ResolvedDuration, ResolvedPart, ResolvedParts,
                    SubtypeOperation, TypeChange, TypeOperation,
                };
                let mut parts = Vec::new();
                if let Some(subtype) = entry_additions.creature_subtype {
                    parts.push(ResolvedPart::Type(TypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        types: TypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Add([subtype].into()),
                    }));
                }
                if let Some(color) = entry_additions.color {
                    parts.push(ResolvedPart::Color(ColorOperation::Add([color].into())));
                }
                if !parts.is_empty() {
                    entry_effects.push(self.characteristics.add_effect(
                        entry,
                        movement.after.id(),
                        ResolvedParts(parts),
                        ResolvedDuration::NoStatedDuration,
                    )?);
                }
            }
            self.stage_resolution_entry_choice(movement.before.id(), movement.after.id())?;
            if matches!(
                origin,
                LinkedReturnOrigin::Hand { tapped: true, .. }
                    | LinkedReturnOrigin::Graveyard { tapped: true, .. }
                    | LinkedReturnOrigin::ChosenExile { tapped: true, .. }
            ) {
                self.window.enter_tapped(movement.after.id())?;
            }
            if let Some(host) = auras.get(&movement.before.id()) {
                self.characteristics
                    .attach(movement.after.id(), *host, true)?;
                self.queue_as_becomes_attached_choices_now(movement.after.id());
            }
            if matches!(origin, LinkedReturnOrigin::Graveyard { corpse: true, .. }) {
                let object = movement.after.id();
                let controller = self
                    .current_characteristics(object)?
                    .and_then(|o| o.controller)
                    .ok_or(EffectError::InconsistentProgram)?;
                let amount = super::permanent_counters::controlled_counter_multiplier(
                    &before.view().evaluated,
                    controller,
                );
                self.characteristics.corpse_counters.insert(object, amount);
                self.window.mark_corpse_return(object)?;
            }
            let added = if matches!(origin, LinkedReturnOrigin::ExileWithCounters { .. }) {
                self.apply_return_entry_counters(&before, movement.after.id())?
            } else {
                self.apply_entry_counters(
                    &before,
                    movement.after.id(),
                    PowerToughnessCounters::default(),
                    0,
                )?
            };
            movement.after = self
                .window
                .cards()
                .get(movement.after.id())
                .ok_or(EffectError::InconsistentProgram)?
                .clone();
            if added.valid_placement() {
                counters.push((movement.before.id(), movement.after.id(), added));
            }
        }
        self.emit_from(
            origin.cause(),
            &before,
            None,
            append,
            |old, current, controllers| {
                let mut values = movements
                    .iter()
                    .map(|movement| {
                        zone_occurrence_at(
                            old,
                            current,
                            movement,
                            origin.reason(movement.before.zone()),
                            controllers,
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if matches!(origin, LinkedReturnOrigin::Graveyard { corpse: true, .. }) {
                    for movement in movements
                        .iter()
                        .filter(|m| m.after.zone() == ObjectZone::Battlefield)
                    {
                        let id = movement.after.id();
                        let after = current
                            .characteristics
                            .permanent_counter_count(id, CounterKind::Corpse);
                        values.push(RulesOccurrence::PermanentCounterChanged {
                            object: id,
                            kind: CounterKind::Corpse,
                            before: 0.into(),
                            after,
                        });
                    }
                }
                for effect in entry_effects {
                    // The zone change already records the entrant with its new characteristics.
                    values.push(RulesOccurrence::ContinuousEffectCreated {
                        effect,
                        appearances: vec![],
                    });
                }
                for (old_id, id, added) in counters {
                    values.push(RulesOccurrence::CountersPlaced {
                        object: id,
                        before: old.characteristics.counters(id),
                        after: current.characteristics.counters(id),
                        added,
                        before_appearance: Box::new(
                            old.appearance(old_id)
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                        after_appearance: Box::new(
                            current
                                .appearance(id)
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                    });
                }
                Ok(values)
            },
        )?;
        if let LinkedReturnOrigin::Graveyard {
            subtype_counters: Some((subtype, amount)),
            ..
        } = origin
        {
            let current = self.evaluated_characteristics()?;
            let recipients = ids
                .into_iter()
                .filter(|id| {
                    current.get(*id).is_some_and(|permanent| {
                        permanent.zone == ObjectZone::Battlefield
                            && permanent.current_creature_subtypes.contains(&subtype)
                    })
                })
                .collect();
            self.place_plus_one_counter_amount(
                recipients,
                i64::from(amount).into(),
                origin.cause(),
                append,
            )?;
        }
        Ok(())
    }
}
fn appearance_to_zone_move_record(
    change: &ZoneOccurrence,
    appearance: &SupportedAppearance,
) -> crate::characteristics::ZoneMoveTurnRecord {
    let mut types = crate::program::CardTypeMask::EMPTY;
    for &kind in &appearance.types {
        types = types.with(kind);
    }
    let mut colors = crate::program::ColorMask::EMPTY;
    for &color in &appearance.colors {
        colors = colors.with(color);
    }
    let mut supertypes = crate::program::SupertypeMask::EMPTY;
    for &sup in &appearance.current_supertypes {
        supertypes = supertypes.union(crate::program::SupertypeMask::from_supertype(sup));
    }
    let from_zone = match change.before.object.zone() {
        ObjectZone::Battlefield => Some(crate::program::SourceZoneKind::Battlefield),
        ObjectZone::Graveyard(_) => Some(crate::program::SourceZoneKind::Graveyard),
        ObjectZone::Hand(_) => Some(crate::program::SourceZoneKind::Hand),
        ObjectZone::Library(_) => Some(crate::program::SourceZoneKind::Library),
        ObjectZone::Exile => Some(crate::program::SourceZoneKind::Exile),
        ObjectZone::Command => Some(crate::program::SourceZoneKind::Command),
        ObjectZone::Stack => Some(crate::program::SourceZoneKind::Stack),
        ObjectZone::Ante
        | ObjectZone::OutsideTheGame(_)
        | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => None,
    };
    crate::characteristics::ZoneMoveTurnRecord {
        owner: appearance.object.owner(),
        previous_controller: change.before.object.controller(),
        from_battlefield: change.before.object.zone() == ObjectZone::Battlefield,
        is_token: appearance.object.is_token(),
        from_zone,
        types,
        colors,
        supertypes,
        subtypes: appearance.creature_subtypes.clone(),
        artifact_subtypes: appearance.artifact_subtypes.clone(),
    }
}

/// Scratch computation shared by trusted initial setup and actual control cuts.
pub(super) fn desired_controllers(
    cards: &GameObjects,
    evaluated: &EvaluatedCharacteristics,
) -> Result<BTreeMap<ObjectId, SeatId>, EffectError> {
    let mut desired = BTreeMap::new();
    for card in cards
        .iter()
        .filter(|card| card.zone() == ObjectZone::Battlefield)
    {
        let controller = evaluated
            .get(card.id())
            .and_then(|current| current.controller)
            .ok_or(EffectError::InconsistentProgram)?;
        if card.controller() != Some(controller) {
            desired.insert(card.id(), controller);
        }
    }
    Ok(desired)
}
/// These are real predecessor/successor registries, including draw-batch working cuts.
pub(super) fn zone_occurrence_at(
    before: &RulesView<'_>,
    after: &RulesView<'_>,
    movement: &ObjectMovement,
    reason: ZoneReason,
    controllers: &[ControllerChange],
) -> Result<RulesOccurrence, EffectError> {
    let previous = before
        .appearance(movement.before.id())
        .ok_or(EffectError::InconsistentProgram)?;
    let current = after
        .appearance(movement.after.id())
        .ok_or(EffectError::InconsistentProgram)?;
    let after_matches = current.object == movement.after
        || controllers
            .iter()
            .any(|change| change.before == movement.after && change.after == current.object);
    if previous.object != movement.before || !after_matches {
        return Err(EffectError::InconsistentProgram);
    }
    let additional_arrivals = movement
        .arrivals()
        .skip(1)
        .map(|id| after.appearance(id).ok_or(EffectError::InconsistentProgram))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(RulesOccurrence::ZoneChange(Box::new(ZoneOccurrence {
        additional_arrivals,
        madness: false,
        before: previous,
        after: current,
        reason,
    })))
}
pub(super) fn madness_replaced(mut value: RulesOccurrence, applied: bool) -> RulesOccurrence {
    if let RulesOccurrence::ZoneChange(change) = &mut value {
        change.madness = applied && change.after.object.zone() == ObjectZone::Exile;
    }
    value
}
pub(super) fn exit_occurrence_at(
    before: &RulesView<'_>,
    after: &RulesView<'_>,
    exit: crate::stack_window::StackExit,
    reason: ZoneReason,
    controllers: &[ControllerChange],
) -> Result<RulesOccurrence, EffectError> {
    match exit {
        crate::stack_window::StackExit::Object(movement) => {
            zone_occurrence_at(before, after, &movement, reason, controllers)
        }
        crate::stack_window::StackExit::Copy { before, after } => {
            Ok(RulesOccurrence::CopyMoved { before, after })
        }
    }
}
pub(super) fn characteristic_appearance_changes(
    before: &RulesView<'_>,
    after: &RulesView<'_>,
    objects: impl IntoIterator<Item = ObjectId>,
) -> Result<Vec<CharacteristicAppearanceChange>, EffectError> {
    objects
        .into_iter()
        .map(|object| {
            Ok(CharacteristicAppearanceChange {
                object,
                before: before
                    .appearance(object)
                    .ok_or(EffectError::InconsistentProgram)?,
                after: after
                    .appearance(object)
                    .ok_or(EffectError::InconsistentProgram)?,
            })
        })
        .collect()
}
impl EffectWindow {
    fn record_resolution_excess_damage(&mut self, recipient: ObjectId, amount: &RulesInteger) {
        let cursor = match &mut self.pending_work {
            Some(PendingWork::Resolution(cursor)) => Some(cursor),
            Some(PendingWork::Damage(work)) => match &mut work.parent {
                DamageParent::Resolution(cursor) => Some(cursor),
                _ => None,
            },
            _ => None,
        };
        if let Some(cursor) = cursor {
            cursor.results.excess_damage_dealt_this_resolution = cursor
                .results
                .excess_damage_dealt_this_resolution
                .plus(amount);
            let is_new = !cursor
                .results
                .excess_damage_by_recipient
                .contains_key(&recipient);
            let entry = cursor
                .results
                .excess_damage_by_recipient
                .entry(recipient)
                .or_insert_with(|| 0.into());
            *entry = entry.plus(amount);
            if is_new {
                cursor.env.push_object(
                    crate::toolbox::BindingId::EXCESS_DAMAGE_RECIPIENTS,
                    recipient,
                );
            }
        }
    }
}

pub(super) fn status_occurrences(
    changes: Vec<ObjectStatusChange>,
    reason: crate::occurrence::StatusReason,
) -> Vec<RulesOccurrence> {
    changes
        .into_iter()
        .map(|change| RulesOccurrence::StatusChange { change, reason })
        .collect()
}

#[cfg(test)]
#[path = "trigger_grouping_tests.rs"]
mod trigger_grouping_tests;

#[cfg(test)]
#[path = "cast_trigger_tests.rs"]
mod cast_trigger_tests;
