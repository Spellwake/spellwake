use super::super::progress_rules::{RuleStepContext, StepOutcome};
use super::super::*;
use crate::occurrence::{EventCause, TriggerRelated};
use crate::{
    program::{AffectedPlayers, StackCopyTarget},
    stack_window::StackEntry,
    toolbox::{PlayerSelector, StackOpKind, StackOpSpec, StackTargetSelector},
};
use std::collections::BTreeSet;

impl EffectWindow {
    pub(super) fn execute_non_targeted_stack_op(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &StackOpSpec,
    ) -> Result<StepOutcome, EffectError> {
        match (&spec.target, &spec.op) {
            (
                StackTargetSelector::Triggering,
                StackOpKind::Counter {
                    ward_source: true, ..
                },
            ) => {
                self.counter_ward_source(entry.id(), index, ctx.append)?;
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (StackTargetSelector::Triggering, StackOpKind::Counter { .. }) => {
                self.counter_triggering_stack_object(entry.id(), index, ctx.append)?;
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::Triggering,
                StackOpKind::Retarget {
                    single_target_only,
                    new_target: Some(query),
                    ..
                },
            ) if !matches!(query.as_ref(), crate::toolbox::ObjectQuery::ZoneScan { .. }) => {
                let target_id = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|m| match &m.related {
                        TriggerRelated::TargetingEntry(id)
                        | TriggerRelated::SpellCopied { entry: id, .. } => Some(*id),
                        TriggerRelated::SpellCast(cast) => Some(cast.entry()),
                        _ => None,
                    });
                let mut changed = false;
                if let Some(original) = target_id
                    && let Some(changes) = self.resolve_fixed_retarget(
                        entry,
                        original,
                        *single_target_only,
                        Some(query),
                        None,
                    )?
                {
                    let before_targets: Vec<TargetChoice> = self
                        .window
                        .entries()
                        .iter()
                        .find(|s| s.id() == original)
                        .map(|s| s.targets().targets().iter().map(|b| b.choice()).collect())
                        .unwrap_or_default();
                    let before_snap = self.rules_snapshot(None)?;
                    self.window.change_targets(original, changes)?;
                    let after_targets: Vec<TargetChoice> = self
                        .window
                        .entries()
                        .iter()
                        .find(|s| s.id() == original)
                        .map(|s| s.targets().targets().iter().map(|b| b.choice()).collect())
                        .unwrap_or_default();
                    if before_targets != after_targets {
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before_snap,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![
                                    crate::occurrence::RulesOccurrence::StackTargetsChanged {
                                        entry: original,
                                        before: before_targets.clone(),
                                        after: after_targets.clone(),
                                    },
                                ])
                            },
                        )?;
                        changed = true;
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = changed;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from(if changed { 1 } else { 0 }));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (StackTargetSelector::Bound(binding), StackOpKind::Counter { .. }) => {
                let target_ids = self
                    .resolution_cursor()
                    .map(|c| c.env.target_stack_entries(*binding))
                    .unwrap_or_default();
                let mut countered_count = 0usize;
                for target_id in target_ids {
                    if target_id != entry.id()
                        && self.counter_captured_stack_entry(
                            entry.id(),
                            index,
                            target_id,
                            ctx.append,
                        )?
                    {
                        countered_count += 1;
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = countered_count > 0;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(countered_count));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::Matching {
                    filter,
                    include_spells,
                    include_abilities,
                    opponents_only,
                    controlled_only,
                },
                StackOpKind::Counter { .. },
            ) => {
                let evaluated = self.evaluated_characteristics()?;
                let resolver = entry.controller();
                let candidates: Vec<StackEntryId> = self
                    .window
                    .entries()
                    .iter()
                    .rev()
                    .filter(|s| s.id() != entry.id())
                    .filter(|s| !*opponents_only || s.controller() != resolver)
                    .filter(|s| !*controlled_only || s.controller() == resolver)
                    .filter(|s| match s.kind() {
                        StackKind::CardSpell(obj_id) => {
                            if !*include_spells {
                                return false;
                            }
                            match filter.as_deref() {
                                None => true,
                                Some(sf) => evaluated.get(*obj_id).is_some_and(|view| {
                                    self.matches_object_filter(
                                        sf.object,
                                        view,
                                        resolver,
                                        None,
                                        &BTreeSet::new(),
                                        &evaluated,
                                    )
                                }),
                            }
                        }
                        StackKind::SpellCopy { .. } => *include_spells && filter.is_none(),
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => {
                            if !*include_abilities {
                                return false;
                            }
                            match filter.as_deref() {
                                None => true,
                                Some(sf) => evaluated.get(source.id()).is_some_and(|view| {
                                    self.matches_object_filter(
                                        sf.object,
                                        view,
                                        resolver,
                                        None,
                                        &BTreeSet::new(),
                                        &evaluated,
                                    )
                                }),
                            }
                        }
                        StackKind::Speed
                        | StackKind::Monarch
                        | StackKind::DelayedCopy { .. }
                        | StackKind::Emblem { .. } => *include_abilities && filter.is_none(),
                    })
                    .map(|s| s.id())
                    .collect();
                let mut countered_count = 0usize;
                for target_id in candidates {
                    if self.counter_captured_stack_entry(
                        entry.id(),
                        index,
                        target_id,
                        ctx.append,
                    )? {
                        countered_count += 1;
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = countered_count > 0;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(countered_count));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::Source,
                StackOpKind::Retarget {
                    single_target_only,
                    new_target,
                    ..
                },
            ) => {
                let source_obj = match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                };
                let target_id = source_obj.and_then(|obj_id| {
                    self.window
                        .entries()
                        .iter()
                        .find(|s| matches!(s.kind(), StackKind::CardSpell(cid) if *cid == obj_id))
                        .map(|s| s.id())
                });
                let mut changed = false;
                if let Some(original) = target_id
                    && let Some(query) = new_target.as_deref()
                    && !matches!(query, crate::toolbox::ObjectQuery::ZoneScan { .. })
                    && let Some(changes) = self.resolve_fixed_retarget(
                        entry,
                        original,
                        *single_target_only,
                        Some(query),
                        None,
                    )?
                {
                    let before_targets: Vec<TargetChoice> = self
                        .window
                        .entries()
                        .iter()
                        .find(|s| s.id() == original)
                        .map(|s| s.targets().targets().iter().map(|b| b.choice()).collect())
                        .unwrap_or_default();
                    let before_snap = self.rules_snapshot(None)?;
                    self.window.change_targets(original, changes)?;
                    let after_targets: Vec<TargetChoice> = self
                        .window
                        .entries()
                        .iter()
                        .find(|s| s.id() == original)
                        .map(|s| s.targets().targets().iter().map(|b| b.choice()).collect())
                        .unwrap_or_default();
                    if before_targets != after_targets {
                        changed = true;
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before_snap,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![
                                    crate::occurrence::RulesOccurrence::StackTargetsChanged {
                                        entry: original,
                                        before: before_targets.clone(),
                                        after: after_targets.clone(),
                                    },
                                ])
                            },
                        )?;
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = changed;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(usize::from(changed)));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::Targeted | StackTargetSelector::Triggering,
                StackOpKind::RetargetAtRandom {
                    exclude_controller_and_controlled,
                    include_recent_copies,
                    single_target_only,
                },
            ) => {
                let mut entry_ids: Vec<StackEntryId> = Vec::new();
                if matches!(spec.target, StackTargetSelector::Triggering) {
                    if let Some(orig_id) = self
                        .execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|m| match &m.related {
                            TriggerRelated::TargetingEntry(id) => Some(*id),
                            TriggerRelated::SpellCast(cast) => Some(cast.entry()),
                            TriggerRelated::SpellCopied { entry: id, .. } => Some(*id),
                            _ => None,
                        })
                    {
                        entry_ids.push(orig_id);
                    }
                } else if let Ok(bound) = self.instruction_target(entry)
                    && let TargetRef::Stack(orig_id) = bound.choice().target
                {
                    entry_ids.push(orig_id);
                }
                if *include_recent_copies && let Some(cursor) = self.resolution_cursor() {
                    for &copy_id in &cursor.results.copied_stack_entries_this_resolution {
                        if !entry_ids.contains(&copy_id) {
                            entry_ids.push(copy_id);
                        }
                    }
                }
                let mut changed_count = 0usize;
                for target_id in entry_ids {
                    let Some(target_entry) = self
                        .window
                        .entries()
                        .iter()
                        .find(|s| s.id() == target_id)
                        .cloned()
                    else {
                        continue;
                    };
                    let bound_targets = target_entry.targets().targets();
                    if bound_targets.is_empty() || (*single_target_only && bound_targets.len() != 1)
                    {
                        continue;
                    }
                    let evaluated = self.evaluated_characteristics()?;
                    let source = self.spell_or_ability_source(&target_entry, &evaluated);
                    let mut new_choices: Vec<TargetChoice> =
                        bound_targets.iter().map(|b| b.choice()).collect();
                    let mut any_slot_chosen = false;
                    let mut seed = self.revision
                        ^ u64::from(entry.controller().0).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        ^ (changed_count as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    for (slot_idx, bound) in bound_targets.iter().enumerate() {
                        let current = bound.choice();
                        let mut legal: Vec<TargetRef> = Vec::new();
                        for &seat in self.window.participants() {
                            if *exclude_controller_and_controlled && seat == entry.controller() {
                                continue;
                            }
                            let proposed = TargetChoice {
                                target: TargetRef::Player(seat),
                                ..current
                            };
                            if self.existing_entry_target_legal_with_primary(
                                &target_entry,
                                proposed,
                                &evaluated,
                                &source,
                                None,
                            )? {
                                legal.push(TargetRef::Player(seat));
                            }
                        }
                        for (&obj_id, obj_view) in &evaluated.objects {
                            if *exclude_controller_and_controlled
                                && obj_view.zone == ObjectZone::Battlefield
                                && obj_view.controller == Some(entry.controller())
                            {
                                continue;
                            }
                            let proposed = TargetChoice {
                                target: TargetRef::Object(obj_id),
                                ..current
                            };
                            if self.existing_entry_target_legal_with_primary(
                                &target_entry,
                                proposed,
                                &evaluated,
                                &source,
                                None,
                            )? {
                                legal.push(TargetRef::Object(obj_id));
                            }
                        }
                        if !legal.is_empty() {
                            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                            let pick = usize::try_from(seed % (legal.len() as u64)).unwrap_or(0);
                            new_choices[slot_idx].target = legal[pick];
                            any_slot_chosen = true;
                        }
                    }
                    if any_slot_chosen {
                        let before_targets: Vec<TargetChoice> =
                            bound_targets.iter().map(|b| b.choice()).collect();
                        let before_snap = self.rules_snapshot(None)?;
                        self.window.change_targets(target_id, new_choices)?;
                        let after_targets: Vec<TargetChoice> = self
                            .window
                            .entries()
                            .iter()
                            .find(|s| s.id() == target_id)
                            .map(|s| s.targets().targets().iter().map(|b| b.choice()).collect())
                            .unwrap_or_default();
                        if before_targets != after_targets {
                            changed_count += 1;
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before_snap,
                                None,
                                ctx.append,
                                |_, _, _| {
                                    Ok(vec![
                                        crate::occurrence::RulesOccurrence::StackTargetsChanged {
                                            entry: target_id,
                                            before: before_targets.clone(),
                                            after: after_targets.clone(),
                                        },
                                    ])
                                },
                            )?;
                        }
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = changed_count > 0;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(changed_count));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::CopyTarget(copy_target),
                StackOpKind::Copy {
                    count,
                    may_choose_new_targets,
                    interactive_retarget,
                    ability_mode,
                    copy_controller,
                    exceptions,
                    forced_target,
                    forced_target_player,
                },
            ) => {
                if *interactive_retarget
                    && *may_choose_new_targets
                    && !*ability_mode
                    && copy_controller.is_none()
                    && self.copy_run(entry.id()).is_some()
                {
                    if self.progress_copy_run(entry, index, ctx.append)? {
                        return Ok(StepOutcome::Pending(
                            crate::effects::EffectDecision::CopyTargets(
                                self.copy_resolution_frame()?,
                            ),
                        ));
                    }
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = true;
                        cursor.results.last_action_count = Some(RulesInteger::from(1));
                    }
                    return Ok(StepOutcome::Continue);
                }
                let copies = self
                    .resolve_value_expr(entry.controller(), count)?
                    .max(0.into())
                    .to_usize()
                    .unwrap_or(0)
                    .min(64);
                let target_entry_ids: Vec<StackEntryId> = match copy_target {
                    StackCopyTarget::ResolvingSpell => vec![entry.id()],
                    StackCopyTarget::CastThisResolution => self
                        .resolution_cursor()
                        .map(|c| c.results.cast_stack_entries_this_resolution.clone())
                        .unwrap_or_default(),
                    StackCopyTarget::TargetSpell
                    | StackCopyTarget::TargetAbility
                    | StackCopyTarget::TargetSpellOrAbility => self
                        .instruction_target(entry)
                        .ok()
                        .and_then(|bound| match bound.choice().target {
                            TargetRef::Stack(id) => Some(id),
                            _ => None,
                        })
                        .into_iter()
                        .collect(),
                    StackCopyTarget::TriggeringSpell | StackCopyTarget::TriggeringAbility => self
                        .execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|member| match &member.related {
                            TriggerRelated::SpellCast(cast) => Some(cast.entry()),
                            TriggerRelated::TargetingEntry(id)
                            | TriggerRelated::SpellCopied { entry: id, .. } => Some(*id),
                            TriggerRelated::ManaSource(src_id) => self
                                .window
                                .entries()
                                .iter()
                                .rev()
                                .find(|e| {
                                    e.id() != entry.id()
                                        && matches!(
                                            e.kind(),
                                            StackKind::ActivatedAbility { source }
                                                if source.id() == *src_id
                                        )
                                })
                                .map(StackEntry::id),
                            _ => None,
                        })
                        .filter(|&id| id != entry.id())
                        .into_iter()
                        .collect(),
                };
                let mut created_count = 0usize;
                let single_target = target_entry_ids.len() == 1;
                for target_id in target_entry_ids {
                    if copies == 0 {
                        break;
                    }
                    let Some(target_entry) = self
                        .window
                        .entries()
                        .iter()
                        .chain(self.window.resolving())
                        .find(|e| e.id() == target_id)
                        .cloned()
                    else {
                        continue;
                    };
                    let is_spell = matches!(
                        target_entry.kind(),
                        StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                    );
                    let copy_prohibited = target_entry.cannot_be_copied
                        || (is_spell
                            && self
                                .window
                                .spell_object(&target_entry)
                                .and_then(|obj| self.copiable_program(obj))
                                .is_some_and(|program| program.cannot_be_copied));
                    if single_target
                        && !copy_prohibited
                        && *interactive_retarget
                        && *may_choose_new_targets
                        && !*ability_mode
                        && copy_controller.is_none()
                        && is_spell
                        && !target_entry.targets().targets().is_empty()
                        && let Ok(mut copy_src) = self.capture_copy_source(target_id, 0.into())
                    {
                        let effective_copies = self.copy_spell_count(entry.controller(), copies)?;
                        if effective_copies == 0 {
                            return Ok(StepOutcome::Continue);
                        }
                        copy_src.copy_exceptions = exceptions.clone();
                        self.start_copy_run(entry.id(), copy_src, effective_copies)?;
                        if self.progress_copy_run(entry, index, ctx.append)? {
                            return Ok(StepOutcome::Pending(
                                crate::effects::EffectDecision::CopyTargets(
                                    self.copy_resolution_frame()?,
                                ),
                            ));
                        }
                        if let Some(cursor) = self.resolution_cursor_mut() {
                            cursor.results.last_action_succeeded = true;
                            cursor.results.last_action_count =
                                Some(RulesInteger::from_usize(effective_copies));
                        }
                        return Ok(StepOutcome::Continue);
                    }
                    if !copy_prohibited {
                        let copy_controllers: Vec<SeatId> = match copy_controller {
                            Some(PlayerSelector::Group(AffectedPlayers::EachOtherPlayer))
                                if matches!(
                                    copy_target,
                                    StackCopyTarget::TriggeringSpell
                                        | StackCopyTarget::TriggeringAbility
                                ) =>
                            {
                                let caster = target_entry.controller();
                                self.window
                                    .apnap_players()?
                                    .filter(|&seat| seat != caster)
                                    .collect()
                            }
                            Some(selector) => {
                                let resolved: BTreeSet<SeatId> = self
                                    .eval_player_selector_at(
                                        entry.controller(),
                                        Some(entry),
                                        selector,
                                        self.resolution_cursor(),
                                    )?
                                    .into_iter()
                                    .collect();
                                self.window
                                    .apnap_players()?
                                    .filter(|seat| resolved.contains(seat))
                                    .collect()
                            }
                            None => vec![entry.controller()],
                        };
                        'copy_seats: for copy_seat in copy_controllers {
                            let effective_copies = if is_spell {
                                self.copy_spell_count(copy_seat, copies)?
                            } else {
                                copies
                            };
                            for _ in 0..effective_copies {
                                let changes =
                                    if forced_target.is_some() || forced_target_player.is_some() {
                                        self.resolve_fixed_retarget(
                                            entry,
                                            target_id,
                                            false,
                                            forced_target.as_deref(),
                                            forced_target_player.as_ref(),
                                        )?
                                        .unwrap_or_default()
                                    } else {
                                        vec![]
                                    };
                                let before = self.rules_snapshot(None)?;
                                let occ = if is_spell {
                                    let Ok(mut copy_src) =
                                        self.capture_copy_source(target_id, 0.into())
                                    else {
                                        break 'copy_seats;
                                    };
                                    copy_src.copy_exceptions = exceptions.clone();
                                    self.create_copy(&copy_src, copy_seat, changes)?
                                } else if let Some(payload) = self.payloads.get(&target_id).cloned()
                                {
                                    self.create_ability_copy(
                                        &target_entry,
                                        payload,
                                        copy_seat,
                                        changes,
                                    )?
                                } else {
                                    break 'copy_seats;
                                };
                                self.emit_from(
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    &before,
                                    None,
                                    ctx.append,
                                    |_, _, _| Ok(vec![occ]),
                                )?;
                                if let Some(copy_id) =
                                    self.window.entries().last().map(StackEntry::id)
                                    && let Some(cursor) = self.resolution_cursor_mut()
                                {
                                    cursor
                                        .results
                                        .copied_stack_entries_this_resolution
                                        .push(copy_id);
                                }
                                created_count += 1;
                            }
                        }
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = created_count > 0;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(created_count));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::Matching {
                    filter,
                    include_spells,
                    include_abilities,
                    opponents_only,
                    controlled_only,
                },
                StackOpKind::Copy {
                    count,
                    copy_controller,
                    exceptions,
                    forced_target,
                    forced_target_player,
                    ..
                },
            ) => {
                let copies = self
                    .resolve_value_expr(entry.controller(), count)?
                    .max(0.into())
                    .to_usize()
                    .unwrap_or(0)
                    .min(64);
                let evaluated = self.evaluated_characteristics()?;
                let resolver = entry.controller();
                let matching_entries: Vec<StackEntry> = self
                    .window
                    .entries()
                    .iter()
                    .filter(|s| s.id() != entry.id())
                    .filter(|s| !*opponents_only || s.controller() != resolver)
                    .filter(|s| !*controlled_only || s.controller() == resolver)
                    .filter(|s| match s.kind() {
                        StackKind::CardSpell(obj_id) => {
                            if !*include_spells {
                                return false;
                            }
                            match filter.as_deref() {
                                None => true,
                                Some(sf) => evaluated.get(*obj_id).is_some_and(|view| {
                                    self.matches_object_filter(
                                        sf.object,
                                        view,
                                        resolver,
                                        None,
                                        &BTreeSet::new(),
                                        &evaluated,
                                    )
                                }),
                            }
                        }
                        StackKind::SpellCopy { .. } => *include_spells && filter.is_none(),
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => {
                            if !*include_abilities {
                                return false;
                            }
                            match filter.as_deref() {
                                None => true,
                                Some(sf) => evaluated.get(source.id()).is_some_and(|view| {
                                    self.matches_object_filter(
                                        sf.object,
                                        view,
                                        resolver,
                                        None,
                                        &BTreeSet::new(),
                                        &evaluated,
                                    )
                                }),
                            }
                        }
                        StackKind::Speed
                        | StackKind::Monarch
                        | StackKind::DelayedCopy { .. }
                        | StackKind::Emblem { .. } => *include_abilities && filter.is_none(),
                    })
                    .cloned()
                    .collect();
                let copy_controllers: Vec<SeatId> = match copy_controller {
                    Some(selector) => {
                        let resolved: BTreeSet<SeatId> = self
                            .eval_player_selector_at(
                                resolver,
                                Some(entry),
                                selector,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .collect();
                        self.window
                            .apnap_players()?
                            .filter(|seat| resolved.contains(seat))
                            .collect()
                    }
                    None => vec![resolver],
                };
                let mut created_count = 0usize;
                if copies > 0 {
                    for target_entry in &matching_entries {
                        let target_id = target_entry.id();
                        let is_spell = matches!(
                            target_entry.kind(),
                            StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                        );
                        let copy_prohibited = target_entry.cannot_be_copied
                            || (is_spell
                                && self
                                    .window
                                    .spell_object(target_entry)
                                    .and_then(|obj| self.copiable_program(obj))
                                    .is_some_and(|program| program.cannot_be_copied));
                        if copy_prohibited {
                            continue;
                        }
                        'seat_loop: for &copy_seat in &copy_controllers {
                            let effective_copies = if is_spell {
                                self.copy_spell_count(copy_seat, copies)?
                            } else {
                                copies
                            };
                            for _ in 0..effective_copies {
                                let changes =
                                    if forced_target.is_some() || forced_target_player.is_some() {
                                        self.resolve_fixed_retarget(
                                            entry,
                                            target_id,
                                            false,
                                            forced_target.as_deref(),
                                            forced_target_player.as_ref(),
                                        )?
                                        .unwrap_or_default()
                                    } else {
                                        vec![]
                                    };
                                let before = self.rules_snapshot(None)?;
                                let occ = if is_spell {
                                    let Ok(mut copy_src) =
                                        self.capture_copy_source(target_id, 0.into())
                                    else {
                                        break 'seat_loop;
                                    };
                                    copy_src.copy_exceptions = exceptions.clone();
                                    self.create_copy(&copy_src, copy_seat, changes)?
                                } else if let Some(payload) = self.payloads.get(&target_id).cloned()
                                {
                                    self.create_ability_copy(
                                        target_entry,
                                        payload,
                                        copy_seat,
                                        changes,
                                    )?
                                } else {
                                    break 'seat_loop;
                                };
                                self.emit_from(
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    &before,
                                    None,
                                    ctx.append,
                                    |_, _, _| Ok(vec![occ]),
                                )?;
                                if let Some(copy_id) =
                                    self.window.entries().last().map(StackEntry::id)
                                    && let Some(cursor) = self.resolution_cursor_mut()
                                {
                                    cursor
                                        .results
                                        .copied_stack_entries_this_resolution
                                        .push(copy_id);
                                }
                                created_count += 1;
                            }
                        }
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = created_count > 0;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(created_count));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::CopyTarget(copy_target),
                StackOpKind::CopyForEachOther {
                    filter,
                    include_players,
                    copy_controller,
                },
            ) => {
                let target_entry_id = match copy_target {
                    StackCopyTarget::ResolvingSpell => Some(entry.id()),
                    StackCopyTarget::CastThisResolution => self
                        .resolution_cursor()
                        .and_then(|c| c.results.cast_stack_entries_this_resolution.last().copied()),
                    StackCopyTarget::TargetSpell
                    | StackCopyTarget::TargetAbility
                    | StackCopyTarget::TargetSpellOrAbility => self
                        .instruction_target(entry)
                        .ok()
                        .and_then(|bound| match bound.choice().target {
                            TargetRef::Stack(id) => Some(id),
                            _ => None,
                        }),
                    StackCopyTarget::TriggeringSpell | StackCopyTarget::TriggeringAbility => self
                        .execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|member| match &member.related {
                            TriggerRelated::SpellCast(cast) => Some(cast.entry()),
                            TriggerRelated::TargetingEntry(id)
                            | TriggerRelated::SpellCopied { entry: id, .. } => Some(*id),
                            TriggerRelated::ManaSource(src_id) => self
                                .window
                                .entries()
                                .iter()
                                .rev()
                                .find(|e| {
                                    e.id() != entry.id()
                                        && matches!(
                                            e.kind(),
                                            StackKind::ActivatedAbility { source }
                                                if source.id() == *src_id
                                        )
                                })
                                .map(StackEntry::id),
                            _ => None,
                        })
                        .filter(|&id| id != entry.id()),
                };
                let mut created_count = 0usize;
                if let Some(target_id) = target_entry_id
                    && let Some(target_entry) = self
                        .window
                        .entries()
                        .iter()
                        .chain(self.window.resolving())
                        .find(|e| e.id() == target_id)
                        .cloned()
                {
                    let is_spell = matches!(
                        target_entry.kind(),
                        StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                    );
                    let copy_prohibited = target_entry.cannot_be_copied
                        || (is_spell
                            && self
                                .window
                                .spell_object(&target_entry)
                                .and_then(|obj| self.copiable_program(obj))
                                .is_some_and(|program| program.cannot_be_copied));
                    let bound_targets = target_entry.targets().targets();
                    if !copy_prohibited && bound_targets.len() == 1 {
                        let current_choice = bound_targets[0].choice();
                        let copy_seat = match copy_controller {
                            Some(sel) => self
                                .eval_player_selector_at(
                                    entry.controller(),
                                    Some(entry),
                                    sel,
                                    self.resolution_cursor(),
                                )?
                                .first()
                                .copied()
                                .unwrap_or(entry.controller()),
                            None => entry.controller(),
                        };
                        let evaluated = self.evaluated_characteristics()?;
                        let source = self.spell_or_ability_source(&target_entry, &evaluated);
                        let obj_candidates = self.eval_object_query_at(
                            entry.controller(),
                            Some(entry),
                            &crate::toolbox::ObjectQuery::zone(
                                crate::toolbox::QueryZone::Battlefield,
                                **filter,
                            ),
                            self.resolution_cursor(),
                        )?;
                        let mut candidates: Vec<TargetRef> =
                            obj_candidates.into_iter().map(TargetRef::Object).collect();
                        if *include_players {
                            for seat in self.window.apnap_players()? {
                                candidates.push(TargetRef::Player(seat));
                            }
                        }
                        for cand_ref in candidates {
                            if cand_ref == current_choice.target {
                                continue;
                            }
                            let proposed = TargetChoice {
                                target: cand_ref,
                                ..current_choice
                            };
                            if !self.existing_entry_target_legal_with_primary(
                                &target_entry,
                                proposed,
                                &evaluated,
                                &source,
                                None,
                            )? {
                                continue;
                            }
                            let changes = vec![proposed];
                            let before = self.rules_snapshot(None)?;
                            let occ = if is_spell {
                                let Ok(copy_src) = self.capture_copy_source(target_id, 0.into())
                                else {
                                    break;
                                };
                                self.create_copy(&copy_src, copy_seat, changes)?
                            } else if let Some(payload) = self.payloads.get(&target_id).cloned() {
                                self.create_ability_copy(
                                    &target_entry,
                                    payload,
                                    copy_seat,
                                    changes,
                                )?
                            } else {
                                break;
                            };
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before,
                                None,
                                ctx.append,
                                |_, _, _| Ok(vec![occ]),
                            )?;
                            created_count += 1;
                        }
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = created_count > 0;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(created_count));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (StackTargetSelector::Source, StackOpKind::ImmediateCast(imm)) => {
                self.execute_immediate_cast(ctx, entry, index, imm)
            }
            (StackTargetSelector::Source, StackOpKind::CreateNamedCardCopy(copy_spec)) => {
                self.execute_create_named_card_copy(ctx, entry, index, copy_spec)
            }
            _ => {
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
        }
    }

    fn allocate_mana_from_pool(
        &self,
        actor: SeatId,
        cost: &crate::mana::ManaCost,
    ) -> Option<Option<crate::mana::ManaPayment>> {
        if cost.generic == 0.into() && cost.required.values().all(|amt| *amt == 0.into()) {
            return Some(None);
        }
        let mut available: BTreeMap<crate::mana::ManaType, RulesInteger> = BTreeMap::new();
        for mt in crate::mana::ManaType::ALL {
            let amt = self.mana(actor, mt);
            if amt.is_positive() {
                available.insert(mt, amt);
            }
        }
        let mut spend_map: BTreeMap<crate::mana::ManaType, RulesInteger> = BTreeMap::new();
        for (&mt, req) in &cost.required {
            if !req.is_positive() {
                continue;
            }
            let avail = available.get_mut(&mt)?;
            if *avail < *req {
                return None;
            }
            *avail = avail.minus(req);
            let slot = spend_map.entry(mt).or_insert_with(|| 0.into());
            *slot = slot.plus(req);
        }
        let mut generic_left = cost.generic.clone();
        if generic_left.is_positive() {
            // Spend colorless first, then WUBRG deterministically.
            let order = [
                crate::mana::ManaType::Colourless,
                crate::mana::ManaType::White,
                crate::mana::ManaType::Blue,
                crate::mana::ManaType::Black,
                crate::mana::ManaType::Red,
                crate::mana::ManaType::Green,
            ];
            for mt in order {
                if !generic_left.is_positive() {
                    break;
                }
                if let Some(avail) = available.get_mut(&mt)
                    && avail.is_positive()
                {
                    let take = if *avail < generic_left {
                        avail.clone()
                    } else {
                        generic_left.clone()
                    };
                    *avail = avail.minus(&take);
                    generic_left = generic_left.minus(&take);
                    let slot = spend_map.entry(mt).or_insert_with(|| 0.into());
                    *slot = slot.plus(&take);
                }
            }
            if generic_left.is_positive() {
                return None;
            }
        }
        let spend = spend_map
            .into_iter()
            .filter(|(_, amt)| amt.is_positive())
            .map(|(mana_type, amount)| crate::mana::ManaSpend { mana_type, amount })
            .collect();
        Some(Some(crate::mana::ManaPayment {
            from_lots: BTreeMap::new(),
            spend,
        }))
    }

    fn immediate_cast_candidate_playable(
        &self,
        card_id: ObjectId,
        caster: SeatId,
        spec: &crate::toolbox::ImmediateCastSpec,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<bool, EffectError> {
        let Some(card) = self.window.cards().get(card_id) else {
            return Ok(false);
        };
        if matches!(card.zone(), ObjectZone::Battlefield | ObjectZone::Stack) {
            return Ok(false);
        }
        let Some(program) = card.card_id().and_then(|c| self.programs.get(&c)) else {
            return Ok(false);
        };
        if program.has_type(CardType::Land) {
            if !spec.allow_lands || caster != self.window.active_player() {
                return Ok(false);
            }
            let cant_play = self.temporary_rules.iter().any(|active| {
                !active.consumed
                    && active.resolved_players.contains(&caster)
                    && (matches!(
                        active.rule,
                        crate::program::TemporaryRuleKind::CantPlayLands { filter: None, .. }
                    ) || (matches!(
                        active.rule,
                        crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                            kind: crate::program::TempPlayerRestrictionKind::CantPlayFromHand,
                            ..
                        }
                    ) && matches!(card.zone(), ObjectZone::Hand(_))))
            }) || self
                .land_play_prohibited_by_temp_rule(evaluated, card_id, caster);
            if cant_play {
                return Ok(false);
            }
            let used = RulesInteger::from_usize(usize::from(
                self.characteristics
                    .lands_played_this_turn
                    .get(&caster)
                    .copied()
                    .unwrap_or(0),
            ));
            return Ok(used < self.land_play_allowance(caster)?);
        }
        if !spec.without_paying_mana_cost
            && !spec.pay_suspend_cost
            && matches!(&program.kind, crate::program::ProgramKind::Spell(s) if s.uncastable_mana_cost)
        {
            return Ok(false);
        }
        if spec.pay_life_equal_to_mv {
            let mv = program.mana_value();
            if mv.is_positive() {
                let life = self.life.get(caster).cloned().unwrap_or_else(|| 0.into());
                if life < mv {
                    return Ok(false);
                }
            }
        }
        let mut price = if spec.without_paying_mana_cost {
            crate::mana::ManaCost::free()
        } else if spec.pay_suspend_cost {
            let Some(suspend_cost) = program
                .exile_action
                .as_ref()
                .and_then(crate::program::ExileAction::suspend_mana_cost)
            else {
                return Ok(false);
            };
            suspend_cost.clone()
        } else {
            program
                .printed_mana_cost()
                .cloned()
                .unwrap_or_else(crate::mana::ManaCost::free)
        };
        if let Some(extra) = &spec.extra_mana_cost {
            price.generic = price.generic.plus(&extra.generic);
            for (&color, amount) in &extra.required {
                let slot = price.required.entry(color).or_insert_with(|| 0.into());
                *slot = slot.plus(amount);
            }
        }
        if let Some(red) = &spec.cost_reduction {
            price.generic = price.generic.minus(&red.generic).max(0.into());
            for (&color, amount) in &red.required {
                if let Some(slot) = price.required.get_mut(&color) {
                    *slot = slot.minus(amount).max(0.into());
                    if !slot.is_positive() {
                        price.required.remove(&color);
                    }
                }
            }
        }
        if let Some(any_type) = self.static_spend_mana_as_any_type(evaluated, card_id, caster) {
            let flexible_keys: Vec<_> = price
                .required
                .keys()
                .copied()
                .filter(|kind| any_type || *kind != crate::mana::ManaType::Colourless)
                .collect();
            for key in flexible_keys {
                if let Some(amount) = price.required.remove(&key) {
                    price.generic = price.generic.plus(&amount);
                }
            }
        }
        if self.allocate_mana_from_pool(caster, &price).is_none()
            && !(spec.land_mana_only
                && self
                    .plan_land_mana_taps(caster, &price, evaluated)
                    .is_some())
        {
            return Ok(false);
        }
        // Check target availability for targeted spells.
        if let crate::program::ProgramKind::Spell(spell) = &program.kind {
            if let crate::program::BodyTarget::MultiTarget(ms) = &spell.body.target {
                let Some(view) = evaluated.get(card_id) else {
                    return Ok(false);
                };
                let prot = protection::ProtectionSource::from(view).with_controller(caster);
                let src_ctx = TargetSourceContext {
                    id: Some(card_id),
                    names: Some(&view.current_names),
                    related_player: None,
                };
                let empty_kicker_counts = BTreeMap::new();
                if self
                    .multi_target_slot_domains(
                        ms,
                        caster,
                        src_ctx,
                        &prot,
                        None,
                        0,
                        &empty_kicker_counts,
                        evaluated,
                        None,
                    )?
                    .is_none()
                {
                    return Ok(false);
                }
            } else if spell.body.target != crate::program::BodyTarget::None {
                let snap = self.rules_snapshot(None)?;
                let app = snap.view().appearance(card_id);
                let domain = self.trigger_target_domain(&spell.body, caster, app.as_ref())?;
                if domain.is_empty() {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Plan tapping only untapped lands controlled by `caster` to pay the remaining deficit of
    /// `price` after using `caster`'s existing mana pool (CR 601.2 / Word of Command).
    fn plan_land_mana_taps(
        &self,
        caster: SeatId,
        price: &crate::mana::ManaCost,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
    ) -> Option<Vec<(ObjectId, crate::mana::ManaAbilityRef, crate::mana::ManaType)>> {
        if self.allocate_mana_from_pool(caster, price).is_some() {
            return Some(Vec::new());
        }
        let mut pool: BTreeMap<crate::mana::ManaType, usize> = BTreeMap::new();
        for mt in [
            crate::mana::ManaType::White,
            crate::mana::ManaType::Blue,
            crate::mana::ManaType::Black,
            crate::mana::ManaType::Red,
            crate::mana::ManaType::Green,
            crate::mana::ManaType::Colourless,
        ] {
            let avail = self.mana(caster, mt).to_usize().unwrap_or(0);
            if avail > 0 {
                pool.insert(mt, avail);
            }
        }
        let mut req_needed: BTreeMap<crate::mana::ManaType, usize> = BTreeMap::new();
        for (&mt, amt) in &price.required {
            let need = amt.to_usize().unwrap_or(0);
            let from_pool = pool.get(&mt).copied().unwrap_or(0).min(need);
            if let Some(slot) = pool.get_mut(&mt) {
                *slot -= from_pool;
            }
            if need > from_pool {
                req_needed.insert(mt, need - from_pool);
            }
        }
        let pool_leftover: usize = pool.values().sum();
        let mut generic_needed = price
            .generic
            .to_usize()
            .unwrap_or(0)
            .saturating_sub(pool_leftover);

        // Collect untapped lands controlled by `caster` and the tap-only mana types they produce.
        let mut land_sources: Vec<(
            ObjectId,
            Vec<(crate::mana::ManaAbilityRef, crate::mana::ManaType)>,
        )> = Vec::new();
        for (&id, view) in &evaluated.objects {
            if view.zone != ObjectZone::Battlefield
                || view.controller != Some(caster)
                || !view.has_type(CardType::Land)
            {
                continue;
            }
            if self
                .window
                .cards()
                .get(id)
                .is_none_or(|c| c.tapped() != Some(false))
            {
                continue;
            }
            let mut options = Vec::new();
            for subtype in &view.current_land_subtypes {
                let (ability, mt) = match subtype {
                    crate::land::LandType::Plains => (
                        crate::mana::ManaAbilityRef::BasicLand(crate::land::BasicLandType::Plains),
                        crate::mana::ManaType::White,
                    ),
                    crate::land::LandType::Island => (
                        crate::mana::ManaAbilityRef::BasicLand(crate::land::BasicLandType::Island),
                        crate::mana::ManaType::Blue,
                    ),
                    crate::land::LandType::Swamp => (
                        crate::mana::ManaAbilityRef::BasicLand(crate::land::BasicLandType::Swamp),
                        crate::mana::ManaType::Black,
                    ),
                    crate::land::LandType::Mountain => (
                        crate::mana::ManaAbilityRef::BasicLand(
                            crate::land::BasicLandType::Mountain,
                        ),
                        crate::mana::ManaType::Red,
                    ),
                    crate::land::LandType::Forest => (
                        crate::mana::ManaAbilityRef::BasicLand(crate::land::BasicLandType::Forest),
                        crate::mana::ManaType::Green,
                    ),
                    _ => continue,
                };
                options.push((ability, mt));
            }
            for ability_ref in view.mana_abilities() {
                if let crate::mana::ManaAbilityRef::Printed(aid) = ability_ref
                    && let Some(def) = view.printed_text.mana.iter().find(|a| a.id == aid)
                {
                    match &def.output {
                        crate::mana::ManaOutput::Fixed(fixed) if fixed.len() == 1 => {
                            if let Some((&mt, _)) = fixed.iter().next() {
                                options.push((ability_ref, mt));
                            }
                        }
                        crate::mana::ManaOutput::ChooseColor { colors, .. } => {
                            for &mt in colors {
                                options.push((ability_ref, mt));
                            }
                        }
                        _ => {}
                    }
                }
            }
            if !options.is_empty() {
                land_sources.push((id, options));
            }
        }

        let mut used_lands = BTreeSet::new();
        let mut plan = Vec::new();
        for (mt, need) in req_needed {
            let mut rem = need;
            for (land_id, options) in &land_sources {
                if rem == 0 {
                    break;
                }
                if used_lands.contains(land_id) {
                    continue;
                }
                if let Some(&(ability_ref, _)) = options.iter().find(|(_, opt_mt)| *opt_mt == mt) {
                    used_lands.insert(*land_id);
                    plan.push((*land_id, ability_ref, mt));
                    rem -= 1;
                }
            }
            if rem > 0 {
                return None;
            }
        }
        for (land_id, options) in &land_sources {
            if generic_needed == 0 {
                break;
            }
            if used_lands.contains(land_id) {
                continue;
            }
            if let Some(&(ability_ref, mt)) = options.first() {
                used_lands.insert(*land_id);
                plan.push((*land_id, ability_ref, mt));
                generic_needed -= 1;
            }
        }
        (generic_needed == 0).then_some(plan)
    }

    fn execute_immediate_cast(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &crate::toolbox::ImmediateCastSpec,
    ) -> Result<StepOutcome, EffectError> {
        let caster = self
            .eval_player_selector_at(
                entry.controller(),
                Some(entry),
                &spec.caster,
                self.resolution_cursor(),
            )?
            .into_iter()
            .next()
            .unwrap_or_else(|| entry.controller());
        let raw_candidates = self.eval_object_query_at(
            entry.controller(),
            Some(entry),
            &spec.query,
            self.resolution_cursor(),
        )?;
        let evaluated = self.evaluated_characteristics()?;
        let mut eligible = Vec::new();
        for id in raw_candidates {
            if !eligible.contains(&id)
                && self.immediate_cast_candidate_playable(id, caster, spec, &evaluated)?
            {
                eligible.push(id);
            }
        }
        if eligible.is_empty() {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = false;
                cursor.results.last_action_count = Some(0.into());
                if let Some(slot) = spec.bind_succeeded {
                    cursor
                        .env
                        .bind(slot, crate::toolbox::ExecValue::Bool(false));
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }

        let chosen_id: Option<ObjectId> = if let Some(reply) = self
            .resolution_cursor_mut()
            .and_then(|c| c.pending_prompt_reply.take())
        {
            let crate::toolbox::PromptChoiceReply::Objects(ids) = reply else {
                return Err(EffectError::WrongDecisionKind);
            };
            ids.into_iter().next()
        } else if spec.optional || eligible.len() > 1 {
            let min = usize::from(!spec.optional);
            let frame = crate::toolbox::PromptChoiceFrame {
                revision: self.revision,
                entry: entry.id(),
                instruction: index,
                chooser: caster,
                category: crate::toolbox::ChoiceCategory::Generic,
                domain: crate::toolbox::ResolvedPromptDomain::Objects {
                    candidates: eligible,
                    min,
                    max: 1,
                    hidden: false,
                },
            };
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.pending_prompt_frame = Some(frame.clone());
            }
            return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
        } else {
            eligible.into_iter().next()
        };

        let Some(card_id) = chosen_id else {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = false;
                cursor.results.last_action_count = Some(0.into());
                if let Some(slot) = spec.bind_succeeded {
                    cursor
                        .env
                        .bind(slot, crate::toolbox::ExecValue::Bool(false));
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        };

        let is_land = self
            .window
            .cards()
            .get(card_id)
            .and_then(GameObject::card_id)
            .and_then(|c| self.programs.get(&c))
            .is_some_and(|p| p.has_type(CardType::Land));

        if is_land && spec.allow_lands {
            let before = self.rules_snapshot(None)?;
            let (window, movements) = self.window.record_linked_return_moves(&[(
                card_id,
                ObjectDestination::Battlefield { controller: caster },
            )])?;
            let movement = movements
                .into_iter()
                .next()
                .ok_or(EffectError::InconsistentProgram)?;
            self.window = window;
            let count = self
                .characteristics
                .lands_played_this_turn
                .entry(caster)
                .or_insert(0);
            *count = count.saturating_add(1);
            self.characteristics
                .register_battlefield_entry(movement.after.id())?;
            self.emit_from(
                EventCause::Instruction {
                    entry: entry.id(),
                    instruction: index,
                },
                &before,
                None,
                ctx.append,
                |previous, current, controllers| {
                    Ok(vec![zone_occurrence_at(
                        previous,
                        current,
                        &movement,
                        crate::occurrence::ZoneReason::LandPlay,
                        controllers,
                    )?])
                },
            )?;
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = true;
                cursor.results.last_action_count = Some(1.into());
                if let Some(slot) = spec.bind_succeeded {
                    cursor.env.bind(slot, crate::toolbox::ExecValue::Bool(true));
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }

        // Spell cast (CR 608.2g)
        let program = self
            .window
            .cards()
            .get(card_id)
            .and_then(GameObject::card_id)
            .and_then(|c| self.programs.get(&c))
            .cloned()
            .ok_or(EffectError::NotCastableSpell)?;
        let mut price = if spec.without_paying_mana_cost {
            crate::mana::ManaCost::free()
        } else {
            program
                .printed_mana_cost()
                .cloned()
                .unwrap_or_else(crate::mana::ManaCost::free)
        };
        if let Some(extra) = &spec.extra_mana_cost {
            price.generic = price.generic.plus(&extra.generic);
            for (&color, amount) in &extra.required {
                let slot = price.required.entry(color).or_insert_with(|| 0.into());
                *slot = slot.plus(amount);
            }
        }
        if let Some(red) = &spec.cost_reduction {
            price.generic = price.generic.minus(&red.generic).max(0.into());
            for (&color, amount) in &red.required {
                if let Some(slot) = price.required.get_mut(&color) {
                    *slot = slot.minus(amount).max(0.into());
                    if !slot.is_positive() {
                        price.required.remove(&color);
                    }
                }
            }
        }
        if let Ok(eval_now) = self.evaluated_characteristics()
            && let Some(any_type) = self.static_spend_mana_as_any_type(&eval_now, card_id, caster)
        {
            let flexible_keys: Vec<_> = price
                .required
                .keys()
                .copied()
                .filter(|kind| any_type || *kind != crate::mana::ManaType::Colourless)
                .collect();
            for key in flexible_keys {
                if let Some(amount) = price.required.remove(&key) {
                    price.generic = price.generic.plus(&amount);
                }
            }
        }
        if spec.land_mana_only
            && self.allocate_mana_from_pool(caster, &price).is_none()
            && let Ok(eval_for_lands) = self.evaluated_characteristics()
            && let Some(taps) = self.plan_land_mana_taps(caster, &price, &eval_for_lands)
        {
            for (land_id, ability_ref, mana_type) in taps {
                let (window, _) = self.window.tap_for_effect(entry.id(), &[land_id])?;
                self.window = window;
                let mut produced = BTreeMap::new();
                produced.insert(mana_type, RulesInteger::from(1));
                self.credit_mana_at_cut(
                    land_id,
                    ability_ref,
                    (caster, caster),
                    produced,
                    None,
                    false,
                    None,
                    ctx.append,
                )?;
            }
        }
        let Some(mana_payment) = self.allocate_mana_from_pool(caster, &price) else {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = false;
                cursor.results.last_action_count = Some(0.into());
                if let Some(slot) = spec.bind_succeeded {
                    cursor
                        .env
                        .bind(slot, crate::toolbox::ExecValue::Bool(false));
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        };
        let auto_target = match &program.kind {
            crate::program::ProgramKind::Spell(spell)
                if spell.body.target != crate::program::BodyTarget::None
                    && !spell.body.target.is_multi_target() =>
            {
                let snap = self.rules_snapshot(None)?;
                let app = snap.view().appearance(card_id);
                self.trigger_target_domain(&spell.body, caster, app.as_ref())?
                    .into_iter()
                    .next()
            }
            _ => None,
        };
        let payment = crate::mana::CastingPayment {
            mana: mana_payment,
            ..Default::default()
        };
        if spec.copy_card {
            // CR 707.12: Create a copy of the card and cast the copy, leaving the original card in its zone.
            let spend: Vec<crate::mana::ManaSpend> = payment
                .mana
                .as_ref()
                .map(|p| p.spend.clone())
                .unwrap_or_default();
            if !spend.is_empty() {
                self.spend_mana_lots(caster, &spend, &[], None)?;
                self.debit_mana(caster, &spend);
            }
            let before = self.rules_snapshot(None)?;
            let (mut next_window, copy_id) =
                self.window
                    .push_card_spell_copy(self.window.revision(), entry.id(), caster)?;
            let mut target_choices = Vec::new();
            let traits = CopiableSpellTraits::from_program(&program);
            let payload = match &program.kind {
                crate::program::ProgramKind::Spell(spell) => {
                    if let Some(target_ref) = auto_target {
                        let clause_id = crate::targets::TargetClauseId(0);
                        let target_id = crate::TargetId(1);
                        next_window.bind_targets(
                            copy_id,
                            vec![crate::targets::TargetClause {
                                id: clause_id,
                                minimum: 1,
                                maximum: 1,
                            }],
                            vec![crate::targets::TargetChoice {
                                id: target_id,
                                clause: clause_id,
                                target: target_ref,
                            }],
                        )?;
                        target_choices.push(crate::targets::TargetChoice {
                            id: target_id,
                            clause: clause_id,
                            target: target_ref,
                        });
                    }
                    let mut payload =
                        StackPayload::from_body(spell.body.clone(), Some(traits.clone()));
                    if let StackPayload::Instructions(p) = &mut payload {
                        p.copied_mana_value = Some(program.mana_value());
                    }
                    payload
                }
                crate::program::ProgramKind::Permanent(_) => {
                    next_window.give_copy_permanent_definition(copy_id, program.clone())?;
                    StackPayload::Permanent
                }
            };
            self.window = next_window;
            self.payloads.insert(copy_id, payload);
            self.emit_from(
                EventCause::Instruction {
                    entry: entry.id(),
                    instruction: index,
                },
                &before,
                None,
                ctx.append,
                |_, _, _| {
                    Ok(vec![crate::occurrence::RulesOccurrence::CopyCreated {
                        copiable_card_types: traits.card_types.clone(),
                        copiable_creature_subtypes: traits.creature_subtypes.clone(),
                        copiable_spell_subtypes: traits.spell_subtypes.clone(),
                        copiable_artifact_subtypes: traits.artifact_subtypes.clone(),
                        copiable_enchantment_subtypes: traits.enchantment_subtypes.clone(),
                        copiable_names: traits.names.clone(),
                        copiable_supertypes: traits.supertypes.clone(),
                        copiable_keywords: traits.keywords.clone(),
                        copiable_triggered: traits.triggered.clone(),
                        entry: copy_id,
                        original: entry.id(),
                        controller: caster,
                        targets: target_choices.clone(),
                    }])
                },
            )?;
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = true;
                cursor.results.last_action_count = Some(1.into());
                cursor
                    .results
                    .cast_stack_entries_this_resolution
                    .push(copy_id);
                if let Some(slot) = spec.bind_succeeded {
                    cursor.env.bind(slot, crate::toolbox::ExecValue::Bool(true));
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        let ov = suspend::ImmediateCastOverride {
            without_paying_mana_cost: spec.without_paying_mana_cost,
            extra_mana_cost: spec.extra_mana_cost.clone(),
            cost_reduction: spec.cost_reduction.clone(),
            pay_life_equal_to_mv: spec.pay_life_equal_to_mv,
            pay_suspend_cost: spec.pay_suspend_cost,
            exile_if_would_go_to_graveyard: spec.exile_if_would_go_to_graveyard,
        };
        let (cast_state, _, journal) = self
            .cast_in_context(
                self.revision,
                caster,
                card_id,
                auto_target,
                payment,
                None,
                Some(suspend::ResolvingCast {
                    parent: entry.id(),
                    kind: suspend::ExileCastAbility::ImmediateCast,
                    mana_abilities: &[],
                    immediate_override: Some(&ov),
                }),
            )?
            .into_parts();
        let cast_entry_id = cast_state.window.entries().last().map(StackEntry::id);
        let cast_spell_obj = cast_state
            .window
            .entries()
            .last()
            .and_then(|e| match e.kind() {
                StackKind::CardSpell(obj) => Some(*obj),
                _ => None,
            });
        *self = cast_state;
        if let (Some(fd), Some(spell_obj)) = (spec.face_down, cast_spell_obj) {
            self.window.set_orientation(spell_obj, Some(fd.kind))?;
            let mask = fd.turn_up_mask();
            if mask != 0 {
                self.window.set_turn_up_before_events(spell_obj, mask)?;
            }
        }
        ctx.append.append(journal);
        if let Some(cursor) = self.resolution_cursor_mut() {
            cursor.results.last_action_succeeded = true;
            cursor.results.last_action_count = Some(1.into());
            if let Some(cast_entry_id) = cast_entry_id {
                cursor
                    .results
                    .cast_stack_entries_this_resolution
                    .push(cast_entry_id);
            }
            if let Some(slot) = spec.bind_succeeded {
                cursor.env.bind(slot, crate::toolbox::ExecValue::Bool(true));
            }
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    /// Execute [`StackOpKind::CreateNamedCardCopy`] (CR 707.13, e.g. Garth One-Eye).
    fn execute_create_named_card_copy(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &crate::toolbox::NamedCardCopySpec,
    ) -> Result<StepOutcome, EffectError> {
        let controller = entry.controller();
        let cursor_snap = self.resolution_cursor().cloned();
        let caster = self
            .eval_player_selector_at(controller, Some(entry), &spec.caster, cursor_snap.as_ref())?
            .into_iter()
            .next()
            .unwrap_or(controller);

        let chosen_idx = cursor_snap
            .as_ref()
            .and_then(|c| c.env.get(spec.choice_binding))
            .and_then(|v| match v {
                crate::toolbox::ExecValue::OptionIndex(i) => Some(usize::from(*i)),
                crate::toolbox::ExecValue::Int(n) => n.to_usize(),
                _ => None,
            })
            .or_else(|| {
                cursor_snap
                    .as_ref()
                    .and_then(|c| c.results.chosen_option_index)
                    .map(usize::from)
            });

        let Some(chosen_name) = chosen_idx.and_then(|i| spec.labels.get(i)) else {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = false;
                cursor.results.last_action_count = Some(0.into());
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        };

        let Some(program) = spec
            .templates
            .iter()
            .find(|(n, _)| n == chosen_name)
            .map(|(_, p)| p.clone())
        else {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = false;
                cursor.results.last_action_count = Some(0.into());
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        };

        let price = if spec.without_paying_mana_cost {
            crate::mana::ManaCost::free()
        } else {
            program
                .printed_mana_cost()
                .cloned()
                .unwrap_or_else(crate::mana::ManaCost::free)
        };

        // Check mana affordability and legal target availability before prompting.
        let Some(mana_payment) = self.allocate_mana_from_pool(caster, &price) else {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = false;
                cursor.results.last_action_count = Some(0.into());
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        };

        let auto_target = match &program.kind {
            crate::program::ProgramKind::Spell(spell)
                if spell.body.target != crate::program::BodyTarget::None
                    && !spell.body.target.is_multi_target() =>
            {
                let domain = self.trigger_target_domain(&spell.body, caster, None)?;
                let Some(first) = domain.into_iter().next() else {
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = false;
                        cursor.results.last_action_count = Some(0.into());
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                Some(first)
            }
            _ => None,
        };

        if spec.optional {
            if let Some(reply) = self
                .resolution_cursor_mut()
                .and_then(|c| c.pending_prompt_reply.take())
            {
                let crate::toolbox::PromptChoiceReply::Options(selected) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if selected.first().copied() != Some(0) {
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = false;
                        cursor.results.last_action_count = Some(0.into());
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
            } else {
                let frame = crate::toolbox::PromptChoiceFrame {
                    revision: self.revision,
                    entry: entry.id(),
                    instruction: index,
                    chooser: caster,
                    category: crate::toolbox::ChoiceCategory::Generic,
                    domain: crate::toolbox::ResolvedPromptDomain::Options {
                        labels: vec![format!("Cast {chosen_name}"), "Decline".to_owned()],
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                    },
                };
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.pending_prompt_frame = Some(frame.clone());
                }
                return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
            }
        }

        let spend: Vec<crate::mana::ManaSpend> = mana_payment
            .as_ref()
            .map(|p| p.spend.clone())
            .unwrap_or_default();
        if !spend.is_empty() {
            self.spend_mana_lots(caster, &spend, &[], None)?;
            self.debit_mana(caster, &spend);
        }

        let before = self.rules_snapshot(None)?;
        let (mut next_window, copy_id) =
            self.window
                .push_card_spell_copy(self.window.revision(), entry.id(), caster)?;
        let mut target_choices = Vec::new();
        let traits = CopiableSpellTraits::from_program(&program);
        let payload = match &program.kind {
            crate::program::ProgramKind::Spell(spell) => {
                if let Some(target_ref) = auto_target {
                    let clause_id = crate::targets::TargetClauseId(0);
                    let target_id = crate::TargetId(1);
                    next_window.bind_targets(
                        copy_id,
                        vec![crate::targets::TargetClause {
                            id: clause_id,
                            minimum: 1,
                            maximum: 1,
                        }],
                        vec![crate::targets::TargetChoice {
                            id: target_id,
                            clause: clause_id,
                            target: target_ref,
                        }],
                    )?;
                    target_choices.push(crate::targets::TargetChoice {
                        id: target_id,
                        clause: clause_id,
                        target: target_ref,
                    });
                }
                let mut payload = StackPayload::from_body(spell.body.clone(), Some(traits.clone()));
                if let StackPayload::Instructions(p) = &mut payload {
                    p.copied_mana_value = Some(program.mana_value());
                }
                payload
            }
            crate::program::ProgramKind::Permanent(_) => {
                next_window.give_copy_permanent_definition(copy_id, program.clone())?;
                StackPayload::Permanent
            }
        };
        self.window = next_window;
        self.payloads.insert(copy_id, payload);
        self.emit_from(
            EventCause::Instruction {
                entry: entry.id(),
                instruction: index,
            },
            &before,
            None,
            ctx.append,
            |_, _, _| {
                Ok(vec![crate::occurrence::RulesOccurrence::CopyCreated {
                    copiable_card_types: traits.card_types.clone(),
                    copiable_creature_subtypes: traits.creature_subtypes.clone(),
                    copiable_spell_subtypes: traits.spell_subtypes.clone(),
                    copiable_artifact_subtypes: traits.artifact_subtypes.clone(),
                    copiable_enchantment_subtypes: traits.enchantment_subtypes.clone(),
                    copiable_names: traits.names.clone(),
                    copiable_supertypes: traits.supertypes.clone(),
                    copiable_keywords: traits.keywords.clone(),
                    copiable_triggered: traits.triggered.clone(),
                    entry: copy_id,
                    original: entry.id(),
                    controller: caster,
                    targets: target_choices.clone(),
                }])
            },
        )?;
        if let Some(cursor) = self.resolution_cursor_mut() {
            cursor.results.last_action_succeeded = true;
            cursor.results.last_action_count = Some(1.into());
            cursor
                .results
                .cast_stack_entries_this_resolution
                .push(copy_id);
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }
}
