//! Execution engine for universal `Instruction::DrawCards` and `Instruction::MutateObject`.

use super::super::progress_rules::{RuleStepContext, StepOutcome};
use super::super::*;
use crate::{
    characteristics::{ResolvedPart, ResolvedParts},
    effects::CounterKind,
    occurrence::{EventCause, RulesOccurrence, StatusReason},
    stack_window::StackEntry,
    targets::TargetRef,
    toolbox::{
        AttachOp, ControlOp, CounterOp, DrawCardsSpec, ExecValue, MutateObjectSpec, ObjectCombatOp,
        ObjectMutation, ObjectStateMarkerOp, OrientationOp, PromptChoiceFrame, PromptChoiceReply,
        ResolvedPromptDomain, TapStateOp, ZoneSelection,
    },
};
use std::collections::BTreeSet;

impl EffectWindow {
    pub(super) fn execute_draw_cards(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &DrawCardsSpec,
    ) -> Result<StepOutcome, EffectError> {
        let controller = entry.controller();
        let seats = self.eval_player_selector_at(
            controller,
            Some(entry),
            &spec.players,
            self.resolution_cursor(),
        )?;
        let source_id = self.entry_source_object(Some(entry));
        let amount = self.resolve_value_expr_with_source(
            controller,
            &spec.amount,
            self.resolution_cursor(),
            source_id,
        )?;
        let origin = DrawOrigin::Instruction {
            entry: entry.id(),
            instruction: index,
        };
        let explicit_library_owner = match &spec.library_owner {
            Some(owner_sel) => self
                .eval_player_selector_at(
                    controller,
                    Some(entry),
                    owner_sel,
                    self.resolution_cursor(),
                )?
                .first()
                .copied(),
            None => None,
        };
        let mut drawn_ids = Vec::new();
        for seat in seats {
            if !amount.is_positive() {
                continue;
            }
            let lib_owner = if spec.library_owner.is_some() {
                let Some(owner) = explicit_library_owner else {
                    continue;
                };
                owner
            } else {
                seat
            };
            match self.draw_with_replacements_from_library(
                seat,
                lib_owner,
                amount.clone(),
                origin,
                ctx.append,
            )? {
                Ok(completed) => {
                    for ev in &completed.events {
                        if let crate::draw::DrawEvent::Drawn { after, .. } = ev {
                            drawn_ids.push(after.id());
                        }
                    }
                    if self.won_by_effect.is_some() {
                        ctx.draws.append(completed);
                        return Ok(StepOutcome::Complete(RuleCompletion::GameEnded));
                    }
                    ctx.draws.append(completed);
                }
                Err(frame) => {
                    ctx.draws.append(self.take_draw_receipts());
                    return Ok(StepOutcome::Pending(frame));
                }
            }
        }
        let eval_after = self.evaluated_characteristics()?;
        let drawn_lki: Vec<_> = drawn_ids
            .iter()
            .filter_map(|&id| eval_after.get(id).cloned())
            .collect();
        let drawn_snaps: Vec<crate::toolbox::ObjectSnapshot> = drawn_ids
            .iter()
            .filter_map(|&id| self.capture_object_snapshot(id, &eval_after))
            .collect();
        if let Some(cur) = self.resolution_cursor_mut() {
            if let Some(bind) = spec.bind_drawn {
                cur.env.bind(bind, ExecValue::Objects(drawn_ids.clone()));
                cur.env.bind_snapshots(bind, drawn_snaps.clone());
            }
            cur.results.last_action_succeeded = !drawn_ids.is_empty();
            cur.results.last_action_count = Some(RulesInteger::from_usize(drawn_ids.len()));
            cur.results.last_action_lki = drawn_lki;
            cur.results.last_action_snapshots = drawn_snaps;
            cur.results.last_moved_objects = drawn_ids;
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    pub(super) fn execute_mutate_object(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &MutateObjectSpec,
    ) -> Result<StepOutcome, EffectError> {
        let controller = entry.controller();
        let source_id = self.entry_source_object(Some(entry));
        match &spec.op {
            ObjectMutation::StateMarker(ObjectStateMarkerOp::SolveCase) => {
                let src = match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                };
                if let Some(id) = src
                    && self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                    && !self.characteristics.solved_cases.contains(&id)
                {
                    let before = self.rules_snapshot(None)?;
                    self.characteristics.solved_cases.insert(id);
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| Ok(vec![RulesOccurrence::CaseSolved { object: id }]),
                    )?;
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::SetPrepared) => {
                let targets = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    &spec.source,
                    self.resolution_cursor(),
                )?;
                for id in targets {
                    if self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                    {
                        self.characteristics.prepared.insert(id);
                        self.sync_prepared_exile_copy(id)?;
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::AdvanceClassLevel(level)) => {
                if let StackKind::ActivatedAbility { source } = entry.kind() {
                    let id = source.id();
                    if self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                    {
                        let before = self.rules_snapshot(None)?;
                        self.characteristics.class_levels.insert(id, *level);
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![RulesOccurrence::ClassLevelReached {
                                    object: id,
                                    level: *level,
                                }])
                            },
                        )?;
                    }
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            ObjectMutation::Combat(ObjectCombatOp::ReselectAttackDefender) => {
                if let Some(domain) = self.attack_defender_frame()? {
                    return Ok(StepOutcome::Pending(
                        EffectDecision::ReselectAttackDefender(domain),
                    ));
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            ObjectMutation::Combat(ObjectCombatOp::SoulbondPair { entrant_only }) => {
                if let Some(frame) = self.soulbond_selection(*entrant_only)? {
                    return Ok(StepOutcome::Pending(EffectDecision::ResolutionSelect(
                        frame,
                    )));
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            ObjectMutation::Counters(CounterOp::Distribute { kind, total, .. }) => {
                let source_id = match entry.kind() {
                    StackKind::CardSpell(id) => Some(*id),
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                };
                let resolved_total = self
                    .resolve_value_expr_with_source(
                        controller,
                        total,
                        self.resolution_cursor(),
                        source_id,
                    )?
                    .max(0.into());
                let mut amounts = Vec::new();
                if resolved_total.is_positive() {
                    if matches!(spec.source, crate::toolbox::ObjectQuery::Targets) {
                        let assessment = self
                            .window
                            .target_assessment()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        let division = match self.payloads.get(&entry.id()) {
                            Some(StackPayload::Instructions(bound)) => {
                                bound.target_division.clone()
                            }
                            _ => std::collections::BTreeMap::new(),
                        };
                        let legal_targets: Vec<_> = assessment
                            .results()
                            .iter()
                            .filter(|row| row.legality == crate::targets::TargetLegality::Legal)
                            .collect();
                        let fallback = if division.is_empty() {
                            resolved_total.even_shares(legal_targets.len())
                        } else {
                            Vec::new()
                        };
                        for (idx, row) in legal_targets.into_iter().enumerate() {
                            let TargetRef::Object(object) = row.choice.target else {
                                return Err(EffectError::InconsistentProgram);
                            };
                            if let Some(share) =
                                division.get(&row.choice.id).or_else(|| fallback.get(idx))
                                && share.is_positive()
                            {
                                amounts.push((object, share.clone()));
                            }
                        }
                    } else {
                        let candidates = self.eval_object_query_at(
                            controller,
                            Some(entry),
                            &spec.source,
                            self.resolution_cursor(),
                        )?;
                        let shares = resolved_total.even_shares(candidates.len());
                        amounts.extend(
                            candidates
                                .into_iter()
                                .zip(shares)
                                .filter(|(_, share)| share.is_positive()),
                        );
                    }
                }
                if !amounts.is_empty() {
                    self.place_divided_counters(
                        *kind,
                        amounts,
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        ctx.append,
                    )?;
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            ObjectMutation::Earthbend { amount } => {
                let target = match self.instruction_target(entry)?.choice().target {
                    TargetRef::Object(id) => id,
                    _ => return Err(EffectError::InconsistentProgram),
                };
                let n = self.resolve_value_expr(controller, amount)?;
                if self
                    .window
                    .cards()
                    .get(target)
                    .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                {
                    let before = self.rules_snapshot(None)?;
                    let parts = ResolvedParts(vec![
                        ResolvedPart::Type(crate::characteristics::TypeChange {
                            land_subtypes: crate::characteristics::SubtypeOperation::Keep,
                            supertypes: crate::characteristics::TypeOperation::Keep,
                            types: crate::characteristics::TypeOperation::Add(BTreeSet::from([
                                CardType::Land,
                                CardType::Creature,
                            ])),
                            subtypes: crate::characteristics::SubtypeOperation::Keep,
                        }),
                        ResolvedPart::Abilities(
                            crate::characteristics::AbilityChange::grant_keywords([
                                KeywordAbility::Haste,
                            ]),
                        ),
                        ResolvedPart::SetPT(crate::characteristics::PowerToughness {
                            power: 0.into(),
                            toughness: 0.into(),
                        }),
                    ]);
                    let effect = self.characteristics.add_effect(
                        entry.id(),
                        target,
                        parts,
                        crate::characteristics::ResolvedDuration::NoStatedDuration,
                    )?;
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |old, new, _| {
                            let appearances = occurrence_flow::characteristic_appearance_changes(
                                old,
                                new,
                                effect.affected.iter().copied(),
                            )?;
                            Ok(vec![RulesOccurrence::ContinuousEffectCreated {
                                effect,
                                appearances,
                            }])
                        },
                    )?;
                    if n.is_positive() {
                        let before_counters = self.rules_snapshot(None)?;
                        let raw = crate::characteristics::PowerToughnessCounters {
                            plus_one: n.clone(),
                            minus_one: 0.into(),
                        };
                        let counters = self.adjusted_pt_counters(
                            &before_counters.view().evaluated,
                            target,
                            raw,
                            None,
                        )?;
                        if counters.valid_placement() {
                            let previous = self.characteristics.counters(target);
                            self.characteristics.place_counters(target, &counters)?;
                            let after_pt = self.characteristics.counters(target);
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before_counters,
                                None,
                                ctx.append,
                                |_, _, _| {
                                    Ok(vec![RulesOccurrence::PermanentCounterChanged {
                                        object: target,
                                        kind: CounterKind::PlusOne,
                                        before: previous.plus_one,
                                        after: after_pt.plus_one,
                                    }])
                                },
                            )?;
                        }
                    }
                    let snapshot = self.rules_snapshot(None)?;
                    let source_appearance = match entry.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => snapshot
                            .view()
                            .appearance(source.id())
                            .or_else(|| self.departed_reflexive_sources.get(&source.id()).cloned())
                            .or_else(|| {
                                self.execution_bindings(entry.id())
                                    .and_then(|b| b.trigger.as_ref())
                                    .map(|t| t.source.clone())
                            }),
                        StackKind::CardSpell(id) => snapshot.view().appearance(*id),
                        _ => None,
                    }
                    .or_else(|| snapshot.view().appearance(target))
                    .ok_or(EffectError::InconsistentProgram)?;
                    self.triggers
                        .delay_earthbend_return(target, source_appearance, controller);
                    let before_bend = self.rules_snapshot(None)?;
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before_bend,
                        None,
                        ctx.append,
                        |_, _, _| {
                            Ok(vec![RulesOccurrence::KeywordActionPerformed {
                                player: controller,
                                action: crate::program::PlayerTriggerAction::Earthbent,
                            }])
                        },
                    )?;
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            ObjectMutation::Attach(AttachOp::ToObject {
                ability: Some(_), ..
            }) => {
                let (StackKind::ActivatedAbility { source }
                | StackKind::TriggeredAbility { source }) = entry.kind()
                else {
                    return Err(EffectError::InconsistentProgram);
                };
                let bound = self.instruction_target(entry)?;
                let target = self
                    .resolution_cursor()
                    .and_then(|c| c.results.returned_target_permanent)
                    .map(TargetRef::Object)
                    .unwrap_or(bound.choice().target);
                let before = self.rules_snapshot(None)?;
                if let Some(occurrence) = self.attach_if_legal(entry.id(), source.id(), target)? {
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| Ok(vec![occurrence]),
                    )?;
                }
                self.advance_instruction()?;
                return Ok(StepOutcome::Continue);
            }
            ObjectMutation::StateMarker(
                ObjectStateMarkerOp::BecomeMonstrous { .. }
                | ObjectStateMarkerOp::UnlockDoor { .. },
            )
            | ObjectMutation::Combat(ObjectCombatOp::Enlist)
            | ObjectMutation::Explore => {
                return Err(EffectError::InconsistentProgram);
            }
            _ => {}
        }
        let mut candidates = self.eval_object_query_at(
            controller,
            Some(entry),
            &spec.source,
            self.resolution_cursor(),
        )?;

        let pending_reply = self
            .resolution_cursor_mut()
            .and_then(|c| c.pending_prompt_reply.take());
        let had_pending_reply = pending_reply.is_some();
        if let ObjectMutation::Counters(CounterOp::EachKind(
            crate::toolbox::EachCounterKindOp::ChooseRecipientFromObjects { from },
        )) = &spec.op
        {
            let cause = EventCause::Instruction {
                entry: entry.id(),
                instruction: index,
            };
            let mut remaining = self
                .resolution_cursor_mut()
                .and_then(|c| c.results.pending_counter_kinds.take());
            if remaining.is_none() {
                let donors = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    from,
                    self.resolution_cursor(),
                )?;
                let mut distinct_kinds = std::collections::BTreeSet::new();
                for donor_id in donors {
                    for k in self
                        .characteristics
                        .present_permanent_counter_kinds(donor_id)
                    {
                        distinct_kinds.insert(k);
                    }
                }
                remaining = Some(distinct_kinds.into_iter().collect());
            }
            let mut kinds = remaining.unwrap_or_default();
            let mut placed_any = false;
            if let Some(PromptChoiceReply::Objects(chosen)) = pending_reply
                && !kinds.is_empty()
            {
                let kind = kinds.remove(0);
                if let Some(&recipient) = chosen.first() {
                    self.place_divided_counters(
                        kind,
                        vec![(recipient, RulesInteger::from(1))],
                        cause.clone(),
                        ctx.append,
                    )?;
                    placed_any = true;
                }
            }
            if !kinds.is_empty() && !candidates.is_empty() {
                if candidates.len() == 1 {
                    let recipient = candidates[0];
                    for kind in kinds {
                        self.place_divided_counters(
                            kind,
                            vec![(recipient, RulesInteger::from(1))],
                            cause.clone(),
                            ctx.append,
                        )?;
                        placed_any = true;
                    }
                } else {
                    let frame = PromptChoiceFrame {
                        revision: self.revision,
                        entry: entry.id(),
                        instruction: index,
                        chooser: controller,
                        category: crate::toolbox::ChoiceCategory::Generic,
                        domain: ResolvedPromptDomain::Objects {
                            candidates,
                            min: 1,
                            max: 1,
                            hidden: false,
                        },
                    };
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.pending_counter_kinds = Some(kinds);
                        cur.pending_prompt_frame = Some(frame.clone());
                    }
                    return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                }
            }
            if let Some(cur) = self.resolution_cursor_mut() {
                cur.results.last_action_succeeded = placed_any;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }
        let in_compound_cost = self
            .resolution_cursor()
            .and_then(|c| c.compound_cost_end)
            .is_some_and(|end| index < end);
        let tap_prompt_mode = if matches!(spec.selection, ZoneSelection::Prompt { .. }) {
            match &spec.op {
                ObjectMutation::TapState(TapStateOp::Set(tap)) => Some(*tap),
                _ => None,
            }
        } else {
            None
        };
        let counter_exact_prompt = if matches!(spec.selection, ZoneSelection::Prompt { .. }) {
            match &spec.op {
                ObjectMutation::Counters(CounterOp::RemoveExact { kind, amount }) => {
                    let needed = self
                        .resolve_value_expr_with_source(
                            controller,
                            amount,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .max(0.into());
                    Some((*kind, needed))
                }
                ObjectMutation::Counters(CounterOp::Remove { kind, amount })
                    if in_compound_cost =>
                {
                    let needed = self
                        .resolve_value_expr_with_source(
                            controller,
                            amount,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .max(0.into());
                    Some((*kind, needed))
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(tap) = tap_prompt_mode {
            let tap_eval = if tap {
                Some(self.evaluated_characteristics()?)
            } else {
                None
            };
            candidates.retain(|id| {
                self.window.cards().get(*id).and_then(GameObject::tapped) == Some(!tap)
                    && !tap_eval.as_ref().is_some_and(|ev| {
                        ev.get(*id)
                            .is_some_and(|o| o.cant_become_tapped_except_attacking)
                    })
            });
        } else if let Some((kind, needed)) = &counter_exact_prompt {
            let evaluated = if needed.is_positive() {
                Some(self.evaluated_characteristics()?)
            } else {
                None
            };
            candidates.retain(|id| {
                if !self
                    .window
                    .cards()
                    .get(*id)
                    .is_some_and(|v| v.zone() == ObjectZone::Battlefield)
                {
                    return false;
                }
                if !needed.is_positive() {
                    return true;
                }
                match evaluated.as_ref() {
                    Some(ev) => self.removable_permanent_counters(ev, *id, *kind) >= *needed,
                    None => true,
                }
            });
        }
        let remaining_compound_steps = if in_compound_cost
            && (tap_prompt_mode.is_some()
                || counter_exact_prompt.is_some()
                || matches!(
                    spec.op,
                    ObjectMutation::Counters(CounterOp::RemoveExact { .. })
                )) {
            self.remaining_compound_cost_steps(
                entry,
                self.resolution_cursor(),
                index,
                tap_prompt_mode,
            )?
        } else {
            Vec::new()
        };
        let exact_tap_cost_min = if (tap_prompt_mode.is_some() || counter_exact_prompt.is_some())
            && (spec.require_exact_min || in_compound_cost)
            && let ZoneSelection::Prompt { min, .. } = &spec.selection
        {
            let req = self
                .resolve_value_expr_with_source(
                    controller,
                    min,
                    self.resolution_cursor(),
                    source_id,
                )?
                .to_usize()
                .unwrap_or(0);
            (req > 0).then_some(req)
        } else {
            None
        };
        let mut pending_sticker_text: Option<String> = None;
        let selected: Vec<ObjectId> = if let Some(PromptChoiceReply::Text(txt)) = pending_reply {
            pending_sticker_text = Some(txt);
            self.resolution_cursor_mut()
                .and_then(|c| c.pending_sticker_targets.take())
                .unwrap_or(candidates)
        } else if let Some(PromptChoiceReply::Objects(chosen)) = pending_reply {
            if (tap_prompt_mode.is_some() || counter_exact_prompt.is_some())
                && !chosen.iter().all(|id| candidates.contains(id))
            {
                return Err(EffectError::SelectionOutsideDomain);
            }
            if !remaining_compound_steps.is_empty() {
                let preserved = if let Some(tap) = tap_prompt_mode {
                    let pre_tapped: Vec<(ObjectId, bool)> =
                        chosen.iter().map(|&id| (id, tap)).collect();
                    self.can_complete_compound_steps(
                        &remaining_compound_steps,
                        &BTreeSet::new(),
                        &pre_tapped,
                    )
                } else if let Some((kind, needed)) = &counter_exact_prompt
                    && let Some(per_n) = needed.to_usize()
                    && per_n > 0
                    && !chosen.is_empty()
                {
                    let mut check_steps = Vec::with_capacity(remaining_compound_steps.len() + 1);
                    check_steps.push(
                        super::super::resolution_choices::CompoundCostStep::CounterRemoveSingular {
                            candidates: chosen.clone(),
                            kind: *kind,
                            per_obj_need: per_n,
                            obj_count: chosen.len(),
                            req_tapped: None,
                        },
                    );
                    check_steps.extend(remaining_compound_steps.iter().cloned());
                    self.can_complete_compound_steps(&check_steps, &BTreeSet::new(), &[])
                } else {
                    true
                };
                if !preserved {
                    return Err(EffectError::SelectionOutsideDomain);
                }
            }
            if let ZoneSelection::Prompt {
                constraint: Some(constraint),
                ..
            } = &spec.selection
                && !self.satisfies_selection_constraint(&chosen, *constraint)?
            {
                return Err(EffectError::SelectionOutsideDomain);
            }
            chosen
        } else {
            match &spec.selection {
                ZoneSelection::All => {
                    if matches!(
                        spec.op,
                        ObjectMutation::StateMarker(ObjectStateMarkerOp::PutSticker {
                            optional: true,
                            ..
                        })
                    ) && !candidates.is_empty()
                    {
                        let max_count = candidates.len();
                        let frame = PromptChoiceFrame {
                            revision: self.revision,
                            entry: entry.id(),
                            instruction: index,
                            chooser: controller,
                            category: crate::toolbox::ChoiceCategory::Generic,
                            domain: ResolvedPromptDomain::Objects {
                                candidates,
                                min: 0,
                                max: max_count,
                                hidden: false,
                            },
                        };
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.pending_prompt_frame = Some(frame.clone());
                        }
                        return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                    }
                    candidates
                }
                ZoneSelection::Random { count, .. } => {
                    let n = self
                        .resolve_value_expr_with_source(
                            controller,
                            count,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .to_usize()
                        .unwrap_or(0);
                    candidates.into_iter().take(n).collect()
                }
                ZoneSelection::Prompt {
                    chooser,
                    min,
                    max,
                    constraint,
                    category,
                    hidden,
                } => {
                    let chooser_seat = self
                        .eval_player_selector_at(
                            controller,
                            Some(entry),
                            chooser,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                        .unwrap_or(controller);
                    let min_n = self
                        .resolve_value_expr_with_source(
                            controller,
                            min,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .to_usize()
                        .unwrap_or(0);
                    let max_n = self
                        .resolve_value_expr_with_source(
                            controller,
                            max,
                            self.resolution_cursor(),
                            source_id,
                        )?
                        .to_usize()
                        .unwrap_or(0);
                    if !remaining_compound_steps.is_empty() && min_n > 0 {
                        let empty = BTreeSet::new();
                        if let Some(tap) = tap_prompt_mode {
                            candidates = candidates
                                .iter()
                                .copied()
                                .filter(|&x| {
                                    let mut check_steps = Vec::with_capacity(
                                        remaining_compound_steps.len() + usize::from(min_n > 1),
                                    );
                                    if min_n > 1 {
                                        check_steps.push(
                                            super::super::resolution_choices::CompoundCostStep::TapSet {
                                                candidates: candidates.clone(),
                                                need: min_n - 1,
                                                set_to: tap,
                                            },
                                        );
                                    }
                                    check_steps.extend(remaining_compound_steps.iter().cloned());
                                    self.can_complete_compound_steps(&check_steps, &empty, &[(x, tap)])
                                })
                                .collect();
                        } else if let Some((kind, needed)) = &counter_exact_prompt
                            && let Some(per_n) = needed.to_usize()
                            && per_n > 0
                        {
                            candidates = candidates
                                .iter()
                                .copied()
                                .filter(|&x| {
                                    let mut check_steps = Vec::with_capacity(
                                        remaining_compound_steps.len() + 1 + usize::from(min_n > 1),
                                    );
                                    check_steps.push(
                                        super::super::resolution_choices::CompoundCostStep::CounterRemoveSingular {
                                            candidates: vec![x],
                                            kind: *kind,
                                            per_obj_need: per_n,
                                            obj_count: 1,
                                            req_tapped: None,
                                        },
                                    );
                                    if min_n > 1 {
                                        let others: Vec<ObjectId> = candidates
                                            .iter()
                                            .copied()
                                            .filter(|&id| id != x)
                                            .collect();
                                        check_steps.push(
                                            super::super::resolution_choices::CompoundCostStep::CounterRemoveSingular {
                                                candidates: others,
                                                kind: *kind,
                                                per_obj_need: per_n,
                                                obj_count: min_n - 1,
                                                req_tapped: None,
                                            },
                                        );
                                    }
                                    check_steps.extend(remaining_compound_steps.iter().cloned());
                                    self.can_complete_compound_steps(&check_steps, &empty, &[])
                                })
                                .collect();
                        }
                    }
                    let clamped_max = max_n.min(candidates.len());
                    let clamped_min = min_n.min(clamped_max);
                    if exact_tap_cost_min
                        .is_some_and(|req| candidates.len() < req || clamped_max < req)
                        || candidates.is_empty()
                        || clamped_max == 0
                    {
                        Vec::new()
                    } else if clamped_min == clamped_max
                        && clamped_min == candidates.len()
                        && match *constraint {
                            None => true,
                            Some(constraint) => {
                                self.satisfies_selection_constraint(&candidates, constraint)?
                            }
                        }
                    {
                        candidates
                    } else {
                        let frame = PromptChoiceFrame {
                            revision: self.revision,
                            entry: entry.id(),
                            instruction: index,
                            chooser: chooser_seat,
                            category: *category,
                            domain: ResolvedPromptDomain::Objects {
                                candidates,
                                min: clamped_min,
                                max: clamped_max,
                                hidden: *hidden,
                            },
                        };
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.pending_prompt_frame = Some(frame.clone());
                        }
                        return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)));
                    }
                }
            }
        };

        let pre_eval = self.evaluated_characteristics()?;
        let pre_snaps_by_id: BTreeMap<ObjectId, crate::toolbox::ObjectSnapshot> = selected
            .iter()
            .filter_map(|&id| {
                self.capture_object_snapshot(id, &pre_eval)
                    .map(|snap| (id, snap))
            })
            .collect();
        let pre_lki_by_id: BTreeMap<ObjectId, crate::characteristics::ObjectCharacteristics> =
            selected
                .iter()
                .filter_map(|&id| pre_eval.get(id).cloned().map(|c| (id, c)))
                .collect();

        let cause = EventCause::Instruction {
            entry: entry.id(),
            instruction: index,
        };
        let mut mutated = Vec::new();
        let mut succeeded = false;
        let mut action_count_override: Option<usize> = None;

        match &spec.op {
            ObjectMutation::TapState(TapStateOp::Set(tap)) => {
                let evaluated = if *tap {
                    Some(self.evaluated_characteristics()?)
                } else {
                    None
                };
                let changing: Vec<ObjectId> = selected
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.window.cards().get(*id).and_then(GameObject::tapped) == Some(!*tap)
                            && !evaluated.as_ref().is_some_and(|ev| {
                                ev.get(*id)
                                    .is_some_and(|o| o.cant_become_tapped_except_attacking)
                            })
                    })
                    .collect();
                let meets_exact_min = exact_tap_cost_min.is_none_or(|req| changing.len() >= req);
                if !changing.is_empty() && meets_exact_min {
                    if *tap {
                        for &id in &changing {
                            self.turn_face_up_if_pending_before_event(
                                id,
                                crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                                cause.clone(),
                                ctx.append,
                            )?;
                        }
                    }
                    let before = self.rules_snapshot(None)?;
                    let occurrences = if *tap {
                        let (window, changes) =
                            self.window.tap_for_effect(entry.id(), &changing)?;
                        self.window = window;
                        occurrence_flow::status_occurrences(changes, StatusReason::Effect)
                    } else {
                        self.untap_for_effect_with_stun(entry.id(), &changing)?
                    };
                    self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(occurrences))?;
                    succeeded = true;
                }
                action_count_override = Some(if meets_exact_min { changing.len() } else { 0 });
                mutated = if meets_exact_min {
                    selected
                } else {
                    Vec::new()
                };
            }
            ObjectMutation::TapState(TapStateOp::Toggle) => {
                let evaluated = self.evaluated_characteristics()?;
                let to_tap: Vec<ObjectId> = selected
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.window.cards().get(*id).and_then(GameObject::tapped) == Some(false)
                            && !evaluated
                                .get(*id)
                                .is_some_and(|o| o.cant_become_tapped_except_attacking)
                    })
                    .collect();
                let to_untap: Vec<ObjectId> = selected
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.window.cards().get(*id).and_then(GameObject::tapped) == Some(true)
                    })
                    .collect();
                if !to_tap.is_empty() {
                    for &id in &to_tap {
                        self.turn_face_up_if_pending_before_event(
                            id,
                            crate::face_down::TurnFaceUpBeforeEventKind::BecomeTapped,
                            cause.clone(),
                            ctx.append,
                        )?;
                    }
                    let before = self.rules_snapshot(None)?;
                    let (window, changes) = self.window.tap_for_effect(entry.id(), &to_tap)?;
                    self.window = window;
                    let occ = occurrence_flow::status_occurrences(changes, StatusReason::Effect);
                    self.emit_from(cause.clone(), &before, None, ctx.append, |_, _, _| Ok(occ))?;
                    mutated.extend(to_tap);
                }
                if !to_untap.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let occ = self.untap_for_effect_with_stun(entry.id(), &to_untap)?;
                    self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(occ))?;
                    mutated.extend(to_untap);
                }
                succeeded = !mutated.is_empty();
            }
            ObjectMutation::Orientation(OrientationOp::PhaseOut) => {
                if !selected.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let phaseable: Vec<_> = selected
                        .iter()
                        .copied()
                        .filter(|id| {
                            before
                                .view()
                                .evaluated
                                .get(*id)
                                .is_none_or(|o| !o.cant_phase_out)
                        })
                        .collect();
                    let changed = if phaseable.is_empty() {
                        Vec::new()
                    } else {
                        self.window
                            .phase_out(&phaseable, &self.characteristics.attachments)?
                    };
                    if !changed.is_empty() {
                        if let Some(combat) = &mut self.combat {
                            combat.remove_from_combat(|id| changed.binary_search(&id).is_ok());
                        }
                        if let Some(src) = match entry.kind() {
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            StackKind::CardSpell(id) => Some(*id),
                            _ => None,
                        } {
                            self.characteristics
                                .phased_out_by_source
                                .entry(src)
                                .or_default()
                                .extend(changed.iter().copied());
                        }
                        mutated = changed.clone();
                        succeeded = true;
                        self.emit_from(cause, &before, None, ctx.append, |_, _, _| {
                            Ok(vec![RulesOccurrence::Phased {
                                objects: changed,
                                out: true,
                            }])
                        })?;
                    }
                }
            }
            ObjectMutation::Orientation(OrientationOp::PhaseIn) => {
                // CR 702.26b: A battlefield ZoneScan skips phased-out permanents, so check
                // `phased_out_ids()` unconditionally for ZoneScan queries (e.g. Time and Tide)
                // instead of falling back only when `selected` is empty.
                let to_phase_in: Vec<ObjectId> = if let crate::toolbox::ObjectQuery::ZoneScan {
                    zone: crate::toolbox::QueryZone::Battlefield,
                    filter,
                    ..
                } = &spec.source
                {
                    let phased = self.window.cards().phased_out_ids();
                    phased
                        .into_iter()
                        .filter(|id| {
                            self.window
                                .cards()
                                .physical_objects()
                                .find(|c| c.id() == *id)
                                .is_some_and(|card| {
                                    let base_types = card
                                        .card_id()
                                        .and_then(|cid| self.programs.get(&cid))
                                        .map(|p| &p.card_types);
                                    if let Some(types) = base_types {
                                        let mut mask = crate::program::CardTypeMask::EMPTY;
                                        for t in types {
                                            mask = mask.union(
                                                crate::program::CardTypeMask::from_card_type(*t),
                                            );
                                        }
                                        let (c0, c1) = filter.clauses();
                                        std::iter::once(c0).chain(c1).any(|c| {
                                            (c.any_types.is_empty()
                                                || (c.any_types.bits() & mask.bits()) != 0)
                                                && (c.required_types.bits() & mask.bits())
                                                    == c.required_types.bits()
                                                && (c.forbidden_types.bits() & mask.bits()) == 0
                                        })
                                    } else {
                                        false
                                    }
                                })
                        })
                        .collect()
                } else {
                    selected.clone()
                };
                let locked_phased: BTreeSet<ObjectId> = self
                    .temporary_rules
                    .iter()
                    .filter(|active| {
                        !active.consumed
                            && matches!(
                                active.rule,
                                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                                    kind: crate::program::TempPlayerRestrictionKind::CantPhaseIn,
                                    ..
                                }
                            )
                    })
                    .flat_map(|active| active.resolved_objects.iter().copied())
                    .collect();
                let to_phase_in: Vec<_> = to_phase_in
                    .into_iter()
                    .filter(|id| !locked_phased.contains(id))
                    .collect();
                if !to_phase_in.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let changed = self.window.phase_in(&to_phase_in)?;
                    if !changed.is_empty() {
                        self.phased_out_until_attraction_roll
                            .retain(|(id, _, _)| !changed.contains(id));
                        for id in &changed {
                            self.phased_out_until_planeswalk.remove(id);
                        }
                        mutated = changed.clone();
                        succeeded = true;
                        self.emit_from(cause, &before, None, ctx.append, |_, _, _| {
                            Ok(vec![RulesOccurrence::Phased {
                                objects: changed,
                                out: false,
                            }])
                        })?;
                    }
                }
            }
            ObjectMutation::Orientation(OrientationOp::PhaseOutUntilSourceLeaves {
                tap_on_phase_in,
            }) => {
                let source_id = match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                };
                let source_on_bf = source_id.filter(|src| {
                    self.window
                        .cards()
                        .get(*src)
                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                });
                if let Some(src) = source_on_bf
                    && !selected.is_empty()
                {
                    let before = self.rules_snapshot(None)?;
                    let phaseable: Vec<_> = selected
                        .iter()
                        .copied()
                        .filter(|id| {
                            before
                                .view()
                                .evaluated
                                .get(*id)
                                .is_none_or(|o| !o.cant_phase_out)
                        })
                        .collect();
                    let changed = if phaseable.is_empty() {
                        Vec::new()
                    } else {
                        self.window
                            .phase_out(&phaseable, &self.characteristics.attachments)?
                    };
                    if !changed.is_empty() {
                        if let Some(combat) = &mut self.combat {
                            combat.remove_from_combat(|id| changed.binary_search(&id).is_ok());
                        }
                        let holds = self.phased_out_until_source_leaves.entry(src).or_default();
                        for &id in &changed {
                            holds.push((id, *tap_on_phase_in));
                        }
                        self.characteristics
                            .phased_out_by_source
                            .entry(src)
                            .or_default()
                            .extend(changed.iter().copied());
                        mutated = changed.clone();
                        succeeded = true;
                        self.emit_from(cause, &before, None, ctx.append, |_, _, _| {
                            Ok(vec![RulesOccurrence::Phased {
                                objects: changed,
                                out: true,
                            }])
                        })?;
                    }
                }
            }
            ObjectMutation::Orientation(OrientationOp::PhaseOutUntilAttractionRollAtMost {
                player,
                max_roll,
            }) => {
                let source_id = match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                };
                if !selected.is_empty() {
                    let roller_seat =
                        self.resolving_player_identity_at(*player, self.resolution_cursor())?;
                    let before = self.rules_snapshot(None)?;
                    let phaseable: Vec<_> = selected
                        .iter()
                        .copied()
                        .filter(|id| {
                            before
                                .view()
                                .evaluated
                                .get(*id)
                                .is_none_or(|o| !o.cant_phase_out)
                        })
                        .collect();
                    let changed = if phaseable.is_empty() {
                        Vec::new()
                    } else {
                        self.window
                            .phase_out(&phaseable, &self.characteristics.attachments)?
                    };
                    if !changed.is_empty() {
                        if let Some(combat) = &mut self.combat {
                            combat.remove_from_combat(|id| changed.binary_search(&id).is_ok());
                        }
                        if let Some(src) = source_id {
                            self.characteristics
                                .phased_out_by_source
                                .entry(src)
                                .or_default()
                                .extend(changed.iter().copied());
                        }
                        for &id in &changed {
                            self.phased_out_until_attraction_roll.push((
                                id,
                                roller_seat,
                                *max_roll,
                            ));
                        }
                        mutated = changed.clone();
                        succeeded = true;
                        self.emit_from(cause, &before, None, ctx.append, |_, _, _| {
                            Ok(vec![RulesOccurrence::Phased {
                                objects: changed,
                                out: true,
                            }])
                        })?;
                    }
                }
            }
            ObjectMutation::Orientation(OrientationOp::PhaseOutUntilPlaneswalk) => {
                let source_id = match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                };
                if !selected.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let phaseable: Vec<_> = selected
                        .iter()
                        .copied()
                        .filter(|id| {
                            before
                                .view()
                                .evaluated
                                .get(*id)
                                .is_none_or(|o| !o.cant_phase_out)
                        })
                        .collect();
                    let changed = if phaseable.is_empty() {
                        Vec::new()
                    } else {
                        self.window
                            .phase_out(&phaseable, &self.characteristics.attachments)?
                    };
                    if !changed.is_empty() {
                        if let Some(combat) = &mut self.combat {
                            combat.remove_from_combat(|id| changed.binary_search(&id).is_ok());
                        }
                        if let Some(src) = source_id {
                            self.characteristics
                                .phased_out_by_source
                                .entry(src)
                                .or_default()
                                .extend(changed.iter().copied());
                        }
                        self.phased_out_until_planeswalk
                            .extend(changed.iter().copied());
                        mutated = changed.clone();
                        succeeded = true;
                        self.emit_from(cause, &before, None, ctx.append, |_, _, _| {
                            Ok(vec![RulesOccurrence::Phased {
                                objects: changed,
                                out: true,
                            }])
                        })?;
                    }
                }
            }
            ObjectMutation::Orientation(OrientationOp::Transform) => {
                if !selected.is_empty() {
                    self.transform_objects(entry, index, selected.clone(), ctx.append)?;
                    mutated = selected;
                    succeeded = true;
                }
            }
            ObjectMutation::Orientation(OrientationOp::TurnFaceUp) => {
                for id in selected {
                    let Some(card) = self.window.cards().get(id).cloned() else {
                        continue;
                    };
                    if card.face_down().is_none() {
                        continue;
                    }
                    if card.zone() == ObjectZone::Exile {
                        self.window.set_orientation(id, None)?;
                        self.characteristics.ext.face_down_overrides.remove(&id);
                        mutated.push(id);
                        continue;
                    }
                    if card.zone() != ObjectZone::Battlefield {
                        continue;
                    }
                    let underlying = self
                        .printed_face(&card)
                        .ok_or(EffectError::InconsistentProgram)?;
                    if underlying.has_type(CardType::Instant)
                        || underlying.has_type(CardType::Sorcery)
                    {
                        continue;
                    }
                    let before = self.rules_snapshot(None)?;
                    self.characteristics.turn_face_up_before_events.remove(&id);
                    self.window.set_orientation(id, None)?;
                    mutated.push(id);
                    self.emit_from(cause.clone(), &before, None, ctx.append, |old, new, _| {
                        Ok(vec![RulesOccurrence::TurnedFaceUpByEffect {
                            before: Box::new(
                                old.appearance(id).ok_or(EffectError::InconsistentProgram)?,
                            ),
                            after: Box::new(
                                new.appearance(id).ok_or(EffectError::InconsistentProgram)?,
                            ),
                        }])
                    })?;
                }
                succeeded = !mutated.is_empty();
            }
            ObjectMutation::Orientation(OrientationOp::TurnFaceDown) => {
                for id in selected {
                    let Some(card) = self.window.cards().get(id).cloned() else {
                        continue;
                    };
                    if card.zone() != ObjectZone::Battlefield
                        || card.face_down().is_some()
                        || card.is_token()
                    {
                        continue;
                    }
                    if self
                        .characteristics
                        .ext
                        .dynamic_back_faces
                        .contains_key(&id)
                        || card
                            .card_id()
                            .and_then(|cid| self.programs.get(&cid))
                            .is_some_and(|p| {
                                p.reverse_face().is_some()
                                    || p.modal_back.is_some()
                                    || p.meld_partner.is_some()
                            })
                    {
                        continue;
                    }
                    self.window
                        .set_orientation(id, Some(crate::face_down::FaceDownKind::Morph))?;
                    if self
                        .characteristics
                        .until_turned_face_down_entry_copies
                        .remove(&id)
                    {
                        self.characteristics.entry_copies.remove(&id);
                    }
                    // CR 613.2b / 708.2: If the same resolving effect defines custom face-down
                    // characteristics in the immediately following ApplyContinuous instruction
                    // (e.g. Cyber Conversion's "It's a 2/2 Cyberman artifact creature"), record
                    // them as Layer 1b copiable values while this permanent remains face down.
                    if let Some(Instruction::ApplyContinuous(next_spec)) = self
                        .payloads
                        .get(&entry.id())
                        .and_then(StackPayload::instructions)
                        .and_then(|ops| ops.get(index + 1))
                        && next_spec.condition.is_none()
                        && matches!(
                            next_spec.duration,
                            crate::characteristics::ResolvedDuration::NoStatedDuration
                        )
                        && let crate::toolbox::ContinuousPayload::ResolvedParts(parts_spec) =
                            &next_spec.payload
                    {
                        let mut fd_prog = crate::face_down::FaceDownKind::Manifest
                            .definition()
                            .clone();
                        let mut has_custom = false;
                        for part in &parts_spec.0 {
                            match part {
                                crate::characteristics::ResolvedPartSpec::Type(tc) => {
                                    has_custom = true;
                                    match &tc.types {
                                        crate::characteristics::TypeOperation::Set(types) => {
                                            fd_prog.card_types = types.clone();
                                        }
                                        crate::characteristics::TypeOperation::Add(types) => {
                                            fd_prog.card_types.extend(types.iter().copied());
                                        }
                                        crate::characteristics::TypeOperation::Remove(types) => {
                                            fd_prog.card_types.retain(|t| !types.contains(t));
                                        }
                                        crate::characteristics::TypeOperation::Keep => {}
                                    }
                                    match &tc.subtypes {
                                        crate::characteristics::SubtypeOperation::Set(
                                            crate::characteristics::InstructionSubtypeOperand::Literal(
                                                subs,
                                            ),
                                        ) => {
                                            fd_prog.creature_subtypes = subs.clone();
                                        }
                                        crate::characteristics::SubtypeOperation::Add(
                                            crate::characteristics::InstructionSubtypeOperand::Literal(
                                                subs,
                                            ),
                                        ) => {
                                            fd_prog
                                                .creature_subtypes
                                                .extend(subs.iter().copied());
                                        }
                                        crate::characteristics::SubtypeOperation::Remove(subs) => {
                                            fd_prog
                                                .creature_subtypes
                                                .retain(|s| !subs.contains(s));
                                        }
                                        _ => {}
                                    }
                                }
                                crate::characteristics::ResolvedPartSpec::SetPT(pt) => {
                                    has_custom = true;
                                    if let crate::program::ProgramKind::Permanent(perm) =
                                        &mut fd_prog.kind
                                    {
                                        perm.printed_pt = Some(pt.clone().into());
                                    }
                                }
                                crate::characteristics::ResolvedPartSpec::Color(cc) => {
                                    has_custom = true;
                                    match cc {
                                        crate::characteristics::ColorOperation::Set(cols) => {
                                            fd_prog.color_indicator = Some(cols.clone());
                                            fd_prog.effect_defined_colors = Some(cols.clone());
                                        }
                                        crate::characteristics::ColorOperation::Add(cols) => {
                                            let mut merged = fd_prog.defined_colors();
                                            merged.extend(cols.iter().copied());
                                            fd_prog.effect_defined_colors = Some(merged);
                                        }
                                        crate::characteristics::ColorOperation::Remove(cols) => {
                                            let mut merged = fd_prog.defined_colors();
                                            merged.retain(|c| !cols.contains(c));
                                            fd_prog.effect_defined_colors = Some(merged);
                                        }
                                    }
                                }
                                crate::characteristics::ResolvedPartSpec::Abilities(ab)
                                    if !ab.granted_keywords.is_empty() =>
                                {
                                    has_custom = true;
                                    fd_prog
                                        .printed_keywords
                                        .extend(ab.granted_keywords.iter().copied());
                                }
                                _ => {}
                            }
                        }
                        if has_custom {
                            self.characteristics
                                .ext
                                .face_down_overrides
                                .insert(id, Box::new(fd_prog));
                        }
                    }
                    mutated.push(id);
                }
                succeeded = !mutated.is_empty();
            }
            ObjectMutation::Orientation(OrientationOp::TurnOver) => {
                let mut to_transform = Vec::new();
                for id in selected {
                    let Some(card) = self.window.cards().get(id).cloned() else {
                        continue;
                    };
                    if card.zone() != ObjectZone::Battlefield || card.is_token() {
                        continue;
                    }
                    let is_dfc = self
                        .characteristics
                        .ext
                        .dynamic_back_faces
                        .contains_key(&id)
                        || card
                            .card_id()
                            .and_then(|cid| self.programs.get(&cid))
                            .is_some_and(|p| p.back_face().is_some());
                    if is_dfc {
                        to_transform.push(id);
                        mutated.push(id);
                    } else if card.face_down().is_some() {
                        let underlying = self
                            .printed_face(&card)
                            .ok_or(EffectError::InconsistentProgram)?;
                        if underlying.has_type(CardType::Instant)
                            || underlying.has_type(CardType::Sorcery)
                        {
                            continue;
                        }
                        let before = self.rules_snapshot(None)?;
                        self.characteristics.turn_face_up_before_events.remove(&id);
                        self.window.set_orientation(id, None)?;
                        mutated.push(id);
                        self.emit_from(cause.clone(), &before, None, ctx.append, |old, new, _| {
                            Ok(vec![RulesOccurrence::TurnedFaceUpByEffect {
                                before: Box::new(
                                    old.appearance(id).ok_or(EffectError::InconsistentProgram)?,
                                ),
                                after: Box::new(
                                    new.appearance(id).ok_or(EffectError::InconsistentProgram)?,
                                ),
                            }])
                        })?;
                    } else {
                        self.window
                            .set_orientation(id, Some(crate::face_down::FaceDownKind::Morph))?;
                        if self
                            .characteristics
                            .until_turned_face_down_entry_copies
                            .remove(&id)
                        {
                            self.characteristics.entry_copies.remove(&id);
                        }
                        mutated.push(id);
                    }
                }
                if !to_transform.is_empty() {
                    self.transform_objects(entry, index, to_transform, ctx.append)?;
                }
                succeeded = !mutated.is_empty();
            }
            ObjectMutation::Orientation(OrientationOp::Meld {
                enters_tapped,
                enters_attacking,
            }) => {
                if let Some(melded_id) = self.meld_objects(
                    entry,
                    index,
                    &selected,
                    *enters_tapped,
                    *enters_attacking,
                    ctx.append,
                )? {
                    mutated.push(melded_id);
                    succeeded = true;
                }
            }
            ObjectMutation::Orientation(OrientationOp::Augment) => {
                if let Some(&host) = selected.first()
                    && self.augment_host_permanent(entry, host)?
                {
                    mutated.push(host);
                    succeeded = true;
                }
            }
            ObjectMutation::Regenerate => {
                if !selected.is_empty() {
                    self.create_regeneration_shields(
                        entry.id(),
                        index,
                        selected.clone(),
                        ctx.append,
                    )?;
                    mutated = selected;
                    succeeded = true;
                }
            }
            ObjectMutation::RemoveAllMarkedDamage => {
                for &id in &selected {
                    let had_dmg = self.damage.remove(&id).is_some();
                    self.damage_by_source.remove(&id);
                    let had_dt = self.deathtouch_damage.remove(&id);
                    if had_dmg || had_dt {
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::Goad { by, duration } => {
                let goader = self
                    .eval_player_selector_at(controller, Some(entry), by, self.resolution_cursor())?
                    .into_iter()
                    .next()
                    .unwrap_or(controller);
                let resolved_dur = match duration {
                    crate::characteristics::ResolvedDuration::UntilControllerNextTurn => {
                        Some(crate::characteristics::ResolvedDuration::UntilControllerNextTurn)
                    }
                    crate::characteristics::ResolvedDuration::NoStatedDuration => {
                        Some(crate::characteristics::ResolvedDuration::NoStatedDuration)
                    }
                    other => self.resolve_duration(entry, other.clone())?,
                };
                if let Some(resolved_dur) = resolved_dur {
                    let source_id = match entry.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    };
                    for id in selected {
                        if self
                            .window
                            .cards()
                            .get(id)
                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                        {
                            match &resolved_dur {
                                crate::characteristics::ResolvedDuration::UntilControllerNextTurn => {
                                    self.goaded.entry(id).or_default().insert(goader);
                                }
                                crate::characteristics::ResolvedDuration::NoStatedDuration => {
                                    self.goaded.entry(id).or_default().insert(goader);
                                    self.permanent_goaded.entry(id).or_default().insert(goader);
                                }
                                crate::characteristics::ResolvedDuration::WhileTargetUnderCurrentControl => {
                                    if let Some(target_card) = self.window.cards().get(id)
                                        && let (Some(t_ctrl), Some(t_epoch)) =
                                            (target_card.controller(), target_card.control_epoch())
                                    {
                                        self.timed_goads.push(super::super::TimedGoad {
                                            object: id,
                                            goader,
                                            controller,
                                            source: source_id,
                                            duration: crate::characteristics::ResolvedDuration::WhileSourceControlled {
                                                source: id,
                                                controller: t_ctrl,
                                                epoch: t_epoch,
                                            },
                                        });
                                    }
                                }
                                _ => {
                                    self.timed_goads.push(super::super::TimedGoad {
                                        object: id,
                                        goader,
                                        controller,
                                        source: source_id,
                                        duration: resolved_dur.clone(),
                                    });
                                }
                            }
                            self.characteristics.goaded_objects.insert(id);
                            mutated.push(id);
                        }
                    }
                }
                succeeded = !mutated.is_empty();
            }
            ObjectMutation::TapState(TapStateOp::Exert) => {
                for id in selected {
                    if self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                    {
                        let before = self.rules_snapshot(None)?;
                        self.skip_next_controller_untap.insert(id);
                        self.characteristics.exerted_objects_this_turn.insert(id);
                        mutated.push(id);
                        self.emit_from(cause.clone(), &before, None, ctx.append, |_, _, _| {
                            Ok(vec![RulesOccurrence::KeywordActionPerformed {
                                player: controller,
                                action: crate::program::PlayerTriggerAction::Exerted,
                            }])
                        })?;
                    }
                }
                succeeded = !mutated.is_empty();
            }
            ObjectMutation::Attach(AttachOp::ToObject {
                host,
                ability: None,
            }) => {
                let host_opt = self
                    .eval_object_query_at(controller, Some(entry), host, self.resolution_cursor())?
                    .into_iter()
                    .next();
                if let Some(host_id) = host_opt {
                    let before = self.rules_snapshot(None)?;
                    let mut changes = Vec::new();
                    for att_id in selected {
                        if let Some(change) =
                            self.attach_if_legal(entry.id(), att_id, TargetRef::Object(host_id))?
                        {
                            mutated.push(att_id);
                            changes.push(change);
                        }
                    }
                    if !changes.is_empty() {
                        succeeded = true;
                        self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(changes))?;
                    }
                }
            }
            ObjectMutation::Control(ControlOp::ChangeOwnership { new_owner }) => {
                let seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    new_owner,
                    self.resolution_cursor(),
                )?;
                if let Some(&owner) = seats.first() {
                    for &obj_id in &selected {
                        if self.window.cards().get(obj_id).is_some() {
                            self.window.set_owner(obj_id, owner)?;
                            succeeded = true;
                        }
                    }
                }
            }
            ObjectMutation::Control(ControlOp::ExchangeOwnership { other }) => {
                let others = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    other,
                    self.resolution_cursor(),
                )?;
                if let Some(&first_id) = selected.first()
                    && let Some(&second_id) = others.first()
                    && self.window.cards().get(first_id).is_some()
                    && self.window.cards().get(second_id).is_some()
                {
                    self.window.exchange_ownership(first_id, second_id)?;
                    succeeded = true;
                }
            }
            ObjectMutation::Control(ControlOp::Exchange { other }) => {
                // CR 701.10a: support exchanging control of a bound spell on the stack and a
                // permanent on the battlefield (e.g. Sudden Substitution).
                let bound_stack_entry = |q: &crate::toolbox::ObjectQuery| -> Option<StackEntryId> {
                    if let crate::toolbox::ObjectQuery::Bound(slot) = q {
                        self.resolution_cursor()
                            .and_then(|c| c.env.target_stack_entries(*slot).into_iter().next())
                    } else {
                        None
                    }
                };
                let stack_a = bound_stack_entry(&spec.source);
                let stack_b = bound_stack_entry(other);
                if let Some((spell_id, perm_id)) = match (stack_a, stack_b) {
                    (Some(s), None) => self
                        .eval_object_query_at(
                            controller,
                            Some(entry),
                            other,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next()
                        .map(|p| (s, p)),
                    (None, Some(s)) => selected.first().copied().map(|p| (s, p)),
                    _ => None,
                } {
                    let before = self.rules_snapshot(None)?;
                    let current = &before.view().evaluated;
                    let spell_ctrl = self
                        .window
                        .entries()
                        .iter()
                        .find(|s| s.id() == spell_id)
                        .map(StackEntry::controller);
                    let perm_ctrl = current
                        .get(perm_id)
                        .filter(|o| o.zone == ObjectZone::Battlefield)
                        .and_then(|o| o.controller);
                    if let (Some(sc), Some(pc)) = (spell_ctrl, perm_ctrl)
                        && sc != pc
                    {
                        let prev_spell_ctrl = self.window.gain_spell_control(spell_id, pc)?;
                        let eff_perm = self.characteristics.add_effect(
                            entry.id(),
                            perm_id,
                            ResolvedParts(vec![ResolvedPart::Control(sc)]),
                            crate::characteristics::ResolvedDuration::NoStatedDuration,
                        )?;
                        self.emit_from(cause.clone(), &before, None, ctx.append, |old, new, _| {
                            let app = characteristic_appearance_changes(
                                old,
                                new,
                                eff_perm.affected.iter().copied(),
                            )?;
                            Ok(vec![
                                RulesOccurrence::SpellControllerChanged {
                                    entry: spell_id,
                                    before: prev_spell_ctrl,
                                    after: pc,
                                },
                                RulesOccurrence::ContinuousEffectCreated {
                                    effect: eff_perm,
                                    appearances: app,
                                },
                            ])
                        })?;
                        mutated = vec![perm_id];
                        succeeded = true;
                    }
                } else {
                    let (a_opt, b_opt) =
                        if matches!(spec.source, crate::toolbox::ObjectQuery::Targets)
                            && matches!(other.as_ref(), crate::toolbox::ObjectQuery::Targets)
                            && self.window.target_assessment().is_some()
                        {
                            let targets: Vec<ObjectId> =
                                self.legal_permanent_targets()?.into_iter().collect();
                            if targets.len() == 2 {
                                (Some(targets[0]), Some(targets[1]))
                            } else {
                                // CR 701.10a: if the entire exchange cannot be completed because fewer
                                // than two legal permanent targets remain, nothing happens.
                                (None, None)
                            }
                        } else if other.as_ref() == &spec.source {
                            if selected.len() == 2 {
                                (Some(selected[0]), Some(selected[1]))
                            } else {
                                (None, None)
                            }
                        } else {
                            let a_opt =
                                if matches!(spec.source, crate::toolbox::ObjectQuery::Targets)
                                    && self.window.target_assessment().is_some()
                                {
                                    self.legal_permanent_targets()?.into_iter().next()
                                } else {
                                    selected.first().copied()
                                };
                            let b_opt =
                                if matches!(other.as_ref(), crate::toolbox::ObjectQuery::Targets)
                                    && self.window.target_assessment().is_some()
                                {
                                    self.legal_permanent_targets()?.into_iter().next()
                                } else {
                                    self.eval_object_query_at(
                                        controller,
                                        Some(entry),
                                        other,
                                        self.resolution_cursor(),
                                    )?
                                    .into_iter()
                                    .next()
                                };
                            (a_opt, b_opt)
                        };
                    if let (Some(a), Some(b)) = (a_opt, b_opt)
                        && a != b
                    {
                        let before = self.rules_snapshot(None)?;
                        let current = &before.view().evaluated;
                        let pairwise_ok = self
                            .payloads
                            .get(&entry.id())
                            .and_then(|p| match p {
                                crate::effects::StackPayload::Instructions(inner) => {
                                    Some(&inner.body)
                                }
                                crate::effects::StackPayload::Permanent => None,
                            })
                            .is_none_or(|body| {
                                self.validate_multi_target_constraints(
                                    body,
                                    &[TargetRef::Object(a), TargetRef::Object(b)],
                                    current,
                                )
                                .is_ok()
                            });
                        let ctrl_a = current
                            .get(a)
                            .filter(|o| o.zone == ObjectZone::Battlefield)
                            .and_then(|o| o.controller);
                        let ctrl_b = current
                            .get(b)
                            .filter(|o| o.zone == ObjectZone::Battlefield)
                            .and_then(|o| o.controller);
                        if pairwise_ok
                            && let (Some(ca), Some(cb)) = (ctrl_a, ctrl_b)
                            && ca != cb
                        {
                            let eff_a = self.characteristics.add_effect(
                                entry.id(),
                                a,
                                ResolvedParts(vec![ResolvedPart::Control(cb)]),
                                crate::characteristics::ResolvedDuration::NoStatedDuration,
                            )?;
                            let eff_b = self.characteristics.add_effect(
                                entry.id(),
                                b,
                                ResolvedParts(vec![ResolvedPart::Control(ca)]),
                                crate::characteristics::ResolvedDuration::NoStatedDuration,
                            )?;
                            self.emit_from(
                                cause.clone(),
                                &before,
                                None,
                                ctx.append,
                                |old, new, _| {
                                    let app_a = characteristic_appearance_changes(
                                        old,
                                        new,
                                        eff_a.affected.iter().copied(),
                                    )?;
                                    let app_b = characteristic_appearance_changes(
                                        old,
                                        new,
                                        eff_b.affected.iter().copied(),
                                    )?;
                                    Ok(vec![
                                        RulesOccurrence::ContinuousEffectCreated {
                                            effect: eff_a,
                                            appearances: app_a,
                                        },
                                        RulesOccurrence::ContinuousEffectCreated {
                                            effect: eff_b,
                                            appearances: app_b,
                                        },
                                    ])
                                },
                            )?;
                            mutated = vec![a, b];
                            succeeded = true;
                        }
                    }
                }
            }
            ObjectMutation::Attach(AttachOp::ToPlayer { player }) => {
                let seat_opt = self
                    .eval_player_selector_at(
                        controller,
                        Some(entry),
                        player,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next();
                if let Some(seat) = seat_opt {
                    let before = self.rules_snapshot(None)?;
                    let mut changes = Vec::new();
                    for att_id in selected {
                        if let Some(change) =
                            self.attach_if_legal(entry.id(), att_id, TargetRef::Player(seat))?
                        {
                            mutated.push(att_id);
                            changes.push(change);
                        }
                    }
                    if !changes.is_empty() {
                        succeeded = true;
                        self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(changes))?;
                    }
                }
            }
            ObjectMutation::Attach(op @ (AttachOp::Unattach | AttachOp::UnattachFromHost)) => {
                if !selected.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let mut changes = Vec::new();
                    let bind_host = matches!(op, AttachOp::UnattachFromHost);
                    for obj_id in selected {
                        if self.window.cards().phased_out_under(obj_id).is_none()
                            && let Some(host) = self.characteristics.detach(obj_id)
                        {
                            if bind_host {
                                if let TargetRef::Object(host_id) = host {
                                    mutated.push(host_id);
                                }
                            } else {
                                mutated.push(obj_id);
                            }
                            changes.push(RulesOccurrence::AttachmentChanged {
                                source: obj_id,
                                before: Some(host),
                                after: None,
                            });
                        }
                    }
                    if !changes.is_empty() {
                        succeeded = true;
                        self.emit_from(cause, &before, None, ctx.append, |_, _, _| Ok(changes))?;
                    }
                }
            }
            ObjectMutation::Attach(AttachOp::Licid { end_cost }) => {
                let (licid_opt, host_opt) =
                    if matches!(spec.source, crate::toolbox::ObjectQuery::Source) {
                        let licid = selected.first().copied().or(source_id);
                        let host = self
                            .instruction_target(entry)
                            .ok()
                            .and_then(|bound| match bound.choice().target {
                                TargetRef::Object(id) => Some(id),
                                _ => None,
                            })
                            .or_else(|| {
                                self.resolution_cursor().and_then(|c| {
                                    c.env.objects(crate::toolbox::BindingId(0)).first().copied()
                                })
                            });
                        (licid, host)
                    } else if let Some(src) = source_id
                        && !selected.contains(&src)
                    {
                        (Some(src), selected.first().copied())
                    } else {
                        let licid = selected.first().copied().or(source_id);
                        let host =
                            self.instruction_target(entry).ok().and_then(|bound| {
                                match bound.choice().target {
                                    TargetRef::Object(id) => Some(id),
                                    _ => None,
                                }
                            });
                        (licid, host)
                    };
                if let (Some(licid_id), Some(host_id)) = (licid_opt, host_opt)
                    && self
                        .window
                        .cards()
                        .get(licid_id)
                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                    && self
                        .window
                        .cards()
                        .get(host_id)
                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                {
                    let before = self.rules_snapshot(None)?;
                    let end_ability = crate::activated::ActivatedAbility {
                        id: crate::activated::ActivatedAbilityId(
                            u64::MAX.saturating_sub(1).saturating_sub(self.revision),
                        ),
                        mana_cost: end_cost.clone(),
                        source_cost: crate::activated::SourceCost::None,
                        body: crate::program::ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::MutateObject(Box::new(
                                MutateObjectSpec::all(
                                    crate::toolbox::ObjectQuery::Source,
                                    ObjectMutation::Attach(AttachOp::Unattach),
                                ),
                            ))],
                        ),
                    };
                    let parts = ResolvedParts(vec![
                        ResolvedPart::Type(crate::characteristics::TypeChange {
                            supertypes: crate::characteristics::TypeOperation::Keep,
                            types: crate::characteristics::TypeOperation::Set(BTreeSet::from([
                                CardType::Enchantment,
                            ])),
                            subtypes: crate::characteristics::SubtypeOperation::Set(BTreeSet::new()),
                            land_subtypes: crate::characteristics::SubtypeOperation::Keep,
                        }),
                        ResolvedPart::Abilities(crate::characteristics::AbilityChange::remove(
                            crate::characteristics::AbilityRemoval::All,
                        )),
                        ResolvedPart::GrantActivated(Box::new(end_ability)),
                    ]);
                    let effect = self.characteristics.add_effect(
                        entry.id(),
                        licid_id,
                        parts,
                        crate::characteristics::ResolvedDuration::NoStatedDuration,
                    )?;
                    self.characteristics
                        .bestowed_auras
                        .insert(licid_id, effect.id);
                    if let Some(attach_occ) =
                        self.attach_if_legal(entry.id(), licid_id, TargetRef::Object(host_id))?
                    {
                        self.emit_from(cause.clone(), &before, None, ctx.append, |old, new, _| {
                            let appearances = occurrence_flow::characteristic_appearance_changes(
                                old,
                                new,
                                effect.affected.iter().copied(),
                            )?;
                            Ok(vec![
                                RulesOccurrence::ContinuousEffectCreated {
                                    effect: effect.clone(),
                                    appearances,
                                },
                                attach_occ.clone(),
                            ])
                        })?;
                        mutated.push(licid_id);
                        succeeded = true;
                    } else {
                        self.characteristics.detach(licid_id);
                    }
                }
            }
            ObjectMutation::Counters(CounterOp::Add { kind, amount }) => {
                let n = self.resolve_value_expr_with_source(
                    controller,
                    amount,
                    self.resolution_cursor(),
                    source_id,
                )?;
                let placed = if n.is_positive() && !selected.is_empty() {
                    let pairs: Vec<(ObjectId, RulesInteger)> =
                        selected.iter().map(|&id| (id, n.clone())).collect();
                    self.place_divided_counters_recorded(*kind, pairs, cause, ctx.append)?
                } else {
                    Vec::new()
                };
                mutated = placed.iter().map(|(id, _)| *id).collect();
                succeeded = !placed.is_empty();
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_counters_placed = placed
                        .into_iter()
                        .map(|(id, amt)| (id, *kind, amt))
                        .collect();
                }
            }
            ObjectMutation::Counters(CounterOp::AddBoundKind {
                kind_binding,
                amount,
            }) => {
                if let Some(kind) = self
                    .resolution_cursor()
                    .and_then(|c| c.env.counter_kind(*kind_binding))
                {
                    let n = self.resolve_value_expr_with_source(
                        controller,
                        amount,
                        self.resolution_cursor(),
                        source_id,
                    )?;
                    let placed = if n.is_positive() && !selected.is_empty() {
                        let pairs: Vec<(ObjectId, RulesInteger)> =
                            selected.iter().map(|&id| (id, n.clone())).collect();
                        self.place_divided_counters_recorded(kind, pairs, cause, ctx.append)?
                    } else {
                        Vec::new()
                    };
                    mutated = placed.iter().map(|(id, _)| *id).collect();
                    succeeded = !placed.is_empty();
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.last_counters_placed = placed
                            .into_iter()
                            .map(|(id, amt)| (id, kind, amt))
                            .collect();
                    }
                }
            }
            ObjectMutation::Counters(CounterOp::Remove { kind, amount }) => {
                let total = self.remove_counters_from_objects(
                    entry,
                    index,
                    &selected,
                    *kind,
                    Some(amount),
                    ctx.append,
                )?;
                if total.is_positive() {
                    mutated = selected;
                    succeeded = true;
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_action_count = Some(total);
                    cur.results.last_action_succeeded = succeeded;
                }
            }
            ObjectMutation::Counters(CounterOp::RemoveExact { kind, amount }) => {
                let needed = self
                    .resolve_value_expr_with_source(
                        controller,
                        amount,
                        self.resolution_cursor(),
                        source_id,
                    )?
                    .max(0.into());
                let mut total_removed = RulesInteger::from(0);
                if needed.is_positive() {
                    let evaluated = self.evaluated_characteristics()?;
                    if matches!(spec.selection, ZoneSelection::Prompt { .. }) {
                        // Singular per-object prompt removal: each selected object must have and
                        // lose `needed` removable counters (CR 118.3 / 122.1).
                        let min_ok = exact_tap_cost_min.is_none_or(|req| selected.len() >= req);
                        let all_have_enough = !selected.is_empty()
                            && min_ok
                            && selected.iter().all(|&id| {
                                self.removable_permanent_counters(&evaluated, id, *kind) >= needed
                            });
                        if all_have_enough {
                            let planned_kinds = if in_compound_cost
                                && !remaining_compound_steps.is_empty()
                                && kind.is_none()
                                && let Some(need_usize) = needed.to_usize()
                            {
                                let pairs: Vec<(ObjectId, usize)> =
                                    selected.iter().map(|&id| (id, need_usize)).collect();
                                self.find_feasible_counter_kind_plan(
                                    &pairs,
                                    *kind,
                                    &remaining_compound_steps,
                                )
                            } else {
                                None
                            };
                            if let Some(plan) = planned_kinds {
                                let mut removed_by_obj: BTreeMap<ObjectId, RulesInteger> =
                                    BTreeMap::new();
                                for (id, ck, take) in plan {
                                    if take == 0 {
                                        continue;
                                    }
                                    let cap_expr = crate::program::ValueExpr::literal(
                                        RulesInteger::from_usize(take),
                                    );
                                    let removed = self.remove_counters_from_objects(
                                        entry,
                                        index,
                                        &[id],
                                        Some(ck),
                                        Some(&cap_expr),
                                        ctx.append,
                                    )?;
                                    if removed.is_positive() {
                                        total_removed = total_removed.plus(&removed);
                                        let slot = removed_by_obj
                                            .entry(id)
                                            .or_insert_with(|| RulesInteger::from(0));
                                        *slot = slot.plus(&removed);
                                    }
                                }
                                let mut all_paid = true;
                                for &id in &selected {
                                    if removed_by_obj.get(&id).is_some_and(|r| *r >= needed) {
                                        mutated.push(id);
                                    } else {
                                        all_paid = false;
                                    }
                                }
                                succeeded = all_paid;
                            } else {
                                let cap_expr = crate::program::ValueExpr::literal(needed.clone());
                                let mut all_paid = true;
                                for &id in &selected {
                                    let removed = self.remove_counters_from_objects(
                                        entry,
                                        index,
                                        &[id],
                                        *kind,
                                        Some(&cap_expr),
                                        ctx.append,
                                    )?;
                                    if removed >= needed {
                                        total_removed = total_removed.plus(&removed);
                                        mutated.push(id);
                                    } else {
                                        all_paid = false;
                                    }
                                }
                                succeeded = all_paid;
                            }
                        }
                    } else {
                        let available: RulesInteger =
                            selected.iter().fold(RulesInteger::from(0), |acc, &id| {
                                acc.plus(&self.removable_permanent_counters(&evaluated, id, *kind))
                            });
                        if available >= needed {
                            let planned = if in_compound_cost
                                && !remaining_compound_steps.is_empty()
                                && let Some(need_usize) = needed.to_usize()
                            {
                                self.find_feasible_pooled_counter_allocation(
                                    &selected,
                                    *kind,
                                    need_usize,
                                    &remaining_compound_steps,
                                )
                            } else {
                                None
                            };
                            if let Some(plan) = planned {
                                for (id, ck, take) in plan {
                                    if take == 0 {
                                        continue;
                                    }
                                    let cap_expr = crate::program::ValueExpr::literal(
                                        RulesInteger::from_usize(take),
                                    );
                                    let removed = self.remove_counters_from_objects(
                                        entry,
                                        index,
                                        &[id],
                                        Some(ck),
                                        Some(&cap_expr),
                                        ctx.append,
                                    )?;
                                    if removed.is_positive() {
                                        total_removed = total_removed.plus(&removed);
                                        if !mutated.contains(&id) {
                                            mutated.push(id);
                                        }
                                    }
                                }
                            } else {
                                let mut remaining = needed.clone();
                                for &id in &selected {
                                    if !remaining.is_positive() {
                                        break;
                                    }
                                    let cap_expr =
                                        crate::program::ValueExpr::literal(remaining.clone());
                                    let removed = self.remove_counters_from_objects(
                                        entry,
                                        index,
                                        &[id],
                                        *kind,
                                        Some(&cap_expr),
                                        ctx.append,
                                    )?;
                                    if removed.is_positive() {
                                        total_removed = total_removed.plus(&removed);
                                        remaining = remaining.minus(&removed);
                                        mutated.push(id);
                                    }
                                }
                            }
                            succeeded = total_removed >= needed;
                        }
                    }
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_action_succeeded = succeeded;
                    cur.results.last_action_count = Some(total_removed);
                }
            }
            ObjectMutation::Counters(CounterOp::Clear { kind }) => {
                let total = self.remove_counters_from_objects(
                    entry, index, &selected, *kind, None, ctx.append,
                )?;
                if total.is_positive() {
                    mutated = selected;
                    succeeded = true;
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_action_count = Some(total);
                    cur.results.last_action_succeeded = succeeded;
                }
            }
            ObjectMutation::Counters(CounterOp::Double { kind }) => {
                for id in selected {
                    let kinds: Vec<CounterKind> = match kind {
                        Some(k) => vec![*k],
                        None => self
                            .characteristics
                            .present_permanent_counter_kinds(id)
                            .into_iter()
                            .collect(),
                    };
                    for k in kinds {
                        let current = self.counters_of_kind(id, k);
                        if current.is_positive() {
                            self.place_divided_counters(
                                k,
                                vec![(id, current)],
                                cause.clone(),
                                ctx.append,
                            )?;
                            succeeded = true;
                        }
                    }
                    mutated.push(id);
                }
            }
            ObjectMutation::Counters(CounterOp::Move { to, kind, amount }) => {
                let to_opt = self
                    .eval_object_query_at(controller, Some(entry), to, self.resolution_cursor())?
                    .into_iter()
                    .next();
                let mut total_moved = RulesInteger::from(0);
                let mut last_moved_pair: Option<(ObjectId, CounterKind)> = None;
                if let Some(to_id) = to_opt {
                    let cap = match amount {
                        Some(expr) => Some(self.resolve_value_expr_with_source(
                            controller,
                            expr,
                            self.resolution_cursor(),
                            source_id,
                        )?),
                        None => None,
                    };
                    // CR 122.8: If `spec.source` is `ObjectQuery::Source` and the source was a
                    // token/copy that already ceased to exist after leaving the battlefield,
                    // `selected` is empty; still include `source_id` so its LKI counters can be
                    // placed onto `to_id`.
                    let effective_selected: Vec<ObjectId> = if selected.is_empty()
                        && matches!(spec.source, crate::toolbox::ObjectQuery::Source)
                    {
                        source_id.into_iter().collect()
                    } else {
                        selected
                    };
                    let mut remaining_cap = cap.clone();
                    for from_id in effective_selected {
                        if remaining_cap.as_ref().is_some_and(|r| !r.is_positive()) {
                            break;
                        }
                        if from_id == to_id {
                            continue;
                        }
                        let from_on_battlefield = self
                            .window
                            .cards()
                            .get(from_id)
                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield);
                        let to_on_battlefield = self
                            .window
                            .cards()
                            .get(to_id)
                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield);
                        if from_on_battlefield {
                            // CR 122.5: If the destination is no longer on the battlefield or an
                            // effect prevents counters from being placed on it, counters aren't
                            // removed from the source object.
                            if !to_on_battlefield {
                                continue;
                            }
                            let evaluated = self.evaluated_characteristics()?;
                            let kinds: Vec<CounterKind> = match kind {
                                Some(k) => vec![*k],
                                None => self
                                    .characteristics
                                    .present_permanent_counter_kinds(from_id)
                                    .into_iter()
                                    .collect(),
                            };
                            let mut moved_map = std::collections::BTreeMap::new();
                            for k in kinds {
                                if remaining_cap.as_ref().is_some_and(|r| !r.is_positive()) {
                                    break;
                                }
                                if self.permanent_counter_prevented(&evaluated, to_id, k) {
                                    continue;
                                }
                                let removed = self.remove_counters_from_objects(
                                    entry,
                                    index,
                                    &[from_id],
                                    Some(k),
                                    remaining_cap
                                        .as_ref()
                                        .map(|c| crate::program::ValueExpr::literal(c.clone()))
                                        .as_ref(),
                                    ctx.append,
                                )?;
                                if removed.is_positive() {
                                    total_moved = total_moved.plus(&removed);
                                    last_moved_pair = Some((to_id, k));
                                    if let Some(rem) = remaining_cap.as_mut() {
                                        *rem = rem.minus(&removed);
                                    }
                                    moved_map.insert(k, removed);
                                }
                            }
                            if !moved_map.is_empty() {
                                self.place_moved_counters(
                                    entry.id(),
                                    index,
                                    to_id,
                                    &moved_map,
                                    ctx.append,
                                )?;
                                mutated.push(from_id);
                                succeeded = true;
                            }
                        } else if self
                            .window
                            .cards()
                            .get(to_id)
                            .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                            && remaining_cap.as_ref().is_none_or(RulesInteger::is_positive)
                        {
                            // CR 122.8: When a triggered ability puts an object's counters onto
                            // another object and that trigger checked that the first object left
                            // the battlefield (e.g. Star Pupil, Spiteful Squad, Ambitious
                            // Augmenter), put the same number of each kind of counter from its
                            // battlefield-departure LKI onto the destination object. Non-LTB
                            // triggers (CR 122.5) must NOT fall back to trigger-time LKI if the
                            // source left the battlefield before resolution.
                            let lki_counters: std::collections::BTreeMap<
                                CounterKind,
                                RulesInteger,
                            > =
                                self.execution_bindings(entry.id())
                                    .and_then(|b| b.trigger.as_ref())
                                    .and_then(|binding| {
                                        binding.causes.members().iter().find_map(|m| {
                                            match &m.related {
                                                crate::occurrence::TriggerRelated::ZoneChange {
                                                    before,
                                                    after,
                                                    ..
                                                } if before.object.zone()
                                                    == ObjectZone::Battlefield
                                                    && after.object.zone()
                                                        != ObjectZone::Battlefield
                                                    && (before.object.id() == from_id
                                                        || after.object.id() == from_id) =>
                                                {
                                                    before.battlefield_all_counters.clone()
                                                }
                                                crate::occurrence::TriggerRelated::LeftGame(id)
                                                    if *id == from_id
                                                        && binding.source.object.id()
                                                            == from_id =>
                                                {
                                                    binding.source.battlefield_all_counters.clone()
                                                }
                                                _ => None,
                                            }
                                        })
                                    })
                                    .unwrap_or_default();
                            let mut placed_any = false;
                            for (k, count) in lki_counters {
                                if remaining_cap.as_ref().is_some_and(|r| !r.is_positive()) {
                                    break;
                                }
                                if kind.is_some_and(|wanted| wanted != k) || !count.is_positive() {
                                    continue;
                                }
                                let qty = match &remaining_cap {
                                    Some(limit) if limit < &count => limit.clone(),
                                    _ => count,
                                };
                                if qty.is_positive() {
                                    let recorded = self.place_divided_counters_recorded(
                                        k,
                                        vec![(to_id, qty.clone())],
                                        cause.clone(),
                                        ctx.append,
                                    )?;
                                    let mut placed_this_kind = false;
                                    for (dest_id, placed) in recorded {
                                        if placed.is_positive() {
                                            total_moved = total_moved.plus(&placed);
                                            last_moved_pair = Some((dest_id, k));
                                            placed_any = true;
                                            placed_this_kind = true;
                                        }
                                    }
                                    // Decrement the shared cap by `qty` moved from the source,
                                    // NOT by replacement-adjusted `placed` (e.g. Doubling Season).
                                    if placed_this_kind && let Some(rem) = remaining_cap.as_mut() {
                                        *rem = rem.minus(&qty);
                                    }
                                }
                            }
                            if placed_any {
                                mutated.push(from_id);
                                succeeded = true;
                            }
                        }
                    }
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.results.last_action_succeeded = succeeded;
                    cur.results.last_action_count = Some(total_moved);
                    if last_moved_pair.is_some() {
                        cur.results.last_moved_counter = last_moved_pair;
                    }
                }
            }
            ObjectMutation::Counters(CounterOp::AddOneOfEach) => {
                for id in selected {
                    let kinds: Vec<CounterKind> = self
                        .characteristics
                        .present_permanent_counter_kinds(id)
                        .into_iter()
                        .collect();
                    for k in kinds {
                        self.place_divided_counters(
                            k,
                            vec![(id, RulesInteger::from(1))],
                            cause.clone(),
                            ctx.append,
                        )?;
                        succeeded = true;
                    }
                    mutated.push(id);
                }
            }
            ObjectMutation::Counters(CounterOp::EachKind(each_op)) => match each_op {
                crate::toolbox::EachCounterKindOp::AddOrRemoveOne => {
                    for id in selected {
                        let kinds: Vec<CounterKind> = self
                            .characteristics
                            .present_permanent_counter_kinds(id)
                            .into_iter()
                            .collect();
                        for k in kinds {
                            self.place_divided_counters(
                                k,
                                vec![(id, RulesInteger::from(1))],
                                cause.clone(),
                                ctx.append,
                            )?;
                            succeeded = true;
                        }
                        mutated.push(id);
                    }
                }
                crate::toolbox::EachCounterKindOp::AddOneChosenPresent => {
                    for id in selected {
                        if let Some(k) = self
                            .characteristics
                            .present_permanent_counter_kinds(id)
                            .into_iter()
                            .next()
                        {
                            self.place_divided_counters(
                                k,
                                vec![(id, RulesInteger::from(1))],
                                cause.clone(),
                                ctx.append,
                            )?;
                            succeeded = true;
                            mutated.push(id);
                        }
                    }
                }
                crate::toolbox::EachCounterKindOp::ChooseRecipientFromObjects { .. } => {
                    unreachable!("handled before selection dispatch")
                }
                crate::toolbox::EachCounterKindOp::FromObjects {
                    from,
                    missing_only,
                    move_from_source,
                } => {
                    let donors = self.eval_object_query_at(
                        controller,
                        Some(entry),
                        from,
                        self.resolution_cursor(),
                    )?;
                    let mut donor_kinds: std::collections::BTreeMap<CounterKind, ObjectId> =
                        std::collections::BTreeMap::new();
                    for donor_id in donors {
                        for k in self
                            .characteristics
                            .present_permanent_counter_kinds(donor_id)
                        {
                            donor_kinds.entry(k).or_insert(donor_id);
                        }
                    }
                    for id in selected {
                        let existing = if *missing_only {
                            self.characteristics.present_permanent_counter_kinds(id)
                        } else {
                            std::collections::BTreeSet::new()
                        };
                        let mut moved_map = std::collections::BTreeMap::new();
                        for (&k, &donor_id) in &donor_kinds {
                            if *missing_only && existing.contains(&k) {
                                continue;
                            }
                            if *move_from_source {
                                if donor_id == id {
                                    continue;
                                }
                                let one = crate::program::ValueExpr::literal(1);
                                let removed = self.remove_counters_from_objects(
                                    entry,
                                    index,
                                    &[donor_id],
                                    Some(k),
                                    Some(&one),
                                    ctx.append,
                                )?;
                                if removed.is_positive() {
                                    moved_map.insert(k, removed);
                                }
                            } else {
                                self.place_divided_counters(
                                    k,
                                    vec![(id, RulesInteger::from(1))],
                                    cause.clone(),
                                    ctx.append,
                                )?;
                                succeeded = true;
                            }
                        }
                        if !moved_map.is_empty() {
                            self.place_moved_counters(
                                entry.id(),
                                index,
                                id,
                                &moved_map,
                                ctx.append,
                            )?;
                            succeeded = true;
                        }
                        mutated.push(id);
                    }
                }
                crate::toolbox::EachCounterKindOp::CopyFromTriggerEvent => {
                    let triggered: Vec<(CounterKind, RulesInteger)> = self
                        .execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .map(|binding| {
                            binding
                                .causes
                                .members()
                                .iter()
                                .filter_map(|m| match &m.related {
                                    crate::occurrence::TriggerRelated::CounterDelta {
                                        delta,
                                        kind: Some(k),
                                        ..
                                    } if delta.is_positive() && !k.is_player_counter() => {
                                        Some((*k, delta.clone()))
                                    }
                                    _ => None,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    for id in selected {
                        for (k, amt) in &triggered {
                            self.place_divided_counters(
                                *k,
                                vec![(id, amt.clone())],
                                cause.clone(),
                                ctx.append,
                            )?;
                            succeeded = true;
                        }
                        mutated.push(id);
                    }
                }
            },
            ObjectMutation::Counters(CounterOp::TransferFromTriggeringLki) => {
                let lki_counters: std::collections::BTreeMap<CounterKind, RulesInteger> = self
                    .execution_bindings(entry.id())
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|binding| {
                        binding
                            .causes
                            .members()
                            .first()
                            .and_then(|m| match &m.related {
                                crate::occurrence::TriggerRelated::ZoneChange {
                                    before, ..
                                } => before.battlefield_all_counters.clone(),
                                _ => None,
                            })
                            .or_else(|| binding.source.battlefield_all_counters.clone())
                    })
                    .unwrap_or_default();
                for id in selected {
                    if self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                    {
                        for (kind, count) in &lki_counters {
                            if count.is_positive() {
                                self.place_divided_counters(
                                    *kind,
                                    vec![(id, count.clone())],
                                    cause.clone(),
                                    ctx.append,
                                )?;
                                succeeded = true;
                            }
                        }
                        mutated.push(id);
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::GrantFlashback) => {
                let evaluated = self.evaluated_characteristics()?;
                for id in selected {
                    if evaluated.get(id).is_some_and(|card| {
                        card.zone == ObjectZone::Graveyard(controller)
                            && (card.has_type(CardType::Instant)
                                || card.has_type(CardType::Sorcery))
                    }) {
                        self.granted_flashback.insert(id);
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::GrantFlashbackCost(cost)) => {
                let evaluated = self.evaluated_characteristics()?;
                for id in selected {
                    if evaluated.get(id).is_some_and(|card| {
                        card.zone == ObjectZone::Graveyard(controller)
                            && (card.has_type(CardType::Instant)
                                || card.has_type(CardType::Sorcery))
                    }) {
                        self.granted_flashback_costs.insert(id, cost.clone());
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::GrantGraveyardKeyword(kind)) => {
                let evaluated = self.evaluated_characteristics()?;
                for id in selected {
                    if !evaluated.get(id).is_some_and(|card| {
                        card.zone == ObjectZone::Graveyard(controller) && card.is_creature()
                    }) {
                        continue;
                    }
                    let Some(base) = self
                        .window
                        .cards()
                        .get(id)
                        .and_then(|physical| physical.base_program(&self.programs))
                    else {
                        continue;
                    };
                    // CR 118.6: cards with no printed mana cost have an unpayable encore/embalm cost.
                    let Some(mana_cost) = base.printed_mana_cost().cloned() else {
                        continue;
                    };
                    let hybrid_symbols = base.hybrid_symbols.clone();
                    let body = match *kind {
                        crate::toolbox::GraveyardGrantedKeyword::Encore => ExecutableBody::new(
                            BodyTarget::None,
                            vec![Instruction::StackOp(Box::new(
                                crate::toolbox::StackOpSpec::encore(),
                            ))],
                        ),
                        crate::toolbox::GraveyardGrantedKeyword::Embalm { zombie_type } => {
                            ExecutableBody::new(
                                BodyTarget::None,
                                vec![Instruction::MutateObject(Box::new(
                                    MutateObjectSpec::create_token_copy(
                                        crate::toolbox::ObjectQuery::Source,
                                        Box::new(crate::toolbox::TokenCopySpec {
                                            count: crate::program::ValueExpr::literal(1),
                                            recipients: crate::token::TokenRecipients::Controller,
                                            enters_tapped: false,
                                            enters_attacking: false,
                                            haste: false,
                                            sacrifice_at_end_step: false,
                                            exile_at_end_step: false,
                                            nonlegendary: false,
                                            extra_types: BTreeSet::new(),
                                            extra_subtypes: BTreeSet::from([zombie_type]),
                                            extra_keywords: BTreeSet::new(),
                                            override_pt: None,
                                            extra_colors: BTreeSet::new(),
                                            override_colors: Some(BTreeSet::from([
                                                crate::characteristics::Color::White,
                                            ])),
                                            strip_mana_cost: true,
                                            defender_scope:
                                                crate::token::AttackingDefenderScope::AnyLegal,
                                            extra_activated: Vec::new(),
                                            extra_triggered: Vec::new(),
                                            extra_static: Vec::new(),
                                            extra_mana: Vec::new(),
                                            extra_counters: Vec::new(),
                                            keep_name: false,
                                            replace_subtypes: false,
                                            replace_types: false,
                                            extra_supertypes: BTreeSet::new(),
                                            override_name: None,
                                            attach_to: None,
                                            mod_ext: crate::toolbox::TokenCopyModification {
                                                from_embalm: true,
                                                ..crate::toolbox::TokenCopyModification::default()
                                            },
                                        }),
                                    ),
                                ))],
                            )
                        }
                    };
                    let ability = crate::activated::ActivatedAbility {
                        id: crate::activated::ActivatedAbilityId(0),
                        mana_cost,
                        source_cost: crate::activated::SourceCost::Exile {
                            tap_source: false,
                            from_graveyard: true,
                        },
                        body,
                    };
                    let parts = ResolvedParts(vec![ResolvedPart::GrantActivatedRestricted {
                        ability: Box::new(ability),
                        restriction: Some(Box::new(
                            crate::activated::ActivationRestriction::Sorcery,
                        )),
                        extra_costs: Vec::new(),
                        hybrid_symbols,
                        cost_reduction: None,
                    }]);
                    let before = self.rules_snapshot(None)?;
                    let effect = self.characteristics.add_effect(
                        entry.id(),
                        id,
                        parts,
                        crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                    )?;
                    self.emit_from(cause.clone(), &before, None, ctx.append, |old, new, _| {
                        let appearances = occurrence_flow::characteristic_appearance_changes(
                            old,
                            new,
                            effect.affected.iter().copied(),
                        )?;
                        Ok(vec![RulesOccurrence::ContinuousEffectCreated {
                            effect: effect.clone(),
                            appearances,
                        }])
                    })?;
                    mutated.push(id);
                    succeeded = true;
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::GrantSuspend) => {
                let evaluated = self.evaluated_characteristics()?;
                for id in selected {
                    if evaluated.get(id).is_some_and(|card| {
                        card.zone == ObjectZone::Exile
                            && !matches!(
                                card.printed_text.exile_action,
                                Some(
                                    crate::program::ExileAction::Suspend { .. }
                                        | crate::program::ExileAction::SuspendX { .. },
                                )
                            )
                    }) {
                        self.characteristics.granted_suspend.insert(id);
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::MarkForetold) => {
                for id in selected {
                    if let Some(card) = self.window.cards().get(id)
                        && card.zone() == ObjectZone::Exile
                    {
                        let owner = card.owner();
                        self.characteristics
                            .foretold
                            .insert(id, self.current_turn_number);
                        self.face_down_exile.insert(id, owner);
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::MarkPlotted) => {
                for id in selected {
                    if self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Exile)
                    {
                        self.plotted.insert(id, self.current_turn_number);
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::PutSticker {
                kind,
                optional: _,
                free,
                max_ticket_cost,
            }) => {
                // CR 123.1: Putting "a sticker" (`StickerKind::Any`) chooses a concrete sticker
                // kind (name, art, ability, or power/toughness) before placing it.
                let resolved_kind = if *kind == crate::toolbox::StickerKind::Any
                    && !selected.is_empty()
                {
                    if let Some(prev_kind) = self
                        .resolution_cursor()
                        .and_then(|c| c.pending_sticker_kind)
                    {
                        prev_kind
                    } else {
                        let chosen = self
                            .resolution_cursor_mut()
                            .and_then(|c| c.chosen_option_index.take());
                        let Some(idx) = chosen else {
                            if had_pending_reply && let Some(cur) = self.resolution_cursor_mut() {
                                cur.pending_prompt_reply =
                                    Some(PromptChoiceReply::Objects(selected));
                            }
                            return Ok(StepOutcome::Pending(self.option_frame(
                                entry.id(),
                                index,
                                controller,
                                vec![
                                    "Name sticker".to_owned(),
                                    "Art sticker".to_owned(),
                                    "Ability sticker".to_owned(),
                                    "Power/Toughness sticker".to_owned(),
                                ],
                            )?));
                        };
                        let resolved = match idx {
                            0 => crate::toolbox::StickerKind::Name,
                            1 => crate::toolbox::StickerKind::Art,
                            2 => crate::toolbox::StickerKind::Ability,
                            _ => crate::toolbox::StickerKind::PowerToughness,
                        };
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.pending_sticker_kind = Some(resolved);
                        }
                        resolved
                    }
                } else {
                    *kind
                };
                let kind_str = match resolved_kind {
                    crate::toolbox::StickerKind::Any => "any",
                    crate::toolbox::StickerKind::Name => "name",
                    crate::toolbox::StickerKind::Art => "art",
                    crate::toolbox::StickerKind::Ability => "ability",
                    crate::toolbox::StickerKind::PowerToughness => "power_toughness",
                };
                let max_cost: Option<RulesInteger> = match max_ticket_cost {
                    Some(expr) => Some(self.resolve_value_expr(controller, expr)?.max(0.into())),
                    None => None,
                };
                let ticket_kind = crate::effects::CounterKind::from_oracle_label("ticket");
                let before = self.rules_snapshot(None)?;
                let mut stickered_ids: Vec<ObjectId> = Vec::new();
                for &id in &selected {
                    if self.window.cards().get(id).is_some() {
                        let sheet_card = {
                            let deck = self.side_decks.get_mut_or_default(
                                Some(controller),
                                crate::toolbox::SideDeckKind::Sticker,
                            );
                            deck.active.or_else(|| deck.advance_top())
                        };
                        let available_tickets = ticket_kind.map_or_else(
                            || RulesInteger::from(0),
                            |tk| self.player_counters_of_kind(controller, tk),
                        );
                        let row_eligible = |cost: u8| -> bool {
                            let c = RulesInteger::from(i64::from(cost));
                            max_cost.as_ref().is_none_or(|cap| c <= *cap)
                                && (*free || c <= available_tickets)
                        };
                        let mut paid_ticket_cost: u8 = 0;
                        let mut chosen_ability_row_idx: Option<usize> = None;
                        let placed_ability_row = if resolved_kind
                            == crate::toolbox::StickerKind::Ability
                        {
                            let eligible_opt = sheet_card
                                .and_then(|cid| self.programs.get(&cid))
                                .and_then(|prog| prog.sticker_sheet.as_deref())
                                .map(|sheet| {
                                    let used = sheet_card.and_then(|cid| {
                                        self.characteristics
                                            .used_ability_sticker_rows
                                            .get(&(controller, cid))
                                    });
                                    sheet
                                        .ability_rows
                                        .iter()
                                        .enumerate()
                                        .filter(|(idx, r)| {
                                            !used.is_some_and(|u| u.contains(idx))
                                                && row_eligible(r.ticket_cost)
                                        })
                                        .map(|(idx, r)| (idx, r.clone()))
                                        .collect::<Vec<_>>()
                                });
                            if let Some(eligible) = eligible_opt {
                                if eligible.is_empty() {
                                    // CR 123.5b: No eligible unused ability sticker meets max_ticket_cost / {TK}.
                                    continue;
                                }
                                let chosen_pair = if eligible.len() == 1 {
                                    eligible.into_iter().next()
                                } else {
                                    let chosen = self
                                        .resolution_cursor_mut()
                                        .and_then(|c| c.chosen_option_index.take());
                                    let Some(opt_idx) = chosen else {
                                        if had_pending_reply
                                            && let Some(cur) = self.resolution_cursor_mut()
                                        {
                                            cur.pending_prompt_reply =
                                                Some(PromptChoiceReply::Objects(selected.clone()));
                                        }
                                        let labels: Vec<String> = eligible
                                            .iter()
                                            .map(|(row_idx, r)| {
                                                format!(
                                                    "Ability sticker #{} ({} TK)",
                                                    row_idx + 1,
                                                    r.ticket_cost
                                                )
                                            })
                                            .collect();
                                        return Ok(StepOutcome::Pending(self.option_frame(
                                            entry.id(),
                                            index,
                                            controller,
                                            labels,
                                        )?));
                                    };
                                    eligible.len().checked_sub(1).and_then(|last| {
                                        eligible.into_iter().nth(usize::from(opt_idx).min(last))
                                    })
                                };
                                let Some((row_idx, row)) = chosen_pair else {
                                    continue;
                                };
                                chosen_ability_row_idx = Some(row_idx);
                                paid_ticket_cost = row.ticket_cost;
                                Some(row)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let mut chosen_pt_row_idx: Option<usize> = None;
                        let placed_pt_row = if resolved_kind
                            == crate::toolbox::StickerKind::PowerToughness
                        {
                            let eligible_opt = sheet_card
                                .and_then(|cid| self.programs.get(&cid))
                                .and_then(|prog| prog.sticker_sheet.as_deref())
                                .map(|sheet| {
                                    let used = sheet_card.and_then(|cid| {
                                        self.characteristics
                                            .used_pt_sticker_rows
                                            .get(&(controller, cid))
                                    });
                                    sheet
                                        .pt_rows
                                        .iter()
                                        .enumerate()
                                        .filter(|(idx, r)| {
                                            !used.is_some_and(|u| u.contains(idx))
                                                && row_eligible(r.ticket_cost)
                                        })
                                        .map(|(idx, r)| (idx, r.clone()))
                                        .collect::<Vec<_>>()
                                });
                            if let Some(eligible) = eligible_opt {
                                if eligible.is_empty() {
                                    // CR 123.5c: No eligible unused P/T sticker meets max_ticket_cost / {TK}.
                                    continue;
                                }
                                let chosen_pair = if eligible.len() == 1 {
                                    eligible.into_iter().next()
                                } else {
                                    let chosen = self
                                        .resolution_cursor_mut()
                                        .and_then(|c| c.chosen_option_index.take());
                                    let Some(opt_idx) = chosen else {
                                        if had_pending_reply
                                            && let Some(cur) = self.resolution_cursor_mut()
                                        {
                                            cur.pending_prompt_reply =
                                                Some(PromptChoiceReply::Objects(selected.clone()));
                                        }
                                        let labels: Vec<String> = eligible
                                            .iter()
                                            .map(|(_, r)| {
                                                format!(
                                                    "{}/{} ({} TK)",
                                                    r.power, r.toughness, r.ticket_cost
                                                )
                                            })
                                            .collect();
                                        return Ok(StepOutcome::Pending(self.option_frame(
                                            entry.id(),
                                            index,
                                            controller,
                                            labels,
                                        )?));
                                    };
                                    eligible.len().checked_sub(1).and_then(|last| {
                                        eligible.into_iter().nth(usize::from(opt_idx).min(last))
                                    })
                                };
                                let Some((row_idx, pt)) = chosen_pair else {
                                    continue;
                                };
                                chosen_pt_row_idx = Some(row_idx);
                                paid_ticket_cost = pt.ticket_cost;
                                Some(pt)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if let Some(cid) = sheet_card {
                            if let Some(row_idx) = chosen_ability_row_idx {
                                self.characteristics
                                    .used_ability_sticker_rows
                                    .entry((controller, cid))
                                    .or_default()
                                    .insert(row_idx);
                            }
                            if let Some(row_idx) = chosen_pt_row_idx {
                                self.characteristics
                                    .used_pt_sticker_rows
                                    .entry((controller, cid))
                                    .or_default()
                                    .insert(row_idx);
                            }
                        }
                        if !*free
                            && paid_ticket_cost > 0
                            && let Some(tk) = ticket_kind
                        {
                            let cost_int = RulesInteger::from(i64::from(paid_ticket_cost));
                            if let Some(row) = self.characteristics.player_counters.get_mut(&tk)
                                && let Some(count) = row.get_mut(&controller)
                            {
                                *count = count.minus(&cost_int).max(0.into());
                            }
                        }
                        let mut name_sticker_word_idx: Option<usize> = None;
                        let name_from_prompt = if resolved_kind == crate::toolbox::StickerKind::Name
                            && sheet_card.is_none()
                        {
                            if let Some(raw_text) = pending_sticker_text.clone() {
                                if let Some((word_part, idx_part)) = raw_text.rsplit_once('@')
                                    && let Ok(parsed_idx) = idx_part.trim().parse::<usize>()
                                    && !word_part.trim().is_empty()
                                {
                                    name_sticker_word_idx = Some(parsed_idx);
                                    Some(word_part.trim().to_owned())
                                } else {
                                    Some(raw_text.trim().to_owned())
                                }
                            } else {
                                let frame = PromptChoiceFrame {
                                    revision: self.revision,
                                    entry: entry.id(),
                                    instruction: index,
                                    chooser: controller,
                                    category: crate::toolbox::ChoiceCategory::Generic,
                                    domain: ResolvedPromptDomain::Text {
                                        prompt: "Choose a name sticker".to_owned(),
                                    },
                                };
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.pending_sticker_targets = Some(selected.clone());
                                    cur.pending_prompt_frame = Some(frame.clone());
                                }
                                return Ok(StepOutcome::Pending(EffectDecision::PromptChoice(
                                    frame,
                                )));
                            }
                        } else {
                            None
                        };
                        let sticker_val = match resolved_kind {
                            crate::toolbox::StickerKind::PowerToughness => placed_pt_row
                                .as_ref()
                                .map(|pt| format!("{}/{}", pt.power, pt.toughness)),
                            crate::toolbox::StickerKind::Ability => {
                                placed_ability_row.as_ref().map(|row| format!("{row:?}"))
                            }
                            crate::toolbox::StickerKind::Name => name_from_prompt.or_else(|| {
                                sheet_card
                                    .and_then(|cid| self.programs.get(&cid))
                                    .and_then(|prog| prog.names.iter().next())
                                    .map(|name| name.as_str().to_owned())
                            }),
                            crate::toolbox::StickerKind::Any | crate::toolbox::StickerKind::Art => {
                                sheet_card
                                    .and_then(|cid| self.programs.get(&cid))
                                    .and_then(|prog| prog.names.iter().next())
                                    .map(|name| name.as_str().to_owned())
                            }
                        }
                        .map_or(
                            crate::toolbox::TagValue::Flag(true),
                            crate::toolbox::TagValue::Text,
                        );
                        if resolved_kind == crate::toolbox::StickerKind::Name
                            && let crate::toolbox::TagValue::Text(ref name) = sticker_val
                        {
                            self.characteristics
                                .name_stickers
                                .entry(id)
                                .or_default()
                                .push((name.clone(), name_sticker_word_idx));
                        }
                        if let Some(row) = placed_ability_row {
                            self.characteristics.record_ability_sticker(id, row)?;
                        }
                        if let Some(pt) = placed_pt_row {
                            self.characteristics.record_pt_sticker(id, pt)?;
                        }
                        self.object_tags.set(
                            id,
                            crate::toolbox::TagKey::Label(format!("sticker:{kind_str}")),
                            sticker_val,
                        );
                        self.object_tags.set(
                            id,
                            crate::toolbox::TagKey::Label("STICKERED".to_owned()),
                            crate::toolbox::TagValue::Flag(true),
                        );
                        stickered_ids.push(id);
                        mutated.push(id);
                        succeeded = true;
                    }
                }
                if !stickered_ids.is_empty() {
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| {
                            Ok(stickered_ids
                                .iter()
                                .map(|&object| RulesOccurrence::StickerPut {
                                    player: controller,
                                    object,
                                    kind: resolved_kind,
                                })
                                .collect())
                        },
                    )?;
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.pending_sticker_kind = None;
                }
            }
            ObjectMutation::Control(ControlOp::Gain {
                controller: new_ctrl,
                duration,
            }) => {
                if let Some(resolved_dur) = self.resolve_duration(entry, duration.clone())? {
                    let seats = self.eval_player_selector_at(
                        controller,
                        Some(entry),
                        new_ctrl,
                        self.resolution_cursor(),
                    )?;
                    let owner_partition_scan = seats.len() > 1
                        && matches!(
                            &spec.source,
                            crate::toolbox::ObjectQuery::ZoneScan {
                                zone: crate::toolbox::QueryZone::Battlefield,
                                ..
                            }
                        );
                    if owner_partition_scan {
                        // Multi-player control gain (e.g. Homeward Path: "Each player gains control
                        // of all creatures they own"): grant each resolved seat control of the
                        // objects in `selected` (or matching `spec.source`) that they own.
                        let mut any_mutated = Vec::new();
                        let mut pool = selected.clone();
                        if pool.is_empty()
                            && let crate::toolbox::ObjectQuery::ZoneScan {
                                zone: crate::toolbox::QueryZone::Battlefield,
                                filter,
                                ..
                            } = &spec.source
                        {
                            let mut owner_any = **filter;
                            owner_any.clear_owner_filters();
                            let scan = crate::toolbox::ObjectQuery::ZoneScan {
                                zone: crate::toolbox::QueryZone::Battlefield,
                                filter: Box::new(owner_any),
                                slice: crate::toolbox::QuerySlice::All,
                            };
                            pool = self.eval_object_query_at(
                                controller,
                                Some(entry),
                                &scan,
                                self.resolution_cursor(),
                            )?;
                        }
                        for seat in seats {
                            let affected: BTreeSet<ObjectId> = pool
                                .iter()
                                .copied()
                                .filter(|id| {
                                    self.window
                                        .cards()
                                        .get(*id)
                                        .is_some_and(|c| c.owner() == seat)
                                })
                                .collect();
                            if !affected.is_empty() {
                                self.modify_objects_for_duration(
                                    entry,
                                    index,
                                    affected.clone(),
                                    ResolvedParts(vec![ResolvedPart::Control(seat)]),
                                    resolved_dur.clone(),
                                    ctx.append,
                                )?;
                                any_mutated.extend(affected);
                            }
                        }
                        if !any_mutated.is_empty() {
                            mutated = any_mutated;
                            succeeded = true;
                        }
                    } else {
                        let seat = seats.into_iter().next().unwrap_or(controller);
                        let affected: BTreeSet<ObjectId> = selected.iter().copied().collect();
                        if !affected.is_empty() {
                            self.modify_objects_for_duration(
                                entry,
                                index,
                                affected,
                                ResolvedParts(vec![ResolvedPart::Control(seat)]),
                                resolved_dur,
                                ctx.append,
                            )?;
                            mutated = selected;
                            succeeded = true;
                        }
                    }
                }
            }
            ObjectMutation::TapState(TapStateOp::SkipNextUntap) => {
                if !selected.is_empty() {
                    self.skip_next_controller_untap
                        .extend(selected.iter().copied());
                    mutated = selected;
                    succeeded = true;
                }
            }
            ObjectMutation::Combat(ObjectCombatOp::ChangeAttackDefender(defender)) => {
                let res_cursor = self.resolution_cursor();
                let seats =
                    self.eval_player_selector_at(controller, Some(entry), defender, res_cursor)?;
                if let Some(&new_defender) = seats.first() {
                    for &id in &selected {
                        let attacker_ctrl =
                            self.window.cards().get(id).and_then(|c| c.controller());
                        if attacker_ctrl == Some(new_defender) {
                            continue;
                        }
                        let prev = self.combat.as_ref().and_then(|combat| {
                            combat.attacker(id).map(|m| {
                                m.defending_planeswalker()
                                    .map_or(TargetRef::Player(m.defender()), TargetRef::Object)
                            })
                        });
                        let Some(from) = prev else {
                            continue;
                        };
                        let to = TargetRef::Player(new_defender);
                        if from != to {
                            let before = self.rules_snapshot(None)?;
                            if let Some(combat) = self.combat.as_mut() {
                                combat.reselect_defender(id, new_defender, None)?;
                            }
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &before,
                                None,
                                ctx.append,
                                |_, _, _| {
                                    Ok(vec![RulesOccurrence::AttackDefenderChanged {
                                        attacker: id,
                                        from,
                                        to,
                                    }])
                                },
                            )?;
                        }
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::Combat(ObjectCombatOp::MustAttackTarget {
                defender_player,
                defender_object,
                attacker_controller,
                duration,
            }) => {
                let resolved_dur = match duration {
                    crate::characteristics::ResolvedDuration::UntilControllerNextTurn => {
                        Some(crate::characteristics::ResolvedDuration::UntilControllerNextTurn)
                    }
                    crate::characteristics::ResolvedDuration::NoStatedDuration => {
                        Some(crate::characteristics::ResolvedDuration::NoStatedDuration)
                    }
                    other => self.resolve_duration(entry, other.clone())?,
                };
                if let Some(resolved_dur) = resolved_dur {
                    let mut defenders: Vec<TargetRef> = Vec::new();
                    let res_cursor = self.resolution_cursor();
                    if let Some(dp) = defender_player {
                        for seat in
                            self.eval_player_selector_at(controller, Some(entry), dp, res_cursor)?
                        {
                            defenders.push(TargetRef::Player(seat));
                        }
                    }
                    if let Some(do_q) = defender_object {
                        for obj in
                            self.eval_object_query_at(controller, Some(entry), do_q, res_cursor)?
                        {
                            defenders.push(TargetRef::Object(obj));
                        }
                    }
                    let attacker_controllers: BTreeSet<SeatId> =
                        if let Some(ac) = attacker_controller {
                            self.eval_player_selector_at(controller, Some(entry), ac, res_cursor)?
                                .into_iter()
                                .collect()
                        } else {
                            BTreeSet::new()
                        };
                    let attackers: BTreeSet<ObjectId> = if attacker_controllers.is_empty() {
                        selected.iter().copied().collect()
                    } else {
                        BTreeSet::new()
                    };
                    for defender in defenders {
                        self.forced_attack_targets
                            .push(super::super::ForcedAttackTargetRule {
                                attackers: attackers.clone(),
                                attacker_controllers: attacker_controllers.clone(),
                                defender,
                                duration: resolved_dur.clone(),
                            });
                        succeeded = true;
                    }
                    if succeeded {
                        mutated = selected.clone();
                    }
                }
            }
            ObjectMutation::Combat(ObjectCombatOp::PutAttackingTarget {
                defender_player,
                defender_object,
            }) => {
                let res_cursor = self.resolution_cursor();
                let eval = self.evaluated_characteristics()?;
                let mut target_pair: Option<(SeatId, Option<ObjectId>)> = None;
                if let Some(do_q) = defender_object
                    && let Some(obj_id) = self
                        .eval_object_query_at(controller, Some(entry), do_q, res_cursor)?
                        .into_iter()
                        .next()
                    && let Some(obj) = self.window.cards().get(obj_id)
                    && obj.zone() == ObjectZone::Battlefield
                    && let Some(ctrl) = eval
                        .get(obj_id)
                        .and_then(|e| e.controller)
                        .or_else(|| obj.controller())
                {
                    target_pair = Some((ctrl, Some(obj_id)));
                }
                if target_pair.is_none()
                    && let Some(dp) = defender_player
                    && let Some(seat) = self
                        .eval_player_selector_at(controller, Some(entry), dp, res_cursor)?
                        .into_iter()
                        .next()
                {
                    target_pair = Some((seat, None));
                }
                if let Some((defender_seat, defender_walker)) = target_pair
                    && self.combat.is_some()
                {
                    let mut eligible: Vec<crate::combat::Combatant> = Vec::new();
                    for &id in &selected {
                        let Some(obj) = self.window.cards().get(id) else {
                            continue;
                        };
                        let current_ctrl = eval
                            .get(id)
                            .and_then(|e| e.controller)
                            .or_else(|| obj.controller());
                        if obj.zone() != ObjectZone::Battlefield
                            || current_ctrl == Some(defender_seat)
                        {
                            continue;
                        }
                        if eval.get(id).is_some_and(|e| e.is_creature())
                            && let Some(ctrl) = current_ctrl
                            && let Some(combatant) =
                                crate::combat::Combatant::from_object_with_controller(obj, ctrl)
                        {
                            eligible.push(combatant);
                        }
                    }
                    let walker_meta = if let Some(wid) = defender_walker {
                        let ev = self.evaluated_characteristics()?;
                        Some(self.attacked_permanent_meta(&ev, wid))
                    } else {
                        None
                    };
                    if let Some(combat) = &mut self.combat {
                        for combatant in eligible {
                            let id = combatant.object();
                            combat.enter_attacking_target(
                                combatant,
                                defender_seat,
                                defender_walker,
                            );
                            if let Some((perm_ctrl, is_battle)) = walker_meta {
                                combat.set_attacked_permanent_meta(id, perm_ctrl, is_battle);
                            }
                            mutated.push(id);
                            succeeded = true;
                        }
                    }
                }
            }
            ObjectMutation::Combat(ObjectCombatOp::RemoveFromCombat) => {
                if !selected.is_empty() {
                    let affected: BTreeSet<ObjectId> = selected.iter().copied().collect();
                    if let Some(combat) = &mut self.combat {
                        for &id in &affected {
                            if let Some(blocker) = combat.blocker(id) {
                                self.characteristics
                                    .last_removed_blocker_assignments
                                    .insert(id, blocker.attackers().clone());
                            }
                        }
                        combat.remove_from_combat(|id| affected.contains(&id));
                    }
                    mutated = selected;
                    succeeded = true;
                }
            }
            ObjectMutation::Combat(ObjectCombatOp::PutBlockingTarget(attacker_query)) => {
                let attackers = self.eval_object_query_at(
                    entry.controller(),
                    Some(entry),
                    attacker_query,
                    self.resolution_cursor(),
                )?;
                let mut mutated_set = BTreeSet::new();
                for &attacker_id in &attackers {
                    for &blocker_id in &selected {
                        self.put_blocking(blocker_id, attacker_id)?;
                        if mutated_set.insert(blocker_id) {
                            mutated.push(blocker_id);
                        }
                    }
                }
                succeeded = !mutated.is_empty();
            }
            ObjectMutation::Combat(ObjectCombatOp::ExchangeBlockerAssignments) => {
                if let [id_a, id_b] = selected.as_slice()
                    && id_a != id_b
                {
                    let prev_for = |id: ObjectId| -> BTreeSet<ObjectId> {
                        if let Some(blk) = self.combat.as_ref().and_then(|c| c.blocker(id)) {
                            blk.attackers().clone()
                        } else {
                            self.characteristics
                                .last_removed_blocker_assignments
                                .get(&id)
                                .cloned()
                                .unwrap_or_default()
                        }
                    };
                    let atk_a = prev_for(*id_a);
                    let atk_b = prev_for(*id_b);
                    if let Some(combat) = &mut self.combat {
                        combat.reconcile(|combatant, _| {
                            let obj = combatant.object();
                            obj != *id_a && obj != *id_b
                        });
                    }
                    for &atk in &atk_b {
                        self.put_blocking(*id_a, atk)?;
                    }
                    for &atk in &atk_a {
                        self.put_blocking(*id_b, atk)?;
                    }
                    if !atk_a.is_empty() || !atk_b.is_empty() {
                        mutated.push(*id_a);
                        mutated.push(*id_b);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::Combat(ObjectCombatOp::SwapBlockersBetweenAttackers { attackers }) => {
                let resolved_attackers = self.eval_object_query_at(
                    entry.controller(),
                    Some(entry),
                    attackers,
                    self.resolution_cursor(),
                )?;
                if let [atk_a, atk_b] = resolved_attackers.as_slice()
                    && atk_a != atk_b
                    && let Some(combat) = &mut self.combat
                {
                    let mut swaps: Vec<(ObjectId, ObjectId, ObjectId)> = Vec::new();
                    for &blk_id in &selected {
                        if let Some(blk) = combat.blocker(blk_id) {
                            let blocks_a = blk.attackers().contains(atk_a);
                            let blocks_b = blk.attackers().contains(atk_b);
                            if blocks_a ^ blocks_b {
                                let (from, to) = if blocks_a {
                                    (*atk_a, *atk_b)
                                } else {
                                    (*atk_b, *atk_a)
                                };
                                swaps.push((blk_id, from, to));
                            }
                        }
                    }
                    for (blk_id, from, to) in swaps {
                        if combat.swap_blocker_between_attackers(blk_id, from, to) {
                            self.characteristics.record_blocked_by_this_turn(blk_id, to);
                            mutated.push(blk_id);
                            succeeded = true;
                        }
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeSaddled) => {
                for &id in &selected {
                    if self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                    {
                        self.characteristics.saddled.insert(id);
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::ClearPrepared) => {
                for &id in &selected {
                    if self.characteristics.prepared.remove(&id) {
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::Harness) => {
                for &id in &selected {
                    if self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                        && self.characteristics.harnessed.insert(id)
                    {
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::Motivate) => {
                for &id in &selected {
                    if self
                        .window
                        .cards()
                        .get(id)
                        .is_some_and(|card| card.zone() == ObjectZone::Battlefield)
                        && self.characteristics.motivated.insert(id)
                    {
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::AdjustIntensity { op, amount }) => {
                let raw = self.resolve_value_expr(controller, amount)?;
                let delta = raw
                    .to_usize()
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(0);
                for &id in &selected {
                    let Some(obj) = self.window.cards().get(id) else {
                        continue;
                    };
                    let origin = obj.origin();
                    let starting = self
                        .copiable_program(id)
                        .map_or(0, |p| p.starting_intensity);
                    let current = self.characteristics.intensity_for(origin, id, starting);
                    let next = match op {
                        crate::toolbox::IntensityAdjustment::Increase => {
                            current.saturating_add(delta)
                        }
                        crate::toolbox::IntensityAdjustment::Decrease => {
                            current.saturating_sub(delta)
                        }
                        crate::toolbox::IntensityAdjustment::Set => delta,
                    };
                    match origin {
                        crate::object_identity::ObjectOrigin::Card(card_id) => {
                            self.characteristics.card_intensity.insert(*card_id, next);
                        }
                        crate::object_identity::ObjectOrigin::Token { .. }
                        | crate::object_identity::ObjectOrigin::PermanentSpellCopy { .. }
                        | crate::object_identity::ObjectOrigin::SpellCopy { .. } => {
                            self.characteristics.token_intensity.insert(id, next);
                        }
                    }
                    mutated.push(id);
                    succeeded = true;
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::ClearGoaded) => {
                for &id in &selected {
                    let removed = self.goaded.remove(&id).is_some()
                        | self.characteristics.goaded_objects.remove(&id);
                    if removed {
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::Abandon) => {
                for &id in &selected {
                    // CR 701.26: Only active ongoing schemes can be abandoned; abandoning puts
                    // the scheme face down on the bottom of its owner's scheme deck.
                    if let Some(ae) = self.archenemy.as_mut()
                        && ae.abandon_ongoing_scheme(id).is_ok()
                    {
                        self.characteristics.entry_player_choices.remove(&id);
                        if let Some(active) = &mut self.characteristics.active_ongoing_schemes {
                            active.remove(&id);
                        }
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::SetArtist {
                artist_binding,
                fixed_artist,
                until_end_of_turn,
            }) => {
                let artist_name = if let Some(fixed) = fixed_artist {
                    Some(fixed.clone())
                } else if let Some(slot) = artist_binding {
                    self.resolution_cursor().and_then(|c| {
                        c.env
                            .card_name(*slot)
                            .map(str::to_owned)
                            .or_else(|| c.env.text(*slot).map(str::to_owned))
                    })
                } else {
                    None
                };
                if let Some(artist) = artist_name {
                    let normalized = artist.trim().to_ascii_lowercase();
                    for id in selected {
                        if *until_end_of_turn {
                            self.characteristics
                                .eot_artist_overrides
                                .insert(id, normalized.clone());
                        } else {
                            self.characteristics
                                .permanent_artist_overrides
                                .insert(id, normalized.clone());
                        }
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeCopyOfNamedCard {
                card_name,
            }) => {
                mutated = self.apply_named_copy(
                    ctx,
                    entry,
                    index,
                    card_name,
                    selected,
                    &crate::program::CopyExceptions::default(),
                    crate::characteristics::ResolvedDuration::NoStatedDuration,
                )?;
                succeeded = !mutated.is_empty();
                for &id in &mutated {
                    self.characteristics
                        .named_card_copy_overrides
                        .insert(id, card_name.clone());
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeChosenCard {
                name_binding,
                until_end_of_turn,
            }) => {
                let card_name = self.resolution_cursor().and_then(|c| {
                    c.env
                        .card_name(*name_binding)
                        .or_else(|| c.env.text(*name_binding))
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                });
                if let Some(name) = card_name {
                    use crate::characteristics::ResolvedDuration;
                    let duration = if *until_end_of_turn {
                        ResolvedDuration::UntilEndOfTurn
                    } else {
                        ResolvedDuration::NoStatedDuration
                    };
                    mutated = self.apply_named_copy(
                        ctx,
                        entry,
                        index,
                        &name,
                        selected,
                        &crate::program::CopyExceptions::default(),
                        duration,
                    )?;
                    succeeded = !mutated.is_empty();
                    for &id in &mutated {
                        if *until_end_of_turn {
                            self.characteristics
                                .eot_named_card_copy_overrides
                                .insert(id, name.clone());
                        } else {
                            self.characteristics
                                .named_card_copy_overrides
                                .insert(id, name.clone());
                        }
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::SetExpansionSymbol {
                symbol_binding,
                until_end_of_turn,
            }) => {
                let symbol = self.resolution_cursor().and_then(|c| {
                    c.env
                        .text(*symbol_binding)
                        .or_else(|| c.env.card_name(*symbol_binding))
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                });
                if let Some(sym) = symbol {
                    for id in selected {
                        if *until_end_of_turn {
                            self.characteristics
                                .eot_expansion_symbol_overrides
                                .insert(id, sym.clone());
                        } else {
                            self.characteristics
                                .permanent_expansion_symbol_overrides
                                .insert(id, sym.clone());
                        }
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeCommander { player }) => {
                let seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    player,
                    self.resolution_cursor(),
                )?;
                for id in selected {
                    if let Some(card_id) = self.window.cards().get(id).and_then(|o| o.card_id()) {
                        for &seat in &seats {
                            let to_remove: Vec<_> = self
                                .characteristics
                                .commander_cards
                                .iter()
                                .copied()
                                .filter(|cid| {
                                    self.window
                                        .cards()
                                        .iter()
                                        .any(|o| o.card_id() == Some(*cid) && o.owner() == seat)
                                })
                                .collect();
                            for old in to_remove {
                                self.characteristics.commander_cards.remove(&old);
                                self.commanders.remove(&old);
                            }
                        }
                        self.characteristics.commander_cards.insert(card_id);
                        self.commanders
                            .insert(card_id, crate::effects::CommanderRecord::default());
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::JumpInALog) => {
                if !selected.is_empty() {
                    let group: BTreeSet<ObjectId> = selected.iter().copied().collect();
                    self.characteristics.eot_log_groups.push(group);
                    mutated.extend(selected);
                    succeeded = true;
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::AlsoAttackSameTargetAs {
                reference,
            }) => {
                let ref_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    reference,
                    self.resolution_cursor(),
                )?;
                let target_pair = ref_ids.into_iter().find_map(|ref_id| {
                    self.combat
                        .as_ref()
                        .and_then(|c| c.attacker(ref_id))
                        .map(|a| (a.defender(), a.defending_planeswalker()))
                });
                if let Some((defender_seat, defender_walker)) = target_pair
                    && self.combat.is_some()
                {
                    let eval = self.evaluated_characteristics()?;
                    let mut eligible: Vec<crate::combat::Combatant> = Vec::new();
                    for &id in &selected {
                        if let Some(obj) = self.window.cards().get(id)
                            && obj.zone() == ObjectZone::Battlefield
                            && let Some(ctrl) = eval
                                .get(id)
                                .and_then(|e| e.controller)
                                .or_else(|| obj.controller())
                            && let Some(combatant) =
                                crate::combat::Combatant::from_object_with_controller(obj, ctrl)
                        {
                            eligible.push(combatant);
                        }
                    }
                    let walker_meta = if let Some(wid) = defender_walker {
                        let ev = self.evaluated_characteristics()?;
                        Some(self.attacked_permanent_meta(&ev, wid))
                    } else {
                        None
                    };
                    if let Some(combat) = &mut self.combat {
                        for combatant in eligible {
                            let id = combatant.object();
                            combat.enter_attacking_target(
                                combatant,
                                defender_seat,
                                defender_walker,
                            );
                            if let Some((perm_ctrl, is_battle)) = walker_meta {
                                combat.set_attacked_permanent_meta(id, perm_ctrl, is_battle);
                            }
                            mutated.push(id);
                            succeeded = true;
                        }
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::HostAtRealm) => {
                if let Some(realm_id) = match entry.kind() {
                    StackKind::ActivatedAbility { source, .. }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                } {
                    for id in selected {
                        self.characteristics.hosted_at_realm.insert(id, realm_id);
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::CombineIntoOne) => {
                if let Some((&primary, rest)) = selected.split_first() {
                    let evaluated = self.evaluated_characteristics()?;
                    self.characteristics.combined_permanents.insert(primary);
                    let mut parts = Vec::new();
                    let mut extra_power = RulesInteger::from(0);
                    let mut extra_toughness = RulesInteger::from(0);
                    let mut extra_keywords = BTreeSet::new();
                    let mut to_exile = Vec::new();
                    for &secondary in rest {
                        if let Some(sec_obj) = evaluated.get(secondary) {
                            if let Some(pt) = &sec_obj.power_toughness {
                                extra_power = extra_power.plus(&pt.derived.power);
                                extra_toughness = extra_toughness.plus(&pt.derived.toughness);
                            }
                            extra_keywords.extend(sec_obj.keywords.iter().copied());
                        }
                        if self.window.cards().get(secondary).is_some() {
                            to_exile.push((secondary, ObjectDestination::Exile));
                        }
                    }
                    if !to_exile.is_empty()
                        && let Ok(movements) = self.move_zone_op_batch(&to_exile)
                    {
                        for m in movements {
                            self.characteristics
                                .linked_exiles
                                .entry(primary)
                                .or_default()
                                .push(m.after.id());
                        }
                    }
                    if extra_power != RulesInteger::from(0)
                        || extra_toughness != RulesInteger::from(0)
                    {
                        parts.push(crate::characteristics::ResolvedPart::ModifyPT(
                            crate::characteristics::PowerToughness {
                                power: extra_power,
                                toughness: extra_toughness,
                            },
                        ));
                    }
                    if !extra_keywords.is_empty() {
                        parts.push(crate::characteristics::ResolvedPart::Abilities(
                            crate::characteristics::AbilityChange::grant_keywords(extra_keywords),
                        ));
                    }
                    if !parts.is_empty() {
                        let _ = self.characteristics.add_effect_for_objects(
                            entry.id(),
                            BTreeSet::from([primary]),
                            crate::characteristics::ResolvedParts(parts),
                            crate::characteristics::ResolvedDuration::NoStatedDuration,
                        );
                    }
                    mutated.push(primary);
                    succeeded = true;
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::GrantKeywordFromTextBinding(slot)) => {
                let chosen_text = self
                    .resolution_cursor()
                    .and_then(|c| c.env.get(*slot))
                    .and_then(|v| match v {
                        crate::toolbox::ExecValue::Text(s) => Some(s.clone()),
                        _ => None,
                    });
                if let Some(kw_text) = chosen_text
                    && !kw_text.trim().is_empty()
                {
                    let lower = kw_text.trim().to_ascii_lowercase();
                    let kw = match lower.as_str() {
                        "flying" => Some(crate::characteristics::KeywordAbility::Flying),
                        "first strike" => Some(crate::characteristics::KeywordAbility::FirstStrike),
                        "double strike" => {
                            Some(crate::characteristics::KeywordAbility::DoubleStrike)
                        }
                        "deathtouch" => Some(crate::characteristics::KeywordAbility::Deathtouch),
                        "haste" => Some(crate::characteristics::KeywordAbility::Haste),
                        "hexproof" => Some(crate::characteristics::KeywordAbility::Hexproof),
                        "indestructible" => {
                            Some(crate::characteristics::KeywordAbility::Indestructible)
                        }
                        "lifelink" => Some(crate::characteristics::KeywordAbility::Lifelink),
                        "menace" => Some(crate::characteristics::KeywordAbility::Menace),
                        "reach" => Some(crate::characteristics::KeywordAbility::Reach),
                        "shroud" => Some(crate::characteristics::KeywordAbility::Shroud),
                        "trample" => Some(crate::characteristics::KeywordAbility::Trample),
                        "vigilance" => Some(crate::characteristics::KeywordAbility::Vigilance),
                        "defender" => Some(crate::characteristics::KeywordAbility::Defender),
                        "flash" => Some(crate::characteristics::KeywordAbility::Flash),
                        _ => None,
                    };
                    for id in selected {
                        if let Some(k) = kw {
                            let _ = self.characteristics.add_effect_for_objects(
                                entry.id(),
                                BTreeSet::from([id]),
                                crate::characteristics::ResolvedParts(vec![
                                    crate::characteristics::ResolvedPart::Abilities(
                                        crate::characteristics::AbilityChange::grant_keywords([k]),
                                    ),
                                ]),
                                crate::characteristics::ResolvedDuration::NoStatedDuration,
                            );
                        }
                        self.object_tags.set(
                            id,
                            crate::toolbox::TagKey::Label(format!("granted_keyword:{lower}")),
                            crate::toolbox::TagValue::Flag(true),
                        );
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::AdvanceFourFacedStage) => {
                for id in selected {
                    let cur_stage = self
                        .characteristics
                        .four_faced_stage
                        .get(&id)
                        .copied()
                        .unwrap_or(1);
                    let next_stage = if cur_stage >= 4 { 1 } else { cur_stage + 1 };
                    self.characteristics.four_faced_stage.insert(id, next_stage);
                    mutated.push(id);
                    succeeded = true;
                }
            }
            ObjectMutation::StateMarker(ObjectStateMarkerOp::EquipmentSwap) => {
                if let Some(source_id) = match entry.kind() {
                    StackKind::ActivatedAbility { source, .. }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                } {
                    let host_target = self.attached_to(source_id);
                    let equip_in_hand = self
                        .window
                        .cards()
                        .iter()
                        .filter(|c| c.zone() == ObjectZone::Hand(controller))
                        .map(|c| c.id())
                        .find(|&cid| {
                            self.copiable_program(cid).is_some_and(|p| {
                                p.artifact_subtypes
                                    .contains(&crate::program::ArtifactSubtype::Equipment)
                            })
                        });
                    if let Some(new_equip) = equip_in_hand {
                        let new_equip_card_id =
                            self.window.cards().get(new_equip).and_then(|c| c.card_id());
                        self.move_objects_to_subject_destination_ids(
                            entry,
                            index,
                            controller,
                            &[source_id],
                            crate::program::SubjectDestination::Hand,
                            ctx.append,
                        )?;
                        self.move_objects_to_subject_destination_ids(
                            entry,
                            index,
                            controller,
                            &[new_equip],
                            crate::program::SubjectDestination::Battlefield {
                                tapped: false,
                                attacking: false,
                                transformed: false,
                                under_owner_control: false,
                                with_counter: None,
                                attach_to_self: false,
                            },
                            ctx.append,
                        )?;
                        if let Some(host) = host_target
                            && let Some(cid) = new_equip_card_id
                        {
                            let new_id = self
                                .window
                                .cards()
                                .iter()
                                .find(|c| {
                                    c.zone() == ObjectZone::Battlefield && c.card_id() == Some(cid)
                                })
                                .map(|c| c.id());
                            if let Some(new_id) = new_id {
                                let _ = self.attach_if_legal(entry.id(), new_id, host)?;
                            }
                        }
                        mutated.push(source_id);
                        succeeded = true;
                    }
                }
            }
            ObjectMutation::Counters(CounterOp::MarkBingoManaValue { value }) => {
                if let Some(mv) = self
                    .resolve_value_expr_at(controller, value, self.resolution_cursor())?
                    .to_usize()
                    && (1..=9).contains(&mv)
                {
                    for &id in &selected {
                        self.mark_bingo_mana_value(id, mv as u8);
                        mutated.push(id);
                    }
                    succeeded = !mutated.is_empty();
                }
            }
            ObjectMutation::StateMarker(
                op @ (ObjectStateMarkerOp::ExileHaunting { .. }
                | ObjectStateMarkerOp::StoreDieResult { .. }
                | ObjectStateMarkerOp::StoreChosenDieResults { .. }
                | ObjectStateMarkerOp::SwitchHandWithBattlefield { .. }
                | ObjectStateMarkerOp::RecordNotedWord { .. }
                | ObjectStateMarkerOp::EvaluateNotedWordGuess { .. }
                | ObjectStateMarkerOp::AssignBattlefieldSide { .. }
                | ObjectStateMarkerOp::CompleteChecklistObjective { .. }
                | ObjectStateMarkerOp::CheckOffCompletedObjective
                | ObjectStateMarkerOp::RemoveFromMatch
                | ObjectStateMarkerOp::CombineWithHostQuery { .. }
                | ObjectStateMarkerOp::DeleteFirstLetterOfName
                | ObjectStateMarkerOp::EnterSimultaneousZones { .. }
                | ObjectStateMarkerOp::RecordTextNumberAdjustment { .. }),
            ) => {
                succeeded = self.execute_mutate_object_wave5_r3(
                    ctx,
                    entry,
                    index,
                    controller,
                    selected,
                    op,
                    &mut mutated,
                )?;
            }
            ObjectMutation::StateMarker(
                op @ (ObjectStateMarkerOp::ChooseRandomDigits { .. }
                | ObjectStateMarkerOp::CrossOutMatchingDigit
                | ObjectStateMarkerOp::CombineWithHost { .. }
                | ObjectStateMarkerOp::ExchangeFromHandWithPermanentOrSpell { .. }
                | ObjectStateMarkerOp::RetargetPriorExchangeTargetToSelf
                | ObjectStateMarkerOp::StealTextBox { .. }
                | ObjectStateMarkerOp::SuspendTurnDurationEffectWhileTapped
                | ObjectStateMarkerOp::CombineIntoModalDoubleFacedCard { .. }
                | ObjectStateMarkerOp::ValidateSpelledWordFromInitials { .. }),
            ) => {
                succeeded = self.execute_mutate_object_wave5_r4_a(
                    ctx,
                    entry,
                    index,
                    controller,
                    &selected,
                    op,
                    &mut mutated,
                )?;
            }
            ObjectMutation::StateMarker(
                op @ (ObjectStateMarkerOp::ConvertLastMovedCounter { .. }
                | ObjectStateMarkerOp::CoverChecklistTypeFromTrigger
                | ObjectStateMarkerOp::CombineAugmentOntoHost { .. }
                | ObjectStateMarkerOp::TriggerChosenAbility { .. }
                | ObjectStateMarkerOp::SetBackFaceFromExiled { .. }),
            ) => {
                succeeded = self.execute_mutate_object_wave5_r4_b(
                    ctx,
                    entry,
                    index,
                    controller,
                    selected,
                    op,
                    &mut mutated,
                )?;
            }
            ObjectMutation::StateMarker(
                ObjectStateMarkerOp::SolveCase
                | ObjectStateMarkerOp::SetPrepared
                | ObjectStateMarkerOp::BecomeMonstrous { .. }
                | ObjectStateMarkerOp::UnlockDoor { .. }
                | ObjectStateMarkerOp::AdvanceClassLevel(_),
            )
            | ObjectMutation::Earthbend { .. }
            | ObjectMutation::Counters(CounterOp::Distribute { .. })
            | ObjectMutation::Combat(
                ObjectCombatOp::Enlist
                | ObjectCombatOp::ReselectAttackDefender
                | ObjectCombatOp::SoulbondPair { .. },
            )
            | ObjectMutation::Attach(AttachOp::ToObject {
                ability: Some(_), ..
            })
            | ObjectMutation::Explore => unreachable!("handled before candidate selection"),
            _ => return Err(EffectError::InconsistentProgram),
        }

        let mut mutated_snaps: Vec<crate::toolbox::ObjectSnapshot> =
            Vec::with_capacity(mutated.len());
        let mut mutated_lki: Vec<crate::characteristics::ObjectCharacteristics> =
            Vec::with_capacity(mutated.len());
        let post_eval = if mutated
            .iter()
            .any(|id| !pre_snaps_by_id.contains_key(id) || !pre_lki_by_id.contains_key(id))
        {
            Some(self.evaluated_characteristics()?)
        } else {
            None
        };
        for &id in &mutated {
            if let Some(snap) = pre_snaps_by_id.get(&id).cloned().or_else(|| {
                post_eval
                    .as_ref()
                    .and_then(|eval| self.capture_object_snapshot(id, eval))
            }) {
                mutated_snaps.push(snap);
            }
            if let Some(chars) = pre_lki_by_id
                .get(&id)
                .cloned()
                .or_else(|| post_eval.as_ref().and_then(|eval| eval.get(id).cloned()))
            {
                mutated_lki.push(chars);
            }
        }

        if let Some(cur) = self.resolution_cursor_mut() {
            if let Some(bind) = spec.bind_mutated {
                cur.env.bind(bind, ExecValue::Objects(mutated.clone()));
                cur.env.bind_snapshots(bind, mutated_snaps.clone());
            }
            if let Some(bind) = spec.bind_succeeded {
                cur.env.bind(bind, ExecValue::Bool(succeeded));
            }
            if !matches!(
                spec.op,
                ObjectMutation::Counters(
                    CounterOp::Remove { .. } | CounterOp::Clear { .. } | CounterOp::Move { .. }
                )
            ) {
                cur.results.last_action_succeeded = succeeded;
                cur.results.last_action_count = Some(RulesInteger::from_usize(
                    action_count_override.unwrap_or(mutated.len()),
                ));
            }
            cur.results.last_action_lki = mutated_lki;
            cur.results.last_action_snapshots = mutated_snaps;
            cur.results.last_moved_objects = mutated;
        }

        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn execute_mutate_object_wave5_r3(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        controller: SeatId,
        selected: Vec<ObjectId>,
        op: &ObjectStateMarkerOp,
        mutated: &mut Vec<ObjectId>,
    ) -> Result<bool, EffectError> {
        let mut succeeded = false;
        match op {
            ObjectStateMarkerOp::ExileHaunting { target } => {
                let target_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    target,
                    self.resolution_cursor(),
                )?;
                if let Some(&haunted_id) = target_ids.first() {
                    let to_move: Vec<(ObjectId, ObjectDestination)> = selected
                        .iter()
                        .copied()
                        .filter(|id| self.window.cards().get(*id).is_some())
                        .map(|id| (id, ObjectDestination::Exile))
                        .collect();
                    if !to_move.is_empty() {
                        let before = self.rules_snapshot(None)?;
                        let movements = self.move_zone_op_batch(&to_move)?;
                        self.emit_zone_op_moves(
                            entry,
                            index,
                            &before,
                            &movements,
                            crate::occurrence::ZoneReason::ExiledByEffect,
                            ctx.append,
                        )?;
                        for m in movements {
                            self.characteristics
                                .haunting_target
                                .insert(m.after.id(), haunted_id);
                            mutated.push(m.after.id());
                        }
                        succeeded = !mutated.is_empty();
                    }
                }
            }
            ObjectStateMarkerOp::StoreDieResult {
                clear_first,
                install_latest,
            } => {
                let latest = self.resolution_cursor().and_then(|c| {
                    c.results.last_die_roll_history.last().copied().or_else(|| {
                        c.results
                            .last_die_rolls
                            .last()
                            .copied()
                            .map(|v| (6u16, v))
                            .or_else(|| {
                                c.results
                                    .last_die_roll
                                    .as_ref()
                                    .and_then(|v| v.to_usize())
                                    .and_then(|n| u16::try_from(n).ok())
                                    .map(|v| (6u16, v))
                            })
                    })
                });
                for id in selected {
                    if *clear_first {
                        self.characteristics.clear_stored_die_results(id);
                    }
                    if *install_latest && let Some((sides, val)) = latest {
                        self.characteristics.store_die_results(id, sides, &[val]);
                    }
                    mutated.push(id);
                }
                succeeded = !mutated.is_empty();
            }
            ObjectStateMarkerOp::StoreChosenDieResults {
                count,
                choice_binding,
            } => {
                let rolls: Vec<(u16, u16)> = self
                    .resolution_cursor()
                    .map(|c| {
                        if !c.results.last_die_roll_history.is_empty() {
                            c.results.last_die_roll_history.clone()
                        } else {
                            c.results
                                .last_die_rolls
                                .iter()
                                .map(|&v| (6u16, v))
                                .collect()
                        }
                    })
                    .unwrap_or_default();
                let choice_text = choice_binding
                    .and_then(|slot| self.resolution_cursor().and_then(|c| c.env.text(slot)))
                    .map(str::to_owned);
                let chosen =
                    select_chosen_die_results(&rolls, usize::from(*count), choice_text.as_deref());
                for id in selected {
                    self.characteristics.clear_stored_die_results(id);
                    for &(sides, val) in &chosen {
                        self.characteristics.store_die_results(id, sides, &[val]);
                    }
                    mutated.push(id);
                }
                succeeded = !mutated.is_empty();
            }
            ObjectStateMarkerOp::SwitchHandWithBattlefield { battlefield_object } => {
                let bf_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    battlefield_object,
                    self.resolution_cursor(),
                )?;
                if let (Some(&hand_id), Some(&bf_id)) = (selected.first(), bf_ids.first())
                    && let Some(bf_card) = self.window.cards().get(bf_id).cloned()
                {
                    let bf_ctrl = bf_card.controller().unwrap_or(controller);
                    let was_tapped = bf_card.tapped() == Some(true);
                    let kinds: Vec<CounterKind> = self
                        .characteristics
                        .present_permanent_counter_kinds(bf_id)
                        .into_iter()
                        .collect();
                    let mut saved_counters = std::collections::BTreeMap::new();
                    for k in kinds {
                        let removed = self.remove_counters_from_objects(
                            entry,
                            index,
                            &[bf_id],
                            Some(k),
                            None,
                            ctx.append,
                        )?;
                        if removed.is_positive() {
                            saved_counters.insert(k, removed);
                        }
                    }
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&[
                        (bf_id, ObjectDestination::Hand),
                        (
                            hand_id,
                            ObjectDestination::Battlefield {
                                controller: bf_ctrl,
                            },
                        ),
                    ])?;
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        crate::occurrence::ZoneReason::HandToBattlefield,
                        ctx.append,
                    )?;
                    if let Some(new_bf) = movements.iter().find(|m| m.before.id() == hand_id) {
                        let new_id = new_bf.after.id();
                        if was_tapped
                            && let Ok((window, _)) =
                                self.window.tap_for_effect(entry.id(), &[new_id])
                        {
                            self.window = window;
                        }
                        if !saved_counters.is_empty() {
                            self.place_moved_counters(
                                entry.id(),
                                index,
                                new_id,
                                &saved_counters,
                                ctx.append,
                            )?;
                        }
                        mutated.push(new_id);
                    }
                    succeeded = !mutated.is_empty();
                }
            }
            ObjectStateMarkerOp::RecordNotedWord { text_binding } => {
                let noted = self
                    .resolution_cursor()
                    .and_then(|c| c.env.text(*text_binding))
                    .map(|s| s.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                if !noted.is_empty() {
                    for id in selected {
                        self.characteristics
                            .ext
                            .noted_words
                            .insert(id, (noted.clone(), BTreeSet::new()));
                        mutated.push(id);
                    }
                    succeeded = !mutated.is_empty();
                }
            }
            ObjectStateMarkerOp::EvaluateNotedWordGuess {
                guess_binding,
                guesser,
                result_binding,
            } => {
                let guess = self
                    .resolution_cursor()
                    .and_then(|c| c.env.text(*guess_binding))
                    .map(|s| s.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                let guesser_seat = self
                    .eval_player_selector_at(
                        controller,
                        Some(entry),
                        guesser,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                    .unwrap_or(controller);
                let mut any_correct = false;
                let mut solved_ids = Vec::new();
                for id in selected {
                    if let Some((word, guessed_letters)) =
                        self.characteristics.ext.noted_words.get_mut(&id)
                    {
                        let chars: Vec<char> = guess.chars().collect();
                        let (correct, solved) = if chars.len() == 1 && chars[0].is_alphabetic() {
                            let ch = chars[0];
                            let is_new = guessed_letters.insert(ch);
                            let in_word = is_new && word.chars().any(|w| w == ch);
                            let all_guessed = word
                                .chars()
                                .filter(|w| w.is_alphabetic())
                                .all(|w| guessed_letters.contains(&w));
                            (in_word, in_word && all_guessed)
                        } else if !guess.is_empty() {
                            let matched = guess == *word;
                            (matched, matched)
                        } else {
                            (false, false)
                        };
                        if correct {
                            any_correct = true;
                        }
                        if solved {
                            solved_ids.push(id);
                        }
                        mutated.push(id);
                    }
                }
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.env.bind(
                        *result_binding,
                        crate::toolbox::ExecValue::Bool(any_correct),
                    );
                }
                if !solved_ids.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let occs: Vec<RulesOccurrence> = solved_ids
                        .iter()
                        .map(|&src| RulesOccurrence::NotedWordGuessed {
                            source: src,
                            player: guesser_seat,
                        })
                        .collect();
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| Ok(occs.clone()),
                    )?;
                }
                succeeded = !mutated.is_empty();
            }
            ObjectStateMarkerOp::AssignBattlefieldSide { side_binding } => {
                let source_id = match entry.kind() {
                    StackKind::ActivatedAbility { source, .. }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    StackKind::CardSpell(id) => Some(*id),
                    _ => None,
                };
                if let Some(source_id) = source_id {
                    let is_right = self
                        .resolution_cursor()
                        .and_then(|c| c.env.option_index(*side_binding))
                        .is_some_and(|opt| opt == 1);
                    for id in selected {
                        self.characteristics
                            .volcano_side_by_source
                            .insert((source_id, id), is_right);
                        mutated.push(id);
                    }
                    succeeded = !mutated.is_empty();
                }
            }
            ObjectStateMarkerOp::CompleteChecklistObjective { objective_index } => {
                let mut newly_completed = Vec::new();
                for id in selected {
                    let set = self
                        .characteristics
                        .ext
                        .completed_checklist_objectives
                        .entry(id)
                        .or_default();
                    if set.insert(*objective_index) {
                        newly_completed.push(id);
                    }
                    mutated.push(id);
                }
                if !newly_completed.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let occs: Vec<RulesOccurrence> = newly_completed
                        .iter()
                        .map(|&src| RulesOccurrence::ChecklistObjectiveCompleted {
                            source: src,
                            player: controller,
                            objective_index: *objective_index,
                        })
                        .collect();
                    self.emit_from(
                        EventCause::Instruction {
                            entry: entry.id(),
                            instruction: index,
                        },
                        &before,
                        None,
                        ctx.append,
                        |_, _, _| Ok(occs.clone()),
                    )?;
                }
                succeeded = !newly_completed.is_empty();
            }
            ObjectStateMarkerOp::CheckOffCompletedObjective => {
                for id in selected {
                    let count = self
                        .characteristics
                        .ext
                        .completed_checklist_objectives
                        .get(&id)
                        .map_or(0, BTreeSet::len);
                    self.state_tracks.set(
                        crate::toolbox::StateTrackKey::Object(
                            id,
                            "v2:checklist_checked_count".to_owned(),
                        ),
                        crate::toolbox::StateTrackValue::Int(RulesInteger::from_usize(count)),
                    );
                    mutated.push(id);
                }
                succeeded = !mutated.is_empty();
            }
            ObjectStateMarkerOp::RemoveFromMatch => {
                let mut to_exile = Vec::new();
                for id in selected {
                    if let Some(obj) = self.window.cards().get(id) {
                        if let Some(cid) = obj.card_id() {
                            self.characteristics.ext.removed_from_match.insert(cid);
                        }
                        to_exile.push((id, ObjectDestination::Exile));
                    }
                }
                if !to_exile.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&to_exile)?;
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        crate::occurrence::ZoneReason::ExiledByEffect,
                        ctx.append,
                    )?;
                    for m in movements {
                        mutated.push(m.after.id());
                    }
                    succeeded = !mutated.is_empty();
                }
            }
            ObjectStateMarkerOp::CombineWithHostQuery { augment_query } => {
                let augment_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    augment_query,
                    self.resolution_cursor(),
                )?;
                if let Some(&host_id) = selected.first()
                    && !augment_ids.is_empty()
                {
                    let evaluated = self.evaluated_characteristics()?;
                    self.characteristics.combined_permanents.insert(host_id);
                    let mut parts = Vec::new();
                    let mut extra_power = RulesInteger::from(0);
                    let mut extra_toughness = RulesInteger::from(0);
                    let mut extra_keywords = BTreeSet::new();
                    let mut extra_subtypes = BTreeSet::new();
                    let mut extra_activated = Vec::new();
                    let mut extra_triggered = Vec::new();
                    let mut to_exile = Vec::new();
                    for &aug_id in &augment_ids {
                        if let Some(aug_obj) = evaluated.get(aug_id) {
                            if let Some(pt) = &aug_obj.power_toughness {
                                extra_power = extra_power.plus(&pt.derived.power);
                                extra_toughness = extra_toughness.plus(&pt.derived.toughness);
                            }
                            extra_keywords.extend(aug_obj.keywords.iter().copied());
                            extra_subtypes
                                .extend(aug_obj.current_creature_subtypes.iter().copied());
                        }
                        if let Some(prog) = self.copiable_program(aug_id) {
                            if evaluated.get(aug_id).is_none() {
                                if let Some(pt) =
                                    prog.permanent().and_then(|p| p.printed_pt.as_ref())
                                {
                                    if let crate::characteristics::PrintedStat::Number(p) =
                                        &pt.power
                                    {
                                        extra_power = extra_power.plus(p);
                                    }
                                    if let crate::characteristics::PrintedStat::Number(t) =
                                        &pt.toughness
                                    {
                                        extra_toughness = extra_toughness.plus(t);
                                    }
                                }
                                extra_keywords.extend(prog.printed_keywords.iter().copied());
                                extra_subtypes.extend(prog.creature_subtypes.iter().copied());
                            }
                            for mut ab in prog.activated.clone() {
                                ab.id = crate::activated::ActivatedAbilityId(0);
                                extra_activated.push(ab);
                            }
                            extra_triggered.extend(prog.triggered.iter().cloned());
                        }
                        if self.window.cards().get(aug_id).is_some() {
                            to_exile.push((aug_id, ObjectDestination::Exile));
                        }
                    }
                    if !to_exile.is_empty()
                        && let Ok(movements) = self.move_zone_op_batch(&to_exile)
                    {
                        for m in movements {
                            self.characteristics
                                .linked_exiles
                                .entry(host_id)
                                .or_default()
                                .push(m.after.id());
                        }
                    }
                    if extra_power != RulesInteger::from(0)
                        || extra_toughness != RulesInteger::from(0)
                    {
                        parts.push(crate::characteristics::ResolvedPart::ModifyPT(
                            crate::characteristics::PowerToughness {
                                power: extra_power,
                                toughness: extra_toughness,
                            },
                        ));
                    }
                    if !extra_keywords.is_empty() {
                        parts.push(crate::characteristics::ResolvedPart::Abilities(
                            crate::characteristics::AbilityChange::grant_keywords(extra_keywords),
                        ));
                    }
                    if !extra_subtypes.is_empty() {
                        parts.push(crate::characteristics::ResolvedPart::Type(
                            crate::characteristics::TypeChange {
                                land_subtypes: crate::characteristics::SubtypeOperation::Keep,
                                supertypes: crate::characteristics::TypeOperation::Keep,
                                types: crate::characteristics::TypeOperation::Keep,
                                subtypes: crate::characteristics::SubtypeOperation::Add(
                                    extra_subtypes,
                                ),
                            },
                        ));
                    }
                    for ab in extra_activated {
                        parts.push(crate::characteristics::ResolvedPart::GrantActivated(
                            Box::new(ab),
                        ));
                    }
                    for trig in extra_triggered {
                        parts.push(crate::characteristics::ResolvedPart::GrantTrigger(
                            Box::new(trig),
                        ));
                    }
                    if !parts.is_empty() {
                        let _ = self.characteristics.add_effect_for_objects(
                            entry.id(),
                            BTreeSet::from([host_id]),
                            crate::characteristics::ResolvedParts(parts),
                            crate::characteristics::ResolvedDuration::NoStatedDuration,
                        );
                    }
                    mutated.push(host_id);
                    succeeded = true;
                }
            }
            ObjectStateMarkerOp::DeleteFirstLetterOfName => {
                for id in selected {
                    let count = self
                        .characteristics
                        .ext
                        .deleted_first_letter_counts
                        .entry(id)
                        .or_insert(0);
                    *count = count.saturating_add(1);
                    mutated.push(id);
                }
                succeeded = !mutated.is_empty();
            }
            ObjectStateMarkerOp::EnterSimultaneousZones {
                extra_zones,
                duration: _,
            } => {
                let to_bf: Vec<(ObjectId, ObjectDestination)> = selected
                    .iter()
                    .copied()
                    .filter(|id| {
                        self.window
                            .cards()
                            .get(*id)
                            .is_some_and(|c| c.zone() != ObjectZone::Battlefield)
                    })
                    .map(|id| (id, ObjectDestination::Battlefield { controller }))
                    .collect();
                let mut active_ids = Vec::new();
                if !to_bf.is_empty() {
                    let before = self.rules_snapshot(None)?;
                    let movements = self.move_zone_op_batch(&to_bf)?;
                    for m in &movements {
                        self.characteristics
                            .register_battlefield_entry(m.after.id())?;
                        active_ids.push(m.after.id());
                    }
                    self.emit_zone_op_moves(
                        entry,
                        index,
                        &before,
                        &movements,
                        crate::occurrence::ZoneReason::HandToBattlefield,
                        ctx.append,
                    )?;
                } else {
                    active_ids.extend(selected.iter().copied());
                }
                for id in active_ids {
                    let zone_list = self
                        .characteristics
                        .ext
                        .simultaneous_zones
                        .entry(id)
                        .or_default();
                    for &z in extra_zones {
                        if !zone_list.contains(&z) {
                            zone_list.push(z);
                        }
                    }
                    mutated.push(id);
                }
                succeeded = !mutated.is_empty();
            }
            ObjectStateMarkerOp::RecordTextNumberAdjustment {
                delta,
                subtract_binding,
                label_binding,
                min_value,
            } => {
                let raw_delta = self.resolve_value_expr(controller, delta)?;
                let abs_delta = i64::try_from(raw_delta.to_usize().unwrap_or(0)).unwrap_or(0);
                let is_subtract = self
                    .resolution_cursor()
                    .and_then(|c| c.env.option_index(*subtract_binding))
                    .is_some_and(|opt| opt == 1);
                let signed = if is_subtract { -abs_delta } else { abs_delta };
                let label = self
                    .resolution_cursor()
                    .and_then(|c| c.env.text(*label_binding))
                    .map(str::to_owned)
                    .unwrap_or_default();
                for id in selected {
                    self.characteristics
                        .ext
                        .text_number_adjustments
                        .entry(id)
                        .or_default()
                        .push((label.clone(), signed, *min_value));
                    mutated.push(id);
                }
                succeeded = !mutated.is_empty();
            }
            _ => unreachable!("dispatched only for wave5 round3/4 ObjectStateMarkerOp variants"),
        }
        Ok(succeeded)
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn execute_mutate_object_wave5_r4_b(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        controller: SeatId,
        selected: Vec<ObjectId>,
        op: &ObjectStateMarkerOp,
        mutated: &mut Vec<ObjectId>,
    ) -> Result<bool, EffectError> {
        let mut succeeded = false;
        let cause = EventCause::Instruction {
            entry: entry.id(),
            instruction: index,
        };
        match op {
            ObjectStateMarkerOp::ConvertLastMovedCounter { to } => {
                if let Some((dest_id, old_kind)) = self
                    .resolution_cursor()
                    .and_then(|c| c.results.last_moved_counter)
                {
                    let new_kind = match to {
                        Some(k) => *k,
                        None => self
                            .window
                            .cards()
                            .get(dest_id)
                            .and_then(|obj| obj.base_program(&self.programs))
                            .and_then(|prog| prog.printing_metadata.as_deref())
                            .and_then(|meta| meta.referenced_counter_kind())
                            .unwrap_or(CounterKind::PlusOne),
                    };
                    if new_kind != old_kind {
                        let one = crate::program::ValueExpr::literal(RulesInteger::from(1));
                        let removed = self.remove_counters_from_objects(
                            entry,
                            index,
                            &[dest_id],
                            Some(old_kind),
                            Some(&one),
                            ctx.append,
                        )?;
                        if removed.is_positive() {
                            self.place_divided_counters(
                                new_kind,
                                vec![(dest_id, removed)],
                                cause,
                                ctx.append,
                            )?;
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.results.last_moved_counter = Some((dest_id, new_kind));
                            }
                            mutated.push(dest_id);
                            succeeded = true;
                        }
                    } else {
                        mutated.push(dest_id);
                        succeeded = true;
                    }
                }
            }
            ObjectStateMarkerOp::CoverChecklistTypeFromTrigger => {
                let evaluated = self.evaluated_characteristics()?;
                let trig_types: Vec<crate::program::CardType> = self
                    .resolution_cursor()
                    .and_then(|c| c.results.parent_trigger_objects.first().copied())
                    .and_then(|tid| evaluated.get(tid))
                    .map(|obj| obj.current_types.iter().copied().collect())
                    .unwrap_or_default();
                let default_mask = crate::program::CardTypeMask::ARTIFACT
                    .union(crate::program::CardTypeMask::CREATURE)
                    .union(crate::program::CardTypeMask::ENCHANTMENT)
                    .union(crate::program::CardTypeMask::INSTANT)
                    .union(crate::program::CardTypeMask::SORCERY);
                for id in selected {
                    let initial_mask = self
                        .window
                        .cards()
                        .get(id)
                        .and_then(|obj| obj.base_program(&self.programs))
                        .and_then(|prog| {
                            prog.continuous
                                .as_deref()
                                .into_iter()
                                .chain(&prog.additional_battlefield_abilities)
                                .find_map(|ab| match ab {
                                    crate::characteristics::StaticContinuousAbility::Modifier {
                                        rule:
                                            crate::characteristics::StaticModifierRule::ChecklistCardTypes(
                                                types,
                                            ),
                                        ..
                                    } => {
                                        let mut m = crate::program::CardTypeMask::EMPTY;
                                        for &ct in types {
                                            m = m.union(crate::program::CardTypeMask::from_card_type(
                                                ct,
                                            ));
                                        }
                                        Some(m)
                                    }
                                    _ => None,
                                })
                        })
                        .unwrap_or(default_mask);
                    let mask = self
                        .characteristics
                        .ext
                        .checklist_unmarked_types
                        .entry(id)
                        .or_insert(initial_mask);
                    if let Some(&ct) = trig_types.iter().find(|&&ct| mask.contains(ct)) {
                        let bit = crate::program::CardTypeMask::from_card_type(ct);
                        *mask = mask.without(bit);
                        mutated.push(id);
                        succeeded = true;
                    }
                }
            }
            ObjectStateMarkerOp::CombineAugmentOntoHost { host } => {
                let host_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    host,
                    self.resolution_cursor(),
                )?;
                if let Some(&host_id) = host_ids.first() {
                    let evaluated = self.evaluated_characteristics()?;
                    self.characteristics.combined_permanents.insert(host_id);
                    let mut parts = Vec::new();
                    let mut extra_power = RulesInteger::from(0);
                    let mut extra_toughness = RulesInteger::from(0);
                    let mut extra_keywords = BTreeSet::new();
                    let mut extra_subtypes = BTreeSet::new();
                    let mut extra_triggers = Vec::new();
                    let mut to_exile = Vec::new();
                    for &augment_id in &selected {
                        if augment_id == host_id {
                            continue;
                        }
                        if let Some(aug_obj) = evaluated.get(augment_id) {
                            if let Some(pt) = &aug_obj.power_toughness {
                                extra_power = extra_power.plus(&pt.derived.power);
                                extra_toughness = extra_toughness.plus(&pt.derived.toughness);
                            }
                            extra_keywords.extend(aug_obj.keywords.iter().copied());
                            extra_subtypes
                                .extend(aug_obj.defined.creature_subtypes.iter().copied());
                            extra_triggers.extend(aug_obj.printed_text.triggered.iter().cloned());
                        }
                        if self.window.cards().get(augment_id).is_some() {
                            to_exile.push((augment_id, ObjectDestination::Exile));
                        }
                    }
                    if !to_exile.is_empty()
                        && let Ok(movements) = self.move_zone_op_batch(&to_exile)
                    {
                        for m in movements {
                            self.characteristics
                                .linked_exiles
                                .entry(host_id)
                                .or_default()
                                .push(m.after.id());
                        }
                    }
                    if extra_power != RulesInteger::from(0)
                        || extra_toughness != RulesInteger::from(0)
                    {
                        parts.push(crate::characteristics::ResolvedPart::ModifyPT(
                            crate::characteristics::PowerToughness {
                                power: extra_power,
                                toughness: extra_toughness,
                            },
                        ));
                    }
                    if !extra_keywords.is_empty() || !extra_triggers.is_empty() {
                        let mut ab_change =
                            crate::characteristics::AbilityChange::grant_keywords(extra_keywords);
                        ab_change.granted_triggers = extra_triggers;
                        parts.push(crate::characteristics::ResolvedPart::Abilities(ab_change));
                    }
                    if !extra_subtypes.is_empty() {
                        parts.push(crate::characteristics::ResolvedPart::Type(
                            crate::characteristics::TypeChange {
                                land_subtypes: crate::characteristics::SubtypeOperation::Keep,
                                supertypes: crate::characteristics::TypeOperation::Keep,
                                types: crate::characteristics::TypeOperation::Keep,
                                subtypes: crate::characteristics::SubtypeOperation::Add(
                                    extra_subtypes,
                                ),
                            },
                        ));
                    }
                    if !parts.is_empty() {
                        let _ = self.characteristics.add_effect_for_objects(
                            entry.id(),
                            BTreeSet::from([host_id]),
                            crate::characteristics::ResolvedParts(parts),
                            crate::characteristics::ResolvedDuration::NoStatedDuration,
                        );
                    }
                    mutated.push(host_id);
                    succeeded = true;
                }
            }
            ObjectStateMarkerOp::TriggerChosenAbility {
                controller: ctrl_sel,
                ability_index,
            } => {
                let ctrl_seat = self
                    .eval_player_selector_at(
                        controller,
                        Some(entry),
                        ctrl_sel,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                    .unwrap_or(controller);
                let chosen_idx = ability_index
                    .and_then(|slot| {
                        self.resolution_cursor()
                            .and_then(|cur| cur.env.int(slot))
                            .and_then(|v| v.to_usize())
                            .map(|n| n.saturating_sub(1))
                    })
                    .unwrap_or(0);
                let evaluated = self.evaluated_characteristics()?;
                for id in selected {
                    if let Some(obj) = evaluated.get(id)
                        && !obj.printed_text.triggered.is_empty()
                    {
                        let idx = chosen_idx.min(obj.printed_text.triggered.len() - 1);
                        let ability = &obj.printed_text.triggered[idx];
                        let snapshot = self.rules_snapshot(None)?;
                        if let Some(appearance) = snapshot.view().appearance(id) {
                            let body = ability.body.clone();
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &snapshot,
                                None,
                                ctx.append,
                                |_, _, _| {
                                    Ok(vec![RulesOccurrence::ReflexiveTrigger {
                                        source: Box::new(appearance.clone()),
                                        controller: ctrl_seat,
                                        body: Box::new(body.clone()),
                                        chosen_x: None,
                                        subject: None,
                                        related_player: None,
                                    }])
                                },
                            )?;
                            mutated.push(id);
                            succeeded = true;
                        }
                    }
                }
            }
            ObjectStateMarkerOp::SetBackFaceFromExiled {
                source,
                grant_nightbound,
            } => {
                let donor_ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    source,
                    self.resolution_cursor(),
                )?;
                let donor_id = donor_ids.first().copied().or_else(|| {
                    self.resolution_cursor()
                        .and_then(|c| c.results.last_moved_objects.last().copied())
                });
                if self.set_back_from_exile(&selected, donor_id, *grant_nightbound) > 0 {
                    mutated.extend(selected);
                    succeeded = true;
                }
            }
            _ => unreachable!(
                "dispatched only for wave5 round4 batch b ObjectStateMarkerOp variants"
            ),
        }
        Ok(succeeded)
    }

    pub(in crate::effects) fn set_back_from_exile(
        &mut self,
        selected: &[ObjectId],
        donor_id: Option<ObjectId>,
        grant_nightbound: bool,
    ) -> usize {
        if let Some(exiled_id) = donor_id
            && let Some(donor_prog) = self
                .window
                .cards()
                .get(exiled_id)
                .and_then(|o| o.base_program(&self.programs))
                .cloned()
        {
            let mut back = donor_prog;
            if grant_nightbound {
                back.printed_keywords
                    .insert(crate::characteristics::KeywordAbility::Nightbound);
            }
            let back = std::sync::Arc::new(back);
            for &id in selected {
                self.characteristics
                    .ext
                    .dynamic_back_faces
                    .insert(id, std::sync::Arc::clone(&back));
            }
            return selected.len();
        }
        0
    }
}

/// Select up to `count` rolled `(sides, value)` pairs. When `choice_text` supplies distinct
/// 1-based indices into `rolls`, returns those exact rolls in the player's chosen order;
/// otherwise preserves rolled order when `rolls.len() <= count` or takes the top `count` rolls.
pub(in crate::effects) fn select_chosen_die_results(
    rolls: &[(u16, u16)],
    count: usize,
    choice_text: Option<&str>,
) -> Vec<(u16, u16)> {
    let target = count.min(rolls.len());
    if target == 0 {
        return Vec::new();
    }
    if let Some(text) = choice_text {
        let mut chosen = Vec::with_capacity(target);
        let mut used = BTreeSet::new();
        for tok in text.split(|c: char| c == ',' || c.is_whitespace()) {
            if tok.is_empty() {
                continue;
            }
            if let Ok(idx) = tok.parse::<usize>()
                && idx >= 1
                && idx <= rolls.len()
                && used.insert(idx - 1)
            {
                chosen.push(rolls[idx - 1]);
                if chosen.len() == target {
                    return chosen;
                }
            }
        }
    }
    if rolls.len() <= target {
        return rolls.to_vec();
    }
    let mut ranked: Vec<(usize, (u16, u16))> = rolls.iter().copied().enumerate().collect();
    ranked.sort_unstable_by_key(|&(idx, (_, val))| (std::cmp::Reverse(val), idx));
    ranked.truncate(target);
    ranked.into_iter().map(|(_, pair)| pair).collect()
}
