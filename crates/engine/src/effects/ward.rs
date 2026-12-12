//! Ward retains the exact opposing entry and payer even if the permanent leaves.
use super::*;
use crate::occurrence::{EventCause, RulesOccurrence, TriggerRelated, ZoneReason};
use crate::program::{ObjectFilter, TriggerEvent};

impl EffectWindow {
    pub(super) fn permanent_target_events(
        &self,
        id: StackEntryId,
        current: &EvaluatedCharacteristics,
    ) -> Result<Vec<RulesOccurrence>, EffectError> {
        let entry = self
            .window
            .entries()
            .iter()
            .find(|s| s.id() == id)
            .ok_or(EffectError::InconsistentProgram)?;
        let is_spell = matches!(
            entry.kind(),
            StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
        );
        let instant_or_sorcery = self.stack_copiable_card_types(id).is_some_and(|types| {
            crate::program::SpellFilter::instant_or_sorcery().matches_card_types(types)
        });
        let mut objects = BTreeSet::new();
        let mut players = BTreeSet::new();
        for target in entry.targets().targets() {
            match target.choice().target {
                TargetRef::Player(player) => {
                    players.insert(player);
                }
                TargetRef::Object(object) => {
                    let Some(sheet) = current.get(object) else {
                        continue;
                    };
                    let Some(controller) = sheet.controller else {
                        continue;
                    };
                    if sheet.zone != ObjectZone::Battlefield {
                        continue;
                    }
                    let excluded = BTreeSet::new();
                    let has_targeted_watcher = current.objects.values().any(|watcher| {
                        watcher.zone == ObjectZone::Battlefield
                            && watcher
                                .printed_text
                                .triggered
                                .iter()
                                .filter(|ability| watcher.abilities.triggered.contains(&ability.id))
                                .chain(watcher.granted_triggers.values().flatten())
                                .any(|ability| {
                                    struct TargetedMatchCtx<'a> {
                                        this: &'a EffectWindow,
                                        watcher: &'a crate::characteristics::ObjectCharacteristics,
                                        controller: SeatId,
                                        entry: &'a crate::stack_window::StackEntry,
                                        is_spell: bool,
                                        instant_or_sorcery: bool,
                                        object: ObjectId,
                                        sheet: &'a crate::characteristics::ObjectCharacteristics,
                                        excluded: &'a BTreeSet<CreatureTypeId>,
                                        current: &'a crate::characteristics::EvaluatedCharacteristics,
                                    }
                                    fn matches_targeted_event(
                                        ctx: &TargetedMatchCtx<'_>,
                                        event: &TriggerEvent,
                                    ) -> bool {
                                        match event {
                                            TriggerEvent::AnyOf(events) => events
                                                .iter()
                                                .any(|sub| matches_targeted_event(ctx, sub)),
                                            TriggerEvent::PlayerAction {
                                                action:
                                                    crate::program::PlayerTriggerAction::CommittedCrime,
                                                ..
                                            } => ctx.controller != ctx.entry.controller(),
                                            TriggerEvent::Targeted {
                                                subject,
                                                by_opponent,
                                                source_kind,
                                                ..
                                            } => {
                                                if *by_opponent
                                                    && ctx.controller == ctx.entry.controller()
                                                {
                                                    return false;
                                                }
                                                match source_kind {
                                                    crate::program::TargetSourceKind::Any => {}
                                                    crate::program::TargetSourceKind::SpellOnly
                                                    | crate::program::TargetSourceKind::AuraSpell => {
                                                        if !ctx.is_spell {
                                                            return false;
                                                        }
                                                    }
                                                    crate::program::TargetSourceKind::InstantOrSorcery => {
                                                        if !ctx.instant_or_sorcery {
                                                            return false;
                                                        }
                                                    }
                                                    crate::program::TargetSourceKind::AbilityOnly
                                                    | crate::program::TargetSourceKind::BackupAbility => {
                                                        if ctx.is_spell {
                                                            return false;
                                                        }
                                                    }
                                                }
                                                if *subject == ObjectFilter::self_object() {
                                                    ctx.watcher.object == ctx.object
                                                } else if *subject
                                                    == ObjectFilter::any().attached_to_self()
                                                {
                                                    ctx.watcher.attached_to
                                                        == Some(TargetRef::Object(ctx.object))
                                                } else if let Some(watcher_ctrl) =
                                                    ctx.watcher.controller
                                                {
                                                    ctx.this.matches_object_filter(
                                                        *subject,
                                                        ctx.sheet,
                                                        watcher_ctrl,
                                                        Some(ctx.watcher.object),
                                                        ctx.excluded,
                                                        ctx.current,
                                                    )
                                                } else {
                                                    false
                                                }
                                            }
                                            _ => false,
                                        }
                                    }
                                    let ctx = TargetedMatchCtx {
                                        this: self,
                                        watcher,
                                        controller,
                                        entry,
                                        is_spell,
                                        instant_or_sorcery,
                                        object,
                                        sheet,
                                        excluded: &excluded,
                                        current,
                                    };
                                    matches_targeted_event(&ctx, &ability.condition.event)
                                })
                    });
                    if has_targeted_watcher {
                        objects.insert(object);
                    }
                }
                TargetRef::Stack(_) => {}
            }
        }
        let mut out: Vec<RulesOccurrence> = objects
            .into_iter()
            .map(|object| RulesOccurrence::PermanentTargeted {
                object,
                entry: id,
                controller: entry.controller(),
                instant_or_sorcery,
            })
            .collect();
        out.extend(
            players
                .into_iter()
                .map(|player| RulesOccurrence::PlayerTargeted {
                    player,
                    entry: id,
                    controller: entry.controller(),
                    spell: is_spell,
                    instant_or_sorcery,
                }),
        );
        Ok(out)
    }

    pub(super) fn counter_ward_source(
        &mut self,
        ward: StackEntryId,
        index: usize,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let binding = self
            .execution_bindings(ward)
            .and_then(|b| b.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        let [member] = binding.causes.members() else {
            return Err(EffectError::InconsistentProgram);
        };
        let TriggerRelated::TargetingEntry(target) = member.related else {
            return Err(EffectError::InconsistentProgram);
        };
        let _ = self.counter_captured_stack_entry(ward, index, target, append)?;
        Ok(())
    }

    pub(super) fn counter_triggering_stack_object(
        &mut self,
        entry: StackEntryId,
        index: usize,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let binding = self
            .execution_bindings(entry)
            .and_then(|b| b.trigger.as_ref())
            .ok_or(EffectError::InconsistentProgram)?;
        let Some(member) = binding.causes.members().first() else {
            return Err(EffectError::InconsistentProgram);
        };
        let target = match &member.related {
            TriggerRelated::TargetingEntry(target)
            | TriggerRelated::SpellCopied { entry: target, .. } => *target,
            TriggerRelated::SpellCast(cast) => cast.entry(),
            _ => return Err(EffectError::InconsistentProgram),
        };
        let countered = self.counter_captured_stack_entry(entry, index, target, append)?;
        self.resolution_cursor_mut()
            .ok_or(EffectError::WrongResolutionFrame)?
            .results
            .last_action_succeeded = countered;
        Ok(())
    }

    pub(super) fn counter_captured_stack_entry(
        &mut self,
        source_entry: StackEntryId,
        index: usize,
        target: StackEntryId,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        if !self.window.entries().iter().any(|s| s.id() == target) {
            return Ok(false);
        }
        let countering = self
            .window
            .entries()
            .iter()
            .chain(self.window.resolving())
            .find(|s| s.id() == source_entry);
        if self.spell_cannot_be_countered_by(target, countering)? {
            return Ok(false);
        }
        let target_is_spell = self.window.entries().iter().any(|s| {
            s.id() == target
                && matches!(
                    s.kind(),
                    crate::stack_window::StackKind::CardSpell(_)
                        | crate::stack_window::StackKind::SpellCopy { .. }
                )
        });
        let counter_exile_play = if target_is_spell
            && let Some(countering_ctrl) =
                countering.map(crate::stack_window::StackEntry::controller)
        {
            self.counter_spell_exile_play_controller(countering_ctrl)?
        } else {
            None
        };
        let previous = self.rules_snapshot(None)?;
        let (window, exit) = if counter_exile_play.is_some() {
            self.window
                .counter_captured_entry_to(target, ObjectDestination::Exile)?
        } else {
            self.window.counter_captured_entry(target)?
        };
        self.window = window;
        self.payloads.remove(&target);
        if let Some(play_ctrl) = counter_exile_play
            && let Some(crate::stack_window::StackExit::Object(movement)) = &exit
            && movement.after.zone() == ObjectZone::Exile
        {
            self.grant_exiled_free_play(play_ctrl, movement.after.id());
        }
        let reason = if counter_exile_play.is_some() {
            ZoneReason::ExiledByEffect
        } else {
            ZoneReason::Countered
        };
        self.emit_from(
            EventCause::CounterSpell {
                entry: source_entry,
                instruction: index,
                target,
            },
            &previous,
            None,
            append,
            |before, after, controllers| {
                Ok(vec![match exit {
                    Some(exit) => super::occurrence_flow::exit_occurrence_at(
                        before,
                        after,
                        exit,
                        reason,
                        controllers,
                    )?,
                    None => RulesOccurrence::AbilityCountered { entry: target },
                }])
            },
        )?;
        Ok(true)
    }
}
