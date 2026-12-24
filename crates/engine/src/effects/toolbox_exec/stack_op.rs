use super::super::progress_rules::{RuleStepContext, StepOutcome};
use super::super::*;
use crate::occurrence::{EventCause, TriggerRelated};
use crate::{
    program::{AffectedPlayers, StackCopyTarget},
    stack_window::StackEntry,
    toolbox::{PlayerSelector, StackOpKind, StackOpSpec, StackTargetSelector},
};
use std::collections::BTreeSet;

struct ImmediateFace {
    program: Program,
    split_half: Option<crate::program::SplitHalf>,
    adventure: bool,
    // Indices in the prompt are dense. CastMode and mode costs use the printed indices.
    printed_modes: Vec<u8>,
    mode_limit: usize,
}

impl EffectWindow {
    #[inline(never)]
    fn execute_delay_exile_spell(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        counter_kind: CounterKind,
        count: &crate::program::ValueExpr,
    ) -> Result<StepOutcome, EffectError> {
        let target_entry_id =
            entry
                .targets()
                .targets()
                .iter()
                .find_map(|b| match b.choice().target {
                    TargetRef::Stack(id) => Some(id),
                    TargetRef::Object(obj) => self
                        .window
                        .entries()
                        .iter()
                        .find(|s| self.window.spell_object(s) == Some(obj))
                        .map(StackEntry::id),
                    TargetRef::Player(_) => None,
                });
        let amount = self
            .resolve_value_expr(entry.controller(), count)?
            .max(RulesInteger::from(0));
        if let Some(target_id) = target_entry_id
            && let Some(target_entry) = self
                .window
                .entries()
                .iter()
                .find(|s| s.id() == target_id)
                .cloned()
        {
            let target_controller = target_entry.controller();
            let spell_obj_before = self.window.spell_object(&target_entry);
            let before_game_obj = spell_obj_before
                .and_then(|id| self.window.cards().get(id))
                .cloned();
            let snapshot = DelayedExiledSpell {
                controller: target_controller,
                counter_kind,
                original_entry: Box::new(target_entry.clone()),
                split_half: before_game_obj.as_ref().and_then(GameObject::split_half),
                siege_back: before_game_obj
                    .as_ref()
                    .is_some_and(GameObject::transformed),
                prototype: before_game_obj.as_ref().is_some_and(GameObject::prototype),
                adventure: before_game_obj
                    .as_ref()
                    .is_some_and(GameObject::is_adventure),
                face_down_copy: before_game_obj.as_ref().and_then(GameObject::face_down),
                payload: self.payloads.get(&target_id).cloned(),
            };
            let before_snap = self.rules_snapshot(None)?;
            let (next_window, exit_opt) = self
                .window
                .counter_captured_entry_to(target_id, ObjectDestination::Exile)?;
            self.window = next_window;
            self.payloads.remove(&target_id);
            if let Some(exit) = exit_opt {
                if let crate::stack_window::StackExit::Object(movement) = &exit
                    && movement.after.zone() == ObjectZone::Exile
                {
                    let exiled_id = movement.after.id();
                    if amount.is_positive()
                        && let Some(map) = self
                            .characteristics
                            .named_permanent_counters_mut(counter_kind)
                    {
                        let cur = map
                            .entry(exiled_id)
                            .or_insert_with(|| RulesInteger::from(0));
                        *cur = cur.plus(&amount);
                    }
                    self.delayed_exiled_spells.insert(exiled_id, snapshot);
                    let after_snap = self.rules_snapshot(None)?;
                    if let Some(trigger_source) = after_snap.view().appearance(exiled_id) {
                        // CR 603.7d: the delayed triggered ability is controlled by the
                        // controller of the spell/ability that created it (`entry.controller()`),
                        // while triggering on `target_controller`'s upkeeps.
                        self.triggers.schedule_delay_spell_tick(
                            trigger_source,
                            entry.controller(),
                            exiled_id,
                            target_controller,
                        );
                    }
                }
                self.emit_from(
                    EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before_snap,
                    None,
                    ctx.append,
                    |before, after, controllers| {
                        Ok(vec![super::super::occurrence_flow::exit_occurrence_at(
                            before,
                            after,
                            exit.clone(),
                            crate::occurrence::ZoneReason::ExiledByEffect,
                            controllers,
                        )?])
                    },
                )?;
            }
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    #[inline(never)]
    fn execute_tick_delayed_exiled_spell(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        exiled_id: ObjectId,
    ) -> Result<StepOutcome, EffectError> {
        let still_exiled = self
            .window
            .cards()
            .get(exiled_id)
            .is_some_and(|c| c.zone() == ObjectZone::Exile);
        if let Some(record) = still_exiled
            .then(|| self.delayed_exiled_spells.get(&exiled_id).cloned())
            .flatten()
        {
            let before_count = self
                .characteristics
                .permanent_counter_count(exiled_id, record.counter_kind);
            if before_count.is_positive()
                && let Some(map) = self
                    .characteristics
                    .named_permanent_counters_mut(record.counter_kind)
            {
                let next_val = before_count.minus(&RulesInteger::from(1));
                if next_val.is_positive() {
                    map.insert(exiled_id, next_val);
                } else {
                    map.remove(&exiled_id);
                }
            }
            let remaining = self
                .characteristics
                .permanent_counter_count(exiled_id, record.counter_kind);
            if !remaining.is_positive() {
                self.delayed_exiled_spells.remove(&exiled_id);
                self.triggers.remove_delay_spell_tick(exiled_id);
                let before_snap = self.rules_snapshot(None)?;
                let (next_window, new_entry_id, movement) =
                    self.window.put_exiled_card_on_stack_as_copy(
                        self.window.revision(),
                        record.controller,
                        exiled_id,
                        entry.id(),
                        &record.original_entry,
                        record.split_half,
                        record.siege_back,
                        record.prototype,
                        record.adventure,
                    )?;
                self.window = next_window;
                if let Some(kind) = record.face_down_copy {
                    // CR 708.2 / Ertai's Meddling: a face-down spell exiled with delay counters
                    // returns to the stack as a face-up copy of the nameless colorless 2/2 spell.
                    self.prospective_entry_copies.insert(
                        movement.after.id(),
                        crate::effects::entry_copy::EntryCopyResult {
                            definition: std::sync::Arc::new(kind.definition().clone()),
                            extra_counters: 0,
                            extra_typed_counters: Vec::new(),
                            on_copy_rider: None,
                            until_end_of_turn: false,
                            until_turned_face_down: false,
                        },
                    );
                }
                if let Some(payload) = record.payload {
                    self.payloads.insert(new_entry_id, payload);
                }
                self.emit_from(
                    EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before_snap,
                    None,
                    ctx.append,
                    |before, after, controllers| {
                        Ok(vec![super::super::occurrence_flow::zone_occurrence_at(
                            before,
                            after,
                            &movement,
                            crate::occurrence::ZoneReason::ResolutionExit,
                            controllers,
                        )?])
                    },
                )?;
            }
        } else {
            self.delayed_exiled_spells.remove(&exiled_id);
            self.triggers.remove_delay_spell_tick(exiled_id);
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    pub(super) fn execute_non_targeted_stack_op(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &StackOpSpec,
    ) -> Result<StepOutcome, EffectError> {
        match (&spec.target, &spec.op) {
            (
                StackTargetSelector::Targeted,
                StackOpKind::DelayExileSpell {
                    counter_kind,
                    count,
                },
            ) => self.execute_delay_exile_spell(ctx, entry, index, *counter_kind, count),
            (StackTargetSelector::Source, StackOpKind::TickDelayedExiledSpell(exiled_id)) => {
                self.execute_tick_delayed_exiled_spell(ctx, entry, index, *exiled_id)
            }
            (
                StackTargetSelector::Source,
                StackOpKind::RegisterTurnFaceUpBeforeEvents { flags },
            ) => {
                if !flags.is_empty()
                    && let Some(cast_entry_id) = self
                        .resolution_cursor()
                        .and_then(|c| c.results.cast_stack_entries_this_resolution.last().copied())
                {
                    self.characteristics
                        .pending_turn_face_up_before_events
                        .insert(cast_entry_id, *flags);
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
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
                    new_target,
                    new_target_player,
                    ..
                },
            ) if new_target
                .as_deref()
                .is_some_and(|q| !matches!(q, crate::toolbox::ObjectQuery::ZoneScan { .. }))
                || new_target_player.is_some() =>
            {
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
                let fixed_obj = new_target
                    .as_deref()
                    .filter(|q| !matches!(q, crate::toolbox::ObjectQuery::ZoneScan { .. }));
                let mut changed = false;
                if let Some(original) = target_id
                    && let Some(changes) = self.resolve_fixed_retarget(
                        entry,
                        original,
                        *single_target_only,
                        fixed_obj,
                        new_target_player.as_deref(),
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
                                        actor: entry.controller(),
                                        before: before_targets.clone(),
                                        after: after_targets.clone(),
                                        suppress_source_name: None,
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
                            if matches!(s.kind(), StackKind::ActivatedAbility { .. })
                                && filter.as_deref().is_some_and(|sf| sf.triggered_only)
                            {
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
                let evaluated_before = self.evaluated_characteristics()?;
                let mut countered_count = 0usize;
                let mut countered_lki = Vec::new();
                for target_id in candidates {
                    let spell_lki = self
                        .window
                        .entries()
                        .iter()
                        .find(|s| s.id() == target_id)
                        .and_then(|s| match s.kind() {
                            StackKind::CardSpell(obj) => evaluated_before.get(*obj).cloned(),
                            _ => None,
                        });
                    if self.counter_captured_stack_entry(
                        entry.id(),
                        index,
                        target_id,
                        ctx.append,
                    )? {
                        countered_count += 1;
                        if let Some(lki) = spell_lki {
                            countered_lki.push(lki);
                        }
                    }
                }
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = countered_count > 0;
                    cursor.results.last_action_count =
                        Some(RulesInteger::from_usize(countered_count));
                    cursor.results.last_action_lki = countered_lki;
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::Source,
                StackOpKind::Copy {
                    count,
                    interactive_retarget,
                    copy_controller,
                    ..
                },
            ) => {
                let copies = self
                    .resolve_value_expr(entry.controller(), count)?
                    .max(0.into())
                    .to_usize()
                    .unwrap_or(0)
                    .min(64);
                let source_obj = match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                };
                let copy_ctrl = match copy_controller {
                    Some(selector) => self
                        .eval_player_selector_at(
                            entry.controller(),
                            Some(entry),
                            selector,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| entry.controller()),
                    None => entry.controller(),
                };
                let program = source_obj
                    .and_then(|id| self.window.cards().get(id))
                    .and_then(GameObject::card_id)
                    .and_then(|cid| self.programs.get(&cid))
                    .cloned();
                if let (Some(src_id), Some(program)) = (source_obj, program)
                    && let crate::program::ProgramKind::Spell(spell) = &program.kind
                    && copies > 0
                {
                    let legal_targets: Vec<TargetRef> = if *spell.body.target
                        != crate::program::BodyTarget::None
                        && !spell.body.target.is_multi_target()
                    {
                        let snap = self.rules_snapshot(None)?;
                        let app = snap.view().appearance(src_id);
                        self.trigger_target_domain(&spell.body, copy_ctrl, app.as_ref())?
                    } else {
                        Vec::new()
                    };
                    let chosen_target: Option<TargetRef> =
                        if *interactive_retarget && !legal_targets.is_empty() {
                            if let Some(idx) = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.chosen_option_index.take())
                            {
                                legal_targets.get(usize::from(idx)).copied()
                            } else {
                                let labels: Vec<String> = legal_targets
                                    .iter()
                                    .map(|t| match t {
                                        TargetRef::Player(seat) => format!("Player {}", seat.0),
                                        TargetRef::Object(oid) => format!("Object {oid:?}"),
                                        TargetRef::Stack(sid) => format!("Stack {sid:?}"),
                                    })
                                    .collect();
                                return Ok(StepOutcome::Pending(self.option_frame(
                                    entry.id(),
                                    index,
                                    copy_ctrl,
                                    labels,
                                )?));
                            }
                        } else {
                            legal_targets.into_iter().next()
                        };
                    let traits = CopiableSpellTraits::from_program(&program);
                    let mut created = 0usize;
                    for _ in 0..copies {
                        let before = self.rules_snapshot(None)?;
                        let (mut next_window, copy_id) = self.window.push_card_spell_copy(
                            self.window.revision(),
                            entry.id(),
                            copy_ctrl,
                        )?;
                        let mut target_choices = Vec::new();
                        if let Some(target_ref) = chosen_target {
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
                                    copiable_enchantment_subtypes: traits
                                        .enchantment_subtypes
                                        .clone(),
                                    copiable_names: traits.names.clone(),
                                    copiable_supertypes: traits.supertypes.clone(),
                                    copiable_keywords: traits.keywords.clone(),
                                    copiable_triggered: traits.triggered.clone(),
                                    entry: copy_id,
                                    original: entry.id(),
                                    controller: copy_ctrl,
                                    targets: target_choices.clone(),
                                }])
                            },
                        )?;
                        created += 1;
                    }
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = created > 0;
                        cursor.results.last_action_count = Some(RulesInteger::from(created as i64));
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            (
                StackTargetSelector::Source,
                StackOpKind::Retarget {
                    single_target_only,
                    new_target,
                    new_target_player,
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
                let fixed_obj = new_target
                    .as_deref()
                    .filter(|q| !matches!(q, crate::toolbox::ObjectQuery::ZoneScan { .. }));
                let mut changed = false;
                if let Some(original) = target_id
                    && (fixed_obj.is_some() || new_target_player.is_some())
                    && let Some(changes) = self.resolve_fixed_retarget(
                        entry,
                        original,
                        *single_target_only,
                        fixed_obj,
                        new_target_player.as_deref(),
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
                                        actor: entry.controller(),
                                        before: before_targets.clone(),
                                        after: after_targets.clone(),
                                        suppress_source_name: None,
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
                match &spec.target {
                    StackTargetSelector::Triggering => {
                        if let Some(trig_id) = self
                            .execution_bindings(entry.id())
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|m| match &m.related {
                                crate::occurrence::TriggerRelated::TargetingEntry(id)
                                | crate::occurrence::TriggerRelated::SpellCopied {
                                    entry: id,
                                    ..
                                } => Some(*id),
                                crate::occurrence::TriggerRelated::SpellCast(cast) => {
                                    Some(cast.entry())
                                }
                                _ => None,
                            })
                        {
                            entry_ids.push(trig_id);
                        }
                    }
                    _ => {
                        if let Ok(bound) = self.instruction_target(entry)
                            && let TargetRef::Stack(orig_id) = bound.choice().target
                        {
                            entry_ids.push(orig_id);
                        }
                    }
                }
                if *include_recent_copies && let Some(cursor) = self.resolution_cursor() {
                    for &copy_id in &cursor.results.copied_stack_entries_this_resolution {
                        if !entry_ids.contains(&copy_id) {
                            entry_ids.push(copy_id);
                        }
                    }
                }
                let mut changed_count = 0usize;
                let mut selected_any_random_target = false;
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
                        selected_any_random_target = true;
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
                                            actor: entry.controller(),
                                            before: before_targets.clone(),
                                            after: after_targets.clone(),
                                            suppress_source_name: None,
                                        },
                                    ])
                                },
                            )?;
                        }
                    }
                }
                if selected_any_random_target {
                    let before_snap = self.rules_snapshot(None)?;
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
                                crate::occurrence::RulesOccurrence::KeywordActionPerformed {
                                    player: entry.controller(),
                                    action:
                                        crate::program::PlayerTriggerAction::SelectedTargetsAtRandom,
                                },
                            ])
                        },
                    )?;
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
                    ability_mode: _,
                    copy_controller,
                    exceptions,
                    forced_target,
                    forced_target_player,
                },
            ) => {
                if *interactive_retarget
                    && *may_choose_new_targets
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
                            TargetRef::Object(obj_id) => self
                                .window
                                .entries()
                                .iter()
                                .find(|e| self.window.spell_object(e) == Some(obj_id))
                                .map(StackEntry::id),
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
                    let lki_copy_source = self
                        .execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| {
                            t.causes.members().iter().find_map(|m| match &m.related {
                                TriggerRelated::SpellCast(cast) if cast.entry() == target_id => {
                                    cast.copy_source.as_deref().cloned()
                                }
                                _ => None,
                            })
                        });
                    let live_target_entry = self
                        .window
                        .entries()
                        .iter()
                        .chain(self.window.resolving())
                        .find(|e| e.id() == target_id)
                        .cloned();
                    let Some(target_entry) = live_target_entry
                        .clone()
                        .or_else(|| lki_copy_source.as_ref().map(|s| s.entry().clone()))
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
                        if single_target
                            && *interactive_retarget
                            && *may_choose_new_targets
                            && forced_target.is_none()
                            && forced_target_player.is_none()
                            && !target_entry.targets().targets().is_empty()
                            && !copy_controllers.is_empty()
                            && let Some(mut copy_src) = if live_target_entry.is_some() {
                                self.capture_copy_source(target_id, 0.into()).ok()
                            } else {
                                lki_copy_source.clone()
                            }
                        {
                            let total_copies = if copy_controllers.len() == 1 {
                                let copy_seat = copy_controllers[0];
                                let effective_copies = if is_spell {
                                    self.copy_spell_count(copy_seat, copies)?
                                } else {
                                    copies
                                };
                                if effective_copies == 0 {
                                    self.advance_instruction()?;
                                    return Ok(StepOutcome::Continue);
                                }
                                copy_src.copy_exceptions = exceptions.clone();
                                self.start_copy_run_for_controller(
                                    entry.id(),
                                    copy_src,
                                    effective_copies,
                                    (copy_seat != entry.controller()).then_some(copy_seat),
                                )?;
                                effective_copies
                            } else {
                                let mut player_queue = std::collections::VecDeque::new();
                                for copy_seat in copy_controllers {
                                    let effective_copies = if is_spell {
                                        self.copy_spell_count(copy_seat, copies)?
                                    } else {
                                        copies
                                    };
                                    for _ in 0..effective_copies {
                                        player_queue.push_back(copy_seat);
                                    }
                                }
                                let queued = player_queue.len();
                                if queued == 0 {
                                    self.advance_instruction()?;
                                    return Ok(StepOutcome::Continue);
                                }
                                copy_src.copy_exceptions = exceptions.clone();
                                self.start_mandatory_multi_player_copy_run(
                                    entry.id(),
                                    copy_src,
                                    player_queue,
                                )?;
                                queued
                            };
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
                                    Some(RulesInteger::from_usize(total_copies));
                            }
                            return Ok(StepOutcome::Continue);
                        }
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
                                    let Some(mut copy_src) = (if live_target_entry.is_some() {
                                        self.capture_copy_source(target_id, 0.into()).ok()
                                    } else {
                                        lki_copy_source.clone()
                                    }) else {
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
                            if matches!(s.kind(), StackKind::ActivatedAbility { .. })
                                && filter.as_deref().is_some_and(|sf| sf.triggered_only)
                            {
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
                let ordered_entries: Vec<StackEntry> =
                    if *include_spells && !*include_abilities && matching_entries.len() > 1 {
                        matching_entries.into_iter().rev().collect()
                    } else {
                        matching_entries
                    };
                let mut created_count = 0usize;
                if copies > 0 {
                    for target_entry in &ordered_entries {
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
                    include_stack_entries,
                    include_non_battlefield_cards,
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
                            TargetRef::Object(obj_id) => self
                                .window
                                .entries()
                                .iter()
                                .find(|e| self.window.spell_object(e) == Some(obj_id))
                                .map(StackEntry::id),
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
                let captured_copy_src = if matches!(
                    copy_target,
                    StackCopyTarget::TriggeringSpell | StackCopyTarget::TriggeringAbility
                ) {
                    self.execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|member| match &member.related {
                            TriggerRelated::SpellCast(cast) => cast.copy_source.as_deref().cloned(),
                            _ => None,
                        })
                } else {
                    None
                };
                let mut created_count = 0usize;
                let live_target_entry = target_entry_id.and_then(|target_id| {
                    self.window
                        .entries()
                        .iter()
                        .chain(self.window.resolving())
                        .find(|e| e.id() == target_id)
                        .cloned()
                });
                let resolved_target = match (target_entry_id, live_target_entry) {
                    (Some(tid), Some(te)) => Some((tid, te, true)),
                    (Some(tid), None) => captured_copy_src
                        .as_ref()
                        .map(|src| (tid, src.entry().clone(), false)),
                    _ => None,
                };
                if let Some((target_id, target_entry, target_on_stack)) = resolved_target {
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
                    if !copy_prohibited
                        && !bound_targets.is_empty()
                        && bound_targets
                            .iter()
                            .all(|b| b.choice().target == bound_targets[0].choice().target)
                    {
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
                        if *include_stack_entries {
                            for stack_entry in self.window.entries() {
                                if stack_entry.id() != target_id && stack_entry.id() != entry.id() {
                                    candidates.push(TargetRef::Stack(stack_entry.id()));
                                }
                            }
                        }
                        if *include_non_battlefield_cards {
                            for obj in self.window.cards().iter() {
                                if !matches!(
                                    obj.zone(),
                                    ObjectZone::Battlefield | ObjectZone::Stack
                                ) {
                                    candidates.push(TargetRef::Object(obj.id()));
                                }
                            }
                        }
                        if *include_players {
                            for seat in self.window.apnap_players()? {
                                candidates.push(TargetRef::Player(seat));
                            }
                        }
                        let mut legal_copies: Vec<(TargetRef, Vec<TargetChoice>)> = Vec::new();
                        for cand_ref in candidates {
                            if cand_ref == current_choice.target {
                                continue;
                            }
                            let mut changes = Vec::with_capacity(bound_targets.len());
                            let mut all_legal = true;
                            for bt in bound_targets {
                                let proposed = TargetChoice {
                                    target: cand_ref,
                                    ..bt.choice()
                                };
                                let legal = if target_on_stack {
                                    self.existing_entry_target_legal_with_primary(
                                        &target_entry,
                                        proposed,
                                        &evaluated,
                                        &source,
                                        Some(cand_ref),
                                    )?
                                } else if let Some(lki_body) =
                                    captured_copy_src.as_ref().and_then(|src| src.body())
                                {
                                    !self.protected_target_in_window(cand_ref, &source, &evaluated)
                                        && self.legal_body_target_in_with_source(
                                            lki_body,
                                            cand_ref,
                                            target_entry.controller(),
                                            TargetSourceContext {
                                                id: self.window.spell_object(&target_entry),
                                                names: None,
                                                related_player: None,
                                            },
                                            &evaluated,
                                        )
                                } else {
                                    false
                                };
                                if !legal {
                                    all_legal = false;
                                    break;
                                }
                                changes.push(proposed);
                            }
                            if all_legal {
                                legal_copies.push((cand_ref, changes));
                            }
                        }
                        // CR 707.10d: When an effect creates multiple copies of a spell or
                        // ability at once, the controller of the copies chooses the order in
                        // which they are placed onto the stack (bottom to top).
                        let ordered_copies: Vec<Vec<TargetChoice>> = if legal_copies.len() > 1 {
                            if let Some(reply) = self
                                .resolution_cursor_mut()
                                .and_then(|c| c.pending_prompt_reply.take())
                            {
                                let crate::toolbox::PromptChoiceReply::Targets(chosen_order) =
                                    reply
                                else {
                                    return Err(EffectError::WrongDecisionKind);
                                };
                                let mut by_ref: BTreeMap<TargetRef, Vec<TargetChoice>> =
                                    legal_copies.into_iter().collect();
                                let mut ordered = Vec::with_capacity(chosen_order.len());
                                for tref in chosen_order {
                                    if let Some(ch) = by_ref.remove(&tref) {
                                        ordered.push(ch);
                                    }
                                }
                                ordered.extend(by_ref.into_values());
                                ordered
                            } else {
                                let target_candidates: Vec<TargetRef> =
                                    legal_copies.iter().map(|(t, _)| *t).collect();
                                let count = target_candidates.len();
                                let frame = crate::toolbox::PromptChoiceFrame {
                                    revision: self.revision,
                                    entry: entry.id(),
                                    instruction: index,
                                    chooser: copy_seat,
                                    category: crate::toolbox::ChoiceCategory::Generic,
                                    domain: crate::toolbox::ResolvedPromptDomain::Targets {
                                        candidates: target_candidates,
                                        min: count,
                                        max: count,
                                    },
                                };
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.pending_prompt_frame = Some(frame.clone());
                                }
                                return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(
                                    frame,
                                )));
                            }
                        } else {
                            legal_copies.into_iter().map(|(_, ch)| ch).collect()
                        };
                        for changes in ordered_copies {
                            let before = self.rules_snapshot(None)?;
                            let occ = if is_spell {
                                let copy_src = if target_on_stack {
                                    match self.capture_copy_source(target_id, 0.into()) {
                                        Ok(src) => src,
                                        Err(_) => match captured_copy_src.clone() {
                                            Some(src) => src,
                                            None => break,
                                        },
                                    }
                                } else if let Some(src) = captured_copy_src.clone() {
                                    src
                                } else {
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
        spell: Option<ObjectId>,
    ) -> Option<Option<crate::mana::ManaPayment>> {
        if cost.generic == 0.into() && cost.required.values().all(|amt| *amt == 0.into()) {
            return Some(None);
        }
        let policy = spell.map_or_else(
            || self.general_mana_spend_policy(actor),
            |id| self.cast_mana_spend_policy(actor, id),
        );
        let spend = self
            .auto_pay_mana_with_policy(cost, &policy, actor, &BTreeMap::new())
            .ok()?;
        Some(Some(crate::mana::ManaPayment {
            from_lots: BTreeMap::new(),
            spend,
        }))
    }

    fn apply_static_immediate_cast_cost_modifiers(
        &self,
        card_id: ObjectId,
        caster: SeatId,
        program: &Program,
        is_copy_card: bool,
        evaluated: &EvaluatedCharacteristics,
        price: &mut crate::mana::ManaCost,
    ) {
        let Some(card) = self.window.cards().get(card_id) else {
            return;
        };
        let Some(view) = evaluated.get(card_id) else {
            return;
        };
        let mut face_view = view.clone();
        face_view.controller = Some(caster);
        face_view.current_types = program.card_types.clone();
        face_view.current_colors = program.defined_colors();
        face_view.defined.mana_value = program.mana_value();
        face_view.current_names = program.names.clone();
        face_view.current_supertypes = program.supertypes.clone();
        face_view.current_spell_subtypes = program.spell_subtypes.clone();
        face_view.current_creature_subtypes = program.creature_subtypes.clone();
        face_view.current_artifact_subtypes = program.artifact_subtypes.clone();
        face_view.current_enchantment_subtypes = program.enchantment_subtypes.clone();
        face_view.current_land_subtypes = program.land_subtypes.clone();
        face_view.keywords = program.printed_keywords.clone();
        let aura_or_equipment = face_view
            .current_enchantment_subtypes
            .contains(&crate::program::EnchantmentSubtype::Aura)
            || face_view
                .current_artifact_subtypes
                .contains(&crate::program::ArtifactSubtype::Equipment);
        let cast_zone = card.zone();
        let cast_owner = card.owner();
        let mut total_increase: i64 = 0;
        let mut total_discount: i64 = 0;
        let matches_spell_filter = |matching: &crate::program::SpellFilter,
                                    perm: &crate::characteristics::ObjectCharacteristics,
                                    p_ctrl: SeatId|
         -> bool {
            if matching.target_shape != crate::program::SpellTargetShape::Any
                || matching.ordinal_this_turn.is_some()
                || !matches!(
                    matching.special,
                    crate::program::SpellSpecialFilter::None
                        | crate::program::SpellSpecialFilter::ChosenEntryCreatureType
                )
                || (matching.card_only && is_copy_card)
            {
                return false;
            }
            let zone_ok = match matching.cast_zone {
                crate::program::SpellCastZoneFilter::Any => true,
                crate::program::SpellCastZoneFilter::OwnLibrary => {
                    cast_zone == ObjectZone::Library(p_ctrl)
                }
                crate::program::SpellCastZoneFilter::Graveyard => {
                    matches!(cast_zone, ObjectZone::Graveyard(_))
                }
                crate::program::SpellCastZoneFilter::Exile => cast_zone == ObjectZone::Exile,
                crate::program::SpellCastZoneFilter::Hand => {
                    matches!(cast_zone, ObjectZone::Hand(_))
                }
                crate::program::SpellCastZoneFilter::NotOwnersHand => {
                    cast_zone != ObjectZone::Hand(cast_owner)
                }
                crate::program::SpellCastZoneFilter::LinkedExile => {
                    cast_zone == ObjectZone::Exile
                        && (self
                            .characteristics
                            .linked_exiles
                            .get(&perm.object)
                            .is_some_and(|ids| ids.contains(&card_id))
                            || self
                                .characteristics
                                .imprinted_cards
                                .get(&perm.object)
                                .is_some_and(|ids| ids.contains(&card_id)))
                }
                crate::program::SpellCastZoneFilter::ZoneMask(mask) => {
                    crate::program::SpellCastZoneFilter::matches_zone_mask(
                        mask,
                        matches!(cast_zone, ObjectZone::Hand(_)),
                        matches!(cast_zone, ObjectZone::Graveyard(_)),
                        cast_zone == ObjectZone::Exile,
                        matches!(cast_zone, ObjectZone::Library(_)),
                        cast_zone == ObjectZone::Command,
                    )
                }
            };
            if !zone_ok {
                return false;
            }
            matching.matches_characteristics(
                &face_view,
                aura_or_equipment,
                perm.entry_creature_type,
            ) && self.spell_filter_matches_chosen_name(*matching, &face_view, Some(perm.object))
                && self.matches_object_filter(
                    matching.object,
                    &face_view,
                    p_ctrl,
                    Some(perm.object),
                    &BTreeSet::new(),
                    evaluated,
                )
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(p_ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::CostModifier {
                    modifier, ..
                } = ab
                else {
                    continue;
                };
                let eval_discount_amount =
                    |amount: &crate::characteristics::SpellDiscount, perm_obj: ObjectId| -> i64 {
                        match amount {
                            crate::characteristics::SpellDiscount::Fixed(n) => i64::from(n.get()),
                            crate::characteristics::SpellDiscount::Dynamic(expr) => {
                                let delta = if expr.is_world_evaluable() {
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
                                        source: perm_obj,
                                        controller: caster,
                                        name_rules: &self.name_rules,
                                        trigger_subject: Some(card_id),
                                        related_player: None,
                                        defending_player: None,
                                        mana: Some(&self.mana),
                                    };
                                    crate::characteristics::eval_world_value_expr(&ctx, expr)
                                        .max(0.into())
                                } else {
                                    self.resolve_value_expr_with_source(
                                        caster,
                                        expr,
                                        None,
                                        Some(perm_obj),
                                    )
                                    .unwrap_or_else(|_| 0.into())
                                    .max(0.into())
                                };
                                delta.to_usize().unwrap_or(0) as i64
                            }
                            crate::characteristics::SpellDiscount::SourcePlusOneCounters => {
                                self.characteristics
                                    .counters(perm_obj)
                                    .plus_one
                                    .to_usize()
                                    .unwrap_or(0) as i64
                            }
                            crate::characteristics::SpellDiscount::PerExperienceCounter(n) => {
                                let exp = self
                                    .characteristics
                                    .player_counter_count(
                                        caster,
                                        &crate::effects::CounterKind::Experience,
                                    )
                                    .to_usize()
                                    .unwrap_or(0);
                                (exp as i64).saturating_mul(i64::from(n.get()))
                            }
                            _ => 0,
                        }
                    };
                match modifier {
                    crate::characteristics::SpellCostModifier::Increase {
                        controller: ctrl_sel,
                        matching,
                        amount,
                    } => {
                        let applies = match ctrl_sel {
                            crate::characteristics::ControllerSelector::Any => true,
                            crate::characteristics::ControllerSelector::SourceController => {
                                p_ctrl == caster
                            }
                            crate::characteristics::ControllerSelector::Opponents => self
                                .opponents_of(p_ctrl)
                                .is_ok_and(|opps| opps.contains(&caster)),
                            crate::characteristics::ControllerSelector::NotSourceController => {
                                p_ctrl != caster
                            }
                            _ => false,
                        };
                        if applies && matches_spell_filter(matching, perm, p_ctrl) {
                            total_increase += eval_discount_amount(amount, perm.object);
                        }
                    }
                    crate::characteristics::SpellCostModifier::Discount {
                        any_player,
                        opponents_only,
                        matching,
                        amount,
                    } => {
                        let applies = if *any_player {
                            true
                        } else if *opponents_only {
                            self.opponents_of(p_ctrl)
                                .is_ok_and(|opps| opps.contains(&caster))
                        } else {
                            p_ctrl == caster
                        };
                        if applies && matches_spell_filter(matching, perm, p_ctrl) {
                            total_discount += eval_discount_amount(amount, perm.object);
                        }
                    }
                    _ => {}
                }
            }
        }
        // CR 601.2f: Apply cost increases before cost reductions.
        if total_increase > 0 {
            price.generic = price.generic.plus(&total_increase.into());
        }
        if total_discount > 0 {
            price.generic = price.generic.minus(&total_discount.into()).max(0.into());
        }
    }

    /// CR 601.3e / 709.3a / 715.3a / 702.102a: Determine the first playable spell (or land, if
    /// permitted) face for `card_id` under `spec`, honoring `required_mv` and `extra_filter`
    /// against the proposed spell face rather than the card's off-stack characteristics.
    #[allow(clippy::too_many_arguments)]
    fn immediate_cast_playable_face(
        &self,
        card_id: ObjectId,
        caster: SeatId,
        entry_controller: SeatId,
        ability_source: Option<ObjectId>,
        spec: &crate::toolbox::ImmediateCastSpec,
        evaluated: &EvaluatedCharacteristics,
        required_mv: Option<&RulesInteger>,
        extra_filter: Option<crate::program::ObjectFilter>,
    ) -> Result<Option<ImmediateFace>, EffectError> {
        let Some(card) = self.window.cards().get(card_id) else {
            return Ok(None);
        };
        let Some(base_program) = card.card_id().and_then(|c| self.programs.get(&c)) else {
            return Ok(None);
        };
        // CR 707.14: Allow casting a copy of a face-down permanent on the battlefield whose
        // underlying noted card is an instant or sorcery (e.g. Magar of the Magic Strings).
        let magar_face_down_copy = card.zone() == ObjectZone::Battlefield
            && spec.copy_card
            && card.face_down().is_some()
            && (base_program.has_type(CardType::Instant)
                || base_program.has_type(CardType::Sorcery));
        if matches!(card.zone(), ObjectZone::Battlefield | ObjectZone::Stack)
            && !magar_face_down_copy
        {
            return Ok(None);
        }
        // Enumerate castable faces per CR 601.3e / 709.3a / 715.3a.
        // Note: Fuse (CR 702.102a) applies only while casting from a player's hand, never from
        // library/exile; individual split halves are evaluated separately.
        let mut faces: Vec<(&Program, Option<crate::program::SplitHalf>, bool)> = Vec::new();
        if let Some(split) = base_program.split.as_deref()
            && !split.is_room()
        {
            if !split.aftermath || !matches!(card.zone(), ObjectZone::Graveyard(_)) {
                faces.push((&split.left, Some(crate::program::SplitHalf::Left), false));
            }
            if !split.aftermath || matches!(card.zone(), ObjectZone::Graveyard(_)) {
                faces.push((&split.right, Some(crate::program::SplitHalf::Right), false));
            }
        } else if base_program.has_type(CardType::Land) && !spec.allow_lands {
            if let Some(adv) = base_program.adventure.as_deref() {
                faces.push((adv, None, true));
            }
        } else {
            faces.push((base_program, None, false));
            if let Some(adv) = base_program.adventure.as_deref() {
                faces.push((adv, None, true));
            }
        }
        for (program, split_half, is_adventure) in faces {
            if let Some(flt) = extra_filter {
                let Some(view) = evaluated.get(card_id) else {
                    continue;
                };
                let matches = if split_half.is_none() && !is_adventure {
                    self.matches_object_filter(
                        flt,
                        view,
                        entry_controller,
                        ability_source,
                        &BTreeSet::new(),
                        evaluated,
                    )
                } else {
                    let mut face_view = view.clone();
                    face_view.current_types = program.card_types.clone();
                    face_view.current_colors = program.defined_colors();
                    face_view.defined.mana_value = program.mana_value();
                    face_view.current_names = program.names.clone();
                    face_view.current_supertypes = program.supertypes.clone();
                    face_view.current_spell_subtypes = program.spell_subtypes.clone();
                    face_view.current_creature_subtypes = program.creature_subtypes.clone();
                    face_view.current_artifact_subtypes = program.artifact_subtypes.clone();
                    face_view.current_enchantment_subtypes = program.enchantment_subtypes.clone();
                    face_view.current_land_subtypes = program.land_subtypes.clone();
                    face_view.keywords = program.printed_keywords.clone();
                    self.matches_object_filter(
                        flt,
                        &face_view,
                        entry_controller,
                        ability_source,
                        &BTreeSet::new(),
                        evaluated,
                    )
                };
                if !matches {
                    continue;
                }
            }
            if let Some(req) = required_mv
                && (program.has_type(CardType::Land) || program.mana_value() != *req)
            {
                continue;
            }
            if program.has_type(CardType::Land) {
                if !spec.allow_lands || !self.is_active_seat(caster) {
                    continue;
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
                    continue;
                }
                let used = RulesInteger::from_usize(usize::from(
                    self.characteristics
                        .lands_played_this_turn
                        .get(&caster)
                        .copied()
                        .unwrap_or(0),
                ));
                if used < self.land_play_allowance(caster)? {
                    return Ok(Some(ImmediateFace {
                        program: program.clone(),
                        split_half: None,
                        adventure: false,
                        printed_modes: Vec::new(),
                        mode_limit: 0,
                    }));
                }
                continue;
            }
            if !spec.without_paying_mana_cost
                && !spec.pay_suspend_cost
                && matches!(&program.kind, crate::program::ProgramKind::Spell(s) if s.uncastable_mana_cost)
            {
                continue;
            }
            if spec.pay_life_equal_to_mv {
                let mv = program.mana_value();
                if mv.is_positive() {
                    let life = self.life.get(caster).cloned().unwrap_or_else(|| 0.into());
                    if life < mv {
                        continue;
                    }
                }
            }
            if spec.pay_suspend_cost
                && !spec.without_paying_mana_cost
                && program
                    .exile_action
                    .as_ref()
                    .and_then(crate::program::ExileAction::suspend_mana_cost)
                    .is_none()
            {
                continue;
            }
            let affordable = |indices: &[u8]| -> Result<_, EffectError> {
                let (price, _) = self.immediate_price(
                    card_id,
                    caster,
                    program,
                    spec,
                    evaluated,
                    indices,
                    indices.len(),
                )?;
                Ok(self
                    .allocate_mana_from_pool(caster, &price, Some(card_id))
                    .is_some()
                    || (spec.land_mana_abilities_only
                        && self
                            .plan_land_mana_for_cost(caster, &price, Some(card_id), evaluated)
                            .is_some()))
            };
            if !affordable(&[])? {
                continue;
            }
            // CR 601.3 / 101.2: Exclude faces prohibited by static, temporary, zone,
            // or global spell-casting restrictions (e.g. Drannith Magistrate, Rule of Law,
            // Teferi, Lavinia, Grafdigger's Cage) before offering them in an immediate-cast prompt.
            let Some(base_view) = evaluated.get(card_id) else {
                continue;
            };
            let face_view_owned;
            let spell_view = if spec.face_down_creature {
                let mut fv = base_view.clone();
                fv.current_types = [CardType::Creature].into_iter().collect();
                fv.current_colors.clear();
                fv.defined.mana_value = 0.into();
                fv.current_names = spellwake_contracts::names::ObjectNames::nameless();
                fv.current_supertypes.clear();
                fv.current_spell_subtypes.clear();
                fv.current_creature_subtypes.clear();
                fv.current_artifact_subtypes.clear();
                fv.current_enchantment_subtypes.clear();
                fv.current_land_subtypes.clear();
                fv.keywords.clear();
                face_view_owned = fv;
                &face_view_owned
            } else if split_half.is_some() || is_adventure || magar_face_down_copy {
                let mut fv = base_view.clone();
                fv.current_types = program.card_types.clone();
                fv.current_colors = program.defined_colors();
                fv.defined.mana_value = program.mana_value();
                fv.current_names = program.names.clone();
                fv.current_supertypes = program.supertypes.clone();
                fv.current_spell_subtypes = program.spell_subtypes.clone();
                fv.current_creature_subtypes = program.creature_subtypes.clone();
                fv.current_artifact_subtypes = program.artifact_subtypes.clone();
                fv.current_enchantment_subtypes = program.enchantment_subtypes.clone();
                fv.current_land_subtypes = program.land_subtypes.clone();
                fv.keywords = program.printed_keywords.clone();
                face_view_owned = fv;
                &face_view_owned
            } else {
                base_view
            };
            let aura_or_equipment = !spec.face_down_creature
                && ((matches!(
                    program.permanent().and_then(|p| p.attachment.as_ref()),
                    Some(crate::attachment::AttachmentKind::Aura(_))
                ) && spell_view.has_type(CardType::Enchantment))
                    || (spell_view.has_type(CardType::Artifact)
                        && program.permanent().and_then(|p| p.attachment.as_ref())
                            == Some(&crate::attachment::AttachmentKind::Equipment)));
            let cast_program = if spec.face_down_creature {
                None
            } else {
                Some(program)
            };
            match self.check_spell_cast_prohibitions(
                card_id,
                card,
                caster,
                program,
                cast_program,
                spell_view,
                aura_or_equipment,
                evaluated,
                None,
            ) {
                Ok(()) => {}
                Err(
                    EffectError::CastingFromZoneProhibited
                    | EffectError::SplitSecond
                    | EffectError::OpponentActionProhibited
                    | EffectError::SpellCastLimitReached
                    | EffectError::LegendarySpellPrerequisite
                    | EffectError::ChosenNameProhibitsCasting,
                ) => continue,
                Err(error) => return Err(error),
            }
            let mut printed_modes = Vec::new();
            let mut mode_limit = 0;
            // The primary body is only the first printed mode. A missing target
            // for it must not suppress a different legal choice.
            if let crate::program::ProgramKind::Spell(spell) = &program.kind {
                let modes = spell.modes.as_ref();
                let required = modes.map_or(1, |m| {
                    if m.allow_repeat && m.minimum != 0 {
                        1
                    } else {
                        usize::from(m.minimum)
                    }
                });
                for (idx, body) in std::iter::once(&spell.body)
                    .chain(modes.into_iter().flat_map(|m| &m.additional))
                    .enumerate()
                {
                    let mode = u8::try_from(idx).map_err(|_| EffectError::InvalidCastResource)?;
                    if modes.is_some_and(|m| !m.mode_costs.is_empty()) && !affordable(&[mode])? {
                        continue;
                    }
                    if let crate::program::BodyTarget::MultiTarget(ms) = &*body.target {
                        let prot =
                            protection::ProtectionSource::from(base_view).with_controller(caster);
                        let src_ctx = TargetSourceContext {
                            id: Some(card_id),
                            names: Some(&base_view.current_names),
                            related_player: None,
                        };
                        if self
                            .multi_target_slot_domains(
                                ms,
                                caster,
                                src_ctx,
                                &prot,
                                None,
                                0,
                                &BTreeMap::new(),
                                evaluated,
                                None,
                            )?
                            .is_none()
                        {
                            continue;
                        }
                    } else if *body.target != crate::program::BodyTarget::None {
                        let snap = self.rules_snapshot(None)?;
                        let app = snap.view().appearance(card_id);
                        let domain = self.trigger_target_domain(body, caster, app.as_ref())?;
                        if domain.len()
                            < body
                                .permanent_target_bounds()
                                .or_else(|| body.graveyard_target_bounds())
                                .map_or(1, |(min, _)| min)
                        {
                            continue;
                        }
                    }
                    printed_modes.push(mode);
                }
                if printed_modes.len() < required {
                    continue;
                }
                if let Some(modes) = modes {
                    mode_limit = usize::from(modes.maximum)
                        .saturating_add(usize::from(spec.bonus_max_modes))
                        .min(usize::from(u8::MAX));
                    if !modes.allow_repeat || printed_modes.is_empty() {
                        mode_limit = mode_limit.min(printed_modes.len());
                    }
                    if let Some((count, candidates)) =
                        self.immediate_escalation(modes, card_id, caster, evaluated)
                    {
                        mode_limit = mode_limit.min(1 + candidates.len() / count);
                    }
                    // Even free modes must pay the escalating price. For
                    // mixed mode prices the exact selection is checked again.
                    if modes.escalate_mana.is_some() {
                        let (mut low, mut high) = (mode_limit.min(1), mode_limit);
                        while low < high {
                            let mid = low + (high - low).div_ceil(2);
                            let (price, _) = self.immediate_price(
                                card_id,
                                caster,
                                program,
                                spec,
                                evaluated,
                                &[],
                                mid,
                            )?;
                            if self
                                .allocate_mana_from_pool(caster, &price, Some(card_id))
                                .is_some()
                                || (spec.land_mana_abilities_only
                                    && self
                                        .plan_land_mana_for_cost(
                                            caster,
                                            &price,
                                            Some(card_id),
                                            evaluated,
                                        )
                                        .is_some())
                            {
                                low = mid;
                            } else {
                                high = mid - 1;
                            }
                        }
                        mode_limit = low;
                    }
                    if mode_limit < usize::from(modes.minimum) {
                        continue;
                    }
                }
            }
            return Ok(Some(ImmediateFace {
                program: program.clone(),
                split_half,
                adventure: is_adventure,
                printed_modes,
                mode_limit,
            }));
        }
        Ok(None)
    }

    fn next_immediate_slot(
        &self,
        ms: &crate::program::MultiTargetSpec,
        caster: SeatId,
        state: &mut PendingImmediateCastState,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<Option<crate::toolbox::ResolvedPromptDomain>, EffectError> {
        let view = evaluated
            .get(state.card_id)
            .ok_or(EffectError::InconsistentProgram)?;
        let prot = protection::ProtectionSource::from(view).with_controller(caster);
        let src_ctx = TargetSourceContext {
            id: Some(state.card_id),
            names: Some(&view.current_names),
            related_player: None,
        };
        let slots = self
            .multi_target_slot_domains(
                ms,
                caster,
                src_ctx,
                &prot,
                None,
                0,
                &BTreeMap::new(),
                evaluated,
                None,
            )?
            .ok_or(EffectError::IllegalTarget)?;
        let mut earlier: BTreeMap<u8, Vec<(Option<crate::TargetId>, TargetRef)>> = BTreeMap::new();
        for (index, mut slot) in slots.into_iter().enumerate() {
            if let Some(chosen) = state.slot_targets.get(index) {
                earlier
                    .entry(slot.slot_index)
                    .or_default()
                    .extend(chosen.iter().map(|&target| (None, target)));
                continue;
            }
            slot.targets.retain(|&target| {
                slot.relations.iter().all(|&relation| {
                    let bound = earlier
                        .get(&relation.referenced_slot())
                        .map_or(&[][..], Vec::as_slice);
                    self.target_satisfies_relation(relation, target, bound, evaluated, None)
                })
            });
            if slot.targets.len() < slot.minimum {
                return Err(EffectError::IllegalTarget);
            }
            slot.maximum = slot.maximum.min(slot.targets.len());
            if slot.maximum > 0 {
                return Ok(Some(crate::toolbox::ResolvedPromptDomain::Targets {
                    candidates: slot.targets,
                    min: slot.minimum,
                    max: slot.maximum,
                }));
            }
            state.slot_targets.push(Vec::new());
        }
        Ok(None)
    }

    /// Escalate repeats the same object cost for each mode after the first.
    /// Offer a single distinct-object choice for the entire payment, then
    /// let the ordinary extra-cost executor validate each repetition.
    fn immediate_escalation(
        &self,
        modes: &crate::program::SpellModes,
        card_id: ObjectId,
        caster: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<(usize, Vec<ObjectId>)> {
        use crate::activated::ExtraActivationCost as Cost;
        let mut selected = modes
            .escalate_extra_costs
            .iter()
            .filter(|cost| cost.uses_selected_objects());
        let cost = selected.next()?;
        if selected.next().is_some() {
            return Some((1, Vec::new()));
        }
        let (filter, count) = match cost {
            Cost::DiscardCards {
                filter,
                count: Some(n),
                whole_hand: false,
                random: false,
                distinct_names: false,
            }
            | Cost::TapPermanent {
                filter,
                count: Some(n),
                min_total_power: None,
                ..
            }
            | Cost::SacrificePermanent {
                filter,
                count: Some(n),
                count_expr: None,
                distinct_names: false,
            } => (*filter, usize::from(n.get())),
            _ => return Some((1, Vec::new())),
        };
        let excluded = BTreeSet::new();
        let candidates = self
            .window
            .cards()
            .iter()
            .filter_map(|obj| {
                let id = obj.id();
                let view = evaluated.get(id)?;
                let eligible = match cost {
                    Cost::DiscardCards { .. } => {
                        obj.zone() == ObjectZone::Hand(caster)
                            && obj.card_id().is_some()
                            && id != card_id
                    }
                    Cost::TapPermanent { exclude_source, .. } => {
                        view.zone == ObjectZone::Battlefield
                            && view.controller == Some(caster)
                            && (!exclude_source || id != card_id)
                            && obj.tapped() == Some(false)
                            && !view.cant_become_tapped_except_attacking
                    }
                    Cost::SacrificePermanent { .. } => {
                        view.zone == ObjectZone::Battlefield
                            && view.controller == Some(caster)
                            && !evaluated.sacrifice_prohibited(id)
                            && !self.cost_sacrifice_prohibited(evaluated, id)
                    }
                    _ => false,
                };
                (eligible
                    && self.matches_object_filter(
                        filter,
                        view,
                        caster,
                        Some(card_id),
                        &excluded,
                        evaluated,
                    ))
                .then_some(id)
            })
            .collect();
        Some((count, candidates))
    }

    #[allow(clippy::too_many_arguments)]
    fn immediate_price(
        &self,
        card_id: ObjectId,
        caster: SeatId,
        program: &Program,
        spec: &crate::toolbox::ImmediateCastSpec,
        evaluated: &EvaluatedCharacteristics,
        announced: &[u8],
        mode_count: usize,
    ) -> Result<(ManaCost, bool), EffectError> {
        let mut price = if spec.without_paying_mana_cost {
            crate::mana::ManaCost::free()
        } else if spec.pay_suspend_cost {
            program
                .exile_action
                .as_ref()
                .and_then(crate::program::ExileAction::suspend_mana_cost)
                .ok_or(EffectError::InvalidCastResource)?
                .clone()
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
        // CR 118.9d: waiving the printed cost does not waive mode costs
        // or escalation. Charge each occurrence, including repeated modes.
        let mut modal_cost = false;
        if let crate::program::ProgramKind::Spell(spell) = &program.kind
            && let Some(modes) = &spell.modes
        {
            let mut add = |cost: &ManaCost| {
                modal_cost = true;
                price.generic = price.generic.plus(&cost.generic);
                for (&color, amount) in &cost.required {
                    let slot = price.required.entry(color).or_insert_with(|| 0.into());
                    *slot = slot.plus(amount);
                }
            };
            for &mode in announced {
                if !modes.mode_costs.is_empty() {
                    add(modes
                        .mode_costs
                        .get(usize::from(mode))
                        .ok_or(EffectError::InvalidCastResource)?);
                }
            }
            if let Some(cost) = &modes.escalate_mana {
                for _ in 1..mode_count {
                    add(cost);
                }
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
        if !spec.without_paying_mana_cost || spec.extra_mana_cost.is_some() || modal_cost {
            self.apply_static_immediate_cast_cost_modifiers(
                card_id,
                caster,
                program,
                spec.copy_card,
                evaluated,
                &mut price,
            );
        }
        Ok((price, modal_cost))
    }

    fn immediate_mode_body(
        spell: &crate::program::SpellDefinition,
        mode: u8,
    ) -> Result<&ExecutableBody, EffectError> {
        if mode == 0 {
            Ok(&spell.body)
        } else {
            spell
                .modes
                .as_ref()
                .and_then(|m| m.additional.get(usize::from(mode - 1)))
                .ok_or(EffectError::InvalidCastResource)
        }
    }

    #[inline(never)]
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
        let required_mv = match spec.required_mana_value.as_deref() {
            Some(expr) => Some(self.resolve_value_expr(entry.controller(), expr)?),
            None => None,
        };
        // CR 601.3e / 715.3a / 709.3a: When casting spells (not playing lands) from a filtered
        // bound/query pool (e.g. Etali "nonland cards exiled this way"), evaluate the filter
        // against each card's castable spell faces (Adventure / Split halves) rather than
        // dropping land-Adventures based on their off-stack characteristics.
        let (raw_candidates, extra_filter) = if !spec.allow_lands {
            match &spec.query {
                crate::toolbox::ObjectQuery::BoundFiltered { binding, filter } => (
                    self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        &crate::toolbox::ObjectQuery::Bound(*binding),
                        self.resolution_cursor(),
                    )?,
                    Some(**filter),
                ),
                crate::toolbox::ObjectQuery::Filtered { source, filter } => (
                    self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        source,
                        self.resolution_cursor(),
                    )?,
                    Some(**filter),
                ),
                crate::toolbox::ObjectQuery::ZoneScan {
                    zone,
                    filter,
                    slice,
                } => (
                    self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        &crate::toolbox::ObjectQuery::ZoneScan {
                            zone: zone.clone(),
                            filter: Box::new(crate::program::ObjectFilter::any()),
                            slice: slice.clone(),
                        },
                        self.resolution_cursor(),
                    )?,
                    Some(**filter),
                ),
                _ => (
                    self.eval_object_query_at(
                        entry.controller(),
                        Some(entry),
                        &spec.query,
                        self.resolution_cursor(),
                    )?,
                    None,
                ),
            }
        } else {
            (
                self.eval_object_query_at(
                    entry.controller(),
                    Some(entry),
                    &spec.query,
                    self.resolution_cursor(),
                )?,
                None,
            )
        };
        let evaluated = self.evaluated_characteristics()?;
        let ability_source = self.entry_source_object(Some(entry));
        // CR 107.3i / 707.10: Bind dynamic `ManaValueAtMostX` / `chosen_x` bounds on extracted
        // filters before passing them to `immediate_cast_playable_face`, since `eval_object_query_at`
        // ran with `ObjectFilter::any()`.
        let extra_filter = extra_filter.map(|f| {
            self.bind_filter_chosen_x(
                f,
                entry.controller(),
                Some(entry),
                self.resolution_cursor(),
                ability_source,
            )
        });
        let mut eligible = Vec::new();
        let mut eligible_faces = BTreeMap::new();
        for id in raw_candidates {
            if !eligible.contains(&id)
                && let Some(face) = self.immediate_cast_playable_face(
                    id,
                    caster,
                    entry.controller(),
                    ability_source,
                    spec,
                    &evaluated,
                    required_mv.as_ref(),
                    extra_filter,
                )?
            {
                eligible.push(id);
                eligible_faces.insert(id, face);
            }
        }
        if eligible.is_empty() {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.pending_immediate_cast_queue.clear();
                let prior_casts = std::mem::take(&mut cursor.results.pending_immediate_cast_count);
                cursor.results.last_action_succeeded = prior_casts > 0;
                cursor.results.last_action_count = Some(RulesInteger::from_usize(prior_casts));
                if let Some(slot) = spec.bind_succeeded {
                    cursor
                        .env
                        .bind(slot, crate::toolbox::ExecValue::Bool(prior_casts > 0));
                }
                if prior_casts == 0
                    && let Some(slot) = spec.bind_cast_as_spell
                {
                    cursor
                        .env
                        .bind(slot, crate::toolbox::ExecValue::Bool(false));
                }
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }

        let mut cast_state = if let Some(mut saved) = self
            .resolution_cursor_mut()
            .and_then(|c| c.results.pending_immediate_cast.take())
        {
            let reply = self
                .resolution_cursor_mut()
                .and_then(|c| c.pending_prompt_reply.take())
                .ok_or(EffectError::WrongDecisionKind)?;
            match reply {
                crate::toolbox::PromptChoiceReply::Options(idxs)
                    if saved.chosen_modes.is_none() =>
                {
                    let face = eligible_faces
                        .get(&saved.card_id)
                        .ok_or(EffectError::NotCastableSpell)?;
                    let selected = idxs
                        .into_iter()
                        .map(|idx| {
                            face.printed_modes
                                .get(usize::from(idx))
                                .copied()
                                .ok_or(EffectError::InvalidCastResource)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    saved.chosen_modes = Some(selected);
                }
                crate::toolbox::PromptChoiceReply::Objects(ids)
                    if saved.chosen_modes.is_some() && saved.escalation.is_none() =>
                {
                    saved.escalation = Some(ids);
                }
                crate::toolbox::PromptChoiceReply::Targets(chosen) => {
                    if let Some(ref idxs) = saved.chosen_modes {
                        let raw_idx = idxs
                            .get(saved.resolved_modes.len())
                            .copied()
                            .ok_or(EffectError::WrongDecisionKind)?;
                        let Some(ImmediateFace { program, .. }) =
                            eligible_faces.get(&saved.card_id)
                        else {
                            return Err(EffectError::NotCastableSpell);
                        };
                        let crate::program::ProgramKind::Spell(spell) = &program.kind else {
                            return Err(EffectError::InvalidCastResource);
                        };
                        let body = Self::immediate_mode_body(spell, raw_idx)?;
                        if body.target.is_multi_target() {
                            saved.slot_targets.push(chosen);
                        } else {
                            let bounded = body.permanent_target_bounds().is_some()
                                || body.graveyard_target_bounds().is_some();
                            saved.resolved_modes.push(crate::mana::CastMode {
                                mode: raw_idx,
                                target: if bounded {
                                    None
                                } else {
                                    chosen.first().copied()
                                },
                                targets: if bounded { chosen } else { Vec::new() },
                            });
                        }
                    } else {
                        let face_prog = eligible_faces
                            .get(&saved.card_id)
                            .map(|face| &face.program)
                            .or_else(|| {
                                self.window
                                    .cards()
                                    .get(saved.card_id)
                                    .and_then(GameObject::card_id)
                                    .and_then(|c| self.programs.get(&c))
                            });
                        let is_multi = face_prog.is_some_and(|p| {
                            matches!(
                                &p.kind,
                                crate::program::ProgramKind::Spell(spell)
                                    if spell.modes.is_none() && spell.body.target.is_multi_target()
                            )
                        });
                        let has_bounded_targets = face_prog.is_some_and(|p| {
                            matches!(
                                &p.kind,
                                crate::program::ProgramKind::Spell(spell)
                                    if spell.modes.is_none()
                                        && (spell.body.permanent_target_bounds().is_some()
                                            || spell.body.graveyard_target_bounds().is_some())
                            )
                        });
                        if is_multi {
                            saved.slot_targets.push(chosen);
                        } else if has_bounded_targets {
                            saved.permanent_targets = Some(chosen);
                        } else {
                            saved.single_target = chosen.into_iter().next();
                        }
                    }
                }
                _ => return Err(EffectError::WrongDecisionKind),
            }
            saved
        } else {
            let queued_card = self.resolution_cursor_mut().and_then(|c| {
                while let Some(next_id) = c.results.pending_immediate_cast_queue.pop_front() {
                    if eligible.contains(&next_id) {
                        return Some(next_id);
                    }
                }
                None
            });
            let chosen_id: Option<ObjectId> = if let Some(next_queued) = queued_card {
                Some(next_queued)
            } else if let Some(reply) = self
                .resolution_cursor_mut()
                .and_then(|c| c.pending_prompt_reply.take())
            {
                let crate::toolbox::PromptChoiceReply::Objects(ids) = reply else {
                    return Err(EffectError::WrongDecisionKind);
                };
                let mut iter = ids.into_iter().filter(|id| eligible.contains(id));
                let first = iter.next();
                if spec.allow_multiple
                    && let Some(cursor) = self.resolution_cursor_mut()
                {
                    cursor.results.pending_immediate_cast_queue.extend(iter);
                }
                first
            } else if self
                .resolution_cursor()
                .is_some_and(|c| c.results.pending_immediate_cast_count > 0)
            {
                None
            } else if spec.optional || eligible.len() > 1 {
                let min = usize::from(!spec.optional);
                let max = if spec.allow_multiple {
                    eligible.len()
                } else {
                    1
                };
                let offer = match eligible.as_slice() {
                    [id] if !eligible_faces[id].program.has_type(CardType::Land) => Some(*id),
                    _ => None,
                };
                let frame = crate::toolbox::PromptChoiceFrame {
                    revision: self.revision,
                    entry: entry.id(),
                    instruction: index,
                    chooser: caster,
                    category: crate::toolbox::ChoiceCategory::Generic,
                    domain: crate::toolbox::ResolvedPromptDomain::Objects {
                        candidates: eligible,
                        min,
                        max,
                        hidden: false,
                    },
                };
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.immediate_cast_offer = offer;
                    cursor.pending_prompt_frame = Some(frame.clone());
                }
                return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
            } else {
                eligible.into_iter().next()
            };

            let Some(card_id) = chosen_id else {
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.pending_immediate_cast_queue.clear();
                    let prior_casts =
                        std::mem::take(&mut cursor.results.pending_immediate_cast_count);
                    cursor.results.last_action_succeeded = prior_casts > 0;
                    cursor.results.last_action_count = Some(RulesInteger::from_usize(prior_casts));
                    if let Some(slot) = spec.bind_succeeded {
                        cursor
                            .env
                            .bind(slot, crate::toolbox::ExecValue::Bool(prior_casts > 0));
                    }
                    if prior_casts == 0
                        && let Some(slot) = spec.bind_cast_as_spell
                    {
                        cursor
                            .env
                            .bind(slot, crate::toolbox::ExecValue::Bool(false));
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            };

            let (split_half, adventure) = eligible_faces
                .get(&card_id)
                .map(|face| (face.split_half, face.adventure))
                .unwrap_or((None, false));
            PendingImmediateCastState {
                card_id,
                chosen_modes: None,
                escalation: None,
                resolved_modes: Vec::new(),
                mode_slots: BTreeMap::new(),
                single_target: None,
                permanent_targets: None,
                slot_targets: Vec::new(),
                split_half,
                adventure,
            }
        };
        let card_id = cast_state.card_id;
        let ImmediateFace {
            program: face_program,
            split_half,
            adventure: is_adventure,
            printed_modes,
            mode_limit,
        } = eligible_faces
            .remove(&card_id)
            .ok_or(EffectError::NotCastableSpell)?;

        let is_land = face_program.has_type(CardType::Land);

        if is_land && spec.allow_lands {
            let before = self.rules_snapshot(None)?;
            let (window, record) = self.window.record_land_play_during_resolution(
                self.window.revision(),
                caster,
                card_id,
                ObjectDestination::Battlefield { controller: caster },
            )?;
            self.window = window;
            let count = self
                .characteristics
                .lands_played_this_turn
                .entry(caster)
                .or_insert(0);
            *count = count.saturating_add(1);
            self.resolution_land_plays_consumed.push(caster);
            let movement = crate::object_identity::ObjectMovement {
                before: record.before.clone(),
                after: record.after.clone(),
            };
            self.characteristics
                .register_battlefield_entry(record.after.id())?;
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
            let mut has_more = false;
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.pending_immediate_cast_count += 1;
                let total = cursor.results.pending_immediate_cast_count;
                has_more = !cursor.results.pending_immediate_cast_queue.is_empty();
                if !has_more {
                    cursor.results.pending_immediate_cast_count = 0;
                }
                cursor.results.last_action_succeeded = true;
                cursor.results.last_action_count = Some(RulesInteger::from_usize(total));
                if let Some(slot) = spec.bind_succeeded {
                    cursor.env.bind(slot, crate::toolbox::ExecValue::Bool(true));
                }
                if let Some(slot) = spec.bind_cast_as_spell {
                    cursor
                        .env
                        .bind(slot, crate::toolbox::ExecValue::Bool(false));
                }
            }
            if !has_more {
                self.advance_instruction()?;
            }
            return Ok(StepOutcome::Continue);
        }

        // Spell cast (CR 608.2g)
        let program = face_program;
        let announced = cast_state.chosen_modes.as_deref().unwrap_or_default();
        let (price, modal_cost) = self.immediate_price(
            card_id,
            caster,
            &program,
            spec,
            &evaluated,
            announced,
            announced.len(),
        )?;
        // Reject an unaffordable combination on the mode reply. Do not leave
        // the player on a later target prompt with no payable completion.
        if modal_cost
            && self
                .allocate_mana_from_pool(caster, &price, Some(card_id))
                .is_none()
            && (!spec.land_mana_abilities_only
                || self
                    .plan_land_mana_for_cost(caster, &price, Some(card_id), &evaluated)
                    .is_none())
        {
            return Err(EffectError::InsufficientMana);
        }
        if let crate::program::ProgramKind::Spell(spell) = &program.kind {
            if let Some(modal) = &spell.modes {
                let capped_max = mode_limit;
                let min_modes = usize::from(modal.minimum);
                if cast_state.chosen_modes.is_none() {
                    let labels = printed_modes
                        .iter()
                        .map(|n| format!("Mode {}", usize::from(*n) + 1))
                        .collect::<Vec<_>>();
                    let frame = crate::toolbox::PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: caster,
                        category: crate::toolbox::ChoiceCategory::Modal,
                        domain: crate::toolbox::ResolvedPromptDomain::Options {
                            labels,
                            min: u8::try_from(min_modes).unwrap_or(1),
                            max: u8::try_from(capped_max).unwrap_or(u8::MAX),
                            allow_repeat: modal.allow_repeat,
                        },
                    };
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.pending_immediate_cast = Some(cast_state);
                        cursor.pending_prompt_frame = Some(frame.clone());
                    }
                    return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                }
                let snap = self.rules_snapshot(None)?;
                let app = snap.view().appearance(card_id);
                let idxs = cast_state.chosen_modes.clone().unwrap_or_default();
                while cast_state.resolved_modes.len() < idxs.len() {
                    let raw_idx = idxs[cast_state.resolved_modes.len()];
                    let body = Self::immediate_mode_body(spell, raw_idx)?;
                    if let crate::program::BodyTarget::MultiTarget(ms) = &*body.target {
                        if let Some(domain) =
                            self.next_immediate_slot(ms, caster, &mut cast_state, &evaluated)?
                        {
                            let frame = crate::toolbox::PromptChoiceFrame {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: caster,
                                category: crate::toolbox::ChoiceCategory::Generic,
                                domain,
                            };
                            if let Some(cursor) = self.resolution_cursor_mut() {
                                cursor.results.pending_immediate_cast = Some(cast_state);
                                cursor.pending_prompt_frame = Some(frame.clone());
                            }
                            return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                        }
                        // A skipped slot is a choice too. Keep the actual partition
                        // for composition alongside the ordinary flat announcement.
                        let slots = std::mem::take(&mut cast_state.slot_targets);
                        let targets = slots.iter().flatten().copied().collect();
                        cast_state
                            .mode_slots
                            .insert(cast_state.resolved_modes.len(), slots);
                        cast_state.resolved_modes.push(crate::mana::CastMode {
                            mode: raw_idx,
                            target: None,
                            targets,
                        });
                        continue;
                    }
                    if *body.target != crate::program::BodyTarget::None {
                        let domain = self.trigger_target_domain(body, caster, app.as_ref())?;
                        let (min, max) = body
                            .permanent_target_bounds()
                            .or_else(|| body.graveyard_target_bounds())
                            .unwrap_or((1, 1));
                        if domain.len() < min {
                            return Err(EffectError::IllegalTarget);
                        }
                        if !domain.is_empty() {
                            let frame = crate::toolbox::PromptChoiceFrame {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: caster,
                                category: crate::toolbox::ChoiceCategory::Generic,
                                domain: crate::toolbox::ResolvedPromptDomain::Targets {
                                    candidates: domain,
                                    min,
                                    max,
                                },
                            };
                            if let Some(cursor) = self.resolution_cursor_mut() {
                                cursor.results.pending_immediate_cast = Some(cast_state);
                                cursor.pending_prompt_frame = Some(frame.clone());
                            }
                            return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                        }
                    }
                    cast_state.resolved_modes.push(crate::mana::CastMode {
                        mode: raw_idx,
                        target: None,
                        targets: Vec::new(),
                    });
                }
                if idxs.len() > 1
                    && cast_state.escalation.is_none()
                    && let Some((count, candidates)) =
                        self.immediate_escalation(modal, card_id, caster, &evaluated)
                {
                    let needed = count * (idxs.len() - 1);
                    if needed > candidates.len() {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let frame = crate::toolbox::PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: caster,
                        category: crate::toolbox::ChoiceCategory::Generic,
                        domain: crate::toolbox::ResolvedPromptDomain::Objects {
                            candidates,
                            min: needed,
                            max: needed,
                            hidden: false,
                        },
                    };
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.pending_immediate_cast = Some(cast_state);
                        cursor.pending_prompt_frame = Some(frame.clone());
                    }
                    return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                }
            } else if let crate::program::BodyTarget::MultiTarget(ms) = &*spell.body.target {
                if let Some(domain) =
                    self.next_immediate_slot(ms, caster, &mut cast_state, &evaluated)?
                {
                    let frame = crate::toolbox::PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: caster,
                        category: crate::toolbox::ChoiceCategory::Generic,
                        domain,
                    };
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.pending_immediate_cast = Some(cast_state);
                        cursor.pending_prompt_frame = Some(frame.clone());
                    }
                    return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                }
            } else if let Some((min_t, max_t)) = spell
                .body
                .permanent_target_bounds()
                .or_else(|| spell.body.graveyard_target_bounds())
            {
                if cast_state.permanent_targets.is_none() {
                    let snap = self.rules_snapshot(None)?;
                    let app = snap.view().appearance(card_id);
                    let domain = self.trigger_target_domain(&spell.body, caster, app.as_ref())?;
                    if domain.len() >= min_t {
                        let frame = crate::toolbox::PromptChoiceFrame {
                            revision: self.revision,
                            entry: entry.id(),
                            instruction: index,
                            chooser: caster,
                            category: crate::toolbox::ChoiceCategory::Generic,
                            domain: crate::toolbox::ResolvedPromptDomain::Targets {
                                candidates: domain,
                                min: min_t,
                                max: max_t,
                            },
                        };
                        if let Some(cursor) = self.resolution_cursor_mut() {
                            cursor.results.pending_immediate_cast = Some(cast_state);
                            cursor.pending_prompt_frame = Some(frame.clone());
                        }
                        return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                    }
                }
            } else if *spell.body.target != crate::program::BodyTarget::None
                && cast_state.single_target.is_none()
            {
                let snap = self.rules_snapshot(None)?;
                let app = snap.view().appearance(card_id);
                let domain = self.trigger_target_domain(&spell.body, caster, app.as_ref())?;
                if !domain.is_empty() {
                    let frame = crate::toolbox::PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: caster,
                        category: crate::toolbox::ChoiceCategory::Generic,
                        domain: crate::toolbox::ResolvedPromptDomain::Targets {
                            candidates: domain,
                            min: 1,
                            max: 1,
                        },
                    };
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.pending_immediate_cast = Some(cast_state);
                        cursor.pending_prompt_frame = Some(frame.clone());
                    }
                    return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                }
            }
        }
        let mana_payment = match self.allocate_mana_from_pool(caster, &price, Some(card_id)) {
            Some(payment) => payment,
            None if spec.land_mana_abilities_only => {
                let Some(plan) =
                    self.plan_land_mana_for_cost(caster, &price, Some(card_id), &evaluated)
                else {
                    if modal_cost {
                        return Err(EffectError::InsufficientMana);
                    }
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = false;
                        cursor.results.last_action_count = Some(0.into());
                        if let Some(slot) = spec.bind_succeeded {
                            cursor
                                .env
                                .bind(slot, crate::toolbox::ExecValue::Bool(false));
                        }
                        if let Some(slot) = spec.bind_cast_as_spell {
                            cursor
                                .env
                                .bind(slot, crate::toolbox::ExecValue::Bool(false));
                        }
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                self.activate_planned_land_mana(entry.id(), index, caster, &plan, ctx.append)?;
                let Some(payment) = self.allocate_mana_from_pool(caster, &price, Some(card_id))
                else {
                    if let Some(cursor) = self.resolution_cursor_mut() {
                        cursor.results.last_action_succeeded = false;
                        cursor.results.last_action_count = Some(0.into());
                        if let Some(slot) = spec.bind_succeeded {
                            cursor
                                .env
                                .bind(slot, crate::toolbox::ExecValue::Bool(false));
                        }
                        if let Some(slot) = spec.bind_cast_as_spell {
                            cursor
                                .env
                                .bind(slot, crate::toolbox::ExecValue::Bool(false));
                        }
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                payment
            }
            None if modal_cost => return Err(EffectError::InsufficientMana),
            None => {
                if let Some(cursor) = self.resolution_cursor_mut() {
                    cursor.results.last_action_succeeded = false;
                    cursor.results.last_action_count = Some(0.into());
                    if let Some(slot) = spec.bind_succeeded {
                        cursor
                            .env
                            .bind(slot, crate::toolbox::ExecValue::Bool(false));
                    }
                    if let Some(slot) = spec.bind_cast_as_spell {
                        cursor
                            .env
                            .bind(slot, crate::toolbox::ExecValue::Bool(false));
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
        };
        let extra_objects = cast_state.escalation.unwrap_or_default();
        let chosen_target = cast_state.single_target;
        let chosen_permanent_targets = cast_state.permanent_targets.unwrap_or_default();
        let payment = crate::mana::CastingPayment {
            mana: mana_payment,
            modes: cast_state.resolved_modes,
            objects: extra_objects
                .iter()
                .copied()
                .map(crate::mana::CastResource::ExtraCost)
                .collect(),
            permanent_targets: chosen_permanent_targets.clone(),
            slot_targets: cast_state.slot_targets,
            split_half,
            adventure: is_adventure,
            ..Default::default()
        };
        if spec.copy_card {
            // CR 707.12: Create a copy of the card and cast the copy, leaving the original card in its zone.
            let spend: Vec<crate::mana::ManaSpend> = payment
                .mana
                .as_ref()
                .map(|p| p.spend.clone())
                .unwrap_or_default();
            let before = self.rules_snapshot(None)?;
            let (mut next_window, copy_id) =
                self.window
                    .push_card_spell_copy(self.window.revision(), entry.id(), caster)?;
            let mut target_choices = Vec::new();
            let traits = CopiableSpellTraits::from_program(&program);
            let mut payload = match &program.kind {
                crate::program::ProgramKind::Spell(spell) if spell.modes.is_some() => {
                    let source = evaluated
                        .get(card_id)
                        .ok_or(EffectError::InconsistentProgram)?;
                    let (body, modes, targets, multi) = self.select_modes_with_kicker(
                        spell,
                        &payment.modes,
                        false,
                        0,
                        &BTreeMap::new(),
                        payment.chosen_x.as_ref(),
                        &payment.target_division,
                        &evaluated,
                        source,
                        caster,
                        spec.bonus_max_modes,
                        Some(&cast_state.mode_slots),
                    )?;
                    let clauses: Vec<_> = modes
                        .iter()
                        .flat_map(modes::SelectedMode::clauses)
                        .cloned()
                        .collect();
                    if !clauses.is_empty() {
                        next_window.bind_targets(copy_id, clauses, targets.clone())?;
                    }
                    target_choices = targets;
                    StackPayload::from_modal_body(body, traits.clone(), modes, multi)
                }
                crate::program::ProgramKind::Spell(spell) => {
                    let mut payload =
                        StackPayload::from_body(spell.body.clone(), Some(traits.clone()));
                    if let crate::program::BodyTarget::MultiTarget(ms) = &*spell.body.target {
                        let source = evaluated
                            .get(card_id)
                            .ok_or(EffectError::InconsistentProgram)?;
                        let (clauses, choices, _) = self.bind_spell_slots(
                            ms,
                            &payment,
                            caster,
                            card_id,
                            source,
                            0,
                            &BTreeMap::new(),
                            &evaluated,
                            &mut payload,
                        )?;
                        next_window.bind_targets(copy_id, clauses, choices.clone())?;
                        target_choices = choices;
                    } else if !chosen_permanent_targets.is_empty() {
                        let clause_id = crate::targets::TargetClauseId(0);
                        let (min_t, max_t) = spell
                            .body
                            .permanent_target_bounds()
                            .or_else(|| spell.body.graveyard_target_bounds())
                            .unwrap_or((1, chosen_permanent_targets.len()));
                        let choices: Vec<crate::targets::TargetChoice> = chosen_permanent_targets
                            .iter()
                            .enumerate()
                            .map(|(i, &target_ref)| crate::targets::TargetChoice {
                                id: crate::TargetId(u32::try_from(i + 1).unwrap_or(1)),
                                clause: clause_id,
                                target: target_ref,
                            })
                            .collect();
                        next_window.bind_targets(
                            copy_id,
                            vec![crate::targets::TargetClause {
                                id: clause_id,
                                minimum: min_t,
                                maximum: max_t,
                            }],
                            choices.clone(),
                        )?;
                        target_choices.extend(choices);
                    } else if let Some(target_ref) = chosen_target {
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
                    payload
                }
                crate::program::ProgramKind::Permanent(_) => {
                    next_window.give_copy_permanent_definition(
                        copy_id,
                        program.clone(),
                        None,
                        false,
                    )?;
                    StackPayload::Permanent
                }
            };
            if let StackPayload::Instructions(p) = &mut payload {
                p.copied_mana_value = Some(program.mana_value());
                p.copied_source = before.view().appearance(card_id).map(Box::new);
            }
            let (from_graveyard, from_exile, from_hand, from_library) =
                match self.window.cards().get(card_id) {
                    Some(obj) => match obj.zone() {
                        ObjectZone::Graveyard(_) => (true, false, false, None),
                        ObjectZone::Exile => (false, true, false, None),
                        ObjectZone::Hand(_) => (false, false, true, None),
                        ObjectZone::Library(owner) => (false, false, false, Some(owner)),
                        // CR 707.14: A face-down permanent representing a noted instant/sorcery
                        // card put onto the battlefield from a graveyard (e.g. Magar of the Magic
                        // Strings) creates its card copy in the graveyard using LKI.
                        ObjectZone::Battlefield
                            if obj.face_down().is_some()
                                && (program.has_type(CardType::Instant)
                                    || program.has_type(CardType::Sorcery)) =>
                        {
                            (true, false, false, None)
                        }
                        _ => (false, false, false, None),
                    },
                    None => (false, false, false, None),
                };
            let copy_mv = program.mana_value();
            self.window = next_window;
            self.payloads.insert(copy_id, payload);
            // Debit only after the copy exists. Both the cast summary and
            // mana provenance are keyed by the newly cast stack entry.
            if !spend.is_empty() {
                let record = crate::mana::ManaPaymentRecord {
                    from_lots: BTreeMap::new(),
                    source: copy_id,
                    payer: caster,
                    cost: price,
                    spend: spend.clone(),
                    restricted_mana: Vec::new(),
                };
                self.debit_mana_at_cut(&record, true, None, ctx.append)?;
            }
            if let crate::program::ProgramKind::Spell(spell) = &program.kind
                && let Some(modes) = &spell.modes
            {
                let costs = Self::escalate_extra_costs_for_modes(modes, payment.modes.len());
                if !costs.is_empty() {
                    let escalate_policy = self.general_mana_spend_policy(caster);
                    self.pay_extra_costs_at_cut(
                        caster,
                        None,
                        copy_id,
                        EventCause::CastLifePayment { entry: copy_id },
                        &costs,
                        &extra_objects,
                        None,
                        None,
                        &BTreeMap::new(),
                        &escalate_policy,
                        ctx.append,
                    )?;
                }
            }
            self.emit_from(
                EventCause::Instruction {
                    entry: entry.id(),
                    instruction: index,
                },
                &before,
                None,
                ctx.append,
                |_, current, _| {
                    let mut events = vec![crate::occurrence::RulesOccurrence::CopyCreated {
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
                    }];
                    if let Some(cast_occ) = current.card_copy_cast_occurrence(
                        copy_id,
                        caster,
                        card_id,
                        &program,
                        copy_mv.clone(),
                        &spend,
                        from_graveyard,
                        from_exile,
                        from_hand,
                        from_library,
                    ) {
                        events.push(crate::occurrence::RulesOccurrence::CastCompleted(Box::new(
                            cast_occ,
                        )));
                    }
                    Ok(events)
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
                if let Some(slot) = spec.bind_cast_as_spell {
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
            bonus_max_modes: spec.bonus_max_modes,
            mode_slots: cast_state.mode_slots,
        };
        let (cast_state, _, journal) = if spec.face_down_creature {
            let mut announced = self.clone();
            announced.window.set_orientation(
                card_id,
                Some(crate::face_down::FaceDownKind::FaceDownCreature),
            )?;
            announced
                .cast_in_context(
                    announced.revision,
                    caster,
                    card_id,
                    None,
                    payment,
                    None,
                    Some(suspend::ResolvingCast {
                        parent: entry.id(),
                        kind: suspend::ExileCastAbility::ImmediateCast,
                        mana_abilities: &[],
                        immediate_override: Some(&ov),
                        chooser_override: None,
                    }),
                )?
                .into_parts()
        } else {
            self.cast_in_context(
                self.revision,
                caster,
                card_id,
                chosen_target,
                payment,
                None,
                Some(suspend::ResolvingCast {
                    parent: entry.id(),
                    kind: suspend::ExileCastAbility::ImmediateCast,
                    mana_abilities: &[],
                    immediate_override: Some(&ov),
                    chooser_override: None,
                }),
            )?
            .into_parts()
        };
        let cast_entry_id = cast_state.window.entries().last().map(StackEntry::id);
        *self = cast_state;
        ctx.append.append(journal);
        let mut has_more = false;
        if let Some(cursor) = self.resolution_cursor_mut() {
            cursor.results.pending_immediate_cast_count += 1;
            let total = cursor.results.pending_immediate_cast_count;
            has_more = !cursor.results.pending_immediate_cast_queue.is_empty();
            if !has_more {
                cursor.results.pending_immediate_cast_count = 0;
            }
            cursor.results.last_action_succeeded = true;
            cursor.results.last_action_count = Some(RulesInteger::from_usize(total));
            if let Some(cast_entry_id) = cast_entry_id {
                cursor
                    .results
                    .cast_stack_entries_this_resolution
                    .push(cast_entry_id);
            }
            if let Some(slot) = spec.bind_succeeded {
                cursor.env.bind(slot, crate::toolbox::ExecValue::Bool(true));
            }
            if let Some(slot) = spec.bind_cast_as_spell {
                cursor.env.bind(slot, crate::toolbox::ExecValue::Bool(true));
            }
        }
        if !has_more {
            self.advance_instruction()?;
        }
        Ok(StepOutcome::Continue)
    }

    /// Plan a minimal set of untapped lands controlled by `caster` whose tap mana abilities
    /// (combined with `caster`'s existing floating mana pool) pay `price`.
    /// Strictly excludes nonland mana sources and taps no excess lands (Word of Command).
    fn plan_land_mana_for_cost(
        &self,
        caster: SeatId,
        price: &crate::mana::ManaCost,
        spell: Option<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<Vec<(ObjectId, crate::mana::ManaType, RulesInteger)>> {
        let policy = spell.map_or_else(
            || self.general_mana_spend_policy(caster),
            |id| self.cast_mana_spend_policy(caster, id),
        );
        if self
            .auto_pay_mana_with_policy(price, &policy, caster, &BTreeMap::new())
            .is_ok()
        {
            return Some(Vec::new());
        }
        let mut pool: BTreeMap<crate::mana::ManaType, RulesInteger> = BTreeMap::new();
        for mt in crate::mana::ManaType::ALL {
            let amt = self.unrestricted_mana(caster, mt);
            if amt.is_positive() {
                pool.insert(mt, amt);
            }
        }
        let mut need_req: BTreeMap<crate::mana::ManaType, RulesInteger> = BTreeMap::new();
        for (&mt, req) in &price.required {
            if !req.is_positive() {
                continue;
            }
            let mut rem = req.clone();
            // Prefer exact-color pool mana first when legal under policy, then converted payers.
            let mut payers: Vec<crate::mana::ManaType> = crate::mana::ManaType::ALL
                .into_iter()
                .filter(|&p| policy.can_pay_pip(p, mt))
                .collect();
            payers.sort_by_key(|&p| usize::from(p != mt));
            for payer in payers {
                if !rem.is_positive() {
                    break;
                }
                let from_pool = pool.get(&payer).cloned().unwrap_or_else(|| 0.into());
                if !from_pool.is_positive() {
                    continue;
                }
                let take = from_pool.clone().min(rem.clone());
                rem = rem.minus(&take);
                let left = from_pool.minus(&take);
                if left.is_positive() {
                    pool.insert(payer, left);
                } else {
                    pool.remove(&payer);
                }
            }
            if rem.is_positive() {
                need_req.insert(mt, rem);
            }
        }
        let pool_total: RulesInteger = pool
            .values()
            .fold(RulesInteger::from(0), |acc, v| acc.plus(v));
        let mut need_gen = price.generic.minus(&pool_total).max(0.into());
        if need_req.is_empty() && !need_gen.is_positive() {
            return Some(Vec::new());
        }

        // Collect untapped lands controlled by `caster` with simple tap mana abilities.
        let mut land_sources: Vec<(ObjectId, Vec<(crate::mana::ManaType, RulesInteger)>)> =
            Vec::new();
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield
                || perm.controller != Some(caster)
                || perm.tapped != Some(false)
                || !perm.has_type(CardType::Land)
                || self.window.cards().phased_out_under(perm.object).is_some()
            {
                continue;
            }
            if perm.has_type(CardType::Creature)
                && !perm.has_keyword(KeywordAbility::Haste)
                && self
                    .window
                    .cards()
                    .get(perm.object)
                    .is_some_and(|c| c.has_continuous_control_since_turn_start() != Some(true))
            {
                continue;
            }
            let mut options: Vec<(crate::mana::ManaType, RulesInteger)> = Vec::new();
            for ab_ref in perm.mana_abilities() {
                match ab_ref {
                    crate::mana::ManaAbilityRef::BasicLand(basic) => {
                        let mt = match basic {
                            crate::land::BasicLandType::Plains => crate::mana::ManaType::White,
                            crate::land::BasicLandType::Island => crate::mana::ManaType::Blue,
                            crate::land::BasicLandType::Swamp => crate::mana::ManaType::Black,
                            crate::land::BasicLandType::Mountain => crate::mana::ManaType::Red,
                            crate::land::BasicLandType::Forest => crate::mana::ManaType::Green,
                        };
                        if !options.iter().any(|(t, _)| *t == mt) {
                            options.push((mt, 1.into()));
                        }
                    }
                    crate::mana::ManaAbilityRef::GrantedAnyColor(_) => {
                        for mt in [
                            crate::mana::ManaType::White,
                            crate::mana::ManaType::Blue,
                            crate::mana::ManaType::Black,
                            crate::mana::ManaType::Red,
                            crate::mana::ManaType::Green,
                        ] {
                            if !options.iter().any(|(t, _)| *t == mt) {
                                options.push((mt, 1.into()));
                            }
                        }
                    }
                    crate::mana::ManaAbilityRef::GrantedFixedColor(_, mt) => {
                        if !options.iter().any(|(t, _)| *t == mt) {
                            options.push((mt, 1.into()));
                        }
                    }
                    crate::mana::ManaAbilityRef::Printed(ab_id) => {
                        if let Some(ab) = perm.printed_text.mana.iter().find(|a| a.id == ab_id) {
                            match &ab.output {
                                crate::mana::ManaOutput::Fixed(map) if map.len() == 1 => {
                                    if let Some((&mt, amt)) = map.iter().next()
                                        && amt.is_positive()
                                    {
                                        options.push((mt, amt.clone()));
                                    }
                                }
                                crate::mana::ManaOutput::ChooseColor { amount, colors }
                                    if amount.is_positive() =>
                                {
                                    for mt in colors {
                                        options.push((*mt, amount.clone()));
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    crate::mana::ManaAbilityRef::Inherited(_)
                    | crate::mana::ManaAbilityRef::PayLifeRule(_)
                    | crate::mana::ManaAbilityRef::Emblem(_, _) => {}
                }
            }
            if !options.is_empty() {
                land_sources.push((perm.object, options));
            }
        }
        // Prefer single-option lands before multi-option lands so dual lands stay flexible.
        land_sources.sort_by_key(|(id, opts)| (opts.len(), *id));

        let mut used = BTreeSet::new();
        let mut plan: Vec<(ObjectId, crate::mana::ManaType, RulesInteger)> = Vec::new();

        // 1. Satisfy required colors first (honoring active ManaSpendPolicy).
        let req_colors: Vec<crate::mana::ManaType> = need_req.keys().copied().collect();
        for mt in req_colors {
            while let Some(rem) = need_req.get(&mt).cloned() {
                if !rem.is_positive() {
                    need_req.remove(&mt);
                    break;
                }
                let picked = land_sources.iter().find_map(|(id, opts)| {
                    if used.contains(id) {
                        return None;
                    }
                    opts.iter()
                        .find(|(t, _)| *t == mt && policy.can_pay_pip(*t, mt))
                        .or_else(|| opts.iter().find(|(t, _)| policy.can_pay_pip(*t, mt)))
                        .map(|(t, amt)| (*id, *t, amt.clone()))
                });
                let (land_id, produced_mt, amt) = picked?;
                used.insert(land_id);
                plan.push((land_id, produced_mt, amt.clone()));
                if amt >= rem {
                    let overflow = amt.minus(&rem);
                    need_req.remove(&mt);
                    need_gen = need_gen.minus(&overflow).max(0.into());
                } else {
                    need_req.insert(mt, rem.minus(&amt));
                }
            }
        }

        // 2. Satisfy remaining generic mana.
        while need_gen.is_positive() {
            let picked = land_sources.iter().find_map(|(id, opts)| {
                if used.contains(id) {
                    return None;
                }
                opts.first().map(|(mt, amt)| (*id, *mt, amt.clone()))
            });
            let (land_id, mt, amt) = picked?;
            used.insert(land_id);
            plan.push((land_id, mt, amt.clone()));
            need_gen = need_gen.minus(&amt).max(0.into());
        }

        Some(plan)
    }

    fn activate_planned_land_mana(
        &mut self,
        entry_id: crate::stack_window::StackEntryId,
        index: usize,
        caster: SeatId,
        plan: &[(ObjectId, crate::mana::ManaType, RulesInteger)],
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if plan.is_empty() {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        let land_ids: Vec<ObjectId> = plan.iter().map(|(id, _, _)| *id).collect();
        let (window, changes) = self.window.tap_for_effect(entry_id, &land_ids)?;
        self.window = window;
        for (_, mt, amt) in plan {
            let slot = self.mana.entry((caster, *mt)).or_insert_with(|| 0.into());
            *slot = slot.plus(amt);
        }
        let occs =
            occurrence_flow::status_occurrences(changes, crate::occurrence::StatusReason::Effect);
        self.emit_from(
            EventCause::Instruction {
                entry: entry_id,
                instruction: index,
            },
            &before,
            None,
            append,
            |_, _, _| Ok(occs),
        )?;
        Ok(())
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
        let Some(mana_payment) = self.allocate_mana_from_pool(caster, &price, None) else {
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_action_succeeded = false;
                cursor.results.last_action_count = Some(0.into());
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        };

        let auto_target = match &program.kind {
            crate::program::ProgramKind::Spell(spell)
                if *spell.body.target != crate::program::BodyTarget::None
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
            let record = crate::mana::ManaPaymentRecord {
                from_lots: BTreeMap::new(),
                source: entry.id(),
                payer: caster,
                cost: ManaCost::free(),
                spend,
                restricted_mana: Vec::new(),
            };
            self.debit_mana_at_cut(&record, true, None, ctx.append)?;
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
                next_window.give_copy_permanent_definition(
                    copy_id,
                    program.clone(),
                    None,
                    false,
                )?;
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
