//! Atomic single-instruction execution cuts during stack resolution.
use super::*;

impl EffectWindow {
    #[inline(never)]
    pub(super) fn apply_instruction(
        &mut self,
        entry: crate::stack_window::StackEntry,
        instruction: Instruction,
        copy_choice: Option<(SeatId, Vec<TargetChoice>)>,
        _journal: &mut DamageJournal,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        use crate::occurrence::{EventCause, RulesOccurrence, ZoneReason};
        let index = self
            .instruction_index()
            .ok_or(EffectError::WrongResolutionFrame)?;
        let (choice_opt, target) = if let Instruction::StackOp(ref spec) = instruction
            && let crate::toolbox::StackTargetSelector::Bound(binding) = spec.target
        {
            let id = self
                .resolution_cursor()
                .and_then(|c| c.env.target_stack_entries(binding).into_iter().next())
                .ok_or(EffectError::InconsistentProgram)?;
            (None, TargetRef::Stack(id))
        } else if let Instruction::StackOp(ref spec) = instruction
            && matches!(spec.target, crate::toolbox::StackTargetSelector::Source)
        {
            let id = self
                .stack_entry_for_source(&entry)
                .ok_or(EffectError::InconsistentProgram)?;
            (None, TargetRef::Stack(id))
        } else if let Instruction::StackOp(ref spec) = instruction
            && matches!(spec.target, crate::toolbox::StackTargetSelector::Triggering)
        {
            let id = self
                .triggering_stack_entry(entry.id())
                .ok_or(EffectError::InconsistentProgram)?;
            (None, TargetRef::Stack(id))
        } else {
            let bound = self.instruction_target(&entry)?;
            let choice = bound.choice();
            let target = self
                .resolution_cursor()
                .and_then(|c| c.results.returned_target_permanent)
                .map(TargetRef::Object)
                .unwrap_or(choice.target);
            (Some(choice), target)
        };
        let choice = choice_opt.unwrap_or(TargetChoice {
            id: crate::TargetId(0),
            clause: crate::targets::TargetClauseId(0),
            target,
        });
        let before = self.rules_snapshot(None)?;
        // Function-local transient cut enum; consumed immediately without heap storage.
        #[allow(clippy::large_enum_variant)]
        enum InstructionCut {
            Ready(RulesOccurrence),
            Exit {
                exit: crate::stack_window::StackExit,
                reason: ZoneReason,
            },
        }
        let mut cause = EventCause::Instruction {
            entry: entry.id(),
            instruction: index,
        };
        let receipt = match instruction {
            Instruction::OptionalSequence { .. }
            | Instruction::Jump { .. }
            | Instruction::ZoneOp(_)
            | Instruction::DrawCards(_)
            | Instruction::MutateObject(_)
            | Instruction::AdjustLife(_)
            | Instruction::DealDamage(_)
            | Instruction::MutatePlayer(_)
            | Instruction::ApplyContinuous(_)
            | Instruction::PromptChoice(_)
            | Instruction::BranchCondition { .. }
            | Instruction::ForEach { .. }
            | Instruction::ForEachPlayerQuery { .. }
            | Instruction::BindEnv { .. }
            | Instruction::SetObjectTag { .. }
            | Instruction::UpdateStateTrack { .. }
            | Instruction::SideDeckOp(_)
            | Instruction::ScheduleDelayedEventTrigger { .. }
            | Instruction::RepeatLoop(_)
            | Instruction::CreateTokens { .. }
            | Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. }
            | Instruction::FixedTargetClause(_)
            | Instruction::SearchLibrary { .. } => {
                return Err(EffectError::InconsistentProgram);
            }
            Instruction::StackOp(spec)
                if !spec.requires_stack_target() && !spec.is_interactive_copy_or_retarget() =>
            {
                return Err(EffectError::InconsistentProgram);
            }
            Instruction::StackOp(spec) => {
                use crate::toolbox::{CounterDestination, StackOpKind};
                match &spec.op {
                    StackOpKind::Counter { destination, .. } => {
                        let TargetRef::Stack(countered) = target else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        let view = before.view();
                        let target_type_set = match self
                            .window
                            .entries()
                            .iter()
                            .find(|candidate| candidate.id() == countered)
                            .map(|candidate| candidate.kind())
                        {
                            Some(StackKind::CardSpell(id)) => view
                                .evaluated
                                .get(*id)
                                .map(|properties| &properties.current_types),
                            Some(StackKind::SpellCopy { .. }) => {
                                self.stack_copiable_card_types(countered)
                            }
                            _ => None,
                        }
                        .cloned()
                        .unwrap_or_default();
                        let target_card_id = self
                            .window
                            .entries()
                            .iter()
                            .find(|candidate| candidate.id() == countered)
                            .and_then(|candidate| self.window.spell_object(candidate));
                        let target_lki = target_card_id
                            .and_then(|id| view.evaluated.get(id).cloned())
                            .map(Box::new);
                        let target_mv = self.entry_spell_mana_value(countered);
                        {
                            let results = &mut self
                                .resolution_cursor_mut()
                                .ok_or(EffectError::WrongResolutionFrame)?
                                .results;
                            results.counter_target_types = target_type_set;
                            results.counter_target_entry = Some(countered);
                            results.counter_target_card = target_card_id;
                            results.counter_target_lki = target_lki;
                            results.counter_target_mana_value = target_mv;
                        }
                        if self.spell_cannot_be_countered_by(countered, Some(&entry))? {
                            self.resolution_cursor_mut()
                                .ok_or(EffectError::WrongResolutionFrame)?
                                .results
                                .last_action_succeeded = false;
                            return Ok(());
                        }
                        if self
                            .window
                            .entries()
                            .iter()
                            .find(|candidate| candidate.id() == countered)
                            .is_some_and(|candidate| {
                                !matches!(
                                    candidate.kind(),
                                    StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                                )
                            })
                        {
                            let (window, exit) = self.window.counter_captured_entry(countered)?;
                            if exit.is_some() {
                                return Err(EffectError::InconsistentProgram);
                            }
                            self.window = window;
                            self.payloads.remove(&countered);
                            self.resolution_cursor_mut()
                                .ok_or(EffectError::WrongResolutionFrame)?
                                .results
                                .last_action_succeeded = true;
                            self.emit_from(
                                EventCause::CounterSpell {
                                    entry: entry.id(),
                                    instruction: index,
                                    target: countered,
                                },
                                &before,
                                None,
                                append,
                                |_, _, _| {
                                    Ok(vec![RulesOccurrence::AbilityCountered { entry: countered }])
                                },
                            )?;
                            return Ok(());
                        }
                        let controller = self
                            .window
                            .entries()
                            .iter()
                            .find(|spell| spell.id() == countered)
                            .ok_or(EffectError::InconsistentProgram)?
                            .controller();
                        let spliced = match self.payloads.get(&countered) {
                            Some(StackPayload::Instructions(payload)) => {
                                payload.spliced_cards.clone()
                            }
                            _ => Vec::new(),
                        };
                        let res = &mut self
                            .resolution_cursor_mut()
                            .ok_or(EffectError::WrongResolutionFrame)?
                            .results;
                        res.countered_spell_controller = Some((countered, controller));
                        if !spliced.is_empty() {
                            res.countered_spell_spliced_cards = spliced;
                        }
                        let temp_exile_countered = self.temporary_rules.iter().any(|active| {
                            let crate::program::TemporaryRuleKind::ExileReplacement {
                                filter,
                                trigger: crate::program::TemporaryExileTrigger::SpellResolves,
                                ..
                            } = &active.rule
                            else {
                                return false;
                            };
                            if !active.resolved_players.contains(&controller) {
                                return false;
                            }
                            match filter {
                                None => true,
                                Some(f) => match self
                                    .window
                                    .entries()
                                    .iter()
                                    .find(|spell| spell.id() == countered)
                                    .map(|spell| spell.kind())
                                {
                                    Some(StackKind::CardSpell(obj)) => {
                                        before.view().evaluated.get(*obj).is_some_and(|view| {
                                            self.matches_object_filter(
                                                *f,
                                                view,
                                                active.controller,
                                                active.source_object,
                                                &BTreeSet::new(),
                                                &before.view().evaluated,
                                            )
                                        })
                                    }
                                    _ => true,
                                },
                            }
                        });
                        let target_is_spell = self.window.entries().iter().any(|spell| {
                            spell.id() == countered
                                && matches!(
                                    spell.kind(),
                                    StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                                )
                        });
                        let counter_exile_play = if target_is_spell {
                            self.counter_spell_exile_play_controller(entry.controller())?
                        } else {
                            None
                        };
                        let mut dest = if counter_exile_play.is_some()
                            || matches!(destination, CounterDestination::Exile)
                            || temp_exile_countered
                        {
                            ObjectDestination::Exile
                        } else if let CounterDestination::Library { top } = *destination {
                            if top {
                                ObjectDestination::LibraryTop
                            } else {
                                ObjectDestination::LibraryBottom
                            }
                        } else if matches!(destination, CounterDestination::Hand) {
                            ObjectDestination::Hand
                        } else if matches!(
                            destination,
                            CounterDestination::BattlefieldUnderController
                        ) {
                            ObjectDestination::Battlefield {
                                controller: entry.controller(),
                            }
                        } else {
                            ObjectDestination::Graveyard
                        };
                        let mut shuffle_replaced_owner: Option<SeatId> = None;
                        if dest == ObjectDestination::Graveyard
                            && let Some(StackKind::CardSpell(countered_obj_id)) = self
                                .window
                                .entries()
                                .iter()
                                .find(|spell| spell.id() == countered)
                                .map(crate::stack_window::StackEntry::kind)
                                .cloned()
                        {
                            let rep_cause = EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            };
                            if let Ok(mut batch) = self.begin_zone_replacements(
                                zone_replacement::AuthorizedZoneBatch {
                                    cause: rep_cause,
                                    action: crate::program::ZoneActionKind::Countered,
                                    intents: vec![zone_replacement::ZoneMoveIntent {
                                        before: countered_obj_id,
                                        reason: ZoneReason::Countered,
                                    }],
                                },
                            ) && let Ok(None) = batch.progress(self.revision)
                                && let Ok(resolved_dest) = batch.destination(countered_obj_id)
                            {
                                match resolved_dest {
                                    crate::program::PublicZoneDestination::Command => {
                                        dest = ObjectDestination::Command;
                                    }
                                    crate::program::PublicZoneDestination::Exile => {
                                        dest = ObjectDestination::Exile;
                                    }
                                    crate::program::PublicZoneDestination::Graveyard => {
                                        dest = ObjectDestination::Graveyard;
                                    }
                                    crate::program::PublicZoneDestination::Hand => {
                                        dest = ObjectDestination::Hand;
                                    }
                                    crate::program::PublicZoneDestination::Battlefield => {
                                        if let Some(owner) = self
                                            .window
                                            .cards()
                                            .get(countered_obj_id)
                                            .map(GameObject::owner)
                                        {
                                            dest = ObjectDestination::Battlefield {
                                                controller: owner,
                                            };
                                        }
                                    }
                                    crate::program::PublicZoneDestination::Library => {
                                        match self.library_placement_for(&batch, countered_obj_id) {
                                            Some(
                                                crate::program::LibraryPlacement::Bottom
                                                | crate::program::LibraryPlacement::BottomRandom,
                                            ) => {
                                                dest = ObjectDestination::LibraryBottom;
                                            }
                                            Some(crate::program::LibraryPlacement::Top) => {
                                                dest = ObjectDestination::LibraryTop;
                                            }
                                            Some(crate::program::LibraryPlacement::FromTop(
                                                offset,
                                            )) => {
                                                dest = ObjectDestination::LibraryFromTop(offset);
                                            }
                                            None
                                            | Some(
                                                crate::program::LibraryPlacement::ChoiceTopOrBottom {
                                                    ..
                                                },
                                            ) => {
                                                dest = ObjectDestination::LibraryTop;
                                                shuffle_replaced_owner = self
                                                    .window
                                                    .cards()
                                                    .get(countered_obj_id)
                                                    .map(GameObject::owner);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let (window, exit) =
                            self.window.record_targeted_resolution_move_with_exit(
                                self.window.revision(),
                                choice.id,
                                dest,
                            )?;
                        self.window = window;
                        if let Some(play_ctrl) = counter_exile_play
                            && let crate::stack_window::StackExit::Object(movement) = &exit
                            && movement.after.zone() == ObjectZone::Exile
                        {
                            self.grant_exiled_free_play(play_ctrl, movement.after.id());
                        }
                        if let crate::stack_window::StackExit::Object(movement) = &exit
                            && movement.after.zone() == ObjectZone::Battlefield
                        {
                            let new_id = movement.after.id();
                            self.characteristics.register_battlefield_entry(new_id)?;
                            self.apply_battlefield_entry_replacements(&[new_id])?;
                        }
                        let cursor = self
                            .resolution_cursor_mut()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        cursor.results.last_action_succeeded = true;
                        if let crate::stack_window::StackExit::Object(movement) = &exit {
                            cursor.results.last_moved_objects = vec![movement.after.id()];
                            cursor.results.last_action_count = Some(1.into());
                        }
                        cause = EventCause::CounterSpell {
                            entry: entry.id(),
                            instruction: index,
                            target: countered,
                        };
                        if let Some(owner) = shuffle_replaced_owner {
                            self.pending_post_resolution_shuffles
                                .push_back((owner, cause.clone()));
                        }
                        InstructionCut::Exit {
                            exit,
                            reason: if counter_exile_play.is_some() {
                                ZoneReason::ExiledByEffect
                            } else {
                                ZoneReason::Countered
                            },
                        }
                    }
                    StackOpKind::GainControl => {
                        let TargetRef::Stack(spell) = target else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        let controller = entry.controller();
                        let previous = self.window.gain_spell_control(spell, controller)?;
                        if previous == controller {
                            return Ok(());
                        }
                        InstructionCut::Ready(RulesOccurrence::SpellControllerChanged {
                            entry: spell,
                            before: previous,
                            after: controller,
                        })
                    }
                    StackOpKind::Retarget {
                        single_target_only,
                        new_target,
                        new_target_player,
                        chooser,
                        suppress_trigger_source_name,
                        ..
                    } => {
                        let original = match spec.target {
                            crate::toolbox::StackTargetSelector::Bound(binding) => self
                                .resolution_cursor()
                                .and_then(|c| {
                                    c.env.target_stack_entries(binding).into_iter().next()
                                })
                                .ok_or(EffectError::InconsistentProgram)?,
                            crate::toolbox::StackTargetSelector::Source => self
                                .stack_entry_for_source(&entry)
                                .ok_or(EffectError::InconsistentProgram)?,
                            crate::toolbox::StackTargetSelector::Triggering => self
                                .triggering_stack_entry(entry.id())
                                .ok_or(EffectError::InconsistentProgram)?,
                            _ => {
                                let TargetRef::Stack(original) = target else {
                                    return Err(EffectError::InconsistentProgram);
                                };
                                original
                            }
                        };
                        let fixed_obj = new_target
                            .as_deref()
                            .filter(|q| !matches!(q, crate::toolbox::ObjectQuery::ZoneScan { .. }));
                        let (retarget_actor, changes) = if fixed_obj.is_some()
                            || new_target_player.is_some()
                        {
                            let Some(fixed_changes) = self.resolve_fixed_retarget(
                                &entry,
                                original,
                                *single_target_only,
                                fixed_obj,
                                new_target_player.as_deref(),
                            )?
                            else {
                                return Ok(());
                            };
                            (entry.controller(), fixed_changes)
                        } else {
                            let (actor, changes) =
                                copy_choice.ok_or(EffectError::CopyChoiceRequired)?;
                            let expected_actor = if let Some(rp) = chooser {
                                self.resolving_player_identity_at(*rp, self.resolution_cursor())?
                            } else if matches!(
                                spec.target,
                                crate::toolbox::StackTargetSelector::Bound(_)
                            ) {
                                self.window
                                    .entries()
                                    .iter()
                                    .find(|s| s.id() == original)
                                    .map(|s| s.controller())
                                    .unwrap_or(entry.controller())
                            } else {
                                entry.controller()
                            };
                            if actor != expected_actor {
                                return Err(EffectError::WrongChooser);
                            }
                            (actor, changes)
                        };
                        if changes.is_empty() {
                            return Ok(());
                        }
                        let subjects = |window: &crate::stack_window::StackWindow| -> Result<Vec<TargetChoice>, EffectError> {
                            Ok(window
                                .entries()
                                .iter()
                                .find(|s| s.id() == original)
                                .ok_or(EffectError::InconsistentProgram)?
                                .targets()
                                .targets()
                                .iter()
                                .map(|b| b.choice())
                                .collect())
                        };
                        let before = subjects(&self.window)?;
                        self.window.change_targets(original, changes)?;
                        let after = subjects(&self.window)?;
                        if before == after {
                            return Ok(());
                        }
                        InstructionCut::Ready(RulesOccurrence::StackTargetsChanged {
                            entry: original,
                            actor: retarget_actor,
                            before,
                            after,
                            suppress_source_name: suppress_trigger_source_name.clone(),
                        })
                    }
                    StackOpKind::Copy {
                        ability_mode: true,
                        copy_controller,
                        ..
                    } => {
                        let (actor, changes) =
                            copy_choice.ok_or(EffectError::CopyChoiceRequired)?;
                        let expected_controller = match copy_controller.as_ref() {
                            Some(selector) => {
                                let seats = self.eval_player_selector_at(
                                    entry.controller(),
                                    Some(&entry),
                                    selector,
                                    self.resolution_cursor(),
                                )?;
                                let [seat] = seats.as_slice() else {
                                    return Err(EffectError::InconsistentProgram);
                                };
                                *seat
                            }
                            None => entry.controller(),
                        };
                        if actor != expected_controller {
                            return Err(EffectError::WrongChooser);
                        }
                        let TargetRef::Stack(original) = target else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        let source = self
                            .window
                            .entries()
                            .iter()
                            .find(|s| s.id() == original)
                            .ok_or(EffectError::InconsistentProgram)?
                            .clone();
                        let payload = self
                            .payloads
                            .get(&original)
                            .cloned()
                            .ok_or(EffectError::InconsistentProgram)?;
                        InstructionCut::Ready(
                            self.create_ability_copy(&source, payload, actor, changes)?,
                        )
                    }
                    StackOpKind::Copy {
                        ability_mode: false,
                        copy_controller,
                        exceptions,
                        ..
                    } => {
                        let (actor, selected) =
                            copy_choice.ok_or(EffectError::CopyChoiceRequired)?;
                        let expected_controller = match copy_controller.as_ref() {
                            Some(selector) => {
                                let seats = self.eval_player_selector_at(
                                    entry.controller(),
                                    Some(&entry),
                                    selector,
                                    self.resolution_cursor(),
                                )?;
                                let [seat] = seats.as_slice() else {
                                    return Err(EffectError::InconsistentProgram);
                                };
                                *seat
                            }
                            None => entry.controller(),
                        };
                        if actor != expected_controller {
                            return Err(EffectError::WrongChooser);
                        }
                        let TargetRef::Stack(original) = target else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        let mut snapshot = self.capture_copy_source(original, 0.into())?;
                        snapshot.copy_exceptions = exceptions.clone();
                        InstructionCut::Ready(self.create_copy(&snapshot, actor, selected)?)
                    }
                    _ => return Err(EffectError::InconsistentProgram),
                }
            }
        };
        self.emit_from(
            cause,
            &before,
            None,
            append,
            |previous, current, controllers| {
                let occurrence = match receipt {
                    InstructionCut::Ready(value) => value,
                    InstructionCut::Exit { exit, reason } => {
                        exit_occurrence_at(previous, current, exit, reason, controllers)?
                    }
                };
                Ok(vec![occurrence])
            },
        )?;
        Ok(())
    }

    pub(super) fn materialize_resolved_parts(
        &self,
        entry: &crate::stack_window::StackEntry,
        parts: &crate::characteristics::ResolvedPartsSpec,
        locals: &BTreeMap<crate::program::CreatureTypeSlot, CreatureTypeId>,
        target_owner: SeatId,
        source_object: Option<ObjectId>,
    ) -> Result<crate::characteristics::ResolvedParts, EffectError> {
        let cursor = self.resolution_cursor();
        let chosen_color = cursor
            .and_then(|c| c.chosen_effect_color)
            .and_then(crate::characteristics::Color::from_mana);
        let chosen_basic_land_type = cursor
            .and_then(|c| c.results.chosen_basic_land_type)
            .and_then(crate::land::LandType::basic);
        let opponents = self.opponents_of(entry.controller())?;
        let subject_object = parts.0.iter().find_map(|spec| {
            if let crate::characteristics::ResolvedPartSpec::MustBlockSubject(subj) = spec {
                self.resolve_pass_c_move_subject(entry, *subj)
                    .ok()
                    .flatten()
            } else {
                None
            }
        });
        let expanded_storage: crate::characteristics::ResolvedPartsSpec;
        let effective_parts = if parts.0.iter().any(|p| {
            matches!(
                p,
                crate::characteristics::ResolvedPartSpec::InheritAbilitiesFrom { .. }
                    | crate::characteristics::ResolvedPartSpec::CannotAttackResolvingPlayer(_)
                    | crate::characteristics::ResolvedPartSpec::OnlyBlockedByFlyingOrBoundPile {
                        ..
                    }
                    | crate::characteristics::ResolvedPartSpec::DynamicProtection(
                        crate::characteristics::DynamicProtectionKind::ColorsOf(_)
                    )
            ) || matches!(
                p,
                crate::characteristics::ResolvedPartSpec::Abilities(change)
                    if change.grant_chosen_landwalk
                        == Some(crate::characteristics::ChosenLandwalkSource::SacrificedLandTypes)
            )
        }) {
            let evaluated = self.evaluated_characteristics()?;
            let mut out = Vec::with_capacity(parts.0.len());
            for part in &parts.0 {
                if let crate::characteristics::ResolvedPartSpec::Abilities(change) = part
                    && change.grant_chosen_landwalk
                        == Some(crate::characteristics::ChosenLandwalkSource::SacrificedLandTypes)
                {
                    let mut resolved = change.clone();
                    if let Some(crate::effects::StackPayload::Instructions(payload)) =
                        self.payloads.get(&entry.id())
                        && let Some(lki) = payload.sacrificed_lki.as_deref()
                    {
                        for &lt in &lki.current_land_subtypes {
                            if let Some(kw) =
                                crate::characteristics::ChosenLandwalkSource::keyword_for_land(lt)
                            {
                                resolved.granted_keywords.insert(kw);
                            }
                        }
                    }
                    resolved.grant_chosen_landwalk = None;
                    out.push(crate::characteristics::ResolvedPartSpec::Abilities(
                        resolved,
                    ));
                    continue;
                }
                if let crate::characteristics::ResolvedPartSpec::DynamicProtection(
                    crate::characteristics::DynamicProtectionKind::ColorsOf(query),
                ) = part
                {
                    let mut ab = crate::characteristics::AbilityChange::default();
                    let mut colors = std::collections::BTreeSet::new();
                    let ids =
                        self.eval_object_query_at(entry.controller(), Some(entry), query, cursor)?;
                    for id in ids {
                        if let Some(view) = evaluated.get(id) {
                            colors.extend(view.current_colors.iter().copied());
                        }
                    }
                    if colors.is_empty()
                        && matches!(query.as_ref(), crate::toolbox::ObjectQuery::TriggerSubject)
                        && let Some(trigger) = self
                            .execution_bindings(entry.id())
                            .and_then(|b| b.trigger.as_ref())
                    {
                        for cause in trigger.causes.members() {
                            match &cause.related {
                                crate::occurrence::TriggerRelated::SpellCast(cast) => {
                                    colors.extend(cast.spell().colors.iter().copied());
                                }
                                crate::occurrence::TriggerRelated::ZoneChange {
                                    before, ..
                                } => {
                                    colors.extend(before.colors.iter().copied());
                                }
                                _ => {}
                            }
                        }
                    }
                    for color in colors {
                        let kw = match color {
                            crate::characteristics::Color::White => {
                                crate::characteristics::KeywordAbility::ProtectionFromWhite
                            }
                            crate::characteristics::Color::Blue => {
                                crate::characteristics::KeywordAbility::ProtectionFromBlue
                            }
                            crate::characteristics::Color::Black => {
                                crate::characteristics::KeywordAbility::ProtectionFromBlack
                            }
                            crate::characteristics::Color::Red => {
                                crate::characteristics::KeywordAbility::ProtectionFromRed
                            }
                            crate::characteristics::Color::Green => {
                                crate::characteristics::KeywordAbility::ProtectionFromGreen
                            }
                        };
                        ab.granted_keywords.insert(kw);
                    }
                    out.push(crate::characteristics::ResolvedPartSpec::Abilities(ab));
                    continue;
                }
                if let crate::characteristics::ResolvedPartSpec::CannotAttackResolvingPlayer(rp) =
                    part
                {
                    if let Ok(seat) = self.resolving_player_identity_at(*rp, cursor) {
                        out.push(
                            crate::characteristics::ResolvedPartSpec::BlockingRestriction(
                                crate::characteristics::BlockingRestriction::CannotAttackPlayer(
                                    seat,
                                ),
                            ),
                        );
                    }
                    continue;
                }
                if let crate::characteristics::ResolvedPartSpec::OnlyBlockedByFlyingOrBoundPile {
                    tag_id,
                    choice_binding,
                } = part
                {
                    if let Some(pile_index) =
                        cursor.and_then(|c| c.env.option_index(*choice_binding))
                    {
                        let key = crate::toolbox::TagKey::Partition(*tag_id);
                        let expected =
                            crate::toolbox::TagValue::Int(RulesInteger::from(i64::from(pile_index)));
                        let allowed: BTreeSet<ObjectId> = self
                            .window
                            .cards()
                            .iter()
                            .filter(|obj| {
                                obj.zone() == ObjectZone::Battlefield
                                    && self.object_tags.get(obj.id(), &key) == Some(&expected)
                            })
                            .map(crate::object_identity::GameObject::id)
                            .collect();
                        out.push(
                            crate::characteristics::ResolvedPartSpec::BlockingRestriction(
                                crate::characteristics::BlockingRestriction::OnlyBlockedByFlyingOrObjects(
                                    allowed,
                                ),
                            ),
                        );
                    }
                    continue;
                }
                if let crate::characteristics::ResolvedPartSpec::InheritAbilitiesFrom {
                    donor,
                    scope,
                } = part
                {
                    let donor_ids =
                        self.eval_object_query_at(entry.controller(), Some(entry), donor, cursor)?;
                    for donor_id in donor_ids {
                        let Some(donor_prog) = evaluated
                            .get(donor_id)
                            .map(|v| &v.printed_text)
                            .map(|pt| {
                                (
                                    pt.activated.clone(),
                                    pt.activation_tables.clone(),
                                    pt.mana.clone(),
                                    pt.triggered.clone(),
                                )
                            })
                            .or_else(|| {
                                self.copiable_program(donor_id).map(|p| {
                                    (
                                        p.activated.clone(),
                                        p.activation_tables.clone(),
                                        p.mana.clone(),
                                        p.triggered.clone(),
                                    )
                                })
                            })
                        else {
                            continue;
                        };
                        let (activated, tables, mana_abs, triggered) = donor_prog;
                        let include_activated = !matches!(
                            scope,
                            crate::characteristics::InheritAbilityScope::LoyaltyOnly
                                | crate::characteristics::InheritAbilityScope::TriggeredOnly
                        );
                        let include_loyalty = !matches!(
                            scope,
                            crate::characteristics::InheritAbilityScope::ActivatedExceptLoyalty
                                | crate::characteristics::InheritAbilityScope::TriggeredOnly
                        );
                        let include_triggered = matches!(
                            scope,
                            crate::characteristics::InheritAbilityScope::ActivatedAndTriggered
                                | crate::characteristics::InheritAbilityScope::TriggeredOnly
                        );
                        if include_activated {
                            for mut ab in activated {
                                let ab_id = ab.id;
                                if let Some(&loyalty_delta) = tables.loyalty_costs.get(&ab_id) {
                                    if !include_loyalty {
                                        continue;
                                    }
                                    let var_loyalty =
                                        tables.variable_loyalty_costs.contains(&ab_id);
                                    ab.id = crate::activated::ActivatedAbilityId(0);
                                    out.push(
                                        crate::characteristics::ResolvedPartSpec::GrantLoyalty {
                                            ability: Box::new(ab),
                                            loyalty: if var_loyalty {
                                                None
                                            } else {
                                                Some(loyalty_delta)
                                            },
                                            variable_loyalty: var_loyalty,
                                        },
                                    );
                                    continue;
                                }
                                let restriction = tables.restrictions.get(&ab_id).cloned();
                                let extra_costs =
                                    tables.extra_costs.get(&ab_id).cloned().unwrap_or_default();
                                let hybrid_symbols = tables
                                    .hybrid_symbols
                                    .get(&ab_id)
                                    .cloned()
                                    .unwrap_or_default();
                                let cost_reduction = tables.cost_reductions.get(&ab_id).cloned();
                                ab.id = crate::activated::ActivatedAbilityId(0);
                                if restriction.is_some()
                                    || !extra_costs.is_empty()
                                    || !hybrid_symbols.is_empty()
                                    || cost_reduction.is_some()
                                {
                                    out.push(
                                        crate::characteristics::ResolvedPartSpec::GrantActivatedRestricted {
                                            ability: Box::new(ab),
                                            restriction: restriction.map(Box::new),
                                            extra_costs,
                                            hybrid_symbols,
                                            cost_reduction: cost_reduction.map(Box::new),
                                        },
                                    );
                                } else {
                                    out.push(
                                        crate::characteristics::ResolvedPartSpec::GrantActivated(
                                            Box::new(ab),
                                        ),
                                    );
                                }
                            }
                            for ma in mana_abs {
                                out.push(crate::characteristics::ResolvedPartSpec::GrantMana(
                                    Box::new(ma.output),
                                ));
                            }
                        }
                        if include_triggered {
                            for trig in triggered {
                                out.push(crate::characteristics::ResolvedPartSpec::GrantTrigger(
                                    Box::new(trig),
                                ));
                            }
                        }
                    }
                } else {
                    out.push(part.clone());
                }
            }
            expanded_storage = crate::characteristics::ResolvedPartsSpec(out);
            &expanded_storage
        } else {
            parts
        };
        Ok(effective_parts.materialize_full(
            locals,
            entry.controller(),
            target_owner,
            source_object,
            chosen_color,
            chosen_basic_land_type,
            &opponents,
            subject_object,
            self.resolution_cursor().map(|c| &c.env),
            |expr| {
                self.resolve_value_expr(entry.controller(), expr)
                    .map_err(|_| {
                        crate::characteristics::CharacteristicInvariantError::NoEligibleComponent
                    })
            },
        )?)
    }
}
